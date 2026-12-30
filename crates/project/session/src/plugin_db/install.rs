// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};

use host::Format;

use super::{same_path, Cache, Prefs};

/// Classification of a file or bundle selected/dropped for plugin installation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum InstallClassification {
    /// Directly installable plugin binary or OS bundle.
    Plugin(Format),
    /// Compressed archive (`.zip`, `.tar`, `.tar.gz`, `.tgz`, `.tar.zst`, `.tzst`) containing plugin(s).
    Archive(super::ArchiveKind),
    /// Manufacturer installer, OS package, disk image, or license manager wrapper.
    Installer { ext: String, reason: String },
    /// Unrecognized or unsupported artifact with an actionable explanation.
    Unsupported(String),
}

/// Outcome of installing a plugin into Haze's managed plugin directory.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InstalledPlugin {
    pub path: PathBuf,
    pub format: Format,
    pub overwritten: bool,
}

/// Outcome of safely removing a plugin entry from the Plugin Manager.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RemoveOutcome {
    /// File/bundle was managed by Haze and removed from disk + cache + registry.
    DeletedManaged,
    /// External system/user plugin: files on disk left untouched; hidden from menus & removed from cache.
    UnlistedExternal,
}

const INSTALLER_EXTS: &[(&str, &str)] = &[
    (
        "exe",
        "Windows installer executable (.exe): run the manufacturer's installer or license manager manually so registration and shared resources install properly.",
    ),
    (
        "msi",
        "Windows installer package (.msi): run the manufacturer's installer manually, then rescan plugins in Haze.",
    ),
    (
        "pkg",
        "macOS installer package (.pkg): run the macOS installer manually, then rescan plugins in Haze.",
    ),
    (
        "dmg",
        "macOS disk image (.dmg): mount the image, install/copy the .vst3 or .clap bundle, or run the vendor installer.",
    ),
    (
        "deb",
        "Linux Debian package (.deb): install using your system package manager (e.g. apt/dpkg), then rescan plugins.",
    ),
    (
        "rpm",
        "Linux RPM package (.rpm): install using your system package manager (e.g. dnf/rpm), then rescan plugins.",
    ),
    (
        "appimage",
        "Standalone AppImage (.AppImage): run the vendor's manager/installer or extract its plugin bundle manually.",
    ),
];

pub const STAGE_SUFFIX: &str = ".haze-install-tmp";
pub const BACKUP_SUFFIX: &str = ".haze-install-old";
static INSTALL_LOCK: Mutex<()> = Mutex::new(());

/// True when `path` is a temporary staging or backup artifact from a managed plugin install.
pub fn is_staging_entry(path: &Path) -> bool {
    let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
        return false;
    };
    name.starts_with('.') && (name.ends_with(STAGE_SUFFIX) || name.ends_with(BACKUP_SUFFIX))
}

fn remove_any(p: &Path) -> std::io::Result<()> {
    if p.is_dir() && !p.is_symlink() {
        std::fs::remove_dir_all(p)
    } else if p.exists() || p.is_symlink() {
        std::fs::remove_file(p)
    } else {
        Ok(())
    }
}

/// Cleans partial staging files and restores interrupted swaps inside `root` and its format folders.
pub fn recover_managed_installs(root: &Path) -> Vec<String> {
    let _lock = INSTALL_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    recover_managed_installs_locked(root)
}

/// Skips recovery when a background installation is still being verified.
pub fn try_recover_managed_installs(root: &Path) -> Vec<String> {
    let Ok(_lock) = INSTALL_LOCK.try_lock() else {
        return Vec::new();
    };
    recover_managed_installs_locked(root)
}

fn recover_managed_installs_locked(root: &Path) -> Vec<String> {
    let mut actions = Vec::new();
    let dirs = [
        root.to_path_buf(),
        root.join("CLAP"),
        root.join("VST3"),
        root.join("VST2"),
    ];
    for dir in dirs {
        let Ok(rd) = std::fs::read_dir(&dir) else {
            continue;
        };
        let entries: Vec<PathBuf> = rd.flatten().map(|e| e.path()).collect();
        for p in &entries {
            let Some(name) = p.file_name().and_then(|n| n.to_str()) else {
                continue;
            };
            if name.starts_with('.') && name.ends_with(STAGE_SUFFIX) && remove_any(p).is_ok() {
                actions.push(format!(
                    "Cleaned incomplete staging artifact {}",
                    p.display()
                ));
            }
        }
        for p in entries {
            let Some(name) = p.file_name().and_then(|n| n.to_str()) else {
                continue;
            };
            if let Some(orig) = name
                .strip_prefix('.')
                .and_then(|s| s.strip_suffix(BACKUP_SUFFIX))
            {
                let target = dir.join(orig);
                if target.exists() {
                    if remove_any(&p).is_ok() {
                        actions.push(format!("Removed stale backup {}", p.display()));
                    }
                } else if std::fs::rename(&p, &target).is_ok() {
                    actions.push(format!(
                        "Restored interrupted update for {}",
                        target.display()
                    ));
                }
            }
        }
    }
    actions
}

