// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 thacer13
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Text: the bundled Cuprum face (SIL OFL 1.1, see `fonts/Cuprum/OFL.txt`).
//!
//! On Windows, text goes through GDI with ClearType: the destination pixels are copied into a DIB,
//! GDI draws the string over them (so ClearType blends against the real background), and the
//! result is copied back. On Linux and macOS, text is drawn from outlines in the Barlow family (`text_sw.rs`;
//! `HAZE_TEXT=cuprum` for the portable engine). Elsewhere (and on Windows with `HAZE_TEXT=portable`) the portable
//! engine draws grayscale text with fontdue on GDI's metrics model: the same cell height and
//! baseline, condensed widths by squeezing glyphs, synthetic bold and italic.
//!
//! A character the UI face does not have (Chinese, Japanese, Korean, Greek, ...) is drawn in a face of the system that
//! has it, on the same baseline: GDI tries a list of Windows' own UI faces; the outline engine tries Cuprum, then the
//! system's fonts (`fallback.rs`). A string the UI face covers is drawn exactly as before.
// spec: ui/main-window.md §10 (typography)

use std::sync::atomic::{AtomicUsize, Ordering};

use theme::Color;
use tiny_skia::Pixmap;

/// Font objects the text engines hold (GDI fonts, loaded faces): the CPU panel's Misc reading.
static FONTS: AtomicUsize = AtomicUsize::new(0);

/// How many font objects the text engines hold now (spec: ui/main-window.md §13, Misc).
pub fn font_count() -> usize {
    FONTS.load(Ordering::Relaxed)
}

/// The UI face, embedded so every machine renders the same glyphs.
pub static CUPRUM: &[u8] = include_bytes!("../fonts/Cuprum/Cuprum.ttf");

/// Which typeface a `Font` uses.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Face {
    /// Cuprum (bundled): all UI labels.
    Ui,
    /// The system's light UI face (Segoe UI Light on Windows): the song position display.
    Light,
}

impl Face {
    #[cfg(windows)]
    fn gdi_name(self) -> &'static str {
        match self {
            Face::Ui => "Cuprum",
            Face::Light => "Segoe UI",
        }
    }
}

/// A font request, in logical pixels (GDI `LOGFONT` terms).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Font {
    pub face: Face,
    /// Em height (GDI: negative `lfHeight`).
    pub size: u16,
    /// Average character width (GDI `lfWidth`); 0 = the face's natural proportions.
    pub width: u16,
    pub bold: bool,
    pub italic: bool,
    /// ClearType "natural" advances; `false` = GDI-compatible (hinted, whole-pixel) advances.
    pub natural: bool,
}

impl Font {
    /// Cuprum at `size` px with natural ClearType advances.
    pub const fn new(size: u16) -> Font {
        Font {
            face: Face::Ui,
            size,
            width: 0,
            bold: false,
            italic: false,
            natural: true,
        }
    }
    /// Horizontally condensed: `width` is the average character width in px.
    pub const fn condensed(size: u16, width: u16) -> Font {
        Font {
            face: Face::Ui,
            size,
            width,
            bold: false,
            italic: false,
            natural: false,
        }
    }
    /// The light display face (song position digits).
    pub const fn light(size: u16, width: u16) -> Font {
        Font {
            face: Face::Light,
            size,
            width,
            bold: false,
            italic: false,
            natural: false,
        }
    }
    pub const fn natural(self) -> Font {
        Font {
            natural: true,
            ..self
        }
    }
    pub const fn bold(self) -> Font {
        Font { bold: true, ..self }
    }
    pub const fn italic(self) -> Font {
        Font {
            italic: true,
            ..self
        }
    }
    /// GDI-compatible advances.
    pub const fn compat(self) -> Font {
        Font {
            natural: false,
            ..self
        }
    }
}

/// Device-pixel clip: (x0, y0, x1, y1), end-exclusive.
pub type ClipPx = (i32, i32, i32, i32);

pub struct TextEngine {
    /// GDI (Windows), unless the portable engine was asked for.
    #[cfg(windows)]
    gdi: Option<gdi::Gdi>,
    portable: portable::Fd,
    /// Linux and macOS: the outline engine with the Barlow family (`text_sw.rs`), unless Cuprum was asked for.
    #[cfg(unix)]
    sw: Option<sw::Sw>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct GpuGlyph {
    pub key: u64,
    pub coverage: Vec<u8>,
    pub width: u32,
    pub height: u32,
    pub xmin: i32,
    pub ymin: i32,
    pub advance: f32,
}

#[derive(Debug, Clone, PartialEq)]
pub struct GpuGlyphRun {
    pub glyphs: Vec<GpuGlyph>,
    pub advance: f32,
    pub ascent: i32,
}

impl TextEngine {
    pub fn new() -> Result<TextEngine, String> {
        #[cfg(windows)]
        let gdi = match std::env::var("HAZE_TEXT").as_deref() {
            Ok("portable") => None,
            _ => Some(gdi::Gdi::new()?),
        };
        Ok(TextEngine {
            #[cfg(windows)]
            gdi,
            portable: portable::Fd::new()?,
            #[cfg(unix)]
            sw: match std::env::var("HAZE_TEXT").as_deref() {
                Ok("cuprum") => None,
                _ => Some(sw::Sw::new()?),
            },
        })
    }

    /// (width, cell height) of `s` in device pixels.
    pub fn extent(&mut self, f: Font, scale: f32, s: &str) -> (i32, i32) {
        #[cfg(windows)]
        if let Some(g) = &mut self.gdi {
            return g.extent(f, scale, s);
        }
        #[cfg(unix)]
        if let Some(e) = &mut self.sw {
            return e.extent(f, scale, s);
        }
        self.portable.extent(f, scale, s)
    }

