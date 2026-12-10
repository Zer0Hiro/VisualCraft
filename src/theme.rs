//! The look of the interface: one of a few design directions, each in light and dark.
//!
//! Every colour the interface uses comes from here, so a direction is one column of choices
//! rather than changes scattered over the panels. The drawing code asks `accent()`,
//! `panel_fill(dark)` and so on; what it gets depends on the theme chosen at start-up
//! (`--theme NAME`) and, for the vivid theme, on the family of the open diagram.

use eframe::egui::{self, pos2, Color32, Mesh, Pos2, Rect, Stroke};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU8, Ordering};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Theme {
    /// The look before the design ideas: neutral panels, a little teal.
    Classic,
    /// The app icon's teal, blue and amber carried through the interface.
    Brand,
    /// Floating rounded cards on a soft gradient, pastel tiles.
    Soft,
    /// Saturated colour; the bar and accents follow the open diagram's family.
    Vivid,
    /// The classic look with teal as the one accent.
    Calm,
}

impl Theme {
    pub const ALL: [Theme; 5] = [Theme::Classic, Theme::Brand, Theme::Soft, Theme::Vivid, Theme::Calm];

    pub fn name(self) -> &'static str {
        match self {
            Theme::Classic => "classic",
            Theme::Brand => "brand",
            Theme::Soft => "soft",
            Theme::Vivid => "vivid",
            Theme::Calm => "calm",
        }
    }

    pub fn parse(name: &str) -> Option<Theme> {
        let name = name.to_ascii_lowercase();
        Theme::ALL.into_iter().find(|t| t.name() == name)
    }
}

static THEME: AtomicU8 = AtomicU8::new(0);
static DARK: AtomicBool = AtomicBool::new(false);
/// The open diagram's family colour as 0xRRGGBB.
static FAMILY: AtomicU32 = AtomicU32::new(0x4f46e5);

pub fn set(theme: Theme) {
    THEME.store(Theme::ALL.iter().position(|t| *t == theme).unwrap_or(0) as u8, Ordering::Relaxed);
}

pub fn get() -> Theme {
    Theme::ALL[THEME.load(Ordering::Relaxed) as usize % Theme::ALL.len()]
}

/// Called once a frame: whether the interface is dark, and the family of the open diagram.
pub fn set_frame(dark: bool, family: &str) {
    DARK.store(dark, Ordering::Relaxed);
    let c = family_colour(family);
    FAMILY.store((c.r() as u32) << 16 | (c.g() as u32) << 8 | c.b() as u32, Ordering::Relaxed);
}

fn is_dark() -> bool {
    DARK.load(Ordering::Relaxed)
}

fn family_now() -> Color32 {
    let v = FAMILY.load(Ordering::Relaxed);
    rgb(v)
}

const fn rgb(v: u32) -> Color32 {
    Color32::from_rgb((v >> 16) as u8, (v >> 8) as u8, v as u8)
}

/// `a` moved `t` of the way towards `b`.
pub fn mix(a: Color32, b: Color32, t: f32) -> Color32 {
    let f = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    Color32::from_rgb(f(a.r(), b.r()), f(a.g(), b.g()), f(a.b(), b.b()))
}

// The icon's three colours, in a strength that carries white words (light) and a brighter one
// that reads on dark panels.
pub const TEAL: Color32 = rgb(0x0f766e);
pub const TEAL_BRIGHT: Color32 = rgb(0x2dd4bf);
pub const BLUE: Color32 = rgb(0x2563eb);
pub const BLUE_BRIGHT: Color32 = rgb(0x60a5fa);
pub const AMBER: Color32 = rgb(0xb45309);
pub const AMBER_BRIGHT: Color32 = rgb(0xfbbf24);

/// One of the icon's three colours, by number, for lines and words on the panel.
pub fn trio(i: usize, dark: bool) -> Color32 {
    match (i % 3, dark) {
        (0, false) => TEAL,
        (0, true) => TEAL_BRIGHT,
        (1, false) => BLUE,
        (1, true) => BLUE_BRIGHT,
        (_, false) => AMBER,
        (_, true) => AMBER_BRIGHT,
    }
}

