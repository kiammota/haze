// Copyright (C) 2026 Haze contributors
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Backend-neutral 2D draw commands for the CPU and GPU renderers.
//!
//! Commands use logical UI coordinates. A backend applies [`FrameInfo::scale`] when
//! converting them to device pixels. Each command carries its effective clip so a
//! backend does not need to reconstruct the UI's clip stack. Commands remain in
//! submission order; backends may batch adjacent compatible commands, but must not
//! reorder commands across different blend/order dependencies.
//!
//! This module deliberately contains no `wgpu` or `tiny-skia` types. Text shaping,
//! glyph-atlas references, and CPU-only path commands are added by their respective
//! renderer migration steps rather than leaking backend-specific objects into this
//! contract.

use std::fmt;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

use theme::Color;

use crate::Rect;
use crate::{GpuGlyphRun};

/// Physical dimensions and logical-to-device scale for one render target.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FrameInfo {
    width_px: u32,
    height_px: u32,
    scale: f32,
}

impl FrameInfo {
    /// Creates frame metadata. Zero-sized targets and non-finite/non-positive scales
    /// are rejected rather than being silently normalized differently by backends.
    pub fn new(width_px: u32, height_px: u32, scale: f32) -> Result<Self, FrameInfoError> {
        if width_px == 0 || height_px == 0 {
            return Err(FrameInfoError::EmptyExtent);
        }
        if !scale.is_finite() || scale <= 0.0 {
            return Err(FrameInfoError::InvalidScale);
        }
        Ok(Self {
            width_px,
            height_px,
            scale,
        })
    }

    pub const fn width_px(self) -> u32 {
        self.width_px
    }

    pub const fn height_px(self) -> u32 {
        self.height_px
    }

    pub const fn scale(self) -> f32 {
        self.scale
    }

    /// Target bounds in the same logical coordinate space used by `ui::Canvas`.
    pub fn logical_bounds(self) -> Rect {
        Rect::new(
            0.0,
            0.0,
            self.width_px as f32 / self.scale,
            self.height_px as f32 / self.scale,
        )
    }
}

/// Why frame metadata could not be constructed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FrameInfoError {
    EmptyExtent,
    InvalidScale,
}

impl fmt::Display for FrameInfoError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::EmptyExtent => f.write_str("draw-list target dimensions must be non-zero"),
            Self::InvalidScale => {
                f.write_str("draw-list scale must be finite and greater than zero")
            }
        }
    }
}

impl std::error::Error for FrameInfoError {}

/// Stable renderer-facing handle for a texture already registered with a backend.
///
/// The handle is intentionally opaque to `ui`; texture ownership, upload, eviction,
/// and device recovery remain responsibilities of the active renderer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct TextureId(u64);

impl TextureId {
    pub const fn from_raw(raw: u64) -> Self {
        Self(raw)
    }

    pub const fn raw(self) -> u64 {
        self.0
    }
}

/// A bounded, opaque RGB raster with a stable identity and explicit revisions.
/// Cloning a draw command shares its immutable pixels with the producer.
pub struct RasterImage {
    id: u64,
    revision: u64,
    width: u32,
    height: u32,
    pixels: Arc<[u32]>,
}

static NEXT_RASTER_ID: AtomicU64 = AtomicU64::new(1);

impl RasterImage {
    /// Images are limited to one megapixel, or four MiB of source pixels.
    pub fn new(width: u32, height: u32) -> Option<Self> {
        let len = (width as usize).checked_mul(height as usize)?;
        if len == 0 || len > 1_048_576 {
            return None;
        }
        Some(Self {
            id: NEXT_RASTER_ID.fetch_add(1, Ordering::Relaxed),
            revision: 0,
            width,
            height,
            pixels: vec![0; len].into(),
        })
    }

    pub fn pixels(&self) -> &[u32] {
        &self.pixels
    }

    pub fn dimensions(&self) -> (u32, u32) {
        (self.width, self.height)
    }

