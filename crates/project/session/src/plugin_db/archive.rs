// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Safe, bounded archive extraction for plugin packages (`.zip`, `.tar`, `.tar.gz`/`.tgz`, `.tar.zst`/`.tzst`).
//! Guards against Zip Slip (path traversal), escaping symlinks/hardlinks, special files, and decompression bombs.

use std::fs::File;
use std::io::{BufReader, Read};
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

const MAX_ARCHIVE_ENTRIES: usize = 20_000;
const MAX_SINGLE_FILE_BYTES: u64 = 1024 * 1024 * 1024; // 1 GiB
const MAX_TOTAL_EXTRACT_BYTES: u64 = 2 * 1024 * 1024 * 1024; // 2 GiB
const BOMB_RATIO_LIMIT: u64 = 100;
const BOMB_MIN_UNCOMPRESSED: u64 = 64 * 1024 * 1024; // 64 MiB

/// Supported archive container formats for plugin packages.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ArchiveKind {
    Zip,
    Tar,
    TarGz,
    TarZst,
}

impl ArchiveKind {
    pub fn label(self) -> &'static str {
        match self {
            ArchiveKind::Zip => "ZIP",
            ArchiveKind::Tar => "TAR",
            ArchiveKind::TarGz => "TAR.GZ",
            ArchiveKind::TarZst => "TAR.ZST",
        }
    }
}

/// Summary produced after safely extracting an archive into a temporary staging directory.
#[derive(Clone, Debug, Default)]
pub struct ArchiveSummary {
    pub entries_extracted: usize,
    pub bytes_extracted: u64,
    pub suspicious_files: Vec<String>,
}

/// Detects whether `path` is a supported plugin archive from extension and magic header bytes.
pub fn detect_archive_kind(path: &Path) -> Option<ArchiveKind> {
    if !path.is_file() {
        return None;
    }
    let name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase();
    if name.ends_with(".tar.gz") || name.ends_with(".tgz") {
        return Some(ArchiveKind::TarGz);
    }
    if name.ends_with(".tar.zst") || name.ends_with(".tzst") {
        return Some(ArchiveKind::TarZst);
    }
    if name.ends_with(".tar") {
        return Some(ArchiveKind::Tar);
    }
    if name.ends_with(".zip") {
        return Some(ArchiveKind::Zip);
    }

    let mut head = [0u8; 512];
    let n = File::open(path)
        .ok()
        .and_then(|mut f| f.read(&mut head).ok())
        .unwrap_or(0);
    let b = &head[..n];
    if b.starts_with(b"PK\x03\x04") || b.starts_with(b"PK\x05\x06") || b.starts_with(b"PK\x07\x08")
    {
        return Some(ArchiveKind::Zip);
    }
    if b.starts_with(b"\x1f\x8b\x08") && name.ends_with(".gz") {
        return Some(ArchiveKind::TarGz);
    }
    if b.starts_with(b"\x28\xb5\x2f\xfd") && name.ends_with(".zst") {
        return Some(ArchiveKind::TarZst);
    }
    if b.len() >= 263 && &b[257..262] == b"ustar" {
        return Some(ArchiveKind::Tar);
    }
    None
}

/// Actionable explanation when a user selects an archive format Haze cannot extract directly.
pub fn unsupported_archive_reason(path: &Path) -> Option<String> {
    if !path.is_file() {
        return None;
    }
    let name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase();
    if [
        ".7z", ".rar", ".tar.xz", ".txz", ".tar.bz2", ".tbz2", ".xz", ".bz2",
    ]
    .iter()
    .any(|ext| name.ends_with(ext))
    {
        return Some(format!(
            "Unsupported archive format '{}': extract it manually or package as .zip, .tar, .tar.gz, or .tar.zst.",
            path.file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("archive")
        ));
    }
    None
}

