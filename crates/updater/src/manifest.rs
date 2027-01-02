// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! A release channel's manifest: `nightly.json` or `stable.json`, written and signed by the release workflow
//! (`.github/workflows/release.yml`), signed with minisign. It names the channel's newest build and, per platform, the
//! file to download with its size and SHA-256.
//!
//! ```json
//! { "channel": "nightly", "version": "2026.11.7.1", "commit": "0be813c5…", "date": "2026-11-07T03:12:44Z",
//!   "page": "https://github.com/OWNER/REPOSITORY/releases/tag/nightly-2026.11.7.1",
//!   "notes": ["Linux: typed notes end when their key is up", "…"],
//!   "assets": { "windows-x86_64": { "url": "https://…", "size": 52183040, "sha256": "9f2c…" }, … } }
//! ```
//!
//! Versions: a nightly is dated, `YEAR.MONTH.DAY.N` (UTC, no zero padding; `N` counts that day's nightlies from 1); a
//! tagged release (`stable`: an alpha while its major version is 0) is semantic, `MAJOR.MINOR.PATCH`. The two are never
//! compared with each other.

use std::cmp::Ordering;
use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

pub const NIGHTLY: &str = "nightly";
pub const STABLE: &str = "stable";

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Manifest {
    pub channel: String,
    pub version: String,
    #[serde(default)]
    pub commit: String,
    #[serde(default)]
    pub date: String,
    /// The release's page on GitHub.
    #[serde(default)]
    pub page: String,
    /// What changed, one line each (pull request titles).
    #[serde(default)]
    pub notes: Vec<String>,
    /// By platform (`platform()`).
    pub assets: BTreeMap<String, Asset>,
    /// Optional per-platform package variants (`installer`, `portable`, `appimage`, `archive`, `app`).
    #[serde(default)]
    pub packages: BTreeMap<String, BTreeMap<String, Asset>>,
}

