# Hazeum Synthesizer Architecture

Hazeum is Haze's native polyphonic wavetable, sample, multisample, granular, spectral, and hybrid synthesizer. It is designed around strict real-time safety (zero audio-thread allocations, zero blocking locks, finite denormal-safe DSP), backward-compatible parameter serialization, data-driven `.hzum` factory banks, and modular separation between DSP, parameters, modulation, resources, presets, `.hzum` persistence, and GUI.

## 1. Module Layout

```text
plugins/hazeum/
├── banks/                      # 13 canonical BLAKE3-signed MessagePack .hzum v1.1 factory banks (201 presets)
│   ├── 00_utility.hzum         # Init utility preset (1)
│   ├── 01_og_synths.hzum       # Classic hardware-inspired synths (40)
│   ├── 02_bass_sub.hzum        # Bass & Sub (20)
│   ├── 03_reese_bass.hzum      # Reese Bass (15)
│   ├── 04_808_bass.hzum        # 808 Bass (15)
│   ├── 05_leads.hzum           # Leads (20)
│   ├── 06_pads_atmospheres.hzum # Pads & Atmospheres (20)
│   ├── 07_piano_electric_piano.hzum # Hybrid Piano & Electric Piano (15)
│   ├── 08_accordion_organ.hzum # Hybrid Accordion & Organ (10)
│   ├── 09_plucks.hzum          # Plucks (15)
│   ├── 10_bells_keys.hzum      # Bells & Keys (15)
│   ├── 11_strings.hzum         # Hybrid Strings (10)
│   └── 12_fx.hzum              # FX (5)
└── src/
    ├── lib.rs                  # NIH-plug / Haze entrypoint, MIDI dispatch, audio callback
    ├── params.rs               # Host parameter tree (WaveParams), backward-compatible IDs
    ├── synth.rs                # Polyphonic voice engine, unison, CC64 sustain, aftertouch, voice stealing
    ├── oversample.rs           # Optional 1x/2x/4x polyphase oversampling wrapper
    ├── filter.rs               # 9-mode stereo filter bank (SVF, 24 dB ZDF Ladder, Comb, Formant, AnalogLP)
    ├── modulation.rs           # Phase warps (Bend, Asymmetric, Fold, Sync, Shape), FM/PM/Ring mod
    ├── matrix.rs               # 16-slot modulation matrix, 17 sources (incl. Aftertouch & Random), 40 targets
    ├── effects/                # 12-module modular stereo FX rack (7 core + 5 extended, Pre/Post routing)
    ├── sources/
    │   ├── sample.rs           # SampleZone (4-point Catmull-Rom cubic + loop crossfade), SampleBank, HZSM codec
    │   ├── acoustic.rs         # Procedural velocity-layered, key-mapped acoustic multisamples (shared via OnceLock)
    │   ├── granular.rs         # Granular engine
    │   ├── spectral.rs         # Spectral resynthesis engine
    │   └── store.rs            # Non-blocking Arc snapshot publication to audio thread
    ├── presets/
    │   ├── mod.rs              # Lazy .hzum bank loader & metadata indexer (no hardcoded preset arrays)
    │   └── tables.rs           # 18 deterministic band-limited wavetable generators (lazily cached & shared)
    ├── hzum/                   # Canonical MessagePack .hzum v1.1 codec, BLAKE3 integrity, inspect_bank(), migration
    ├── library.rs              # Transactional user library (scope/tag/category/favorites, duplicate/rename/delete/export)
    └── editor/                 # Event-driven Haze UI (2D/3D wavetable view & editor, drag-drop mod, bipolar rings, browser)
```

## 2. Data-Driven `.hzum` Factory Library & Lazy Indexing