/// Haze's own managed plugin installation folder inside the user directory.
pub fn managed_plugins_dir() -> Option<PathBuf> {
    if cfg!(any(test, feature = "test-util")) {
        return None;
    }
    Some(paths::user_dir()?.join("Plugins").join("Managed"))
}

fn format_subdir(format: Format) -> &'static str {
    match format {
        Format::Clap => "CLAP",
        Format::Vst3 => "VST3",
        Format::Vst2 => "VST2",
        Format::Native => "Native",
    }
}

/// Classifies a local file or bundle directory before installation.
pub fn classify_install_source(path: &Path) -> InstallClassification {
    if !path.exists() {
        return InstallClassification::Unsupported(format!(
            "Path does not exist: {}",
            path.display()
        ));
    }
    if let Some(kind) = super::detect_archive_kind(path) {
        return InstallClassification::Archive(kind);
    }
    if let Some(reason) = super::unsupported_archive_reason(path) {
        return InstallClassification::Unsupported(reason);
    }
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase();
    if let Some((_, reason)) = INSTALLER_EXTS.iter().find(|&&(k, _)| k == ext) {
        return InstallClassification::Installer {
            ext,
            reason: (*reason).into(),
        };
    }
    if ext == "clap" {
        return InstallClassification::Plugin(Format::Clap);
    }
    if ext == "vst3" {
        return InstallClassification::Plugin(Format::Vst3);
    }
    if ext == "component" {
        return InstallClassification::Unsupported(
            "macOS AudioUnit (.component) plugins cannot be loaded or bridged on Linux/Windows; use native VST3/CLAP or Windows VST3/VST2/CLAP via Wine/yabridge.".into(),
        );
    }
    if ext == "vst" {
        #[cfg(feature = "vst2")]
        return InstallClassification::Plugin(Format::Vst2);
        #[cfg(not(feature = "vst2"))]
        return InstallClassification::Unsupported(
            "VST2 plugin support is disabled in this build; install VST3 or CLAP instead.".into(),
        );
    }
    if path.is_file() && matches!(ext.as_str(), "dll" | "so" | "dylib") {
        #[cfg(feature = "vst2")]
        if vst2::is_plugin(path)
            || (cfg!(target_os = "linux")
                && ext == "dll"
                && super::inspect::is_windows_vst2_dll(path))
        {
            return InstallClassification::Plugin(Format::Vst2);
        }
        return InstallClassification::Unsupported(format!(
            "{} is a shared library ({ext}) but does not export a recognized VST2/VST3/CLAP plugin entry point.",
            path.file_name().and_then(|n| n.to_str()).unwrap_or("File")
        ));
    }
    if path.is_dir() {
        return InstallClassification::Unsupported(
            "Selected folder is not a .vst3/.clap/.vst plugin bundle. Use \"Add folder...\" to add a plugin search directory.".into(),
        );
    }
    InstallClassification::Unsupported(format!(
        "Unsupported plugin file: {} (expected .clap, .vst3, or VST2 plugin binary).",
        path.file_name().and_then(|n| n.to_str()).unwrap_or("item")
    ))
}

fn find_macho_binary(bundle: &Path) -> Option<PathBuf> {
    let macos = bundle.join("Contents/MacOS");
    let stem = bundle.file_stem()?.to_os_string();
    let named = macos.join(&stem);
    if named.is_file() {
        return Some(named);
    }
    std::fs::read_dir(&macos)
        .ok()?
        .filter_map(Result::ok)
        .map(|e| e.path())
        .find(|p| p.is_file())
}

fn module_binary_for_arch(path: &Path, format: Format) -> Option<PathBuf> {
    if path.is_file() {
        return Some(path.to_path_buf());
    }
    if format == Format::Vst2 {
        #[cfg(feature = "vst2")]
        {
            let m = vst2::module_file(path);
            if m.is_file() {
                return Some(m);
            }
        }
    }
    if let Some(mac) = find_macho_binary(path) {
        return Some(mac);
    }
    let arch_dirs = if cfg!(target_os = "windows") {
        [
            "x86_64-win",
            "x86-win",
            "arm64-win",
            "x86_64-linux",
            "aarch64-linux",
            "i386-linux",
        ]
    } else {
        [
            "x86_64-linux",
            "aarch64-linux",
            "i386-linux",
            "x86_64-win",
            "arm64-win",
            "x86-win",
        ]
    };
    for sub in arch_dirs {
        let dir = path.join("Contents").join(sub);
        if let Ok(rd) = std::fs::read_dir(&dir)
            && let Some(file) = rd
                .filter_map(Result::ok)
                .map(|e| e.path())
                .find(|p| p.is_file())
        {
            return Some(file);
        }
    }
    None
}

