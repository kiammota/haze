// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Static plugin package discovery, structural verification, and security/anti-masquerade inspection.
//! Inspects binary headers (ELF/PE/Mach-O), shared-library flags, and exported entry points without loading untrusted code.

use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use host::Format;
use sha2::{Digest, Sha256};

use super::archive::{
    detect_archive_kind, extract_archive_safely, is_suspicious_payload_name,
    unsupported_archive_reason, ArchiveKind,
};
use super::{
    classify_install_source, detect_arch, installed_catalog, InstallClassification, InstalledEntry,
    Prefs, Scanned, Status as ScanStatus,
};

const MAX_READ_TABLE: usize = 16 << 20;
const MAX_SYMS: usize = 1 << 16;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LogLevel {
    Info,
    Success,
    Warning,
    Error,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InstallLogEntry {
    pub level: LogLevel,
    pub message: String,
}

impl InstallLogEntry {
    pub fn new(level: LogLevel, message: impl Into<String>) -> Self {
        Self {
            level,
            message: message.into(),
        }
    }
}

/// Dimension 1: file readability, structural container integrity, and SHA-256 digest.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FileIntegrity {
    Valid,
    Corrupt(String),
}

/// Dimension 2: code-signing / publisher authenticity (kept distinct from runtime validation).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AuthenticityStatus {
    VerifiedSignature,
    UnverifiedThirdParty,
    Unsigned,
}

/// Dimension 3: OS, CPU architecture, binary format entry points, and ABI compatibility.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CompatibilityStatus {
    Compatible,
    WineBridgeable(String),
    Incompatible(String),
}

/// Dimension 4: isolated out-of-process load, init, instantiate, activate, and identification.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RuntimeValidation {
    Verified,
    NotRun,
    Failed(String),
}

/// Explicit four-dimension validation breakdown so static checks are never conflated with runtime verification.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PluginValidation {
    pub integrity: FileIntegrity,
    pub authenticity: AuthenticityStatus,
    pub compatibility: CompatibilityStatus,
    pub runtime: RuntimeValidation,
}

impl PluginValidation {
    pub fn is_runtime_verified(&self) -> bool {
        matches!(self.integrity, FileIntegrity::Valid)
            && matches!(self.compatibility, CompatibilityStatus::Compatible)
            && matches!(self.runtime, RuntimeValidation::Verified)
    }
}

/// Relationship between a candidate plugin and existing installations across all Plugin Manager directories.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum InstallRelation {
    NewInstall,
    AlreadyInstalled {
        existing_path: PathBuf,
        managed_by_haze: bool,
        installed_version: String,
    },
    UpdateAvailable {
        existing_path: PathBuf,
        managed_by_haze: bool,
        installed_version: String,
    },
    Downgrade {
        existing_path: PathBuf,
        managed_by_haze: bool,
        installed_version: String,
    },
    Reinstall {
        existing_path: PathBuf,
        managed_by_haze: bool,
        installed_version: String,
    },
}

impl InstallRelation {
    pub fn label(&self) -> &'static str {
        match self {
            InstallRelation::NewInstall => "New installation",
            InstallRelation::AlreadyInstalled { .. } => "Already installed",
            InstallRelation::UpdateAvailable { .. } => "Update available",
            InstallRelation::Downgrade { .. } => "Downgrade",
            InstallRelation::Reinstall { .. } => "Reinstall",
        }
    }

    pub fn is_external(&self) -> bool {
        match self {
            InstallRelation::NewInstall => false,
            InstallRelation::AlreadyInstalled {
                managed_by_haze, ..
            }
            | InstallRelation::UpdateAvailable {
                managed_by_haze, ..
            }
            | InstallRelation::Downgrade {
                managed_by_haze, ..
            }
            | InstallRelation::Reinstall {
                managed_by_haze, ..
            } => !managed_by_haze,
        }
    }

    pub fn existing_path(&self) -> Option<&Path> {
        match self {
            InstallRelation::NewInstall => None,
            InstallRelation::AlreadyInstalled { existing_path, .. }
            | InstallRelation::UpdateAvailable { existing_path, .. }
            | InstallRelation::Downgrade { existing_path, .. }
            | InstallRelation::Reinstall { existing_path, .. } => Some(existing_path.as_path()),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ValidationStatus {
    /// Passed file integrity, OS/arch compatibility, AND isolated out-of-process runtime load/init/instantiate.
    Verified,
    /// Passed static header/export checks only; isolated runtime validation has not completed.
    ValidHeader,
    /// Windows plugin on Linux ready to be installed into the Wine prefix and bridged via `yabridgectl`.
    WineBridgeable { reason: String },
    /// Static checks passed, but isolated runtime loading/instantiation failed (missing deps, ABI, crash, timeout).
    RuntimeFailed { reason: String },
    /// Valid plugin binary for another OS or incompatible CPU architecture.
    Incompatible { reason: String },
    /// Blocked: executable masquerading as a plugin, missing entry point on a non-plugin library, or suspicious payload.
    Blocked { reason: String },
}

impl ValidationStatus {
    pub fn is_installable(&self) -> bool {
        !matches!(
            self,
            ValidationStatus::Blocked { .. } | ValidationStatus::Incompatible { .. }
        )
    }

    pub fn is_recommended(&self) -> bool {
        matches!(
            self,
            ValidationStatus::Verified | ValidationStatus::WineBridgeable { .. }
        )
    }

    pub fn label(&self) -> &'static str {
        match self {
            ValidationStatus::Verified => "Verified",
            ValidationStatus::ValidHeader => "Static only",
            ValidationStatus::WineBridgeable { .. } => "Wine bridge",
            ValidationStatus::RuntimeFailed { .. } => "Runtime failed",
            ValidationStatus::Incompatible { .. } => "Incompatible",
            ValidationStatus::Blocked { .. } => "Blocked",
        }
    }
}

#[derive(Clone, Debug)]
pub struct PluginCandidate {
    pub name: String,
    pub plugin_id: String,
    pub vendor: String,
    pub version: String,
    pub source_path: PathBuf,
    pub relative_label: String,
    pub format: Format,
    pub arch: String,
    pub target_os: String,
    pub size_bytes: u64,
    pub sha256: String,
    pub exports_found: Vec<String>,
    pub validation: PluginValidation,
    pub status: ValidationStatus,
    pub relation: InstallRelation,
    pub scanned: Option<Scanned>,
    pub overwrites_existing: bool,
    pub selected: bool,
}

/// Parses numeric version components (e.g. `v1.2.3-beta` -> `[1, 2, 3]`) and compares two version strings.
pub fn compare_versions(candidate: &str, installed: &str) -> Option<std::cmp::Ordering> {
    let parse = |s: &str| -> Vec<u64> {
        s.trim()
            .trim_start_matches(['v', 'V'])
            .split(|c: char| !c.is_ascii_digit())
            .filter(|part| !part.is_empty())
            .filter_map(|part| part.parse::<u64>().ok())
            .collect()
    };
    let a = parse(candidate);
    let b = parse(installed);
    if a.is_empty() || b.is_empty() {
        return None;
    }
    let len = a.len().max(b.len());
    for i in 0..len {
        let va = a.get(i).copied().unwrap_or(0);
        let vb = b.get(i).copied().unwrap_or(0);
        match va.cmp(&vb) {
            std::cmp::Ordering::Equal => continue,
            ord => return Some(ord),
        }
    }
    Some(std::cmp::Ordering::Equal)
}

fn norm_key(s: &str) -> String {
    s.trim().to_ascii_lowercase()
}

/// Classifies a candidate against the centralized installed plugin catalog across all Plugin Manager directories.
pub fn classify_install_relation(
    format: Format,
    plugin_id: &str,
    name: &str,
    vendor: &str,
    version: &str,
    file_name: Option<&str>,
    catalog: &[InstalledEntry],
) -> InstallRelation {
    // 1. Match by native plugin identifier + format.
    let matched = if !plugin_id.is_empty() {
        catalog
            .iter()
            .find(|e| e.format == format && !e.id.is_empty() && e.id == plugin_id)
    } else {
        None
    }
    // 2. Fall back to normalized (format, vendor, name) when an external uncached entry has no ID.
    .or_else(|| {
        let n_name = norm_key(name);
        let n_vendor = norm_key(vendor);
        catalog.iter().find(|e| {
            e.format == format
                && norm_key(&e.name) == n_name
                && (n_vendor.is_empty() || e.vendor.is_empty() || norm_key(&e.vendor) == n_vendor)
        })
    })
    // 3. Last resort: matching bundle filename in the same format.
    .or_else(|| {
        let fname = file_name?;
        catalog.iter().find(|e| {
            e.format == format
                && e.path
                    .file_name()
                    .and_then(|n| n.to_str())
                    .is_some_and(|n| n.eq_ignore_ascii_case(fname))
        })
    });

    let Some(existing) = matched else {
        return InstallRelation::NewInstall;
    };

    match compare_versions(version, &existing.version) {
        Some(std::cmp::Ordering::Greater) => InstallRelation::UpdateAvailable {
            existing_path: existing.path.clone(),
            managed_by_haze: existing.managed_by_haze,
            installed_version: existing.version.clone(),
        },
        Some(std::cmp::Ordering::Less) => InstallRelation::Downgrade {
            existing_path: existing.path.clone(),
            managed_by_haze: existing.managed_by_haze,
            installed_version: existing.version.clone(),
        },
        Some(std::cmp::Ordering::Equal) | None => {
            if existing.managed_by_haze {
                InstallRelation::AlreadyInstalled {
                    existing_path: existing.path.clone(),
                    managed_by_haze: true,
                    installed_version: existing.version.clone(),
                }
            } else {
                InstallRelation::AlreadyInstalled {
                    existing_path: existing.path.clone(),
                    managed_by_haze: false,
                    installed_version: existing.version.clone(),
                }
            }
        }
    }
}

#[derive(Debug)]
pub struct InspectionReport {
    pub source: PathBuf,
    pub is_archive: bool,
    pub archive_kind: Option<ArchiveKind>,
    pub staging_dir: Option<PathBuf>,
    pub candidates: Vec<PluginCandidate>,
    pub warnings: Vec<String>,
    pub logs: Vec<InstallLogEntry>,
}

impl Drop for InspectionReport {
    fn drop(&mut self) {
        if let Some(dir) = self.staging_dir.take() {
            let _ = std::fs::remove_dir_all(dir);
        }
    }
}

fn host_os() -> &'static str {
    if cfg!(target_os = "windows") {
        "windows"
    } else if cfg!(target_os = "macos") {
        "macos"
    } else if cfg!(target_os = "linux") {
        "linux"
    } else {
        std::env::consts::OS
    }
}