- **Single Source of Truth**: All 200 curated factory presets plus `Init` live exclusively in `plugins/hazeum/banks/*.hzum` as canonical, BLAKE3-signed MessagePack v1.1 containers (no duplicated hardcoded Rust preset lists).
- **Zero-Resource Startup Indexing**: `hzum::inspect_bank()` parses only container metadata, categories, and the `index` array (`preset_id`, `name`, `category_id`, `tags`, `content_hash`) without decoding preset payloads or materializing wavetable/sample blobs.
- **On-Demand Shared Resources**:
  - `factory_tables` sections resolve lazily via `TableShape::cached()` (`RwLock<BTreeMap<TableShape, Wavetable>>` inside `OnceLock`), sharing immutable mip-mapped tables across all presets and plugin instances.
  - `factory_acoustic` sections resolve lazily via `AcousticInstrument::cached_bank()`, sharing immutable `Arc<[f32]>` multisample PCM across all instances.
  - User-saved or exported `.hzum` files embed full `HZWT` wavetables and `HZSM` multisamples inside `resources` with BLAKE3 deduplication and strict size bounds (`MAX_FILE_BYTES = 256 MiB`, `MAX_RESOURCE_BYTES = 64 MiB`, `MAX_PRESETS = 10_000`).

## 3. Hybrid Acoustic & Wavetable Synthesis

- **Oscillators**: 3 independent oscillators supporting `Wavetable`, `Sample`, `Multisample`, `Granular`, and `Spectral` modes, plus Sub oscillator, Noise generator, Unison (1–4 voices), Detune, Spread, Phase, 2 cascaded Phase Warps (`Bend`, `Asymmetric`, `Fold`, `Sync`, `Shape`), and FM/PM/Ring modulation.
- **Acoustic Multisamples (`sources/acoustic.rs`, `sources/sample.rs`)**:
  - Procedural, license-clean, multi-region, velocity-layered multisample banks for `GrandPiano`, `ElectricPiano`, `Accordion`, `TonewheelOrgan`, and `BowedStrings`.
  - Playback uses **4-point Catmull-Rom cubic interpolation** and **64-frame loop boundary crossfading** for smooth, click-free sustained notes.
- **Dual Stereo Filters (`filter.rs`)**: 9 real-time-safe modes (`Bypass`, `LowPass`, `BandPass`, `HighPass`, `Notch`, 24 dB ZDF `Ladder`, `Comb`, `Formant`, `AnalogLp`) with `magnitude()` curves rendered in the editor.
- **12-Module Master FX Rack (`effects/`)**: 7 core reorderable FX (`ORDER_COUNT = 5040`) + 5 extended reorderable FX (`EXT_ORDER_COUNT = 120`: `Flanger`, `Bitcrusher`, `StereoEnhancer`, `MultibandCompressor`, `FxFilter`) with `Post`/`Pre` routing (`fx_ext-route`) and exact dry bypass when `mix == 0.0`.

## 4. Real-Time Safety & Multi-Instance Memory Model

- **Zero audio-thread allocations or locks**: All `.hzum` I/O, MessagePack decoding, wavetable FFTs, and acoustic multisample synthesis execute strictly on UI/worker threads and publish immutable `Arc` snapshots via lock-free queues/atomics.
- **Predictable memory bounds**: Immutable wavetables and acoustic `SampleBank`s are shared via `OnceLock` + `Arc`, so opening multiple Hazeum instances in a DAW project does not duplicate PCM or wavetable memory.

## 5. Contributor Guide: Extending Hazeum

- **Adding a New Filter Mode**: Add a variant to `filter::Mode`, append its label to `MODE_NAMES`, implement `process_sample()` and `magnitude()`, and verify `hzum/registry.rs` picks up `MODE_NAMES`.
- **Adding a New Effect**: Add the DSP struct to `effects/extended.rs` (or a new submodule), keep `mix == 0.0` exact-bypass and allocation-free, append parameters at the end of `WaveParams` (never shifting legacy IDs), and add unit + integration tests.
- **Adding a New Modulator**: Add the source/target variant to `matrix.rs`, append its label to `SOURCE_V2` / `TARGET_V2` in `params.rs`, and wire its per-block value in `synth.rs`.
- **Adding a Hybrid Acoustic Instrument**: Add a variant to `sources::acoustic::AcousticInstrument`, implement its deterministic key/velocity-mapped `SampleBank` builder, and reference it in any `.hzum` preset's `sections.factory_acoustic` map.
- **Adding or Updating `.hzum` Factory Banks**: Save or export canonical `.hzum` v1.1 containers into `plugins/hazeum/banks/`, register them in `FACTORY_BANK_ASSETS`, and run `cargo test -p hazeum --test hazeum`.

## 6. Testing & Benchmarks

Run from the Haze repository root (`~/projects/haze`):

```bash
cargo test -p hazeum
cargo test -p hazeum --features editor
cargo bench -p hazeum --bench render
```
