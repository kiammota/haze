/// spec: audio/track-io.md §2.1: pairs first, then each input alone; outputs in pairs, else one entry.
#[test]
fn device_inputs_and_outputs_are_numbered_as_stored() {
    let d = asio(3, 5);
    let (pairs, monos) = input_choices(crate::device::InputSource::of_asio(&d).as_ref());
    assert_eq!(pairs, [(0, "Mic - Guitar".to_string())]);
    assert_eq!(monos, [(1, "Mic".to_string()), (2, "Guitar".to_string()), (3, "In 3".to_string())]);
    assert_eq!(
        output_choices(Some(&d)),
        [(0, "Out 1 - Out 2".to_string()), (1, "Out 3 - Out 4".to_string())],
        "a last odd output is not offered"
    );
    assert_eq!(output_choices(Some(&asio(0, 1))), [(0, "Out 1".to_string())]);
    let wasapi = crate::device::DeviceInfo { host: "WASAPI", name: "Speakers".into(), ..asio(0, 2) };
    assert_eq!(crate::device::InputSource::of_asio(&wasapi), None, "an ASIO driver's inputs only under ASIO");
    let mic = crate::device::InputSource::of_system("Microphone", 2);
    assert_eq!(
        input_choices(Some(&mic)),
        (vec![(0, "Left - Right".to_string())], vec![(1, "Left".to_string()), (2, "Right".to_string())]),
        "the system's input device"
    );
    assert_eq!(
        input_choices(Some(&crate::device::InputSource::of_system("Headset", 1))),
        (vec![], vec![(0, "In 1".to_string())])
    );
    assert_eq!(output_choices(Some(&wasapi)), [(0, "Speakers".to_string())]);
    assert_eq!(choice_label(-1, &pairs), "(none)");
    assert_eq!(choice_label(4, &monos), "(not available)");
}

/// spec: audio/track-io.md §2.6: the latency menus; values typed in ms, samples or beats; one undo step each.
#[test]
fn latency_settings_are_typed_in_and_undo() {
    use crate::typein::{LatUnit, Target};
    use crate::typein_ui::parse;
    use crate::typein_ui::accept;
    let mut a = app();
    a.state.set_tempo(120.0);
    // The app's tick gives the tracks their ids, which the undo steps name them by.
    a.state.session.control.settle(a.state.session.project.project_mut_for_test());
    let labels = |p: &Popup| p.items.iter().map(|i| (i.label.to_string(), i.enabled)).collect::<Vec<_>>();
    let out = labels(&latency_menu(&a.state.session, 2, false, 0.0, 0.0));
    assert_eq!(out[0].0, "Track latency: (none)");
    assert_eq!(out[1], ("Reset".to_string(), false), "nothing to reset");
    assert!(out[2..5].iter().all(|(_, on)| *on));
    assert!(out.iter().any(|(l, on)| l == "Delay audio output" && *on));
    assert!(out.iter().any(|(l, on)| l == "Never" && !on), "the bypass stays greyed");
    let input = labels(&latency_menu(&a.state.session, 2, true, 0.0, 0.0));
    assert_eq!(input[0].0, "Input latency: (none)");
    assert_eq!(input.last().unwrap().0, "Adjust position of recorded audio");
    // ms, beats (500 ms at 120 BPM), with or without the unit; text that is no number changes nothing.
    let t = Target::Latency(2, false, LatUnit::Ms);
    assert_eq!(parse(t, false, "12.5 ms"), Some(12.5));
    assert_eq!(parse(t, false, "12.5%"), None);
    accept(&mut a.state, t, false, "12.5");
    assert_eq!(track(&a.state.session, 2).unwrap().latency_out, 12.5);
    assert_eq!(crate::typein_ui::text(&a.state, Target::Latency(2, false, LatUnit::Beats), false), "0.025");
    accept(&mut a.state, Target::Latency(2, true, LatUnit::Beats), false, "0.5 beats");
    assert_eq!(track(&a.state.session, 2).unwrap().latency_in, 250.0);
    accept(&mut a.state, Target::Latency(2, true, LatUnit::Beats), false, "x");
    accept(&mut a.state, t, false, "5000");
    assert_eq!(track(&a.state.session, 2).unwrap().latency_out, 1000.0, "kept within a second");
    assert!(labels(&latency_menu(&a.state.session, 2, false, 0.0, 0.0))[1].1, "Reset");
    run(&mut a, MCmd::Latency(2, false, None));
    assert_eq!(track(&a.state.session, 2).unwrap().latency_out, 0.0);
    assert_eq!(latency_text(250.0), "250 ms");
    assert_eq!(latency_text(-1.25), "-1.25 ms");
    // Each change is one step, undone in turn.
    crate::history_ui::undo(&mut a.state);
    assert_eq!(track(&a.state.session, 2).unwrap().latency_out, 1000.0);
    crate::history_ui::undo(&mut a.state);
    crate::history_ui::undo(&mut a.state);
    assert_eq!(track(&a.state.session, 2).unwrap().latency_in, 0.0);
    assert_eq!(track(&a.state.session, 2).unwrap().latency_out, 12.5);
}

