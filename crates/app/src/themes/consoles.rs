//! The hardware themes' surfaces: case plastic, screens set into bezels, and
//! each machine's controls drawn at the bottom of the sidebar.

use super::{c, ca, mix, tile, vgrad, vignette, Area, Fx, Textures, Theme};
use egui::epaint::Mesh;
use egui::{Align2, Color32, CornerRadius, FontId, Painter, Pos2, Rect, Shape, Stroke, Ui, Vec2};

/// Height of the top of the sidebar, behind the app's name.
const CAP: f32 = 54.0;

pub(super) const DMG_CASE: Color32 = c(0xc6c4bc);
pub(super) const DMG_INK: Color32 = c(0x2b2f75);
const DMG_BEZEL: Color32 = c(0x56576b);
const DMG_MAGENTA: Color32 = c(0x9a2257);

pub(super) const BREAD: Color32 = c(0xa69b84);
pub(super) const KEY: Color32 = c(0x3f3329);
pub(super) const C64_INK: Color32 = c(0x2e261f);
const FKEY: Color32 = c(0xcdbf9f);
const C64_BORDER: Color32 = c(0x6c5eb5);

pub(super) const LAMINATE: Color32 = c(0x131217);
const T_MOLDING: Color32 = c(0xd81b78);

pub(super) const VB_RED: Color32 = c(0xb3121c);
pub(super) const VB_BODY: Color32 = c(0x19191c);

pub(super) const FC_MAROON: Color32 = c(0x7c1a22);
pub(super) const FC_GOLD: Color32 = c(0xc8a148);
pub(super) const FC_INK: Color32 = c(0x5a0f16);
const FC_CREAM: Color32 = c(0xeee5d1);

pub(super) const GC_SIDE: Color32 = c(0x2c2770);

pub(super) fn is_console(fx: Fx) -> bool {
    matches!(
        fx,
        Fx::Dmg | Fx::Breadbin | Fx::Cabinet | Fx::Visor | Fx::FamicomCase | Fx::Cube
    )
}

/// Width of the decoration (bezel, screen border) painted round the page.
pub(super) fn main_inset(fx: Fx) -> f32 {
    match fx {
        Fx::Dmg => 22.0,
        Fx::Breadbin => 20.0,
        Fx::Cabinet => 18.0,
        _ => 0.0,
    }
}

/// Width of the trim down the sidebar's right edge.
pub(super) fn side_trim(fx: Fx) -> f32 {
    match fx {
        Fx::Cabinet => 8.0,
        _ => 0.0,
    }
}

// ------------------------------------------------------------------ helpers

fn white(a: u8) -> Color32 {
    Color32::from_white_alpha(a)
}

fn black(a: u8) -> Color32 {
    Color32::from_black_alpha(a)
}

/// Moulded plastic, lit from above, worn by the shared texture.
fn plastic(p: &Painter, r: Rect, base: Color32, wear: f32, tx: &Textures) {
    vgrad(
        p,
        r,
        mix(base, Color32::WHITE, 0.07),
        mix(base, Color32::BLACK, 0.12),
    );
    tile(
        p,
        tx.worn.as_ref().unwrap(),
        r,
        Color32::WHITE.gamma_multiply(wear),
    );
}

fn hgrad(p: &Painter, r: Rect, left: Color32, right: Color32) {
    let mut m = Mesh::default();
    m.colored_vertex(r.left_top(), left);
    m.colored_vertex(r.right_top(), right);
    m.colored_vertex(r.left_bottom(), left);
    m.colored_vertex(r.right_bottom(), right);
    m.add_triangle(0, 1, 2);
    m.add_triangle(1, 3, 2);
    p.add(Shape::mesh(m));
}

/// The line where two parts of a case meet: a dark gap with a lit edge below.
fn seam(p: &Painter, r: Rect, y: f32) {
    p.hline(r.x_range(), y + 0.5, Stroke::new(1.5, black(110)));
    p.hline(r.x_range(), y + 2.0, Stroke::new(1.0, white(50)));
}

/// A stadium shape between two points.
fn capsule(p: &Painter, a: Pos2, b: Pos2, r: f32, col: Color32) {
    p.line_segment([a, b], Stroke::new(r * 2.0, col));
    p.circle_filled(a, r, col);
    p.circle_filled(b, r, col);
}

/// A round button standing out of the case.
fn round_button(p: &Painter, at: Pos2, r: f32, col: Color32) {
    p.circle_filled(at + Vec2::new(0.0, r * 0.18), r, black(110));
    p.circle_filled(at, r, col);
    p.circle_filled(
        at + Vec2::new(0.0, r * 0.12),
        r * 0.8,
        mix(col, Color32::BLACK, 0.1),
    );
    p.circle_filled(at - Vec2::new(r * 0.32, r * 0.38), r * 0.3, white(70));
}

/// A plus-shaped direction pad.
fn dpad(p: &Painter, at: Pos2, len: f32, w: f32, col: Color32) {
    for size in [Vec2::new(len, w), Vec2::new(w, len)] {
        p.rect_filled(
            Rect::from_center_size(at + Vec2::new(0.0, w * 0.2), size),
            2,
            black(120),
        );
    }
    for size in [Vec2::new(len, w), Vec2::new(w, len)] {
        p.rect_filled(Rect::from_center_size(at, size), 2, col);
    }
    let lit = mix(col, Color32::WHITE, 0.14);
    p.hline(
        (at.x - len / 2.0 + 1.0)..=(at.x + len / 2.0 - 1.0),
        at.y - w / 2.0 + 0.5,
        Stroke::new(1.0, lit),
    );
    p.circle_filled(at, w * 0.22, mix(col, Color32::BLACK, 0.3));
}

fn label(p: &Painter, at: Pos2, text: &str, size: f32, col: Color32) {
    p.text(
        at,
        Align2::CENTER_CENTER,
        text,
        FontId::monospace(size),
        col,
    );
}

/// Fit art designed `h` points tall and 154 wide to the bottom of `area`;
/// returns a function from design coordinates to screen, and the scale.
fn fit(area: Rect, h: f32) -> (impl Fn(f32, f32) -> Pos2, f32) {
    let u = (area.width() / 154.0)
        .min(1.2)
        .min((area.height() - 4.0) / h);
    let x0 = area.center().x - 77.0 * u;
    let y0 = area.bottom() - h * u;
    (move |x: f32, y: f32| Pos2::new(x0 + x * u, y0 + y * u), u)
}

