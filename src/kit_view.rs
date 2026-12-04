//! A playable drum kit, seen from above and behind the drummer's throne.
//!
//! Everything is drawn in code: vertex-coloured meshes give the lacquered
//! shells, coated heads, chrome hoops and lathed bronze their shading, in a
//! 1000 × 600 design space scaled to fit. The light comes from above and to
//! the upper left. Clicking a piece triggers its articulation; the snare
//! (head, rim, shell), hi-hat (bell, middle, edge, pedal) and ride (bow,
//! bell) have zones for their extra articulations.

use std::f32::consts::{PI, TAU};

use eframe::egui::{
    self, epaint::Mesh, pos2, vec2, Align2, Color32, FontId, Pos2, Rect, Sense, Shape, Stroke,
    StrokeKind, Vec2,
};

/// Lane indices, matching `assets/library.json`.
const KICK: usize = 0;
const SNARE: usize = 1;
const CROSS_STICK: usize = 2;
const WIRES_OFF: usize = 3;
const HAT_CLOSED: usize = 4;
const HAT_HALF: usize = 5;
const HAT_OPEN: usize = 6;
const HAT_PEDAL: usize = 7;
const RACK_TOM: usize = 8;
const FLOOR_TOM: usize = 9;
const CRASH_LEFT: usize = 10;
const CRASH_RIGHT: usize = 11;
const RIDE: usize = 12;
const RIDE_BELL: usize = 13;
const CHINA: usize = 14;
const SPLASH: usize = 15;
const COWBELL: usize = 16;
const LANE_COUNT: usize = 17;

/// Visible part of the design space.
const W: f32 = 1000.;
const TOP: f32 = 22.;
const BOTTOM: f32 = 578.;

/// Screen angle the light comes from (up and to the left).
const LIGHT: f32 = -2.25;

const fn rgb(r: u8, g: u8, b: u8) -> Color32 {
    Color32::from_rgb(r, g, b)
}
const CHROME: [Color32; 3] = [rgb(46, 48, 54), rgb(150, 154, 162), rgb(250, 251, 255)];
const HEAD: [Color32; 3] = [rgb(140, 136, 128), rgb(212, 208, 198), rgb(247, 245, 239)];
/// Wine-red lacquer.
const FINISH: Color32 = rgb(120, 30, 34);

// ---------------------------------------------------------------- layout

#[derive(Clone, Copy, PartialEq)]
enum Finish {
    Brilliant,
    Traditional,
    Dark,
}

#[derive(Clone, Copy)]
struct Cymbal {
    c: Pos2,
    r: f32,
    /// Bell radius as a fraction of `r`.
    bell: f32,
    finish: Finish,
    china: bool,
    /// Where its stand stands, and how far its tripod legs reach.
    stand: Pos2,
    legs: f32,
}

impl Cymbal {
    fn radius(&self) -> Vec2 {
        vec2(self.r, self.r * 0.92)
    }
    fn distance(&self, p: Pos2) -> f32 {
        ellipse_distance(p, self.c, self.radius())
    }
}

#[derive(Clone, Copy)]
struct Drum {
    /// Centre of the batter head.
    c: Pos2,
    r: f32,
    /// Visible shell depth below the head.
    depth: f32,
    lugs: usize,
    rods: usize,
}

impl Drum {
    fn radius(&self) -> Vec2 {
        vec2(self.r, self.r * 0.9)
    }
    fn head_distance(&self, p: Pos2) -> f32 {
        ellipse_distance(p, self.c, self.radius())
    }
    /// The visible band of shell below the head.
    fn on_shell(&self, p: Pos2) -> bool {
        let u = (p.x - self.c.x) / self.r;
        if u.abs() > 1. || p.y < self.c.y {
            return false;
        }
        p.y <= self.c.y + self.depth + self.radius().y * (1. - u * u).sqrt()
    }
}

const CHINA_C: Cymbal = Cymbal {
    c: pos2(98., 224.),
    r: 92.,
    bell: 0.24,
    finish: Finish::Dark,
    china: true,
    stand: pos2(58., 322.),
    legs: 64.,
};
const CRASH_L: Cymbal = Cymbal {
    c: pos2(300., 166.),
    r: 98.,
    bell: 0.2,
    finish: Finish::Brilliant,
    china: false,
    stand: pos2(332., 292.),
    legs: 60.,
};
const SPLASH_C: Cymbal = Cymbal {
    c: pos2(480., 116.),
    r: 52.,
    bell: 0.24,
    finish: Finish::Brilliant,
    china: false,
    stand: pos2(560., 60.),
    legs: 0.,
};
const CRASH_R: Cymbal = Cymbal {
    c: pos2(652., 126.),
    r: 100.,
    bell: 0.2,
    finish: Finish::Brilliant,
    china: false,
    stand: pos2(726., 42.),
    legs: 58.,
};
const RIDE_C: Cymbal = Cymbal {
    c: pos2(794., 262.),
    r: 116.,
    bell: 0.26,
    finish: Finish::Traditional,
    china: false,
    stand: pos2(908., 372.),
    legs: 64.,
};
const HATS: Cymbal = Cymbal {
    c: pos2(204., 394.),
    r: 76.,
    bell: 0.26,
    finish: Finish::Traditional,
    china: false,
    stand: pos2(204., 394.),
    legs: 98.,
};

const SNARE_D: Drum = Drum {
    c: pos2(370., 416.),
    r: 72.,
    depth: 24.,
    lugs: 5,
    rods: 10,
};
const RACK_T: Drum = Drum {
    c: pos2(462., 266.),
    r: 58.,
    depth: 44.,
    lugs: 4,
    rods: 6,
};
const FLOOR_T: Drum = Drum {
    c: pos2(674., 428.),
    r: 84.,
    depth: 72.,
    lugs: 5,
    rods: 8,
};

