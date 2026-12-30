// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Image decoding, filtered blitting, resampling, and XRGB present-buffer copies.

use super::*;

impl Canvas {
    /// Decodes a PNG into `(w, h, 0x00RRGGBB pixels)` for [`Canvas::image`] (alpha is dropped).
    pub fn decode_png(bytes: &[u8]) -> Option<(usize, usize, Vec<u32>)> {
        let pm = tiny_skia::Pixmap::decode_png(bytes).ok()?;
        let px = pm.pixels().iter().map(|p| {
            let c = p.demultiply();
            u32::from(c.red()) << 16 | u32::from(c.green()) << 8 | u32::from(c.blue())
        });
        Some((pm.width() as usize, pm.height() as usize, px.collect()))
    }

    /// Draws a `w` x `h` image of `0x00RRGGBB` pixels stretched over `r` (clipped). Filtered, so a picture stays smooth
    /// at any display scale: each device pixel averages the source pixels it covers when shrinking, and blends the
    /// nearest four when enlarging. Pixel for pixel, the image is copied as it is. Spec: ui/ui-scaling.md §5.
    pub fn image(&mut self, r: Rect, w: usize, h: usize, px: &[u32]) {
        if w == 0 || h == 0 || px.len() < w * h {
            return;
        }
        for i in 0..self.clip_count() {
            let clip = self.clip_at(i);
            self.image_in(clip, r, w, h, px);
        }
    }

    /// Draw an opaque RGB raster without filtering. GPU capture records one
    /// revisioned texture command per clip; the CPU path copies nearest pixels.
    pub fn raster(&mut self, r: Rect, image: &RasterImage) {
        if ![r.x, r.y, r.w, r.h].iter().all(|v| v.is_finite()) || r.is_empty() {
            return;
        }
        let (w, h) = image.dimensions();
        let (w, h) = (w as usize, h as usize);
        let px = image.pixels();
        let k = self.scale;
        let bounds = Rect::new(
            0.0,
            0.0,
            self.pixmap.width() as f32 / k,
            self.pixmap.height() as f32 / k,
        );
        if self.gpu_draws.is_some() {
            for i in 0..self.clip_count() {
                let (x0, y0, x1, y1) = self.clip_at(i);
                let clip = Rect::new(
                    x0 as f32 / k,
                    y0 as f32 / k,
                    (x1 - x0) as f32 / k,
                    (y1 - y0) as f32 / k,
                )
                .intersect(&bounds);
                if let Some(draws) = &mut self.gpu_draws {
                    draws.push_raster(image, r, clip);
                }
            }
        }
        let (ox, oy) = (r.x * k, r.y * k);
        let (rw, rh) = (r.w * k, r.h * k);
        let pixels = self.pixmap.width() as usize;
        for clip in 0..self.clip_count() {
            let (cx0, cy0, cx1, cy1) = self.clip_at(clip);
            let x0 = (ox.round() as i32).max(cx0);
            let y0 = (oy.round() as i32).max(cy0);
            let x1 = ((ox + rw).round() as i32).min(cx1);
            let y1 = ((oy + rh).round() as i32).min(cy1);
            if x0 >= x1 || y0 >= y1 {
                continue;
            }
            self.mark(x0, y0, x1, y1);
            let dest = self.pixmap.pixels_mut();
            for y in y0..y1 {
                let sy = (((y as f32 + 0.5 - oy) / rh * h as f32) as usize).min(h - 1);
                for x in x0..x1 {
                    let sx = (((x as f32 + 0.5 - ox) / rw * w as f32) as usize).min(w - 1);
                    let v = px[sy * w + sx];
                    dest[y as usize * pixels + x as usize] = PremultipliedColorU8::from_rgba(
                        (v >> 16) as u8,
                        (v >> 8) as u8,
                        v as u8,
                        255,
                    )
                    .expect("opaque");
                }
            }
        }
    }

