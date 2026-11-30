//! Pixel Dusk: an 8-bit dusk scene (a striped sun setting into the sea
//! between teal mountains, under a banded sky with stars and streaky
//! clouds), drawn a pixel at a time at a quarter of the window's resolution
//! and shown with chunky, unsmoothed pixels. Colour bands meet with ordered
//! dithering, as on 8-bit hardware.

use super::hash3;
use egui::{Color32, ColorImage, Painter, Pos2, Rect, Shape, Stroke, Vec2};

/// Points per scene pixel.
pub(super) const PX: f32 = 3.0;

const BAYER: [[u8; 4]; 4] = [[0, 8, 2, 10], [12, 4, 14, 6], [3, 11, 1, 9], [15, 7, 13, 5]];

fn bayer(x: usize, y: usize) -> f32 {
    (BAYER[y % 4][x % 4] as f32 + 0.5) / 16.0
}

fn rnd(x: i64, y: i64, seed: u32) -> f32 {
    hash3(x as u32, y as u32, seed) as f32 / u32::MAX as f32
}

/// Smooth 2-D value noise in 0..1.
fn vnoise(x: f32, y: f32, seed: u32) -> f32 {
    noise2(x, y, seed, true)
}

/// 2-D value noise; without smoothing it's made of flat facets with sharp
/// creases, like cut rock.
fn noise2(x: f32, y: f32, seed: u32, smooth: bool) -> f32 {
    let (xi, yi) = (x.floor(), y.floor());
    let (fx, fy) = (x - xi, y - yi);
    let s = |t: f32| if smooth { t * t * (3.0 - 2.0 * t) } else { t };
    let (u, v) = (s(fx), s(fy));
    let (xi, yi) = (xi as i64, yi as i64);
    let a = rnd(xi, yi, seed);
    let b = rnd(xi + 1, yi, seed);
    let c_ = rnd(xi, yi + 1, seed);
    let d = rnd(xi + 1, yi + 1, seed);
    let top = a + (b - a) * u;
    let bot = c_ + (d - c_) * u;
    top + (bot - top) * v
}

fn fbm(x: f32, y: f32, seed: u32, octaves: u32) -> f32 {
    let (mut sum, mut amp, mut norm, mut f) = (0.0, 1.0, 0.0, 1.0);
    for o in 0..octaves {
        sum += amp * vnoise(x * f, y * f, seed + o * 17);
        norm += amp;
        amp *= 0.5;
        f *= 2.03;
    }
    sum / norm
}

/// Ridged noise: sharp crests, like rock ridges and gullies.
fn ridged(x: f32, y: f32, seed: u32, octaves: u32) -> f32 {
    ridged_with(x, y, seed, octaves, true)
}

/// Ridged noise made of flat facets.
fn faceted(x: f32, y: f32, seed: u32, octaves: u32) -> f32 {
    ridged_with(x, y, seed, octaves, false)
}

fn ridged_with(x: f32, y: f32, seed: u32, octaves: u32, smooth: bool) -> f32 {
    let (mut sum, mut amp, mut norm, mut f) = (0.0, 1.0, 0.0, 1.0);
    for o in 0..octaves {
        let n = 1.0 - (2.0 * noise2(x * f, y * f, seed + o * 23, smooth) - 1.0).abs();
        sum += amp * n * n;
        norm += amp;
        amp *= 0.5;
        f *= 2.1;
    }
    sum / norm
}

type Rgb = [f32; 3];

fn rgb(hex: u32) -> Rgb {
    [
        ((hex >> 16) & 255) as f32 / 255.0,
        ((hex >> 8) & 255) as f32 / 255.0,
        (hex & 255) as f32 / 255.0,
    ]
}

fn lerp(a: Rgb, b: Rgb, t: f32) -> Rgb {
    let t = t.clamp(0.0, 1.0);
    [
        a[0] + (b[0] - a[0]) * t,
        a[1] + (b[1] - a[1]) * t,
        a[2] + (b[2] - a[2]) * t,
    ]
}