// ------------------------------------------------------------------ panels

/// Paint one of the main panels for a hardware theme.
pub(super) fn paint(ui: &Ui, area: Area, tex: &mut Textures, t: &Theme) {
    let rect = ui.clip_rect();
    let p = ui.painter();
    let tx = &*tex.get(ui.ctx());
    match t.fx {
        Fx::Dmg => dmg(p, rect, area, tx),
        Fx::Breadbin => breadbin(p, rect, area, tx, t),
        Fx::Cabinet => cabinet(p, rect, area, tx, t),
        Fx::Visor => visor(p, rect, area, tx),
        Fx::FamicomCase => famicom(p, rect, area, tx),
        Fx::Cube => cube(p, rect, area, tx, t),
        _ => {}
    }
}

/// Game Boy: grey case all round, the screen sunk into its dark bezel.
fn dmg(p: &Painter, rect: Rect, area: Area, tx: &Textures) {
    match area {
        Area::Side => plastic(p, rect, DMG_CASE, 0.5, tx),
        Area::Bar => {
            plastic(p, rect, mix(DMG_CASE, Color32::BLACK, 0.06), 0.5, tx);
            seam(p, rect, rect.top());
        }
        Area::Main => {
            plastic(p, rect, DMG_CASE, 0.5, tx);
            let bez = rect.shrink(6.0);
            let round = CornerRadius {
                nw: 8,
                ne: 8,
                sw: 8,
                se: 36,
            };
            p.rect_filled(bez.translate(Vec2::new(0.0, 1.0)), round, white(90));
            p.rect_filled(bez, round, DMG_BEZEL);
            p.rect_filled(
                bez.with_max_y(bez.top() + 30.0).shrink(1.0),
                CornerRadius {
                    nw: 7,
                    ne: 7,
                    sw: 0,
                    se: 0,
                },
                white(8),
            );
            // The two pinstripes along the top of the bezel.
            let span = (bez.left() + 12.0)..=(bez.right() - 12.0);
            p.hline(span.clone(), bez.top() + 6.0, Stroke::new(1.5, c(0x8c2a64)));
            p.hline(span, bez.top() + 9.5, Stroke::new(1.5, c(0x2e3487)));
            let screen = bez.shrink(16.0);
            // The battery light, on the bezel beside the screen.
            let led = Pos2::new(bez.left() + 8.0, screen.top() + 44.0);
            p.circle_filled(led, 6.5, ca(0xff2020, 36));
            p.circle_filled(led, 2.8, c(0xff3030));
            p.circle_filled(led - Vec2::splat(0.8), 1.0, c(0xffb4a8));
            // The screen itself: green, with its grid of dots, recessed.
            p.rect_filled(screen.expand(2.0), 3, black(150));
            vgrad(p, screen, c(0xa2c117), c(0x8aa90e));
            tile(p, tx.dots.as_ref().unwrap(), screen, Color32::WHITE);
            p.hline(
                screen.x_range(),
                screen.top() + 1.0,
                Stroke::new(2.5, black(50)),
            );
            p.vline(
                screen.left() + 1.0,
                screen.y_range(),
                Stroke::new(2.5, black(40)),
            );
        }
    }
}

/// Commodore 64: the breadbin case, and its blue screen on a TV.
fn breadbin(p: &Painter, rect: Rect, area: Area, tx: &Textures, t: &Theme) {
    match area {
        Area::Side => {
            plastic(p, rect, BREAD, 0.85, tx);
            // The raised rear of the case, behind the name, with its vents.
            let cap = rect.with_max_y(rect.top() + CAP);
            plastic(p, cap, mix(BREAD, Color32::WHITE, 0.05), 0.85, tx);
            for k in 0..9 {
                let x = cap.right() - 14.0 - k as f32 * 5.0;
                p.line_segment(
                    [
                        Pos2::new(x, cap.top() + 6.0),
                        Pos2::new(x - 4.0, cap.top() + 14.0),
                    ],
                    Stroke::new(2.0, black(70)),
                );
            }
            seam(p, rect, cap.bottom());
        }
        Area::Bar => {
            plastic(p, rect, mix(BREAD, Color32::BLACK, 0.12), 0.85, tx);
            seam(p, rect, rect.top());
        }
        Area::Main => {
            // The screen's light blue border round the dark blue text area,
            // on a picture tube with darker, curved corners.
            p.rect_filled(rect, 0, C64_BORDER);
            p.rect_filled(rect.shrink(main_inset(Fx::Breadbin)), 0, t.p.bg);
            tile(p, tx.raster.as_ref().unwrap(), rect, Color32::WHITE);
            vignette(p, rect, 120);
            let glare = Rect::from_min_size(rect.min, rect.size() * Vec2::new(0.5, 0.4));
            let mut m = Mesh::default();
            m.colored_vertex(glare.left_top(), white(12));
            m.colored_vertex(glare.right_top(), Color32::TRANSPARENT);
            m.colored_vertex(glare.left_bottom(), Color32::TRANSPARENT);
            m.add_triangle(0, 1, 2);
            p.add(Shape::mesh(m));
        }
    }
}