    /// Cell height and ascent (device pixels).
    pub fn metrics(&mut self, f: Font, scale: f32) -> (i32, i32) {
        #[cfg(windows)]
        if let Some(g) = &mut self.gdi {
            return g.metrics(f, scale);
        }
        #[cfg(unix)]
        if let Some(e) = &mut self.sw {
            return e.metrics(f, scale);
        }
        self.portable.metrics(f, scale)
    }

    /// Builds a portable-Cuprum glyph run suitable for GPU atlas upload.
    /// The CPU engines remain authoritative for fallback and existing appearance.
    pub fn gpu_run(&mut self, f: Font, scale: f32, s: &str) -> GpuGlyphRun {
        let ascent = self.portable.metrics(f, scale).1;
        let mut advance = 0.0f32;
        let mut glyphs = Vec::new();
        for ch in s.chars() {
            let g = self.portable.glyph(ch, f, scale);
            let mut coverage = Vec::with_capacity(g.w * g.h * 4);
            for &a in &g.cov {
                coverage.extend_from_slice(&[255, 255, 255, a]);
            }
            let mut key = 0xcbf29ce484222325u64;
            for byte in ch.encode_utf8(&mut [0u8; 4]).as_bytes() {
                key ^= *byte as u64;
                key = key.wrapping_mul(0x100000001b3);
            }
            for part in [
                f.size as u32,
                f.width as u32,
                f.face as u32,
                f.bold as u32,
                f.italic as u32,
                scale.to_bits(),
            ] {
                key ^= part as u64;
                key = key.wrapping_mul(0x100000001b3);
            }
            glyphs.push(GpuGlyph {
                key,
                coverage,
                width: g.w as u32,
                height: g.h as u32,
                xmin: g.xmin,
                ymin: g.ymin,
                advance: g.advance,
            });
            advance += g.advance;
        }
        GpuGlyphRun {
            glyphs,
            advance,
            ascent,
        }
    }

    /// Draw `s` with its cell's top-left at device (x, y). `vertical` rotates it 90° counter-clockwise
    /// about that point (the string then reads upward from y, glyph tops facing left at x).
    #[allow(clippy::too_many_arguments)]
    pub fn draw(
        &mut self,
        pix: &mut Pixmap,
        clip: ClipPx,
        f: Font,
        scale: f32,
        x: i32,
        y: i32,
        c: Color,
        s: &str,
        vertical: bool,
    ) {
        if s.is_empty() || c.a == 0 {
            return;
        }
        #[cfg(windows)]
        if let Some(g) = &mut self.gdi {
            return g.draw(pix, clip, f, scale, x, y, c, s, vertical);
        }
        #[cfg(unix)]
        if let Some(e) = &mut self.sw {
            return e.draw(pix, clip, f, scale, x, y, c, s, vertical);
        }
        self.portable
            .draw(pix, clip, f, scale, x, y, c, s, vertical);
    }

    pub(crate) fn needs_idle_trim(&self) -> bool {
        self.portable.needs_idle_trim()
            || {
                #[cfg(windows)]
                {
                    self.gdi.as_ref().is_some_and(gdi::Gdi::needs_idle_trim)
                }
                #[cfg(not(windows))]
                {
                    false
                }
            }
            || {
                #[cfg(unix)]
                {
                    self.sw.as_ref().is_some_and(sw::Sw::needs_idle_trim)
                }
                #[cfg(not(unix))]
                {
                    false
                }
            }
    }

    pub(crate) fn trim_idle_caches(&mut self) {
        self.portable.trim_idle_caches();
        #[cfg(windows)]
        if let Some(g) = &mut self.gdi {
            g.trim_idle_caches();
        }
        #[cfg(unix)]
        if let Some(e) = &mut self.sw {
            e.trim_idle_caches();
        }
    }
}

#[cfg(windows)]
mod gdi {
    use std::collections::HashMap;
    use std::hash::{BuildHasherDefault, Hash, Hasher};
    use std::sync::OnceLock;

    use windows_sys::Win32::Foundation::SIZE;
    use windows_sys::Win32::Graphics::Gdi::*;

    use super::{ClipPx, Face, Font, CUPRUM};
    use crate::cache::{Fx, Id, Lru};
    use theme::Color;
    use tiny_skia::Pixmap;

    /// A drawn string: the pixels it produced over the pixels it was drawn on. ClearType blends each pixel with the
    /// destination pixel under it, so the same string, font, colour and offset over the same background pixels gives
    /// the same result; a hit is checked field by field and pixel by pixel, so it is exact.
    struct Drawn {
        s: Box<str>,
        f: Font,
        scale: u32,
        vertical: bool,
        c: Color,
        /// Text origin relative to the region, and the region size (device px).
        at: (i32, i32, i32, i32),
        bg: Vec<u8>,
        out: Vec<u8>,
    }

    /// Register the embedded face once per process (private to the process).
    fn register_face() -> bool {
        static DONE: OnceLock<bool> = OnceLock::new();
        *DONE.get_or_init(|| {
            let mut n = 0u32;
            // SAFETY: CUPRUM is 'static; GDI copies the font data and writes the count through the output pointer.
            // The generated binding declares that pointer const, but the Windows API writes to it.
            let h = unsafe {
                AddFontMemResourceEx(
                    CUPRUM.as_ptr().cast(),
                    CUPRUM.len() as u32,
                    std::ptr::null(),
                    (&raw mut n).cast_const(),
                )
            };
            !h.is_null() && n > 0
        })
    }

    /// Windows' faces a character the UI face lacks is drawn in, the first that has it: the UI face (Latin, Greek,
    /// Cyrillic, Arabic, Hebrew, ...), then Chinese, Japanese, Korean, traditional Chinese, Indic, Thai and Lao, African
    /// scripts, Cherokee and Canadian syllabics, historic scripts, symbols.
    const FALLBACK: [&str; 11] = [
        "Segoe UI",
        "Microsoft YaHei UI",
        "Yu Gothic UI",
        "Malgun Gothic",
        "Microsoft JhengHei UI",
        "Nirmala UI",
        "Leelawadee UI",
        "Ebrima",
        "Gadugi",
        "Segoe UI Historic",
        "Segoe UI Symbol",
    ];
    /// Characters past the Basic Multilingual Plane (emoji, rare CJK) can't be looked up glyph by glyph here: the emoji
    /// face draws them.
    const ASTRAL: &str = "Segoe UI Emoji";

