use super::*;

/// The track menu entry `label` (searched in the submenus too): whether it is enabled, its command and its mark.
fn track_entry(a: &App, n: u16, label: &str) -> (bool, Cmd, Mark) {
    let items = track_items(&a.state, n);
    let all = items.iter().chain(items.iter().flat_map(|i| i.children.iter()));
    let found = all.filter(|i| i.label == label && !i.head).last().unwrap_or_else(|| panic!("no entry {label}"));
    (found.enabled, found.cmd.clone(), found.mark)
}

fn app() -> App {
    let mut app = App::new(None);
    app.state.session.project = crate::locked::Locked::new(crate::projects::test_project());
    app
}

fn asio(inputs: u16, outputs: u16) -> crate::device::DeviceInfo {
    crate::device::DeviceInfo {
        host: crate::device::ASIO,
        name: "Card".into(),
        rate: 48000,
        fixed: Some(256),
        buffers: None,
        channels: outputs,
        inputs,
        out_names: (1..=outputs).map(|c| format!("Out {c}")).collect(),
        in_names: vec!["Mic".into(), "Guitar".into(), "In 3".into()].into_iter().take(usize::from(inputs)).collect(),
        input_latency: None,
        rates: Vec::new(),
        sizes: Vec::new(),
        latency: None,
        instead: None,
    }
}