/// The accent: selection outlines, links, handles, ticked boxes. Strong enough to carry white
/// words in light mode; in dark mode a brighter shade that reads on dark panels.
pub fn accent() -> Color32 {
    let dark = is_dark();
    match get() {
        Theme::Classic => TEAL,
        Theme::Brand | Theme::Calm => {
            if dark {
                TEAL_BRIGHT
            } else {
                TEAL
            }
        }
        Theme::Soft => {
            if dark {
                rgb(0x8ea8ff)
            } else {
                rgb(0x4667e0)
            }
        }
        Theme::Vivid => {
            if dark {
                mix(family_now(), Color32::WHITE, 0.38)
            } else {
                family_now()
            }
        }
    }
}

/// The accent as a fill that carries white words in both modes.
pub fn strong() -> Color32 {
    match get() {
        Theme::Vivid => family_now(),
        Theme::Soft => rgb(0x4667e0),
        _ => TEAL,
    }
}

/// The fill and the words of a small pill, as around the diagram type in the status line.
pub fn chip(dark: bool) -> Option<(Color32, Color32)> {
    match (get(), dark) {
        (Theme::Classic | Theme::Calm, _) => None,
        (Theme::Vivid, _) => Some((family_now(), Color32::WHITE)),
        (Theme::Brand, false) => Some((rgb(0xd3f3ee), rgb(0x0b5f59))),
        (Theme::Brand, true) => Some((rgb(0x143836), TEAL_BRIGHT)),
        (Theme::Soft, false) => Some((rgb(0xe3e9ff), rgb(0x3550c8))),
        (Theme::Soft, true) => Some((rgb(0x2a3157), rgb(0xb3c2ff))),
    }
}

/// The colour of a section heading's pill in the vivid theme, by its place in the sidebar.
pub fn heading_colour(i: usize) -> Color32 {
    match i % 3 {
        0 => family_now(),
        1 => rgb(0xdb2777),
        _ => rgb(0xb45309),
    }
}

/// The accent as a colour for words and thin lines on a panel.
pub fn accent_ink(dark: bool) -> Color32 {
    match get() {
        Theme::Classic => {
            if dark {
                rgb(0x5ec8bc)
            } else {
                TEAL
            }
        }
        _ => accent(),
    }
}

/// The fill and the words of the main action's button.
pub fn primary(dark: bool) -> (Color32, Color32) {
    match get() {
        Theme::Classic => (ink(dark), panel_fill(dark)),
        Theme::Brand | Theme::Calm => {
            if dark {
                (TEAL_BRIGHT, rgb(0x042f2e))
            } else {
                (TEAL, Color32::WHITE)
            }
        }
        Theme::Soft => (rgb(0x4667e0), Color32::WHITE),
        // On the coloured bar: the icon's amber.
        Theme::Vivid => (AMBER_BRIGHT, rgb(0x1f1300)),
    }
}

/// The two ends of the soft theme's gradient button.
pub fn primary_gradient() -> Option<(Color32, Color32)> {
    (get() == Theme::Soft).then_some((rgb(0x0d9488), rgb(0x4f5fe8)))
}

/// A family's colour, strong enough to carry white words.
pub fn family_colour(f: &str) -> Color32 {
    if get() == Theme::Vivid {
        return match f {
            "UML" => rgb(0x4f46e5),
            "SysML" => rgb(0x0369a1),
            "Business" => rgb(0x047857),
            "Data" => rgb(0xb45309),
            "Software Architecture" => rgb(0xdb2777),
            "Enterprise Architecture" => rgb(0x7c3aed),
            "Wireframes & UI" => rgb(0x475569),
            _ => rgb(0xdc2626),
        };
    }
    match f {
        "UML" => rgb(0x6366f1),
        "SysML" => rgb(0x0ea5e9),
        "Business" => rgb(0x10b981),
        "Data" => rgb(0xf59e0b),
        "Software Architecture" => rgb(0xec4899),
        "Enterprise Architecture" => rgb(0x8b5cf6),
        "Wireframes & UI" => rgb(0x64748b),
        _ => rgb(0xef4444),
    }
}

/// Panels: white, or a dark neutral.
pub fn panel_fill(dark: bool) -> Color32 {
    match (get(), dark) {
        (Theme::Brand, true) => rgb(0x141b22),
        (Theme::Soft, true) => rgb(0x1b1e2f),
        (Theme::Soft, false) => Color32::WHITE,
        (Theme::Vivid, true) => rgb(0x15161d),
        (_, true) => rgb(0x16191f),
        (_, false) => Color32::WHITE,
    }
}