/// Arcade cabinet: black laminate with T-molding, a backlit marquee, and
/// the monitor behind black glass.
fn cabinet(p: &Painter, rect: Rect, area: Area, tx: &Textures, t: &Theme) {
    match area {
        Area::Side => {
            plastic(p, rect, LAMINATE, 0.4, tx);
            let trim = side_trim(Fx::Cabinet);
            let tm = Rect::from_min_max(Pos2::new(rect.right() - trim, rect.top()), rect.max);
            let mid = tm.center().x;
            hgrad(
                p,
                tm.with_max_x(mid),
                mix(T_MOLDING, Color32::BLACK, 0.45),
                mix(T_MOLDING, Color32::WHITE, 0.3),
            );
            hgrad(
                p,
                tm.with_min_x(mid),
                mix(T_MOLDING, Color32::WHITE, 0.3),
                mix(T_MOLDING, Color32::BLACK, 0.45),
            );
            p.vline(
                tm.left() - 0.5,
                rect.y_range(),
                Stroke::new(1.0, black(200)),
            );
            // The marquee, lit from behind.
            let m = Rect::from_min_max(rect.min, Pos2::new(tm.left() - 1.0, rect.top() + CAP));
            vgrad(p, m, c(0x24104e), c(0x0c0620));
            p.rect_filled(m.shrink2(Vec2::new(6.0, 4.0)), 20, ca(0x8a3cff, 26));
            p.rect_filled(m.shrink2(Vec2::new(22.0, 12.0)), 20, ca(0xff2e88, 22));
            for k in 0..4 {
                let y = m.bottom() - 5.0 - k as f32 * 5.0;
                let a = 150 - k as u8 * 30;
                p.hline(
                    m.x_range(),
                    y,
                    Stroke::new(3.0 - k as f32 * 0.6, ca(0xff7a2e, a)),
                );
            }
            p.hline(m.x_range(), m.top() + 1.0, Stroke::new(2.0, white(40)));
            // The metal strip holding it in.
            p.hline(m.x_range(), m.bottom() + 1.5, Stroke::new(3.0, c(0x8d8d99)));
            p.hline(m.x_range(), m.bottom() + 0.5, Stroke::new(1.0, white(140)));
            p.hline(m.x_range(), m.bottom() + 3.5, Stroke::new(1.0, black(160)));
        }
        Area::Bar => {
            vgrad(p, rect, c(0x22212a), c(0x0b0b0e));
            tile(
                p,
                tx.brushed.as_ref().unwrap(),
                rect,
                Color32::WHITE.gamma_multiply(0.7),
            );
            p.hline(
                rect.x_range(),
                rect.top() + 1.0,
                Stroke::new(2.5, T_MOLDING),
            );
            p.hline(
                rect.x_range(),
                rect.top() + 0.5,
                Stroke::new(1.0, white(70)),
            );
        }
        Area::Main => {
            vgrad(p, rect, c(0x17161d), c(0x050508));
            let glare = Rect::from_min_size(rect.min, rect.size() * Vec2::new(0.6, 0.5));
            let mut m = Mesh::default();
            m.colored_vertex(glare.left_top(), white(14));
            m.colored_vertex(glare.right_top(), Color32::TRANSPARENT);
            m.colored_vertex(glare.left_bottom(), Color32::TRANSPARENT);
            m.add_triangle(0, 1, 2);
            p.add(Shape::mesh(m));
            let scr = rect.shrink(main_inset(Fx::Cabinet));
            // Bezel art printed on the glass round the tube.
            p.rect_stroke(
                scr.expand(9.0),
                12,
                Stroke::new(1.0, ca(0x29e7ff, 90)),
                egui::StrokeKind::Middle,
            );
            p.rect_stroke(
                scr.expand(6.0),
                10,
                Stroke::new(1.5, ca(0xff2e88, 150)),
                egui::StrokeKind::Middle,
            );
            p.rect_filled(scr, 16, t.p.bg);
            p.rect_filled(
                Rect::from_center_size(scr.center(), scr.size() * 0.75),
                255,
                ca(0x3a2a8a, 12),
            );
            vignette(p, scr, 150);
            p.rect_stroke(
                scr,
                16,
                Stroke::new(3.0, black(170)),
                egui::StrokeKind::Inside,
            );
        }
    }
}

/// Virtual Boy: red and black plastic, and the view through the visor.
fn visor(p: &Painter, rect: Rect, area: Area, tx: &Textures) {
    match area {
        Area::Side => {
            plastic(p, rect, VB_BODY, 0.35, tx);
            let cap = rect.with_max_y(rect.top() + CAP);
            plastic(p, cap, VB_RED, 0.35, tx);
            p.hline(cap.x_range(), cap.top() + 1.0, Stroke::new(1.0, white(60)));
            // The rubber eyeshade under the red shell.
            let shade = Rect::from_min_max(
                Pos2::new(rect.left(), cap.bottom()),
                Pos2::new(rect.right(), cap.bottom() + 10.0),
            );
            vgrad(p, shade, c(0x0d0d0e), c(0x050505));
            tile(p, tx.ribs.as_ref().unwrap(), shade, Color32::WHITE);
            p.hline(
                shade.x_range(),
                shade.bottom() + 0.5,
                Stroke::new(1.0, white(18)),
            );
        }
        Area::Bar => {
            plastic(p, rect, VB_RED, 0.35, tx);
            seam(p, rect, rect.top());
        }
        Area::Main => {
            p.rect_filled(rect, 0, Color32::BLACK);
            // The wireframe floor from the start-up demo, fading into the
            // distance.
            let hz = rect.bottom() - rect.height() * 0.36;
            let vp = Pos2::new(rect.center().x, hz);
            for i in -12..=12 {
                let x = rect.center().x + i as f32 * rect.width() * 0.09;
                p.line_segment(
                    [vp, Pos2::new(x, rect.bottom())],
                    Stroke::new(1.0, ca(0xff1a1a, 22)),
                );
            }
            for k in 1..=9 {
                let f = (k as f32 / 9.0).powi(2);
                let y = hz + (rect.bottom() - hz) * f;
                p.hline(
                    rect.x_range(),
                    y,
                    Stroke::new(1.0, ca(0xff1a1a, (10.0 + 22.0 * f) as u8)),
                );
            }
            // Fade the far end of the floor into the dark.
            vgrad(
                p,
                Rect::from_min_max(
                    Pos2::new(rect.left(), hz - 1.0),
                    Pos2::new(rect.right(), hz + 60.0),
                ),
                Color32::BLACK,
                Color32::TRANSPARENT,
            );
            p.rect_filled(
                Rect::from_center_size(rect.center(), rect.size() * 0.7),
                255,
                ca(0xff0000, 10),
            );
            // The eyepiece's dark edges.
            vignette(p, rect, 220);
        }
    }
}