    /// Which face draws a character: 0 the requested face, `1 + i` the fallback face `i` (`FALLBACK`, then `ASTRAL`).
    type Fb = u8;

    pub struct Gdi {
        dc: HDC,
        dib: HBITMAP,
        old_bmp: HGDIOBJ,
        bits: *mut u8,
        cap: (i32, i32),
        fonts: HashMap<(Font, u32, bool, Fb), HFONT>,
        /// The faces' names: the UI face, the light face, then `FALLBACK` and `ASTRAL`.
        names: Vec<Vec<u16>>,
        /// The face that draws a character of a requested face (`Fb`), found once.
        faces: HashMap<(Face, char), Fb>,
        /// A face's average character width at a size, for condensing a fallback face as much as the face it stands in for.
        avg: HashMap<(Font, u32, Fb), i32>,
        metrics: HashMap<(Font, u32), (i32, i32)>,
        /// Text extents by (font, scale, string) hash: views measure the same labels every frame.
        extents: HashMap<u64, (i32, i32), BuildHasherDefault<Id>>,
        drawn: Lru<Drawn>,
        /// Background pixels of the region being drawn (reused buffer).
        bg: Vec<u8>,
    }

    impl Gdi {
        pub fn new() -> Result<Gdi, String> {
            if !register_face() {
                return Err("could not register the UI font".into());
            }
            // SAFETY: plain GDI object creation; failures are checked.
            let dc = unsafe { CreateCompatibleDC(std::ptr::null_mut()) };
            if dc.is_null() {
                return Err("CreateCompatibleDC failed".into());
            }
            unsafe {
                SetBkMode(dc, TRANSPARENT as i32);
                SetTextAlign(dc, TA_TOP | TA_LEFT);
            }
            let mut g = Gdi {
                dc,
                dib: std::ptr::null_mut(),
                old_bmp: std::ptr::null_mut(),
                bits: std::ptr::null_mut(),
                cap: (0, 0),
                fonts: HashMap::new(),
                names: [Face::Ui.gdi_name(), Face::Light.gdi_name()]
                    .into_iter()
                    .chain(FALLBACK)
                    .chain(Some(ASTRAL))
                    .map(|n| n.encode_utf16().chain(Some(0)).collect())
                    .collect(),
                faces: HashMap::new(),
                avg: HashMap::new(),
                metrics: HashMap::new(),
                extents: HashMap::default(),
                drawn: Lru::new(32 << 20),
                bg: Vec::new(),
            };
            g.ensure(256, 64)?;
            Ok(g)
        }

        fn ensure(&mut self, w: i32, h: i32) -> Result<(), String> {
            if w <= self.cap.0 && h <= self.cap.1 {
                return Ok(());
            }
            let (w, h) = (w.max(self.cap.0).max(64), h.max(self.cap.1).max(32));
            let bmi = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: w,
                    biHeight: -h,
                    biPlanes: 1,
                    biBitCount: 32,
                    biCompression: BI_RGB,
                    ..Default::default()
                },
                ..Default::default()
            };
            let mut bits: *mut core::ffi::c_void = std::ptr::null_mut();
            // SAFETY: bmi is a valid header; `bits` receives the DIB memory owned by the bitmap.
            let dib = unsafe {
                CreateDIBSection(
                    self.dc,
                    &bmi,
                    DIB_RGB_COLORS,
                    &mut bits,
                    std::ptr::null_mut(),
                    0,
                )
            };
            if dib.is_null() || bits.is_null() {
                return Err("CreateDIBSection failed".into());
            }
            unsafe {
                let old = SelectObject(self.dc, dib);
                if self.dib.is_null() {
                    self.old_bmp = old;
                } else {
                    DeleteObject(self.dib);
                }
            }
            self.dib = dib;
            self.bits = bits.cast();
            self.cap = (w, h);
            Ok(())
        }

        pub(super) fn needs_idle_trim(&self) -> bool {
            self.drawn.needs_idle_trim()
                || self.fonts.len() > 32
                || self.extents.len() > 2048
                || self.bg.capacity() > 1 << 20
                || i64::from(self.cap.0) * i64::from(self.cap.1) > 1 << 20
        }

        pub(super) fn trim_idle_caches(&mut self) {
            self.drawn.trim_idle();
            self.extents.clear();
            self.extents.shrink_to_fit();
            self.faces.clear();
            self.faces.shrink_to_fit();
            self.avg.clear();
            self.avg.shrink_to_fit();
            self.metrics.clear();
            self.metrics.shrink_to_fit();
            self.release_fonts();
            if self.bg.capacity() > 1 << 20 {
                self.bg = Vec::new();
            } else {
                self.bg.shrink_to_fit();
            }
            if i64::from(self.cap.0) * i64::from(self.cap.1) > 1 << 20 {
                let old_cap = self.cap;
                self.cap = (0, 0);
                if self.ensure(256, 64).is_err() {
                    self.cap = old_cap;
                }
            }
        }

        fn release_fonts(&mut self) {
            // SAFETY: replacing the selected font first makes every cached HFONT deletable.
            unsafe {
                SelectObject(self.dc, GetStockObject(SYSTEM_FONT));
            }
            let mut deleted = 0;
            for (key, handle) in std::mem::take(&mut self.fonts) {
                if handle.is_null() {
                    continue;
                }
                // SAFETY: each handle was created by this GDI engine and is no longer selected.
                if unsafe { DeleteObject(handle) } != 0 {
                    deleted += 1;
                } else {
                    self.fonts.insert(key, handle);
                }
            }
            super::FONTS.fetch_sub(deleted, super::Ordering::Relaxed);
            self.fonts.shrink_to_fit();
        }

