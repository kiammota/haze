# HazeTune

## Overview

HazeTune is a native monophonic vocal pitch-correction effect for mixer inserts and the master bus. Each instance has its own DSP state. Haze loads the effect through its CLAP host. The plugin also builds as CLAP and VST3 modules.

## Controls

- **Key**, **Scale**, and the keyboard define the accepted notes. Adding a note outside the scale changes the selection to **Custom**.
- **Retune Speed** sets the convergence time. **Flex-Tune** reduces correction for small deviations. **Humanize** slows correction on sustained notes. **Natural Vibrato** retains some rapid modulation.
- **Formant** shifts the spectral envelope. At zero formant adjustment, **Preserve Formants** keeps the original read speed within each grain. Disabling preservation ties that speed to the pitch ratio.
- **Input Type** and **Minimum F0** limit the fundamental-frequency search. **Tracking** sets the acceptance threshold. **Transpose** shifts the output pitch, **Reference Pitch** sets A4, and **Mix** blends the processed signal with the latency-compensated original.
- **MIDI Target** uses the last note still held. **Nearest octave** uses its pitch class and **Exact note** uses the played octave. In Haze, select a **MIDI Out** channel, set the same **MIDI Port** on the generator and HazeTune, and send notes from the Piano Roll or play the generator live. **MIDI Channel** filters a channel, with 0 selecting Omni. Export uses the internal route.
- **Graph** draws absolute targets on the transport timeline. Freeze the view to edit a section. Drag with the right mouse button to erase. Use the wheel to move through time and Shift with the wheel to change the note range. Hold Shift while drawing to enter fractional values. Automatic or MIDI rules apply between edits. The grid uses 20 ms intervals and supports up to 8,192 edited cells per instance. The corrected curve shows the estimated F0 after the DSP adjustment.
- The preset selector offers **Natural**, **Hard Lock**, and **Lower Register**. Sound parameters support automation. CLAP persistence in HZ projects includes parameters, notes, MIDI routing, and graph targets.

## Signal processing

The DSP combines the channels to estimate the fundamental. It uses normalized autocorrelation on a filtered, downsampled signal. The search selects the first periodic peak compatible with the best candidate and refines the period through parabolic interpolation. Analysis runs every 4 ms. Insufficient energy or periodicity favors the original signal. Impulsive attacks also reduce the processed contribution.

Synthesis overlaps and adds grains synchronized to the estimated periods. Stereo channels share read positions. The distance between synthesis centers determines pitch, and the read speed within each grain determines the spectral adjustment. Atomic values convey contours, pitch deviation, and levels to the editor. The editor uses Canvas and the active theme tokens.

Large period jumps must persist for three analyses before moving the synthesis grid. Unstable estimates reduce the processed contribution. When correction crosses zero, the grid remains active for up to 60 ms to avoid rapid phase changes between paths. The return to the dry signal is gradual. Automatic residuals of up to 3 cents do not start a new grain grid. Transposition and manual targets retain the 0.5-cent threshold.

The DSP and MIDI events use storage reserved at activation. The effect callback performs no allocations, locking, or disk access. The host receives the fixed 35 ms latency, which applies to both Mix paths. This equals 1,680 samples at 48 kHz, before audio interface buffers and converters. The effect supports mono and stereo at sample rates from 8 to 384 kHz.

## Pitcher import

The importer uses the slot's internal name and the state read by the FLP parser. It recognizes the 160-byte SSLF/1RTP state and the observed variant with four additional zero bytes. The slot then stores a HazeTune instance. The original Pitcher state remains archived in the instance, including fields without a conversion, up to 64 KiB per slot. Import does not require Image-Line DLLs.

| Source field | Conversion |
| --- | --- |
| Mixer position, enable state, and intensity | Preserved in the same slot, including intensity automation. |
| Correction Speed | Normalized to 0–400 ms. FL index 0 maps to Retune Speed, and curve values and shapes remain in the original domain. Timing equivalence between algorithms has not been calibrated. |
| Active notes | The 12 selection bytes are preserved. The importer represents the diatonic pattern observed in the demo as Major. Manual selections retain their mask in Custom. |
| Bypass | Global bypass sets the internal Mix to zero. Per-note bypass is preserved when represented by binary values. |
| Formant and Fine Tune | Maps the preservation switch and fine adjustment within the documented ±1-semitone range. |
| MIDI and Octaves | Maps monophonic modes. Instances that used harmonization open in Exact note mode and report the loss of additional voices. |
| Reference and minimum F0 | Literal Hz fields are accepted within the supported range. The neutral reference is 440 Hz. The minimum encoded as 2 in the demos remains unmapped. |
| Other fields | The log records MIDI port encoding, formant gender, reference channel, voice panning, and automation indices without verified equivalents. Configure the port on imported instances that use MIDI. |

