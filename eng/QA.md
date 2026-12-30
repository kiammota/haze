# Haze QA

## Overview

This guide describes native window smoke tests and reproducible performance checks for Haze.

## Native window smoke tests

On Linux, install Xvfb, Weston, the X11 and Wayland libraries, and the normal Rust build dependencies. Run
`python -m eng.scripts.validation.linux_backends`. The script starts private virtual displays, checks the backend reported by a real
window, presents a buffer, exercises cursor changes, and checks X11 confinement and release. It also checks the X11
retry while Wayland is available. It never connects to the existing desktop. CI runs this on Linux.

The underlying test can be opted into on a machine with a usable desktop by setting `HAZE_QA_BACKEND` to `x11`,
`wayland`, `windows`, or `macos`, then running `cargo test --locked -p shell --test platform_smoke`. Without that
variable the test skips window creation. A headless Weston instance may have no seat, so this does not establish
physical pointer appearance or compositor-specific behavior on Hyprland. Windows and macOS CI compile and run the
ordinary tests, but do not run this opt-in window test.

## Benchmarks

Run the offscreen Playlist benchmark and optionally open and render existing HZ or FLP projects.

```text
python -m eng.scripts.benchmark.bench --output artifacts/qa-before.json --project /path/to/song.hz --project /path/to/song.flp
python -m eng.scripts.benchmark.bench --output artifacts/qa-after.json --project /path/to/song.hz --project /path/to/song.flp --baseline artifacts/qa-before.json
python -m unittest discover -s eng/tests -p "test_*.py"
python -m eng.scripts.benchmark.bench --output artifacts/qa-playback.json --playback --repeat 1
```

The runner builds the app test executable before timing. Each case runs three times by default and reports medians,
raw samples, commit, host, toolchain, and project hashes. Use the same machine, projects and external sample files for
comparisons. `--repeat`, `--audio-seconds`, `--timeout` and `--threshold` control the run. A baseline with a different
configuration is rejected. A regression beyond the relative threshold and a small noise floor returns exit code 1.
The report is still written. Use dedicated hardware and repeated runs before treating a difference as conclusive.

Playlist timings cover offscreen CPU painting and input for 20,000 clips. Project opening reports dispatch, first
loaded state, settled time and longest tick or paint. Audio metrics render through the engine at 48 kHz without a
physical device. The runner samples the test process's peak RSS, threads and handles where supported. Linux CPU time
includes reaped children. Windows CPU time is read from the process. macOS reports sampled RSS only. These metrics
do not include GPU utilization, presentation pacing, or real device latency.

`--playback` additionally measures Play to a nonzero master signal after idle on the 48 kHz, 256-frame simulated device.
It reports the median, nearest-rank 95th percentile, maximum and underruns across eight starts per run. The transport
is prepared before the first start and reused for subsequent starts. Physical device and acoustic latency require
loopback measurement.

For native frame timing, set `OS_FRAMES` to a file when running Haze in a separate, authorized desktop session. The
`eng.scripts.profiling.resources` and `eng.scripts.benchmark.play_stop` capture process metrics and optional Windows GPU counters.
Missing GPU counters are unavailable measurements. Use `eng.scripts.validation.runtime_stress` for control-plane
stability checks. Native Wayland/X11 smoke tests use software presentation and do not measure GPU performance.

To sample memory during playback of a light project, build the release executable and run
`python -m eng.scripts.benchmark.play_stop --project path/to/light.hz --resident-limit-mib 3072 --no-gpu`.
The output includes `process.csv` and `memory-summary.json`. The limit applies to sampled process-tree resident memory,
including helpers. Shared pages can be counted more than once and short peaks between samples can be missed. The example
budget leaves room for the operating system on a 4 GiB machine, but this measurement alone does not validate a 4 GiB
system. Repeat on a constrained system with representative projects and plugins for that gate.