impl Manifest {
    /// Selects the download asset for `platform` and an optional package `kind`.
    ///
    /// When `packages` is populated for `platform`, an explicit `kind` selects that exact variant so
    /// an installed copy never receives a portable archive or vice versa. Older manifests without
    /// `packages` fall back to `assets`.
    pub fn select_asset(&self, platform: &str, kind: Option<&str>) -> Option<&Asset> {
        if let Some(kind) = kind
            && let Some(by_kind) = self.packages.get(platform)
        {
            if let Some(asset) = by_kind.get(kind) {
                return Some(asset);
            }
            if kind == "installer" {
                return None;
            }
        }
        self.assets.get(platform)
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Asset {
    pub url: String,
    pub size: u64,
    /// Lowercase hex.
    pub sha256: String,
}

/// This build's platform, as the manifest's `assets` name it: `windows-x86_64`, `linux-x86_64`, `macos-aarch64`, ...
pub fn platform() -> String {
    format!("{}-{}", std::env::consts::OS, std::env::consts::ARCH)
}

/// Where a channel's manifest is, under the releases URL `base` (`https://github.com/<owner>/<repo>/releases`). Stable:
/// the newest release that is not a pre-release (GitHub's `latest`). Nightly: the `nightly` pre-release, which only
/// holds the manifest and is moved on by every nightly.
pub fn url(base: &str, channel: &str) -> Result<String, String> {
    let base = base.trim_end_matches('/');
    match channel {
        STABLE => Ok(format!("{base}/latest/download/{STABLE}.json")),
        NIGHTLY => Ok(format!("{base}/download/{NIGHTLY}/{NIGHTLY}.json")),
        _ => Err(format!("unknown channel {channel:?}")),
    }
}

/// The manifest in `body`, once its minisign signature `sig` checks out against the public key `key` (base64, the last
/// line of a `minisign.pub`), and it is for `channel`.
pub fn verified(body: &[u8], sig: &str, key: &str, channel: &str) -> Result<Manifest, String> {
    let key = key
        .lines()
        .map(str::trim)
        .rfind(|l| !l.is_empty())
        .unwrap_or("");
    let pk =
        minisign_verify::PublicKey::from_base64(key).map_err(|e| format!("update key: {e}"))?;
    let sig =
        minisign_verify::Signature::decode(sig).map_err(|e| format!("manifest signature: {e}"))?;
    pk.verify(body, &sig, false)
        .map_err(|e| format!("manifest signature does not match: {e}"))?;
    let m: Manifest = serde_json::from_slice(body).map_err(|e| format!("manifest: {e}"))?;
    if m.channel != channel {
        return Err(format!(
            "the manifest is for the {} channel, not {channel}",
            m.channel
        ));
    }
    Ok(m)
}

/// A nightly's dated version, `YEAR.MONTH.DAY.N`.
fn dated(v: &str) -> Option<[u32; 4]> {
    let parts: Vec<u32> = v
        .split('.')
        .map(|p| p.parse().ok())
        .collect::<Option<_>>()?;
    let [y, m, d, n] = parts[..] else { return None };
    ((1..=12).contains(&m) && (1..=31).contains(&d) && n >= 1).then_some([y, m, d, n])
}

/// `candidate` against `current` on `channel`.
pub fn compare(channel: &str, candidate: &str, current: &str) -> Result<Ordering, String> {
    match channel {
        NIGHTLY => {
            let bad = |v: &str| format!("{v:?} is not a nightly version (YEAR.MONTH.DAY.N)");
            Ok(dated(candidate)
                .ok_or_else(|| bad(candidate))?
                .cmp(&dated(current).ok_or_else(|| bad(current))?))
        }
        STABLE => {
            let parse = |v: &str| {
                let v = v.strip_prefix('v').unwrap_or(v);
                let (number, suffix) = v
                    .split_once('-')
                    .map_or((v, ""), |(number, _)| (number, &v[number.len()..]));
                // Accept older three-part releases when comparing an existing installation.
                let normalized = if number.matches('.').count() == 1 {
                    format!("{number}.0{suffix}")
                } else {
                    v.to_string()
                };
                semver::Version::parse(&normalized).map_err(|e| format!("{v:?}: {e}"))
            };
            Ok(parse(candidate)?.cmp(&parse(current)?))
        }
        _ => Err(format!("unknown channel {channel:?}")),
    }
}

/// Whether `candidate` is newer than `current` on `channel`: never a step back, so an old manifest served again is no
/// update.
pub fn newer(channel: &str, candidate: &str, current: &str) -> Result<bool, String> {
    compare(channel, candidate, current).map(|o| o == Ordering::Greater)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nightlies_compare_by_date_then_count() {
        assert!(newer(NIGHTLY, "2026.11.7.2", "2026.11.7.1").unwrap());
        assert!(
            newer(NIGHTLY, "2026.11.10.1", "2026.11.7.3").unwrap(),
            "numbers, not text"
        );
        assert!(newer(NIGHTLY, "2027.1.1.1", "2026.12.31.9").unwrap());
        assert!(!newer(NIGHTLY, "2026.11.7.1", "2026.11.7.1").unwrap());
        assert!(
            !newer(NIGHTLY, "2026.11.6.4", "2026.11.7.1").unwrap(),
            "never back"
        );
    }

    #[test]
    fn nightly_versions_have_four_parts() {
        for bad in [
            "2026.11.7",
            "2026.11.7.1.1",
            "2026.13.1.1",
            "2026.11.7.0",
            "0.0.1",
            "v2026.11.7.1",
            "",
        ] {
            assert!(compare(NIGHTLY, bad, "2026.11.7.1").is_err(), "{bad}");
        }
    }

    #[test]
    fn stable_versions_are_semantic() {
        assert!(newer(STABLE, "1.0.0", "0.9.12").unwrap());
        assert!(newer(STABLE, "1.10.0", "1.9.0").unwrap());
        assert!(
            newer(STABLE, "v1.0.1", "1.0.0").unwrap(),
            "a tag's v is allowed"
        );
        assert!(newer(STABLE, "1.0.0", "1.0.0-rc.1").unwrap());
        assert!(
            newer(STABLE, "0.1.1", "0.1.0").unwrap(),
            "from alpha to alpha"
        );
        assert!(
            newer(STABLE, "1.0.0", "0.12.3").unwrap(),
            "from an alpha on to the first stable release"
        );
        assert!(!newer(STABLE, "0.1.0", "0.1.1").unwrap(), "never back");
        assert!(!newer(STABLE, "1.0.0", "1.0.0").unwrap());
        assert!(compare(STABLE, "2026.11.7.1", "1.0.0").is_err());
    }

    #[test]
    fn calver_releases_compare_year_and_patch_numerically() {
        assert!(newer(STABLE, "27.10", "27.2").unwrap());
        assert!(newer(STABLE, "28.1", "27.99").unwrap());
        assert!(newer(STABLE, "27.1", "27.1-rc.2").unwrap());
        assert!(newer(STABLE, "27.1", "0.1.0").unwrap());
        assert!(!newer(STABLE, "27.2", "27.10").unwrap());
        assert!(compare(STABLE, "27.x", "27.1").is_err());
    }

    #[test]
    fn manifest_urls() {
        let base = "https://github.com/OWNER/REPOSITORY/releases/";
        assert_eq!(
            url(base, STABLE).unwrap(),
            "https://github.com/OWNER/REPOSITORY/releases/latest/download/stable.json"
        );
        assert_eq!(
            url(base, NIGHTLY).unwrap(),
            "https://github.com/OWNER/REPOSITORY/releases/download/nightly/nightly.json"
        );
        assert!(url(base, "beta").is_err());
    }

    /// A manifest signed with a throwaway minisign key (made for this test and thrown away; not the release key).
    const KEY: &str = "untrusted comment: minisign public key 9484D8190AEC339B\nRWSbM+wKGdiElAS2GiwBXkVnPBpD9PaiOWLGzN+oq+WYB83CjILPa8o9\n";
    const BODY: &[u8] = br#"{"channel":"nightly","version":"2026.11.7.1","assets":{"windows-x86_64":{"url":"https://example.invalid/a.exe","size":3,"sha256":"ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"}}}"#;
    const SIG: &str = "untrusted comment: signature from minisign secret key\nRUSbM+wKGdiElDICrY8GOWJV734WSJNVDHGBWZ7AD906d3OIVD8tuFJ8gvRIbwoUjMg2oFSZ/qOCAIW+nQLcvz9itQVsc0v/8gU=\ntrusted comment: haze nightly 2026.11.7.1\nHuTf8DxBusYfi78pjj8d6O0lQZUXJkoBvbuoFhZ60zVvvaBdauItcczzaiuOppQmDnN79ypPvYeMmxxfspgzBQ==\n";

    #[test]
    fn a_signed_manifest_is_read() {
        let m = verified(BODY, SIG, KEY, NIGHTLY).unwrap();
        assert_eq!(m.version, "2026.11.7.1");
        assert_eq!(m.assets["windows-x86_64"].size, 3);
        // The key alone (the line `MINISIGN_PUBLIC_KEY` holds) works as well as the whole .pub file.
        assert!(verified(BODY, SIG, KEY.lines().nth(1).unwrap(), NIGHTLY).is_ok());
    }

    #[test]
    fn a_changed_or_unsigned_manifest_is_refused() {
        let changed = String::from_utf8(BODY.to_vec())
            .unwrap()
            .replace("2026.11.7.1", "2026.11.7.2");
        assert!(verified(changed.as_bytes(), SIG, KEY, NIGHTLY).is_err());
        assert!(verified(BODY, "not a signature", KEY, NIGHTLY).is_err());
        let other_key = "RWQf6LRCGA9i53mlYecO4IzT51TGPpvWucNSCh1CBM0QTaLn73Y7GFO3";
        assert!(verified(BODY, SIG, other_key, NIGHTLY).is_err());
    }

    #[test]
    fn a_manifest_for_another_channel_is_refused() {
        assert!(
            verified(BODY, SIG, KEY, STABLE)
                .unwrap_err()
                .contains("nightly channel")
        );
    }

    #[test]
    fn selects_distinct_installer_portable_and_appimage_packages() {
        let json = br#"{
            "channel": "stable",
            "version": "1.0.0",
            "assets": {
                "windows-x86_64": {"url": "https://example.invalid/Haze-1.0.0-win-x64-portable.zip", "size": 10, "sha256": "aa"},
                "linux-x86_64": {"url": "https://example.invalid/haze-1.0.0-linux-x86_64.AppImage", "size": 20, "sha256": "bb"}
            },
            "packages": {
                "windows-x86_64": {
                    "installer": {"url": "https://example.invalid/haze-1.0.0-win-x64-setup.exe", "size": 30, "sha256": "cc"},
                    "portable": {"url": "https://example.invalid/Haze-1.0.0-win-x64-portable.zip", "size": 10, "sha256": "aa"}
                },
                "linux-x86_64": {
                    "appimage": {"url": "https://example.invalid/haze-1.0.0-linux-x86_64.AppImage", "size": 20, "sha256": "bb"},
                    "archive": {"url": "https://example.invalid/Haze-1.0.0-linux-x86_64.tar.gz", "size": 25, "sha256": "dd"}
                }
            }
        }"#;
        let m: Manifest = serde_json::from_slice(json).unwrap();
        assert!(
            m.select_asset("windows-x86_64", Some("installer"))
                .unwrap()
                .url
                .ends_with("-setup.exe")
        );
        assert!(
            m.select_asset("windows-x86_64", Some("portable"))
                .unwrap()
                .url
                .ends_with("-portable.zip")
        );
        assert!(
            m.select_asset("linux-x86_64", Some("appimage"))
                .unwrap()
                .url
                .ends_with(".AppImage")
        );
        assert!(
            m.select_asset("linux-x86_64", Some("archive"))
                .unwrap()
                .url
                .ends_with(".tar.gz")
        );
        assert_eq!(
            m.select_asset("windows-x86_64", Some("appimage")),
            m.assets.get("windows-x86_64")
        );
        let legacy: Manifest = serde_json::from_slice(BODY).unwrap();
        assert!(
            legacy
                .select_asset("windows-x86_64", Some("portable"))
                .is_some()
        );
    }
}