/// The bass drum lies on its side, pointing away from the drummer.
const KICK_X: f32 = 500.;
const KICK_FAR: f32 = 248.;
const KICK_NEAR: f32 = 452.;
const KICK_R: f32 = 100.;
const KICK_RY: f32 = 34.;

const COWBELL_R: Rect = Rect::from_min_max(pos2(542., 272.), pos2(582., 330.));
const KICK_PEDAL: Rect = Rect::from_min_max(pos2(476., 494.), pos2(524., 570.));
const HAT_PEDAL_R: Rect = Rect::from_min_max(pos2(190., 462.), pos2(240., 560.));
const THRONE: Pos2 = pos2(500., 656.);
const THRONE_R: f32 = 110.;

// ---------------------------------------------------------------- hit test

/// Which lane a point in design space hits, top-most piece first.
fn hit(p: Pos2) -> Option<usize> {
    if ellipse_distance(p, THRONE, vec2(THRONE_R, THRONE_R * 0.88)) <= 1. {
        return None;
    }
    for (cymbal, lane) in [
        (CHINA_C, CHINA),
        (CRASH_L, CRASH_LEFT),
        (SPLASH_C, SPLASH),
        (CRASH_R, CRASH_RIGHT),
    ] {
        if cymbal.distance(p) <= 1.03 {
            return Some(lane);
        }
    }
    let d = RIDE_C.distance(p);
    if d <= 1.03 {
        return Some(if d < RIDE_C.bell + 0.03 {
            RIDE_BELL
        } else {
            RIDE
        });
    }
    let d = HATS.distance(p);
    if d <= 1.03 {
        return Some(if d < HATS.bell + 0.04 {
            HAT_CLOSED
        } else if d < 0.66 {
            HAT_HALF
        } else {
            HAT_OPEN
        });
    }
    if HAT_PEDAL_R.contains(p) {
        return Some(HAT_PEDAL);
    }
    if KICK_PEDAL.contains(p) {
        return Some(KICK);
    }
    let d = SNARE_D.head_distance(p);
    if d <= 0.8 {
        return Some(SNARE);
    }
    if d <= 1.1 {
        return Some(CROSS_STICK);
    }
    if SNARE_D.on_shell(p) {
        return Some(WIRES_OFF);
    }
    for (drum, lane) in [(FLOOR_T, FLOOR_TOM), (RACK_T, RACK_TOM)] {
        if drum.head_distance(p) <= 1.08 || drum.on_shell(p) {
            return Some(lane);
        }
    }
    if COWBELL_R.expand(3.).contains(p) {
        return Some(COWBELL);
    }
    let u = (p.x - KICK_X) / KICK_R;
    let on_shell =
        u.abs() <= 1. && p.y >= KICK_FAR - KICK_RY * (1. - u * u).sqrt() && p.y <= KICK_NEAR;
    if on_shell || ellipse_distance(p, pos2(KICK_X, KICK_NEAR), vec2(KICK_R, KICK_RY)) <= 1.1 {
        return Some(KICK);
    }
    None
}

// ---------------------------------------------------------------- helpers

fn ellipse_distance(p: Pos2, c: Pos2, r: Vec2) -> f32 {
    let v = p - c;
    ((v.x / r.x).powi(2) + (v.y / r.y).powi(2)).sqrt()
}

fn smoothstep(e0: f32, e1: f32, x: f32) -> f32 {
    let t = ((x - e0) / (e1 - e0)).clamp(0., 1.);
    t * t * (3. - 2. * t)
}

fn lerp(a: Color32, b: Color32, t: f32) -> Color32 {
    let t = t.clamp(0., 1.);
    let m = |x: u8, y: u8| (f32::from(x) + (f32::from(y) - f32::from(x)) * t).round() as u8;
    Color32::from_rgb(m(a.r(), b.r()), m(a.g(), b.g()), m(a.b(), b.b()))
}

/// Three-stop colour ramp: shadow, mid-tone, highlight.
fn ramp(stops: &[Color32; 3], t: f32) -> Color32 {
    let t = t.clamp(0., 1.);
    if t < 0.5 {
        lerp(stops[0], stops[1], t * 2.)
    } else {
        lerp(stops[1], stops[2], t * 2. - 1.)
    }
}

fn fade(c: Color32, a: f32) -> Color32 {
    Color32::from_rgba_unmultiplied(c.r(), c.g(), c.b(), (a.clamp(0., 1.) * 255.) as u8)
}

/// Brightness of polished chrome at angle `a` around a ring.
fn chrome_tone(a: f32) -> f32 {
    0.4 + 0.55 * (a - LIGHT).cos().max(0.).powf(5.) + 0.25 * (a - LIGHT - PI).cos().max(0.).powf(9.)
}

/// Brightness across a cylinder lit from the upper left; `x` is −1 (left) … 1 (right).
fn cylinder_tone(x: f32) -> f32 {
    0.42 - 0.26 * x
        + 0.42 * (-((x + 0.5) / 0.16).powi(2)).exp()
        + 0.1 * (-((x - 0.78) / 0.09).powi(2)).exp()
}

/// Adds an elliptical disc or ring (radii `r0..r1` as fractions of `radius`)
/// to `mesh`, coloured per vertex by `color(ring, r, angle)`.
#[allow(clippy::too_many_arguments)]
fn polar(
    mesh: &mut Mesh,
    c: Pos2,
    radius: Vec2,
    r0: f32,
    r1: f32,
    rings: usize,
    segs: usize,
    color: impl Fn(usize, f32, f32) -> Color32,
) {
    let base = mesh.vertices.len() as u32;
    for i in 0..=rings {
        let r = r0 + (r1 - r0) * i as f32 / rings as f32;
        for j in 0..=segs {
            let a = j as f32 / segs as f32 * TAU;
            let pos = c + vec2(radius.x * r * a.cos(), radius.y * r * a.sin());
            mesh.colored_vertex(pos, color(i, r, a));
        }
    }
    let row = segs as u32 + 1;
    for i in 0..rings as u32 {
        for j in 0..segs as u32 {
            let a = base + i * row + j;
            let b = a + row;
            mesh.add_triangle(a, b, a + 1);
            mesh.add_triangle(a + 1, b, b + 1);
        }
    }
}