/// Peeks a `.zip` central directory without decompressing to distinguish plugin packages from zipped projects.
pub fn zip_looks_like_plugin_package(path: &Path) -> bool {
    let Ok(file) = File::open(path) else {
        return false;
    };
    let Ok(archive) = zip::ZipArchive::new(BufReader::new(file)) else {
        return false;
    };
    let mut has_plugin = false;
    for name in archive.file_names() {
        let Ok(name) = name else { continue };
        let lower = name.to_ascii_lowercase();
        if lower.ends_with(".flp") || lower.ends_with(".hz") {
            return false;
        }
        if lower.contains(".vst3/")
            || lower.ends_with(".vst3")
            || lower.contains(".clap/")
            || lower.ends_with(".clap")
            || lower.contains(".vst/")
            || lower.ends_with(".vst")
            || lower.ends_with(".so")
            || lower.ends_with(".dll")
            || lower.ends_with(".dylib")
        {
            has_plugin = true;
        }
    }
    has_plugin
}

/// True when a file inside an archive or bundle is an executable/script payload rather than normal plugin data.
pub(crate) fn is_suspicious_payload_name(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    let base = lower.rsplit(['/', '\\']).next().unwrap_or(&lower);
    const SUSPICIOUS_EXTS: &[&str] = &[
        ".exe",
        ".msi",
        ".bat",
        ".cmd",
        ".ps1",
        ".psm1",
        ".vbs",
        ".vbe",
        ".js",
        ".jse",
        ".wsf",
        ".wsh",
        ".hta",
        ".scr",
        ".pif",
        ".com",
        ".sh",
        ".bash",
        ".zsh",
        ".command",
        ".appimage",
        ".run",
        ".deb",
        ".rpm",
        ".pkg",
        ".dmg",
        ".reg",
    ];
    SUSPICIOUS_EXTS.iter().any(|ext| base.ends_with(ext))
}

/// Normalizes an untrusted archive member path and rejects traversal, drive prefixes, NULs, and absolute paths.
pub fn sanitize_rel_path(raw: &str) -> Result<PathBuf, String> {
    if raw.contains('\0') {
        return Err("Archive entry contains NUL byte".into());
    }
    let normalized = raw.replace('\\', "/");
    if normalized.starts_with('/') {
        return Err(format!("Blocked absolute archive path: {raw}"));
    }
    let bytes = normalized.as_bytes();
    if bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' {
        return Err(format!("Blocked drive-qualified archive path: {raw}"));
    }
    let mut out = PathBuf::new();
    for seg in normalized.split('/') {
        if seg.is_empty() || seg == "." {
            continue;
        }
        if seg == ".." {
            return Err(format!("Blocked path traversal in archive entry: {raw}"));
        }
        if seg.chars().any(|c| c.is_control()) {
            return Err(format!(
                "Blocked control characters in archive entry: {raw}"
            ));
        }
        out.push(seg);
    }
    if out.as_os_str().is_empty() {
        return Err("Empty archive entry path".into());
    }
    for comp in out.components() {
        if !matches!(comp, Component::Normal(_)) {
            return Err(format!("Unsafe path component in archive entry: {raw}"));
        }
    }
    Ok(out)
}

fn check_cancel(cancel: Option<&AtomicBool>) -> Result<(), String> {
    if cancel.is_some_and(|c| c.load(Ordering::Relaxed)) {
        Err("Installation cancelled".into())
    } else {
        Ok(())
    }
}

fn copy_bounded<R: Read>(
    mut reader: R,
    out_path: &Path,
    remaining_budget: u64,
) -> Result<u64, String> {
    let limit = remaining_budget.min(MAX_SINGLE_FILE_BYTES);
    let mut out = File::create(out_path)
        .map_err(|e| format!("Failed to create {}: {e}", out_path.display()))?;
    let mut buf = [0u8; 32 * 1024];
    let mut written = 0u64;
    loop {
        let n = reader
            .read(&mut buf)
            .map_err(|e| format!("Failed reading archive stream: {e}"))?;
        if n == 0 {
            break;
        }
        written = written.saturating_add(n as u64);
        if written > limit {
            return Err(format!(
                "Archive aborted: extracted size exceeded safety limit ({} MiB)",
                MAX_TOTAL_EXTRACT_BYTES / (1024 * 1024)
            ));
        }
        std::io::Write::write_all(&mut out, &buf[..n])
            .map_err(|e| format!("Failed writing {}: {e}", out_path.display()))?;
    }
    Ok(written)
}

