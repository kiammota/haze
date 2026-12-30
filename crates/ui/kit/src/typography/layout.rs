// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Single-line Unicode shaping with per-grapheme font fallback.

use std::collections::HashMap;
use std::io;
use std::ops::Range;

use swash::shape::{Direction, ShapeContext};
use swash::text::{Codepoint, Script};
use swash::{FontRef, Setting};
use unicode_bidi::BidiInfo;
use unicode_segmentation::UnicodeSegmentation;

use super::{FontBook, FontId};

#[derive(Debug, Clone)]
pub struct ShapedGlyph {
    pub font: FontId,
    pub glyph: u16,
    /// Position relative to the pen, in device pixels, with positive y upwards.
    pub x: f32,
    pub y: f32,
    pub advance: f32,
    pub source: Range<usize>,
}

#[derive(Debug, Clone, Default)]
pub struct ShapedLine {
    pub glyphs: Vec<ShapedGlyph>,
    pub width: f32,
    pub ascent: f32,
    pub descent: f32,
}

pub struct TextLayout {
    book: FontBook,
    context: ShapeContext,
    fallback: HashMap<(FontId, String), Option<FontId>>,
    face_count: usize,
}

impl Default for TextLayout {
    fn default() -> Self {
        Self {
            book: FontBook::default(),
            context: ShapeContext::new(),
            fallback: HashMap::new(),
            face_count: 0,
        }
    }
}

#[derive(Clone)]
struct Item {
    range: Range<usize>,
    font: FontId,
    script: Script,
}

impl TextLayout {
    pub fn book(&self) -> &FontBook {
        &self.book
    }

    /// Mutating or replacing the book invalidates all fallback selections.
    pub fn book_mut(&mut self) -> &mut FontBook {
        self.fallback.clear();
        self.face_count = 0;
        &mut self.book
    }

    pub(super) fn font_data(&mut self, id: FontId) -> io::Result<std::sync::Arc<[u8]>> {
        self.book.data(id)
    }

