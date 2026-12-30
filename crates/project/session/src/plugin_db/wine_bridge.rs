// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Linux Wine + yabridge (`yabridgectl`) bridge integration for installing Windows VST3/VST2/CLAP plugins.
//!
//! Reuses Haze's atomic plugin copy/backup staging, `WINEPREFIX` convention,
//! and isolated out-of-process scanner to verify the generated native Linux wrapper after `yabridgectl sync`.

use std::path::{Path, PathBuf};
use std::process::Command;

use host::Format;

use super::inspect::LogLevel;
use super::install::{stage_entry, InstallSwap, InstalledPlugin};
use super::Prefs;

/// Resolved local Wine + yabridge toolchain on Linux.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WineBridgeEnv {
    pub wine_bin: PathBuf,
    pub yabridgectl_bin: PathBuf,
    pub prefix: PathBuf,
}

fn is_executable_file(path: &Path) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        path.is_file()
            && std::fs::metadata(path)
                .map(|m| m.permissions().mode() & 0o111 != 0)
                .unwrap_or(false)
    }
    #[cfg(not(unix))]
    {
        path.is_file()
    }
}

fn find_in_path(names: &[&str], extra_dirs: &[PathBuf]) -> Option<PathBuf> {
    if let Some(path_var) = std::env::var_os("PATH") {
        for dir in std::env::split_paths(&path_var) {
            for name in names {
                let cand = dir.join(name);
                if is_executable_file(&cand) {
                    return Some(cand);
                }
            }
        }
    }
    for dir in extra_dirs {
        for name in names {
            let cand = dir.join(name);
            if is_executable_file(&cand) {
                return Some(cand);
            }
        }
    }
    None
}

fn home_dir() -> Option<PathBuf> {
    std::env::var_os("HOME")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
}

fn resolve_wine_prefix() -> PathBuf {
    if let Some(p) = std::env::var_os("WINEPREFIX").filter(|v| !v.is_empty()) {
        return PathBuf::from(p);
    }
    home_dir()
        .map(|h| h.join(".wine"))
        .unwrap_or_else(|| PathBuf::from(".wine"))
}

fn find_wine_bin() -> Option<PathBuf> {
    let extra = [PathBuf::from("/usr/bin"), PathBuf::from("/usr/local/bin")];
    find_in_path(&["wine", "wine64"], &extra)
}

fn find_yabridgectl_bin() -> Option<PathBuf> {
    let mut extra = vec![PathBuf::from("/usr/bin"), PathBuf::from("/usr/local/bin")];
    if let Some(home) = home_dir() {
        extra.push(home.join(".local/share/yabridge"));
        extra.push(home.join(".local/bin"));
    }
    find_in_path(&["yabridgectl"], &extra)
}

/// Detects whether both `wine` and `yabridgectl` are installed and runnable on Linux.
/// Returns `None` on non-Linux platforms or under unit tests.
pub fn detect() -> Option<WineBridgeEnv> {
    if !cfg!(target_os = "linux") || cfg!(any(test, feature = "test-util")) {
        return None;
    }
    let wine_bin = find_wine_bin()?;
    let yabridgectl_bin = find_yabridgectl_bin()?;
    Some(WineBridgeEnv {
        wine_bin,
        yabridgectl_bin,
        prefix: resolve_wine_prefix(),
    })
}

/// Returns a concise, actionable hint naming which bridge tools (`wine` / `yabridgectl`) are missing on Linux.
pub fn missing_tools_hint() -> String {
    if !cfg!(target_os = "linux") {
        return "Windows plugin bridging via Wine/yabridge is only available on Linux".into();
    }
    let has_wine = !cfg!(any(test, feature = "test-util")) && find_wine_bin().is_some();
    let has_yabridge = !cfg!(any(test, feature = "test-util")) && find_yabridgectl_bin().is_some();
    match (has_wine, has_yabridge) {
        (false, false) => {
            "install wine + yabridge (yabridgectl) to bridge Windows plugins on Linux".into()
        }
        (true, false) => "install yabridge (yabridgectl) to bridge Windows plugins on Linux".into(),
        (false, true) => "install wine to bridge Windows plugins via yabridge on Linux".into(),
        (true, true) => "cannot load directly; use Wine/yabridge bridge".into(),
    }
}

/// Wine + yabridge supports 64-bit (`x86_64`) and 32-bit (`x86 (32-bit)`) Windows plugins on x86_64 Linux.
pub fn is_supported_windows_arch(arch: &str) -> bool {
    arch.is_empty() || arch == "x86_64" || arch == "x86 (32-bit)"
}