fn host_arch() -> &'static str {
    if cfg!(target_arch = "x86_64") {
        "x86_64"
    } else if cfg!(target_arch = "aarch64") {
        "arm64"
    } else if cfg!(target_arch = "x86") {
        "x86 (32-bit)"
    } else {
        std::env::consts::ARCH
    }
}

fn expected_entry_points(format: Format) -> &'static [&'static str] {
    match format {
        Format::Clap => &["clap_entry"],
        Format::Vst3 => &["GetPluginFactory", "ModuleEntry", "InitDll", "bundleEntry"],
        Format::Vst2 => &["VSTPluginMain", "main", "main_macho", "MAIN"],
        Format::Native => &[],
    }
}

#[derive(Debug)]
enum BinaryKind {
    SharedLib {
        os: &'static str,
        arch: String,
        exports: Option<Vec<String>>,
    },
    Executable {
        os: &'static str,
        reason: String,
    },
    NotBinary {
        reason: String,
    },
}

fn u16_le(b: &[u8], off: usize) -> Option<u16> {
    Some(u16::from_le_bytes(b.get(off..off + 2)?.try_into().ok()?))
}
fn u16_be(b: &[u8], off: usize) -> Option<u16> {
    Some(u16::from_be_bytes(b.get(off..off + 2)?.try_into().ok()?))
}
fn u32_le(b: &[u8], off: usize) -> Option<u32> {
    Some(u32::from_le_bytes(b.get(off..off + 4)?.try_into().ok()?))
}
fn u32_be(b: &[u8], off: usize) -> Option<u32> {
    Some(u32::from_be_bytes(b.get(off..off + 4)?.try_into().ok()?))
}
fn u64_le(b: &[u8], off: usize) -> Option<u64> {
    Some(u64::from_le_bytes(b.get(off..off + 8)?.try_into().ok()?))
}

fn read_at<R: Read + Seek>(f: &mut R, at: u64, len: usize) -> Option<Vec<u8>> {
    if len > MAX_READ_TABLE {
        return None;
    }
    f.seek(SeekFrom::Start(at)).ok()?;
    let mut b = vec![0u8; len];
    f.read_exact(&mut b).ok()?;
    Some(b)
}

fn read_upto<R: Read + Seek>(f: &mut R, at: u64, len: usize) -> Option<Vec<u8>> {
    f.seek(SeekFrom::Start(at)).ok()?;
    let mut b = Vec::with_capacity(len);
    f.take(len as u64).read_to_end(&mut b).ok()?;
    Some(b)
}

fn cstr_at(b: &[u8], off: usize) -> Option<String> {
    let rest = b.get(off..)?;
    let end = rest.iter().position(|&c| c == 0)?;
    Some(String::from_utf8_lossy(&rest[..end]).into_owned())
}

fn elf_exports(f: &mut File, hdr: &[u8]) -> Option<Vec<String>> {
    if hdr.get(4).copied()? != 2 || hdr.get(5).copied()? != 1 || hdr.len() < 64 {
        return None;
    }
    let sh_off = u64_le(hdr, 0x28)?;
    let sh_size = usize::from(u16_le(hdr, 0x3A)?);
    let sh_num = usize::from(u16_le(hdr, 0x3C)?);
    if sh_size < 64 || sh_num == 0 || sh_off == 0 {
        return None;
    }
    let table = read_at(f, sh_off, sh_size.checked_mul(sh_num)?)?;
    let sec = |i: usize| table.get(i * sh_size..(i + 1) * sh_size);
    const SHT_DYNSYM: u32 = 11;
    let syms = (0..sh_num)
        .filter_map(sec)
        .find(|s| u32_le(s, 4) == Some(SHT_DYNSYM))?;
    let strings = sec(u32_le(syms, 0x28)? as usize)?;
    let sym_bytes = read_at(
        f,
        u64_le(syms, 0x18)?,
        usize::try_from(u64_le(syms, 0x20)?).ok()?,
    )?;
    let str_bytes = read_at(
        f,
        u64_le(strings, 0x18)?,
        usize::try_from(u64_le(strings, 0x20)?).ok()?,
    )?;
    let entry = usize::try_from(u64_le(syms, 0x38)?)
        .ok()
        .filter(|&e| e >= 24)?;
    let out = sym_bytes
        .chunks_exact(entry)
        .take(MAX_SYMS)
        .filter(|e| u16_le(e, 6) != Some(0))
        .filter_map(|e| cstr_at(&str_bytes, u32_le(e, 0)? as usize))
        .filter(|n| !n.is_empty())
        .collect();
    Some(out)
}