        fn font(&mut self, f: Font, scale: f32, vertical: bool) -> HFONT {
            self.font_in(0, f, scale, vertical)
        }

        /// The font for request `f` in face `fb` (0: the requested face itself).
        fn font_in(&mut self, fb: Fb, f: Font, scale: f32, vertical: bool) -> HFONT {
            let key = (f, scale.to_bits(), vertical, fb);
            if let Some(h) = self.fonts.get(&key) {
                return *h;
            }
            let px = |v: u16| (f32::from(v) * scale).round() as i32;
            // A condensed request condenses a fallback face by the same factor: GDI's width is an average character
            // width, which differs from face to face.
            let width = if fb != 0 && f.width != 0 {
                let natural = Font { width: 0, ..f };
                let (own, theirs) = (
                    self.avg_width(0, natural, scale),
                    self.avg_width(fb, natural, scale),
                );
                if own > 0 {
                    (px(f.width) * theirs + own / 2) / own
                } else {
                    px(f.width)
                }
            } else {
                px(f.width)
            };
            let name = if fb == 0 {
                f.face as usize
            } else {
                1 + usize::from(fb)
            };
            let esc = if vertical { 900 } else { 0 };
            let quality = if f.natural {
                CLEARTYPE_NATURAL_QUALITY
            } else {
                u32::from(CLEARTYPE_QUALITY)
            };
            // SAFETY: the face name is NUL-terminated UTF-16.
            let h = unsafe {
                CreateFontW(
                    -px(f.size),
                    width,
                    esc,
                    esc,
                    match (f.face, f.bold) {
                        (_, true) => 700,
                        (Face::Light, false) => 300,
                        (Face::Ui, false) => 400,
                    },
                    u32::from(f.italic),
                    0,
                    0,
                    u32::from(DEFAULT_CHARSET),
                    u32::from(OUT_DEFAULT_PRECIS),
                    u32::from(CLIP_DEFAULT_PRECIS),
                    quality,
                    u32::from(DEFAULT_PITCH),
                    self.names[name].as_ptr(),
                )
            };
            if !h.is_null() {
                super::FONTS.fetch_add(1, super::Ordering::Relaxed);
            }
            self.fonts.insert(key, h);
            h
        }

        /// Face `fb`'s average character width (px) at request `f`'s size, natural width.
        fn avg_width(&mut self, fb: Fb, f: Font, scale: f32) -> i32 {
            let key = (f, scale.to_bits(), fb);
            if let Some(a) = self.avg.get(&key) {
                return *a;
            }
            let font = self.font_in(fb, f, scale, false);
            let mut tm: TEXTMETRICW = unsafe { std::mem::zeroed() };
            // SAFETY: dc and font are valid; tm is a valid out-pointer.
            unsafe {
                SelectObject(self.dc, font);
                GetTextMetricsW(self.dc, &mut tm);
            }
            self.avg.insert(key, tm.tmAveCharWidth);
            tm.tmAveCharWidth
        }

        /// The face that draws `c` for a request in `face`: the requested face when it has the character (or no face
        /// does), else the first fallback face that has it.
        fn face_of(&mut self, face: Face, c: char) -> Fb {
            if c.is_control() || c.is_whitespace() {
                return 0;
            }
            if u32::from(c) > 0xFFFF {
                return FALLBACK.len() as Fb + 1;
            }
            if let Some(fb) = self.faces.get(&(face, c)) {
                return *fb;
            }
            let probe = Font {
                face,
                size: 16,
                width: 0,
                bold: false,
                italic: false,
                natural: true,
            };
            let unit = [c as u16];
            let fb = (0..=FALLBACK.len() as Fb)
                .find(|&fb| {
                    let font = self.font_in(fb, probe, 1.0, false);
                    let mut glyph = 0u16;
                    // SAFETY: valid dc and font; one UTF-16 unit in, one glyph index out.
                    let n = unsafe {
                        SelectObject(self.dc, font);
                        GetGlyphIndicesW(
                            self.dc,
                            unit.as_ptr(),
                            1,
                            &mut glyph,
                            GGI_MARK_NONEXISTING_GLYPHS,
                        )
                    };
                    n == 1 && glyph != 0xFFFF
                })
                .unwrap_or(0);
            self.faces.insert((face, c), fb);
            fb
        }

        /// `s` split into runs of one face each, as (face, byte range); `None` when the requested face draws all of it.
        /// Combining marks stay in the run before them.
        fn runs(&mut self, face: Face, s: &str) -> Option<Vec<(Fb, std::ops::Range<usize>)>> {
            if s.is_ascii() {
                return None;
            }
            let mut runs: Vec<(Fb, std::ops::Range<usize>)> = Vec::new();
            for (i, c) in s.char_indices() {
                let end = i + c.len_utf8();
                let fb = match runs.last() {
                    Some(&(prev, _)) if super::joins(c) => prev,
                    _ => self.face_of(face, c),
                };
                match runs.last_mut() {
                    Some((prev, r)) if *prev == fb => r.end = end,
                    _ => runs.push((fb, i..end)),
                }
            }
            (runs.len() > 1 || runs.first().is_some_and(|r| r.0 != 0)).then_some(runs)
        }

        /// Horizontal width (px) of `s` in face `fb`.
        fn width_in(&mut self, fb: Fb, f: Font, scale: f32, s: &str) -> i32 {
            let font = self.font_in(fb, f, scale, false);
            let w: Vec<u16> = s.encode_utf16().collect();
            let mut sz = SIZE { cx: 0, cy: 0 };
            // SAFETY: valid dc, font and buffer.
            unsafe {
                SelectObject(self.dc, font);
                GetTextExtentPoint32W(self.dc, w.as_ptr(), w.len() as i32, &mut sz);
            }
            sz.cx
        }

