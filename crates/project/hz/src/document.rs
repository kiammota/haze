// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later

//! Versioned Haze project payload stored in the HZ archive.

use serde::{Deserialize, Serialize};

use crate::settings::Settings;

pub const MAGIC: &[u8; 8] = b"HAZEPRJ\0";
pub const VERSION: u32 = 1;

#[derive(Debug, Clone, PartialEq)]
pub struct Document {
    pub project: model::Project,
    pub settings: Settings,
}

impl Document {
    /// Takes a snapshot of the project with default application settings.
    pub fn from_project(project: &model::Project) -> Self {
        Self {
            project: project.clone(),
            settings: Settings::default(),
        }
    }

    /// Encodes this document as a native project payload.
    pub fn to_bytes(&self) -> Result<Vec<u8>, String> {
        crate::encoder::encode(&self.project, &self.settings)
    }
}

pub fn is_native(bytes: &[u8]) -> bool {
    bytes.starts_with(MAGIC)
}

/// Checks addresses that must fit the runtime routing representation.
pub(crate) fn validate(project: &model::Project) -> Result<(), String> {
    for link in &project.controller_links {
        if matches!(link.controller, model::ControllerSource::MixerSlot(track, _) if track >= 128) {
            return Err("Invalid controller mixer slot".into());
        }
    }
    Ok(())
}

/// Version one serializes the same model used by the engine and editor.
/// Changing this wire layout requires a new version.
#[derive(Serialize, Deserialize)]
pub(crate) struct VersionOne {
    pub project: model::Project,
    pub settings: Settings,
}

#[cfg(test)]
mod tests {
    use super::*;
    use model::{Arrangement, Clip, ClipSource, ControllerLink, MixerTrack, SlotPlugin, target};

    #[test]
    fn native_roundtrip_preserves_routing_plugins_automation_and_clip_edits() {
        let mut project = model::Project {
            ppq: 96,
            tempo: Some(137.5),
            ..Default::default()
        };
        let mut track = MixerTrack::new(1);
        track.routes = vec![0, 2];
        track.send_levels = vec![(2, 0.35)];
        track.slots[0] = Some(SlotPlugin {
            id: model::Id(42),
            name: "Unavailable plugin".into(),
            state: vec![0, 255, 17, 0],
        });
        project.mixer.push(track);
        let target = target::slot_param(1, 0, 17);
        project
            .automations
            .push(model::new_automation(2, target, 0.25, 8.0));
        let mut link = ControllerLink::new(target::slot_place(1, 0), 3, target);
        link.smooth = true;
        link.formula = Some("1-Input".into());
        project.controller_links.push(link);
        let mut clip = Clip::new(192, 384, 1, ClipSource::Channel(0));
        clip.set_pitch_cents(-723);
        clip.set_clip_pan(0.42);
        clip.set_gain(1.5);
        clip.set_reversed(true);
        project.arrangements.push(Arrangement {
            clips: vec![clip],
            ..Default::default()
        });
        let settings = Settings {
            entries: vec![crate::settings::Setting::new(240, vec![7, 9])],
        };

        let bytes = crate::encoder::encode(&project, &settings).unwrap();
        let restored = crate::decoder::decode(&bytes).unwrap();
        assert_eq!(restored.project, project);
        assert_eq!(restored.settings, settings);
        assert_eq!(
            restored.project.mixer[0].slots[0].as_ref().unwrap().id.0,
            42
        );
        assert_eq!(
            crate::encoder::encode(&restored.project, &restored.settings).unwrap(),
            bytes
        );
    }

    #[test]
    fn stretch_settings_roundtrip_without_losing_imported_values() {
        let cases = [
            [0, 0, 0, 0],
            [768f32.to_bits(), (-1200i32) as u32, 10_000, 9],
            [
                f32::MIN_POSITIVE.to_bits(),
                i32::MIN as u32,
                i32::MAX as u32,
                (-2i32) as u32,
            ],
            [0x7fc0_1234, 0, (-20_000i32) as u32, 42],
        ];
        for stretch in cases {
            let sound = model::ChannelSound {
                stretch,
                ..Default::default()
            };
            let bytes = postcard::to_allocvec(&sound).unwrap();
            let restored: model::ChannelSound = postcard::from_bytes(&bytes).unwrap();
            assert_eq!(restored.stretch, stretch);
        }
    }

    #[test]
    fn rejects_legacy_unknown_versions_truncation_and_trailing_bytes() {
        assert!(crate::decoder::decode(b"FLhd").is_err());
        assert!(crate::decoder::decode(MAGIC).is_err());
        let mut bytes =
            crate::encoder::encode(&model::Project::default(), &Settings::default()).unwrap();
        bytes[8..12].copy_from_slice(&2u32.to_le_bytes());
        assert!(
            crate::decoder::decode(&bytes)
                .unwrap_err()
                .contains("Unsupported")
        );
        bytes[8..12].copy_from_slice(&VERSION.to_le_bytes());
        bytes.push(0);
        assert!(crate::decoder::decode(&bytes).is_err());
        bytes.truncate(13);
        assert!(crate::decoder::decode(&bytes).is_err());
    }

    #[test]
    fn rejects_invalid_controller_locations() {
        let mut project = model::Project::default();
        let mut link = ControllerLink::new(0, 0, 0);
        link.controller = model::ControllerSource::MixerSlot(128, 0);
        project.controller_links.push(link);
        assert!(crate::encoder::encode(&project, &Settings::default()).is_err());
    }
}