/// Inspects binary headers (ELF, PE, Mach-O) to identify plugin CPU architecture without loading code.
pub fn detect_arch(path: &Path, format: Format) -> String {
    let Some(bin) = module_binary_for_arch(path, format) else {
        return String::new();
    };
    let Ok(mut f) = std::fs::File::open(&bin) else {
        return String::new();
    };
    let mut buf = [0u8; 256];
    let n = f.read(&mut buf).unwrap_or(0);
    let b = &buf[..n];
    // ELF: \x7fELF, machine at 18..20
    if b.len() >= 20 && &b[..4] == b"\x7fELF" {
        let le = b[5] != 2;
        let mach = if le {
            u16::from_le_bytes([b[18], b[19]])
        } else {
            u16::from_be_bytes([b[18], b[19]])
        };
        return match mach {
            0x003E => "x86_64".into(),
            0x0003 => "x86 (32-bit)".into(),
            0x00B7 => "arm64".into(),
            _ => format!("elf-{mach:#x}"),
        };
    }
    // PE: MZ + e_lfanew at 60..64 -> PE\0\0 + machine at pe+4..pe+6
    if b.len() >= 64 && &b[..2] == b"MZ" {
        let off = u32::from_le_bytes([b[60], b[61], b[62], b[63]]) as usize;
        if let Some(pe) = b.get(off..off + 6)
            && &pe[..4] == b"PE\0\0"
        {
            let mach = u16::from_le_bytes([pe[4], pe[5]]);
            return match mach {
                0x8664 => "x86_64".into(),
                0x014C => "x86 (32-bit)".into(),
                0xAA64 => "arm64".into(),
                _ => format!("pe-{mach:#x}"),
            };
        }
    }
    // Mach-O 64-bit little-endian (FEEDFACF) / big-endian (CFFAEDFE) / Fat universal (CAFEBABE / BEBAFECA)
    if b.len() >= 8 {
        let magic = u32::from_le_bytes([b[0], b[1], b[2], b[3]]);
        if magic == 0xFEED_FACF {
            let cputype = u32::from_le_bytes([b[4], b[5], b[6], b[7]]);
            return match cputype {
                0x0100_0007 => "x86_64".into(),
                0x0100_000C => "arm64".into(),
                _ => "mach-o".into(),
            };
        }
        if magic == 0xCAFE_BABE || magic == 0xBEBA_FECA {
            return "universal".into();
        }
    }
    String::new()
}

fn copy_dir_recursive(src: &Path, dst: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(dst)?;
    for entry in std::fs::read_dir(src)? {
        let entry = entry?;
        let ty = entry.file_type()?;
        let from = entry.path();
        let to = dst.join(entry.file_name());
        if ty.is_dir() {
            copy_dir_recursive(&from, &to)?;
        } else if ty.is_symlink() {
            #[cfg(unix)]
            {
                let target = std::fs::read_link(&from)?;
                let _ = std::fs::remove_file(&to);
                std::os::unix::fs::symlink(target, &to)?;
            }
            #[cfg(not(unix))]
            {
                std::fs::copy(&from, &to)?;
            }
        } else {
            std::fs::copy(&from, &to)?;
        }
    }
    Ok(())
}

/// A copied plugin kept reversible until its isolated scan succeeds.
pub struct InstallSwap {
    destination: PathBuf,
    backup: Option<PathBuf>,
    active: bool,
    _lock: MutexGuard<'static, ()>,
}

impl InstallSwap {
    /// Keeps the new plugin and removes the previous version's backup.
    pub fn commit(mut self) -> Result<(), String> {
        self.active = false;
        if let Some(backup) = &self.backup {
            remove_any(backup)
                .map_err(|e| format!("Could not remove backup {}: {e}", backup.display()))?;
        }
        Ok(())
    }

    /// Restores the previous plugin, or removes a newly installed one.
    pub fn rollback(&mut self) -> Result<(), String> {
        if !self.active {
            return Ok(());
        }
        remove_any(&self.destination)
            .map_err(|e| format!("Could not remove {}: {e}", self.destination.display()))?;
        if let Some(backup) = &self.backup {
            std::fs::rename(backup, &self.destination)
                .map_err(|e| format!("Could not restore {}: {e}", self.destination.display()))?;
        }
        self.active = false;
        Ok(())
    }
}