    /// Shape a single line in device pixels. Axis values use OpenType tags and design units.
    /// Missing graphemes are resolved as a unit, preserving combining marks and joiners.
    pub fn shape_line(
        &mut self,
        primary: FontId,
        text: &str,
        size: f32,
        axes: &[([u8; 4], f32)],
    ) -> io::Result<ShapedLine> {
        if !(size.is_finite() && 0.0 < size && size <= 2048.0) || text.contains(['\n', '\r']) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "expected one line and a font size in (0, 2048]",
            ));
        }
        if self.book.info(primary).is_none() {
            return Err(io::Error::new(io::ErrorKind::NotFound, "unknown font"));
        }
        let mut line = ShapedLine::default();
        let bidi = BidiInfo::new(text, None);
        for paragraph in &bidi.paragraphs {
            let (levels, runs) = bidi.visual_runs(paragraph, paragraph.range.clone());
            for range in runs {
                let rtl = levels[range.start].is_rtl();
                let mut items: Vec<Item> = Vec::new();
                let mut script = text[range.clone()]
                    .chars()
                    .map(|c| c.script())
                    .find(|s| !matches!(s, Script::Common | Script::Inherited | Script::Unknown))
                    .unwrap_or(Script::Latin);
                for (offset, grapheme) in text[range.clone()].grapheme_indices(true) {
                    let start = range.start + offset;
                    let end = start + grapheme.len();
                    if let Some(s) = grapheme.chars().map(|c| c.script()).find(|s| {
                        !matches!(s, Script::Common | Script::Inherited | Script::Unknown)
                    }) {
                        script = s;
                    }
                    let font = self.pick_font(primary, grapheme)?;
                    if let Some(last) = items.last_mut()
                        && last.font == font
                        && last.script == script
                        && last.range.end == start
                    {
                        last.range.end = end;
                    } else {
                        items.push(Item {
                            range: start..end,
                            font,
                            script,
                        });
                    }
                }
                if rtl {
                    items.reverse();
                }
                for item in items {
                    let info = self.book.info(item.font).unwrap().clone();
                    let data = self.book.data(item.font)?;
                    let font = FontRef::from_index(&data, info.index).ok_or_else(|| {
                        io::Error::new(io::ErrorKind::InvalidData, "font face no longer exists")
                    })?;
                    let variations = axes.iter().filter_map(|(tag, value)| {
                        let axis = info.axes.iter().find(|axis| axis.tag == *tag)?;
                        value.is_finite().then_some(Setting {
                            tag: u32::from_be_bytes(*tag),
                            value: value.clamp(axis.min, axis.max),
                        })
                    });
                    let mut shaper = self
                        .context
                        .builder_with_id(font, [info.fingerprint, info.index as u64])
                        .script(item.script)
                        .direction(if rtl {
                            Direction::RightToLeft
                        } else {
                            Direction::LeftToRight
                        })
                        .size(size)
                        .variations(variations)
                        .build();
                    let metrics = shaper.metrics();
                    line.ascent = line.ascent.max(metrics.ascent);
                    line.descent = line.descent.max(metrics.descent);
                    shaper.add_str(&text[item.range.clone()]);
                    let mut clusters = Vec::new();
                    shaper.shape_with(|cluster| {
                        let source = (item.range.start + cluster.source.start as usize)
                            ..(item.range.start + cluster.source.end as usize);
                        clusters.push(
                            cluster
                                .glyphs
                                .iter()
                                .map(|g| ShapedGlyph {
                                    font: item.font,
                                    glyph: g.id,
                                    x: g.x,
                                    y: g.y,
                                    advance: g.advance,
                                    source: source.clone(),
                                })
                                .collect::<Vec<_>>(),
                        );
                    });
                    // The shaper emits logical clusters. Preserve glyph order within each cluster.
                    if rtl {
                        clusters.reverse();
                    }
                    for glyph in clusters.into_iter().flatten() {
                        line.width += glyph.advance;
                        line.glyphs.push(glyph);
                    }
                }
            }
        }
        Ok(line)
    }

    fn covers(&mut self, id: FontId, text: &str) -> io::Result<bool> {
        Ok(self
            .book
            .info(id)
            .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "unknown font"))?
            .covers(text))
    }

    fn pick_font(&mut self, primary: FontId, text: &str) -> io::Result<FontId> {
        if self.covers(primary, text)? {
            return Ok(primary);
        }
        if self.face_count != self.book.faces().len() {
            self.fallback.clear();
            self.face_count = self.book.faces().len();
        }
        let key = (primary, text.to_owned());
        if let Some(&id) = self.fallback.get(&key) {
            return Ok(id.unwrap_or(primary));
        }
        let base = self.book.info(primary).unwrap();
        let (weight, italic) = (base.weight, base.italic);
        let mut found = None;
        for discover in [false, true] {
            if discover {
                self.book.discover_system();
            }
            let mut candidates: Vec<_> = self
                .book
                .faces()
                .iter()
                .map(|f| {
                    (
                        f.id,
                        (u16::from(f.italic != italic), f.weight.abs_diff(weight)),
                    )
                })
                .collect();
            candidates.sort_by_key(|(_, score)| *score);
            for (id, _) in candidates {
                if self.covers(id, text).unwrap_or(false) {
                    found = Some(id);
                    break;
                }
            }
            if found.is_some() {
                break;
            }
        }
        self.face_count = self.book.faces().len();
        if self.fallback.len() >= 2048 {
            self.fallback.clear();
        }
        self.fallback.insert(key, found);
        Ok(found.unwrap_or(primary))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    fn fonts() -> (TextLayout, FontId, FontId) {
        let mut layout = TextLayout::default();
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("fonts");
        let latin = layout
            .book_mut()
            .register(root.join("Barlow/BarlowSemiCondensed-Regular.ttf"))
            .unwrap()[0];
        let cyrillic = layout
            .book_mut()
            .register(root.join("Cuprum/Cuprum.ttf"))
            .unwrap()[0];
        (layout, latin, cyrillic)
    }

    #[test]
    fn shapes_kerning_and_preserves_scaled_metrics() {
        let (mut layout, font, _) = fonts();
        let pair = layout.shape_line(font, "AV", 32.0, &[]).unwrap();
        let a = layout.shape_line(font, "A", 32.0, &[]).unwrap();
        let v = layout.shape_line(font, "V", 32.0, &[]).unwrap();
        assert!(pair.width < a.width + v.width, "kerning is applied");
        let large = layout.shape_line(font, "AV", 64.0, &[]).unwrap();
        assert!((large.width - 2.0 * pair.width).abs() < 0.1);
        assert!(pair.ascent > 0.0 && pair.descent > 0.0);
        assert!(layout.shape_line(font, "a\nb", 16.0, &[]).is_err());
    }

    #[test]
    fn fallback_keeps_combining_graphemes_and_bidi_reorders_clusters() {
        let (mut layout, latin, cyrillic) = fonts();
        let mixed = layout.shape_line(latin, "AЖ", 24.0, &[]).unwrap();
        assert!(mixed.glyphs.iter().any(|g| g.font == latin));
        assert!(mixed.glyphs.iter().any(|g| g.font == cyrillic));
        let rtl = layout
            .shape_line(latin, "\u{202e}abc\u{202c}", 24.0, &[])
            .unwrap();
        let positions: Vec<_> = rtl
            .glyphs
            .iter()
            .filter(|g| g.advance > 0.0)
            .map(|g| g.source.start)
            .collect();
        assert!(positions.windows(2).all(|w| w[0] > w[1]), "{positions:?}");
        let combined = layout.shape_line(latin, "e\u{301}", 24.0, &[]).unwrap();
        assert!(combined.glyphs.iter().all(|g| g.source.start == 0));
    }

    #[test]
    fn replacing_a_book_clears_cached_fallbacks() {
        let (mut layout, latin, _) = fonts();
        layout.shape_line(latin, "Ж", 20.0, &[]).unwrap();
        assert!(!layout.fallback.is_empty());
        *layout.book_mut() = FontBook::default();
        assert!(layout.fallback.is_empty());
        assert!(layout.shape_line(latin, "Ж", 20.0, &[]).is_err());
    }
}
