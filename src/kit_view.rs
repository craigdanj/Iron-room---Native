//! A playable drum kit: an overhead picture of the kit with clickable zones
//! mapped onto it.
//!
//! The picture is `assets/kit/overhead.png` (2752 × 1536), seen from above
//! and behind the throne. Zones are ovals and polygons in that image's pixel
//! space and scale with it. Snare (head, rim, shell), hi-hat (bell, middle,
//! edge, pedal) and ride (bow, bell) have zones for their extra
//! articulations. Hits light the piece up in its channel colour.

use std::path::Path;

use eframe::egui::{
    self, epaint::Mesh, pos2, vec2, Align2, Color32, FontId, Pos2, Rect, Sense, Shape, Stroke,
    StrokeKind, TextureFilter, TextureHandle, TextureOptions, Vec2,
};

/// Where the picture lives, relative to the assets folder.
pub const IMAGE_PATH: &str = "kit/overhead.png";
/// Size of the picture the zones below were measured on.
const IMAGE: Vec2 = vec2(2752., 1536.);
/// Height ÷ width of the picture.
pub const ASPECT: f32 = IMAGE.y / IMAGE.x;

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

/// Colour of the stage around the picture (matches its dark corners).
const STAGE: Color32 = Color32::from_rgb(5, 4, 3);

// ---------------------------------------------------------------- zones

/// An ellipse in image pixels.
#[derive(Clone, Copy)]
struct Oval {
    c: Pos2,
    r: Vec2,
}

impl Oval {
    const fn new(x: f32, y: f32, rx: f32, ry: f32) -> Self {
        Self {
            c: pos2(x, y),
            r: vec2(rx, ry),
        }
    }
    /// Normalised distance: 1 on the outline.
    fn d(&self, p: Pos2) -> f32 {
        let v = p - self.c;
        ((v.x / self.r.x).powi(2) + (v.y / self.r.y).powi(2)).sqrt()
    }
    fn scaled(&self, k: f32) -> Self {
        Self {
            c: self.c,
            r: self.r * k,
        }
    }
}

/// A drum: its head, plus the band of shell visible below it.
#[derive(Clone, Copy)]
struct Drum {
    head: Oval,
    depth: f32,
}

impl Drum {
    fn on_shell(&self, p: Pos2) -> bool {
        let u = (p.x - self.head.c.x) / self.head.r.x;
        u.abs() <= 1.
            && p.y >= self.head.c.y
            && p.y <= self.head.c.y + self.depth + self.head.r.y * (1. - u * u).sqrt()
    }
    /// Outline of the shell's lower edge, for hover.
    fn bottom_edge(&self) -> Vec<Pos2> {
        (0..=32)
            .map(|j| {
                let a = j as f32 / 32. * std::f32::consts::PI;
                self.head.c
                    + vec2(
                        self.head.r.x * a.cos(),
                        self.head.r.y * a.sin() + self.depth,
                    )
            })
            .collect()
    }
}

const CHINA_O: Oval = Oval::new(458., 437., 234., 158.);
const CRASH_L: Oval = Oval::new(930., 241., 232., 154.);
const SPLASH_O: Oval = Oval::new(1421., 248., 133., 86.);
const CRASH_R: Oval = Oval::new(1862., 241., 245., 164.);
const RIDE_O: Oval = Oval::new(2252., 557., 304., 202.);
const RIDE_BELL_O: Oval = Oval::new(2251., 512., 72., 48.);
const HATS: Oval = Oval::new(757., 698., 200., 135.);
const HAT_BELL: Oval = Oval::new(750., 662., 62., 42.);
/// Inside this fraction of the hi-hat it plays half-open, outside it open.
const HAT_MIDDLE: f32 = 0.62;

const RACK: Drum = Drum {
    head: Oval::new(1198., 485., 157., 127.),
    depth: 110.,
};
const SNARE_D: Drum = Drum {
    head: Oval::new(1123., 856., 201., 145.),
    depth: 101.,
};
const FLOOR: Drum = Drum {
    head: Oval::new(1880., 880., 222., 152.),
    depth: 261.,
};
/// Snare head centre vs rim (cross-stick), as fractions of the head.
const SNARE_CENTER: f32 = 0.78;
const SNARE_RIM: f32 = 1.08;

