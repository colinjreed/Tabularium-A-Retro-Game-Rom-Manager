//! Pixel Dusk: an 8-bit dusk scene (a striped sun setting into the sea
//! between teal mountains, under a banded sky with stars and streaky
//! clouds), drawn a pixel at a time at a quarter of the window's resolution
//! and shown with chunky, unsmoothed pixels. Colour bands meet with ordered
//! dithering, as on 8-bit hardware.

use super::{c, hash3};
use egui::{Color32, ColorImage, Painter, Pos2, Rect, Shape, Stroke, Vec2};

/// Points per scene pixel.
pub(super) const PX: f32 = 4.0;

const BAYER: [[u8; 4]; 4] = [[0, 8, 2, 10], [12, 4, 14, 6], [3, 11, 1, 9], [15, 7, 13, 5]];

fn bayer(x: usize, y: usize) -> f32 {
    (BAYER[y % 4][x % 4] as f32 + 0.5) / 16.0
}

fn rnd(x: i64, y: i64, seed: u32) -> f32 {
    hash3(x as u32, y as u32, seed) as f32 / u32::MAX as f32
}

/// Smooth 1-D noise in 0..1.
fn noise(x: f32, seed: u32) -> f32 {
    let i = x.floor();
    let f = x - i;
    let u = f * f * (3.0 - 2.0 * f);
    let a = rnd(i as i64, 0, seed);
    let b = rnd(i as i64 + 1, 0, seed);
    a + (b - a) * u
}

/// A colour along a ramp, dithered between neighbouring steps.
fn ramp(cols: &[u32], t: f32, x: usize, y: usize) -> Color32 {
    let f = t.clamp(0.0, 1.0) * (cols.len() - 1) as f32;
    let i = f.floor() as usize;
    let fr = f - i as f32;
    if i + 1 < cols.len() && fr > bayer(x, y) {
        c(cols[i + 1])
    } else {
        c(cols[i])
    }
}

const SKY: &[u32] = &[
    0x0f0920, 0x170c32, 0x22104a, 0x341660, 0x4d1a70, 0x6c1f78, 0x91287c, 0xb9347e, 0xe04a7c,
    0xfa6874, 0xff8f62,
];
const SUN: &[u32] = &[0xffe76a, 0xffc94c, 0xffa13e, 0xff7448, 0xff4a68];
const SEA: &[u32] = &[0x2a1452, 0x1f0f44, 0x170b36, 0x10082a, 0x0a061e];
const TEAL: &[u32] = &[0x8af5d6, 0x4fd4b8, 0x2fa69c, 0x1f7a82, 0x175466, 0x10344a];
const GLOW: u32 = 0xff4fa0;
const RIM: u32 = 0xff86b6;

