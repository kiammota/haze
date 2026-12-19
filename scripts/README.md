# Development scripts

Run these scripts with PowerShell 7 (`pwsh`). Examples below use the repository root. Paths supplied on the command line are resolved relative to the current directory. The scripts launch their own Haze processes; they do not build the executable. Build a release binary first with `cargo build --release -p haze`.

## Build and test

Run Python 3 from the repository root. Cargo commands use locked dependencies and two build jobs by default. Logs and JSON reports are written under `artifacts/cargo`. An explicit `--workspace` selects the entire workspace. A timeout stops the owned process tree and returns 124. Other Cargo exit codes are propagated.

```sh
python -m scripts.build.cargo check -p app -p shell
python -m scripts.build.cargo build -p haze --jobs 2
python -m scripts.build.cargo test -p dsp --test-filter wavetable
```

Options include `--jobs`, `--timeout`, `--output`, `--no-default-features` and `--features`. Run tests for the shared tools with `python -m unittest discover -s scripts/test -p "test_*.py" -v`.

## Benchmarks

### `bench/play-stop.ps1`

Windows. Launches Haze's headless control server and records process-tree memory during play, stop and optional repeated transport cycles. GPU counters are optional and can be unavailable on some systems. Defaults to `target/release/haze.exe` and `artifacts/memory-play-stop` under the repository.

```powershell
pwsh -NoProfile -File scripts/bench/play-stop.ps1 -StressIterations 20
pwsh -NoProfile -File scripts/bench/play-stop.ps1 -Executable C:/build/haze.exe -Output artifacts/run-1 -Port 17892
```

Parameters are `Executable`, `Output`, `Port`, `SettleSeconds`, `PlayingSeconds`, `AfterStopSeconds`, `LongIdleSeconds` and `StressIterations`, `ControlTimeoutSeconds` and `RpcTimeoutSeconds`. Output includes `process.csv` and an isolated profile.

### `bench/resources.ps1`

Windows. Samples CPU, memory, GPU counters, threads and handles for a Haze process tree. Specify an executable and a new output directory. An optional project and settings source can be supplied.

```powershell
pwsh -NoProfile -File scripts/bench/resources.ps1 -Executable target/release/haze.exe -Output artifacts/resources-1 -Project path/to/project.hz
```

Parameters are `Executable`, `Output`, `Project`, `SettingsSource`, `SettleSeconds`, `IdleSeconds` and `SampleSeconds`. Output includes `process.csv`, frame logs and an isolated profile.

## Validation

### `scripts.validation.runtime_stress`

Runs Haze's headless control endpoint against each project in separate processes on Windows, Linux or macOS. The CSV records each run and a sibling `.logs` directory stores process output. Existing output files are preserved.

```sh
python -m scripts.validation.runtime_stress --executable target/release/haze --project path/to/project.hz --iterations 3 --output artifacts/stress.csv
```

Repeat `--project` for multiple projects. Use `--queries`, `--base-port`, `--control-timeout` and `--rpc-timeout` to configure the run. Failures return a nonzero exit code.

### `validation/wake-ui-automation.ps1`

Windows, interactive and opt-in. Opens Haze and sends keyboard, pointer, scroll and resize input to the desktop. Run only on a dedicated test desktop with no other user activity. Use headless validation where possible.

```powershell
pwsh -NoProfile -File scripts/validation/wake-ui-automation.ps1 -Executable target/release/haze.exe -Scenario resize -Repetitions 10
```

Parameters are `Executable`, `Project`, `Output`, `DurationSeconds`, `Repetitions` and `Scenario` (keyboard, mouse, scroll, resize or all).

For cross-platform backend smoke tests and structured benchmark reports, see [QA tools](../tools/qa/). Release packaging remains under [tools/package](../tools/package/).

## Script tests

The shared process helpers have a headless, cross-platform test. It starts a loopback RPC server and an owned child process, then checks timeout, error propagation and cleanup.

```powershell
pwsh -NoProfile -File scripts/test/process.Tests.ps1
```

Run the full script validation or a selected suite. The optional report contains per-suite status and duration. Validation exits nonzero on failure.

```powershell
pwsh -NoProfile -File scripts/test/check.ps1 -ReportPath artifacts/script-validation.json
pwsh -NoProfile -File scripts/test/check.ps1 -Suite syntax
pwsh -NoProfile -File scripts/test/check.ps1 -Suite process
```