/// A two-row strip, coloured per column; `edge(t)` gives the top and bottom of column `t` (0..1).
fn strip(
    mesh: &mut Mesh,
    cols: usize,
    edge: impl Fn(f32) -> (Pos2, Pos2),
    color: impl Fn(f32) -> (Color32, Color32),
) {
    for j in 0..=cols {
        let t = j as f32 / cols as f32;
        let (top, bottom) = edge(t);
        let (ct, cb) = color(t);
        mesh.colored_vertex(top, ct);
        mesh.colored_vertex(bottom, cb);
        if j > 0 {
            let n = mesh.vertices.len() as u32;
            mesh.add_triangle(n - 4, n - 3, n - 2);
            mesh.add_triangle(n - 3, n - 1, n - 2);
        }
    }
}

fn soft_shadow(p: &egui::Painter, c: Pos2, radius: Vec2, strength: f32) {
    let mut m = Mesh::default();
    polar(&mut m, c, radius, 0., 1., 8, 64, |_, r, _| {
        Color32::from_black_alpha((strength * (1. - smoothstep(0.4, 1., r)) * 255.) as u8)
    });
    p.add(Shape::mesh(m));
}

/// A coloured glow just outside an elliptical outline, for hits.
fn halo(p: &egui::Painter, c: Pos2, radius: Vec2, level: f32, accent: Color32) {
    if level <= 0.02 {
        return;
    }
    let mut m = Mesh::default();
    polar(&mut m, c, radius, 1., 1.3, 6, 96, |_, r, _| {
        let k = 1. - (r - 1.) / 0.3;
        fade(accent, level * 0.6 * k * k)
    });
    p.add(Shape::mesh(m));
}

/// Maps the design space onto the allocated rect.
struct View {
    origin: Pos2,
    s: f32,
}

impl View {
    fn p(&self, p: Pos2) -> Pos2 {
        self.origin + p.to_vec2() * self.s
    }
    fn v(&self, x: f32) -> f32 {
        x * self.s
    }
    fn rv(&self, r: Vec2) -> Vec2 {
        r * self.s
    }
    fn rect(&self, r: Rect) -> Rect {
        Rect::from_min_max(self.p(r.min), self.p(r.max))
    }
    fn back(&self, p: Pos2) -> Pos2 {
        ((p - self.origin) / self.s).to_pos2()
    }
}

// ---------------------------------------------------------------- show

/// Paints the kit and handles clicks. `lit` is a 0–1 glow per lane (recent
/// hits and live meter activity), `hint` is printed in the corner, `label`
/// names a lane for hover text and `accent` colours a lane's glow. Returns
/// the lane and velocity of a strike.
pub fn show(
    ui: &mut egui::Ui,
    size: Vec2,
    lit: &[f32],
    hint: &str,
    label: impl Fn(usize) -> String,
    accent: impl Fn(usize) -> Color32,
) -> Option<(usize, u8)> {
    debug_assert_eq!(lit.len(), LANE_COUNT);
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    let span = vec2(W, BOTTOM - TOP);
    let s = (rect.width() / span.x).min(rect.height() / span.y);
    let view = View {
        origin: rect.center() - span * s / 2. - vec2(0., TOP * s),
        s,
    };
    let hover = response.hover_pos().and_then(|p| hit(view.back(p)));
    let p = ui.painter_at(rect);
    let v = &view;
    let glow = |lanes: &[usize]| -> (f32, Color32) {
        let (mut level, mut color) = (0., accent(lanes[0]));
        for &l in lanes {
            if lit[l] > level {
                level = lit[l];
                color = accent(l);
            }
        }
        (level, color)
    };

    paint_floor(&p, v, rect);
    for cymbal in [CHINA_C, CRASH_L, CRASH_R, RIDE_C, HATS] {
        tripod(&p, v, cymbal.stand, cymbal.legs);
    }
    tripod(&p, v, SNARE_D.c, 100.);
    for cymbal in [CHINA_C, CRASH_L, CRASH_R, RIDE_C] {
        tube(&p, v, cymbal.stand, cymbal.c, 5.);
    }
    tube(&p, v, CRASH_R.stand, SPLASH_C.c, 4.);

    let (level, color) = glow(&[KICK]);
    paint_kick(&p, v, level, color);
    let (level, color) = glow(&[COWBELL]);
    paint_cowbell(&p, v, level, color);
    tube(
        &p,
        v,
        pos2(KICK_X - 6., KICK_FAR + 70.),
        RACK_T.c + vec2(18., 30.),
        6.,
    );
    let (level, color) = glow(&[RACK_TOM]);
    paint_drum(&p, v, RACK_T, level, color, false);
    for a in [-0.35f32, 0.62, 1.55] {
        let dir = vec2(a.cos(), a.sin() * 0.9);
        let from = FLOOR_T.c + dir * FLOOR_T.r * 1.02 + vec2(0., FLOOR_T.depth * 0.4);
        let to = FLOOR_T.c + dir * FLOOR_T.r * 1.3 + vec2(0., FLOOR_T.depth + 8.);
        tube(&p, v, from, to, 5.);
        p.circle_filled(v.p(to), v.v(5.), rgb(22, 22, 24));
    }
    let (level, color) = glow(&[FLOOR_TOM]);
    paint_drum(&p, v, FLOOR_T, level, color, false);
    let (level, color) = glow(&[SNARE, CROSS_STICK, WIRES_OFF]);
    paint_drum(&p, v, SNARE_D, level, color, true);

    let (level, color) = glow(&[KICK]);
    paint_pedal(&p, v, KICK_PEDAL, level, color);
    let (level, color) = glow(&[HAT_PEDAL]);
    paint_pedal(&p, v, HAT_PEDAL_R, level, color);
    let (level, color) = glow(&[HAT_CLOSED, HAT_HALF, HAT_OPEN, HAT_PEDAL]);
    let mut bottom = HATS;
    bottom.c += vec2(6., 9.);
    paint_cymbal(&p, v, &bottom, 0., color, true);
    paint_cymbal(&p, v, &HATS, level, color, false);

    for (cymbal, lanes) in [
        (RIDE_C, &[RIDE, RIDE_BELL][..]),
        (CRASH_R, &[CRASH_RIGHT][..]),
        (SPLASH_C, &[SPLASH][..]),
        (CRASH_L, &[CRASH_LEFT][..]),
        (CHINA_C, &[CHINA][..]),
    ] {
        let (level, color) = glow(lanes);
        paint_cymbal(&p, v, &cymbal, level, color, false);
    }
    paint_throne(&p, v);
    p.text(
        rect.left_top() + vec2(14., 12.),
        Align2::LEFT_TOP,
        hint,
        FontId::proportional(10.5),
        fade(rgb(200, 196, 190), 0.55),
    );

    if let Some(lane) = hover {
        outline(&p, v, lane);
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        if let Some(pos) = response.hover_pos() {
            let galley = p.layout_no_wrap(label(lane), FontId::proportional(12.), Color32::WHITE);
            let r = Align2::LEFT_BOTTOM
                .anchor_size(pos + vec2(14., -10.), galley.size())
                .expand2(vec2(8., 4.));
            let r = r.translate(vec2(
                (rect.right() - 4. - r.right()).min(0.),
                (rect.top() + 4. - r.top()).max(0.),
            ));
            p.rect_filled(r, 6., Color32::from_black_alpha(210));
            p.rect_stroke(
                r,
                6.,
                Stroke::new(1., Color32::from_white_alpha(30)),
                StrokeKind::Inside,
            );
            p.galley(r.min + vec2(8., 4.), galley, Color32::WHITE);
        }
    }

    // Strike on press, from where the press started, so a trackpad tap whose
    // press and release land in the same frame still plays.
    let press = ui.input(|i| {
        if i.pointer.any_pressed() {
            i.pointer.press_origin()
        } else {
            None
        }
    });
    let pos = press.filter(|p| rect.contains(*p) && response.contains_pointer())?;
    let soft = ui.input(|i| i.modifiers.shift);
    hit(view.back(pos)).map(|lane| (lane, if soft { 55 } else { 110 }))
}