    /// Marks the image dirty before granting mutable access.
    pub fn pixels_mut(&mut self) -> &mut [u32] {
        if self.revision == u64::MAX {
            self.id = NEXT_RASTER_ID.fetch_add(1, Ordering::Relaxed);
            self.revision = 0;
        }
        self.revision += 1;
        Arc::make_mut(&mut self.pixels)
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct RasterCommand {
    pub(crate) id: u64,
    pub(crate) revision: u64,
    pub(crate) width: u32,
    pub(crate) height: u32,
    pub(crate) pixels: Arc<[u32]>,
    pub rect: Rect,
    pub clip: Rect,
}

/// Border parameters for a rounded-rectangle command.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DrawBorder {
    pub color: Color,
    pub width: f32,
}

/// One rounded rectangle in logical UI coordinates.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RoundedRectCommand {
    /// Original shape bounds. Do not replace these with the clipped bounds: the
    /// clip is a scissor, not a geometry transform.
    pub rect: Rect,
    pub radius: f32,
    pub fill: Color,
    pub border: Option<DrawBorder>,
    pub opacity: f32,
    pub gradient_bottom: Option<Color>,
    /// Effective logical clip, intersected with the render-target bounds.
    pub clip: Rect,
}

/// One textured quad in logical UI coordinates.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TextureQuadCommand {
    pub texture: TextureId,
    pub rect: Rect,
    /// UV rectangle in `(u0, v0, u1, v1)` order. Values are not clamped so atlas
    /// sub-regions and intentional flips remain representable.
    pub uv: [f32; 4],
    pub tint: Color,
    /// Effective logical clip, intersected with the render-target bounds.
    pub clip: Rect,
}

#[derive(Debug, Clone, PartialEq)]
pub struct TextRunCommand {
    pub run: GpuGlyphRun,
    pub x: f32,
    pub y: f32,
    pub color: Color,
    pub vertical: bool,
    pub clip: Rect,
}

/// A command in painter's order. New variants are added as individual primitive
/// families are migrated; this keeps the initial contract explicit and testable.
#[derive(Debug, Clone, PartialEq)]
pub enum DrawCommand {
    RoundedRect(RoundedRectCommand),
    TextureQuad(TextureQuadCommand),
    Raster(RasterCommand),
    TextRun(TextRunCommand),
}

/// Ordered, backend-neutral commands for a single frame.
#[derive(Debug, Clone)]
pub struct DrawList {
    frame: FrameInfo,
    commands: Vec<DrawCommand>,
}

impl DrawList {
    pub fn new(frame: FrameInfo) -> Self {
        Self::with_capacity(frame, 256)
    }

    pub fn with_capacity(frame: FrameInfo, capacity: usize) -> Self {
        Self {
            frame,
            commands: Vec::with_capacity(capacity),
        }
    }

    pub const fn frame(&self) -> FrameInfo {
        self.frame
    }

    pub fn commands(&self) -> &[DrawCommand] {
        &self.commands
    }

    pub fn len(&self) -> usize {
        self.commands.len()
    }

    pub fn is_empty(&self) -> bool {
        self.commands.is_empty()
    }

    pub fn clear(&mut self) {
        self.commands.clear();
    }

    pub(crate) fn trim_capacity(&mut self) {
        self.commands.shrink_to(256);
    }

    /// Appends a solid rectangle. A zero radius is represented by the same
    /// rounded-rectangle command used by the GPU SDF pipeline.
    pub fn push_rect(&mut self, rect: Rect, color: Color, clip: Rect) -> bool {
        self.push_rounded_rect(rect, 0.0, color, None, 1.0, clip)
    }

    /// Appends a filled rounded rectangle with optional border and opacity.
    /// Returns `false` when the geometry is invalid or completely clipped out.
    /// The stored geometry remains unclipped; only the stored scissor is narrowed.
    pub fn push_rounded_rect(
        &mut self,
        rect: Rect,
        radius: f32,
        fill: Color,
        border: Option<DrawBorder>,
        opacity: f32,
        clip: Rect,
    ) -> bool {
        let Some(clip) = self.effective_clip(rect, clip) else {
            return false;
        };
        if !radius.is_finite() || !opacity.is_finite() {
            return false;
        }
        let border = match border {
            Some(b) if b.width.is_finite() && b.width > 0.0 => Some(b),
            Some(_) => return false,
            None => None,
        };
        self.commands
            .push(DrawCommand::RoundedRect(RoundedRectCommand {
                rect,
                radius: radius.max(0.0),
                fill,
                border,
                opacity: opacity.clamp(0.0, 1.0),
                gradient_bottom: None,
                clip,
            }));
        true
    }

