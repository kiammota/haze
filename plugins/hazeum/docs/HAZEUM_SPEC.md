# Hazeum synthesis and editor specification

## Overview

The historical Phase 1 audit examined Hazeum at `09ac11a669d7674df34b65b900f08dbb1677fb55` on Linux x86-64. The first half describes the existing instrument. The target and acceptance criteria describe future work. That audit did not change runtime behavior, presets or file formats. Later implementation and current limitations are described in the [Serum 2 comparison](SERUM2_COMPARISON.md).

**Main finding.** Hazeum already has a playable wavetable voice, modulation routes, editable periods, two effects and a host bridge. The first design constraints are preserving existing automation and sound, removing synchronization from the audio path and making the displayed state agree with the sound. A second oscillator multiplies the cost of the current voice. A change in parameter order can redirect an existing automation clip even if every parameter keeps its name.

This specification is maintained alongside the [Hazeum plugin](../../../plugins/hazeum/Cargo.toml) in `plugins/hazeum/docs/HAZEUM_SPEC.md`. Local paths below start at the repository root unless stated otherwise. The initial audit found no applicable `AGENTS.md`; the current repository guide is [AGENTS.md](../../../AGENTS.md). This document follows the repository's [documentation style](../../../docs/documentation-style.md).

## Evidence and scope

- **Code** denotes behavior traced through the named files and functions at the audited revision. **Tested** means an existing test or a diagnostic actually ran. Risks inferred from code are identified separately.
- **[MANUAL]** denotes a documented reference workflow, including official product material. The source keys below identify its scope. It does not establish how the reference DSP is implemented.
- **[IMAGEM]** would denote an observation from a supplied instrument screenshot. The initial audit had no Hazeum, Serum or Omnisphere screenshots. The later interface redesign uses the Hazeum and Serum 2 screenshots supplied with the request as visual references.
- **[NÃO VERIFICADO]** identifies an unverified reference detail or an independent Hazeum design decision. This includes all image-dependent claims about layout, spacing, color, gestures, animation and visual fidelity. Technical reasons accompany the proposed decisions. The user's requirements define the target even where the reference behavior is unknown.

### Official sources consulted

