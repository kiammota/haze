// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Enumerate the native backend selected by Haze without opening an audio stream.
//! Run with `cargo test -p session --test native_audio_probe -- --ignored --nocapture`.

#[test]
#[ignore = "explicit native audio capability probe; does not open streams"]
fn native_audio_capabilities() {
    println!("NATIVE_AUDIO_PHYSICAL_IO=HARDWARE_REQUIRED status=SKIP");

    #[cfg(feature = "device")]
    {
        use cpal::traits::{DeviceTrait, HostTrait};
        use session::audio_cfg::{self, AudioCfg};

        let host = audio_cfg::host(&AudioCfg::default());
        let host_name = host.id().name();
        let devices = match host.devices() {
            Ok(devices) => devices,
            Err(error) => {
                eprintln!("NATIVE_AUDIO_ENUMERATION=FAIL host={host_name} error={error}");
                panic!("native audio device enumeration failed");
            }
        };
        let mut total = 0;
        let mut inputs = 0;
        let mut outputs = 0;
        for device in devices {
            total += 1;
            if device.supports_input() && audio_cfg::recordable(&device) {
                inputs += 1;
            }
            if device.supports_output() && audio_cfg::listed(&device) {
                outputs += 1;
            }
        }
        println!(
            "NATIVE_AUDIO_ENUMERATION=PASS host={host_name} devices={total} inputs={inputs} outputs={outputs}"
        );
    }

    #[cfg(not(feature = "device"))]
    println!("NATIVE_AUDIO_ENUMERATION=SKIP reason=device_feature_disabled");
}