/// The latency menus' checks, Adjust position of recorded audio and Delay audio output: on by default, each click one
/// "Track latency" step that undoes; Delay audio output is greyed on the master.
#[test]
fn latency_checks_toggle_and_undo() {
    let mut a = app();
    a.state.session.control.settle(a.state.session.project.project_mut_for_test());
    let entry = |a: &App, t: u16, input: bool, label: &str| {
        let m = latency_menu(&a.state.session, t, input, 0.0, 0.0);
        let i = m.items.iter().find(|i| i.label == label).unwrap();
        (i.enabled, i.mark == Mark::Check(true), i.cmd.clone())
    };
    let (enabled, on, cmd) = entry(&a, 2, false, "Delay audio output");
    assert!(enabled && on);
    assert_eq!(cmd, Cmd::Mixer(MCmd::LatencyCheck(2, false, false)));
    assert!(!entry(&a, 0, false, "Delay audio output").0, "greyed on the master");
    run(&mut a, MCmd::LatencyCheck(2, false, false));
    assert!(!track(&a.state.session, 2).unwrap().delay_output);
    assert!(!entry(&a, 2, false, "Delay audio output").1, "unchecked");
    let (enabled, on, _) = entry(&a, 2, true, "Adjust position of recorded audio");
    assert!(enabled && on);
    run(&mut a, MCmd::LatencyCheck(2, true, false));
    assert!(!track(&a.state.session, 2).unwrap().adjust_recorded);
    assert!(track(&a.state.session, 3).unwrap().delay_output, "other tracks keep theirs");
    crate::history_ui::undo(&mut a.state);
    assert!(track(&a.state.session, 2).unwrap().adjust_recorded);
    crate::history_ui::undo(&mut a.state);
    assert!(track(&a.state.session, 2).unwrap().delay_output);
}

/// spec: audio/track-io.md §1.3, §1.4, §2.3: the record menu; choosing an input asks once; the edits undo, arming
/// is no edit.
#[test]
fn choosing_an_input_asks_to_record_it_alone() {
    use crate::dialog::{Body, DHit};
    let mut a = app();
    let menu = record_menu(&a.state, 0.0, 0.0);
    let marked: Vec<&str> =
        menu.items.iter().filter(|i| i.mark == Mark::Radio(true)).map(|i| i.label.as_ref()).collect();
    assert_eq!(marked, ["Post EQ", "When armed"]);
    run(&mut a, MCmd::Input(1, 0));
    assert_eq!(track(&a.state.session, 1).unwrap().audio_in, 0);
    assert!(matches!(a.state.dialogs.last().map(|d| &d.body), Some(Body::Msg(m)) if m.title == "External input"));
    a.dialog_click(DHit::Button(0));
    assert_eq!(track(&a.state.session, 1).unwrap().rec_source, model::REC_EXTERNAL, "Yes");
    // Another input, or one chosen while the source is External input only: no question.
    run(&mut a, MCmd::Input(1, 2));
    assert!(a.state.dialogs.is_empty());
    // No, remembered: the next track is not asked and keeps its source.
    run(&mut a, MCmd::Input(2, 1));
    a.dialog_click(DHit::Remember);
    a.dialog_click(DHit::Button(1));
    assert_eq!(crate::prefs::choice(&crate::prefs::EXTERNAL_INPUT), "Keep the record source");
    run(&mut a, MCmd::Input(3, 1));
    assert!(a.state.dialogs.is_empty());
    assert_eq!(track(&a.state.session, 3).unwrap().rec_source, model::REC_POST_EQ);
    crate::prefs::set_choice(&crate::prefs::EXTERNAL_INPUT, 0);
    // Choosing an input armed the track (spec: audio/disk-recording.md §4). The edits undo; arming is kept through
    // them.
    assert!(track(&a.state.session, 3).unwrap().armed);
    run(&mut a, MCmd::Monitor(3, model::MONITOR_ON));
    run(&mut a, MCmd::Output(3, 1));
    crate::history_ui::undo(&mut a.state);
    crate::history_ui::undo(&mut a.state);
    let m = track(&a.state.session, 3).unwrap();
    assert_eq!((m.audio_out, m.monitor, m.armed), (-1, model::MONITOR_ARMED, true));
    assert!(m.monitored(), "armed with an input");
    crate::history_ui::undo(&mut a.state);
    assert!(!track(&a.state.session, 3).unwrap().monitored(), "no input");
}

/// Options ▸ Plugin delay compensation ▸ Automatic (spec: audio/delay-compensation.md "Automatic"): ticked on a new
/// project; a pick flips it as one undo step and the engine follows it.
#[test]
fn automatic_delay_compensation_is_a_project_switch() {
    let mut a = app();
    let auto = |a: &App| {
        let m = options_menu(&a.state, 0.0, 0.0);
        let pdc = m.items.iter().find(|i| i.label == "Plugin delay compensation").unwrap();
        pdc.children
            .iter()
            .find(|i| i.label == "Automatic")
            .map(|i| (i.enabled, i.mark, i.cmd.clone()))
            .unwrap()
    };
    assert_eq!(auto(&a), (true, Mark::Check(true), Cmd::Mixer(MCmd::PdcAuto)));
    assert_eq!(run(&mut a, MCmd::PdcAuto).as_deref(), Some("Automatic plugin delay compensation off"));
    assert!(a.state.session.project.pdc_off);
    assert_eq!(auto(&a).1, Mark::Check(false));
    crate::history_ui::undo(&mut a.state);
    assert!(!a.state.session.project.pdc_off, "one undo step");
}