    /// Appends a vertical-gradient rounded rectangle.
    pub fn push_gradient_rounded_rect(
        &mut self,
        rect: Rect,
        radius: f32,
        top: Color,
        bottom: Color,
        opacity: f32,
        clip: Rect,
    ) -> bool {
        let Some(clip) = self.effective_clip(rect, clip) else {
            return false;
        };
        if !radius.is_finite() || !opacity.is_finite() {
            return false;
        }
        self.commands
            .push(DrawCommand::RoundedRect(RoundedRectCommand {
                rect,
                radius: radius.max(0.0),
                fill: top,
                border: None,
                opacity: opacity.clamp(0.0, 1.0),
                gradient_bottom: Some(bottom),
                clip,
            }));
        true
    }

    /// Appends a textured quad. Texture pixels are owned/uploaded by the renderer;
    /// this command only references the renderer's stable `TextureId`.
    pub fn push_texture_quad(
        &mut self,
        texture: TextureId,
        rect: Rect,
        uv: [f32; 4],
        tint: Color,
        clip: Rect,
    ) -> bool {
        let Some(clip) = self.effective_clip(rect, clip) else {
            return false;
        };
        if uv.iter().any(|v| !v.is_finite()) {
            return false;
        }
        self.commands
            .push(DrawCommand::TextureQuad(TextureQuadCommand {
                texture,
                rect,
                uv,
                tint,
                clip,
            }));
        true
    }

    /// Records a snapshot in painter's order. Unchanged images can reuse their GPU upload.
    pub fn push_raster(&mut self, image: &RasterImage, rect: Rect, clip: Rect) -> bool {
        let Some(clip) = self.effective_clip(rect, clip) else {
            return false;
        };
        self.commands.push(DrawCommand::Raster(RasterCommand {
            id: image.id,
            revision: image.revision,
            width: image.width,
            height: image.height,
            pixels: image.pixels.clone(),
            rect,
            clip,
        }));
        true
    }

    pub fn push_text_run(
        &mut self,
        run: GpuGlyphRun,
        x: f32,
        y: f32,
        color: Color,
        vertical: bool,
        clip: Rect,
    ) -> bool {
        let scale = self.frame.scale();
        // Marks and italic glyphs may extend outside the advance or have zero advance.
        let mut pen = 0.0f32;
        let mut bounds: Option<(f32, f32, f32, f32)> = None;
        for glyph in &run.glyphs {
            if glyph.width > 0 && glyph.height > 0 {
                let left = pen.round() + glyph.xmin as f32;
                let top = run.ascent as f32 - glyph.ymin as f32 - glyph.height as f32;
                let right = left + glyph.width as f32;
                let bottom = top + glyph.height as f32;
                let (left, top, right, bottom) = if vertical {
                    (top, -left, bottom, -left + glyph.width as f32)
                } else {
                    (left, top, right, bottom)
                };
                bounds = Some(match bounds {
                    Some((l, t, r, b)) => (l.min(left), t.min(top), r.max(right), b.max(bottom)),
                    None => (left, top, right, bottom),
                });
            }
            pen += glyph.advance;
        }
        let Some((left, top, right, bottom)) = bounds else {
            return false;
        };
        let rect = Rect::new(
            x + left / scale,
            y + top / scale,
            (right - left) / scale,
            (bottom - top) / scale,
        );
        let Some(clip) = self.effective_clip(rect, clip) else {
            return false;
        };
        self.commands.push(DrawCommand::TextRun(TextRunCommand {
            run,
            x,
            y,
            color,
            vertical,
            clip,
        }));
        true
    }