/// Safely extracts `archive` (`kind`) into `dest`, enforcing path, link, entry-count, and size limits.
pub fn extract_archive_safely(
    archive: &Path,
    kind: ArchiveKind,
    dest: &Path,
    cancel: Option<&AtomicBool>,
    progress: &mut dyn FnMut(usize, usize, &str),
) -> Result<ArchiveSummary, String> {
    std::fs::create_dir_all(dest)
        .map_err(|e| format!("Could not prepare staging directory: {e}"))?;
    match kind {
        ArchiveKind::Zip => extract_zip(archive, dest, cancel, progress),
        ArchiveKind::Tar => {
            let f = File::open(archive)
                .map_err(|e| format!("Could not open {}: {e}", archive.display()))?;
            extract_tar(BufReader::new(f), dest, cancel, progress)
        }
        ArchiveKind::TarGz => {
            let f = File::open(archive)
                .map_err(|e| format!("Could not open {}: {e}", archive.display()))?;
            let gz = flate2::read::GzDecoder::new(BufReader::new(f));
            extract_tar(BufReader::new(gz), dest, cancel, progress)
        }
        ArchiveKind::TarZst => {
            let f = File::open(archive)
                .map_err(|e| format!("Could not open {}: {e}", archive.display()))?;
            let dec = zstd::stream::read::Decoder::new(BufReader::new(f))
                .map_err(|e| format!("Invalid zstd stream in {}: {e}", archive.display()))?;
            extract_tar(BufReader::new(dec), dest, cancel, progress)
        }
    }
}

fn extract_zip(
    path: &Path,
    dest: &Path,
    cancel: Option<&AtomicBool>,
    progress: &mut dyn FnMut(usize, usize, &str),
) -> Result<ArchiveSummary, String> {
    let f = File::open(path).map_err(|e| format!("Could not open {}: {e}", path.display()))?;
    let mut zip = zip::ZipArchive::new(BufReader::new(f))
        .map_err(|e| format!("Invalid or corrupted ZIP archive {}: {e}", path.display()))?;
    let total = zip.len();
    if total > MAX_ARCHIVE_ENTRIES {
        return Err(format!(
            "ZIP archive has too many entries ({total} > {MAX_ARCHIVE_ENTRIES})"
        ));
    }

    let mut summary = ArchiveSummary::default();
    for i in 0..total {
        check_cancel(cancel)?;
        let mut entry = zip
            .by_index(i)
            .map_err(|e| format!("Corrupted ZIP entry #{i}: {e}"))?;
        let raw_name = entry
            .name()
            .map_err(|e| format!("Invalid ZIP filename at entry #{i}: {e}"))?
            .into_owned();
        progress(i + 1, total, &raw_name);

        if entry.is_symlink() {
            return Err(format!(
                "Blocked potentially malicious symlink inside ZIP: {raw_name}"
            ));
        }
        if entry.compressed_size() > 0
            && entry.size() > BOMB_MIN_UNCOMPRESSED
            && entry.size() / entry.compressed_size() > BOMB_RATIO_LIMIT
        {
            return Err(format!(
                "Blocked suspected ZIP decompression bomb on entry: {raw_name}"
            ));
        }
        if entry.size() > MAX_SINGLE_FILE_BYTES {
            return Err(format!("ZIP entry exceeds maximum file size: {raw_name}"));
        }

        let trimmed = raw_name.trim_end_matches(['/', '\\']);
        if trimmed.is_empty() || trimmed == "." {
            continue;
        }
        let rel = sanitize_rel_path(trimmed)?;
        let out_path = dest.join(&rel);

        if entry.is_dir() {
            std::fs::create_dir_all(&out_path)
                .map_err(|e| format!("Could not create directory {}: {e}", out_path.display()))?;
            continue;
        }

        if let Some(parent) = out_path.parent() {
            std::fs::create_dir_all(parent)
                .map_err(|e| format!("Could not create directory {}: {e}", parent.display()))?;
        }
        if is_suspicious_payload_name(&raw_name) {
            summary
                .suspicious_files
                .push(rel.to_string_lossy().into_owned());
        }
        let remaining = MAX_TOTAL_EXTRACT_BYTES.saturating_sub(summary.bytes_extracted);
        let written = copy_bounded(&mut entry, &out_path, remaining)?;
        summary.bytes_extracted = summary.bytes_extracted.saturating_add(written);
        summary.entries_extracted += 1;
    }
    Ok(summary)
}