/// A colour along a gradient of (position, colour) stops.
fn grad(stops: &[(f32, u32)], t: f32) -> Rgb {
    let t = t.clamp(0.0, 1.0);
    for w in stops.windows(2) {
        let ((t0, c0), (t1, c1)) = (w[0], w[1]);
        if t <= t1 {
            return lerp(rgb(c0), rgb(c1), (t - t0) / (t1 - t0).max(1e-6));
        }
    }
    rgb(stops[stops.len() - 1].1)
}

/// Quantise to a limited number of shades per channel, dithered, for the
/// banded look of pixel art.
fn post(c: Rgb, x: usize, y: usize, levels: f32) -> Color32 {
    let d = bayer(x, y) - 0.5;
    let q = |v: f32| (((v * levels + d).round() / levels).clamp(0.0, 1.0) * 255.0) as u8;
    Color32::from_rgb(q(c[0]), q(c[1]), q(c[2]))
}

const SKY: &[(f32, u32)] = &[
    (0.0, 0x0a061c),
    (0.22, 0x1a0c3a),
    (0.42, 0x381564),
    (0.58, 0x641d78),
    (0.72, 0x9c297c),
    (0.84, 0xd8457b),
    (0.93, 0xf97272),
    (1.0, 0xffa95e),
];
const SUN: &[(f32, u32)] = &[
    (0.0, 0xfff07a),
    (0.35, 0xffc84e),
    (0.65, 0xff8f45),
    (1.0, 0xff4a6a),
];
const ROCK: &[(f32, u32)] = &[
    (0.0, 0x081a2c),
    (0.18, 0x0f2f45),
    (0.34, 0x15505f),
    (0.5, 0x1f7a7d),
    (0.66, 0x34a596),
    (0.8, 0x6bd6b8),
    (0.92, 0xb4f7de),
    (1.0, 0xeafff6),
];