impl Drop for InstallSwap {
    fn drop(&mut self) {
        if self.active {
            let _ = self.rollback();
        }
    }
}

pub(super) fn stage_entry(src: &Path, dst: &Path) -> Result<InstallSwap, String> {
    let lock = INSTALL_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    if !src.exists() {
        return Err(format!("Plugin source does not exist: {}", src.display()));
    }
    let parent = dst
        .parent()
        .ok_or_else(|| "Invalid destination path".to_string())?;
    std::fs::create_dir_all(parent)
        .map_err(|e| format!("Could not prepare {}: {e}", parent.display()))?;
    let _ = recover_managed_installs_locked(parent);
    let name = dst.file_name().and_then(|n| n.to_str()).unwrap_or("plugin");
    let stage = parent.join(format!(".{name}{STAGE_SUFFIX}"));
    let backup = parent.join(format!(".{name}{BACKUP_SUFFIX}"));
    let cleanup = |p: &Path| {
        let _ = remove_any(p);
    };
    cleanup(&stage);
    if stage.exists() || stage.is_symlink() || backup.exists() || backup.is_symlink() {
        return Err(format!(
            "Could not clean up an interrupted installation in {}",
            parent.display()
        ));
    }
    let copied = if src.is_dir() {
        copy_dir_recursive(src, &stage)
    } else {
        std::fs::copy(src, &stage).map(|_| ())
    };
    if let Err(e) = copied {
        cleanup(&stage);
        return Err(format!(
            "Failed to copy {} into {}: {e}",
            src.display(),
            parent.display()
        ));
    }
    let had_dst = dst.exists();
    if had_dst && let Err(e) = std::fs::rename(dst, &backup) {
        cleanup(&stage);
        return Err(format!("Could not replace existing {}: {e}", dst.display()));
    }
    if let Err(e) = std::fs::rename(&stage, dst) {
        if had_dst && backup.exists() {
            let _ = std::fs::rename(&backup, dst);
        }
        cleanup(&stage);
        return Err(format!(
            "Could not finalize install at {}: {e}",
            dst.display()
        ));
    }
    Ok(InstallSwap {
        destination: dst.to_path_buf(),
        backup: had_dst.then_some(backup),
        active: true,
        _lock: lock,
    })
}

/// Installs `src` into Haze's managed plugin directory and records it in `prefs`.
pub fn install_plugin(src: &Path, prefs: &mut Prefs) -> Result<InstalledPlugin, String> {
    let root = managed_plugins_dir().ok_or_else(|| {
        "Haze's managed plugin directory is unavailable in this environment".to_string()
    })?;
    install_plugin_to(src, &root, prefs)
}

/// Installs `src` into explicit managed root `root` (testable without user home side effects).
pub fn install_plugin_to(
    src: &Path,
    root: &Path,
    prefs: &mut Prefs,
) -> Result<InstalledPlugin, String> {
    let format = match classify_install_source(src) {
        InstallClassification::Plugin(f) => f,
        InstallClassification::Archive(_) => {
            let report =
                super::inspect_install_source(src, Some(root), prefs, None, &mut |_, _, _| {})?;
            let mut installed = None;
            for cand in report.candidates.iter().filter(|c| {
                c.status.is_recommended()
                    || (cfg!(test) && matches!(c.status, super::ValidationStatus::ValidHeader))
            }) {
                installed = Some(install_plugin_to(&cand.source_path, root, prefs)?);
            }
            return installed.ok_or_else(|| {
                "Archive contains no compatible, verified VST3/CLAP/VST2 plugin for this system.".to_string()
            });
        }
        InstallClassification::Installer { reason, .. } => return Err(reason),
        InstallClassification::Unsupported(reason) => return Err(reason),
    };
    let (installed, swap) = stage_plugin_to(src, root, prefs, format)?;
    if let Some(swap) = swap {
        swap.commit()?;
    }
    Ok(installed)
}

/// Stages a directly installable plugin. The caller must commit after verification
/// or roll back on failure. Preferences should be applied only after commit.
pub fn install_plugin_to_staged(
    src: &Path,
    root: &Path,
    prefs: &mut Prefs,
) -> Result<(InstalledPlugin, Option<InstallSwap>), String> {
    let format = match classify_install_source(src) {
        InstallClassification::Plugin(format) => format,
        _ => {
            return Err(format!(
                "Not a directly installable plugin: {}",
                src.display()
            ));
        }
    };
    stage_plugin_to(src, root, prefs, format)
}