| Key | Document | What the source establishes |
| --- | --- | --- |
| S1 | Xfer [Serum 2](https://www.xferrecords.com/products/serum-2) | Wavetable editing, import, smooth frame interpolation, oscillator types, FM, ring modulation and dual warps. |
| S2 | Xfer [Serum 2 manual](https://xferrecords.com/web-manual/serum-2/), [controls](https://xferrecords.com/web-manual/serum-2/using-knobs-and-sliders), [undo](https://xferrecords.com/web-manual/serum-2/undo-and-redo), [resizing](https://xferrecords.com/web-manual/serum-2/resizing-the-ui) | Fine adjustment, text entry, modulation operations on a control, history and resizing. The manual describes double-click for **text entry**. Hazeum's requested double-click reset is a separate decision. |
| S3 | Xfer [routing](https://xferrecords.com/web-manual/serum-2/routing-an-oscillator-or-filter) and [embedding content](https://xferrecords.com/web-manual/serum-2/embedding-content-when-saving-a-preset) | A/B/C, sub, noise and both filters have routing options. Eligible custom wavetables and samples can be embedded in a preset. |
| S4 | Xfer [What's New in Serum 2](https://static.xferrecords.com/Serum%202%20What%27s%20New.pdf), printed pp. 4–7, 10–11, 14–16 and 20 | Navigation, sub/noise, tuning and unison, dual warp, series/parallel filters, rearrangeable FX, LFO drawing, envelopes, macros, dynamic matrix, mixer and browser. |
| O1 | Spectrasonics [Omnisphere overview](https://www.spectrasonics.net/products/omnisphere/overview.php) | The product page describes Omnisphere 3, including adaptive global controls and additional filters. |
| O2 | Spectrasonics [reference guide](https://support.spectrasonics.net/manual/Omnisphere/), [browser](https://support.spectrasonics.net/manual/Omnisphere/browser/index.html), [edit page](https://support.spectrasonics.net/manual/Omnisphere/edit_page/index.html) | Searchable attributes, categories, favorites and access to deeper editing from an overview. |
| O3 | Spectrasonics [parameter control](https://support.spectrasonics.net/manual/Omnisphere/concepts/automation/index.html), [modulation](https://support.spectrasonics.net/manual/Omnisphere/edit_page/modulation/index.html), [envelopes](https://support.spectrasonics.net/manual/Omnisphere/edit_page/envelopes/index.html) | Host automation, MIDI Learn and patch modulation serve distinct purposes. The matrix exposes assignments. Envelopes offer simple and detailed editing. |
| O4 | Spectrasonics [filters](https://support.spectrasonics.net/manual/Omnisphere/edit_page/filters/index.html) and [FX signal flow](https://support.spectrasonics.net/manual/Omnisphere/fx_page/page00.html) | Stereo filters can run in series or parallel. FX racks have explicit signal order. |

The linked Omnisphere guide describes layers A/B in its edit overview. The product page describes a newer feature set. **[NÃO VERIFICADO]** Exact version parity, module counts across versions, parameter ranges, DSP formulas and proprietary assets cannot be inferred by combining those pages.

## Historical code map

Paths in the first table are relative to [plugins/hazeum/src](../../../plugins/hazeum/src/).

| Files and entry points | Responsibility and boundary |
| --- | --- |
| [lib.rs](../../../plugins/hazeum/src/lib.rs) — `Hazeum`, `HazeumState`, `Plugin::process` | Own the renderer, FX and audio table. Share parameters and scope per instance. Register an inline factory when linked with the editor. Consume events, render stereo, report latency and activity. |
| [params.rs](../../../plugins/hazeum/src/params.rs) — `WaveParams`, `settings`, `effects`, `oversampling` | Define host IDs, defaults, conversions, nested groups, transient edit overlays and the persistent wavetable field. |
| [synth.rs](../../../plugins/hazeum/src/synth.rs) — `Synth`, `Voice`, `Envelope`, `factory_table` | Allocate notes, track held keys, generate and sum voice audio, apply gain, envelope and glide. |
| [modulation.rs](../../../plugins/hazeum/src/modulation.rs), [matrix.rs](../../../plugins/hazeum/src/matrix.rs) | Apply a sine modulator and periodic phase maps at audio rate. Evaluate two per-voice LFOs and four routes at control rate. |
| [filter.rs](../../../plugins/hazeum/src/filter.rs), [oversample.rs](../../../plugins/hazeum/src/oversample.rs) | Prepare and smooth a stereo state-variable filter per voice. Render at 1×, 2× or 4× and compensate latency across changes. |
| [effects.rs](../../../plugins/hazeum/src/effects.rs), [scope.rs](../../../plugins/hazeum/src/scope.rs) | Run stereo chorus then delay at host rate. Publish post-FX samples through an atomic ring only while subscribed. |
| [import.rs](../../../plugins/hazeum/src/import.rs), [table.rs](../../../plugins/hazeum/src/table.rs) | Decode through the engine, split periods, build a table, publish revisions and retire snapshots. Persist source periods through NIH-plug. |
| [presets.rs](../../../plugins/hazeum/src/presets.rs), [editor.rs](../../../plugins/hazeum/src/editor.rs) — `View::step_preset` | Store factory overrides in plain units. Apply defaults and overrides, replace the table, track the displayed preset locally. |
| [editor.rs](../../../plugins/hazeum/src/editor.rs) — `HazeumEditor`, `View` | Own layout, hit testing, page flags, drawing, scope analysis, route gestures, import worker and feedback in the same file. |
| [editor/hosted.rs](../../../plugins/hazeum/src/editor/hosted.rs), [editor/unix.rs](../../../plugins/hazeum/src/editor/unix.rs), [editor/win.rs](../../../plugins/hazeum/src/editor/win.rs) | Adapt the same view to the inline editor protocol or native windows. Coordinate conversion, file dialogs, cancellation and right-click behavior differ. |

| Workspace dependency | Integration point |
| --- | --- |
| [Shared wavetable DSP](../../../crates/audio/dsp/src/wavetable.rs) | `Wavetable::from_frames`, `replace_frame`, `reader` and `Reader::sample` define the actual stored period, harmonic levels and interpolation. |
| [Engine decoder](../../../crates/audio/engine/src/sample.rs) | `length_from_header`, `load` and `decode` supply stereo PCM. |
| [Editor values](../../../crates/audioplugins/plugkit/src/vals.rs), [live edits](../../../crates/audioplugins/plugkit/src/live.rs), [linked entry](../../../crates/audioplugins/plugkit/src/linked.rs) | Convert normalized values, deliver gestures, preview pending changes and expose the linked CLAP entry. |
| [Session plugins](../../../crates/project/session/src/plugins.rs), [project wrapper](../../../crates/project/session/src/project_plugins.rs) | Register the stock instrument, manage its instance and save/restore the plugin state stream. |
| [Inline adapter](../../../crates/ui/app/src/app/windows/internal/hosted.rs), [parameter lookup](../../../crates/ui/app/src/app/windows/internal/plugin.rs), [recording](../../../crates/ui/app/src/params_ui.rs) | Resolve gestures, host parameter changes, history, file requests and editor geometry. |
| [Targets](../../../crates/project/session/src/params.rs), [automation](../../../crates/audio/engine/src/engine/param_auto.rs), [instruments](../../../crates/audio/engine/src/engine/instruments.rs), [CLAP](../../../crates/audioplugins/clap/src/lib.rs), [CLAP parameter events](../../../crates/audioplugins/clap/src/params.rs) | Store automation destinations, sample curves, schedule MIDI and parameter events and process the instance. |

## Signal path at the audited baseline

`note events → voice allocation → wavetable unison with FM/PM/AM and phase warp → sum with sub and noise → one stereo filter per voice → velocity × ADSR × level × modulation → sum voices → decimate and align latency → chorus → delay → scope and stereo output`

- **Contract.** The crate builds a Rust library and a dynamic library. The default feature is `editor`. A standalone build exports CLAP `org.haze.hazeum` and VST3 class `HazeStudio_Hzum!`. The Haze stock build uses `linked` with `editor` in the app and registers a CLAP entry instead of the standalone exports. There is no audio input. Initialization accepts finite rates from 8 to 384 kHz and reports 24 samples of latency.
- **Note timing.** `process` clears output, takes a pending table and snapshots synthesis settings. It renders up to each event offset, applies the event and renders the remainder. The voice renderer reports ended notes through `VoiceTerminated`. Natural endings receive the end time of the rendered segment, with no precise intra-segment timestamp. FX run after synthesis. `KeepAlive` follows renderer activity and tails.
- **Voices.** A fixed array holds 32 voices. Poly takes a free slot or replaces the oldest serial immediately. Mono and legato use a 32-entry held-note list with last-note priority and return to the latest held key. Mono can fade down over 2 ms before attack. Overlapping legato preserves the envelope. Glide applies on retarget. Velocity at or below zero routes to note-off. A note-off without an ID matches every voice on the same channel and key. With an ID it must also match that ID.
- **MIDI.** The plugin requests `MidiCCs` and handles NoteOn, NoteOff, Choke, pitch bend and CC120/123. Bend maps to ±2 semitones using one global value. Both CCs call `all_off(channel, false, …)`, allowing release and FX tails. CC1, CC64, pressure, per-note tuning, pan and gain expressions have no dedicated handling in this match. Host receipt of MIDI alone cannot provide these behaviors.
- **Oscillator.** A4 is 440 Hz. One main table supplies up to four detuned copies with deterministic phase offsets, square-root stereo gains and a 1/N gain factor. The sine sub runs one octave below the fundamental. Xorshift noise is common to both sides before filtering. The code compensates sub and noise for unison count and scales noise by the square root of the oversampling ratio. There is no final limiter or normalization across held notes.
- **Modulation.** For sine modulator value `m` and depth `d`, steady FM multiplies the phase increment by `1 + 1.5 d m`, PM offsets phase by `0.5 d m` cycles and Ring multiplies amplitude by `1 + d (m − 1)`. FM can reverse the increment. One warp stage displaces phase periodically. Modes and amounts smooth over 5 ms. The reader estimates bandwidth from modulation and warp. Aliasing rejection across all combinations remains unmeasured.
- **Matrix.** Active routes or glide use chunks of up to 16 internal samples. LFO phases also advance with no assigned routes. Key is centered at MIDI 60 and scaled by 60, velocity is unipolar. Contributions sum per destination, saturate at ±1 and smooth over 4 ms. Full pitch and cutoff excursions mean ±12 semitones and ±4 octaves respectively. Position has additional 12 ms smoothing. Gain and pan interpolate within a chunk.
- **Filter and FX.** A stereo TPT state-variable filter smooths coefficients and mode weights over 5 ms. Cutoff is bounded by 0.45 times the internal rate. The displayed response uses the host rate and base parameters, so it can diverge with oversampling or modulation. The oversampler renders up to 64 host samples per chunk and crossfades factor changes over 128 samples after latency fill. Chorus and delay use preallocated lines and 10 ms smoothing for continuous settings. A settled zero mix clears that module's history.

## Control and state audit at the baseline

The linked CLAP instance exposed **47 parameters, 46 automatable**. Only `frame-size` is marked non-automatable. The view binds 22 main controls, 16 matrix controls, seven FX controls, Quality and import size. No inert knob was identified by tracing these bindings. Some require a specific signal path. Individual audible changes for all 47 were not tested.

| Controls | What the code actually does |
| --- | --- |
| Frame, Unison, Detune, Spread, Phase | Morph one table. Detune and spread require more than one copy. Phase initializes a new voice. The four factory periods are sine, triangle, saw and square. Up to four shortcut buttons sample the whole bank. |
| 2D, 3D, Draw, Import | 3D projects up to 12 real table slices and overlays the selected morph. It reads the base position at zero frequency, without per-voice modulation. Draw replaces the nearest period on release. The worker checks length, averages stereo and zero-pads the final period. Input sizes 256–4096 in powers of two default to 2048. Stored periods have **1024** samples, ten FFT-derived levels and a bank limit of 256 frames. The reader interpolates phase, harmonic level and adjacent frames. |
| Sub, Noise, Output, ADSR, voice mode and Glide | Sub and noise have level only. Output scales voices before FX. Linear ADSR controls amplitude. No envelope graph, independent post-FX master or virtual keyboard. |
| Filter, Modulation and Phase warp | Bypass, LP, BP, HP and notch have a calculated response graph. Depth and ratio depend on Frequency, Phase or Ring. Warp amount depends on Bend, Asymmetric or Fold. No second filter or second warp. |
| Mod matrix and LFO | Two LFOs offer sine, triangle, ramp and square at 0.02–40 Hz. Graphs are read-only. Four bipolar routes accept either LFO, velocity or key. Dragging either LFO reaches frame, level, cutoff, modulation depth and warp. Pitch and pan require the matrix. The knob arc shows the base value only. |
| Effects, Scope and Quality | Real chorus and stereo/ping-pong delay, fixed order, mix to bypass. Scope analyzes post-FX stereo in the editor. Quality changes oversampling. |
| Preset bar and choices | Click left for previous, elsewhere on the bar for next. The name advances the preset. Selectors cycle. Double-click resets ordinary controls, Shift reduces drag sensitivity. Inline right-click requests the host's normalized value box. Native hosted right-click requests automation. |

**State.** Init, Deep Bass, Glass Pluck, Drifting Pad and Bright Lead apply sparse overrides and restore the factory table. The editor infers the name from a local selection, value signature and table revision. Reopening can show Custom. The persistent `wavetable` field saves periods. No Hazeum bank browser or `.hzum` codec exists. The worker rejects stale publication by revision. Closing the view joins the worker. Header and post-decode checks do not bound intermediate decoder growth.

**Automation.** Inline gestures resolve named IDs through a 31-bit hash and the host list. The host records changes by index. Song curves are sampled every 64 frames. CLAP events carry offsets, but Hazeum inherits NIH-plug's disabled `SAMPLE_ACCURATE_AUTOMATION` and snapshots settings per process call. Existing IDs include `position`, `filter-mode`, `lfo1_rate`, `route1_amount` and `fx_delay-mix`. Preserve their names, order and normalization or provide migration.

## Prioritized findings

1. **P0 — Timing and compatibility.** The linked-host measurement below confirms early gain changes. Preserve event offsets through parameter application. Freeze the existing index-to-ID map before expanding it.
2. **P0 — Audio safety.** Table handoff uses bounded queues with retirement off the callback. Pending `LiveEdits` still use `try_lock` and can fall back to host values. The engine's `lock_busy` can sleep in 50 µs retries with a 2 ms live budget. Audit both boundaries before claiming lock-free operation. No dropout was measured.
3. **P1 — Continuity and MIDI.** Preset edits are separate gestures and table swaps lack a transition. Test clicks on swaps and oldest-voice replacement, summed headroom, repeated keys, channel bend, sustain and immediate panic.
4. **P1 — Editing and persistence.** Resolve the 1024/2048 period mismatch, protect old projects, cap decoding during reads and make cancellation independent of editor close. Preserve preset identity and resources.
5. **P1 — Control fidelity.** Replace cyclic choices, raw float strings and fixed 660 × 735 logical geometry. Scaling alone does not implement resizing. Expose audible modulation and correct the FM-only destination label for shared modulation depth.
6. **P2 — Expansion.** Add independent sources, routing, curves and FX only with working engine paths and tests. Graphics optimization is secondary.

## Target for review

These are future requirements. The source column separates documented workflows from independent engineering decisions.

| Area | Documented reference | Hazeum decision [NÃO VERIFICADO] and acceptance criterion |
| --- | --- | --- |
| Layout and global | [MANUAL] S2, S4, O1, O2 | Use Haze typography and palette. Keep OSC, MIX, FX, MATRIX, GLOBAL, preset navigation/browser, file operations, history, settings and post-FX meter accessible. Reflow panels with declared minimum size. Verify clipping and hit regions across DPI. Use direct menus, typed units, Shift fine adjustment and double-click reset. |
| OSC A/B/C and unison | [MANUAL] S1, S3, S4 | Start with A enabled for legacy sound. Give each oscillator table selection, position, octave, semitone, fine, phase/randomness, copies, detune, stereo spread, blend, pan and gain. Expose only implemented types. Bound total copies and verify pitch and loudness across counts. |
| Warp, sub, noise and mix | [MANUAL] S1, S3, S4 | Use two ordered warp stages with identity bypass. Preserve existing FM, PM and Ring semantics. Gate sync on audio tests. Give sub basic shapes, octave and phase. Offer generated noise first and sample pitch only with playback. Route sources with enable, level and pan to filters or direct output. |
| Filters | [MANUAL] S3, S4, O4 | Use two stereo filters per voice with source masks, series/parallel, LP/HP/BP/notch, cutoff, Q and tested drive only. Compare plotted responses with rendered tones at extreme settings and different rates. |
| Envelopes, LFOs and matrix | [MANUAL] S2, S4, O3 | Edit ADSR curves and LFO points, retrigger, depth and tempo sync. Route envelopes, LFOs, velocity, key, wheel and macros to supported destinations. Drag, matrix and animated rings share one assignment. Edit amount, polarity and removal from either view. |
| Performance and FX | [MANUAL] S4, O4 | Share note lifecycle between keyboard and MIDI. Separate sustain, all-notes-off and panic. Make distortion, chorus, phaser, delay, reverb, EQ and compression reorderable as implemented. Preserve bypass, mix, tails and automation identity when moving modules. |
| Wavetable editor | [MANUAL] S1, S4 | Target 1–256 periods of 2048 finite samples. Support bounded WAV import, create/delete, draw, generate and interpolate. Use the actual table for antialiased 2D and selectable depth projection. Show the last sounding voice's modulated position with a clear label to disambiguate polyphony. Verify legacy playback before changing shared DSP. |
| Presets and project | [MANUAL] S3, O2 | Use one portable `.hzum` container, preview, tags, search, favorites and transactional installation independent of the open session. Embed active resources in the project. Prepare outside audio and crossfade on swap. Specify the codec before implementation. Factory expansion requires user validation of the base. |

## Diagnostic baseline

All results precede documentation changes. Rust and Cargo 1.96.0 on Linux x86-64.

- `cargo test -p hazeum --locked` passed 45 tests. An unknown lint warning originates at `plugins/hazeum/src/lib.rs:6`. Tests reside in source modules. Future Hazeum-specific coverage belongs under the crate's `tests/`.
- Existing test executables under `target/debug/deps` passed five `dsp` wavetable tests, `built_in_editors_use_their_real_fixed_content_sizes` in app and `hazeum_and_saturation_round_trip_as_wrapped_plugins` in session. The latter checks a continuous parameter through an in-memory project wrapper.
- A temporary Rust diagnostic compiled from stdin using `rustc --edition=2024` linked the existing Haze CLAP, host, engine and Hazeum libraries. Default parameter text returned `11999.999 Hz`, `0.21999998 s` and `0.9999999 Hz`. At 48 kHz with 512-frame blocks, MIDI 69 and velocity 1, setting output index 13 to zero at offset 256 in block 2 (zero-based) silenced samples 24–255 already. Their previous block peak was 0.1992. Restoring 0.2 at offset 256 in block 4 produced a peak of 0.1901 in the same early interval. Peak was zero after note-off and 25 more blocks. The probe was temporary and is not a regression suite.
- `cargo build` passed with warnings. `cargo fmt -p hazeum --check` passed. Workspace `cargo fmt --check` failed on existing differences including VST3 and plugkit. `cargo clippy -- -D warnings` failed in dependencies including hostlink, hazelog and dsp.
- Workspace `cargo test` stopped at app with 1,234 passed, 20 failed and 32 ignored. Failures included editor docking, repaint, Playlist interactions, dialogs, help links and wrapped effects. These predate this document. Their causes were not isolated.
- No manual GUI review, listening session, CPU or allocation profiling, standalone host run, disk project round-trip or export was performed. No later phase was started.