    fn image_in(
        &mut self,
        (cx0, cy0, cx1, cy1): (i32, i32, i32, i32),
        r: Rect,
        w: usize,
        h: usize,
        px: &[u32],
    ) {
        let k = self.scale;
        let (x0, x1) = (
            ((r.x * k).round() as i32).max(cx0),
            ((r.right() * k).round() as i32).min(cx1),
        );
        let (y0, y1) = (
            ((r.y * k).round() as i32).max(cy0),
            ((r.bottom() * k).round() as i32).min(cy1),
        );
        if x0 >= x1 || y0 >= y1 {
            return;
        }
        self.mark(x0, y0, x1, y1);
        let (rw, rh) = ((r.w * k).max(1.0), (r.h * k).max(1.0));
        let (ox, oy) = (r.x * k, r.y * k);
        if (rw, rh) == (w as f32, h as f32) && ox.fract() == 0.0 && oy.fract() == 0.0 {
            // Pixel for pixel on whole device pixels: what the filter gives, copied without it (a workspace picture
            // drawn behind the windows with every repaint).
            let (ox, oy) = (ox as i32, oy as i32);
            let pw = self.pixmap.width() as usize;
            let pixels = self.pixmap.pixels_mut();
            for y in y0..y1 {
                let src = &px[(y - oy) as usize * w..][..w];
                for x in x0..x1 {
                    let v = src[(x - ox) as usize];
                    pixels[y as usize * pw + x as usize] = PremultipliedColorU8::from_rgba(
                        (v >> 16) as u8,
                        (v >> 8) as u8,
                        v as u8,
                        255,
                    )
                    .expect("opaque");
                }
            }
            return;
        }
        // Source pixels per device pixel, and the source span (start, weights) each device column / row reads.
        let (fx, fy) = (w as f32 / rw, h as f32 / rh);
        let xs: Vec<Vec<(usize, f32)>> = (x0..x1)
            .map(|x| taps(x as f32 + 0.5 - r.x * k, fx, w))
            .collect();
        let ys: Vec<Vec<(usize, f32)>> = (y0..y1)
            .map(|y| taps(y as f32 + 0.5 - r.y * k, fy, h))
            .collect();
        let pw = self.pixmap.width() as usize;
        let pixels = self.pixmap.pixels_mut();
        for (y, ty) in (y0..y1).zip(&ys) {
            for (x, tx) in (x0..x1).zip(&xs) {
                let mut acc = [0.0f32; 3];
                for &(sy, wy) in ty {
                    for &(sx, wx) in tx {
                        let v = px[sy * w + sx];
                        let wgt = wx * wy;
                        acc[0] += ((v >> 16) & 0xff) as f32 * wgt;
                        acc[1] += ((v >> 8) & 0xff) as f32 * wgt;
                        acc[2] += (v & 0xff) as f32 * wgt;
                    }
                }
                let ch = |a: f32| a.round().clamp(0.0, 255.0) as u8;
                pixels[y as usize * pw + x as usize] =
                    PremultipliedColorU8::from_rgba(ch(acc[0]), ch(acc[1]), ch(acc[2]), 255)
                        .expect("opaque");
            }
        }
    }

    /// Copy a device-pixel region into a `0x00RRGGBB` buffer of the same width.
    pub fn copy_region_to_xrgb(&self, out: &mut [u32], r: (usize, usize, usize, usize)) {
        self.copy_region_to_xrgb_at(out, self.pixmap.width() as usize, r, (0, 0));
    }

    /// Copy a device-pixel region into a larger `0x00RRGGBB` buffer (row length `out_stride`),
    /// with the canvas placed at `(ox, oy)` in it (the main window's border surrounds the canvas).
    pub fn copy_region_to_xrgb_at(
        &self,
        out: &mut [u32],
        out_stride: usize,
        (x, y, w, h): (usize, usize, usize, usize),
        (ox, oy): (usize, usize),
    ) {
        let stride = self.pixmap.width() as usize;
        let data = self.pixmap.data();
        // SAFETY: a u32 view of whole RGBA pixels; an unaligned head (not expected) takes the per-byte path.
        let (head, px, _) = unsafe { data.align_to::<u32>() };
        for row in y..y + h {
            let d = (row + oy) * out_stride + x + ox;
            let Some(dst) = out.get_mut(d..d + w) else {
                return;
            };
            if head.is_empty() && cfg!(target_endian = "little") {
                // Bytes R G B A read as a little-endian word: swap R and B, drop A (the compiler vectorizes this).
                for (o, &v) in dst
                    .iter_mut()
                    .zip(&px[row * stride + x..row * stride + x + w])
                {
                    *o = ((v & 0xff) << 16) | (v & 0xff00) | ((v >> 16) & 0xff);
                }
            } else {
                for (o, p) in dst.iter_mut().zip(
                    data[(row * stride + x) * 4..(row * stride + x + w) * 4]
                        .as_chunks::<4>()
                        .0,
                ) {
                    *o = (u32::from(p[0]) << 16) | (u32::from(p[1]) << 8) | u32::from(p[2]);
                }
            }
        }
    }