// ---------------------------------------------------------------- painting

/// Stage floor with a pool of light and a rug under the kit.
fn paint_floor(p: &egui::Painter, v: &View, rect: Rect) {
    p.rect_filled(rect, 14., rgb(13, 13, 15));
    let mut m = Mesh::default();
    let reach = rect.width().max(rect.height()) * 0.75;
    polar(
        &mut m,
        v.p(pos2(500., 330.)),
        Vec2::splat(reach),
        0.,
        1.,
        12,
        96,
        |_, r, _| lerp(rgb(46, 42, 40), rgb(13, 13, 15), smoothstep(0., 1., r)),
    );
    p.add(Shape::mesh(m));
    let rug = vec2(v.v(500.), v.v(292.));
    let c = v.p(pos2(500., 352.));
    let mut m = Mesh::default();
    polar(&mut m, c, rug, 0., 1., 10, 128, |i, r, _| {
        let tone = 1. - 0.35 * r * r;
        let edge = 1. - smoothstep(0.93, 1., r);
        let weave = if i % 2 == 0 { 1.0 } else { 0.96 };
        let base = lerp(rgb(30, 18, 18), rgb(74, 34, 32), tone * weave);
        fade(base, 0.92 * edge)
    });
    p.add(Shape::mesh(m));
    for (k, a) in [(0.9, 0.16), (0.86, 0.08)] {
        p.add(Shape::ellipse_stroke(
            c,
            rug * k,
            Stroke::new(v.v(2.), fade(rgb(214, 140, 96), a)),
        ));
    }
}

/// A chrome tube between two points.
fn tube(p: &egui::Painter, v: &View, a: Pos2, b: Pos2, width: f32) {
    let (a, b) = (v.p(a), v.p(b));
    p.line_segment(
        [a + vec2(v.v(3.), v.v(5.)), b + vec2(v.v(3.), v.v(5.))],
        Stroke::new(v.v(width + 2.), Color32::from_black_alpha(70)),
    );
    p.line_segment([a, b], Stroke::new(v.v(width), CHROME[0]));
    p.line_segment([a, b], Stroke::new(v.v(width * 0.55), CHROME[1]));
    let n = (b - a).normalized().rot90() * v.v(width * 0.18);
    p.line_segment(
        [a - n, b - n],
        Stroke::new(v.v(width * 0.2), fade(CHROME[2], 0.7)),
    );
}

/// Tripod stand legs radiating from `base`, with rubber feet.
fn tripod(p: &egui::Painter, v: &View, base: Pos2, reach: f32) {
    if reach <= 0. {
        return;
    }
    for k in 0..3 {
        let a = PI / 2. + k as f32 * TAU / 3.;
        let foot = base + vec2(a.cos(), a.sin() * 0.88) * reach;
        tube(p, v, base, foot, 4.);
        p.circle_filled(v.p(foot), v.v(5.5), rgb(20, 20, 22));
        p.circle_filled(
            v.p(foot) - vec2(v.v(1.5), v.v(1.5)),
            v.v(2.),
            rgb(60, 60, 64),
        );
    }
    p.circle_filled(v.p(base), v.v(7.), CHROME[1]);
    p.circle_filled(v.p(base) - vec2(v.v(2.), v.v(2.)), v.v(3.), CHROME[2]);
}