/// Famicom: cream case, maroon trim, and the gold label plate.
fn famicom(p: &Painter, rect: Rect, area: Area, tx: &Textures) {
    match area {
        Area::Side => {
            plastic(p, rect, FC_MAROON, 0.5, tx);
            let cap = rect.with_max_y(rect.top() + CAP);
            vgrad(p, cap, c(0xe8cb78), c(0xa9822f));
            tile(p, tx.brushed.as_ref().unwrap(), cap, Color32::WHITE);
            for y in [cap.top() + 4.0, cap.bottom() - 5.0] {
                p.hline(cap.x_range(), y, Stroke::new(1.5, FC_MAROON));
            }
            seam(p, rect, cap.bottom());
        }
        Area::Bar => {
            plastic(p, rect, FC_MAROON, 0.5, tx);
            p.hline(rect.x_range(), rect.top() + 1.0, Stroke::new(2.0, FC_GOLD));
        }
        Area::Main => tv_set(
            p,
            rect,
            &Tv {
                bezel: FC_CREAM,
                screen: FC_CREAM_SCREEN,
                dark: false,
            },
            tx,
        ),
    }
}

/// The Famicom's screen: the cream page, a little brighter on the glass.
const FC_CREAM_SCREEN: Color32 = c(0xf1e9d6);

// ------------------------------------------------------------- the TV set

/// The TV's front panel round the glass.
const TV_BEZEL: f32 = 26.0;

/// How a TV set looks.
pub(super) struct Tv {
    /// The plastic front panel round the tube.
    pub bezel: Color32,
    /// The picture.
    pub screen: Color32,
    /// A dark picture (light text), so the tube's effects can be stronger.
    pub dark: bool,
}

/// Room round the page so it sits on the glass.
pub(super) fn tv_margin() -> egui::Margin {
    egui::Margin::same((TV_BEZEL + 12.0) as i8)
}

/// A glow fading out from `centre` to nothing at the edge of the ellipse.
fn soft_ellipse(p: &Painter, centre: Pos2, radii: Vec2, col: Color32) {
    const N: u32 = 48;
    let mut m = Mesh::default();
    m.colored_vertex(centre, col);
    for i in 0..N {
        let a = i as f32 / N as f32 * std::f32::consts::TAU;
        m.colored_vertex(
            centre + Vec2::new(a.cos() * radii.x, a.sin() * radii.y),
            Color32::TRANSPARENT,
        );
    }
    for i in 0..N {
        m.add_triangle(0, 1 + i, 1 + (i + 1) % N);
    }
    p.add(Shape::mesh(m));
}

/// The front of an old CRT television filling `rect`: a moulded plastic
/// panel round the rounded picture tube.
pub(super) fn tv_set(p: &Painter, rect: Rect, tv: &Tv, tx: &Textures) {
    let front = rect;
    plastic(p, front, tv.bezel, 0.4, tx);
    p.hline(
        front.x_range(),
        front.top() + 0.5,
        Stroke::new(1.0, white(80)),
    );
    let scr = Rect::from_min_max(
        front.min + Vec2::splat(TV_BEZEL),
        front.max - Vec2::splat(TV_BEZEL),
    );
    // How far the sides bow out, as on a real picture tube.
    let bow = Vec2::new(
        (scr.height() * 0.016).clamp(4.0, 11.0),
        (scr.width() * 0.011).clamp(4.0, 11.0),
    );
    let shape = |d: f32| tube_outline(scr.expand(d), TUBE_R + d, bow);
    // The panel slopes in towards the tube.
    let slope = shape(11.0);
    p.add(Shape::convex_polygon(
        slope.clone(),
        mix(tv.bezel, Color32::BLACK, 0.18),
        Stroke::NONE,
    ));
    p.add(Shape::closed_line(slope, Stroke::new(1.0, black(70))));
    p.add(Shape::convex_polygon(
        shape(7.0),
        mix(tv.bezel, Color32::BLACK, 0.38),
        Stroke::NONE,
    ));
    p.add(Shape::convex_polygon(shape(4.0), c(0x0c0c0e), Stroke::NONE));
    // The glass, brighter where it bulges towards you.
    let glass = shape(0.0);
    p.add(Shape::convex_polygon(
        glass.clone(),
        tv.screen,
        Stroke::NONE,
    ));
    let glow = if tv.dark { ca(0x8fa0c8, 10) } else { white(60) };
    soft_ellipse(p, scr.center(), scr.size() * Vec2::new(0.45, 0.42), glow);
    scanlines(p, &glass, black(if tv.dark { 52 } else { 18 }));
    // Darker towards the edges and corners, where the glass curves away.
    let mut m = Mesh::default();
    let centre = scr.center();
    let edge = black(if tv.dark { 150 } else { 60 });
    for &pt in &glass {
        m.colored_vertex(pt, edge);
        let inner = centre + (pt - centre) * Vec2::new(0.62, 0.55);
        m.colored_vertex(inner, Color32::TRANSPARENT);
    }
    let n = glass.len() as u32;
    for i in 0..n {
        let (o0, i0, o1, i1) = (2 * i, 2 * i + 1, 2 * ((i + 1) % n), 2 * ((i + 1) % n) + 1);
        m.add_triangle(o0, o1, i0);
        m.add_triangle(o1, i1, i0);
    }
    p.add(Shape::mesh(m));
    // The room's light on the curved glass.
    soft_ellipse(
        p,
        scr.min + scr.size() * Vec2::new(0.22, 0.1),
        scr.size() * Vec2::new(0.22, 0.08),
        white(if tv.dark { 14 } else { 40 }),
    );
    // The tube's dark rim, just inside the edge.
    p.add(Shape::closed_line(
        shape(-2.0),
        Stroke::new(4.0, black(if tv.dark { 200 } else { 130 })),
    ));
}

/// Corner radius of the picture tube.
const TUBE_R: f32 = 28.0;

