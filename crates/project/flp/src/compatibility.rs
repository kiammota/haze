// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Version policy for importing external FL Studio projects.

use crate::{project, FlpFile};

/// Checks the version recorded in the FLP before interpreting its project data.
///
/// The 2026.2 family is enabled for import. Real 2026.2 project fixtures are
/// still needed to validate its layout. Native HZ files bypass this policy.
pub fn check_import_version(file: &FlpFile) -> Result<(), String> {
    let version = file
        .events()
        .find(|event| event.id == project::id::VERSION)
        .and_then(|event| event.data())
        .and_then(|bytes| std::str::from_utf8(bytes).ok())
        .map(|text| text.trim_end_matches('\0'));
    check_version(version)
}

fn check_version(version: Option<&str>) -> Result<(), String> {
    let parsed = version.and_then(|text| {
        let mut parts = text.split('.');
        let major = parts.next()?.parse::<u32>().ok()?;
        let minor = parts.next()?.parse::<u32>().ok()?;
        if !parts.all(|part| !part.is_empty() && part.bytes().all(|b| b.is_ascii_digit())) {
            return None;
        }
        let year = match major {
            0..=99 => 2000 + major,
            2000..=2099 => major,
            _ => return None,
        };
        Some((year, minor))
    });
    match parsed {
        Some((year, minor)) if (year, minor) < (2026, 2) => Err(
            "This FLP was created with an unsupported older version of FL Studio. Haze requires FL Studio 2026.2 or newer for security and compatibility reasons.".into(),
        ),
        Some((2026, 2)) => Ok(()),
        Some(_) => Err("This FLP was created with a version of FL Studio that Haze has not yet validated.".into()),
        None => Err("This FLP has a missing or unrecognized FL Studio version and cannot be imported safely.".into()),
    }
}

#[cfg(test)]
mod tests {
    use super::check_version;

    #[test]
    fn accepts_only_the_enabled_version_family() {
        for version in ["26.2", "26.2.1.1234", "2026.2.0"] {
            assert!(check_version(Some(version)).is_ok(), "{version}");
        }
        for version in ["25.2.3.5171", "26.1.7.5654", "26.0"] {
            assert!(check_version(Some(version)).unwrap_err().contains("older"));
        }
        for version in ["26.3", "27.0"] {
            assert!(
                check_version(Some(version))
                    .unwrap_err()
                    .contains("not yet validated")
            );
        }
        for version in [None, Some(""), Some("26"), Some("26.2.invalid")] {
            assert!(check_version(version).unwrap_err().contains("unrecognized"));
        }
    }
}
