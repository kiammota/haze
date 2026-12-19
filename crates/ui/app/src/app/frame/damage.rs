use crate::app::*;

/// What needs repainting before the next present.
#[derive(Clone, PartialEq)]
pub(in crate::app) enum Damage {
    None,
    /// Separate regions (a playhead, the clock and a meter are far apart: one bounding box would cover most of the
    /// frame).
    Rects(Vec<Rect>),
    Full,
}

/// Something drawn over the playlist (`App::playlist_covers`): what it may paint or hit, the window it is (None for
/// the toolbar) and the part of it its frame fills with opaque colour first, while it floats (`App::win_solid`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub(in crate::app) struct Cover {
    pub(in crate::app) bounds: Rect,
    pub(in crate::app) win: Option<Win>,
    pub(in crate::app) solid: Option<Rect>,
}

/// A canvas area a paint moved instead of repainting it (a playlist scroll): by `dx`, `dy` device pixels right and
/// down, except the pixels wholly inside `keep` (windows over it that did not change, `ui::keep_area`).
#[derive(Debug, Clone, PartialEq)]
pub struct Moved {
    pub area: Rect,
    pub dx: i32,
    pub dy: i32,
    pub keep: Vec<Rect>,
}

/// The smallest scroll step whose move is whole device pixels on the playlist's drawing grid (1/256 px) at `scale`:
/// 1 px at 100 %, 2 at 150 %, 4 at 125 % and 175 %. None at a scale off that grid (no move is exact there).
pub(in crate::app) fn blit_step(scale: f32) -> Option<f32> {
    (0..=16).map(|e| 2f32.powi(e - 8)).find(|q| (f64::from(*q) * f64::from(scale)).fract() == 0.0)
}

/// `r` moved by (dx, dy).
pub(in crate::app) fn moved_by(r: Rect, dx: f64, dy: f64) -> Rect {
    Rect::new(r.x + dx as f32, r.y + dy as f32, r.w, r.h)
}

/// The parts of `a` outside `b`: up to four rects (above, below, left and right of their overlap).
pub(in crate::app) fn rect_minus(a: Rect, b: Rect) -> Vec<Rect> {
    let o = a.intersect(&b);
    if o.is_empty() {
        return if a.is_empty() { Vec::new() } else { vec![a] };
    }
    let ltrb = |x0: f32, y0: f32, x1: f32, y1: f32| Rect::new(x0, y0, x1 - x0, y1 - y0);
    [
        ltrb(a.x, a.y, a.right(), o.y),
        ltrb(a.x, o.bottom(), a.right(), a.bottom()),
        ltrb(a.x, o.y, o.x, o.bottom()),
        ltrb(o.right(), o.y, a.right(), o.bottom()),
    ]
    .into_iter()
    .filter(|r| !r.is_empty())
    .collect()
}

/// Past this many separate damage rects, the two whose merge adds the least area are merged.
pub(in crate::app) const MAX_DAMAGE_RECTS: usize = 32;

/// Add `r` to a damage list, merging it with rects it overlaps or nearly touches when the merge adds little area.
pub(in crate::app) fn add_damage(v: &mut Vec<Rect>, r: Rect) {
    if r.is_empty() {
        return;
    }
    let area = |r: &Rect| r.w * r.h;
    let mut r = r;
    loop {
        let mut merged = false;
        v.retain(|o| {
            let u = o.union(&r);
            if area(&u) <= area(o) + area(&r) + 2048.0 {
                r = u;
                merged = true;
                false
            } else {
                true
            }
        });
        if !merged {
            break;
        }
    }
    v.push(r);
    while v.len() > MAX_DAMAGE_RECTS {
        let mut best = (f32::MAX, 0, 1);
        for i in 0..v.len() {
            for j in i + 1..v.len() {
                let cost = area(&v[i].union(&v[j])) - area(&v[i]) - area(&v[j]);
                if cost < best.0 {
                    best = (cost, i, j);
                }
            }
        }
        let b = v.swap_remove(best.2);
        v[best.1] = v[best.1].union(&b);
    }
}