        pub fn metrics(&mut self, f: Font, scale: f32) -> (i32, i32) {
            let key = (f, scale.to_bits());
            if let Some(m) = self.metrics.get(&key) {
                return *m;
            }
            let font = self.font(f, scale, false);
            let mut tm: TEXTMETRICW = unsafe { std::mem::zeroed() };
            // SAFETY: dc and font are valid; tm is a valid out-pointer.
            unsafe {
                SelectObject(self.dc, font);
                GetTextMetricsW(self.dc, &mut tm);
            }
            let m = (tm.tmHeight, tm.tmAscent);
            self.metrics.insert(key, m);
            m
        }

        pub fn extent(&mut self, f: Font, scale: f32, s: &str) -> (i32, i32) {
            let mut h = Fx::default();
            f.hash(&mut h);
            h.write_u32(scale.to_bits());
            h.write(s.as_bytes());
            let key = h.finish();
            if let Some(e) = self.extents.get(&key) {
                return *e;
            }
            let sz = match self.runs(f.face, s) {
                Some(runs) => {
                    let cx = runs
                        .into_iter()
                        .map(|(fb, r)| self.width_in(fb, f, scale, &s[r]))
                        .sum();
                    SIZE {
                        cx,
                        cy: self.metrics(f, scale).0,
                    }
                }
                None => {
                    let font = self.font(f, scale, false);
                    let w: Vec<u16> = s.encode_utf16().collect();
                    let mut sz = SIZE { cx: 0, cy: 0 };
                    // SAFETY: valid dc, font and buffer.
                    unsafe {
                        SelectObject(self.dc, font);
                        GetTextExtentPoint32W(self.dc, w.as_ptr(), w.len() as i32, &mut sz);
                    }
                    sz
                }
            };
            if self.extents.len() > 100_000 {
                self.extents.clear();
            }
            self.extents.insert(key, (sz.cx, sz.cy));
            (sz.cx, sz.cy)
        }