fn pe_exports(f: &mut File, pe: u64) -> Option<Vec<String>> {
    let coff = read_at(f, pe + 4, 20)?;
    let sections = usize::from(u16_le(&coff, 2)?);
    let opt_size = usize::from(u16_le(&coff, 16)?);
    let opt_at = pe + 24;
    let opt = read_at(f, opt_at, opt_size)?;
    let (count_at, dirs_at) = match u16_le(&opt, 0)? {
        0x10B => (92, 96),
        0x20B => (108, 112),
        _ => return None,
    };
    if u32_le(&opt, count_at)? == 0 {
        return None;
    }
    let export_rva = u32_le(&opt, dirs_at)?;
    if export_rva == 0 {
        return Some(Vec::new());
    }
    let table = read_at(f, opt_at + opt_size as u64, sections.checked_mul(40)?)?;
    let to_off = |rva: u32| -> Option<u64> {
        table.as_chunks::<40>().0.iter().find_map(|s| {
            let (vsize, va, raw_size, raw) = (
                u32_le(s, 8)?,
                u32_le(s, 12)?,
                u32_le(s, 16)?,
                u32_le(s, 20)?,
            );
            (rva >= va && rva - va < vsize.max(raw_size))
                .then(|| u64::from(raw) + u64::from(rva - va))
        })
    };
    let dir = read_at(f, to_off(export_rva)?, 40)?;
    let count = (u32_le(&dir, 24)? as usize).min(MAX_SYMS);
    let names = read_at(f, to_off(u32_le(&dir, 32)?)?, count * 4)?;
    let mut out = Vec::with_capacity(count);
    for i in 0..count {
        let Some(at) = u32_le(&names, i * 4).and_then(to_off) else {
            continue;
        };
        if let Some(n) = read_upto(f, at, 96).and_then(|b| cstr_at(&b, 0)) {
            out.push(n);
        }
    }
    Some(out)
}

/// Returns true if `path` is a Windows PE shared library exporting a recognized VST2 entry point.
pub(super) fn is_windows_vst2_dll(path: &Path) -> bool {
    let BinaryKind::SharedLib {
        os: "windows",
        exports: Some(syms),
        ..
    } = inspect_binary(path)
    else {
        return false;
    };
    let expected = expected_entry_points(Format::Vst2);
    syms.iter().any(|s| {
        let clean = s.strip_prefix('_').unwrap_or(s);
        expected.contains(&clean)
    })
}

fn inspect_binary(path: &Path) -> BinaryKind {
    let Ok(mut f) = File::open(path) else {
        return BinaryKind::NotBinary {
            reason: "Could not open plugin binary".into(),
        };
    };
    let mut head = [0u8; 64];
    let n = f.read(&mut head).unwrap_or(0);
    if n < 8 {
        return BinaryKind::NotBinary {
            reason: "File is too small to be a valid plugin binary".into(),
        };
    }
    let b = &head[..n];

    // Check for disguised scripts, HTML, text, or nested archives.
    if b.starts_with(b"#!") {
        return BinaryKind::NotBinary {
            reason: "Blocked: shell/interpreter script disguised as a plugin".into(),
        };
    }
    if b.starts_with(b"PK\x03\x04") || b.starts_with(b"\x1f\x8b\x08") {
        return BinaryKind::NotBinary {
            reason: "Blocked: archive payload disguised as a plugin binary".into(),
        };
    }
    let lower_start = String::from_utf8_lossy(&b[..n.min(32)]).to_ascii_lowercase();
    if lower_start.starts_with("<html")
        || lower_start.starts_with("<!doctype")
        || lower_start.starts_with("<?xml")
    {
        return BinaryKind::NotBinary {
            reason: "Blocked: text/markup document disguised as a plugin".into(),
        };
    }

    // ELF (Linux)
    if b.len() >= 20 && &b[..4] == b"\x7fELF" {
        let le = b[5] != 2;
        let e_type = if le { u16_le(b, 16) } else { u16_be(b, 16) }.unwrap_or(0);
        let mach = if le { u16_le(b, 18) } else { u16_be(b, 18) }.unwrap_or(0);
        let arch = match mach {
            0x003E => "x86_64".into(),
            0x0003 => "x86 (32-bit)".into(),
            0x00B7 => "arm64".into(),
            _ => format!("elf-{mach:#x}"),
        };
        if e_type == 2 {
            return BinaryKind::Executable {
                os: "linux",
                reason: "Blocked: standalone Linux executable (ET_EXEC) masquerading as a plugin"
                    .into(),
            };
        }
        let exports = elf_exports(&mut f, b);
        return BinaryKind::SharedLib {
            os: "linux",
            arch,
            exports,
        };
    }

    // PE (Windows)
    if b.len() >= 64 && &b[..2] == b"MZ" {
        let pe = u64::from(u32_le(b, 60).unwrap_or(0));
        if let Some(hdr) = read_at(&mut f, pe, 24)
            && &hdr[..4] == b"PE\0\0"
        {
            let mach = u16_le(&hdr, 4).unwrap_or(0);
            let chars = u16_le(&hdr, 22).unwrap_or(0);
            let arch = match mach {
                0x8664 => "x86_64".into(),
                0x014C => "x86 (32-bit)".into(),
                0xAA64 => "arm64".into(),
                _ => format!("pe-{mach:#x}"),
            };
            const IMAGE_FILE_DLL: u16 = 0x2000;
            if chars & IMAGE_FILE_DLL == 0 {
                return BinaryKind::Executable {
                    os: "windows",
                    reason:
                        "Blocked: standalone Windows executable (.exe) masquerading as a plugin DLL"
                            .into(),
                };
            }
            let exports = pe_exports(&mut f, pe);
            return BinaryKind::SharedLib {
                os: "windows",
                arch,
                exports,
            };
        }
        return BinaryKind::NotBinary {
            reason: "Invalid or corrupted PE header".into(),
        };
    }

    // Mach-O (macOS)
    let magic_le = u32_le(b, 0).unwrap_or(0);
    let magic_be = u32_be(b, 0).unwrap_or(0);
    if matches!(magic_le, 0xFEED_FACF | 0xFEED_FACE) {
        let cpu = u32_le(b, 4).unwrap_or(0);
        let filetype = u32_le(b, 12).unwrap_or(0);
        let arch = match cpu {
            0x0100_0007 => "x86_64".into(),
            0x0100_000C => "arm64".into(),
            _ => "mach-o".into(),
        };
        if filetype == 2 {
            return BinaryKind::Executable {
                os: "macos",
                reason:
                    "Blocked: standalone macOS executable (MH_EXECUTE) masquerading as a plugin"
                        .into(),
            };
        }
        return BinaryKind::SharedLib {
            os: "macos",
            arch,
            exports: None,
        };
    }
    if matches!(magic_be, 0xCAFE_BABE | 0xCAFE_BABF) {
        return BinaryKind::SharedLib {
            os: "macos",
            arch: "universal".into(),
            exports: None,
        };
    }

    BinaryKind::NotBinary {
        reason: "Unrecognized binary format (not ELF, PE, or Mach-O)".into(),
    }
}