const KICK_HEAD: Oval = Oval::new(1466., 900., 190., 180.);
const KICK_SHELL: Rect = Rect::from_min_max(pos2(1290., 460.), pos2(1650., 760.));
const COWBELL_R: Rect = Rect::from_min_max(pos2(1478., 588.), pos2(1632., 714.));
const HAT_PEDAL_P: [Pos2; 4] = [
    pos2(820., 1208.),
    pos2(892., 1192.),
    pos2(1021., 1417.),
    pos2(949., 1438.),
];
const KICK_PEDAL_P: [Pos2; 4] = [
    pos2(1360., 1012.),
    pos2(1486., 1012.),
    pos2(1470., 1325.),
    pos2(1378., 1325.),
];

fn in_quad(q: &[Pos2; 4], p: Pos2) -> bool {
    let mut sign = 0.;
    for i in 0..4 {
        let (a, b) = (q[i], q[(i + 1) % 4]);
        let cross = (b - a).x * (p - a).y - (b - a).y * (p - a).x;
        if sign == 0. {
            sign = cross.signum();
        } else if cross.signum() != sign && cross != 0. {
            return false;
        }
    }
    true
}

/// Which lane a point in image pixels hits, front-most piece first.
fn hit(p: Pos2) -> Option<usize> {
    for (oval, lane) in [
        (CHINA_O, CHINA),
        (CRASH_L, CRASH_LEFT),
        (SPLASH_O, SPLASH),
        (CRASH_R, CRASH_RIGHT),
    ] {
        if oval.d(p) <= 1.02 {
            return Some(lane);
        }
    }
    if RIDE_BELL_O.d(p) <= 1. {
        return Some(RIDE_BELL);
    }
    if RIDE_O.d(p) <= 1.02 {
        return Some(RIDE);
    }
    if HAT_BELL.d(p) <= 1. {
        return Some(HAT_CLOSED);
    }
    let d = HATS.d(p);
    if d <= 1.02 {
        return Some(if d < HAT_MIDDLE { HAT_HALF } else { HAT_OPEN });
    }
    if in_quad(&HAT_PEDAL_P, p) {
        return Some(HAT_PEDAL);
    }
    if in_quad(&KICK_PEDAL_P, p) {
        return Some(KICK);
    }
    let d = SNARE_D.head.d(p);
    if d <= SNARE_CENTER {
        return Some(SNARE);
    }
    if d <= SNARE_RIM {
        return Some(CROSS_STICK);
    }
    if SNARE_D.on_shell(p) {
        return Some(WIRES_OFF);
    }
    for (drum, lane) in [(FLOOR, FLOOR_TOM), (RACK, RACK_TOM)] {
        if drum.head.d(p) <= 1.04 || drum.on_shell(p) {
            return Some(lane);
        }
    }
    if COWBELL_R.contains(p) {
        return Some(COWBELL);
    }
    if KICK_HEAD.d(p) <= 1.03 || KICK_SHELL.contains(p) {
        return Some(KICK);
    }
    None
}

// ---------------------------------------------------------------- loading

/// Decodes the kit picture into a mipmapped texture, so it stays smooth when
/// scaled well below its full size.
pub fn load(ctx: &egui::Context, assets: &Path) -> Result<TextureHandle, String> {
    let path = assets.join(IMAGE_PATH);
    let bytes = std::fs::read(&path).map_err(|e| format!("{}: {e}", path.display()))?;
    let image = image::load_from_memory_with_format(&bytes, image::ImageFormat::Png)
        .map_err(|e| format!("{}: {e}", path.display()))?
        .to_rgb8();
    let size = [image.width() as usize, image.height() as usize];
    if size != [IMAGE.x as usize, IMAGE.y as usize] {
        return Err(format!(
            "{} is {}×{}; the kit zones are mapped for {}×{}",
            path.display(),
            size[0],
            size[1],
            IMAGE.x,
            IMAGE.y
        ));
    }
    let color = egui::ColorImage::from_rgb(size, image.as_raw());
    let options = TextureOptions {
        mipmap_mode: Some(TextureFilter::Linear),
        ..TextureOptions::LINEAR
    };
    Ok(ctx.load_texture("kit-overhead", color, options))
}

