# Backend and interaction profiling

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