/// The canvas behind the diagram.
pub fn canvas_fill(dark: bool) -> Color32 {
    match (get(), dark) {
        (Theme::Brand, true) => rgb(0x0c1217),
        (Theme::Brand, false) => rgb(0xf0f7f7),
        (Theme::Soft, true) => rgb(0x10121f),
        (Theme::Soft, false) => rgb(0xf1f3fd),
        (Theme::Vivid, true) => mix(rgb(0x0d0e13), family_now(), 0.07),
        (Theme::Vivid, false) => mix(rgb(0xf8f8fb), family_now(), 0.06),
        (_, true) => rgb(0x0f1115),
        (_, false) => rgb(0xf6f7f9),
    }
}

/// The two corners of the backdrop the soft theme's cards float on (top left, bottom right).
pub fn backdrop(dark: bool) -> Option<(Color32, Color32)> {
    match (get(), dark) {
        (Theme::Soft, false) => Some((rgb(0xeaf6f6), rgb(0xf3eefe))),
        (Theme::Soft, true) => Some((rgb(0x0d171c), rgb(0x161226))),
        _ => None,
    }
}

/// The colours the top bar runs through, left to right; one colour for a flat bar.
pub fn bar_fill(dark: bool) -> Vec<Color32> {
    match (get(), dark) {
        (Theme::Soft, false) => vec![rgb(0xc8f3ec), rgb(0xcfe0ff), rgb(0xe6dcff)],
        (Theme::Soft, true) => vec![rgb(0x12393b), rgb(0x1c2f63), rgb(0x34255f)],
        (Theme::Vivid, _) => vec![family_now(), mix(family_now(), rgb(0x0b1026), 0.22)],
        _ => vec![panel_fill(dark)],
    }
}

/// Whether the top bar is a strong colour that wants white words whatever the mode.
pub fn bar_is_coloured() -> bool {
    get() == Theme::Vivid
}

/// How strong a wash of white the buttons on the top bar get instead of the panel's fill
/// (0 to 255), for bars that aren't the panel's colour.
pub fn bar_wash(dark: bool) -> Option<u16> {
    match (get(), dark) {
        (Theme::Vivid, _) => Some(30),
        (Theme::Soft, false) => Some(150),
        (Theme::Soft, true) => Some(22),
        _ => None,
    }
}

/// Words on the top bar.
pub fn bar_ink(dark: bool) -> Color32 {
    if bar_is_coloured() {
        Color32::WHITE
    } else {
        ink(dark)
    }
}

/// Quieter words and lines on the top bar.
pub fn bar_muted(dark: bool) -> Color32 {
    match (get(), dark) {
        (Theme::Vivid, _) => Color32::from_rgba_unmultiplied(255, 255, 255, 200),
        (Theme::Soft, false) => rgb(0x4b5a78),
        (Theme::Soft, true) => rgb(0xb4bfdc),
        _ => muted(dark),
    }
}

/// The hairline between panels and around fields and outlined buttons.
pub fn hairline(dark: bool) -> Color32 {
    match (get(), dark) {
        (Theme::Brand, true) => rgb(0x26323b),
        (Theme::Brand, false) => rgb(0xdbe6e6),
        (Theme::Soft, true) => rgb(0x2c3048),
        (Theme::Soft, false) => rgb(0xe3e6f3),
        (_, true) => rgb(0x2d323c),
        (_, false) => rgb(0xe5e7eb),
    }
}

/// The darkest text.
pub fn ink(dark: bool) -> Color32 {
    if dark {
        rgb(0xeceef2)
    } else {
        rgb(0x111827)
    }
}

/// Secondary text: headers, labels above fields, the status line.
pub fn muted(dark: bool) -> Color32 {
    if dark {
        rgb(0x8b93a1)
    } else {
        rgb(0x6b7280)
    }
}

/// The strokes of the small pictures in the sidebar.
pub fn icon_ink(dark: bool) -> Color32 {
    if dark {
        rgb(0xbac0cc)
    } else {
        rgb(0x374151)
    }
}