/// Standard Windows plugin directory inside the active Wine prefix for `format`.
pub fn wine_plugin_dir(prefix: &Path, format: Format) -> PathBuf {
    let common = prefix
        .join("drive_c")
        .join("Program Files")
        .join("Common Files");
    match format {
        Format::Vst3 => common.join("VST3"),
        Format::Clap => common.join("CLAP"),
        Format::Vst2 => common.join("VST2"),
        Format::Native => common.join("VST3"),
    }
}

/// Default native Linux wrapper directory written by `yabridgectl sync` for `format`.
pub fn yabridge_output_dir(format: Format) -> Option<PathBuf> {
    let home = home_dir()?;
    match format {
        Format::Vst3 => Some(home.join(".vst3").join("yabridge")),
        Format::Clap => Some(home.join(".clap").join("yabridge")),
        Format::Vst2 => Some(home.join(".vst").join("yabridge")),
        Format::Native => None,
    }
}

fn find_entry_recursive(dir: &Path, target_name: &str, depth: u32) -> Option<PathBuf> {
    if depth > 5 {
        return None;
    }
    let Ok(rd) = std::fs::read_dir(dir) else {
        return None;
    };
    let mut subdirs = Vec::new();
    for entry in rd.flatten() {
        let p = entry.path();
        if let Some(name) = p.file_name().and_then(|n| n.to_str())
            && name.eq_ignore_ascii_case(target_name)
        {
            return Some(p);
        }
        if p.is_dir() {
            subdirs.push(p);
        }
    }
    for sub in subdirs {
        if let Some(found) = find_entry_recursive(&sub, target_name, depth + 1) {
            return Some(found);
        }
    }
    None
}

/// Resolves the native Linux wrapper created by `yabridgectl sync` inside `out_dir` for Windows plugin `src`.
pub fn resolve_bridged_path(src: &Path, format: Format, out_dir: &Path) -> Option<PathBuf> {
    let expected_name = match format {
        Format::Vst2 => {
            let stem = src.file_stem()?.to_str()?;
            format!("{stem}.so")
        }
        Format::Vst3 | Format::Clap | Format::Native => src.file_name()?.to_str()?.to_string(),
    };
    let direct = out_dir.join(&expected_name);
    if direct.exists() {
        return Some(direct);
    }
    find_entry_recursive(out_dir, &expected_name, 0)
}

fn run_yabridgectl(
    env: &WineBridgeEnv,
    args: &[&str],
    log: &mut dyn FnMut(LogLevel, String),
) -> Result<std::process::Output, String> {
    let output = Command::new(&env.yabridgectl_bin)
        .args(args)
        .env("WINEPREFIX", &env.prefix)
        .output()
        .map_err(|e| format!("Failed to execute {}: {e}", env.yabridgectl_bin.display()))?;

    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    for line in stdout.lines().chain(stderr.lines()) {
        let trimmed = line.trim();
        if !trimmed.is_empty() {
            log(LogLevel::Info, format!("yabridgectl: {trimmed}"));
        }
    }
    Ok(output)
}

/// Copies Windows plugin `src` into the Wine prefix, registers the folder with `yabridgectl add`,
/// runs `yabridgectl sync`, and returns the resulting native Linux wrapper ready for Haze's scanner.
pub fn install_and_sync(
    src: &Path,
    format: Format,
    env: &WineBridgeEnv,
    prefs: &mut Prefs,
    log: &mut dyn FnMut(LogLevel, String),
) -> Result<InstalledPlugin, String> {
    let (installed, transaction) = install_and_sync_staged(src, format, env, prefs, log)?;
    transaction.commit()?;
    Ok(installed)
}

/// A Wine installation remains reversible until the generated wrapper passes scanning.
pub struct BridgeInstall {
    swap: Option<InstallSwap>,
    env: WineBridgeEnv,
    directory: String,
    registered: bool,
    sync_attempted: bool,
}

impl BridgeInstall {
    pub fn commit(mut self) -> Result<(), String> {
        self.swap.take().map_or(Ok(()), InstallSwap::commit)
    }