    fn effective_clip(&self, rect: Rect, clip: Rect) -> Option<Rect> {
        if !is_finite_rect(rect) || !is_finite_rect(clip) || rect.is_empty() || clip.is_empty() {
            return None;
        }
        let clip = clip.intersect(&self.frame.logical_bounds());
        if clip.is_empty() || rect.intersect(&clip).is_empty() {
            return None;
        }
        Some(clip)
    }
}

fn is_finite_rect(rect: Rect) -> bool {
    rect.x.is_finite() && rect.y.is_finite() && rect.w.is_finite() && rect.h.is_finite()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn frame() -> FrameInfo {
        FrameInfo::new(800, 600, 2.0).unwrap()
    }

    fn color() -> Color {
        Color::rgb(0x336699)
    }

    #[test]
    fn frame_info_rejects_empty_targets_and_invalid_scale() {
        assert_eq!(
            FrameInfo::new(0, 100, 1.0),
            Err(FrameInfoError::EmptyExtent)
        );
        assert_eq!(
            FrameInfo::new(100, 0, 1.0),
            Err(FrameInfoError::EmptyExtent)
        );
        assert_eq!(
            FrameInfo::new(100, 100, 0.0),
            Err(FrameInfoError::InvalidScale)
        );
        assert_eq!(
            FrameInfo::new(100, 100, f32::NAN),
            Err(FrameInfoError::InvalidScale)
        );
        assert_eq!(frame().logical_bounds(), Rect::new(0.0, 0.0, 400.0, 300.0));
    }

    #[test]
    fn commands_keep_submission_order_and_logical_geometry() {
        let mut list = DrawList::new(frame());
        let rect = Rect::new(10.0, 12.0, 80.0, 24.0);
        assert!(list.push_rect(rect, color(), Rect::new(0.0, 0.0, 400.0, 300.0)));
        assert!(list.push_texture_quad(
            TextureId::from_raw(7),
            Rect::new(12.0, 14.0, 16.0, 16.0),
            [0.25, 0.5, 0.5, 0.75],
            color(),
            Rect::new(0.0, 0.0, 400.0, 300.0),
        ));

        assert_eq!(list.len(), 2);
        assert!(matches!(list.commands()[0], DrawCommand::RoundedRect(_)));
        assert!(matches!(list.commands()[1], DrawCommand::TextureQuad(_)));
        let DrawCommand::RoundedRect(command) = list.commands()[0] else {
            panic!("first command must be a rectangle")
        };
        assert_eq!(command.rect, rect);
        assert_eq!(command.radius, 0.0);
        assert_eq!(command.opacity, 1.0);
    }

    #[test]
    fn clipping_culls_invisible_commands_without_changing_geometry() {
        let mut list = DrawList::new(frame());
        let shape = Rect::new(90.0, 90.0, 40.0, 30.0);
        assert!(!list.push_rect(shape, color(), Rect::new(0.0, 0.0, 20.0, 20.0)));
        assert!(list.is_empty());

        assert!(list.push_rect(shape, color(), Rect::new(100.0, 100.0, 40.0, 40.0)));
        let DrawCommand::RoundedRect(command) = list.commands()[0] else {
            panic!("expected rectangle")
        };
        assert_eq!(command.rect, shape);
        assert_eq!(command.clip, Rect::new(100.0, 100.0, 40.0, 40.0));
    }

    #[test]
    fn clip_is_intersected_with_frame_bounds() {
        let mut list = DrawList::new(frame());
        assert!(list.push_rect(
            Rect::new(390.0, 290.0, 20.0, 20.0),
            color(),
            Rect::new(380.0, 280.0, 40.0, 40.0),
        ));
        let DrawCommand::RoundedRect(command) = list.commands()[0] else {
            panic!("expected rectangle")
        };
        assert_eq!(command.clip, Rect::new(380.0, 280.0, 20.0, 20.0));
    }

    #[test]
    fn invalid_geometry_and_texture_coordinates_are_rejected() {
        let mut list = DrawList::new(frame());
        assert!(!list.push_rect(
            Rect::new(f32::NAN, 0.0, 10.0, 10.0),
            color(),
            Rect::new(0.0, 0.0, 400.0, 300.0),
        ));
        assert!(!list.push_texture_quad(
            TextureId::from_raw(1),
            Rect::new(0.0, 0.0, 10.0, 10.0),
            [0.0, 0.0, f32::INFINITY, 1.0],
            color(),
            Rect::new(0.0, 0.0, 400.0, 300.0),
        ));
        assert!(list.is_empty());
    }

    #[test]
    fn rounded_rect_parameters_are_normalized_and_border_is_validated() {
        let mut list = DrawList::new(frame());
        assert!(list.push_rounded_rect(
            Rect::new(1.0, 2.0, 20.0, 10.0),
            -4.0,
            color(),
            Some(DrawBorder {
                color: color(),
                width: 1.5
            }),
            2.0,
            Rect::new(0.0, 0.0, 400.0, 300.0),
        ));
        let DrawCommand::RoundedRect(command) = list.commands()[0] else {
            panic!("expected rectangle")
        };
        assert_eq!(command.radius, 0.0);
        assert_eq!(command.opacity, 1.0);
        assert_eq!(command.border.unwrap().width, 1.5);

        assert!(!list.push_rounded_rect(
            Rect::new(1.0, 2.0, 20.0, 10.0),
            2.0,
            color(),
            Some(DrawBorder {
                color: color(),
                width: f32::NAN
            }),
            1.0,
            Rect::new(0.0, 0.0, 400.0, 300.0),
        ));
    }

    #[test]
    fn vertical_gradients_are_recorded_in_submission_order() {
        let mut list = DrawList::new(frame());
        assert!(list.push_gradient_rounded_rect(
            Rect::new(4.0, 6.0, 30.0, 20.0),
            3.0,
            color(),
            theme::Color::rgb(0xabcdef),
            1.0,
            Rect::new(0.0, 0.0, 400.0, 300.0),
        ));
        let DrawCommand::RoundedRect(command) = list.commands()[0] else {
            panic!("expected rounded rectangle")
        };
        assert_eq!(command.gradient_bottom, Some(theme::Color::rgb(0xabcdef)));
    }

    #[test]
    fn text_runs_keep_glyph_atlas_data_and_clip() {
        let mut list = DrawList::new(frame());
        let run = crate::GpuGlyphRun {
            glyphs: vec![crate::GpuGlyph {
                key: 7,
                coverage: vec![255, 255, 255, 128],
                width: 1,
                height: 1,
                xmin: 0,
                ymin: 0,
                advance: 8.0,
            }],
            advance: 8.0,
            ascent: 12,
        };
        assert!(list.push_text_run(
            run,
            10.0,
            20.0,
            color(),
            false,
            Rect::new(0.0, 0.0, 400.0, 300.0),
        ));
        let DrawCommand::TextRun(command) = &list.commands()[0] else {
            panic!("expected text run")
        };
        assert_eq!(command.run.glyphs.len(), 1);
        assert_eq!(command.run.glyphs[0].key, 7);
    }

    #[test]
    fn zero_advance_marks_are_culled_by_their_ink_bounds() {
        let mut list = DrawList::new(frame());
        let run = crate::GpuGlyphRun {
            glyphs: vec![crate::GpuGlyph {
                key: 9,
                coverage: vec![255; 16],
                width: 2,
                height: 2,
                xmin: -2,
                ymin: 8,
                advance: 0.0,
            }],
            advance: 0.0,
            ascent: 12,
        };
        assert!(list.push_text_run(
            run.clone(),
            10.0,
            10.0,
            color(),
            false,
            Rect::new(0.0, 0.0, 400.0, 300.0)
        ));
        assert_eq!(list.commands().len(), 1);
        // The vertical renderer places this mark below its origin.
        assert!(list.push_text_run(
            run,
            10.0,
            10.0,
            color(),
            true,
            Rect::new(0.0, 11.0, 20.0, 2.0)
        ));
    }
}