/// The scene, `w` × `h` scene pixels.
pub(super) fn scene(w: usize, h: usize) -> ColorImage {
    let mut img = ColorImage::filled([w, h], c(SKY[0]));
    let (wf, hf) = (w as f32, h as f32);
    let hz = (hf * 0.6).round() as usize;
    let (scx, scy) = (wf * 0.5, hf * 0.6 - hf * 0.07);
    let r = hf * 0.21;
    let mut put = |x: usize, y: usize, col: Color32| {
        if x < w && y < h {
            img.pixels[y * w + x] = col;
        }
    };

    // Sky, with stars high up and a glow round the sun.
    for y in 0..hz {
        let t = (y as f32 / hz as f32).powf(1.15);
        for x in 0..w {
            let mut col = ramp(SKY, t, x, y);
            let d = ((x as f32 - scx).powi(2) + (y as f32 - scy).powi(2)).sqrt() / r;
            if d < 1.7 {
                let g = ((1.7 - d) / 0.7).clamp(0.0, 1.0) * 0.55;
                if g > bayer(x, y) {
                    col = super::mix(col, c(GLOW), 0.45);
                }
            }
            if t < 0.5 && rnd(x as i64, y as i64, 7) < 0.006 * (1.0 - t / 0.5) {
                col = if rnd(x as i64, y as i64, 8) < 0.7 {
                    c(0xfff3c8)
                } else {
                    c(0xc8b4ff)
                };
            }
            put(x, y, col);
        }
    }

    // The sun, striped across its lower half.
    let top = scy - r;
    let stripes_from = scy - r * 0.5;
    for y in (top.max(0.0) as usize)..hz {
        let yf = y as f32;
        if yf > stripes_from {
            let rel = (yf - stripes_from) / (hz as f32 - stripes_from);
            let period = (r * 0.2).max(4.0);
            let gap = 0.1 + rel * 0.5;
            if ((yf - stripes_from) / period).fract() < gap {
                continue;
            }
        }
        let t = (yf - top) / (hz as f32 - top);
        for x in 0..w {
            if ((x as f32 - scx).powi(2) + (yf - scy).powi(2)).sqrt() <= r {
                put(x, y, ramp(SUN, t, x, y));
            }
        }
    }

    // Streaky clouds, lit pink from below: (height, centre, length as
    // fractions; rows).
    let clouds: [(f32, f32, f32, usize); 8] = [
        (0.08, 0.24, 0.34, 4),
        (0.14, 0.80, 0.28, 3),
        (0.24, 0.55, 0.40, 5),
        (0.30, 0.12, 0.26, 3),
        (0.38, 0.38, 0.30, 3),
        (0.47, 0.72, 0.38, 4),
        (0.55, 0.22, 0.24, 3),
        (0.62, 0.55, 0.22, 2),
    ];
    for (i, (cy, cx, len, rows)) in clouds.iter().enumerate() {
        let y0 = (hz as f32 * cy) as usize;
        let seed = 40 + i as u32 * 3;
        for row in 0..*rows {
            // Wider in the middle rows, each row shifted a little.
            let mid = (*rows as f32 - 1.0) / 2.0;
            let shrink = ((row as f32 - mid).abs() / (mid + 1.0)) * 0.55;
            let half = wf * len * 0.5 * (1.0 - shrink) * (0.8 + noise(row as f32, seed) * 0.4);
            let shift = (noise(row as f32 * 1.7, seed + 1) - 0.5) * wf * len * 0.5;
            let x0 = (wf * cx - half + shift).max(0.0) as usize;
            let x1 = ((wf * cx + half + shift).max(0.0) as usize).min(w);
            let bottom = row + 1 == *rows;
            for x in x0..x1 {
                if (x - x0 < 4 || x1 - x < 4) && rnd(x as i64, row as i64, seed + 2) < 0.45 {
                    continue; // ragged ends
                }
                let edge = (x as f32 - x0 as f32).min(x1 as f32 - x as f32) / half.max(1.0);
                let col = if bottom {
                    if edge > 0.15 && bayer(x, y0 + row) < 0.6 {
                        c(0xffa6c8) // lit underside
                    } else {
                        c(0xe0628f)
                    }
                } else if row == 0 {
                    c(0x5a2275)
                } else if bayer(x, y0 + row) < 0.25 + row as f32 * 0.15 {
                    c(0xb8417f)
                } else {
                    c(0x80307c)
                };
                put(x, y0 + row * 2, col);
                put(x, y0 + row * 2 + 1, col);
            }
        }
    }

    // Low purple hills along the horizon.
    for x in 0..w {
        let hh = 1.0 + noise(x as f32 * 0.06, 3) * hf * 0.035 + noise(x as f32 * 0.2, 4) * 2.0;
        let ridge = hz as f32 - hh;
        for y in (ridge.max(0.0) as usize)..hz {
            let col = if (y as f32) < ridge + 1.0 {
                c(0x7a3a94)
            } else if bayer(x, y) < 0.5 {
                c(0x3a1d63)
            } else {
                c(0x2e1752)
            };
            put(x, y, col);
        }
    }

    // The sea, with the sun's reflection breaking into streaks.
    for y in hz..h {
        let t = (y - hz) as f32 / (h - hz).max(1) as f32;
        for x in 0..w {
            let mut col = ramp(SEA, t, x, y);
            let dx = (x as f32 - scx).abs();
            let hw = r * (0.55 + t * 1.1);
            if dx < hw {
                let cell = (x as f32 / (2.0 + t * 5.0)) as i64;
                let p = 0.75 - dx / hw * 0.6 - t * 0.15;
                if (y - hz).is_multiple_of(2) && rnd(cell, y as i64, 11) < p {
                    col = ramp(SUN, 0.15 + t * 0.7 + dx / hw * 0.3, x, y);
                }
            } else if rnd(x as i64 / 3, y as i64, 12) < 0.012 && (y - hz) % 2 == 1 {
                col = if rnd(x as i64, y as i64, 13) < 0.5 {
                    c(0x3fd8c8)
                } else {
                    c(0xc94a8f)
                };
            }
            put(x, y, col);
        }
    }
    for x in 0..w {
        if rnd(x as i64, 0, 14) < 0.85 {
            put(x, hz, c(0xff7fae));
        }
    }

    // Teal mountains framing the sea, lit from the sun, with a pink rim of
    // light along their ridges.
    let ridge_left = |x: f32| {
        let xl = wf * 0.38;
        let u = (x / xl).clamp(0.0, 1.2);
        hf * 0.2
            + hf * 0.86 * u.powf(1.5)
            + (noise(x * 0.12, 21) - 0.5) * hf * 0.1 * (1.0 - u).max(0.0)
            + (noise(x * 0.45, 22) - 0.5) * hf * 0.025
    };
    let ridge_right = |x: f32| {
        let xr = wf * 0.32;
        let u = ((wf - 1.0 - x) / xr).clamp(0.0, 1.2);
        hf * 0.3
            + hf * 0.78 * u.powf(1.4)
            + (noise(x * 0.12, 31) - 0.5) * hf * 0.1 * (1.0 - u).max(0.0)
            + (noise(x * 0.45, 32) - 0.5) * hf * 0.025
    };
    // A hazy purple range behind them.
    let far = |x: f32, left: bool| {
        let u = if left {
            x / (wf * 0.5)
        } else {
            (wf - 1.0 - x) / (wf * 0.45)
        };
        let u = u.clamp(0.0, 1.3);
        hf * 0.32
            + hf * 0.34 * u.powf(1.2)
            + (noise(x * 0.09, if left { 61 } else { 62 }) - 0.5) * hf * 0.12 * (1.0 - u).max(0.0)
    };
    for x in 0..w {
        let xf = x as f32;
        let top = far(xf, true).min(far(xf, false));
        for y in (top.max(0.0) as usize)..hz {
            let depth = y as f32 - top;
            let col = if depth < 1.0 {
                c(0xc0609a)
            } else {
                ramp(
                    &[0x5d2f8a, 0x4a2678, 0x3a1d63],
                    depth / (hz as f32 - top).max(1.0),
                    x,
                    y,
                )
            };
            put(x, y, col);
        }
    }
    for (ridge, facing_right) in [
        (&ridge_left as &dyn Fn(f32) -> f32, true),
        (&ridge_right as &dyn Fn(f32) -> f32, false),
    ] {
        for x in 0..w {
            let xf = x as f32;
            let top = ridge(xf);
            if top >= hf {
                continue;
            }
            let slope = ridge(xf + 1.0) - ridge(xf - 1.0);
            let lit = if facing_right {
                slope > 0.0
            } else {
                slope < 0.0
            };
            for y in (top.max(0.0) as usize)..h {
                let depth = y as f32 - top;
                let col = if depth < 1.0 {
                    if lit {
                        c(TEAL[0])
                    } else {
                        c(RIM)
                    }
                } else {
                    // Rock faces: diagonal facets catching the light or not.
                    let lean = if facing_right { 1.0 } else { -1.0 };
                    let face = noise((xf * 0.16 + lean * y as f32 * 0.1) * 1.0, 23);
                    let facet = if face > 0.55 {
                        -0.9
                    } else if face < 0.35 {
                        1.1
                    } else {
                        0.0
                    };
                    let mut i = if lit { 1.3 } else { 2.5 } + facet + depth / (hf * 0.25);
                    if rnd(x as i64 / 3, y as i64, 24) < 0.07 {
                        i += 1.0; // crags
                    }
                    let i = i.clamp(1.0, (TEAL.len() - 1) as f32);
                    if lit && rnd(x as i64, y as i64, 25) < 0.006 {
                        c(0xffd36a)
                    } else {
                        ramp(TEAL, i / (TEAL.len() - 1) as f32, x, y)
                    }
                };
                put(x, y, col);
            }
        }
    }
    img
}