// ---------------------------------------------------------------- show

/// Maps image pixels onto the screen.
struct View {
    origin: Pos2,
    s: f32,
}

impl View {
    fn p(&self, p: Pos2) -> Pos2 {
        self.origin + p.to_vec2() * self.s
    }
    fn oval(&self, o: Oval) -> (Pos2, Vec2) {
        (self.p(o.c), o.r * self.s)
    }
    fn back(&self, p: Pos2) -> Pos2 {
        ((p - self.origin) / self.s).to_pos2()
    }
}

/// Paints the kit and handles clicks. `lit` is a 0–1 glow per lane (recent
/// hits and live meter activity), `hint` is printed in the corner, `label`
/// names a lane for hover text and `accent` colours a lane's glow. Returns
/// the lane and velocity of a strike.
pub fn show(
    ui: &mut egui::Ui,
    texture: &TextureHandle,
    size: Vec2,
    lit: &[f32],
    hint: &str,
    label: impl Fn(usize) -> String,
    accent: impl Fn(usize) -> Color32,
) -> Option<(usize, u8)> {
    debug_assert_eq!(lit.len(), LANE_COUNT);
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    let s = (rect.width() / IMAGE.x).min(rect.height() / IMAGE.y);
    let image = Rect::from_center_size(rect.center(), IMAGE * s);
    let view = View {
        origin: image.min,
        s,
    };
    let hover = response
        .hover_pos()
        .filter(|p| image.contains(*p))
        .and_then(|p| hit(view.back(p)));
    let p = ui.painter_at(rect);

    p.rect_filled(rect, 14., STAGE);
    p.image(
        texture.id(),
        image,
        Rect::from_min_max(pos2(0., 0.), pos2(1., 1.)),
        Color32::WHITE,
    );
    fade_edges(&p, image);

    // Hits: tint the piece and glow around it in its channel colour.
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
    for (oval, lanes) in [
        (CHINA_O, &[CHINA][..]),
        (CRASH_L, &[CRASH_LEFT][..]),
        (SPLASH_O, &[SPLASH][..]),
        (CRASH_R, &[CRASH_RIGHT][..]),
        (RIDE_O, &[RIDE, RIDE_BELL][..]),
        (HATS, &[HAT_CLOSED, HAT_HALF, HAT_OPEN, HAT_PEDAL][..]),
        (RACK.head, &[RACK_TOM][..]),
        (SNARE_D.head, &[SNARE, CROSS_STICK, WIRES_OFF][..]),
        (FLOOR.head, &[FLOOR_TOM][..]),
        (KICK_HEAD, &[KICK][..]),
    ] {
        let (level, color) = glow(lanes);
        light_oval(&p, &view, oval, level, color);
    }
    for (quad, lane) in [
        (HAT_PEDAL_P, HAT_PEDAL),
        (KICK_PEDAL_P, KICK),
        (rect_quad(COWBELL_R), COWBELL),
    ] {
        let (level, color) = glow(&[lane]);
        light_quad(&p, &view, &quad, level, color);
    }

    p.text(
        rect.left_top() + vec2(14., 12.),
        Align2::LEFT_TOP,
        hint,
        FontId::proportional(10.5),
        Color32::from_rgba_unmultiplied(214, 208, 200, 140),
    );

    if let Some(lane) = hover {
        outline(&p, &view, lane);
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        if let Some(pos) = response.hover_pos() {
            tooltip(&p, rect, pos, label(lane));
        }
    }

    let pos = press_position(ui).filter(|p| image.contains(*p) && response.contains_pointer())?;
    let soft = ui.input(|i| i.modifiers.shift);
    hit(view.back(pos)).map(|lane| (lane, if soft { 55 } else { 110 }))
}

