# Releasing Haze

## Overview

Haze is released by [.github/workflows/release.yml](../.github/workflows/release.yml) on two channels. Each
build updates itself on its own channel. A build from source has no channel and never updates itself.

| Channel | Made by | Version | GitHub release |
|---|---|---|---|
| Nightly | Every night at 04:00 UTC from `main`, once turned on, if `main` moved since the last nightly; or by hand (Actions ▸ Release ▸ Run workflow, with *force* to build one anyway) | Dated: `YEAR.MONTH.DAY.N` (UTC, no zero padding, `N` counts that day's nightlies from 1), e.g. `2026.11.7.1` | Pre-release `nightly-2026.11.7.1`; the pre-release `nightly` holds `nightly.json`, pointing at the newest. The newest 14 are kept |
| Tagged | Pushing a tag `vMAJOR.MINOR.PATCH` on `main` | Semantic: the workspace's `version` in `Cargo.toml`, which the tag must match, e.g. `0.1.0` | Release `v0.1.0`, holding `stable.json`; GitHub's *latest* release |

**A tagged release with major version 0 is an alpha.** The tag has no `alpha` in it: `v0.1.0`, `v0.1.1` and `v0.2.0` are
alphas, and `v1.0.0` is the first stable release. Haze, the diagnostics and the release's title say which it is
([version.rs](../crates/project/session/src/version.rs)), and installed alphas update on to the first stable release like any
other newer version. Alphas are not marked as pre-releases on GitHub, because the updater finds the newest one as
GitHub's *latest* release. In the workflow and the manifest the channel is called `stable`, alphas included.

Each release has:

- `Haze.exe` (a nightly: `HazeNightly.exe`)
- `Haze.AppImage` (a nightly: `HazeNightly.AppImage`), built on Ubuntu 22.04 by [eng/scripts/package/appimage.py](../eng/scripts/package/appimage.py)
- `Haze-<version>-macos-aarch64.zip`, holding `Haze.app` (a nightly: `Haze-Nightly-macOS-arm64.zip`,
  holding `Haze Nightly.app`), signed ad hoc and not notarized
- `Haze-Plugins-<version>-<platform>.zip` (a nightly: `Haze-Nightly-Plugins-<Windows-x64|Linux-x64|macOS-arm64>.zip`):
  the VST3 and CLAP plugins for other DAWs, with a `README.txt` on where they go
- the installers, for a first install ([installers.md](installers.md)): `Haze.msi`
  (a nightly: `HazeNightly.msi`), built by
  [eng/scripts/package/msi.py](../eng/scripts/package/msi.py) with the plugins in them; and `Haze.dmg`
  (`HazeNightly.dmg`), built by [eng/scripts/package/dmg.py](../eng/scripts/package/dmg.py). The updater never uses them
- `nightly.json` or `stable.json`, and its minisign signature (`.minisig`)
- `LICENSE` and `THIRD-PARTY-NOTICES.txt`

The build jobs name the files as above for a stable release; the publish job gives a nightly's zips their names
([eng/scripts/release/names.py](../eng/scripts/release/names.py)), which the manifest and the release notes use too.

The `.exe` and the AppImage have no version in their names: an update replaces the file in place, keeping its name, so
shortcuts to it never break. The release's title and Haze itself say which version it is.

The release notes use [eng/packaging/release-notes.md](../eng/packaging/release-notes.md) for installation guidance.
The release workflow adds a user summary and sections for features, improvements, fixes, audio, plugins, performance,
breaking changes and technical changes. The [notes generator](../eng/scripts/release/notes.py) reads commit messages
since the previous tag, including direct pushes, and links commits and PR numbers when present. Conventional Commit
types and scopes determine the sections. Without a previous tag, the notes describe the candidate commit only.
The signed manifest retains its existing list of change titles for updater compatibility.

## Nightly build identity

With `HAZE_CHANNEL=nightly`, a build has the Nightly logo and its own name, Haze Nightly, so that it can sit
beside a tagged release on one computer: the two share the user folder (settings, projects), but keep their updates
apart.

| Where | What changes | Made from |
|---|---|---|
| Windows | The `.exe`'s file name, icon and version resource, the window's title | `assets/haze-nightly.ico` |
| Linux | The AppImage's file name, desktop entry and icon, the window's app id and icon | `assets/haze-nightly.png` |
| macOS | The app's name, identifier and icon | `assets/haze-nightly.car` and `.icns` |
| Startup splash | The moon, its craters, the night sky and the stars | `crate::logo`'s `NIGHTLY_*`, [logo.rs](../crates/project/session/src/logo.rs) |

All of these are in `crates/ui/app/assets` and are committed, so a build needs no tools to make them. To change them,
edit the sources in `assets/logo`, then regenerate:

- `icon-lemon-nightly.png` (edited in `icon-lemon-nightly.pdn`, Paint.NET) and `logo-colored-lemon-nightly.svg`:
  `python -m eng.scripts.assets.logo`, which needs Pillow.
- `macOS-nightly.icon`, which has its own copy of the SVG: `python -m eng.scripts.assets.macos_icon --nightly`, on macOS with Xcode 26.

## How a build updates itself

The workflow builds `haze-updater` ([crates/updater](../crates/updater)) first. It then builds Haze with
these environment variables set:

- `HAZE_CHANNEL` and `HAZE_VERSION`: [crates/project/session/src/version.rs](../crates/project/session/src/version.rs)
- `HAZE_UPDATER`: the updater, which the program carries inside itself (`build.rs`)
- `HAZE_UPDATE_KEY`: the public key the updater checks manifests with
- `HAZE_RELEASES_URL`: the repository's release endpoint, embedded in the updater

At start, Haze writes the updater to `<user folder>/Updates/<channel>` and runs it there. The updater reads the
channel's manifest:

- nightly: `releases/download/nightly/nightly.json`
- tagged: `releases/latest/download/stable.json`

It checks the manifest's signature and compares versions: dated with dated, semantic with semantic, and never accepts an
older version. If there is a newer version, it downloads this platform's file and checks its size and SHA-256. Haze
then offers the update. If the user installs it, Haze closes and the updater replaces the `.exe`, the
AppImage (`$APPIMAGE`) or the `.app`, then starts the new version. The next start reports how it went. The
module docs in [update.rs](../crates/ui/app/src/update.rs) and the updater's `main.rs` have the details.

A copy that can't replace itself says so and doesn't offer the update:

- a Linux build not run from its AppImage
- a macOS app run from where it was downloaded (macOS runs it from a read-only copy)
- a program in a folder the user can't write to

To try an update against a server of your own, set `HAZE_UPDATE_BASE` to its releases URL. The manifest must
still be signed with the release key. `HAZE_NO_UPDATE_CHECK=1` turns off the check at start.

## Initial release setup

Merging the workflow publishes nothing: its schedule stays off, and a run by hand refuses to start without the signing
key. In this order:

### 1. The signing key

Manifests are signed with [minisign](https://jedisct1.github.io/minisign/) (Windows: `winget install jedisct1.minisign`).
Make a key pair without a password; the GitHub secret store protects it:

```bash
minisign -G -W -p haze-update.pub -s haze-update.key
gh secret set MINISIGN_SECRET_KEY < haze-update.key
gh variable set MINISIGN_PUBLIC_KEY --body "$(tail -n1 haze-update.pub)"
```

Keep `haze-update.key` somewhere safe and offline, and don't commit it. Every installed copy trusts only this
key. If the key is lost or replaced, the copies already out there can't verify new manifests, and their users have to
download a new build by hand. The workflow refuses to run without both settings, and it checks each signature against
the public key before publishing.

### 2. Build a candidate

A dry run builds, packages and signs everything, then keeps the files as the run's artifacts instead of publishing them.
Nothing is created on the releases page. Rehearse a nightly and a tag (the tag must match `Cargo.toml`, and need not
exist):

```bash
gh workflow run release.yml -f dry_run=true
```

```bash
gh workflow run release.yml -f dry_run=true -f rehearse_tag=v0.1.0
```

The dry run uploads a signed `release-candidate-<version>` artifact. A rehearsed build can't update itself, as there
is no release for it to find yet. For a tagged candidate, rehearse the tag on the same commit that will be tagged.

### 3. Validate the candidate

The [engineering validation workflow](../.github/workflows/eng-validation.yml) requires dedicated self-hosted
Windows x64, Linux x64, macOS ARM64 and macOS x64 runners with the `haze-validation` label. Native window tests
need an interactive test desktop. Linux needs Xvfb and Weston. The Linux `haze-release-validation` runner
also needs minisign, GitHub CLI and a directory configured in `HAZE_VALIDATION_INPUTS`.

That directory must contain `project.hz`, `project.flp` with their media, a licensed `vst2-plugin.so`, and
`gpu.json` with its source CSV from a native measurement on the exact commit. Configure
`MINISIGN_PUBLIC_KEY` on the validation environment. See [engineering instructions](../eng/README.md) for the
GPU evidence format. Protect the `release-validation` environment and use dedicated runners.

Run the validation workflow on the candidate's commit, supplying the channel, version and dry-run workflow run ID.
It runs full native checks, verifies the candidate and uploads the exact validated downloads and their hashes.
For a final tagged release, the publication workflow finds the successful validation run for that commit and
version, verifies the report and hashes, and promotes those signed downloads without rebuilding them. It also
requires successful Linux, Windows and macOS CI for the exact commit on `main`. Missing evidence blocks a final
release. A release candidate can use hosted platform validation when dedicated hardware is unavailable. Its notes
must include the specific remaining blocker from `eng/packaging/rc-blocker.md`.

### 4. Publish the first nightly and turn the schedule on

```bash
gh workflow run release.yml
```

```bash
gh variable set NIGHTLIES --body on
```

The release must have matching validation for its commit and version. A scheduled nightly without a matching
validated candidate will fail closed. The website's download buttons come alive at its next rebuild, 05:30 UTC each night.

### 5. Try an update on each platform

An update needs two builds. With the first nightly installed on each system, publish a second by hand with *force*, and
check that each one offers it, installs it and starts again.

## Making a tagged release

1. Set `version` under `[workspace.package]` in `Cargo.toml`, e.g. `0.1.0`, run `cargo check` so that `Cargo.lock`
   follows, and merge it.
2. Build and validate the tagged candidate from the merge commit as described above.
3. Tag the merge commit and push the tag:

   ```bash
   git switch main && git pull && git tag v0.1.0 && git push origin v0.1.0
   ```

The workflow accepts `vMAJOR.MINOR.PATCH` and `vMAJOR.MINOR.PATCH-rc.N` tags that match `Cargo.toml` and are on
`main`. Release candidates are marked as GitHub pre-releases and do not replace the latest stable release.

Once the first alpha is out, nightlies and builds from source stop being "pre-alpha": change `stage_of` in
[version.rs](../crates/project/session/src/version.rs).

## Testing release scripts

`python -m unittest discover -s eng/tests -p "test_*.py"` tests the release plan and manifest without building
anything, and CI runs it. CI also
checks that a nightly's and a tagged release's settings compile on every platform.