fn stage_plugin_to(
    src: &Path,
    root: &Path,
    prefs: &mut Prefs,
    format: Format,
) -> Result<(InstalledPlugin, Option<InstallSwap>), String> {
    let name = src
        .file_name()
        .ok_or_else(|| format!("Invalid plugin filename: {}", src.display()))?;
    let dest_dir = root.join(format_subdir(format));
    let dest = dest_dir.join(name);
    // Never silently overwrite an external symlink or a path outside Haze's managed root.
    if dest.is_symlink() {
        return Err(format!(
            "Refusing to overwrite external symbolic link at {}; manage it outside Haze.",
            dest.display()
        ));
    }
    if same_path(src, &dest) {
        prefs.mark_managed(&dest);
        prefs.unquarantine(&dest.to_string_lossy());
        prefs.add_folder(root);
        return Ok((
            InstalledPlugin {
                path: dest,
                format,
                overwritten: false,
            },
            None,
        ));
    }
    let overwritten = dest.exists();
    let swap = stage_entry(src, &dest)?;
    prefs.mark_managed(&dest);
    prefs.unquarantine(&dest.to_string_lossy());
    prefs.add_folder(root);
    Ok((
        InstalledPlugin {
            path: dest,
            format,
            overwritten,
        },
        Some(swap),
    ))
}