    /// Restores the source and the prior yabridge registration, then regenerates wrappers.
    pub fn rollback(&mut self, log: &mut dyn FnMut(LogLevel, String)) -> Result<(), String> {
        let Some(mut swap) = self.swap.take() else {
            return Ok(());
        };
        let mut errors = Vec::new();
        if let Err(error) = swap.rollback() {
            errors.push(error);
        }
        if self.registered {
            match run_yabridgectl(&self.env, &["rm", &self.directory], log) {
                Ok(output) if output.status.success() => {}
                Ok(output) => errors.push(format!("yabridgectl rm failed: {}", output.status)),
                Err(error) => errors.push(error),
            }
        }
        if self.sync_attempted || self.registered {
            match run_yabridgectl(&self.env, &["sync"], log) {
                Ok(output) if output.status.success() => {}
                Ok(output) => errors.push(format!(
                    "yabridgectl sync failed during rollback: {}",
                    output.status
                )),
                Err(error) => errors.push(error),
            }
        }
        if errors.is_empty() {
            Ok(())
        } else {
            Err(errors.join("; "))
        }
    }
}

impl Drop for BridgeInstall {
    fn drop(&mut self) {
        let _ = self.rollback(&mut |_, _| {});
    }
}

/// Copies a Windows plugin and builds its wrapper, retaining the previous version
/// until the caller verifies the wrapper.
pub fn install_and_sync_staged(
    src: &Path,
    format: Format,
    env: &WineBridgeEnv,
    prefs: &mut Prefs,
    log: &mut dyn FnMut(LogLevel, String),
) -> Result<(InstalledPlugin, BridgeInstall), String> {
    let name = src
        .file_name()
        .ok_or_else(|| format!("Invalid plugin filename: {}", src.display()))?;
    let wine_dir = wine_plugin_dir(&env.prefix, format);
    let wine_dest = wine_dir.join(name);

    if wine_dest.is_symlink() {
        return Err(format!(
            "Refusing to overwrite symbolic link at {}; manage it outside Haze.",
            wine_dest.display()
        ));
    }

    let overwritten = wine_dest.exists();
    log(
        LogLevel::Info,
        format!(
            "Copying Windows {} plugin into Wine prefix: {}",
            format.as_str().to_uppercase(),
            wine_dest.display()
        ),
    );
    let wine_dir_str = wine_dir.to_string_lossy().into_owned();
    let mut transaction = BridgeInstall {
        swap: Some(stage_entry(src, &wine_dest)?),
        env: env.clone(),
        directory: wine_dir_str.clone(),
        registered: false,
        sync_attempted: false,
    };
    let result = (|| {
        let locations = run_yabridgectl(env, &["list"], log)?;
        if !locations.status.success() {
            return Err(format!("yabridgectl list failed: {}", locations.status));
        }
        let registered = String::from_utf8_lossy(&locations.stdout)
            .lines()
            .any(|line| super::same_path(Path::new(line.trim()), &wine_dir));
        if !registered {
            log(
                LogLevel::Info,
                format!("Registering Wine plugin folder with yabridgectl add {wine_dir_str}..."),
            );
            let add_out = run_yabridgectl(env, &["add", &wine_dir_str], log)?;
            if !add_out.status.success() {
                let detail = String::from_utf8_lossy(&add_out.stderr);
                if !detail.to_ascii_lowercase().contains("already") {
                    return Err(format!(
                        "yabridgectl add failed (exit {}): {}",
                        add_out.status,
                        detail.trim()
                    ));
                }
            } else {
                transaction.registered = true;
            }
        }

        log(
            LogLevel::Info,
            "Running yabridgectl sync to generate Linux bridge wrapper...".into(),
        );
        transaction.sync_attempted = true;
        let sync_out = run_yabridgectl(env, &["sync"], log)?;
        if !sync_out.status.success() {
            let err_detail = String::from_utf8_lossy(&sync_out.stderr).trim().to_string();
            let out_detail = String::from_utf8_lossy(&sync_out.stdout).trim().to_string();
            let detail = if !err_detail.is_empty() {
                err_detail
            } else {
                out_detail
            };
            return Err(format!(
                "yabridgectl sync failed (exit {}): {detail}",
                sync_out.status
            ));
        }

        let out_dir = yabridge_output_dir(format).ok_or_else(|| {
            "Could not resolve HOME directory for yabridge Linux wrapper output".to_string()
        })?;
        let bridged = resolve_bridged_path(src, format, &out_dir).ok_or_else(|| {
            format!(
                "yabridgectl sync completed, but bridged Linux wrapper for {} was not found under {}",
                name.to_string_lossy(),
                out_dir.display()
            )
        })?;

        prefs.add_folder(&out_dir);
        prefs.unquarantine(&bridged.to_string_lossy());
        log(
            LogLevel::Success,
            format!("Bridged via yabridge -> {}", bridged.display()),
        );

        Ok(InstalledPlugin {
            path: bridged,
            format,
            overwritten,
        })
    })();
    match result {
        Ok(installed) => Ok((installed, transaction)),
        Err(error) => {
            let rollback = transaction.rollback(log);
            Err(match rollback {
                Ok(()) => error,
                Err(rollback_error) => format!("{error}; rollback failed: {rollback_error}"),
            })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(unix)]
    #[test]
    fn failed_sync_restores_plugin_and_removes_only_new_registration() {
        use std::os::unix::fs::PermissionsExt;
        let root =
            std::env::temp_dir().join(format!("haze-bridge-rollback-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let tool = root.join("yabridgectl");
        let calls = root.join("calls");
        let script = format!(
            "#!/bin/sh\necho \"$1\" >> '{}'\nif [ \"$1\" = sync ] && [ ! -e '{}' ]; then touch '{}'; exit 1; fi\nexit 0\n",
            calls.display(),
            root.join("failed").display(),
            root.join("failed").display()
        );
        std::fs::write(&tool, script).unwrap();
        std::fs::set_permissions(&tool, std::fs::Permissions::from_mode(0o755)).unwrap();
        let env = WineBridgeEnv {
            wine_bin: tool.clone(),
            yabridgectl_bin: tool,
            prefix: root.join("wine"),
        };
        let source = root.join("Example.vst3");
        std::fs::write(&source, b"new").unwrap();
        let destination = wine_plugin_dir(&env.prefix, Format::Vst3).join("Example.vst3");
        std::fs::create_dir_all(destination.parent().unwrap()).unwrap();
        std::fs::write(&destination, b"old").unwrap();
        let mut prefs = Prefs::default();
        let result =
            install_and_sync_staged(&source, Format::Vst3, &env, &mut prefs, &mut |_, _| {});
        assert!(result.is_err());
        assert_eq!(std::fs::read(&destination).unwrap(), b"old");
        assert_eq!(
            std::fs::read_to_string(calls)
                .unwrap()
                .lines()
                .collect::<Vec<_>>(),
            ["list", "add", "sync", "rm", "sync"]
        );
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn windows_arch_support() {
        assert!(is_supported_windows_arch("x86_64"));
        assert!(is_supported_windows_arch("x86 (32-bit)"));
        assert!(is_supported_windows_arch(""));
        assert!(!is_supported_windows_arch("arm64"));
    }

    #[test]
    fn wine_dirs_match_windows_conventions() {
        let prefix = Path::new("/tmp/test-wine");
        assert_eq!(
            wine_plugin_dir(prefix, Format::Vst3),
            PathBuf::from("/tmp/test-wine/drive_c/Program Files/Common Files/VST3")
        );
        assert_eq!(
            wine_plugin_dir(prefix, Format::Clap),
            PathBuf::from("/tmp/test-wine/drive_c/Program Files/Common Files/CLAP")
        );
        assert_eq!(
            wine_plugin_dir(prefix, Format::Vst2),
            PathBuf::from("/tmp/test-wine/drive_c/Program Files/Common Files/VST2")
        );
    }

    #[test]
    fn resolves_vst3_and_vst2_bridged_wrappers() {
        let base = std::env::temp_dir().join(format!("haze_yabridge_test_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let vst3_out = base.join("vst3/yabridge");
        let vst2_out = base.join("vst/yabridge/sub");
        std::fs::create_dir_all(vst3_out.join("goldsrc_dsp.vst3")).unwrap();
        std::fs::create_dir_all(&vst2_out).unwrap();
        std::fs::write(vst2_out.join("OldSynth.so"), b"elf").unwrap();

        let found_vst3 =
            resolve_bridged_path(Path::new("/tmp/goldsrc_dsp.vst3"), Format::Vst3, &vst3_out);
        assert_eq!(found_vst3, Some(vst3_out.join("goldsrc_dsp.vst3")));

        let found_vst2 = resolve_bridged_path(
            Path::new("/tmp/OldSynth.dll"),
            Format::Vst2,
            &base.join("vst/yabridge"),
        );
        assert_eq!(found_vst2, Some(vst2_out.join("OldSynth.so")));

        let _ = std::fs::remove_dir_all(&base);
    }
}
