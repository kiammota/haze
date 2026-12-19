# Development scripts

Run Python modules from the repository root with Python 3.10 or later. Paths supplied on the command line are relative
to the current directory. Benchmarks launch their own processes and use isolated profiles. Build a Haze executable first
with `cargo build --release -p haze`.

## Build and validation

The Cargo runner defaults to locked dependencies, two jobs and a 30-minute timeout. Logs and JSON reports are written
under `artifacts/cargo`. A timeout terminates the owned process tree and returns 124. Other Cargo exit codes propagate.

```sh
python -m scripts.build.cargo check -p app -p shell
python -m scripts.build.cargo build -p haze --jobs 2
python -m scripts.build.cargo test -p dsp --test-filter wavetable
python -m scripts.test.check --report artifacts/script-validation.json
python -m scripts.test.check --suite syntax --suite process
python -m unittest discover -s scripts/test -p "test_*.py" -v
```

Cargo options include `--workspace`, `--jobs`, `--timeout`, `--output`, `--no-default-features` and repeated
`--features`. The script checker supports `syntax`, `process` and `unit` suites. It defaults to syntax and unit
checks. Reports include status, duration and log locations. Process tests exercise failure, timeout, cleanup and
loopback control connections.

## Benchmarks

The playback benchmark uses the headless control server. It writes a CSV row for each transport phase, a Haze log, and an
isolated profile. Optional stress cycles also write diagnostics. Output directories must be empty.

```sh
python -m scripts.bench.play_stop --executable target/release/haze --stress-iterations 20 --no-gpu
python -m scripts.bench.play_stop --executable C:/build/haze.exe --output artifacts/run-1 --port 17892
python -m scripts.bench.resources --executable target/release/haze --output artifacts/resources-1 --headless --no-gpu
```

Use `--help` for timing, project, settings and control options. Resource sampling records CPU over an interval and
process-tree memory, threads and handles when available. GPU counters are optional on Windows and may be unavailable
with localized counter names or missing drivers. Blank fields indicate unavailable measurements. Memory metrics
differ by operating system. The resource benchmark can measure a graphical launch with `--allow-interactive` on an
authorized test desktop. `--headless` avoids graphical execution.

## Runtime validation

```sh
python -m scripts.validation.runtime_stress --executable target/release/haze --project path/to/song.hz --iterations 3 --output artifacts/stress.csv
```

Repeat `--project` for HZ or FLP projects. The CSV records each run and a sibling `.logs` directory stores process
output. The runner checks that the requested project was actually opened. Existing output files are preserved.

The Windows-only UI test requires `--allow-interactive` and sends keyboard and pointer input. Run it only on a
dedicated test desktop. It stops if Haze loses focus or the pointer is over another window.

```sh
python -m scripts.validation.wake_ui_automation --executable target/release/haze.exe --output artifacts/wake-ui-1 --scenario resize --repetitions 10 --allow-interactive
```

## Platform QA

See [QA tools](qa/README.md) for offscreen performance comparisons and Linux virtual-display smoke tests.

```sh
python -m scripts.qa.bench --output artifacts/qa.json --project path/to/song.hz
python -m scripts.qa.linux_backends --report artifacts/linux-backends.json
python -m unittest discover -s scripts/qa -p "test_*.py"
```

The benchmark supports Windows, Linux and macOS. The backend smoke test requires Linux, Xvfb and Weston. It creates
private displays and accepts `--timeout` and `--startup-timeout`.

## Releases

The [release tools](release/) generate release plans, names, manifests and installer assets. Run
`python -m unittest discover -s scripts/release -p "test_*.py"` to check planning and manifests in a temporary Git
repository. Run `python -m scripts.release.plan` with the GitHub Actions environment variables to plan a release. The Python manifest
and naming tools require only Python. The art generator additionally requires Pillow. Installer builders use
AppImage tooling on Linux, Apple tools on macOS and WiX through Bash on Windows. The release workflow invokes them
on their respective platforms.

| Tool | Purpose and usage |
| --- | --- |
| `python -m scripts.release.plan` | Cross-platform release plan using `GITHUB_REF`, `GITHUB_REF_NAME`, `DRY_RUN`, `FORCE` and `REHEARSE_TAG`. Writes to `GITHUB_OUTPUT` when set. |
| `python scripts/release/names.py rename DIST CHANNEL VERSION` | Rename release downloads on any platform. |
| `python scripts/release/manifest.py --help` | Show required arguments for the updater manifest. |
| `python -m eng.scripts.assets.installer_art` | Regenerate installer artwork with Pillow. |
| `python -m scripts.release.appimage PROGRAM VERSION OUTPUT [nightly]` | Build a Linux AppImage with `appimagetool`. |
| `python -m eng.scripts.package.dmg APP OUTPUT [nightly]` | Build a macOS disk image with Apple tools. |
| `python -m eng.scripts.package.msi PROGRAM VERSION CHANNEL PLUGINS OUT` | Build a Windows MSI with WiX. |

## Assets

On macOS, `python -m scripts.assets.macos_icon [--nightly]` builds the committed `.car` and `.icns` assets using
Xcode, Icon Composer and `iconutil`. Override tool locations with `--developer-dir` and `--ictool` when needed.
The Swift helper converts the exported images to 8-bit Display P3 before creating the icon.