/// Where the primary button went down this frame, read from the raw events.
/// Strikes happen on press; reading the event (rather than "button held" or
/// the pointer's press origin, which egui clears on release) still catches a
/// trackpad tap whose press and release arrive in the same frame.
pub fn press_position(ui: &egui::Ui) -> Option<Pos2> {
    ui.input(|i| {
        i.events.iter().find_map(|e| match e {
            egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed: true,
                ..
            } => Some(*pos),
            _ => None,
        })
    })
}

fn rect_quad(r: Rect) -> [Pos2; 4] {
    [
        r.left_top(),
        r.right_top(),
        r.right_bottom(),
        r.left_bottom(),
    ]
}

fn with_alpha(c: Color32, a: f32) -> Color32 {
    Color32::from_rgba_unmultiplied(c.r(), c.g(), c.b(), (a.clamp(0., 1.) * 255.) as u8)
}

/// Blends the picture's edges into the stage colour.
fn fade_edges(p: &egui::Painter, image: Rect) {
    let edge = (image.width().min(image.height()) * 0.04).max(6.);
    let clear = with_alpha(STAGE, 0.);
    let mut m = Mesh::default();
    let mut band = |a: Rect, from: [Color32; 4]| {
        let i = m.vertices.len() as u32;
        m.colored_vertex(a.left_top(), from[0]);
        m.colored_vertex(a.right_top(), from[1]);
        m.colored_vertex(a.right_bottom(), from[2]);
        m.colored_vertex(a.left_bottom(), from[3]);
        m.add_triangle(i, i + 1, i + 2);
        m.add_triangle(i, i + 2, i + 3);
    };
    let (l, r, t, b) = (image.left(), image.right(), image.top(), image.bottom());
    band(
        Rect::from_min_max(pos2(l, t), pos2(l + edge, b)),
        [STAGE, clear, clear, STAGE],
    );
    band(
        Rect::from_min_max(pos2(r - edge, t), pos2(r, b)),
        [clear, STAGE, STAGE, clear],
    );
    band(
        Rect::from_min_max(pos2(l, t), pos2(r, t + edge)),
        [STAGE, STAGE, clear, clear],
    );
    band(
        Rect::from_min_max(pos2(l, b - edge), pos2(r, b)),
        [clear, clear, STAGE, STAGE],
    );
    p.add(Shape::mesh(m));
}

/// A soft coloured ring just outside an oval.
fn halo(p: &egui::Painter, c: Pos2, r: Vec2, level: f32, color: Color32) {
    let mut m = Mesh::default();
    let (rings, segs) = (5, 96);
    for i in 0..=rings {
        let k = 1. + 0.22 * i as f32 / rings as f32;
        let fade = 1. - i as f32 / rings as f32;
        for j in 0..=segs {
            let a = j as f32 / segs as f32 * std::f32::consts::TAU;
            m.colored_vertex(
                c + vec2(r.x * k * a.cos(), r.y * k * a.sin()),
                with_alpha(color, level * 0.55 * fade * fade),
            );
        }
    }
    let row = segs as u32 + 1;
    for i in 0..rings as u32 {
        for j in 0..segs as u32 {
            let a = i * row + j;
            m.add_triangle(a, a + row, a + 1);
            m.add_triangle(a + 1, a + row, a + row + 1);
        }
    }
    p.add(Shape::mesh(m));
}

fn light_oval(p: &egui::Painter, v: &View, oval: Oval, level: f32, color: Color32) {
    if level <= 0.02 {
        return;
    }
    let (c, r) = v.oval(oval);
    halo(p, c, r, level, color);
    p.add(Shape::ellipse_filled(c, r, with_alpha(color, level * 0.28)));
    p.add(Shape::ellipse_stroke(
        c,
        r,
        Stroke::new(2., with_alpha(color, level * 0.9)),
    ));
}

fn light_quad(p: &egui::Painter, v: &View, quad: &[Pos2; 4], level: f32, color: Color32) {
    if level <= 0.02 {
        return;
    }
    let pts: Vec<Pos2> = quad.iter().map(|q| v.p(*q)).collect();
    p.add(Shape::convex_polygon(
        pts,
        with_alpha(color, level * 0.4),
        Stroke::new(2., with_alpha(color, level * 0.9)),
    ));
}