        #[allow(clippy::too_many_arguments)]
        pub fn draw(
            &mut self,
            pix: &mut Pixmap,
            clip: ClipPx,
            f: Font,
            scale: f32,
            x: i32,
            y: i32,
            c: Color,
            s: &str,
            vertical: bool,
        ) {
            let (tw, th) = self.extent(f, scale, s);
            // Glyphs may overhang their cell (italics, 'j', ClearType fringes).
            let pad = (f32::from(f.size) * scale * 0.35).ceil() as i32 + 2;
            let (rx0, ry0, rx1, ry1) = if vertical {
                (x - pad, y - tw - pad, x + th + pad, y + pad)
            } else {
                (x - pad, y - pad, x + tw + pad, y + th + pad)
            };
            let (pw, ph) = (pix.width() as i32, pix.height() as i32);
            let (x0, y0) = (rx0.max(clip.0).max(0), ry0.max(clip.1).max(0));
            let (x1, y1) = (rx1.min(clip.2).min(pw), ry1.min(clip.3).min(ph));
            if x0 >= x1 || y0 >= y1 {
                return;
            }
            let (w, h) = (x1 - x0, y1 - y0);
            let data = pix.data_mut();
            let pstride = pw as usize * 4;
            let row_bytes = w as usize * 4;
            // The pixels under the region, then a lookup of the same string drawn over the same pixels.
            let mut bg = std::mem::take(&mut self.bg);
            bg.clear();
            for row in 0..h as usize {
                bg.extend_from_slice(
                    &data[(y0 as usize + row) * pstride + x0 as usize * 4..][..row_bytes],
                );
            }
            let at = (x - x0, y - y0, w, h);
            let mut hs = Fx::default();
            f.hash(&mut hs);
            hs.write_u32(scale.to_bits());
            hs.write_u8(u8::from(vertical));
            hs.write_u32(u32::from_le_bytes([c.r, c.g, c.b, c.a]));
            for v in [at.0, at.1, at.2, at.3] {
                hs.write_i32(v);
            }
            hs.write(s.as_bytes());
            hs.write(&bg);
            let key = hs.finish();
            if let Some(d) = self.drawn.get(key)
                && d.at == at
                && d.f == f
                && d.scale == scale.to_bits()
                && d.vertical == vertical
                && d.c == c
                && *d.s == *s
                && d.bg == bg
            {
                for row in 0..h as usize {
                    data[(y0 as usize + row) * pstride + x0 as usize * 4..][..row_bytes]
                        .copy_from_slice(&d.out[row * row_bytes..][..row_bytes]);
                }
                self.bg = bg;
                return;
            }
            if self.ensure(w, h).is_err() {
                self.bg = bg;
                return;
            }
            let stride = self.cap.0 as usize * 4;
            // SAFETY: the DIB holds cap.0 × cap.1 BGRA pixels and w ≤ cap.0, h ≤ cap.1.
            let dib =
                unsafe { std::slice::from_raw_parts_mut(self.bits, stride * self.cap.1 as usize) };
            for row in 0..h as usize {
                let src =
                    &data[(y0 as usize + row) * pstride + x0 as usize * 4..][..w as usize * 4];
                let dst = &mut dib[row * stride..][..w as usize * 4];
                for (d, s) in dst
                    .as_chunks_mut::<4>()
                    .0
                    .iter_mut()
                    .zip(src.as_chunks::<4>().0)
                {
                    d[0] = s[2];
                    d[1] = s[1];
                    d[2] = s[0];
                    d[3] = 0;
                }
            }
            // SAFETY: valid dc.
            unsafe {
                SetTextColor(
                    self.dc,
                    u32::from(c.r) | (u32::from(c.g) << 8) | (u32::from(c.b) << 16),
                )
            };
            match self.runs(f.face, s) {
                None => {
                    let font = self.font(f, scale, vertical);
                    let ws: Vec<u16> = s.encode_utf16().collect();
                    // SAFETY: valid dc/font; the string buffer outlives the call.
                    unsafe {
                        SelectObject(self.dc, font);
                        ExtTextOutW(
                            self.dc,
                            x - x0,
                            y - y0,
                            0,
                            std::ptr::null(),
                            ws.as_ptr(),
                            ws.len() as u32,
                            std::ptr::null(),
                        );
                    }
                }
                // Each run in its face, on the requested face's baseline.
                Some(runs) => {
                    let asc = self.metrics(f, scale).1;
                    let mut pen = 0;
                    // SAFETY: valid dc.
                    unsafe { SetTextAlign(self.dc, TA_BASELINE | TA_LEFT) };
                    for (fb, r) in runs {
                        let run = &s[r];
                        let advance = self.width_in(fb, f, scale, run);
                        let font = self.font_in(fb, f, scale, vertical);
                        let ws: Vec<u16> = run.encode_utf16().collect();
                        let (ox, oy) = if vertical {
                            (x - x0 + asc, y - y0 - pen)
                        } else {
                            (x - x0 + pen, y - y0 + asc)
                        };
                        // SAFETY: valid dc/font; the string buffer outlives the call.
                        unsafe {
                            SelectObject(self.dc, font);
                            ExtTextOutW(
                                self.dc,
                                ox,
                                oy,
                                0,
                                std::ptr::null(),
                                ws.as_ptr(),
                                ws.len() as u32,
                                std::ptr::null(),
                            );
                        }
                        pen += advance;
                    }
                    // SAFETY: valid dc.
                    unsafe { SetTextAlign(self.dc, TA_TOP | TA_LEFT) };
                }
            }
            // SAFETY: plain flush.
            unsafe { GdiFlush() };
            let a = u32::from(c.a);
            for row in 0..h as usize {
                let dst =
                    &mut data[(y0 as usize + row) * pstride + x0 as usize * 4..][..w as usize * 4];
                let src = &dib[row * stride..][..w as usize * 4];
                for (d, s) in dst
                    .as_chunks_mut::<4>()
                    .0
                    .iter_mut()
                    .zip(src.as_chunks::<4>().0)
                {
                    if a == 255 {
                        d[0] = s[2];
                        d[1] = s[1];
                        d[2] = s[0];
                    } else {
                        let mix = |n: u8, o: u8| {
                            ((u32::from(n) * a + u32::from(o) * (255 - a)) / 255) as u8
                        };
                        d[0] = mix(s[2], d[0]);
                        d[1] = mix(s[1], d[1]);
                        d[2] = mix(s[0], d[2]);
                    }
                    d[3] = 255;
                }
            }
            let mut out = Vec::with_capacity(bg.len());
            for row in 0..h as usize {
                out.extend_from_slice(
                    &data[(y0 as usize + row) * pstride + x0 as usize * 4..][..row_bytes],
                );
            }
            let bytes = bg.len() * 2 + s.len() + 96;
            let d = Drawn {
                s: s.into(),
                f,
                scale: scale.to_bits(),
                vertical,
                c,
                at,
                bg: bg.clone(),
                out,
            };
            self.drawn.insert(key, d, bytes);
            self.bg = bg;
        }
    }

    impl Drop for Gdi {
        fn drop(&mut self) {
            self.release_fonts();
            // SAFETY: objects were created by this struct; the bitmap is restored before deletion.
            unsafe {
                if !self.old_bmp.is_null() {
                    SelectObject(self.dc, self.old_bmp);
                }
                if !self.dib.is_null() {
                    DeleteObject(self.dib);
                }
                DeleteDC(self.dc);
            }
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        /// Pixels of `s` drawn white on black: how many differ from the background.
        fn inked(g: &mut Gdi, f: Font, s: &str) -> usize {
            let mut pix = Pixmap::new(400, 60).unwrap();
            pix.fill(tiny_skia::Color::BLACK);
            g.draw(
                &mut pix,
                (0, 0, 400, 60),
                f,
                1.0,
                4,
                10,
                Color::rgb(0xffffff),
                s,
                false,
            );
            pix.pixels()
                .iter()
                .filter(|p| p.red() > 40 || p.green() > 40 || p.blue() > 40)
                .count()
        }

        #[test]
        fn latin_and_cyrillic_stay_in_the_ui_face_and_cjk_falls_back() {
            let Ok(mut g) = Gdi::new() else { return };
            assert!(g.runs(Face::Ui, "Pattern 1").is_none());
            assert!(
                g.runs(Face::Ui, "Червона Рута.mid").is_none(),
                "Cuprum has Cyrillic"
            );
            let runs = g
                .runs(Face::Ui, "Червона 三角符文 ok")
                .expect("CJK needs another face");
            assert_eq!(runs.len(), 3);
            assert_eq!(runs[0].0, 0);
            assert_ne!(runs[1].0, 0);
            assert_eq!(
                &"Червона 三角符文 ok"[runs[1].1.clone()],
                "三角符文",
                "spaces are the UI face's"
            );
            assert_eq!(runs[2].0, 0);
            // A combining accent stays with its letter.
            assert!(g.runs(Face::Ui, "e\u{301}").is_none());
        }

        #[test]
        fn fallback_text_has_width_and_ink() {
            let Ok(mut g) = Gdi::new() else { return };
            let f = Font::new(16);
            let cjk = g.extent(f, 1.0, "三角符文第四章");
            assert!(cjk.0 > 7 * 8, "seven ideographs about an em each: {cjk:?}");
            assert_eq!(cjk.1, g.metrics(f, 1.0).0, "the cell stays the UI face's");
            // Distinct ideographs draw distinct shapes, unlike seven identical missing-glyph boxes.
            let (a, b) = (inked(&mut g, f, "三"), inked(&mut g, f, "符"));
            assert!(a > 0 && b > a, "{a} {b}");
            // Condensed requests condense the fallback face too.
            assert!(
                g.extent(Font::condensed(16, 5), 1.0, "三角符文").0
                    < g.extent(f, 1.0, "三角符文").0
            );
            // Mixed strings measure as the sum of their runs.
            let mixed = g.extent(f, 1.0, "ab三角").0;
            assert_eq!(mixed, g.extent(f, 1.0, "ab").0 + g.extent(f, 1.0, "三角").0);
            // Vertical text and emoji draw without panicking.
            let mut pix = Pixmap::new(60, 200).unwrap();
            g.draw(
                &mut pix,
                (0, 0, 60, 200),
                f,
                1.0,
                2,
                190,
                Color::rgb(0xffffff),
                "Рута 三角 🎵",
                true,
            );
        }
    }
}