fn bronze(finish: Finish) -> [Color32; 3] {
    match finish {
        Finish::Brilliant => [rgb(88, 56, 22), rgb(206, 158, 76), rgb(255, 245, 204)],
        Finish::Traditional => [rgb(68, 43, 18), rgb(164, 116, 54), rgb(240, 206, 142)],
        Finish::Dark => [rgb(36, 26, 16), rgb(108, 78, 42), rgb(204, 168, 112)],
    }
}

/// A lathed cymbal with its bell, felt and wing nut. The light makes the
/// bow-tie streak across lathing; on a hit the streak swings as if the
/// cymbal were moving.
fn paint_cymbal(
    p: &egui::Painter,
    v: &View,
    cy: &Cymbal,
    level: f32,
    accent: Color32,
    lower: bool,
) {
    let c = v.p(cy.c);
    let r = v.rv(cy.radius());
    soft_shadow(
        p,
        c + vec2(v.v(12.), v.v(18.)),
        r * 1.05,
        if lower { 0.3 } else { 0.5 },
    );
    halo(p, c, r, level, accent);
    let stops = bronze(cy.finish);
    let swing = level * 0.7;
    let bell = cy.bell;
    let mut m = Mesh::default();
    polar(&mut m, c, r, 0., 1., 46, 144, |i, rr, a| {
        let lath = if i % 2 == 0 { 0.035 } else { -0.035 };
        let streak = |offset: f32| {
            let k = (a - LIGHT - swing + offset).cos().abs();
            k.powf(9.) * 0.72 + k.powf(2.) * 0.16
        };
        let t = if rr < bell {
            // Bell dome: lit side towards the light, crease where it meets the bow.
            let k = rr / bell;
            0.5 + 0.4 * (a - LIGHT).cos() * k - 0.24 * smoothstep(0.75, 1., k) + lath * 0.5
        } else if cy.china && rr > 0.84 {
            // Upturned flange catches the light at right angles to the bow.
            0.26 + streak(PI / 2.) * 0.9 + lath * 0.6 - 0.12 * (1. - smoothstep(0.84, 0.88, rr))
        } else {
            let lift = 0.08 * (1. - smoothstep(bell, bell + 0.12, rr));
            0.27 + streak(0.) * (0.55 + 0.45 * (1. - rr)) + lath + lift
                - 0.2 * smoothstep(0.9, 1., rr)
        };
        ramp(&stops, t + level * 0.2 - if lower { 0.14 } else { 0. })
    });
    p.add(Shape::mesh(m));
    p.add(Shape::ellipse_stroke(
        c,
        r,
        Stroke::new(1.2, ramp(&stops, 0.1)),
    ));
    if cy.china {
        p.add(Shape::ellipse_stroke(
            c,
            r * 0.84,
            Stroke::new(v.v(1.4), fade(ramp(&stops, 0.08), 0.8)),
        ));
    }
    if lower {
        return;
    }
    // Felt, sleeve and wing nut.
    let nut = v.v(cy.r.max(60.) * 0.05);
    p.circle_filled(c, nut * 1.6, rgb(30, 28, 30));
    for side in [-1., 1.] {
        p.add(Shape::ellipse_filled(
            c + vec2(side * nut * 1.5, 0.),
            vec2(nut * 1.05, nut * 0.5),
            ramp(&CHROME, if side < 0. { 0.8 } else { 0.5 }),
        ));
    }
    p.circle_filled(c, nut * 0.9, ramp(&CHROME, 0.55));
    p.circle_filled(
        c - vec2(nut * 0.3, nut * 0.3),
        nut * 0.35,
        fade(Color32::WHITE, 0.7),
    );
}