/// The soft fill behind the open diagram's row and other chosen things.
pub fn row_fill(dark: bool) -> Color32 {
    match (get(), dark) {
        (Theme::Classic, true) => rgb(0x1d3030),
        (Theme::Classic, false) => rgb(0xe4eeec),
        (Theme::Brand, true) | (Theme::Calm, true) => rgb(0x143836),
        (Theme::Brand, false) | (Theme::Calm, false) => rgb(0xd3f3ee),
        (Theme::Soft, true) => rgb(0x2a3157),
        (Theme::Soft, false) => rgb(0xe3e9ff),
        (Theme::Vivid, true) => mix(panel_fill(true), family_now(), 0.38),
        (Theme::Vivid, false) => mix(Color32::WHITE, family_now(), 0.16),
    }
}

/// The dots of the canvas grid.
pub fn grid_dot(dark: bool) -> Color32 {
    match (get(), dark) {
        (Theme::Brand, true) => rgb(0x25464a),
        (Theme::Brand, false) => rgb(0xb4d4d2),
        (Theme::Soft, true) => rgb(0x343a5c),
        (Theme::Soft, false) => rgb(0xc5cbea),
        (Theme::Vivid, d) => mix(canvas_fill(d), family_now(), if d { 0.45 } else { 0.3 }),
        (_, true) => rgb(0x343a46),
        (_, false) => rgb(0xcbd0d8),
    }
}

/// How round buttons, fields and rows are.
pub fn radius() -> u8 {
    match get() {
        Theme::Soft => 10,
        Theme::Vivid => 7,
        _ => 6,
    }
}

/// Whether the side panels are rounded cards that float on the backdrop.
pub fn cards() -> bool {
    get() == Theme::Soft
}

/// The shadow under a floating card.
pub fn card_shadow(dark: bool) -> egui::Shadow {
    egui::Shadow { offset: [0, 6], blur: 22, spread: 0, color: if dark { Color32::from_black_alpha(110) } else { Color32::from_rgba_unmultiplied(60, 72, 140, 30) } }
}

/// Fills `rect` with colours that run from left to right.
pub fn paint_gradient(p: &egui::Painter, rect: Rect, stops: &[Color32]) {
    match stops {
        [] => {}
        [one] => {
            p.rect_filled(rect, 0, *one);
        }
        _ => {
            let mut mesh = Mesh::default();
            for (i, c) in stops.iter().enumerate() {
                let x = rect.left() + rect.width() * i as f32 / (stops.len() - 1) as f32;
                mesh.colored_vertex(pos2(x, rect.top()), *c);
                mesh.colored_vertex(pos2(x, rect.bottom()), *c);
                if i > 0 {
                    let k = (i as u32 - 1) * 2;
                    mesh.add_triangle(k, k + 1, k + 2);
                    mesh.add_triangle(k + 1, k + 2, k + 3);
                }
            }
            p.add(egui::Shape::mesh(mesh));
        }
    }
}

/// Fills `rect` with one colour in its top left corner running to another in its bottom right.
pub fn paint_diagonal(p: &egui::Painter, rect: Rect, from: Color32, to: Color32) {
    let mid = mix(from, to, 0.5);
    let mut mesh = Mesh::default();
    mesh.colored_vertex(rect.left_top(), from);
    mesh.colored_vertex(rect.right_top(), mid);
    mesh.colored_vertex(rect.left_bottom(), mid);
    mesh.colored_vertex(rect.right_bottom(), to);
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(1, 2, 3);
    p.add(egui::Shape::mesh(mesh));
}