fn parse_tar_num(field: &[u8]) -> Result<u64, String> {
    if field.first().is_some_and(|&b| b & 0x80 != 0) {
        // GNU base-256 unsigned encoding (for large files).
        if field[0] & 0x40 != 0 {
            return Err("Negative tar size is not allowed".into());
        }
        let mut val = u64::from(field[0] & 0x3F);
        for &b in &field[1..] {
            val = val
                .checked_shl(8)
                .ok_or_else(|| "Tar numeric overflow".to_string())?
                | u64::from(b);
        }
        return Ok(val);
    }
    let s = std::str::from_utf8(field)
        .unwrap_or_default()
        .trim_matches(|c: char| c == '\0' || c.is_ascii_whitespace());
    if s.is_empty() {
        return Ok(0);
    }
    u64::from_str_radix(s, 8).map_err(|_| format!("Invalid tar octal number: {s:?}"))
}

fn tar_cstr(bytes: &[u8]) -> String {
    let end = bytes.iter().position(|&b| b == 0).unwrap_or(bytes.len());
    String::from_utf8_lossy(&bytes[..end]).into_owned()
}

fn verify_tar_checksum(hdr: &[u8; 512]) -> bool {
    let Ok(expected) = parse_tar_num(&hdr[148..156]) else {
        return false;
    };
    let mut unsigned_sum = 0u64;
    let mut signed_sum = 0i64;
    for (idx, &b) in hdr.iter().enumerate() {
        let v = if (148..156).contains(&idx) { b' ' } else { b };
        unsigned_sum += u64::from(v);
        signed_sum += i64::from(v as i8);
    }
    expected == unsigned_sum || expected as i64 == signed_sum
}

fn parse_pax_path_and_size(data: &[u8]) -> (Option<String>, Option<u64>) {
    let text = String::from_utf8_lossy(data);
    let mut path = None;
    let mut size = None;
    for line in text.lines() {
        if let Some((_, kv)) = line.split_once(' ')
            && let Some((k, v)) = kv.split_once('=')
        {
            if k == "path" {
                path = Some(v.to_string());
            } else if k == "size"
                && let Ok(sz) = v.parse::<u64>()
            {
                size = Some(sz);
            }
        }
    }
    (path, size)
}

fn read_exact_or_eof<R: Read>(r: &mut R, buf: &mut [u8]) -> Result<bool, String> {
    let mut off = 0;
    while off < buf.len() {
        match r.read(&mut buf[off..]) {
            Ok(0) if off == 0 => return Ok(false),
            Ok(0) => return Err("Unexpected end of tar archive".into()),
            Ok(n) => off += n,
            Err(e) => return Err(format!("Failed reading tar archive: {e}")),
        }
    }
    Ok(true)
}

