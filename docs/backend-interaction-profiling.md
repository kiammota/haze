# Backend and interaction profiling

## Overview

Measurements were taken on Windows with the optimized dev profile. They are software measurements and do not establish physical display or audio latency.

## Playlist drag

The offscreen benchmark uses 20,000 mixed clips and 30 input/paint iterations. It measures the input handler and CPU painting separately.

| Metric | Before | After |
| --- | ---: | ---: |
| Input p50 | 0.174 ms | 0.047 ms |
| Input p95 | 0.272 ms | 0.097 ms |
| Paint p50 | 2.243 ms | 1.662 ms |
| Paint p95 | 2.630 ms | 2.186 ms |
| Paint maximum | 3.514 ms | 4.449 ms |

Run `cargo test -p app --lib profile_playlist_frames -- --ignored --nocapture`. A separate scheduler test covers 60, 100 and 144 Hz intervals. Physical refresh, input-to-display latency and compositor frame pacing remain unverified.

## Playback after idle

The simulated device uses 256 frames at 48 kHz. The test waits 750 ms before each of eight Play commands and measures time until the software output reports a signal.

| Metric | Before | After |
| --- | ---: | ---: |
| Play to signal range | 7.54–16.65 ms | 6.18–9.42 ms |

The final run reported zero simulated underruns. The earlier baseline ran under compilation load, so its underrun count is not comparable. The reported 500 ms delay was not reproduced. Physical output requires loopback measurement.

Run `cargo test -p session --lib profile_play_after_idle -- --ignored --nocapture`. Three coarse Windows process CPU samples of the simulated idle interval measured 0, 15.6 and 0 ms over approximately 250 ms each. Windows CPU accounting is too coarse for a reliable idle utilization estimate.

## Linux validation

The shell was cross-checked for `x86_64-unknown-linux-gnu`. The presentation shader was validated with Naga. Full Linux build and native Wayland, Hyprland, X11, GPU, multi-monitor and fractional scaling tests were unavailable on this Windows host. GPU presentation still uses the existing CPU rasterizer and falls back to softbuffer on initialization or presentation failure.

Image-Line references include [performance](https://www.image-line.com/fl-studio-learning/fl-studio-online-manual/html/app_opt.htm), [audio settings](https://www.image-line.com/fl-studio-learning/fl-studio-online-manual/html/envsettings_audio.htm) and [Playlist performance](https://www.image-line.com/fl-studio-learning/fl-studio-online-manual/html/playlist_performance.htm). The Haze implementation does not assume access to FL Studio internals.

## Windows WASAPI loopback

The opt-in `wasapi_play_latency` test measures from the start of the UI's pattern project preparation through the first signal captured by WASAPI loopback. It plays an audible tone on the default output. It does not measure the analog speaker output or physical input dispatch.

On Realtek shared output at 48 kHz, with one million notes and two seconds idle between starts, three runs measured 235.33, 237.35 and 255.73 ms before reusing the prepared graph for nonzero starts. Afterward they measured 45.63, 58.40 and 58.32 ms. A separate run with ten seconds idle measured 45.04, 57.09 and 67.21 ms. WASAPI loopback reported an initial buffer overrun/underrun, so these results do not establish zero hardware underruns.

Run with `HAZE_LATENCY_NOTES=1000000` and `HAZE_LATENCY_IDLE_MS=2000` using `cargo test -p session --test wasapi_play_latency --features test-util -- --ignored --nocapture`. The test requires an available default Windows output in shared mode with an f32 format.