/// A rounded rectangle filled with a left-to-right gradient, with soft edges.
pub fn gradient_pill(pixels_per_point: f32, rect: Rect, radius: f32, from: Color32, to: Color32) -> egui::Shape {
    let r = radius.min(rect.height() / 2.0).min(rect.width() / 2.0);
    let feather = 1.0 / pixels_per_point;
    let corners = [
        (pos2(rect.right() - r, rect.top() + r), -90.0_f32),
        (pos2(rect.right() - r, rect.bottom() - r), 0.0),
        (pos2(rect.left() + r, rect.bottom() - r), 90.0),
        (pos2(rect.left() + r, rect.top() + r), 180.0),
    ];
    const STEPS: usize = 8;
    let at = |pt: Pos2| mix(from, to, ((pt.x - rect.left()) / rect.width()).clamp(0.0, 1.0));
    let mut mesh = Mesh::default();
    mesh.colored_vertex(rect.center(), at(rect.center()));
    let n = (corners.len() * (STEPS + 1)) as u32;
    for (c, start) in corners {
        for s in 0..=STEPS {
            let a = (start + 90.0 * s as f32 / STEPS as f32).to_radians();
            let dir = egui::vec2(a.cos(), a.sin());
            let inner = c + dir * (r - feather / 2.0);
            let outer = c + dir * (r + feather / 2.0);
            mesh.colored_vertex(inner, at(inner));
            mesh.colored_vertex(outer, Color32::TRANSPARENT);
        }
    }
    for i in 0..n {
        let j = (i + 1) % n;
        let (a, b, ao, bo) = (1 + i * 2, 1 + j * 2, 2 + i * 2, 2 + j * 2);
        mesh.add_triangle(0, a, b);
        mesh.add_triangle(a, ao, b);
        mesh.add_triangle(ao, bo, b);
    }
    egui::Shape::mesh(mesh)
}

/// A thin line in the icon's three colours, as under the brand theme's top bar.
pub fn paint_trio_line(p: &egui::Painter, rect: Rect) {
    let stops = [TEAL_BRIGHT, rgb(0x3b82f6), AMBER_BRIGHT];
    let w = rect.width() / 3.0;
    for (i, c) in stops.iter().enumerate() {
        let part = Rect::from_min_max(pos2(rect.left() + w * i as f32, rect.top()), pos2(rect.left() + w * (i + 1) as f32, rect.bottom()));
        p.rect_filled(part, 0, *c);
    }
}

/// One of the icon's three shapes (square, circle, diamond) as a small bullet.
pub fn paint_bullet(p: &egui::Painter, c: Pos2, i: usize) {
    let col = match i % 3 {
        0 => TEAL_BRIGHT,
        1 => rgb(0x3b82f6),
        _ => AMBER_BRIGHT,
    };
    match i % 3 {
        0 => {
            p.rect_filled(Rect::from_center_size(c, egui::vec2(8.0, 8.0)), 2, col);
        }
        1 => {
            p.circle_filled(c, 4.5, col);
        }
        _ => {
            let d = 5.2;
            p.add(egui::Shape::convex_polygon(vec![c + egui::vec2(0.0, -d), c + egui::vec2(d, 0.0), c + egui::vec2(0.0, d), c + egui::vec2(-d, 0.0)], col, Stroke::NONE));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn luminance(c: Color32) -> f32 {
        let f = |v: u8| {
            let v = v as f32 / 255.0;
            if v <= 0.03928 {
                v / 12.92
            } else {
                ((v + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126 * f(c.r()) + 0.7152 * f(c.g()) + 0.0722 * f(c.b())
    }

    fn contrast(a: Color32, b: Color32) -> f32 {
        let (x, y) = (luminance(a), luminance(b));
        (x.max(y) + 0.05) / (x.min(y) + 0.05)
    }

    #[test]
    fn theme_names_round_trip() {
        for t in Theme::ALL {
            assert_eq!(Theme::parse(t.name()), Some(t));
        }
        assert_eq!(Theme::parse("VIVID"), Some(Theme::Vivid));
        assert_eq!(Theme::parse("nope"), None);
    }

    /// Words stay readable on what they sit on. (The classic theme is the default and the only
    /// one other tests see, so the family colours of the vivid theme are checked by value.)
    #[test]
    fn words_read_on_their_grounds() {
        for dark in [false, true] {
            assert!(contrast(ink(dark), panel_fill(dark)) > 7.0);
            assert!(contrast(muted(dark), panel_fill(dark)) > 4.0);
        }
        for strong in [TEAL, BLUE, AMBER, rgb(0x4667e0), rgb(0x4f46e5), rgb(0x0369a1), rgb(0x047857), rgb(0xdb2777), rgb(0x7c3aed), rgb(0x475569), rgb(0xdc2626)] {
            assert!(contrast(Color32::WHITE, strong) > 4.4, "{strong:?}");
        }
        for bright in [TEAL_BRIGHT, BLUE_BRIGHT, AMBER_BRIGHT, rgb(0x8ea8ff)] {
            assert!(contrast(bright, rgb(0x16191f)) > 6.0, "{bright:?}");
        }
    }
}