/// A drum seen from above: soft shadow, lacquered shell band, lugs, chrome
/// hoop with tension rods and a coated head.
fn paint_drum(p: &egui::Painter, v: &View, d: Drum, level: f32, accent: Color32, snare: bool) {
    let c = v.p(d.c);
    let r = v.rv(d.radius());
    let depth = v.v(d.depth);
    soft_shadow(p, c + vec2(v.v(14.), depth + v.v(16.)), r * 1.14, 0.6);
    halo(p, c, r * 1.075, level, accent);
    let shell = [
        lerp(FINISH, Color32::BLACK, 0.72),
        FINISH,
        lerp(FINISH, rgb(255, 200, 190), 0.5),
    ];
    let mut m = Mesh::default();
    strip(
        &mut m,
        64,
        |t| {
            let a = t * PI;
            let top = c + vec2(r.x * a.cos(), r.y * a.sin());
            (top, top + vec2(0., depth))
        },
        |t| {
            let tone = cylinder_tone((t * PI).cos()) + level * 0.1;
            (ramp(&shell, tone), ramp(&shell, tone - 0.22))
        },
    );
    // Bottom hoop.
    let band = v.v(5.);
    strip(
        &mut m,
        64,
        |t| {
            let a = t * PI;
            let b = c + vec2(r.x * 1.03 * a.cos(), r.y * a.sin() + depth);
            (b - vec2(0., band), b)
        },
        |t| {
            let tone = cylinder_tone((t * PI).cos()) * 0.9;
            (ramp(&CHROME, tone + 0.1), ramp(&CHROME, tone - 0.15))
        },
    );
    p.add(Shape::mesh(m));
    let outline: Vec<Pos2> = (0..=48)
        .map(|j| {
            let a = j as f32 / 48. * PI;
            c + vec2(r.x * 1.03 * a.cos(), r.y * a.sin() + depth)
        })
        .collect();
    p.add(Shape::line(
        outline,
        Stroke::new(1., Color32::from_black_alpha(140)),
    ));
    // Lugs, foreshortened towards the sides.
    for k in 0..d.lugs {
        let a = (k as f32 + 0.5) / d.lugs as f32 * PI;
        let x = a.cos();
        let w = v.v(7.) * a.sin().max(0.25);
        let px = c.x + r.x * 1.01 * x;
        let y0 = c.y + r.y * a.sin() + depth * 0.2;
        let y1 = y0 + depth * 0.5;
        let lug = Rect::from_min_max(pos2(px - w / 2., y0), pos2(px + w / 2., y1));
        p.rect_filled(lug, w / 2., ramp(&CHROME, cylinder_tone(x) * 0.95));
        p.line_segment(
            [pos2(px - w * 0.18, y0 + 1.5), pos2(px - w * 0.18, y1 - 1.5)],
            Stroke::new((w * 0.22).max(0.6), fade(Color32::WHITE, 0.55 * a.sin())),
        );
    }
    if snare {
        // Strainer (throw-off) on the side facing the drummer.
        let a = 0.3 * PI;
        let px = c.x + r.x * a.cos();
        let y = c.y + r.y * a.sin() + depth * 0.15;
        let lever = Rect::from_min_size(pos2(px - v.v(7.), y), vec2(v.v(14.), depth * 0.75));
        p.rect_filled(lever, v.v(2.), ramp(&CHROME, 0.7));
        p.rect_filled(lever.shrink(v.v(2.5)), v.v(1.), rgb(30, 30, 34));
    }
    // Hoop and tension rods.
    let mut m = Mesh::default();
    polar(&mut m, c, r, 0.985, 1.075, 3, 144, |i, _, a| {
        ramp(
            &CHROME,
            chrome_tone(a) - if i == 0 { 0.18 } else { 0. } + level * 0.1,
        )
    });
    p.add(Shape::mesh(m));
    p.add(Shape::ellipse_stroke(
        c,
        r * 1.075,
        Stroke::new(1., ramp(&CHROME, 0.08)),
    ));
    for k in 0..d.rods {
        let a = (k as f32 + 0.5) / d.rods as f32 * TAU;
        let q = c + vec2(r.x * 1.03 * a.cos(), r.y * 1.03 * a.sin());
        p.circle_filled(q, v.v(3.6), ramp(&CHROME, 0.55 + 0.3 * (a - LIGHT).cos()));
        p.circle_filled(q, v.v(1.4), rgb(36, 36, 40));
    }
    // Coated head: soft overhead glare, darker collar near the rim, a
    // stick-worn patch on the snare.
    let spot = vec2(LIGHT.cos(), LIGHT.sin()) * 0.42;
    let mut m = Mesh::default();
    polar(&mut m, c, r * 0.985, 0., 1., 18, 112, |_, rr, a| {
        let q = vec2(rr * a.cos(), rr * a.sin());
        let glare = (-(q - spot).length_sq() / 0.1).exp() * 0.2;
        let collar = -0.1 * (-((rr - 0.93) / 0.035).powi(2)).exp();
        let mut t = 0.64 - 0.16 * rr * rr + glare + collar + level * 0.22;
        if snare {
            t -= 0.11 * (1. - smoothstep(0.1, 0.34, rr));
        }
        lerp(ramp(&HEAD, t), accent, level * 0.12)
    });
    p.add(Shape::mesh(m));
    p.add(Shape::ellipse_stroke(
        c,
        r * 0.985,
        Stroke::new(1., rgb(112, 108, 102)),
    ));
}

