// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

use crate::matrix::{LfoPoints, Point, MAX_POINTS};
use crate::shapes::ShapeBank;
use super::{Map, Preset, ValidationIssue, Value};

fn invalid(message: impl Into<String>) -> ValidationIssue {
    ValidationIssue::rejected("sections.lfo_shapes", "lfo_shapes", message)
}

impl Preset {
    pub fn set_shapes(&mut self, bank: &ShapeBank) -> Result<(), ValidationIssue> {
        bank.validate().map_err(invalid)?;
        let mut section = match self.sections.get("lfo_shapes") {
            None => Map::from([("version".into(), Value::UInt(1))]),
            Some(Value::Map(m)) if matches!(m.get("version"), Some(Value::UInt(1))) => m.clone(),
            Some(_) => return Err(invalid("Unsupported shape section")),
        };
        let lfos = bank
            .lfos
            .iter()
            .map(|shape| {
                Value::Array(
                    shape.points[..usize::from(shape.len)]
                        .iter()
                        .map(|p| {
                            Value::Array(vec![
                                Value::F32(p.x),
                                Value::F32(p.y),
                                Value::F32(p.curve),
                            ])
                        })
                        .collect(),
                )
            })
            .collect();
        section.insert("lfos".into(), Value::Array(lfos));
        self.sections
            .insert("lfo_shapes".into(), Value::Map(section));
        Ok(())
    }
}

pub(super) fn decode_shapes(value: &Value) -> Result<ShapeBank, ValidationIssue> {
    let Value::Map(m) = value else {
        return Err(invalid("Expected a map"));
    };
    if !matches!(m.get("version"), Some(Value::UInt(1))) {
        return Err(invalid("Unsupported shape version"));
    }
    let Some(Value::Array(lfos)) = m.get("lfos") else {
        return Err(invalid("Missing LFO curves"));
    };
    if lfos.len() != 4 {
        return Err(invalid("Expected four LFO curves"));
    }
    let mut bank = ShapeBank::default();
    for (shape, value) in bank.lfos.iter_mut().zip(lfos) {
        let Value::Array(points) = value else {
            return Err(invalid("Expected a point array"));
        };
        if !(2..=MAX_POINTS).contains(&points.len()) {
            return Err(invalid("Expected 2 to 16 points"));
        }
        *shape = LfoPoints {
            len: points.len() as u8,
            points: [Point::default(); MAX_POINTS],
        };
        for (point, value) in shape.points.iter_mut().zip(points) {
            let Value::Array(xyc) = value else {
                return Err(invalid("Expected point coordinates"));
            };
            let [Value::F32(x), Value::F32(y), Value::F32(curve)] = xyc.as_slice() else {
                return Err(invalid("Expected three float32 coordinates"));
            };
            *point = Point {
                x: *x,
                y: *y,
                curve: *curve,
            };
        }
    }
    bank.validate().map_err(invalid)?;
    Ok(bank)
}