/// The outline of a picture tube: a rounded rectangle whose sides bow
/// outwards by `bow` (x for the left and right sides, y for the top and
/// bottom) at their middles, easing to nothing at the corners. Clockwise
/// from the top-left corner.
fn tube_outline(r: Rect, radius: f32, bow: Vec2) -> Vec<Pos2> {
    use std::f32::consts::{FRAC_PI_2, PI};
    let rad = radius.min(r.width() / 2.0).min(r.height() / 2.0).max(0.0);
    let c = r.center();
    let half = r.size() / 2.0;
    let mut pts = Vec::with_capacity(4 * (10 + 24));
    let corners = [
        (Pos2::new(r.left() + rad, r.top() + rad), PI),
        (Pos2::new(r.right() - rad, r.top() + rad), PI + FRAC_PI_2),
        (Pos2::new(r.right() - rad, r.bottom() - rad), 0.0),
        (Pos2::new(r.left() + rad, r.bottom() - rad), FRAC_PI_2),
    ];
    for (k, &(cc, start)) in corners.iter().enumerate() {
        // The corner's arc.
        for i in 0..=10 {
            let a = start + FRAC_PI_2 * i as f32 / 10.0;
            pts.push(cc + Vec2::new(a.cos(), a.sin()) * rad);
        }
        // The straight side to the next corner (bowed below).
        let (next, _) = corners[(k + 1) % 4];
        let from = *pts.last().unwrap();
        let to = next
            + match k {
                0 => Vec2::new(0.0, -rad),
                1 => Vec2::new(rad, 0.0),
                2 => Vec2::new(0.0, rad),
                _ => Vec2::new(-rad, 0.0),
            };
        for i in 1..24 {
            pts.push(from + (to - from) * (i as f32 / 24.0));
        }
    }
    // Push each point out along its side's direction, most in the middle.
    for pt in &mut pts {
        let u = (*pt - c) / half;
        let ux = u.x.clamp(-1.0, 1.0);
        let uy = u.y.clamp(-1.0, 1.0);
        pt.x += ux.signum() * bow.x * (1.0 - uy * uy) * ux.abs().powi(4);
        pt.y += uy.signum() * bow.y * (1.0 - ux * ux) * uy.abs().powi(4);
    }
    pts
}

/// Faint horizontal raster lines inside a convex outline.
fn scanlines(p: &Painter, outline: &[Pos2], col: Color32) {
    let (top, bottom) = outline
        .iter()
        .fold((f32::MAX, f32::MIN), |(t, b), q| (t.min(q.y), b.max(q.y)));
    let mut m = Mesh::default();
    let mut y = top.ceil() + 2.0;
    while y < bottom {
        // Where this line crosses the outline.
        let (mut l, mut r) = (f32::MAX, f32::MIN);
        for i in 0..outline.len() {
            let (a, b) = (outline[i], outline[(i + 1) % outline.len()]);
            if (a.y <= y && b.y > y) || (b.y <= y && a.y > y) {
                let x = a.x + (y - a.y) / (b.y - a.y) * (b.x - a.x);
                l = l.min(x);
                r = r.max(x);
            }
        }
        if l < r {
            let base = m.vertices.len() as u32;
            m.colored_vertex(Pos2::new(l, y), col);
            m.colored_vertex(Pos2::new(r, y), col);
            m.colored_vertex(Pos2::new(l, y + 1.0), col);
            m.colored_vertex(Pos2::new(r, y + 1.0), col);
            m.add_triangle(base, base + 1, base + 2);
            m.add_triangle(base + 1, base + 3, base + 2);
        }
        y += 3.0;
    }
    p.add(Shape::mesh(m));
}

/// GameCube: indigo plastic, and the dark band of controller ports.
fn cube(p: &Painter, rect: Rect, area: Area, tx: &Textures, t: &Theme) {
    match area {
        Area::Side => {
            plastic(p, rect, GC_SIDE, 0.3, tx);
            p.vline(
                rect.right() - 0.5,
                rect.y_range(),
                Stroke::new(1.0, white(30)),
            );
        }
        Area::Bar => {
            vgrad(p, rect, c(0x2c2b35), c(0x15141a));
            tile(
                p,
                tx.worn.as_ref().unwrap(),
                rect,
                Color32::WHITE.gamma_multiply(0.3),
            );
            p.hline(
                rect.x_range(),
                rect.top() + 0.5,
                Stroke::new(1.0, white(40)),
            );
        }
        Area::Main => {
            plastic(p, rect, t.p.bg, 0.25, tx);
            vgrad(
                p,
                rect.with_max_y(rect.top() + rect.height() * 0.3),
                white(10),
                Color32::TRANSPARENT,
            );
            // The raised rim of the disc lid.
            let r = rect.width().min(rect.height()) * 0.42;
            let at = rect.center();
            p.circle_stroke(at + Vec2::new(0.0, 1.5), r, Stroke::new(2.0, black(45)));
            p.circle_stroke(at, r, Stroke::new(1.5, white(14)));
            p.circle_stroke(at, r - 3.0, Stroke::new(1.0, black(25)));
        }
    }
}

// ------------------------------------------------------------------ sidebar hardware

/// Draw the theme's hardware at the bottom of the sidebar. Returns false for
/// themes this module doesn't cover.
pub(super) fn side_art(p: &Painter, area: Rect, fx: Fx) -> bool {
    match fx {
        Fx::Dmg => dmg_art(p, area),
        Fx::Breadbin => c64_art(p, area),
        Fx::Cabinet => arcade_art(p, area),
        Fx::Visor => vb_art(p, area),
        Fx::FamicomCase => famicom_art(p, area),
        Fx::Cube => cube_art(p, area),
        _ => return false,
    }
    true
}