fn sha256_file(path: &Path) -> String {
    let Ok(mut f) = File::open(path) else {
        return String::new();
    };
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 32 * 1024];
    loop {
        match f.read(&mut buf) {
            Ok(0) | Err(_) => break,
            Ok(n) => hasher.update(&buf[..n]),
        }
    }
    let digest = hasher.finalize();
    digest.iter().map(|b| format!("{b:02x}")).collect()
}

fn dir_size_and_suspicious(dir: &Path, out_suspicious: &mut Vec<String>) -> u64 {
    let mut total = 0u64;
    let Ok(rd) = std::fs::read_dir(dir) else {
        return 0;
    };
    for entry in rd.flatten() {
        let Ok(ft) = entry.file_type() else { continue };
        let p = entry.path();
        if ft.is_symlink() {
            continue;
        }
        if ft.is_dir() {
            total = total.saturating_add(dir_size_and_suspicious(&p, out_suspicious));
        } else if ft.is_file() {
            total = total.saturating_add(entry.metadata().map(|m| m.len()).unwrap_or(0));
            let name = entry.file_name().to_string_lossy().into_owned();
            if is_suspicious_payload_name(&name) {
                out_suspicious.push(p.to_string_lossy().into_owned());
            }
        }
    }
    total
}

fn pick_module_binary(path: &Path, format: Format) -> Option<PathBuf> {
    if path.is_file() {
        return Some(path.to_path_buf());
    }
    let host_bin = match format {
        #[cfg(feature = "vst3")]
        Format::Vst3 => Some(vst3::module_file(path)),
        Format::Clap => Some(clap::module_file(path)),
        #[cfg(feature = "vst2")]
        Format::Vst2 => Some(vst2::module_file(path)),
        _ => None,
    };
    if let Some(m) = host_bin.filter(|p| p.is_file()) {
        return Some(m);
    }
    // Fallback across all bundle architectures (e.g. inspecting a Windows/macOS bundle on Linux).
    let macos = path.join("Contents/MacOS");
    if let Ok(rd) = std::fs::read_dir(&macos)
        && let Some(file) = rd.flatten().map(|e| e.path()).find(|p| p.is_file())
    {
        return Some(file);
    }
    for sub in [
        "x86_64-linux",
        "aarch64-linux",
        "i386-linux",
        "x86_64-win",
        "x86-win",
        "arm64-win",
    ] {
        let d = path.join("Contents").join(sub);
        if let Ok(rd) = std::fs::read_dir(&d)
            && let Some(file) = rd.flatten().map(|e| e.path()).find(|p| p.is_file())
        {
            return Some(file);
        }
    }
    None
}