/// Outlines the zone under the pointer.
fn outline(p: &egui::Painter, v: &View, lane: usize) {
    let stroke = Stroke::new(1.8, Color32::from_white_alpha(150));
    let ring = |o: Oval| {
        let (c, r) = v.oval(o);
        p.add(Shape::ellipse_stroke(c, r, stroke));
    };
    let quad = |q: &[Pos2; 4]| {
        p.add(Shape::closed_line(
            q.iter().map(|x| v.p(*x)).collect(),
            stroke,
        ));
    };
    match lane {
        KICK => {
            ring(KICK_HEAD);
            quad(&KICK_PEDAL_P);
        }
        SNARE => ring(SNARE_D.head.scaled(SNARE_CENTER)),
        CROSS_STICK => {
            ring(SNARE_D.head.scaled(SNARE_RIM));
            ring(SNARE_D.head.scaled(SNARE_CENTER));
        }
        WIRES_OFF => {
            let edge = SNARE_D.bottom_edge().into_iter().map(|q| v.p(q)).collect();
            p.add(Shape::line(edge, stroke));
        }
        HAT_CLOSED => ring(HAT_BELL),
        HAT_HALF => ring(HATS.scaled(HAT_MIDDLE)),
        HAT_OPEN => ring(HATS),
        HAT_PEDAL => quad(&HAT_PEDAL_P),
        RACK_TOM => ring(RACK.head),
        FLOOR_TOM => ring(FLOOR.head),
        CRASH_LEFT => ring(CRASH_L),
        CRASH_RIGHT => ring(CRASH_R),
        RIDE => ring(RIDE_O),
        RIDE_BELL => ring(RIDE_BELL_O),
        CHINA => ring(CHINA_O),
        SPLASH => ring(SPLASH_O),
        COWBELL => {
            p.rect_stroke(
                Rect::from_min_max(v.p(COWBELL_R.min), v.p(COWBELL_R.max)),
                3.,
                stroke,
                StrokeKind::Outside,
            );
        }
        _ => {}
    }
}

fn tooltip(p: &egui::Painter, bounds: Rect, pos: Pos2, text: String) {
    let galley = p.layout_no_wrap(text, FontId::proportional(12.), Color32::WHITE);
    let r = Align2::LEFT_BOTTOM
        .anchor_size(pos + vec2(14., -10.), galley.size())
        .expand2(vec2(8., 4.));
    let r = r.translate(vec2(
        (bounds.right() - 4. - r.right()).min(0.),
        (bounds.top() + 4. - r.top()).max(0.),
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_lane_has_a_reachable_zone() {
        let mut found = [false; LANE_COUNT];
        for y in 0..IMAGE.y as i32 {
            for x in 0..IMAGE.x as i32 {
                if let Some(l) = hit(pos2(x as f32, y as f32)) {
                    found[l] = true;
                }
            }
        }
        assert!(found.iter().all(|f| *f), "{found:?}");
    }

    #[test]
    fn zones_land_on_the_right_pieces() {
        for (p, lane) in [
            (pos2(458., 470.), CHINA),
            (pos2(930., 300.), CRASH_LEFT),
            (pos2(1421., 260.), SPLASH),
            (pos2(1862., 300.), CRASH_RIGHT),
            (pos2(2100., 620.), RIDE),
            (pos2(2251., 512.), RIDE_BELL),
            (pos2(750., 662.), HAT_CLOSED),
            (pos2(700., 720.), HAT_HALF),
            (pos2(600., 700.), HAT_OPEN),
            (pos2(920., 1310.), HAT_PEDAL),
            (pos2(1198., 485.), RACK_TOM),
            (pos2(1123., 856.), SNARE),
            (pos2(940., 856.), CROSS_STICK),
            (pos2(1123., 1050.), WIRES_OFF),
            (pos2(1880., 880.), FLOOR_TOM),
            (pos2(1880., 1200.), FLOOR_TOM),
            (pos2(1466., 950.), KICK),
            (pos2(1420., 1200.), KICK),
            (pos2(1560., 650.), COWBELL),
            (pos2(100., 1400.), usize::MAX),
        ] {
            assert_eq!(hit(p).unwrap_or(usize::MAX), lane, "at {p:?}");
        }
    }
}