/// Whether `c` stays in the face of the character before it: combining marks (accents written after their letter),
/// variation selectors and joiners, so a mark is drawn by the face that draws its letter.
#[cfg(windows)]
fn joins(c: char) -> bool {
    matches!(
        u32::from(c),
        0x0300..=0x036F | 0x1AB0..=0x1AFF | 0x1DC0..=0x1DFF | 0x20D0..=0x20FF | 0xFE00..=0xFE0F | 0xFE20..=0xFE2F | 0x200C | 0x200D
    )
}

// The outline engine also builds on Windows for its tests.
#[cfg(any(unix, test))]
#[path = "text_sw.rs"]
mod sw;

#[cfg(any(unix, test))]
#[path = "fallback.rs"]
mod fallback;

mod portable {
    use std::collections::HashMap;

    use super::{ClipPx, Face, Font, CUPRUM};
    use theme::Color;
    use tiny_skia::Pixmap;

    /// Vertical metrics in em: (ascent, descent) as GDI takes them (the OS/2 table's win ascent / descent).
    type Vm = (f32, f32);

    /// The light face is Segoe UI Light on Windows; here Cuprum stands in for it, on Segoe UI's baseline (win ascent
    /// 2210, descent 514 of 2048 units) so the layouts measured against it line up.
    const SEGOE_UI: Vm = (2210.0 / 2048.0, 514.0 / 2048.0);

    /// Synthetic italic slant (horizontal shift per pixel of height), about GDI's 12 degrees.
    const SLANT: f32 = 0.21;

    /// A rasterized glyph: coverage rows, its box relative to the pen on the baseline, and the advance.
    pub(super) struct Glyph {
        pub(super) cov: Vec<u8>,
        pub(super) w: usize,
        pub(super) h: usize,
        pub(super) xmin: i32,
        pub(super) ymin: i32,
        pub(super) advance: f32,
    }

    pub struct Fd {
        font: fontdue::Font,
        /// Cuprum's win ascent / descent (em).
        ui: Vm,
        /// Cuprum's average character width (em), the reference for `Font::width`.
        avg: f32,
        cache: HashMap<(char, u32, u32, bool, bool), Glyph>,
    }

    /// (win ascent, win descent, average char width) in em from a TrueType font's OS/2 table.
    #[cfg_attr(not(unix), allow(dead_code))]
    pub(super) fn os2(data: &[u8]) -> Option<(f32, f32, f32)> {
        let u16_at = |o: usize| data.get(o..o + 2).map(|b| u16::from_be_bytes([b[0], b[1]]));
        let u32_at = |o: usize| {
            data.get(o..o + 4)
                .map(|b| u32::from_be_bytes([b[0], b[1], b[2], b[3]]))
        };
        let table = |tag: &[u8; 4]| {
            (0..usize::from(u16_at(4)?))
                .map(|i| 12 + 16 * i)
                .find(|&r| data.get(r..r + 4) == Some(tag))
                .and_then(|r| u32_at(r + 8))
                .map(|o| o as usize)
        };
        let upem = f32::from(u16_at(table(b"head")? + 18)?);
        let o = table(b"OS/2")?;
        let em = |v: u16| f32::from(v) / upem;
        Some((em(u16_at(o + 74)?), em(u16_at(o + 76)?), em(u16_at(o + 2)?)))
    }

    impl Drop for Fd {
        fn drop(&mut self) {
            super::FONTS.fetch_sub(1, super::Ordering::Relaxed);
        }
    }

    impl Fd {
        pub fn new() -> Result<Fd, String> {
            let font = fontdue::Font::from_bytes(CUPRUM, fontdue::FontSettings::default())
                .map_err(|e| e.to_string())?;
            let (asc, desc, avg) = os2(CUPRUM).ok_or("the UI font has no OS/2 metrics")?;
            super::FONTS.fetch_add(1, super::Ordering::Relaxed);
            Ok(Fd {
                font,
                ui: (asc, desc),
                avg,
                cache: HashMap::new(),
            })
        }

        pub(super) fn needs_idle_trim(&self) -> bool {
            self.cache.len() > 2048
                || self.cache.capacity() > self.cache.len().saturating_mul(2) + 32
        }

        pub(super) fn trim_idle_caches(&mut self) {
            self.cache.clear();
            self.cache.shrink_to_fit();
        }

        /// The em height in device pixels (GDI rounds the requested height).
        fn px(f: Font, scale: f32) -> f32 {
            (f32::from(f.size) * scale).round().max(1.0)
        }

        fn vm(&self, f: Font) -> Vm {
            match f.face {
                Face::Ui => self.ui,
                Face::Light => SEGOE_UI,
            }
        }

        /// Horizontal squeeze for a requested average character width (GDI's `lfWidth`).
        fn squeeze(&self, f: Font, scale: f32) -> f32 {
            if f.width == 0 {
                return 1.0;
            }
            let want = (f32::from(f.width) * scale).round().max(1.0);
            (want / (self.avg * Self::px(f, scale))).clamp(0.3, 2.0)
        }

        /// Synthetic bold: glyphs widen by this many pixels (and advance as much further).
        fn embolden(px: f32) -> usize {
            (px / 24.0).round().max(1.0) as usize
        }