/// Safely removes `path`: deletes disk files ONLY if Haze installed/managed it; external files are hidden & unlisted cleanly.
pub fn safe_remove_plugin(
    path: &Path,
    prefs: &mut Prefs,
    cache: &mut Cache,
) -> Result<RemoveOutcome, String> {
    let path_str = path.to_string_lossy().into_owned();
    let uids: Vec<String> = cache
        .files
        .iter()
        .filter(|f| same_path(Path::new(&f.path), path))
        .flat_map(|f| {
            f.plugins
                .iter()
                .map(move |p| format!("{}:{}", f.format, p.id))
        })
        .collect();

    if prefs.is_managed(path) {
        if path.exists() {
            let res = if path.is_dir() {
                std::fs::remove_dir_all(path)
            } else {
                std::fs::remove_file(path)
            };
            res.map_err(|e| format!("Could not delete managed plugin {}: {e}", path.display()))?;
        }
        prefs.unmark_managed(path);
        prefs.unquarantine(&path_str);
        prefs
            .favorites
            .retain(|u| !uids.iter().any(|x| crate::plugins::same_uid(x, u)));
        prefs
            .hidden
            .retain(|u| !uids.iter().any(|x| crate::plugins::same_uid(x, u)));
        cache.files.retain(|f| !same_path(Path::new(&f.path), path));
        return Ok(RemoveOutcome::DeletedManaged);
    }

    for uid in &uids {
        if !prefs.is_hidden(uid) {
            prefs.hidden.push(uid.clone());
        }
    }
    prefs.unquarantine(&path_str);
    cache.files.retain(|f| !same_path(Path::new(&f.path), path));
    Ok(RemoveOutcome::UnlistedExternal)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::plugin_db::{FileScan, Found, Mode, Scanned, sweep_cancellable};
    use std::sync::atomic::AtomicBool;
    use std::sync::Arc;

    fn temp_root(tag: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("haze_plug_install_{tag}_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn refuses_proprietary_installers_without_modifying_destination() {
        let root = temp_root("installers");
        let dst = root.join("managed");
        let mut prefs = Prefs::default();
        for ext in ["exe", "msi", "pkg", "dmg", "deb", "rpm", "appimage"] {
            let pkg = root.join(format!("VendorSetup.{ext}"));
            std::fs::write(&pkg, b"MZ").unwrap();
            assert!(
                matches!(
                    classify_install_source(&pkg),
                    InstallClassification::Installer { .. }
                ),
                "{ext}"
            );
            let err = install_plugin_to(&pkg, &dst, &mut prefs).unwrap_err();
            assert!(
                err.contains("proprietary")
                    || err.contains("installer")
                    || err.contains("package")
                    || err.contains("disk image"),
                "unexpected message for {ext}: {err}"
            );
        }
        assert!(!dst.exists());
        assert!(prefs.managed.is_empty());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn installs_bundles_detects_arch_and_removes_only_managed_plugins() {
        let root = temp_root("managed_remove");
        let managed_root = root.join("managed");
        let src_clap = root.join("TestSynth.clap");
        // Write minimal ELF64 x86_64 header (e_machine = 0x003E LE) inside a .clap file.
        let mut elf = vec![0u8; 24];
        elf[0..4].copy_from_slice(b"\x7fELF");
        elf[4] = 2; // ELF64
        elf[5] = 1; // little endian
        elf[18..20].copy_from_slice(&0x003Eu16.to_le_bytes());
        std::fs::write(&src_clap, &elf).unwrap();

        let src_vst3 = root.join("TestEq.vst3");
        std::fs::create_dir_all(src_vst3.join("Contents/x86_64-linux")).unwrap();
        std::fs::write(src_vst3.join("Contents/x86_64-linux/TestEq.so"), &elf).unwrap();

        let mut prefs = Prefs::default();
        let inst_clap = install_plugin_to(&src_clap, &managed_root, &mut prefs).unwrap();
        assert_eq!(inst_clap.format, Format::Clap);
        assert!(!inst_clap.overwritten);
        assert!(inst_clap.path.exists());
        assert!(prefs.is_managed(&inst_clap.path));
        assert_eq!(detect_arch(&inst_clap.path, Format::Clap), "x86_64");

        // Re-installing over existing updates cleanly.
        let reinst = install_plugin_to(&src_clap, &managed_root, &mut prefs).unwrap();
        assert!(reinst.overwritten);

        // VST3 bundle directory installs intact with subdirectories.
        let inst_vst3 = install_plugin_to(&src_vst3, &managed_root, &mut prefs).unwrap();
        assert_eq!(inst_vst3.format, Format::Vst3);
        assert!(
            inst_vst3
                .path
                .join("Contents/x86_64-linux/TestEq.so")
                .exists()
        );

        // Safe removal of Haze-managed plugin deletes disk files; external plugin preserves disk file.
        let ext_file = root.join("External.clap");
        std::fs::write(&ext_file, &elf).unwrap();
        let mut cache = Cache {
            files: vec![
                FileScan {
                    path: inst_clap.path.to_string_lossy().into_owned(),
                    format: "clap".into(),
                    ..FileScan::default()
                },
                FileScan {
                    path: ext_file.to_string_lossy().into_owned(),
                    format: "clap".into(),
                    ..FileScan::default()
                },
            ],
            ..Cache::default()
        };
        assert_eq!(
            safe_remove_plugin(&inst_clap.path, &mut prefs, &mut cache).unwrap(),
            RemoveOutcome::DeletedManaged
        );
        assert!(!inst_clap.path.exists());
        assert!(!prefs.is_managed(&inst_clap.path));

        assert_eq!(
            safe_remove_plugin(&ext_file, &mut prefs, &mut cache).unwrap(),
            RemoveOutcome::UnlistedExternal
        );
        assert!(
            ext_file.exists(),
            "external plugin on disk MUST never be deleted by safe_remove_plugin"
        );

        let _ = std::fs::remove_dir_all(&root);
    }

    #[cfg(unix)]
    #[test]
    fn install_reports_permission_errors_cleanly() {
        use std::os::unix::fs::PermissionsExt;
        let root = temp_root("perm");
        let ro_dest = root.join("readonly_managed");
        std::fs::create_dir_all(&ro_dest).unwrap();
        let src = root.join("Blocked.clap");
        std::fs::write(&src, b"\x7fELF\x02").unwrap();

        let mut perms = std::fs::metadata(&ro_dest).unwrap().permissions();
        perms.set_mode(0o555);
        std::fs::set_permissions(&ro_dest, perms).unwrap();

        let mut prefs = Prefs::default();
        let err = install_plugin_to(&src, &ro_dest, &mut prefs).unwrap_err();
        assert!(!err.is_empty());

        let mut restore = std::fs::metadata(&ro_dest).unwrap().permissions();
        restore.set_mode(0o755);
        let _ = std::fs::set_permissions(&ro_dest, restore);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn sweep_cancellable_honors_quarantine_and_abort() {
        let root = temp_root("cancel_quarantine");
        let a = root.join("A.clap");
        let b = root.join("B.clap");
        let q = root.join("Quarantined.clap");
        for p in [&a, &b, &q] {
            std::fs::write(p, b"data").unwrap();
        }
        let found = vec![
            Found {
                path: q.clone(),
                format: Format::Clap,
            },
            Found {
                path: a.clone(),
                format: Format::Clap,
            },
            Found {
                path: b.clone(),
                format: Format::Clap,
            },
        ];
        let mut quarantined = vec![q.to_string_lossy().into_owned()];
        quarantined.sort();

        let cancel = Arc::new(AtomicBool::new(false));
        let probes = AtomicUsize::new(0);
        let (cache, aborted) = sweep_cancellable(
            &found,
            &Cache::default(),
            Mode::Changed,
            false,
            1,
            Some(&cancel),
            &quarantined,
            &|_path, _fmt| {
                let n = probes.fetch_add(1, std::sync::atomic::Ordering::Relaxed) + 1;
                if n >= 2 {
                    cancel.store(true, std::sync::atomic::Ordering::Relaxed);
                }
                Scanned::ok(Vec::new())
            },
            &|_, _, _| {},
        );
        assert!(aborted, "sweep should report cancellation");
        assert_eq!(
            probes.load(std::sync::atomic::Ordering::Relaxed),
            2,
            "quarantined skipped & aborted on B"
        );
        assert!(cache.files.iter().any(|f| f.path == a.to_string_lossy()));
        assert!(!cache.files.iter().any(|f| f.path == b.to_string_lossy()));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn staged_install_rolls_back_new_and_replaced_plugins() {
        let root = temp_root("rollback");
        std::fs::create_dir_all(&root).unwrap();
        let source = root.join("source.clap");
        let destination = root.join("installed").join("source.clap");
        std::fs::write(&source, b"new").unwrap();

        let mut new = stage_entry(&source, &destination).unwrap();
        assert_eq!(std::fs::read(&destination).unwrap(), b"new");
        new.rollback().unwrap();
        drop(new);
        assert!(!destination.exists());

        std::fs::write(&destination, b"old").unwrap();
        let replacement = stage_entry(&source, &destination).unwrap();
        assert_eq!(std::fs::read(&destination).unwrap(), b"new");
        drop(replacement);
        assert_eq!(std::fs::read(&destination).unwrap(), b"old");

        stage_entry(&source, &destination)
            .unwrap()
            .commit()
            .unwrap();
        assert_eq!(std::fs::read(&destination).unwrap(), b"new");
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn interrupted_install_recovers_backup_and_cleans_partial_staging() {
        let root = temp_root("recovery");
        let clap_dir = root.join("CLAP");
        let vst3_dir = root.join("VST3");
        std::fs::create_dir_all(&clap_dir).unwrap();
        std::fs::create_dir_all(&vst3_dir).unwrap();

        // 1. Orphaned partial staging directory/file should be ignored by discover and cleaned by recovery.
        let stage_dir = vst3_dir.join(format!(".BrokenBundle.vst3{STAGE_SUFFIX}"));
        std::fs::create_dir_all(stage_dir.join("Contents/x86_64-linux")).unwrap();
        std::fs::write(
            stage_dir.join("Contents/x86_64-linux/BrokenBundle.so"),
            b"partial",
        )
        .unwrap();

        let valid_vst3 = vst3_dir.join("Healthy.vst3");
        std::fs::create_dir_all(valid_vst3.join("Contents/x86_64-linux")).unwrap();
        std::fs::write(valid_vst3.join("Contents/x86_64-linux/Healthy.so"), b"ok").unwrap();

        // 2. Interrupted upgrade: target absent, backup (.haze-install-old) holds v1, stage (.haze-install-tmp) holds incomplete v2.
        let backup_clap = clap_dir.join(format!(".Upgrade.clap{BACKUP_SUFFIX}"));
        let stage_clap = clap_dir.join(format!(".Upgrade.clap{STAGE_SUFFIX}"));
        std::fs::write(&backup_clap, b"VERSION_1_GOOD").unwrap();
        std::fs::write(&stage_clap, b"CORRUPT").unwrap();

        // 3. Completed upgrade with leftover stale backup: target exists, backup should just be deleted.
        let live_clap = clap_dir.join("AlreadySwapped.clap");
        let stale_backup = clap_dir.join(format!(".AlreadySwapped.clap{BACKUP_SUFFIX}"));
        std::fs::write(&live_clap, b"VERSION_2_LIVE").unwrap();
        std::fs::write(&stale_backup, b"VERSION_1_OLD").unwrap();

        let dir_entry = crate::plugin_db::SearchDir {
            path: root.clone(),
            kind: crate::plugin_db::DirKind::Added,
            on: true,
        };
        let discovered = crate::plugin_db::discover(&[dir_entry], Vec::new());
        assert!(
            !discovered
                .iter()
                .any(|f| f.path.to_string_lossy().contains("BrokenBundle"))
        );
        assert!(discovered.iter().any(|f| f.path == valid_vst3));

        let actions = recover_managed_installs(&root);
        assert!(
            actions.len() >= 3,
            "expected cleanup + restore actions, got {actions:?}"
        );
        assert!(!stage_dir.exists());
        assert!(!stage_clap.exists());
        assert!(!backup_clap.exists());
        assert_eq!(
            std::fs::read(clap_dir.join("Upgrade.clap")).unwrap(),
            b"VERSION_1_GOOD"
        );
        assert!(!stale_backup.exists());
        assert_eq!(std::fs::read(&live_clap).unwrap(), b"VERSION_2_LIVE");

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn cross_platform_bundle_and_arch_detection() {
        let root = temp_root("xplat_arch");

        // Windows PE AMD64 (.dll & .vst3/Contents/x86_64-win)
        let mut pe = vec![0u8; 0x90];
        pe[0..2].copy_from_slice(b"MZ");
        pe[0x3c..0x40].copy_from_slice(&0x40u32.to_le_bytes());
        pe[0x40..0x44].copy_from_slice(b"PE\0\0");
        pe[0x44..0x46].copy_from_slice(&0x8664u16.to_le_bytes());
        let win_vst3 = root.join("WinPlugin.vst3");
        std::fs::create_dir_all(win_vst3.join("Contents/x86_64-win")).unwrap();
        std::fs::write(win_vst3.join("Contents/x86_64-win/WinPlugin.vst3"), &pe).unwrap();
        assert_eq!(detect_arch(&win_vst3, Format::Vst3), "x86_64");

        // macOS Mach-O arm64 & Universal fat binary (.vst3/Contents/MacOS & .clap/Contents/MacOS)
        let mut macho_arm64 = vec![0u8; 16];
        macho_arm64[0..4].copy_from_slice(&0xFEED_FACFu32.to_le_bytes());
        macho_arm64[4..8].copy_from_slice(&0x0100_000Cu32.to_le_bytes()); // CPU_TYPE_ARM64
        let mac_clap = root.join("MacArm.clap");
        std::fs::create_dir_all(mac_clap.join("Contents/MacOS")).unwrap();
        std::fs::write(mac_clap.join("Contents/MacOS/MacArm"), &macho_arm64).unwrap();
        assert_eq!(detect_arch(&mac_clap, Format::Clap), "arm64");

        let mut fat = vec![0u8; 16];
        fat[0..4].copy_from_slice(&0xCAFE_BABEu32.to_be_bytes());
        let mac_univ = root.join("MacUniv.clap");
        std::fs::create_dir_all(mac_univ.join("Contents/MacOS")).unwrap();
        std::fs::write(mac_univ.join("Contents/MacOS/MacUniv"), &fat).unwrap();
        assert_eq!(detect_arch(&mac_univ, Format::Clap), "universal");

        // Linux ELF aarch64
        let mut elf_arm = vec![0u8; 24];
        elf_arm[0..4].copy_from_slice(b"\x7fELF");
        elf_arm[4] = 2;
        elf_arm[5] = 1;
        elf_arm[18..20].copy_from_slice(&0x00B7u16.to_le_bytes());
        let lin_vst2 = root.join("ArmFx.so");
        std::fs::write(&lin_vst2, &elf_arm).unwrap();
        assert_eq!(detect_arch(&lin_vst2, Format::Vst2), "arm64");

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn restart_persistence_round_trips_prefs_cache_quarantine_and_managed() {
        let root = temp_root("restart_persist");
        let managed = root.join("CLAP/Persist.clap");
        let mut prefs = Prefs::default();
        prefs.add_folder(&root);
        prefs.favorites.push("clap:org.test.persist".into());
        prefs.hidden.push("vst3:org.test.hidden".into());
        prefs.mark_managed(&managed);
        prefs.quarantine(&managed.to_string_lossy());
        prefs.save_to_dir(&root);

        let cache = Cache {
            files: vec![FileScan {
                path: managed.to_string_lossy().into_owned(),
                format: "clap".into(),
                arch: "x86_64".into(),
                size: 1234,
                modified: 5678,
                status: crate::plugin_db::Status::Ok,
                error: String::new(),
                plugins: vec![crate::plugin_db::Record {
                    id: "org.test.persist".into(),
                    name: "Persist Synth".into(),
                    vendor: "HazeQA".into(),
                    version: "1.2.3".into(),
                    features: vec!["instrument".into()],
                    kind: "instrument".into(),
                }],
            }],
            ..Cache::default()
        };
        cache.save_to_dir(&root);

        // Ensure temp write files didn't linger.
        assert!(!root.join("plugins.json.tmp").exists());
        assert!(!root.join("plugin-db.json.tmp").exists());

        let reloaded_prefs = Prefs::load_from_dir(&root);
        let reloaded_cache = Cache::load_from_dir(&root).expect("cache should deserialize cleanly");
        assert_eq!(reloaded_prefs, prefs);
        assert_eq!(reloaded_cache, cache);
        assert!(reloaded_prefs.is_managed(&managed));
        assert!(reloaded_prefs.is_quarantined(&managed.to_string_lossy()));
        assert!(reloaded_prefs.is_favorite("clap:org.test.persist"));
        let _ = std::fs::remove_dir_all(&root);
    }

    use std::sync::atomic::AtomicUsize;
}