/// D-pad, A and B, Select and Start, and the speaker slots.
fn dmg_art(p: &Painter, area: Rect) {
    let (pt, u) = fit(area, 124.0);
    let dim = mix(DMG_CASE, Color32::BLACK, 0.16);
    // D-pad in its round dimple.
    let dc = pt(34.0, 34.0);
    p.circle_filled(dc + Vec2::new(0.0, 1.0), 27.0 * u, white(70));
    p.circle_filled(dc, 27.0 * u, dim);
    dpad(p, dc, 44.0 * u, 14.0 * u, c(0x232329));
    // A and B in their slanted recess.
    let b = pt(100.0, 50.0);
    let a = pt(132.0, 34.0);
    capsule(
        p,
        b + Vec2::new(0.0, 1.0),
        a + Vec2::new(0.0, 1.0),
        15.0 * u,
        white(70),
    );
    capsule(p, b, a, 15.0 * u, dim);
    for (at, name) in [(b, "B"), (a, "A")] {
        round_button(p, at, 11.0 * u, DMG_MAGENTA);
        label(p, at + Vec2::new(0.0, 22.0 * u), name, 9.0 * u, DMG_INK);
    }
    // Select and Start: rubber pills, slanted.
    let d = Vec2::angled(-0.45) * 9.0 * u;
    for (x, name) in [(46.0, "SELECT"), (78.0, "START")] {
        let at = pt(x, 92.0);
        capsule(p, at - d, at + d, 4.5 * u, dim);
        capsule(p, at - d, at + d, 3.0 * u, c(0x6b6c76));
        p.line_segment(
            [
                at - d - Vec2::new(0.0, 1.5 * u),
                at + d - Vec2::new(0.0, 1.5 * u),
            ],
            Stroke::new(1.0, white(40)),
        );
        label(p, at + Vec2::new(0.0, 12.0 * u), name, 7.0 * u, DMG_INK);
    }
    // The speaker slots in the corner.
    let d = Vec2::angled(-1.05) * 13.0 * u;
    for k in 0..6 {
        let at = pt(104.0 + k as f32 * 7.5, 106.0);
        capsule(
            p,
            at - d + Vec2::new(0.0, 1.0),
            at + d + Vec2::new(0.0, 1.0),
            2.0 * u,
            white(80),
        );
        capsule(p, at - d, at + d, 2.0 * u, c(0x2a2a30));
    }
}

/// A keycap: darker skirt, lighter top, a label on top.
fn keycap(p: &Painter, r: Rect, body: Color32, text: &str, ink: Color32, u: f32) {
    p.rect_filled(r.translate(Vec2::new(0.0, 1.5 * u)), 2, black(130));
    p.rect_filled(r, 2, mix(body, Color32::BLACK, 0.25));
    let top = Rect::from_min_max(
        r.min + Vec2::new(2.5 * u, 1.2 * u),
        r.max - Vec2::new(2.5 * u, 4.0 * u),
    );
    p.rect_filled(top, 2, mix(body, Color32::WHITE, 0.06));
    p.hline(top.x_range(), top.top() + 0.5, Stroke::new(1.0, white(30)));
    label(p, top.center(), text, 7.5 * u, ink);
}

/// Badge, power light, and a corner of the keyboard with the function keys.
fn c64_art(p: &Painter, area: Rect) {
    let (pt, u) = fit(area, 128.0);
    // The metal badge with its rainbow stripes.
    let badge = Rect::from_min_max(pt(4.0, 4.0), pt(58.0, 17.0));
    p.rect_filled(badge.translate(Vec2::new(0.0, 1.0)), 1, black(90));
    vgrad(p, badge, c(0xe2e2e4), c(0x8c8c92));
    for (i, hex) in [0xd8302c, 0xe8862a, 0xe8cf38, 0x3ea24e, 0x3a5ec8]
        .iter()
        .enumerate()
    {
        let x = badge.left() + (4.0 + i as f32 * 4.0) * u;
        p.rect_filled(
            Rect::from_min_max(
                Pos2::new(x, badge.top() + 2.0 * u),
                Pos2::new(x + 3.0 * u, badge.bottom() - 2.0 * u),
            ),
            0,
            c(*hex),
        );
    }
    for k in 0..3 {
        let y = badge.top() + (4.0 + k as f32 * 3.0) * u;
        p.hline(
            (badge.left() + 26.0 * u)..=(badge.right() - 4.0 * u),
            y,
            Stroke::new(1.0, black(70)),
        );
    }
    // The power light.
    label(p, pt(104.0, 11.0), "POWER", 7.0 * u, C64_INK);
    let led = Rect::from_center_size(pt(130.0, 11.0), Vec2::new(9.0, 4.0) * u);
    p.rect_filled(led.expand(4.0 * u), 4, ca(0xff2a10, 34));
    p.rect_filled(led, 1, c(0xff3a1c));
    p.hline(
        led.x_range(),
        led.top() + 0.5,
        Stroke::new(1.0, c(0xffb8a0)),
    );
    // The keyboard, in its cut-out.
    let well = Rect::from_min_max(pt(0.0, 26.0), pt(154.0, 127.0));
    p.rect_filled(well.translate(Vec2::new(0.0, 1.0)), 3, white(60));
    p.rect_filled(well, 3, mix(BREAD, Color32::BLACK, 0.6));
    let rows = [
        ["1", "2", "3", "4", "5"],
        ["Q", "W", "E", "R", "T"],
        ["A", "S", "D", "F", "G"],
        ["Z", "X", "C", "V", "B"],
    ];
    for (r, keys) in rows.iter().enumerate() {
        let y = 30.0 + r as f32 * 24.0;
        let x0 = 4.0 + [0.0, 6.0, 9.0, 13.0][r];
        for (k, text) in keys.iter().enumerate() {
            let x = x0 + k as f32 * 22.0;
            keycap(
                p,
                Rect::from_min_max(pt(x, y), pt(x + 20.0, y + 20.0)),
                KEY,
                text,
                c(0xe8dcc4),
                u,
            );
        }
        keycap(
            p,
            Rect::from_min_max(pt(126.0, y), pt(150.0, y + 20.0)),
            FKEY,
            ["f1", "f3", "f5", "f7"][r],
            C64_INK,
            u,
        );
    }
}