        pub(super) fn glyph(&mut self, c: char, f: Font, scale: f32) -> &Glyph {
            let (px, k) = (Self::px(f, scale), self.squeeze(f, scale));
            let key = (c, px.to_bits(), k.to_bits(), f.bold, f.italic);
            let font = &self.font;
            self.cache.entry(key).or_insert_with(|| {
                let (m, cov) = font.rasterize(c, px);
                // Condense.
                let (mut w, h) = (m.width, m.height);
                let mut cov = cov;
                let mut xmin = m.xmin;
                if (k - 1.0).abs() > 1e-3 && w > 0 {
                    let nw = ((w as f32 * k).round() as usize).max(1);
                    let mut out = vec![0u8; nw * h];
                    for y in 0..h {
                        for x in 0..nw {
                            let sx = (((x as f32 + 0.5) / k) as usize).min(w - 1);
                            out[y * nw + x] = cov[y * w + sx];
                        }
                    }
                    xmin = (xmin as f32 * k).round() as i32;
                    (cov, w) = (out, nw);
                }
                let mut advance = m.advance_width * k;
                // Bold: each pixel spreads `b` to the right.
                if f.bold && w > 0 {
                    let b = Self::embolden(px);
                    let nw = w + b;
                    let mut out = vec![0u8; nw * h];
                    for y in 0..h {
                        for x in 0..nw {
                            let lo = x.saturating_sub(b);
                            out[y * nw + x] = (lo..=x.min(w - 1))
                                .map(|sx| cov[y * w + sx])
                                .max()
                                .unwrap_or(0);
                        }
                    }
                    (cov, w) = (out, nw);
                    advance += b as f32;
                }
                // Italic: rows above the baseline shift right in proportion to their height.
                if f.italic && w > 0 {
                    let top = m.ymin + h as i32;
                    let shift =
                        |y: usize| ((top - y as i32) as f32 * SLANT).round().max(0.0) as usize;
                    let extra = shift(0).max(shift(h.saturating_sub(1)));
                    let nw = w + extra;
                    let mut out = vec![0u8; nw * h];
                    for y in 0..h {
                        let s = shift(y);
                        out[y * nw + s..y * nw + s + w].copy_from_slice(&cov[y * w..(y + 1) * w]);
                    }
                    (cov, w) = (out, nw);
                }
                Glyph {
                    cov,
                    w,
                    h,
                    xmin,
                    ymin: m.ymin,
                    advance,
                }
            })
        }

        pub fn metrics(&mut self, f: Font, scale: f32) -> (i32, i32) {
            let px = Self::px(f, scale);
            let (a, d) = self.vm(f);
            let (asc, desc) = ((a * px).round() as i32, (d * px).round() as i32);
            (asc + desc, asc)
        }

        pub fn extent(&mut self, f: Font, scale: f32, s: &str) -> (i32, i32) {
            let w: f32 = s.chars().map(|c| self.glyph(c, f, scale).advance).sum();
            (w.round() as i32, self.metrics(f, scale).0)
        }

        #[allow(clippy::too_many_arguments)]
        pub fn draw(
            &mut self,
            pix: &mut Pixmap,
            clip: ClipPx,
            f: Font,
            scale: f32,
            x: i32,
            y: i32,
            c: Color,
            s: &str,
            vertical: bool,
        ) {
            let asc = self.metrics(f, scale).1;
            let pw = pix.width() as i32;
            let mut pen = 0.0f32;
            for ch in s.chars() {
                let g = self.glyph(ch, f, scale);
                // Glyph box relative to the cell's top-left (whole pixels).
                let gx0 = pen.round() as i32 + g.xmin;
                let gy0 = asc - g.ymin - g.h as i32;
                let data = pix.data_mut();
                for j in 0..g.h {
                    for i in 0..g.w {
                        let a = u32::from(g.cov[j * g.w + i]) * u32::from(c.a) / 255;
                        if a == 0 {
                            continue;
                        }
                        let (lx, ly) = (gx0 + i as i32, gy0 + j as i32);
                        let (dx, dy) = if vertical {
                            (x + ly, y - lx)
                        } else {
                            (x + lx, y + ly)
                        };
                        if dx < clip.0 || dy < clip.1 || dx >= clip.2 || dy >= clip.3 {
                            continue;
                        }
                        let kk = ((dy * pw + dx) * 4) as usize;
                        for (n, v) in [c.r, c.g, c.b].into_iter().enumerate() {
                            let d = u32::from(data[kk + n]);
                            data[kk + n] = ((u32::from(v) * a + d * (255 - a)) / 255) as u8;
                        }
                    }
                }
                pen += g.advance;
            }
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn cell_and_baseline_follow_the_win_metrics() {
            let mut fd = Fd::new().unwrap();
            // Cuprum: win ascent 910, descent 210 of 1000 units.
            assert_eq!(fd.metrics(Font::new(20), 1.0), (22, 18));
            assert_eq!(fd.metrics(Font::new(20), 1.5), (33, 27));
            // The light face sits on Segoe UI's baseline.
            assert_eq!(fd.metrics(Font::light(32, 13), 1.0).1, 35);
        }

        #[test]
        fn bold_italic_and_condensed_widths() {
            let mut fd = Fd::new().unwrap();
            let f = Font::new(20);
            let plain = fd.extent(f, 1.0, "Pattern").0;
            assert!(fd.extent(f.bold(), 1.0, "Pattern").0 > plain);
            assert_eq!(
                fd.extent(f.italic(), 1.0, "Pattern").0,
                plain,
                "italic keeps the advances"
            );
            assert!(fd.extent(Font::condensed(20, 6), 1.0, "Pattern").0 < plain);
            // Drawing stays inside the pixmap whatever the style.
            let mut pix = Pixmap::new(64, 32).unwrap();
            for f in [f, f.bold(), f.italic(), f.bold().italic()] {
                fd.draw(
                    &mut pix,
                    (0, 0, 64, 32),
                    f,
                    1.0,
                    60,
                    20,
                    Color::rgb(0xffffff),
                    "Wg",
                    false,
                );
                fd.draw(
                    &mut pix,
                    (0, 0, 64, 32),
                    f,
                    1.0,
                    2,
                    30,
                    Color::rgb(0xffffff),
                    "Wg",
                    true,
                );
            }
        }
    }
}