    /// Copy the frame into a `0x00RRGGBB` buffer (softbuffer's format).
    pub fn copy_to_xrgb(&self, out: &mut [u32]) {
        for (o, p) in out
            .iter_mut()
            .zip(self.pixmap.data().as_chunks::<4>().0.iter())
        {
            *o = (u32::from(p[0]) << 16) | (u32::from(p[1]) << 8) | u32::from(p[2]);
        }
    }
}

/// A `w` x `h` image of `0x00RRGGBB` pixels resized to `dw` x `dh` with [`Canvas::image`]'s filter: drawn once at a
/// size that then copies pixel for pixel (a workspace picture, redrawn with every repaint behind the windows).
pub fn resample(w: usize, h: usize, px: &[u32], dw: usize, dh: usize) -> Vec<u32> {
    if w == 0 || h == 0 || px.len() < w * h || dw == 0 || dh == 0 {
        return vec![0; dw * dh];
    }
    let xs: Vec<Vec<(usize, f32)>> = (0..dw)
        .map(|x| taps(x as f32 + 0.5, w as f32 / dw as f32, w))
        .collect();
    let mut out = Vec::with_capacity(dw * dh);
    for y in 0..dh {
        let ty = taps(y as f32 + 0.5, h as f32 / dh as f32, h);
        for tx in &xs {
            let mut acc = [0.0f32; 3];
            for &(sy, wy) in &ty {
                for &(sx, wx) in tx {
                    let v = px[sy * w + sx];
                    let wgt = wx * wy;
                    acc[0] += ((v >> 16) & 0xff) as f32 * wgt;
                    acc[1] += ((v >> 8) & 0xff) as f32 * wgt;
                    acc[2] += (v & 0xff) as f32 * wgt;
                }
            }
            let ch = |a: f32| u32::from(a.round().clamp(0.0, 255.0) as u8);
            out.push(ch(acc[0]) << 16 | ch(acc[1]) << 8 | ch(acc[2]));
        }
    }
    out
}

/// Source pixels (index, weight; weights sum to 1) that the device pixel centred at `d` (device px from the image's
/// left / top edge) reads from an `n`-pixel source when one device pixel spans `f` source pixels.
fn taps(d: f32, f: f32, n: usize) -> Vec<(usize, f32)> {
    let last = n as f32;
    if f > 1.0 {
        // Shrinking: average the covered span [s0, s1), partial pixels by their coverage.
        let (s0, s1) = (
            ((d - 0.5) * f).clamp(0.0, last),
            ((d + 0.5) * f).clamp(0.0, last),
        );
        let mut out = Vec::with_capacity(f.ceil() as usize + 1);
        let mut i = s0.floor() as usize;
        while (i as f32) < s1 && i < n {
            let cover = (s1.min(i as f32 + 1.0) - s0.max(i as f32)).max(0.0);
            if cover > 0.0 {
                out.push((i, cover / (s1 - s0)));
            }
            i += 1;
        }
        if out.is_empty() {
            out.push(((s0 as usize).min(n - 1), 1.0));
        }
        out
    } else {
        // Enlarging (or 1:1): linear between the two nearest source centres.
        let s = (d * f - 0.5).clamp(0.0, last - 1.0);
        let i = s.floor() as usize;
        let t = s - i as f32;
        if t <= 1e-4 || i + 1 >= n {
            vec![(i.min(n - 1), 1.0)]
        } else {
            vec![(i, 1.0 - t), (i + 1, t)]
        }
    }
}