The **Pitcher.flp** and **Astes – Bien Duro.flp** projects from FL Studio 2026 provided 1 and 11 instances for parser validation. The demo's speed automation feeds two inserts. Both intensity clips retain their targets. Internal MIDI routing covers direct mixer inserts. Patcher containers and additional compensation for effects preceding the insert fall outside the MIDI event route.

Format and behavior references include [File Formats](https://fileformats.org/audio/music-project/flp/plugin/image-line-pitcher/) and the [Pitcher manual](https://www.image-line.com/fl-studio-learning/fl-studio-online-manual/html/plugins/Pitcher.htm).

## Audio measurements

In an end-to-end validation, a Release build of Haze opened a test FLP containing a VocalSet f1 vocal clip and a Pitcher state. The `--render --builtin-only --rate 48000 --seconds 3` log identified Lemon Sampler on channel 0 and HazeTune in slot 1.0. The WAV was 3.13 seconds long with a linear peak of 0.026. This run verifies import and processing in the host. The precision measurements below use the isolated DSP.

- For harmonic tones detuned by 35–39 cents, the maximum detected F0 error was **0.09**, **0.69**, and **1.44 cents** at 44.1, 48, and 96 kHz, respectively. The output peak converged to the target note on a 1-cent measurement grid.
- An impulse followed by noise measured **1,680 samples** of delay at 48 kHz, zero tonal analysis hops, and zero error against the delayed original.
- For a synthetic vowel transposed by five semitones, the dominant resonance of 720 Hz appeared at **640.7 Hz** with preservation enabled and **961.1 Hz** with preservation disabled. The measurement selects the strongest harmonic on the output grid.
- For two real VocalSet /a/ recordings, median Hard Lock error fell from **30.53 to 4.50 cents** and from **36.30 to 2.61 cents**. The output's 95th percentiles were **55.51** and **74.13 cents**. This tail includes transitions near note boundaries. The measurement uses valid periodic 60 ms windows and independent autocorrelation on the output.
- In those recordings, the 99.9th percentile of the sample step in Hard Lock fell from **0.068 to 0.067** and from **0.014 to 0.013** in linear amplitude. With an upward fifth, the first recording's peak changed from **0.469 to 0.229**. Large transpositions can change dynamics and coloration. These indicators are signal measurements.
- The isolated DSP processed one second of the 48 kHz recordings in **3.17–3.56 ms** on a Ryzen 7 8700F with optimization enabled. The measurement excludes the host, interface, disk, and drivers.

Audio by Julia Wilkins, Prem Seetharaman, Allison Wahl, and Bryan Pardo (2018), *VocalSet: A Singing Voice Dataset*. The f1 and m1 long-straight /a/ recordings were converted to mono at 48 kHz. [VocalSet corpus](https://zenodo.org/records/1442513) · [Sample copies](https://github.com/mblackman/vocalset-vowel-voicebanks/tree/main/source/vocalset) · [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/).

## Testing

### Continuity and headroom

The first grain preserves the input signal's phase. Previously, searching for a zero crossing displaced the corrected path's phase relative to the dry path. With small pitch-estimation variations, switching paths could produce large steps even on an in-tune note. `steady_in_tune_voice_does_not_chatter_between_dry_and_psola` compares the output with the delayed input. `overlap_add_preserves_headroom_and_delayed_bypass_at_all_rates` verifies peaks and bypass near and above 0 dBFS without limiting the signal.

`pitch_glides_across_zero_do_not_switch_between_out_of_phase_paths` measures sample curvature during a harmonic glide with Retune Speed set to 0 ms. At 48 kHz, the previous path switching reached a maximum curvature of **0.0448**. With grid continuity, the measurement was **0.00623**. `bypass_after_pitch_shift_releases_without_a_click` covers the return from correction. `isolated_pitch_estimates_do_not_move_the_grain_grid` verifies rejection of isolated jumps and acceptance of persistent changes. These tests do not assess full host playback or a specific production recording.

To measure an authorized recording, convert it to mono float32 PCM at 48 kHz and point `HAZE_TUNE_VOICE_F32` to the raw file. The optional test checks peaks, bypass, and correction with the test input scaled to 0.95.

```powershell
ffmpeg -i voice.wav -ac 1 -ar 48000 -f f32le voice.f32
$env:HAZE_TUNE_VOICE_F32 = (Resolve-Path voice.f32).Path
cargo test -p haze-tune --lib recorded_voice_preserves_headroom -- --ignored --nocapture
```

Audible evaluation of transitions, consonants, and extreme transpositions remains necessary.

```powershell
cargo test -p haze-tune -- --nocapture
$env:HAZE_PITCHER_DEMOS = "C:/Program Files/Image-Line/FL Studio 2026/Data"
cargo test -p session --lib pitcher -- --include-ignored
cargo test -p session --lib lemon_midi_out::tests
cargo build --release -p haze
```
