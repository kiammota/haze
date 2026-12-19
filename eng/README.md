# Haze engineering

## Overview

Run the engineering CLI from the repository root with Python 3.11 or newer. CI uses Python 3.12. Rust, native SDKs and platform libraries are required for the corresponding builds. Run `python -m eng doctor` to inspect the host.

## Build and test

```sh
python -m eng doctor --report artifacts/doctor.json
python -m eng build --check -p app -p shell
python -m eng build --release -p haze --jobs 2
python -m eng build --workspace --all-targets
python -m eng test --suite python
python -m eng test --suite rust -p dsp --filter wavetable
python -m eng clean
python -m eng clean --execute
```

Builds use Cargo's locked dependencies. `--target` selects an installed Rust target and still requires that target's native SDK and linker. `doctor --strict` also checks native tools. `clean` previews removal of engineering reports. Add `--cargo` to include Cargo output, and `--execute` to perform the removal. Build and test commands accept `--timeout` and `--report`. Logs and per-step JSON reports are under `artifacts/eng`.

## Validation

```sh
python -m eng validate --profile quick
python -m eng validate --profile standard
python -m eng validate --profile full --native-window --report artifacts/full.json
python -m eng validate --profile release --plan
python -m eng release verify --project /path/song.hz --project /path/song.flp --executable /path/haze --vst2 /path/plugin --evidence /path/native-reports --gpu-report /path/gpu.json --artifacts /path/dist --channel stable --version 1.0.0 --report artifacts/release.json
python -m eng release stage --report artifacts/release.json --candidate /path/dist --output /path/staged --commit SHA --channel stable --version 1.0.0
python -m eng release gate --report /path/staged/release.json --artifacts /path/staged/dist --commit SHA --channel stable --version 1.0.0
```

Quick checks formatting, Python syntax and tests, and the Haze build. Standard checks the workspace and project tests. Full adds Clippy, plugin bundles and host tests, all Rust tests, notices and source headers. Run `cargo fetch --locked` before the offline notices check. Native window tests run only with `--native-window` on a dedicated test desktop. Linux uses private Xvfb and Weston displays. Windows and macOS create a real window.

Release also exercises real HZ and FLP projects, offline audio rendering, playback latency on a simulated device, runtime stress and a VST2 fixture. Supply clean full-profile reports for Windows x64, Linux x64, macOS ARM64 and macOS x64 for the same commit. GPU evidence must include measured idle and playback samples. A missing fixture, native tool or report blocks release. Physical audio latency and compositor-specific behavior require separate native testing. Reports distinguish passed, failed, blocked and not-run steps.

The snapshot in [baselines/watermark-93ac36c.txt](baselines/watermark-93ac36c.txt) records 230 pre-existing missing source headers. The validator still reports every missing header. Formatting also has pre-existing differences. These failures block full and release validation until their owners resolve them.

## Benchmarks and profiling

```sh
python -m eng benchmark --output artifacts/bench.json --project /path/song.hz --project /path/song.flp
python -m eng profile playback --executable /path/haze --stress-iterations 20 --no-gpu
python -m eng profile resources --executable /path/haze --headless --no-gpu
python -m eng.scripts.profiling.gpu_evidence record --csv /path/process.csv --output /path/gpu.json
```

Benchmarks use isolated profiles. Compare baselines on the same machine and configuration. GPU counters may be unavailable. GPU evidence requires a source CSV with measured utilization and dedicated memory for idle and playing phases, stored beside the report. No value is invented for an unavailable counter. See [QA.md](QA.md) for measurement limitations.

## Packaging and releases

```sh
python -m eng package plugins --install
python -m eng package app --channel nightly
python -m eng package appimage PROGRAM VERSION OUTPUT nightly
python -m eng package dmg APP OUTPUT nightly
python -m eng package msi PROGRAM VERSION stable PLUGINS OUTPUT
python -m eng package assemble --platform linux-x86_64 --channel stable --version 1.0.0 --output dist
python -m eng package integrity --directory dist --channel stable --version 1.0.0 --commit SHA
python -m eng release plan --dry-run
python -m eng release manifest --help
python -m eng.scripts.validation.notices --generate
```

Native packaging requires platform tools such as WiX, appimagetool, Xcode and Apple signing utilities. Notice generation requires `cargo-about` 0.9.3 with the CLI feature. The signature check requires minisign and `MINISIGN_PUBLIC_KEY`. Plugin builds run in a separate Cargo target directory. Set `HAZE_PYTHON` to override the Python executable used by source-run Haze to rebuild plugins. Alpha versions use the stable channel for 0.x releases. The product updater does not yet support a separate beta channel.

Release planning never publishes. A dry run builds and signs a candidate. The [engineering validation workflow](../.github/workflows/eng-validation.yml) validates it on dedicated native runners and stages the exact downloads with their hashes. Set `HAZE_VALIDATION_RUN_ID` to the successful validation run for the same commit, channel and version. Publication verifies the hashes and signature and promotes those downloads. See [release instructions](../docs/releasing.md) for runner and fixture setup.
