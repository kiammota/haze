// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later

//! Native stretch settings. The runtime also accepts the values imported from FLP.

use serde::{Deserialize, Deserializer, Serialize, Serializer};

use super::stretch_mode;

#[derive(Serialize, Deserialize)]
struct Settings {
    duration: Duration,
    pitch_cents: i32,
    multiplier_octaves: f64,
    method: Method,
}

#[derive(Serialize, Deserialize)]
enum Duration {
    Beats(f64),
    // Preserve non-finite imported values without changing their bit patterns.
    NonFinite(u32),
}

#[derive(Serialize, Deserialize)]
enum Method {
    Resample,
    Stretch,
    StretchPro,
    GenericE3,
    MonoE3,
    SliceStretch,
    SliceMap,
    Auto,
    GenericE2,
    TransientE2,
    MonoE2,
    SpeechE2,
    Other(i32),
}

impl From<i32> for Method {
    fn from(value: i32) -> Self {
        match value {
            stretch_mode::RESAMPLE => Self::Resample,
            stretch_mode::STRETCH => Self::Stretch,
            stretch_mode::STRETCH_PRO => Self::StretchPro,
            stretch_mode::E3_GENERIC => Self::GenericE3,
            stretch_mode::E3_MONO => Self::MonoE3,
            stretch_mode::SLICE_STRETCH => Self::SliceStretch,
            stretch_mode::SLICE_MAP => Self::SliceMap,
            stretch_mode::AUTO => Self::Auto,
            stretch_mode::E2_GENERIC => Self::GenericE2,
            stretch_mode::E2_TRANSIENT => Self::TransientE2,
            stretch_mode::E2_MONO => Self::MonoE2,
            stretch_mode::E2_SPEECH => Self::SpeechE2,
            other => Self::Other(other),
        }
    }
}

impl From<Method> for i32 {
    fn from(method: Method) -> Self {
        match method {
            Method::Resample => stretch_mode::RESAMPLE,
            Method::Stretch => stretch_mode::STRETCH,
            Method::StretchPro => stretch_mode::STRETCH_PRO,
            Method::GenericE3 => stretch_mode::E3_GENERIC,
            Method::MonoE3 => stretch_mode::E3_MONO,
            Method::SliceStretch => stretch_mode::SLICE_STRETCH,
            Method::SliceMap => stretch_mode::SLICE_MAP,
            Method::Auto => stretch_mode::AUTO,
            Method::GenericE2 => stretch_mode::E2_GENERIC,
            Method::TransientE2 => stretch_mode::E2_TRANSIENT,
            Method::MonoE2 => stretch_mode::E2_MONO,
            Method::SpeechE2 => stretch_mode::E2_SPEECH,
            Method::Other(value) => value,
        }
    }
}

pub(super) fn serialize<S>(stretch: &[u32; 4], serializer: S) -> Result<S::Ok, S::Error>
where
    S: Serializer,
{
    let time = f32::from_bits(stretch[0]);
    let duration = if time.is_finite() {
        Duration::Beats(f64::from(time) / 192.0)
    } else {
        Duration::NonFinite(stretch[0])
    };
    Settings {
        duration,
        pitch_cents: stretch[1] as i32,
        multiplier_octaves: f64::from(stretch[2] as i32) / 10_000.0,
        method: Method::from(stretch[3] as i32),
    }
    .serialize(serializer)
}

pub(super) fn deserialize<'de, D>(deserializer: D) -> Result<[u32; 4], D::Error>
where
    D: Deserializer<'de>,
{
    let settings = Settings::deserialize(deserializer)?;
    let time_bits = match settings.duration {
        Duration::Beats(beats) => {
            let time = (beats * 192.0) as f32;
            if !time.is_finite() {
                return Err(serde::de::Error::custom("Invalid stretch duration"));
            }
            time.to_bits()
        }
        Duration::NonFinite(bits) if !f32::from_bits(bits).is_finite() => bits,
        Duration::NonFinite(_) => {
            return Err(serde::de::Error::custom(
                "Invalid non-finite stretch duration",
            ));
        }
    };
    let multiplier = (settings.multiplier_octaves * 10_000.0).round();
    if !multiplier.is_finite()
        || multiplier < f64::from(i32::MIN)
        || multiplier > f64::from(i32::MAX)
    {
        return Err(serde::de::Error::custom("Invalid stretch multiplier"));
    }
    Ok([
        time_bits,
        settings.pitch_cents as u32,
        multiplier as i32 as u32,
        i32::from(settings.method) as u32,
    ])
}
