fn main() {
    let path = std::path::Path::new(r"C:\repos\reagge\reagge.flp");
    let bytes = std::fs::read(path).unwrap();
    let file = flp::FlpFile::parse(&bytes).unwrap();
    let project = flp::project::load(&file).unwrap();
    println!(
        "channels={} arrangements={} tempo={:?}",
        project.channels.len(),
        project.arrangements.len(),
        project.tempo
    );
    for (row, channel) in project.channels.iter().enumerate() {
        if channel.sample_path.is_some() {
            println!(
                "{row}: kind={:?} name={:?} sample={:?} stretch={:?}",
                channel.kind, channel.name, channel.sample_path, channel.sound.stretch
            );
        }
    }
}