/// The control panel, and the coin door below it.
fn arcade_art(p: &Painter, area: Rect) {
    let (pt, u) = fit(area, 138.0);
    let panel = Rect::from_min_max(pt(0.0, 0.0), pt(154.0, 64.0));
    p.rect_filled(panel.translate(Vec2::new(0.0, 2.0)), 4, black(160));
    vgrad(p, panel, c(0x26232f), c(0x111017));
    p.hline(
        panel.x_range(),
        panel.top() + 0.5,
        Stroke::new(1.0, white(45)),
    );
    p.hline(
        panel.x_range(),
        panel.bottom() - 7.0 * u,
        Stroke::new(2.0, ca(0xff2e88, 150)),
    );
    p.hline(
        panel.x_range(),
        panel.bottom() - 11.0 * u,
        Stroke::new(1.0, ca(0x29e7ff, 120)),
    );
    // Joystick: dust washer, shaft and ball top.
    let j = pt(32.0, 40.0);
    p.circle_filled(j + Vec2::new(0.0, 2.0), 14.0 * u, black(140));
    p.circle_filled(j, 14.0 * u, c(0x0c0c0f));
    p.circle_stroke(j, 14.0 * u, Stroke::new(1.0, white(30)));
    let ball = j + Vec2::new(-4.0, -20.0) * u;
    p.line_segment([j, ball], Stroke::new(4.5 * u, c(0x2c2c33)));
    p.line_segment(
        [j - Vec2::new(1.0, 0.0), ball - Vec2::new(1.0, 0.0)],
        Stroke::new(1.0, white(50)),
    );
    round_button(p, ball, 10.0 * u, c(0xd81e2a));
    // Six buttons in two curved rows.
    let cols = [
        [0xd81e2a, 0xf2c318, 0x1f63d6],
        [0x2fb34e, 0xff2e88, 0xf2c318],
    ];
    for (r, row) in cols.iter().enumerate() {
        for (i, hex) in row.iter().enumerate() {
            let at = pt(
                76.0 + i as f32 * 26.0,
                20.0 + r as f32 * 22.0 - i as f32 * 3.0,
            );
            p.circle_filled(at + Vec2::new(0.0, 2.0), 10.0 * u, black(140));
            p.circle_filled(at, 10.0 * u, c(0x1c1c22));
            p.circle_filled(at, 7.5 * u, c(*hex));
            p.circle_filled(
                at + Vec2::new(0.0, 1.5 * u),
                5.5 * u,
                mix(c(*hex), Color32::BLACK, 0.2),
            );
            p.circle_filled(at - Vec2::new(2.6, 3.2) * u, 1.8 * u, white(150));
        }
    }
    // Coin door: brushed plate, two lit coin slots, coin returns.
    let door = Rect::from_min_max(pt(22.0, 74.0), pt(132.0, 136.0));
    p.rect_filled(door.translate(Vec2::new(0.0, 2.0)), 3, black(160));
    vgrad(p, door, c(0x55555e), c(0x2c2c33));
    p.rect_stroke(
        door,
        3,
        Stroke::new(1.0, white(45)),
        egui::StrokeKind::Inside,
    );
    for (x, y) in [(26.0, 78.0), (128.0, 78.0), (26.0, 132.0), (128.0, 132.0)] {
        p.circle_filled(pt(x, y), 1.6 * u, c(0x9a9aa4));
    }
    for i in 0..2 {
        let cx = 52.0 + i as f32 * 50.0;
        let insert = Rect::from_center_size(pt(cx, 98.0), Vec2::new(24.0, 28.0) * u);
        p.rect_filled(insert.expand(5.0 * u), 6, ca(0xff3b1f, 40));
        p.rect_filled(insert.expand(1.5), 2, c(0x1a1a1f));
        vgrad(p, insert, c(0xffb04a), c(0xff3a12));
        p.rect_filled(
            Rect::from_center_size(
                insert.center() - Vec2::new(0.0, 5.5 * u),
                Vec2::new(3.0, 12.0) * u,
            ),
            1,
            c(0x2a0800),
        );
        label(
            p,
            insert.center() + Vec2::new(0.0, 8.0 * u),
            "25¢",
            7.0 * u,
            c(0x3a0c00),
        );
        let ret = Rect::from_center_size(pt(cx, 124.0), Vec2::new(16.0, 7.0) * u);
        p.rect_filled(ret, 1, c(0x15151a));
        p.hline(
            ret.x_range(),
            ret.bottom() + 0.5,
            Stroke::new(1.0, white(40)),
        );
    }
}

/// The controller, with a D-pad on each side.
fn vb_art(p: &Painter, area: Rect) {
    let (pt, u) = fit(area, 104.0);
    let body = c(0x2c2c30);
    let bridge = Rect::from_min_max(pt(14.0, 14.0), pt(140.0, 58.0));
    let grips = [(pt(32.0, 64.0), 26.0 * u), (pt(122.0, 64.0), 26.0 * u)];
    // Shoulder buttons.
    for (x0, x1) in [(20.0, 46.0), (108.0, 134.0)] {
        p.rect_filled(
            Rect::from_min_max(pt(x0, 9.0), pt(x1, 16.0)),
            3,
            c(0x18181a),
        );
    }
    let off = Vec2::new(0.0, 3.0 * u);
    p.rect_filled(bridge.translate(off), 14, black(120));
    for (at, r) in grips {
        p.circle_filled(at + off, r, black(120));
    }
    p.rect_filled(bridge, 14, body);
    for (at, r) in grips {
        p.circle_filled(at, r, body);
    }
    p.hline(
        (bridge.left() + 12.0)..=(bridge.right() - 12.0),
        bridge.top() + 1.0,
        Stroke::new(1.0, white(45)),
    );
    // The red stripe and the power switch.
    p.rect_filled(
        Rect::from_min_max(pt(44.0, 18.0), pt(110.0, 22.0)),
        1,
        VB_RED,
    );
    let sw = Rect::from_center_size(pt(77.0, 32.0), Vec2::new(16.0, 6.0) * u);
    p.rect_filled(sw, 2, c(0x0e0e10));
    p.rect_filled(
        Rect::from_center_size(
            sw.center() - Vec2::new(4.0 * u, 0.0),
            Vec2::new(6.0, 4.0) * u,
        ),
        1,
        c(0x6a6a72),
    );
    for at in [pt(32.0, 38.0), pt(122.0, 38.0)] {
        p.circle_filled(at, 15.0 * u, mix(body, Color32::BLACK, 0.2));
        dpad(p, at, 22.0 * u, 7.0 * u, c(0x111113));
    }
    for at in [pt(114.0, 66.0), pt(132.0, 60.0)] {
        round_button(p, at, 5.5 * u, c(0x66666e));
    }
    for at in [pt(24.0, 64.0), pt(38.0, 68.0)] {
        round_button(p, at, 3.5 * u, c(0x55555c));
    }
}