fn inspect_candidate(
    path: &Path,
    format: Format,
    rel_label: String,
    managed_root: Option<&Path>,
    catalog: &[InstalledEntry],
    run_runtime_probe: bool,
    cancel: Option<&AtomicBool>,
) -> PluginCandidate {
    let mut name = path
        .file_stem()
        .or_else(|| path.file_name())
        .and_then(|n| n.to_str())
        .unwrap_or("Plugin")
        .to_string();

    let mut suspicious_inside = Vec::new();
    let size_bytes = if path.is_dir() {
        dir_size_and_suspicious(path, &mut suspicious_inside)
    } else {
        std::fs::metadata(path).map(|m| m.len()).unwrap_or(0)
    };

    let dest_sub = match format {
        Format::Clap => "CLAP",
        Format::Vst3 => "VST3",
        Format::Vst2 => "VST2",
        Format::Native => "Native",
    };
    let managed_target_exists = managed_root
        .and_then(|r| path.file_name().map(|n| r.join(dest_sub).join(n).exists()))
        .unwrap_or(false);

    if !suspicious_inside.is_empty() {
        let reason = format!(
            "Blocked: suspicious executable/script inside bundle ({})",
            suspicious_inside
                .first()
                .map(String::as_str)
                .unwrap_or("payload")
        );
        return PluginCandidate {
            name,
            plugin_id: String::new(),
            vendor: String::new(),
            version: String::new(),
            source_path: path.to_path_buf(),
            relative_label: rel_label,
            format,
            arch: detect_arch(path, format),
            target_os: "unknown".into(),
            size_bytes,
            sha256: String::new(),
            exports_found: Vec::new(),
            validation: PluginValidation {
                integrity: FileIntegrity::Corrupt(reason.clone()),
                authenticity: AuthenticityStatus::Unsigned,
                compatibility: CompatibilityStatus::Incompatible(reason.clone()),
                runtime: RuntimeValidation::NotRun,
            },
            status: ValidationStatus::Blocked { reason },
            relation: InstallRelation::NewInstall,
            scanned: None,
            overwrites_existing: managed_target_exists,
            selected: false,
        };
    }

    let Some(bin) = pick_module_binary(path, format) else {
        let reason = "Bundle does not contain a compiled plugin binary".to_string();
        return PluginCandidate {
            name,
            plugin_id: String::new(),
            vendor: String::new(),
            version: String::new(),
            source_path: path.to_path_buf(),
            relative_label: rel_label,
            format,
            arch: String::new(),
            target_os: "unknown".into(),
            size_bytes,
            sha256: String::new(),
            exports_found: Vec::new(),
            validation: PluginValidation {
                integrity: FileIntegrity::Corrupt(reason.clone()),
                authenticity: AuthenticityStatus::Unsigned,
                compatibility: CompatibilityStatus::Incompatible(reason.clone()),
                runtime: RuntimeValidation::NotRun,
            },
            status: ValidationStatus::Blocked { reason },
            relation: InstallRelation::NewInstall,
            scanned: None,
            overwrites_existing: managed_target_exists,
            selected: false,
        };
    };

    let sha256 = sha256_file(&bin);
    let integrity = if sha256.is_empty() {
        FileIntegrity::Corrupt("Could not read binary to compute SHA-256".into())
    } else {
        FileIntegrity::Valid
    };
    let kind = inspect_binary(&bin);
    let expected = expected_entry_points(format);
    let cur_os = host_os();
    let cur_arch = host_arch();

    let (arch, target_os, exports_found, compatibility, static_status) = match kind {
        BinaryKind::NotBinary { reason } => (
            String::new(),
            "unknown".into(),
            Vec::new(),
            CompatibilityStatus::Incompatible(reason.clone()),
            ValidationStatus::Blocked { reason },
        ),
        BinaryKind::Executable { os, reason } => (
            detect_arch(&bin, format),
            os.into(),
            Vec::new(),
            CompatibilityStatus::Incompatible(reason.clone()),
            ValidationStatus::Blocked { reason },
        ),
        BinaryKind::SharedLib { os, arch, exports } => {
            let matched: Vec<String> = exports
                .as_ref()
                .map(|syms| {
                    syms.iter()
                        .filter(|s| {
                            let clean = s.strip_prefix('_').unwrap_or(s);
                            expected.contains(&clean)
                        })
                        .cloned()
                        .collect()
                })
                .unwrap_or_default();

            // A binary with a readable export table and no plugin entry point
            // is a masquerade on every platform, including foreign platforms.
            if !expected.is_empty() && exports.is_some() && matched.is_empty() {
                let reason = format!(
                    "Not a valid {} plugin: missing entry point ({})",
                    match format {
                        Format::Vst3 => "VST3",
                        Format::Clap => "CLAP",
                        Format::Vst2 => "VST2",
                        Format::Native => "Native",
                    },
                    expected.join(" / ")
                );
                (
                    arch,
                    os.into(),
                    Vec::new(),
                    CompatibilityStatus::Incompatible(reason.clone()),
                    ValidationStatus::Blocked { reason },
                )
            } else if os != cur_os {
                if cur_os == "linux" && os == "windows" {
                    if !super::wine_bridge::is_supported_windows_arch(&arch) {
                        let reason = format!(
                            "Built for windows ({arch}): Wine/yabridge only supports x86_64 and x86 (32-bit) on Linux"
                        );
                        (
                            arch.clone(),
                            os.into(),
                            matched,
                            CompatibilityStatus::Incompatible(reason.clone()),
                            ValidationStatus::Incompatible { reason },
                        )
                    } else if let Some(env) = super::wine_bridge::detect() {
                        let reason = format!(
                            "Windows ({arch}) • Bridge via Wine/yabridge (prefix: {})",
                            env.prefix.display()
                        );
                        (
                            arch.clone(),
                            os.into(),
                            matched,
                            CompatibilityStatus::WineBridgeable(reason.clone()),
                            ValidationStatus::WineBridgeable { reason },
                        )
                    } else {
                        let reason = format!(
                            "Built for windows ({arch}): {}",
                            super::wine_bridge::missing_tools_hint()
                        );
                        (
                            arch.clone(),
                            os.into(),
                            matched,
                            CompatibilityStatus::Incompatible(reason.clone()),
                            ValidationStatus::Incompatible { reason },
                        )
                    }
                } else if cur_os == "linux" && os == "macos" {
                    let reason = format!(
                        "Built for macos ({arch}): macOS Mach-O / AudioUnit plugins cannot be bridged on Linux (only Windows plugins support Wine/yabridge)"
                    );
                    (
                        arch.clone(),
                        os.into(),
                        matched,
                        CompatibilityStatus::Incompatible(reason.clone()),
                        ValidationStatus::Incompatible { reason },
                    )
                } else {
                    let reason = format!("Built for {os} ({arch}), cannot load on {cur_os}");
                    (
                        arch.clone(),
                        os.into(),
                        matched,
                        CompatibilityStatus::Incompatible(reason.clone()),
                        ValidationStatus::Incompatible { reason },
                    )
                }
            } else if !arch.is_empty() && arch != "universal" && arch != cur_arch {
                let reason = format!("Architecture mismatch ({arch} vs host {cur_arch})");
                (
                    arch.clone(),
                    os.into(),
                    matched,
                    CompatibilityStatus::Incompatible(reason.clone()),
                    ValidationStatus::Incompatible { reason },
                )
            } else {
                // Static checks alone NEVER grant `Verified`: isolated runtime validation is required.
                (
                    arch,
                    os.into(),
                    matched,
                    CompatibilityStatus::Compatible,
                    ValidationStatus::ValidHeader,
                )
            }
        }
    };

    let mut plugin_id = String::new();
    let mut vendor = String::new();
    let mut version = String::new();
    let mut scanned = None;
    let mut runtime = RuntimeValidation::NotRun;
    let mut status = static_status;

    // Run isolated out-of-process scanner to verify loading, initialization, instantiation,
    // identification, and API compatibility before ever reporting `Verified`.
    if run_runtime_probe && matches!(status, ValidationStatus::ValidHeader) {
        let probe = crate::plugin_scan::scan_in_child_cancellable(path, format, cancel);
        if probe.status == ScanStatus::Ok {
            if let Some(rec) = probe
                .plugins
                .iter()
                .find(|r| r.usable())
                .or_else(|| probe.plugins.first())
            {
                plugin_id = rec.id.clone();
                if !rec.name.is_empty() {
                    name = rec.name.clone();
                }
                vendor = rec.vendor.clone();
                version = rec.version.clone();
                runtime = RuntimeValidation::Verified;
                status = ValidationStatus::Verified;
            } else {
                let reason = if probe.error.is_empty() {
                    "Isolated scanner loaded the binary but found no usable plugin factory/descriptor".into()
                } else {
                    probe.error.clone()
                };
                runtime = RuntimeValidation::Failed(reason.clone());
                status = ValidationStatus::RuntimeFailed { reason };
            }
        } else {
            let reason = if probe.error.is_empty() {
                format!("Isolated scanner failed ({})", probe.status.text())
            } else {
                probe.error.clone()
            };
            runtime = RuntimeValidation::Failed(reason.clone());
            status = ValidationStatus::RuntimeFailed { reason };
        }
        scanned = Some(probe);
    }

    let relation = classify_install_relation(
        format,
        &plugin_id,
        &name,
        &vendor,
        &version,
        path.file_name().and_then(|n| n.to_str()),
        catalog,
    );

    let overwrites_existing = managed_target_exists && !relation.is_external();
    let selected = status.is_recommended()
        && matches!(
            relation,
            InstallRelation::NewInstall
                | InstallRelation::UpdateAvailable {
                    managed_by_haze: true,
                    ..
                }
        );

    PluginCandidate {
        name,
        plugin_id,
        vendor,
        version,
        source_path: path.to_path_buf(),
        relative_label: rel_label,
        format,
        arch,
        target_os,
        size_bytes,
        sha256,
        exports_found,
        validation: PluginValidation {
            integrity,
            authenticity: AuthenticityStatus::UnverifiedThirdParty,
            compatibility,
            runtime,
        },
        status,
        relation,
        scanned,
        overwrites_existing,
        selected,
    }
}

fn collect_plugins_in_tree(
    root: &Path,
    cur: &Path,
    depth: u32,
    out: &mut Vec<(PathBuf, Format, String)>,
) {
    if depth > 8 {
        return;
    }
    let Ok(rd) = std::fs::read_dir(cur) else {
        return;
    };
    let mut entries: Vec<_> = rd.flatten().collect();
    entries.sort_by_key(|e| e.file_name());

    for entry in entries {
        let Ok(ft) = entry.file_type() else { continue };
        if ft.is_symlink() {
            continue;
        }
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().into_owned();
        if name.starts_with("__MACOSX") || name.starts_with('.') {
            continue;
        }
        let ext = path
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or_default()
            .to_ascii_lowercase();
        let rel = path
            .strip_prefix(root)
            .unwrap_or(&path)
            .to_string_lossy()
            .into_owned();

        if ext == "vst3" {
            out.push((path, Format::Vst3, rel));
            continue;
        }
        if ext == "clap" {
            out.push((path, Format::Clap, rel));
            continue;
        }
        if ext == "vst" {
            #[cfg(feature = "vst2")]
            out.push((path, Format::Vst2, rel));
            continue;
        }
        if ft.is_file() && matches!(ext.as_str(), "so" | "dll" | "dylib") {
            #[cfg(feature = "vst2")]
            if vst2::is_plugin(&path)
                || (cfg!(target_os = "linux") && ext == "dll" && is_windows_vst2_dll(&path))
            {
                out.push((path, Format::Vst2, rel));
            }
            continue;
        }
        if ft.is_dir() {
            collect_plugins_in_tree(root, &path, depth + 1, out);
        }
    }
}