/// A frame in 8-bit style: 2-point lines with stepped corners.
pub(super) fn frame(p: &Painter, r: Rect, col: Color32) {
    let (k, t) = (PX, 2.0);
    let fill = |a: Pos2, b: Pos2| p.rect_filled(Rect::from_two_pos(a, b), 0, col);
    fill(
        Pos2::new(r.left() + k, r.top()),
        Pos2::new(r.right() - k, r.top() + t),
    );
    fill(
        Pos2::new(r.left() + k, r.bottom() - t),
        Pos2::new(r.right() - k, r.bottom()),
    );
    fill(
        Pos2::new(r.left(), r.top() + k),
        Pos2::new(r.left() + t, r.bottom() - k),
    );
    fill(
        Pos2::new(r.right() - t, r.top() + k),
        Pos2::new(r.right(), r.bottom() - k),
    );
    for (x, y) in [
        (r.left() + t, r.top() + t),
        (r.right() - k, r.top() + t),
        (r.left() + t, r.bottom() - k),
        (r.right() - k, r.bottom() - k),
    ] {
        fill(Pos2::new(x, y), Pos2::new(x + k - t, y + k - t));
    }
}

/// An 8-bit button: notched corners, a hard shadow and a lit top edge.
pub(super) fn button(p: &Painter, r: Rect, fill: Color32) {
    let notch = |r: Rect, k: f32| {
        vec![
            Pos2::new(r.left() + k, r.top()),
            Pos2::new(r.right() - k, r.top()),
            Pos2::new(r.right(), r.top() + k),
            Pos2::new(r.right(), r.bottom() - k),
            Pos2::new(r.right() - k, r.bottom()),
            Pos2::new(r.left() + k, r.bottom()),
            Pos2::new(r.left(), r.bottom() - k),
            Pos2::new(r.left(), r.top() + k),
        ]
    };
    p.add(Shape::convex_polygon(
        notch(r.translate(Vec2::splat(3.0)), 3.0),
        Color32::from_black_alpha(160),
        Stroke::NONE,
    ));
    p.add(Shape::convex_polygon(notch(r, 3.0), fill, Stroke::NONE));
    p.rect_filled(
        Rect::from_min_max(
            Pos2::new(r.left() + 3.0, r.top() + 1.0),
            Pos2::new(r.right() - 3.0, r.top() + 3.0),
        ),
        0,
        Color32::from_white_alpha(70),
    );
    p.rect_filled(
        Rect::from_min_max(
            Pos2::new(r.left() + 3.0, r.bottom() - 3.0),
            Pos2::new(r.right() - 3.0, r.bottom() - 1.0),
        ),
        0,
        Color32::from_black_alpha(60),
    );
}