/// Controller I: maroon, with its gold faceplate and cord.
fn famicom_art(p: &Painter, area: Rect) {
    let (pt, u) = fit(area, 104.0);
    let cord = vec![
        pt(77.0, 36.0),
        pt(77.0, 20.0),
        pt(68.0, 10.0),
        pt(70.0, 0.0),
    ];
    p.add(Shape::line(cord.clone(), Stroke::new(3.5 * u, c(0x3a0d12))));
    p.add(Shape::line(
        cord.iter().map(|q| *q - Vec2::new(0.8, 0.0)).collect(),
        Stroke::new(1.0, white(40)),
    ));
    let body = Rect::from_min_max(pt(0.0, 34.0), pt(154.0, 102.0));
    p.rect_filled(body.translate(Vec2::new(0.0, 3.0)), 6, black(120));
    p.rect_filled(body, 6, mix(FC_MAROON, Color32::WHITE, 0.06));
    p.hline(
        (body.left() + 6.0)..=(body.right() - 6.0),
        body.top() + 1.0,
        Stroke::new(1.0, white(60)),
    );
    let plate = body.shrink2(Vec2::new(8.0, 8.0) * u);
    vgrad(p, plate, c(0xe6c874), c(0xae8834));
    p.rect_stroke(
        plate,
        2,
        Stroke::new(1.0, black(70)),
        egui::StrokeKind::Inside,
    );
    // A dark band behind the controls, as on the real faceplate.
    let band = Rect::from_min_max(
        Pos2::new(plate.left() + 4.0 * u, plate.top() + 14.0 * u),
        Pos2::new(plate.right() - 4.0 * u, plate.bottom() - 6.0 * u),
    );
    p.rect_filled(band, 3, ca(0x2a0a0e, 60));
    let dp = pt(30.0, 70.0);
    p.circle_filled(dp, 16.0 * u, ca(0x1a0508, 90));
    dpad(p, dp, 24.0 * u, 8.0 * u, c(0x141214));
    for (x, name) in [(66.0, "SELECT"), (88.0, "START")] {
        let r = Rect::from_center_size(pt(x, 74.0), Vec2::new(14.0, 5.0) * u);
        p.rect_filled(r.translate(Vec2::new(0.0, 1.0)), 2, black(90));
        p.rect_filled(r, 2, FC_MAROON);
        label(p, pt(x, 64.0), name, 5.5 * u, FC_INK);
    }
    for (x, name) in [(112.0, "B"), (134.0, "A")] {
        let at = pt(x, 70.0);
        p.circle_filled(at, 10.0 * u, c(0x3a0a10));
        round_button(p, at, 8.0 * u, c(0xc8202a));
        label(p, pt(x, 86.0), name, 7.0 * u, FC_INK);
    }
    label(p, pt(16.0, 49.0), "I", 7.0 * u, FC_INK);
}

/// The controller, and the dark band with the four controller ports.
fn cube_art(p: &Painter, area: Rect) {
    let (pt, u) = fit(area, 134.0);
    let body = c(0x4d43a6);
    let bridge = Rect::from_min_max(pt(22.0, 8.0), pt(132.0, 52.0));
    let grips = [(pt(36.0, 58.0), 23.0 * u), (pt(118.0, 58.0), 23.0 * u)];
    let off = Vec2::new(0.0, 3.0 * u);
    p.rect_filled(bridge.translate(off), 20, black(120));
    for (at, r) in grips {
        p.circle_filled(at + off, r, black(120));
    }
    p.rect_filled(bridge, 20, body);
    for (at, r) in grips {
        p.circle_filled(at, r, body);
    }
    p.hline(
        (bridge.left() + 16.0)..=(bridge.right() - 16.0),
        bridge.top() + 1.0,
        Stroke::new(1.0, white(60)),
    );
    // Main stick in its octagonal gate.
    let ms = pt(40.0, 28.0);
    let gate: Vec<Pos2> = (0..8)
        .map(|k| ms + Vec2::angled(k as f32 * std::f32::consts::TAU / 8.0 + 0.39) * 12.5 * u)
        .collect();
    p.add(Shape::convex_polygon(gate, c(0x2a2470), Stroke::NONE));
    round_button(p, ms, 8.5 * u, c(0xa2a2ae));
    p.circle_stroke(ms, 5.5 * u, Stroke::new(1.0, black(60)));
    dpad(p, pt(56.0, 52.0), 13.0 * u, 4.5 * u, c(0x8a8a96));
    p.circle_filled(pt(77.0, 30.0), 3.5 * u, c(0x8a8a96));
    // C-stick.
    let cs = pt(98.0, 52.0);
    p.circle_filled(cs, 9.0 * u, c(0x2a2470));
    round_button(p, cs, 6.0 * u, c(0xf2c62a));
    // A, B, and the kidney-shaped X and Y.
    capsule(p, pt(129.0, 18.0), pt(130.0, 33.0), 3.8 * u, c(0xbdbdc8));
    capsule(p, pt(104.0, 15.0), pt(119.0, 12.0), 3.8 * u, c(0xbdbdc8));
    round_button(p, pt(116.0, 28.0), 10.0 * u, c(0x2db35a));
    round_button(p, pt(100.0, 38.0), 5.5 * u, c(0xd9342b));
    // The front band and its four ports.
    let band = Rect::from_min_max(pt(0.0, 96.0), pt(154.0, 132.0));
    p.rect_filled(band.translate(Vec2::new(0.0, 1.0)), 4, white(30));
    vgrad(p, band, c(0x2c2b35), c(0x16151b));
    for i in 0..4 {
        let at = pt(20.0 + i as f32 * 38.0, 114.0);
        let face = Rect::from_center_size(at, Vec2::new(28.0, 20.0) * u);
        p.rect_filled(face, 4, c(0x3a3946));
        p.hline(
            face.x_range(),
            face.top() + 0.5,
            Stroke::new(1.0, white(40)),
        );
        let sock = Rect::from_center_size(at, Vec2::new(18.0, 10.0) * u);
        let r = (5.0 * u) as u8;
        p.rect_filled(
            sock,
            CornerRadius {
                nw: 2,
                ne: 2,
                sw: r,
                se: r,
            },
            c(0x0a0a0c),
        );
        for k in 0..3 {
            p.circle_filled(
                sock.center() + Vec2::new((k as f32 - 1.0) * 4.5 * u, -u),
                1.0 * u,
                c(0x9a8656),
            );
        }
    }
}
