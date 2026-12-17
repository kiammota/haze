use std::collections::BTreeSet;

fn main() {
    let path = std::path::Path::new(r"C:\repos\reagge\reagge.flp");
    let bytes = std::fs::read(path).unwrap();
    let file = flp::FlpFile::parse(&bytes).unwrap();
    let project = flp::project::load(&file).unwrap();
    let settings = session::settings_file::SettingsStore::user();
    let mut seen = BTreeSet::new();
    for channel in &project.channels {
        let Some(raw) = channel.sample_path.as_deref().filter(|path| !path.is_empty()) else {
            continue;
        };
        let resolved = session::plugins::resolve_sample(&settings, raw);
        if !seen.insert(resolved.clone()) {
            continue;
        }
        let metadata = std::fs::metadata(&resolved).ok();
        let header = engine::sample::length_from_header(std::path::Path::new(&resolved));
        println!(
            "{:?} name={:?} path={:?} bytes={:?} header={header:?}",
            channel.kind,
            channel.name,
            resolved,
            metadata.map(|m| m.len())
        );
    }

    for path in [
        r"C:\Users\kimaspc\Downloads\The Stupidest Rap - Don't Copy That Floppy.mp3",
        r"C:\Users\kimaspc\Downloads\Tokyo Reggie [CnKd3V-VpDs].mp3",
    ] {
        let started = std::time::Instant::now();
        let sample = engine::sample::load(std::path::Path::new(path)).unwrap();
        let decoded = started.elapsed();
        let waveform_started = std::time::Instant::now();
        let _wave = session::edit::playlist::Wave::from_sample(&sample);
        println!(
            "benchmark name={:?} frames={} decode={:?} waveform={:?}",
            std::path::Path::new(path).file_name(),
            sample.frames(),
            decoded,
            waveform_started.elapsed()
        );
    }
}