fn extract_tar<R: Read>(
    mut reader: R,
    dest: &Path,
    cancel: Option<&AtomicBool>,
    progress: &mut dyn FnMut(usize, usize, &str),
) -> Result<ArchiveSummary, String> {
    let mut summary = ArchiveSummary::default();
    let mut hdr = [0u8; 512];
    let mut zero_blocks = 0u8;
    let mut gnu_longname: Option<String> = None;
    let mut pax_path: Option<String> = None;
    let mut pax_size: Option<u64> = None;
    let mut seen_entries = 0usize;

    while read_exact_or_eof(&mut reader, &mut hdr)? {
        check_cancel(cancel)?;
        if hdr.iter().all(|&b| b == 0) {
            zero_blocks += 1;
            if zero_blocks >= 2 {
                break;
            }
            continue;
        }
        zero_blocks = 0;
        if !verify_tar_checksum(&hdr) {
            return Err("Corrupted tar header checksum".into());
        }
        seen_entries += 1;
        if seen_entries > MAX_ARCHIVE_ENTRIES {
            return Err(format!(
                "TAR archive exceeds maximum entries ({MAX_ARCHIVE_ENTRIES})"
            ));
        }

        let typeflag = hdr[156];
        let mut size = parse_tar_num(&hdr[124..136])?;
        if let Some(ps) = pax_size.take() {
            size = ps;
        }
        let pad = (512 - (size % 512)) % 512;

        // Handle GNU LongName ('L') and PAX extended header ('x'/'g').
        if typeflag == b'L' || typeflag == b'x' || typeflag == b'g' {
            if size > 1024 * 1024 {
                return Err("Oversized tar metadata header".into());
            }
            let mut meta = vec![0u8; size as usize];
            if !meta.is_empty() {
                reader
                    .read_exact(&mut meta)
                    .map_err(|e| format!("Failed reading tar metadata: {e}"))?;
            }
            if pad > 0 {
                let mut skip = [0u8; 512];
                reader
                    .read_exact(&mut skip[..pad as usize])
                    .map_err(|e| format!("Failed reading tar padding: {e}"))?;
            }
            if typeflag == b'L' {
                gnu_longname = Some(tar_cstr(&meta));
            } else if typeflag == b'x' {
                let (p, s) = parse_pax_path_and_size(&meta);
                if p.is_some() {
                    pax_path = p;
                }
                if s.is_some() {
                    pax_size = s;
                }
            }
            continue;
        }
        if typeflag == b'K' {
            // GNU LongLink - drain and reject/skip cleanly if followed by a link entry.
            let mut skip = vec![0u8; (size + pad) as usize];
            if !skip.is_empty() {
                reader
                    .read_exact(&mut skip)
                    .map_err(|e| format!("Failed reading tar longlink: {e}"))?;
            }
            continue;
        }

        let raw_name = if let Some(p) = pax_path.take().or_else(|| gnu_longname.take()) {
            p
        } else {
            let name = tar_cstr(&hdr[0..100]);
            let prefix = tar_cstr(&hdr[345..500]);
            if prefix.is_empty() {
                name
            } else {
                format!("{prefix}/{name}")
            }
        };
        progress(seen_entries, 0, &raw_name);

        if matches!(typeflag, b'1' | b'2' | b'3' | b'4' | b'6') {
            return Err(format!(
                "Blocked unsafe link or special entry in tar archive: {raw_name}"
            ));
        }

        let trimmed = raw_name.trim_end_matches('/');
        if trimmed.is_empty() || trimmed == "." {
            if size + pad > 0 {
                std::io::copy(&mut reader.by_ref().take(size + pad), &mut std::io::sink())
                    .map_err(|e| format!("Failed skipping tar entry: {e}"))?;
            }
            continue;
        }
        let rel = sanitize_rel_path(trimmed)?;
        let out_path = dest.join(&rel);

        if typeflag == b'5' || raw_name.ends_with('/') {
            std::fs::create_dir_all(&out_path)
                .map_err(|e| format!("Could not create directory {}: {e}", out_path.display()))?;
            if size + pad > 0 {
                std::io::copy(&mut reader.by_ref().take(size + pad), &mut std::io::sink())
                    .map_err(|e| format!("Failed skipping tar dir payload: {e}"))?;
            }
            continue;
        }

        if typeflag != b'0' && typeflag != 0 {
            if size + pad > 0 {
                std::io::copy(&mut reader.by_ref().take(size + pad), &mut std::io::sink())
                    .map_err(|e| format!("Failed skipping unsupported tar entry: {e}"))?;
            }
            continue;
        }

        if size > MAX_SINGLE_FILE_BYTES {
            return Err(format!("Tar entry exceeds maximum file size: {raw_name}"));
        }
        if summary.bytes_extracted.saturating_add(size) > MAX_TOTAL_EXTRACT_BYTES {
            return Err("Tar archive exceeds maximum total extracted size".into());
        }

        if let Some(parent) = out_path.parent() {
            std::fs::create_dir_all(parent)
                .map_err(|e| format!("Could not create directory {}: {e}", parent.display()))?;
        }
        if is_suspicious_payload_name(&raw_name) {
            summary
                .suspicious_files
                .push(rel.to_string_lossy().into_owned());
        }
        let remaining = MAX_TOTAL_EXTRACT_BYTES.saturating_sub(summary.bytes_extracted);
        let written = copy_bounded(reader.by_ref().take(size), &out_path, remaining)?;
        if pad > 0 {
            let mut pad_buf = [0u8; 512];
            reader
                .read_exact(&mut pad_buf[..pad as usize])
                .map_err(|e| format!("Failed reading tar padding: {e}"))?;
        }
        summary.bytes_extracted = summary.bytes_extracted.saturating_add(written);
        summary.entries_extracted += 1;
    }

    Ok(summary)
}