/// Inspects a user-selected plugin file, bundle, folder, or archive (`.zip`, `.tar`, `.tar.gz`, `.tar.zst`).
/// Archives are extracted safely into a temporary staging folder that is cleaned up when `InspectionReport` drops.
pub fn inspect_install_source(
    src: &Path,
    managed_root: Option<&Path>,
    prefs: &Prefs,
    cancel: Option<&AtomicBool>,
    on_log: &mut dyn FnMut(LogLevel, String, f32),
) -> Result<InspectionReport, String> {
    inspect_install_source_inner(src, managed_root, prefs, !cfg!(test), cancel, on_log)
}

fn inspect_install_source_inner(
    src: &Path,
    managed_root: Option<&Path>,
    prefs: &Prefs,
    run_runtime_probe: bool,
    cancel: Option<&AtomicBool>,
    on_log: &mut dyn FnMut(LogLevel, String, f32),
) -> Result<InspectionReport, String> {
    let catalog = installed_catalog(prefs, managed_root);
    if cancel.is_some_and(|c| c.load(Ordering::Relaxed)) {
        return Err("Installation cancelled".into());
    }
    if !src.exists() {
        return Err(format!("Path does not exist: {}", src.display()));
    }
    if let Some(reason) = unsupported_archive_reason(src) {
        return Err(reason);
    }

    let mut logs = Vec::new();
    let emit = |logs: &mut Vec<InstallLogEntry>,
                on_log: &mut dyn FnMut(LogLevel, String, f32),
                level: LogLevel,
                msg: String,
                frac: f32| {
        logs.push(InstallLogEntry::new(level, msg.clone()));
        on_log(level, msg, frac);
    };

    if let Some(kind) = detect_archive_kind(src) {
        emit(
            &mut logs,
            on_log,
            LogLevel::Info,
            format!(
                "Detected {} archive: {}",
                kind.label(),
                src.file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or("archive")
            ),
            0.08,
        );
        let stage_dir = std::env::temp_dir().join(format!(
            "haze_plug_stage_{}_{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |d| d.as_nanos())
        ));
        emit(
            &mut logs,
            on_log,
            LogLevel::Info,
            "Extracting safely with path-traversal & decompression-bomb checks...".into(),
            0.15,
        );
        let summary =
            extract_archive_safely(src, kind, &stage_dir, cancel, &mut |done, total, entry| {
                let frac = if total > 0 {
                    0.15 + 0.45 * (done as f32 / total as f32)
                } else {
                    0.35
                };
                if done == 1 || done % 25 == 0 || done == total {
                    on_log(
                        LogLevel::Info,
                        format!("Extracting ({done}): {entry}"),
                        frac,
                    );
                }
            })?;
        emit(
            &mut logs,
            on_log,
            LogLevel::Info,
            format!(
                "Extracted {} files ({:.2} MiB).",
                summary.entries_extracted,
                summary.bytes_extracted as f64 / (1024.0 * 1024.0)
            ),
            0.62,
        );

        let mut warnings = Vec::new();
        if !summary.suspicious_files.is_empty() {
            let sample: Vec<_> = summary.suspicious_files.iter().take(3).cloned().collect();
            let w = format!(
                "Archive contains {} executable/script file(s) ({}) which will NOT be installed.",
                summary.suspicious_files.len(),
                sample.join(", ")
            );
            emit(&mut logs, on_log, LogLevel::Warning, w.clone(), 0.65);
            warnings.push(w);
        }

        let mut found = Vec::new();
        collect_plugins_in_tree(&stage_dir, &stage_dir, 0, &mut found);
        if found.is_empty() {
            let _ = std::fs::remove_dir_all(&stage_dir);
            return Err(format!(
                "No valid VST3, CLAP, or VST2 plugin found inside {}.",
                src.file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or("archive")
            ));
        }
        emit(
            &mut logs,
            on_log,
            LogLevel::Info,
            format!(
                "Found {} plugin candidate(s); verifying binaries & exports...",
                found.len()
            ),
            0.72,
        );

        let total = found.len();
        let mut candidates = Vec::with_capacity(total);
        for (idx, (path, fmt, rel)) in found.into_iter().enumerate() {
            if cancel.is_some_and(|c| c.load(Ordering::Relaxed)) {
                let _ = std::fs::remove_dir_all(&stage_dir);
                return Err("Installation cancelled".into());
            }
            let cand = inspect_candidate(
                &path,
                fmt,
                rel,
                managed_root,
                &catalog,
                run_runtime_probe,
                cancel,
            );
            let frac = 0.72 + 0.28 * ((idx + 1) as f32 / total as f32);
            match &cand.status {
                ValidationStatus::Verified => emit(
                    &mut logs,
                    on_log,
                    LogLevel::Success,
                    format!(
                        "Verified {} ({}, {}) via isolated scanner [{}]",
                        cand.name,
                        fmt.as_str().to_uppercase(),
                        cand.arch,
                        cand.relation.label()
                    ),
                    frac,
                ),
                ValidationStatus::ValidHeader => emit(
                    &mut logs,
                    on_log,
                    LogLevel::Info,
                    format!(
                        "Static checks passed for {} ({}, {}) — runtime validation pending [{}]",
                        cand.name,
                        fmt.as_str().to_uppercase(),
                        cand.arch,
                        cand.relation.label()
                    ),
                    frac,
                ),
                ValidationStatus::WineBridgeable { reason } => emit(
                    &mut logs,
                    on_log,
                    LogLevel::Info,
                    format!(
                        "{} ({}) ready for Wine/yabridge bridge: {reason}",
                        cand.name,
                        fmt.as_str().to_uppercase()
                    ),
                    frac,
                ),
                ValidationStatus::RuntimeFailed { reason } => emit(
                    &mut logs,
                    on_log,
                    LogLevel::Error,
                    format!(
                        "{} ({}) failed isolated validation: {reason}",
                        cand.name,
                        fmt.as_str().to_uppercase()
                    ),
                    frac,
                ),
                ValidationStatus::Incompatible { reason } => emit(
                    &mut logs,
                    on_log,
                    LogLevel::Warning,
                    format!(
                        "{} ({}) incompatible: {reason}",
                        cand.name,
                        fmt.as_str().to_uppercase()
                    ),
                    frac,
                ),
                ValidationStatus::Blocked { reason } => emit(
                    &mut logs,
                    on_log,
                    LogLevel::Error,
                    format!("{} blocked: {reason}", cand.name),
                    frac,
                ),
            }
            candidates.push(cand);
        }

        return Ok(InspectionReport {
            source: src.to_path_buf(),
            is_archive: true,
            archive_kind: Some(kind),
            staging_dir: Some(stage_dir),
            candidates,
            warnings,
            logs,
        });
    }

    // Direct plugin file or bundle directory.
    let fmt = match classify_install_source(src) {
        InstallClassification::Plugin(f) => f,
        InstallClassification::Installer { reason, .. } => return Err(reason),
        InstallClassification::Unsupported(reason) => return Err(reason),
        InstallClassification::Archive(_) => unreachable!(),
    };
    let rel = src
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("plugin")
        .to_string();
    emit(
        &mut logs,
        on_log,
        LogLevel::Info,
        format!("Inspecting {} ({})...", rel, fmt.as_str().to_uppercase()),
        0.4,
    );
    let cand = inspect_candidate(
        src,
        fmt,
        rel,
        managed_root,
        &catalog,
        run_runtime_probe,
        cancel,
    );
    match &cand.status {
        ValidationStatus::Verified => emit(
            &mut logs,
            on_log,
            LogLevel::Success,
            format!(
                "Verified {} ({}) via isolated scanner [{}]",
                cand.name,
                cand.arch,
                cand.relation.label()
            ),
            1.0,
        ),
        ValidationStatus::ValidHeader => emit(
            &mut logs,
            on_log,
            LogLevel::Info,
            format!(
                "Static checks passed for {} ({}) — runtime validation pending [{}]",
                cand.name,
                cand.arch,
                cand.relation.label()
            ),
            1.0,
        ),
        ValidationStatus::WineBridgeable { reason } => {
            emit(
                &mut logs,
                on_log,
                LogLevel::Info,
                format!("{} ready for Wine/yabridge bridge: {reason}", cand.name),
                1.0,
            );
        }
        ValidationStatus::RuntimeFailed { reason } => {
            emit(
                &mut logs,
                on_log,
                LogLevel::Error,
                format!("{} failed isolated validation: {reason}", cand.name),
                1.0,
            );
        }
        ValidationStatus::Incompatible { reason } => {
            emit(
                &mut logs,
                on_log,
                LogLevel::Warning,
                format!("{}: {reason}", cand.name),
                1.0,
            );
        }
        ValidationStatus::Blocked { reason } => {
            emit(
                &mut logs,
                on_log,
                LogLevel::Error,
                format!("{} blocked: {reason}", cand.name),
                1.0,
            );
        }
    }

    Ok(InspectionReport {
        source: src.to_path_buf(),
        is_archive: false,
        archive_kind: None,
        staging_dir: None,
        candidates: vec![cand],
        warnings: Vec::new(),
        logs,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn temp_dir(tag: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("haze_plug_inspect_{tag}_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    /// Builds a valid minimal ELF64 little-endian x86_64 binary (`e_type`: 3=ET_DYN, 2=ET_EXEC)
    /// with a real `.dynsym` + `.dynstr` section exporting `sym_name`.
    fn make_elf64_x86_64(e_type: u16, sym_name: Option<&str>) -> Vec<u8> {
        let mut buf = vec![0u8; 64];
        buf[0..4].copy_from_slice(b"\x7fELF");
        buf[4] = 2; // 64-bit
        buf[5] = 1; // little endian
        buf[6] = 1; // version
        buf[16..18].copy_from_slice(&e_type.to_le_bytes());
        buf[18..20].copy_from_slice(&0x003Eu16.to_le_bytes()); // x86_64
        buf[20..24].copy_from_slice(&1u32.to_le_bytes());
        buf[52..54].copy_from_slice(&64u16.to_le_bytes()); // ehsize

        if let Some(sym) = sym_name {
            let mut dynstr = vec![0u8];
            let name_off = dynstr.len() as u32;
            dynstr.extend_from_slice(sym.as_bytes());
            dynstr.push(0);

            // Two 24-byte Elf64_Sym entries: null symbol + exported symbol (shndx = 1).
            let mut dynsym = vec![0u8; 48];
            dynsym[24..28].copy_from_slice(&name_off.to_le_bytes());
            dynsym[28] = 0x12; // STB_GLOBAL | STT_FUNC
            dynsym[30..32].copy_from_slice(&1u16.to_le_bytes()); // st_shndx != 0

            let str_off = buf.len() as u64;
            buf.extend_from_slice(&dynstr);
            let sym_off = buf.len() as u64;
            buf.extend_from_slice(&dynsym);

            let sh_off = buf.len() as u64;
            buf[40..48].copy_from_slice(&sh_off.to_le_bytes());
            buf[58..60].copy_from_slice(&64u16.to_le_bytes()); // shentsize
            buf[60..62].copy_from_slice(&3u16.to_le_bytes()); // shnum: null, dynstr, dynsym

            // Section 0: SHT_NULL
            buf.extend_from_slice(&[0u8; 64]);
            // Section 1: SHT_STRTAB (type 3)
            let mut sh1 = [0u8; 64];
            sh1[4..8].copy_from_slice(&3u32.to_le_bytes());
            sh1[24..32].copy_from_slice(&str_off.to_le_bytes());
            sh1[32..40].copy_from_slice(&(dynstr.len() as u64).to_le_bytes());
            buf.extend_from_slice(&sh1);
            // Section 2: SHT_DYNSYM (type 11), sh_link = 1, sh_entsize = 24
            let mut sh2 = [0u8; 64];
            sh2[4..8].copy_from_slice(&11u32.to_le_bytes());
            sh2[24..32].copy_from_slice(&sym_off.to_le_bytes());
            sh2[32..40].copy_from_slice(&(dynsym.len() as u64).to_le_bytes());
            sh2[40..44].copy_from_slice(&1u32.to_le_bytes()); // sh_link -> dynstr
            sh2[56..64].copy_from_slice(&24u64.to_le_bytes()); // sh_entsize
            buf.extend_from_slice(&sh2);
        }
        buf
    }

    fn write_tar_entry(out: &mut Vec<u8>, name: &str, typeflag: u8, data: &[u8]) {
        let mut hdr = [0u8; 512];
        let nb = name.as_bytes();
        hdr[..nb.len().min(100)].copy_from_slice(&nb[..nb.len().min(100)]);
        hdr[100..108].copy_from_slice(b"0000755\0");
        hdr[108..116].copy_from_slice(b"0000000\0");
        hdr[116..124].copy_from_slice(b"0000000\0");
        let sz = format!("{:011o}\0", data.len());
        hdr[124..136].copy_from_slice(sz.as_bytes());
        hdr[136..148].copy_from_slice(b"00000000000\0");
        hdr[148..156].copy_from_slice(b"        ");
        hdr[156] = typeflag;
        hdr[257..263].copy_from_slice(b"ustar\0");
        hdr[263..265].copy_from_slice(b"00");
        let sum: u32 = hdr.iter().map(|&b| u32::from(b)).sum();
        let chk = format!("{sum:06o}\0 ");
        hdr[148..156].copy_from_slice(chk.as_bytes());
        out.extend_from_slice(&hdr);
        out.extend_from_slice(data);
        let pad = (512 - (data.len() % 512)) % 512;
        out.extend(std::iter::repeat_n(0u8, pad));
    }

    fn finalize_tar(out: &mut Vec<u8>) {
        out.extend(std::iter::repeat_n(0u8, 1024));
    }

    #[test]
    fn extracts_zip_tar_gz_and_tar_zst_and_verifies_plugins() {
        let dir = temp_dir("archives");
        let managed = dir.join("managed");
        let prefs = Prefs::default();

        let vst3_bin = make_elf64_x86_64(3, Some("GetPluginFactory"));
        let clap_bin = make_elf64_x86_64(3, Some("clap_entry"));

        // 1. ZIP with VST3 bundle + suspicious Setup.exe (must warn and ignore Setup.exe).
        let zip_path = dir.join("Bundle.zip");
        {
            let f = File::create(&zip_path).unwrap();
            let mut zw = zip::ZipWriter::new(f);
            let opts = zip::write::SimpleFileOptions::default();
            zw.start_file("MySynth.vst3/Contents/x86_64-linux/MySynth.so", opts)
                .unwrap();
            zw.write_all(&vst3_bin).unwrap();
            zw.start_file("Setup.exe", opts).unwrap();
            zw.write_all(b"MZ").unwrap();
            zw.finish().unwrap();
        }
        assert!(crate::plugin_db::zip_looks_like_plugin_package(&zip_path));
        let rep =
            inspect_install_source(&zip_path, Some(&managed), &prefs, None, &mut |_, _, _| {})
                .unwrap();
        assert_eq!(rep.candidates.len(), 1);
        assert_eq!(rep.candidates[0].format, Format::Vst3);
        #[cfg(all(target_os = "linux", target_arch = "x86_64"))]
        // Static ELF export inspection alone must NOT report `Verified` without isolated runtime validation.
        assert_eq!(rep.candidates[0].status, ValidationStatus::ValidHeader);
        assert_eq!(
            rep.candidates[0].validation.runtime,
            RuntimeValidation::NotRun
        );
        assert!(!rep.candidates[0].validation.is_runtime_verified());
        assert!(
            !rep.warnings.is_empty(),
            "suspicious .exe in zip must produce warning"
        );

        // 2. TAR.GZ with CLAP plugin.
        let mut tar_bytes = Vec::new();
        write_tar_entry(&mut tar_bytes, "CoolSynth.clap", b'0', &clap_bin);
        finalize_tar(&mut tar_bytes);

        let tgz_path = dir.join("CoolSynth.tar.gz");
        {
            let f = File::create(&tgz_path).unwrap();
            let mut gz = flate2::write::GzEncoder::new(f, flate2::Compression::fast());
            gz.write_all(&tar_bytes).unwrap();
            gz.finish().unwrap();
        }
        let rep_tgz =
            inspect_install_source(&tgz_path, Some(&managed), &prefs, None, &mut |_, _, _| {})
                .unwrap();
        assert_eq!(rep_tgz.candidates.len(), 1);
        assert_eq!(rep_tgz.candidates[0].format, Format::Clap);

        // 3. TAR.ZST with CLAP plugin.
        let tzst_path = dir.join("CoolSynth.tar.zst");
        {
            let f = File::create(&tzst_path).unwrap();
            let mut z = zstd::stream::write::Encoder::new(f, 1).unwrap();
            z.write_all(&tar_bytes).unwrap();
            z.finish().unwrap();
        }
        let rep_tzst =
            inspect_install_source(&tzst_path, Some(&managed), &prefs, None, &mut |_, _, _| {})
                .unwrap();
        assert_eq!(rep_tzst.candidates.len(), 1);
        assert_eq!(rep_tzst.candidates[0].format, Format::Clap);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn blocks_malicious_traversal_executables_scripts_and_fake_libraries() {
        let dir = temp_dir("security");
        let managed = dir.join("managed");
        let prefs = Prefs::default();

        // 1. Zip Slip traversal blocked.
        let slip_zip = dir.join("Slip.zip");
        {
            let f = File::create(&slip_zip).unwrap();
            let mut zw = zip::ZipWriter::new(f);
            zw.start_file("../../evil.clap", zip::write::SimpleFileOptions::default())
                .unwrap();
            zw.write_all(b"evil").unwrap();
            zw.finish().unwrap();
        }
        let err =
            inspect_install_source(&slip_zip, Some(&managed), &prefs, None, &mut |_, _, _| {})
                .unwrap_err();
        assert!(
            err.contains("traversal"),
            "expected traversal block, got: {err}"
        );

        // 2. Tar symlink blocked.
        let sym_tar = dir.join("Symlink.tar");
        {
            let mut tar_bytes = Vec::new();
            write_tar_entry(&mut tar_bytes, "Evil.clap", b'2', &[]);
            finalize_tar(&mut tar_bytes);
            std::fs::write(&sym_tar, tar_bytes).unwrap();
        }
        let err = inspect_install_source(&sym_tar, Some(&managed), &prefs, None, &mut |_, _, _| {})
            .unwrap_err();
        assert!(
            err.contains("unsafe link"),
            "expected link block, got: {err}"
        );

        // 3. Disguised shell script as .clap blocked.
        let script_clap = dir.join("Trojan.clap");
        std::fs::write(&script_clap, b"#!/bin/sh\nrm -rf /\n").unwrap();
        let rep = inspect_install_source(
            &script_clap,
            Some(&managed),
            &prefs,
            None,
            &mut |_, _, _| {},
        )
        .unwrap();
        assert!(matches!(
            rep.candidates[0].status,
            ValidationStatus::Blocked { .. }
        ));
        assert!(!rep.candidates[0].selected);

        // 4. Standalone Linux executable (ET_EXEC) disguised as .clap blocked.
        let exec_clap = dir.join("Exec.clap");
        std::fs::write(&exec_clap, make_elf64_x86_64(2, Some("clap_entry"))).unwrap();
        let rep =
            inspect_install_source(&exec_clap, Some(&managed), &prefs, None, &mut |_, _, _| {})
                .unwrap();
        assert!(matches!(
            rep.candidates[0].status,
            ValidationStatus::Blocked { .. }
        ));

        // 5. Non-plugin ELF shared library (missing clap_entry) blocked.
        let non_plugin = dir.join("NotAPlugin.clap");
        std::fs::write(&non_plugin, make_elf64_x86_64(3, Some("curl_easy_init"))).unwrap();
        let rep =
            inspect_install_source(&non_plugin, Some(&managed), &prefs, None, &mut |_, _, _| {})
                .unwrap();
        assert!(matches!(
            rep.candidates[0].status,
            ValidationStatus::Blocked { .. }
        ));

        // An empty export table is also evidence that this is not a plugin.
        let no_exports = dir.join("NoExports.clap");
        std::fs::write(&no_exports, make_elf64_x86_64(3, Some(""))).unwrap();
        let rep =
            inspect_install_source(&no_exports, Some(&managed), &prefs, None, &mut |_, _, _| {})
                .unwrap();
        assert!(matches!(
            rep.candidates[0].status,
            ValidationStatus::Blocked { .. }
        ));

        // 6. Project ZIP (with .hz) must NOT classify as plugin package.
        let proj_zip = dir.join("MySong.zip");
        {
            let f = File::create(&proj_zip).unwrap();
            let mut zw = zip::ZipWriter::new(f);
            zw.start_file("MySong.hz", zip::write::SimpleFileOptions::default())
                .unwrap();
            zw.write_all(b"hz").unwrap();
            zw.finish().unwrap();
        }
        assert!(!crate::plugin_db::zip_looks_like_plugin_package(&proj_zip));

        let _ = std::fs::remove_dir_all(&dir);
    }
}