/// The scene, `w` × `h` scene pixels.
pub(super) fn scene(w: usize, h: usize) -> ColorImage {
    let mut buf: Vec<Rgb> = vec![[0.0; 3]; w * h];
    // Shades per channel when quantising: fewer for the rock, for crisp bands.
    let mut levels: Vec<f32> = vec![22.0; w * h];
    let (wf, hf) = (w as f32, h as f32);
    let hz = (hf * 0.6).round();
    let hzi = hz as usize;
    let (scx, scy) = (wf * 0.5, hz - hf * 0.075);
    let r = hf * 0.2;
    let idx = |x: usize, y: usize| y * w + x;
    let glow = rgb(0xff4f9f);

    // Sky: a smooth dusk gradient, a glow round the sun and warm haze low down.
    for y in 0..hzi {
        let t = (y as f32 / hz).powf(1.2);
        for x in 0..w {
            let mut c = grad(SKY, t);
            let d = ((x as f32 - scx).powi(2) + ((y as f32 - scy) * 1.25).powi(2)).sqrt() / r;
            if d > 0.95 {
                let g = (-(d - 1.0) * 1.6).exp() * 0.55;
                c = lerp(c, glow, g);
            }
            let haze = ((y as f32 - hz * 0.7) / (hz * 0.3)).clamp(0.0, 1.0);
            let near = 1.0 - ((x as f32 - scx).abs() / (wf * 0.6)).min(1.0);
            c = lerp(c, rgb(0xffb36a), haze * haze * near * 0.35);
            buf[idx(x, y)] = c;
        }
    }
    // Stars: small and faint, a few bright ones with a twinkle cross.
    for y in 0..(hz * 0.55) as usize {
        let fade = 1.0 - y as f32 / (hz * 0.55);
        for x in 0..w {
            let n = rnd(x as i64, y as i64, 7);
            if n < 0.004 * fade {
                let tint = if rnd(x as i64, y as i64, 8) < 0.7 {
                    0xfff3d0
                } else {
                    0xc8b4ff
                };
                let b = 0.5 + rnd(x as i64, y as i64, 9) * 0.5;
                buf[idx(x, y)] = lerp(buf[idx(x, y)], rgb(tint), b);
                if n < 0.00035 * fade && x > 1 && x + 2 < w && y > 1 {
                    for (dx, dy) in [(-1i64, 0i64), (1, 0), (0, -1), (0, 1)] {
                        let (xx, yy) = ((x as i64 + dx) as usize, (y as i64 + dy) as usize);
                        buf[idx(xx, yy)] = lerp(buf[idx(xx, yy)], rgb(tint), 0.45);
                    }
                }
            }
        }
    }

    // The sun, striped across its lower half.
    let top = scy - r;
    let stripes_from = scy - r * 0.45;
    for y in (top.max(0.0) as usize)..hzi {
        let yf = y as f32;
        if yf > stripes_from {
            let rel = (yf - stripes_from) / (hz - stripes_from);
            let period = (r * 0.17).max(4.0);
            if ((yf - stripes_from) / period).fract() < 0.08 + rel * 0.5 {
                continue;
            }
        }
        let t = (yf - top) / (hz - top);
        for x in 0..w {
            let d = ((x as f32 - scx).powi(2) + (yf - scy).powi(2)).sqrt();
            if d <= r {
                let mut c = grad(SUN, t);
                // A brighter core.
                c = lerp(c, rgb(0xfffbe0), (1.0 - d / r).powi(3) * 0.35);
                buf[idx(x, y)] = c;
            }
        }
    }

    // Clouds: long streaks, lit pink and orange from below.
    let density = |x: f32, y: f32| {
        let t = y / hz;
        // Bands where clouds gather.
        let bands = (t * 9.0 + fbm(x * 0.004, 3.0, 70, 2) * 2.0).sin() * 0.5 + 0.5;
        let n = fbm(x * 0.012, y * 0.09, 71, 5);
        (n - 0.52 + bands * 0.14) * (if t < 0.9 { 1.0 } else { (1.0 - t) * 10.0 })
    };
    for y in 2..hzi.saturating_sub(4) {
        for x in 0..w {
            let (xf, yf) = (x as f32, y as f32);
            let d = density(xf, yf);
            if d <= 0.0 {
                continue;
            }
            let below = density(xf, yf + 2.0);
            let above = density(xf, yf - 2.0);
            let t = yf / hz;
            let near_sun = 1.0 - ((xf - scx).abs() / (wf * 0.5)).min(1.0);
            let lit = grad(
                &[(0.0, 0xd6578f), (0.6, 0xff8a8a), (1.0, 0xffb870)],
                t + near_sun * 0.2,
            );
            let body = grad(&[(0.0, 0x3a1857), (0.5, 0x6a2673), (1.0, 0xa23a7c)], t);
            let mut c = body;
            if below < d * 0.6 {
                c = lerp(body, lit, 0.85); // underside catching the sun
            } else if above < d * 0.5 {
                c = lerp(body, rgb(0x2a1145), 0.4); // shaded top
            }
            let a = (d * 9.0).clamp(0.0, 0.95);
            buf[idx(x, y)] = lerp(buf[idx(x, y)], c, a);
        }
    }
    // A few birds near the sun.
    for (bx, by) in [(0.38, 0.33), (0.41, 0.3), (0.44, 0.35), (0.62, 0.27)] {
        let (x, y) = ((wf * bx) as usize, (hz * by) as usize);
        for (dx, dy) in [(-2i64, -1i64), (-1, 0), (0, 0), (1, 0), (2, -1)] {
            let (xx, yy) = ((x as i64 + dx) as usize, (y as i64 + dy) as usize);
            if xx < w && yy < h {
                buf[idx(xx, yy)] = rgb(0x1c0b30);
            }
        }
    }

    // Lighting for rock seen as a height field: shade from the slope
    // towards the sun.
    let shade_rock = |x: f32, y: f32, seed: u32, sx: f32, sy: f32, light: (f32, f32)| {
        let hgt = |x: f32, y: f32| ridged(x * sx + y * 0.012, y * sy, seed, 5);
        let gx = hgt(x + 1.0, y) - hgt(x - 1.0, y);
        let gy = hgt(x, y + 1.0) - hgt(x, y - 1.0);
        (gx * light.0 + gy * light.1) * 6.0
    };

    // Far range: hazy mauve peaks low on the horizon.
    let far = |x: f32| {
        let side = ((x - scx).abs() / (wf * 0.5)).min(1.0);
        hz - hf * (0.03 + 0.2 * side.powf(1.6)) * (0.6 + ridged(x * 0.02, 1.0, 81, 4) * 0.7)
    };
    for x in 0..w {
        let xf = x as f32;
        let top = far(xf);
        for y in (top.max(0.0) as usize)..hzi {
            let yf = y as f32;
            let l = shade_rock(xf, yf, 82, 0.05, 0.05, (0.7, -0.4));
            let base = lerp(rgb(0x6a3c8c), rgb(0x8e4c96), 0.5 + l);
            let mist = ((yf - top).max(0.0) / (hz - top).max(1.0)).powf(0.7);
            buf[idx(x, y)] = lerp(base, rgb(0xd86a92), mist * 0.55);
        }
    }

    // Middle ranges: blue-teal, in front of the far peaks.
    let mid_left = |x: f32| {
        let u = (x / (wf * 0.46)).clamp(0.0, 1.4);
        hf * 0.3 + hf * 0.32 * u.powf(1.8) - ridged(x * 0.03, 2.0, 91, 4) * hf * 0.08
    };
    let mid_right = |x: f32| {
        let u = ((wf - x) / (wf * 0.42)).clamp(0.0, 1.4);
        hf * 0.34 + hf * 0.3 * u.powf(1.8) - ridged(x * 0.03, 5.0, 92, 4) * hf * 0.08
    };
    for x in 0..w {
        let xf = x as f32;
        let top = mid_left(xf).min(mid_right(xf));
        let left = mid_left(xf) <= mid_right(xf);
        for y in (top.max(0.0) as usize)..hzi {
            let yf = y as f32;
            let light = if left { (0.8, -0.4) } else { (-0.8, -0.4) };
            let l = shade_rock(xf, yf, 93, 0.04, 0.03, light);
            let depth = (yf - top).max(0.0) / (hz - top).max(1.0);
            let base = grad(
                &[(0.0, 0x1d2e5c), (0.5, 0x2f5c84), (1.0, 0x5aa4ae)],
                0.45 + l - depth * 0.25,
            );
            let mut c = if yf - top < 1.0 {
                lerp(base, rgb(0xff8fb8), 0.6)
            } else {
                base
            };
            c = lerp(c, rgb(0xc8628e), depth.powf(1.5) * 0.45); // mist at the foot
            buf[idx(x, y)] = c;
        }
    }

    // The sea.
    for y in hzi..h {
        let t = (y as f32 - hz) / (hf - hz).max(1.0);
        for x in 0..w {
            let xf = x as f32;
            let mut c = grad(
                &[
                    (0.0, 0x4a2068),
                    (0.08, 0x2a1452),
                    (0.4, 0x170b38),
                    (1.0, 0x070418),
                ],
                t,
            );
            // Perspective waves: thin near the horizon, longer below.
            let freq = 0.5 / (0.25 + t * 3.0);
            let wv = vnoise(xf * freq * 0.25, y as f32 * 0.9, 101);
            if wv > 0.72 {
                c = lerp(c, rgb(0x5a3a8c), (wv - 0.72) * 2.5);
            } else if wv < 0.25 {
                c = lerp(c, rgb(0x04020e), 0.35);
            }
            // The sun's reflection: a glowing column breaking into streaks.
            let dx = (xf - scx).abs();
            let hw = r * (0.55 + t * 1.15);
            if dx < hw * 1.6 {
                c = lerp(c, rgb(0xb03a7e), (1.0 - dx / (hw * 1.6)).powi(2) * 0.35);
            }
            if dx < hw {
                let cell = (xf / (1.5 + t * 4.0)) as i64;
                let p = 0.8 - dx / hw * 0.65 - t * 0.12;
                if (y - hzi).is_multiple_of(2) && rnd(cell, y as i64, 11) < p {
                    c = lerp(
                        grad(SUN, 0.2 + t * 0.7 + dx / hw * 0.25),
                        rgb(0xffffff),
                        0.05,
                    );
                }
            } else if rnd(xf as i64 / 2, y as i64, 12) < 0.006 && (y - hzi) % 2 == 1 {
                c = rgb(if rnd(x as i64, y as i64, 13) < 0.5 {
                    0x46d8c8
                } else {
                    0xd25a98
                });
            }
            buf[idx(x, y)] = c;
        }
    }
    // The horizon line, glowing.
    for x in 0..w {
        let near = 1.0 - ((x as f32 - scx).abs() / (wf * 0.5)).min(1.0);
        buf[idx(x, hzi)] = lerp(buf[idx(x, hzi)], rgb(0xffa0c0), 0.4 + near * 0.5);
    }

    // Front mountains: rich teal rock with big lit and shadowed faces cut by
    // gullies, a rim of light along the ridges, and warm glints.
    let front_left = |x: f32| {
        let u = (x / (wf * 0.4)).clamp(0.0, 1.4);
        hf * 0.2 + hf * 0.88 * u.powf(1.35)
            - faceted(x * 0.012, 7.0, 121, 3) * hf * 0.3 * (1.15 - u).max(0.0)
            - faceted(x * 0.07, 7.0, 123, 2) * hf * 0.03
    };
    let front_right = |x: f32| {
        let u = ((wf - 1.0 - x) / (wf * 0.34)).clamp(0.0, 1.4);
        hf * 0.28 + hf * 0.82 * u.powf(1.3)
            - faceted(x * 0.012, 9.0, 122, 3) * hf * 0.28 * (1.15 - u).max(0.0)
            - faceted(x * 0.07, 9.0, 124, 2) * hf * 0.03
    };
    for (ridge, sun_right, seed) in [
        (&front_left as &dyn Fn(f32) -> f32, true, 131u32),
        (&front_right as &dyn Fn(f32) -> f32, false, 132u32),
    ] {
        let lean = if sun_right { 1.0 } else { -1.0 };
        // Light from the sun's side and from above.
        let (lx, ly) = (0.8 * lean, -0.55);
        // The rock as a height field: broad buttresses running down the
        // slope, with finer gullies on top.
        let height = |x: f32, y: f32| {
            let xs = x - lean * y * 0.55;
            faceted(xs * 0.02, y * 0.013, seed, 3) * 0.75
                + faceted(xs * 0.06, y * 0.035, seed + 40, 2) * 0.25
        };
        for x in 0..w {
            let xf = x as f32;
            let top = ridge(xf);
            if top >= hf {
                continue;
            }
            let slope = ridge(xf + 2.0) - ridge(xf - 2.0);
            let facing = if sun_right { slope } else { -slope };
            for y in (top.max(0.0) as usize)..h {
                let yf = y as f32;
                let depth = (yf - top).max(0.0);
                let gx = height(xf + 1.5, yf) - height(xf - 1.5, yf);
                let gy = height(xf, yf + 1.5) - height(xf, yf - 1.5);
                let l = (gx * lx + gy * ly) * 5.5;
                let mut v = 0.52 + l + (facing * 0.03).clamp(-0.12, 0.12);
                v -= (depth / (hf * 0.6)).min(1.0) * 0.32; // darker lower down
                let gully = faceted((xf - lean * yf * 0.55) * 0.06, yf * 0.035, seed + 40, 2);
                if gully > 0.9 {
                    v -= 0.12; // deep cracks
                }
                let mut c = grad(ROCK, v);
                let mut lv = 11.0;
                if depth < 1.5 {
                    c = if facing > -0.3 {
                        rgb(0xd8fff0)
                    } else {
                        rgb(0xff94c0)
                    };
                    lv = 22.0;
                } else if depth < 4.0 && facing > 0.0 {
                    c = lerp(c, rgb(0x9af0d4), 0.35);
                }
                // Glints of warm light on sunlit faces.
                if v > 0.6 && rnd(x as i64 / 2, y as i64, seed + 5) < 0.01 {
                    c = rgb(if rnd(x as i64, y as i64, seed + 6) < 0.6 {
                        0xffd27a
                    } else {
                        0xff9ec4
                    });
                    lv = 22.0;
                }
                buf[idx(x, y)] = c;
                levels[idx(x, y)] = lv;
            }
        }
    }

    let mut img = ColorImage::filled([w, h], Color32::BLACK);
    for y in 0..h {
        for x in 0..w {
            img.pixels[idx(x, y)] = post(buf[idx(x, y)], x, y, levels[idx(x, y)]);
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