/// The bass drum on its side: lacquered shell, wooden hoops with claws, and
/// the batter head facing the drummer.
fn paint_kick(p: &egui::Painter, v: &View, level: f32, accent: Color32) {
    let near = v.p(pos2(KICK_X, KICK_NEAR));
    let far = v.p(pos2(KICK_X, KICK_FAR));
    let r = v.v(KICK_R);
    let ry = v.v(KICK_RY);
    soft_shadow(
        p,
        v.p(pos2(KICK_X + 12., (KICK_FAR + KICK_NEAR) / 2. + 26.)),
        vec2(r * 1.25, (near.y - far.y) / 2. + ry * 1.6),
        0.6,
    );
    halo(p, near, vec2(r, ry) * 1.1, level, accent);
    let shell = [
        lerp(FINISH, Color32::BLACK, 0.72),
        FINISH,
        lerp(FINISH, rgb(255, 200, 190), 0.5),
    ];
    let hoop = [
        lerp(FINISH, Color32::BLACK, 0.8),
        lerp(FINISH, Color32::BLACK, 0.35),
        lerp(FINISH, rgb(255, 210, 200), 0.35),
    ];
    // Far hoop first; the shell covers its lower half.
    let mut m = Mesh::default();
    polar(&mut m, far, vec2(r, ry), 1., 1.1, 3, 96, |_, _, a| {
        ramp(
            &hoop,
            0.45 - 0.3 * a.sin() + 0.2 * (a - LIGHT).cos().max(0.),
        )
    });
    strip(
        &mut m,
        64,
        |t| {
            let u = t * 2. - 1.;
            let x = far.x + r * u;
            (pos2(x, far.y - ry * (1. - u * u).sqrt()), pos2(x, near.y))
        },
        |t| {
            let tone = cylinder_tone(t * 2. - 1.) + level * 0.08;
            (ramp(&shell, tone - 0.06), ramp(&shell, tone))
        },
    );
    p.add(Shape::mesh(m));
    // Lugs along the shell, a pair of rows near each hoop.
    for u in [-0.86f32, -0.45, 0.45, 0.86] {
        let w = v.v(6.5) * (1. - u * u).sqrt().max(0.3);
        let x = far.x + r * u;
        for (y0, y1) in [
            (KICK_FAR + 18., KICK_FAR + 58.),
            (KICK_NEAR - 62., KICK_NEAR - 22.),
        ] {
            let lug = Rect::from_min_max(
                pos2(x - w / 2., v.p(pos2(0., y0)).y),
                pos2(x + w / 2., v.p(pos2(0., y1)).y),
            );
            p.rect_filled(lug, w / 2., ramp(&CHROME, cylinder_tone(u)));
            p.line_segment(
                [
                    pos2(x - w * 0.2, lug.top() + 1.5),
                    pos2(x - w * 0.2, lug.bottom() - 1.5),
                ],
                Stroke::new((w * 0.22).max(0.6), fade(Color32::WHITE, 0.5)),
            );
        }
    }
    // Tom mount.
    let mount = v.rect(Rect::from_center_size(
        pos2(KICK_X - 4., KICK_FAR + 82.),
        vec2(22., 30.),
    ));
    p.rect_filled(
        mount.translate(vec2(v.v(3.), v.v(4.))),
        v.v(4.),
        Color32::from_black_alpha(80),
    );
    p.rect_filled(mount, v.v(4.), ramp(&CHROME, 0.55));
    p.rect_filled(mount.shrink(v.v(5.)), v.v(2.), ramp(&CHROME, 0.25));
    // Near hoop with claws, then the batter head facing the drummer.
    let mut m = Mesh::default();
    polar(&mut m, near, vec2(r, ry), 1., 1.12, 3, 128, |_, _, a| {
        ramp(
            &hoop,
            0.5 + 0.25 * (a - LIGHT).cos().max(0.) - 0.15 * a.sin(),
        )
    });
    polar(&mut m, near, vec2(r, ry), 0., 1., 10, 128, |_, rr, a| {
        let lit_from_above = -a.sin() * rr;
        lerp(
            ramp(
                &HEAD,
                0.3 + 0.2 * lit_from_above - 0.12 * rr * rr + level * 0.25,
            ),
            accent,
            level * 0.12,
        )
    });
    p.add(Shape::mesh(m));
    p.add(Shape::ellipse_stroke(
        near,
        vec2(r, ry) * 1.12,
        Stroke::new(1., Color32::from_black_alpha(160)),
    ));
    for k in 0..10 {
        let a = (k as f32 + 0.5) / 10. * TAU;
        let q = near + vec2(r * 1.06 * a.cos(), ry * 1.06 * a.sin());
        let claw = Rect::from_center_size(q, vec2(v.v(6.), v.v(4.)));
        p.rect_filled(
            claw,
            v.v(1.5),
            ramp(&CHROME, 0.5 + 0.35 * (a - LIGHT).cos()),
        );
    }
    // Beater resting against the head.
    let beater = near + vec2(0., ry * 0.35);
    p.line_segment(
        [beater, beater + vec2(0., ry * 1.3)],
        Stroke::new(v.v(3.), CHROME[1]),
    );
    p.circle_filled(beater, v.v(11.), rgb(206, 202, 194));
    p.circle_filled(beater - vec2(v.v(3.), v.v(3.)), v.v(4.), rgb(240, 238, 232));
    p.circle_stroke(beater, v.v(11.), Stroke::new(1., rgb(120, 116, 110)));
}

/// A pedal: footplate with tread, heel plate and chrome edge.
fn paint_pedal(p: &egui::Painter, v: &View, area: Rect, level: f32, accent: Color32) {
    let r = v.rect(area);
    let w = r.width();
    let plate = [
        pos2(r.left() + w * 0.12, r.top() + w * 0.25),
        pos2(r.right() - w * 0.12, r.top() + w * 0.25),
        pos2(r.right() - w * 0.04, r.bottom() - w * 0.3),
        pos2(r.left() + w * 0.04, r.bottom() - w * 0.3),
    ];
    let shadow: Vec<Pos2> = plate.iter().map(|q| *q + vec2(v.v(4.), v.v(6.))).collect();
    p.add(Shape::convex_polygon(
        shadow,
        Color32::from_black_alpha(110),
        Stroke::NONE,
    ));
    p.add(Shape::convex_polygon(
        plate.to_vec(),
        lerp(rgb(42, 42, 46), accent, level * 0.4),
        Stroke::new(v.v(2.), ramp(&CHROME, 0.62)),
    ));
    let rows = 7;
    for k in 1..rows {
        let y = plate[0].y + (plate[3].y - plate[0].y) * k as f32 / rows as f32;
        p.line_segment(
            [pos2(r.left() + w * 0.24, y), pos2(r.right() - w * 0.24, y)],
            Stroke::new(v.v(1.5), rgb(24, 24, 26)),
        );
    }
    let heel = Rect::from_min_max(
        pos2(r.left() + w * 0.1, r.bottom() - w * 0.36),
        pos2(r.right() - w * 0.1, r.bottom()),
    );
    p.rect_filled(heel, v.v(4.), ramp(&CHROME, 0.4));
    p.rect_filled(heel.shrink(v.v(3.)), v.v(2.), rgb(36, 36, 40));
    // Axle housing at the top.
    let axle = Rect::from_min_max(pos2(r.left(), r.top()), pos2(r.right(), r.top() + w * 0.22));
    p.rect_filled(axle, v.v(3.), ramp(&CHROME, 0.6));
    p.line_segment(
        [
            axle.left_top() + vec2(3., 2.),
            axle.right_top() + vec2(-3., 2.),
        ],
        Stroke::new(1., fade(Color32::WHITE, 0.6)),
    );
}

