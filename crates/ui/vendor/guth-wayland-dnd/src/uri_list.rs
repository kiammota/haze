//! `text/uri-list` (RFC 2483) for local files.

use std::path::{Path, PathBuf};

const DRAG_PATH_LIMIT: usize = crate::FILE_TRANSFER_PATH_LIMIT;
const DRAG_URI_LIST_BYTES_LIMIT: usize = crate::FILE_TRANSFER_BYTES_LIMIT;
const DROP_PATH_LIMIT: usize = crate::FILE_TRANSFER_PATH_LIMIT;
const DROP_URI_LIST_BYTES_LIMIT: usize = crate::FILE_TRANSFER_BYTES_LIMIT;

/// Encode a bounded outgoing file drag using the same limits as Guth's X11 source.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub fn encode_drag(paths: &[PathBuf]) -> Result<Vec<u8>, String> {
    if paths.is_empty() || paths.len() > DRAG_PATH_LIMIT {
        return Err(format!("drag must contain between 1 and {DRAG_PATH_LIMIT} paths"));
    }

    let mut output = Vec::new();
    for path in paths {
        if !path.is_absolute() {
            return Err("all drag paths must be absolute".to_string());
        }
        append_drag_path(&mut output, path)?;
    }
    Ok(output)
}

#[cfg(unix)]
fn append_drag_path(output: &mut Vec<u8>, path: &Path) -> Result<(), String> {
    use std::os::unix::ffi::OsStrExt;
    append_drag_path_bytes(output, path.as_os_str().as_bytes())
}

#[cfg(not(unix))]
fn append_drag_path(output: &mut Vec<u8>, path: &Path) -> Result<(), String> {
    append_drag_path_bytes(output, path.to_string_lossy().as_bytes())
}

fn append_drag_path_bytes(output: &mut Vec<u8>, bytes: &[u8]) -> Result<(), String> {
    const HEX: &[u8; 16] = b"0123456789ABCDEF";
    if bytes.contains(&0) {
        return Err("file path contains NUL".into());
    }
    if output.len().saturating_add(b"file://".len()).saturating_add(2) > DRAG_URI_LIST_BYTES_LIMIT {
        return Err("drag URI list exceeds the supported size".to_string());
    }
    output.extend_from_slice(b"file://");
    for byte in bytes {
        let encoded_len = if byte.is_ascii_alphanumeric() || b"-._~/".contains(byte) { 1 } else { 3 };
        if output.len().saturating_add(encoded_len).saturating_add(2) > DRAG_URI_LIST_BYTES_LIMIT {
            return Err("drag URI list exceeds the supported size".to_string());
        }
        if encoded_len == 1 {
            output.push(*byte);
        } else {
            output.push(b'%');
            output.push(HEX[usize::from(*byte >> 4)]);
            output.push(HEX[usize::from(*byte & 0x0f)]);
        }
    }
    output.extend_from_slice(b"\r\n");
    Ok(())
}

/// Decode a complete local file list, rejecting unsupported or malformed lines.
/// A partial list must never be used to choose or confirm a Move.
pub fn decode_local_files(data: &[u8]) -> Result<Vec<PathBuf>, String> {
    if data.is_empty() || data.len() > DROP_URI_LIST_BYTES_LIMIT {
        return Err("file URI list is empty or exceeds the supported size".to_string());
    }

    let mut paths = Vec::new();
    for line in data.split(|byte| *byte == b'\n') {
        let line = line.strip_suffix(b"\r").unwrap_or(line);
        if line.is_empty() || line.starts_with(b"#") {
            continue;
        }
        let Some(uri_path) = line.strip_prefix(b"file://") else {
            return Err("file URI list contains a nonlocal URI".to_string());
        };
        let uri_path = if uri_path.starts_with(b"/") {
            uri_path.to_vec()
        } else if uri_path.len() >= b"localhost/".len()
            && uri_path[..b"localhost/".len()].eq_ignore_ascii_case(b"localhost/")
        {
            let mut local_path = Vec::with_capacity(uri_path.len() - b"localhost".len());
            local_path.push(b'/');
            local_path.extend_from_slice(&uri_path[b"localhost/".len()..]);
            local_path
        } else {
            return Err("file URI list contains a remote file URI".to_string());
        };
        if uri_path.contains(&b'?') || uri_path.contains(&b'#') || uri_path.contains(&0) {
            return Err("file URI contains an unsupported query, fragment, or NUL byte".to_string());
        }

        let mut decoded = Vec::with_capacity(uri_path.len());
        let mut index = 0;
        while index < uri_path.len() {
            if uri_path[index] == b'%' {
                let escape = uri_path
                    .get(index + 1..index + 3)
                    .ok_or_else(|| "file URI contains an incomplete escape".to_string())?;
                let escape = std::str::from_utf8(escape)
                    .ok()
                    .and_then(|escape| u8::from_str_radix(escape, 16).ok())
                    .ok_or_else(|| "file URI contains an invalid escape".to_string())?;
                if escape == 0 {
                    return Err("file URI contains an encoded NUL byte".to_string());
                }
                decoded.push(escape);
                index += 3;
            } else {
                decoded.push(uri_path[index]);
                index += 1;
            }
        }
        #[cfg(unix)]
        let path: PathBuf = {
            use std::os::unix::ffi::OsStringExt;
            std::ffi::OsString::from_vec(decoded).into()
        };
        #[cfg(not(unix))]
        let path: PathBuf =
            String::from_utf8(decoded).map_err(|_| "file URI path is not valid UTF-8".to_string())?.into();
        if !path.is_absolute() {
            return Err("file URI list contains a relative path".to_string());
        }
        paths.push(path);
        if paths.len() > DROP_PATH_LIMIT {
            return Err(format!("file URI list supports at most {DROP_PATH_LIMIT} paths"));
        }
    }

    if paths.is_empty() {
        return Err("file URI list does not contain local files".to_string());
    }
    Ok(paths)
}