fn paint_cowbell(p: &egui::Painter, v: &View, level: f32, accent: Color32) {
    let r = v.rect(COWBELL_R);
    // Clamped to the bass drum hoop, mouth pointing away from the drummer.
    p.rect_filled(
        r.translate(vec2(v.v(5.), v.v(7.))),
        v.v(6.),
        Color32::from_black_alpha(90),
    );
    let body = [
        pos2(r.left(), r.top()),
        pos2(r.right(), r.top()),
        pos2(r.right() - r.width() * 0.18, r.bottom()),
        pos2(r.left() + r.width() * 0.18, r.bottom()),
    ];
    let metal = [rgb(16, 16, 18), rgb(58, 58, 64), rgb(170, 172, 180)];
    let mut m = Mesh::default();
    strip(
        &mut m,
        20,
        |t| (body[0].lerp(body[1], t), body[3].lerp(body[2], t)),
        |t| {
            let tone = cylinder_tone(t * 2. - 1.) * 0.7 + level * 0.3;
            let c = lerp(ramp(&metal, tone), accent, level * 0.3);
            (c, c)
        },
    );
    p.add(Shape::mesh(m));
    p.add(Shape::closed_line(
        body.to_vec(),
        Stroke::new(v.v(1.5), ramp(&CHROME, 0.55)),
    ));
    p.add(Shape::ellipse_filled(
        pos2(r.center().x, r.top()),
        vec2(r.width() / 2., v.v(5.)),
        rgb(8, 8, 10),
    ));
    let clamp = Rect::from_center_size(
        pos2(r.center().x, r.bottom() + v.v(4.)),
        vec2(v.v(12.), v.v(10.)),
    );
    p.rect_filled(clamp, v.v(2.), ramp(&CHROME, 0.6));
}

fn paint_throne(p: &egui::Painter, v: &View) {
    let c = v.p(THRONE);
    let r = vec2(v.v(THRONE_R), v.v(THRONE_R * 0.88));
    soft_shadow(p, c + vec2(v.v(8.), v.v(-10.)), r * 1.12, 0.7);
    let leather = [rgb(14, 13, 15), rgb(44, 41, 44), rgb(112, 108, 112)];
    let spot = vec2(LIGHT.cos(), LIGHT.sin()) * 0.5;
    let mut m = Mesh::default();
    polar(&mut m, c, r, 0., 1., 14, 96, |_, rr, a| {
        let q = vec2(rr * a.cos(), rr * a.sin());
        let glare = (-(q - spot).length_sq() / 0.12).exp() * 0.3;
        ramp(&leather, 0.48 + glare - 0.22 * smoothstep(0.8, 1., rr))
    });
    p.add(Shape::mesh(m));
    p.add(Shape::ellipse_stroke(c, r, Stroke::new(1., rgb(8, 8, 10))));
    // Stitched seam.
    let n = 72;
    for k in (0..n).step_by(2) {
        let a0 = k as f32 / n as f32 * TAU;
        let a1 = (k as f32 + 1.) / n as f32 * TAU;
        let q = |a: f32| c + vec2(r.x * 0.86 * a.cos(), r.y * 0.86 * a.sin());
        p.line_segment(
            [q(a0), q(a1)],
            Stroke::new(v.v(1.2), fade(rgb(200, 196, 200), 0.18)),
        );
    }
}

/// Highlights the zone under the pointer.
fn outline(p: &egui::Painter, v: &View, lane: usize) {
    let stroke = Stroke::new(v.v(2.).max(1.2), fade(Color32::WHITE, 0.55));
    let ring = |c: Pos2, r: Vec2| {
        p.add(Shape::ellipse_stroke(v.p(c), v.rv(r), stroke));
    };
    let cym = |cy: Cymbal, k: f32| ring(cy.c, cy.radius() * k);
    let drum = |d: Drum, k: f32| ring(d.c, d.radius() * k);
    let rect = |r: Rect| {
        p.rect_stroke(
            v.rect(r).expand(v.v(3.)),
            v.v(5.),
            stroke,
            StrokeKind::Outside,
        );
    };
    match lane {
        KICK => {
            ring(pos2(KICK_X, KICK_NEAR), vec2(KICK_R, KICK_RY) * 1.14);
            rect(KICK_PEDAL);
        }
        SNARE => drum(SNARE_D, 0.8),
        CROSS_STICK => drum(SNARE_D, 1.1),
        WIRES_OFF => {
            let r = SNARE_D.radius();
            let pts: Vec<Pos2> = (0..=32)
                .map(|j| {
                    let a = j as f32 / 32. * PI;
                    v.p(SNARE_D.c + vec2(r.x * 1.04 * a.cos(), r.y * a.sin() + SNARE_D.depth + 3.))
                })
                .collect();
            p.add(Shape::line(pts, stroke));
        }
        HAT_CLOSED => cym(HATS, HATS.bell + 0.04),
        HAT_HALF => cym(HATS, 0.66),
        HAT_OPEN => cym(HATS, 1.04),
        HAT_PEDAL => rect(HAT_PEDAL_R),
        RACK_TOM => drum(RACK_T, 1.1),
        FLOOR_TOM => drum(FLOOR_T, 1.1),
        CRASH_LEFT => cym(CRASH_L, 1.04),
        CRASH_RIGHT => cym(CRASH_R, 1.04),
        RIDE => cym(RIDE_C, 1.04),
        RIDE_BELL => cym(RIDE_C, RIDE_C.bell + 0.03),
        CHINA => cym(CHINA_C, 1.04),
        SPLASH => cym(SPLASH_C, 1.06),
        COWBELL => rect(COWBELL_R),
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_lane_has_a_reachable_zone() {
        let mut found = [false; LANE_COUNT];
        for y in TOP as i32..BOTTOM as i32 {
            for x in 0..W as i32 {
                if let Some(l) = hit(pos2(x as f32, y as f32)) {
                    found[l] = true;
                }
            }
        }
        assert!(found.iter().all(|f| *f), "{found:?}");
    }
}
