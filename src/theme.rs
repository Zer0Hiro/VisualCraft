//! The look of the interface: rounded cards that float on a soft backdrop, pastel tiles and one
//! accent, in light and dark.
//!
//! Every colour the interface uses comes from here, so the look is one column of choices rather
//! than changes scattered over the panels. There are three looks: Mono (black, white and greys
//! only), Soft (a periwinkle accent on white and blue-grey) and Catppuccin (Latte in light mode,
//! Mocha in dark, with Mauve as the accent).

use eframe::egui::{self, pos2, Color32, Mesh, Rect};
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};

static DARK: AtomicBool = AtomicBool::new(false);
static LOOK: AtomicU8 = AtomicU8::new(0);

/// Which palette the interface wears.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, serde::Serialize, serde::Deserialize)]
pub enum Look {
    /// Black and white: neutral greys with no colour of its own.
    #[default]
    Mono,
    Soft,
    /// The Catppuccin palette: Latte when light, Mocha when dark.
    Catppuccin,
}

impl Look {
    pub const ALL: [Look; 3] = [Look::Mono, Look::Soft, Look::Catppuccin];

    pub fn label(self) -> &'static str {
        match self {
            Look::Mono => "Mono",
            Look::Soft => "Soft",
            Look::Catppuccin => "Catppuccin",
        }
    }

    /// The look named on the command line ("mono", "soft", "catppuccin").
    pub fn named(name: &str) -> Option<Look> {
        Look::ALL.into_iter().find(|l| l.label().eq_ignore_ascii_case(name))
    }
}

/// Called once a frame: whether the interface is dark.
pub fn set_dark(dark: bool) {
    DARK.store(dark, Ordering::Relaxed);
}

/// Called once a frame: which palette the interface wears.
pub fn set_look(look: Look) {
    LOOK.store(look as u8, Ordering::Relaxed);
}

fn is_dark() -> bool {
    DARK.load(Ordering::Relaxed)
}

fn mono() -> bool {
    LOOK.load(Ordering::Relaxed) == Look::Mono as u8
}

fn catppuccin() -> bool {
    LOOK.load(Ordering::Relaxed) == Look::Catppuccin as u8
}

const fn rgb(v: u32) -> Color32 {
    Color32::from_rgb((v >> 16) as u8, (v >> 8) as u8, v as u8)
}

/// `a` moved `t` of the way towards `b`.
pub fn mix(a: Color32, b: Color32, t: f32) -> Color32 {
    let f = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    Color32::from_rgb(f(a.r(), b.r()), f(a.g(), b.g()), f(a.b(), b.b()))
}

/// One flavour of Catppuccin (https://catppuccin.com/palette), as far as the interface uses it.
struct Flavour {
    pink: Color32,
    mauve: Color32,
    red: Color32,
    peach: Color32,
    yellow: Color32,
    green: Color32,
    teal: Color32,
    blue: Color32,
    lavender: Color32,
    text: Color32,
    subtext1: Color32,
    subtext0: Color32,
    overlay2: Color32,
    surface2: Color32,
    surface1: Color32,
    surface0: Color32,
    base: Color32,
    mantle: Color32,
    crust: Color32,
}

const LATTE: Flavour = Flavour {
    pink: rgb(0xea76cb),
    mauve: rgb(0x8839ef),
    red: rgb(0xd20f39),
    peach: rgb(0xfe640b),
    yellow: rgb(0xdf8e1d),
    green: rgb(0x40a02b),
    teal: rgb(0x179299),
    blue: rgb(0x1e66f5),
    lavender: rgb(0x7287fd),
    text: rgb(0x4c4f69),
    subtext1: rgb(0x5c5f77),
    subtext0: rgb(0x6c6f85),
    overlay2: rgb(0x7c7f93),
    surface2: rgb(0xacb0be),
    surface1: rgb(0xbcc0cc),
    surface0: rgb(0xccd0da),
    base: rgb(0xeff1f5),
    mantle: rgb(0xe6e9ef),
    crust: rgb(0xdce0e8),
};

const MOCHA: Flavour = Flavour {
    pink: rgb(0xf5c2e7),
    mauve: rgb(0xcba6f7),
    red: rgb(0xf38ba8),
    peach: rgb(0xfab387),
    yellow: rgb(0xf9e2af),
    green: rgb(0xa6e3a1),
    teal: rgb(0x94e2d5),
    blue: rgb(0x89b4fa),
    lavender: rgb(0xb4befe),
    text: rgb(0xcdd6f4),
    subtext1: rgb(0xbac2de),
    subtext0: rgb(0xa6adc8),
    overlay2: rgb(0x9399b2),
    surface2: rgb(0x585b70),
    surface1: rgb(0x45475a),
    surface0: rgb(0x313244),
    base: rgb(0x1e1e2e),
    mantle: rgb(0x181825),
    crust: rgb(0x11111b),
};

/// The Catppuccin flavour of a mode: Mocha when dark, Latte when light.
const fn flavour(dark: bool) -> &'static Flavour {
    if dark {
        &MOCHA
    } else {
        &LATTE
    }
}

/// Soft's colour for the mode, from its light and its dark one.
const fn soft(dark: bool, light: u32, night: u32) -> Color32 {
    rgb(if dark { night } else { light })
}

/// Mono's grey for the mode, from its light and its dark one.
const fn grey(dark: bool, light: u32, night: u32) -> Color32 {
    rgb(if dark { night } else { light })
}

/// Soft's accent as a fill that carries white words.
const STRONG: Color32 = rgb(0x4667e0);
/// Soft's accent on dark panels.
const BRIGHT: Color32 = rgb(0x8ea8ff);

/// How round buttons, fields and rows are.
pub const RADIUS: u8 = 10;

/// The accent: selection outlines, handles, ticked boxes, words and thin lines on a panel.
/// Strong enough to carry light words in light mode; in dark mode a brighter shade that reads on
/// dark panels. Catppuccin's is Mauve.
pub fn accent() -> Color32 {
    if mono() {
        return grey(is_dark(), 0x161616, 0xffffff);
    }
    let dark = is_dark();
    if catppuccin() {
        flavour(dark).mauve
    } else if dark {
        BRIGHT
    } else {
        STRONG
    }
}

/// Links in running text: the accent, or Catppuccin's Blue, which reads as a link.
pub fn link() -> Color32 {
    if catppuccin() {
        flavour(is_dark()).blue
    } else {
        accent()
    }
}

/// What is drawn on a fill of the accent, as the tick of a ticked box.
pub fn on_accent(dark: bool) -> Color32 {
    if mono() {
        return grey(dark, 0xffffff, 0x141414);
    }
    if catppuccin() {
        let f = flavour(dark);
        if dark { f.crust } else { f.base }
    } else if dark {
        rgb(0x0a101c)
    } else {
        Color32::WHITE
    }
}

/// The fill and the words of a small pill, as around the diagram type in the status line.
pub fn chip(dark: bool) -> (Color32, Color32) {
    if mono() {
        return (grey(dark, 0xe8e8e8, 0x343434), grey(dark, 0x1f1f1f, 0xececec));
    }
    if catppuccin() {
        let f = flavour(dark);
        (row_fill(dark), mix(f.mauve, f.text, if dark { 0.15 } else { 0.6 }))
    } else if dark {
        (rgb(0x2a3157), rgb(0xb3c2ff))
    } else {
        (rgb(0xe3e9ff), rgb(0x3550c8))
    }
}

/// The fill and the words of the main action's button: one solid colour, in both modes.
pub fn primary() -> (Color32, Color32) {
    if mono() {
        let dark = is_dark();
        return (grey(dark, 0x161616, 0xf4f4f4), grey(dark, 0xffffff, 0x141414));
    }
    if catppuccin() {
        let dark = is_dark();
        (flavour(dark).mauve, on_accent(dark))
    } else {
        (STRONG, Color32::WHITE)
    }
}

/// What the main action's button leans towards under the pointer.
pub fn primary_lift() -> Color32 {
    if mono() {
        primary().1
    } else {
        Color32::WHITE
    }
}

/// The round tile behind a diagram type's picture and the picture's lines, from its family's
/// colour. Mono has no tile: the picture is a plain line drawing.
pub fn kind_tile(family: Color32, dark: bool) -> Option<(Color32, Color32)> {
    if mono() {
        return None;
    }
    let line = if dark { mix(family, Color32::WHITE, 0.45) } else { mix(family, Color32::BLACK, 0.22) };
    Some((mix(panel_fill(dark), family, if dark { 0.3 } else { 0.2 }), line))
}

/// The colours of the app's mark: the square, the circle, where those two overlap, the diamond,
/// the diamond on the square, the diamond on the circle, and where all three meet. Mono's are
/// the bar's ink at different strengths, darker where shapes overlap.
pub fn logo(dark: bool) -> [Color32; 7] {
    if mono() {
        let (ground, ink) = (bar_fill(dark)[0], ink(dark));
        [0.55, 0.8, 0.36, 1.0, 0.26, 0.44, 0.16].map(|strength| mix(ground, ink, strength))
    } else {
        [0x2dd4bf, 0x3b82f6, 0x0e7490, 0xfbbf24, 0x0f766e, 0x1e40af, 0x134e4a].map(rgb)
    }
}

/// A family's colour, for the round tile beside a diagram's name. Mono's is one grey.
pub fn family_colour(f: &str) -> Color32 {
    if mono() {
        return grey(is_dark(), 0x6e6e6e, 0x9a9a9a);
    }
    if catppuccin() {
        let c = flavour(is_dark());
        return match f {
            "UML" => c.blue,
            "SysML" => c.teal,
            "Business" => c.green,
            "Data" => c.peach,
            "Software Architecture" => c.pink,
            "Enterprise Architecture" => c.mauve,
            "Wireframes & UI" => c.yellow,
            _ => c.red,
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

/// Panels and cards: white, or a dark blue-grey; Catppuccin's Base.
pub fn panel_fill(dark: bool) -> Color32 {
    if mono() {
        return grey(dark, 0xffffff, 0x202020);
    }
    if catppuccin() {
        flavour(dark).base
    } else if dark {
        rgb(0x1b1e2f)
    } else {
        Color32::WHITE
    }
}

/// What stands behind small things drawn on the canvas (handles, key caps): the backdrop's
/// middle, as one colour.
pub fn canvas_fill(dark: bool) -> Color32 {
    if mono() {
        return grey(dark, 0xf3f3f3, 0x181818);
    }
    if catppuccin() {
        let (from, to) = backdrop(dark);
        mix(from, to, 0.5)
    } else {
        soft(dark, 0xf1f3fd, 0x10121f)
    }
}

/// The two corners of the backdrop the cards float on and the canvas shows (top left, bottom
/// right). Catppuccin's runs from Mantle to Crust.
pub fn backdrop(dark: bool) -> (Color32, Color32) {
    if mono() {
        return (canvas_fill(dark), canvas_fill(dark));
    }
    if catppuccin() {
        let f = flavour(dark);
        (f.mantle, f.crust)
    } else if dark {
        (rgb(0x0d171c), rgb(0x161226))
    } else {
        (rgb(0xeaf6f6), rgb(0xf3eefe))
    }
}

/// The colours the top bar runs through, left to right. Catppuccin's is its darkest ground with
/// a faint wash of Blue, Lavender and Mauve.
pub fn bar_fill(dark: bool) -> [Color32; 3] {
    if mono() {
        return [canvas_fill(dark); 3];
    }
    if catppuccin() {
        let f = flavour(dark);
        let ground = if dark { f.mantle } else { f.crust };
        [mix(ground, f.blue, 0.08), mix(ground, f.lavender, 0.11), mix(ground, f.mauve, 0.14)]
    } else if dark {
        [rgb(0x12393b), rgb(0x1c2f63), rgb(0x34255f)]
    } else {
        [rgb(0xc8f3ec), rgb(0xcfe0ff), rgb(0xe6dcff)]
    }
}

/// How strong a wash of white the buttons on the top bar get instead of the panel's fill
/// (0 to 255).
pub fn bar_wash(dark: bool) -> u16 {
    if dark {
        22
    } else {
        150
    }
}

/// Quieter words and lines on the top bar.
pub fn bar_muted(dark: bool) -> Color32 {
    if mono() {
        return grey(dark, 0x5c5c5c, 0xa8a8a8);
    }
    if catppuccin() {
        flavour(dark).subtext0
    } else {
        soft(dark, 0x4b5a78, 0xb4bfdc)
    }
}

/// The hairline around fields and outlined buttons.
pub fn hairline(dark: bool) -> Color32 {
    if mono() {
        return grey(dark, 0xe2e2e2, 0x333333);
    }
    if catppuccin() {
        flavour(dark).surface0
    } else {
        soft(dark, 0xe3e6f3, 0x2c3048)
    }
}

/// The stronger line around a button under the pointer and around a chosen cell.
pub fn edge(dark: bool) -> Color32 {
    if mono() {
        return grey(dark, 0xc6c6c6, 0x505050);
    }
    if catppuccin() {
        flavour(dark).surface2
    } else {
        soft(dark, 0xd1d5db, 0x464d5b)
    }
}

/// The fill of a button or a row under the pointer.
pub fn hover_fill(dark: bool) -> Color32 {
    if mono() {
        return grey(dark, 0xededed, 0x2e2e2e);
    }
    if catppuccin() {
        let f = flavour(dark);
        if dark { f.surface0 } else { mix(f.surface0, f.base, 0.35) }
    } else {
        // Hovering leans a little towards the accent.
        mix(soft(dark, 0xf3f4f6, 0x22262f), accent(), if dark { 0.10 } else { 0.07 })
    }
}

/// The ground of a field you type in.
pub fn field_fill(dark: bool) -> Color32 {
    if mono() {
        return grey(dark, 0xf6f6f6, 0x2a2a2a);
    }
    if catppuccin() {
        flavour(dark).mantle
    } else {
        soft(dark, 0xffffff, 0x0f1115)
    }
}

/// The darkest text.
pub fn ink(dark: bool) -> Color32 {
    if mono() {
        return grey(dark, 0x141414, 0xf2f2f2);
    }
    if catppuccin() {
        flavour(dark).text
    } else {
        soft(dark, 0x111827, 0xeceef2)
    }
}

/// Running text that is no control: a little quieter than the darkest.
pub fn body_ink(dark: bool) -> Color32 {
    if mono() {
        return grey(dark, 0x262626, 0xd9d9d9);
    }
    if catppuccin() {
        flavour(dark).text
    } else {
        soft(dark, 0x1f2937, 0xd6dae2)
    }
}

/// Secondary text: headers, labels above fields, the status line.
pub fn muted(dark: bool) -> Color32 {
    if mono() {
        return grey(dark, 0x6b6b6b, 0x9c9c9c);
    }
    if catppuccin() {
        flavour(dark).subtext0
    } else {
        soft(dark, 0x6b7280, 0x8b93a1)
    }
}

/// The strokes of the small pictures in the sidebar.
pub fn icon_ink(dark: bool) -> Color32 {
    if mono() {
        return grey(dark, 0x3b3b3b, 0xc4c4c4);
    }
    if catppuccin() {
        flavour(dark).subtext1
    } else {
        soft(dark, 0x374151, 0xbac0cc)
    }
}

/// The soft fill behind the open diagram's row and other chosen things.
pub fn row_fill(dark: bool) -> Color32 {
    if mono() {
        return grey(dark, 0xe7e7e7, 0x383838);
    }
    if catppuccin() {
        let f = flavour(dark);
        if dark { mix(f.surface0, f.mauve, 0.16) } else { mix(f.base, f.mauve, 0.16) }
    } else {
        soft(dark, 0xe3e9ff, 0x2a3157)
    }
}

/// The dots of the canvas grid.
pub fn grid_dot(dark: bool) -> Color32 {
    if mono() {
        return grey(dark, 0xcdcdcd, 0x343434);
    }
    if catppuccin() {
        let f = flavour(dark);
        if dark { f.surface1 } else { f.surface2 }
    } else {
        soft(dark, 0xc5cbea, 0x343a5c)
    }
}

/// Words and marks that say something went wrong.
pub fn danger(dark: bool) -> Color32 {
    if catppuccin() {
        flavour(dark).red
    } else {
        soft(dark, 0xdc2626, 0xf87171)
    }
}

/// The message that pops up over the canvas: its fill, the fill of its button, and its words.
pub fn toast(dark: bool) -> (Color32, Color32, Color32) {
    if mono() {
        return (grey(dark, 0x1a1a1a, 0x2e2e2e), grey(dark, 0x3a3a3a, 0x474747), Color32::WHITE);
    }
    if catppuccin() {
        let f = flavour(dark);
        if dark { (f.surface0, f.surface1, f.text) } else { (f.text, f.subtext0, f.base) }
    } else if dark {
        (rgb(0x262b35), rgb(0x3e4452), Color32::WHITE)
    } else {
        (rgb(0x181d27), rgb(0x373e4c), Color32::WHITE)
    }
}

/// The overview in the canvas corner: its fill, its border, its lines and a plain shape's fill.
pub fn minimap(dark: bool) -> (Color32, Color32, Color32, Color32) {
    let glass = |c: Color32, a: u8| Color32::from_rgba_unmultiplied(c.r(), c.g(), c.b(), a);
    if mono() {
        (glass(panel_fill(dark), 232), grey(dark, 0xd9d9d9, 0x3a3a3a), grey(dark, 0x555555, 0x9c9c9c), grey(dark, 0xe5e5e5, 0x3a3a3a))
    } else if catppuccin() {
        let f = flavour(dark);
        (glass(if dark { f.mantle } else { f.base }, 232), f.surface0, f.overlay2, if dark { f.surface1 } else { f.surface0 })
    } else if dark {
        (glass(rgb(0x1b1f27), 232), rgb(0x3a404d), rgb(0x94a3b8), rgb(0x333c4d))
    } else {
        (glass(Color32::WHITE, 228), rgb(0xd6dae1), rgb(0x475569), rgb(0xe2e8f0))
    }
}

/// The glass the side cards are made of: the panel's colour, let through a little so what lies
/// under a card shows as a soft shape.
pub fn glass_fill(dark: bool) -> Color32 {
    let c = panel_fill(dark);
    // Mono's cards are nearly solid, with only a hint of what lies under them.
    let alpha = match (mono(), dark) {
        (true, true) => 206,
        (true, false) => 214,
        (false, true) => 180,
        (false, false) => 194,
    };
    Color32::from_rgba_unmultiplied(c.r(), c.g(), c.b(), alpha)
}

/// The thin light line around a pane of glass.
pub fn glass_rim(dark: bool) -> Color32 {
    Color32::from_rgba_unmultiplied(255, 255, 255, if dark { 30 } else { 215 })
}

/// The light that falls on the top of a glass card and fades out below it (0 to 255).
pub fn glass_sheen(dark: bool) -> u8 {
    if dark {
        14
    } else {
        70
    }
}

/// The inside of a shape's small picture in the list: a tint of the accent, or in Mono the card.
pub fn picture_fill(dark: bool) -> Color32 {
    if mono() {
        panel_fill(dark)
    } else {
        mix(panel_fill(dark), accent(), if dark { 0.3 } else { 0.2 })
    }
}

/// What a card's glass lies on, under the softened shapes.
pub fn glass_ground(dark: bool) -> Color32 {
    canvas_fill(dark)
}

/// How far (in points) the shapes under a glass card are smeared, and in how many faint copies.
pub const GLASS_BLUR: f32 = 11.0;
pub const GLASS_COPIES: usize = 36;

/// How strongly one of those copies is drawn. Dark glass lets less through: shapes are mostly
/// bright, and the words on the card are light too.
pub fn glass_copy(dark: bool) -> f32 {
    if dark {
        0.026
    } else {
        0.048
    }
}

/// How much of a shape under glass is left once all its copies lie on each other (0 to 1).
#[cfg(test)]
fn glass_shows(dark: bool) -> f32 {
    1.0 - (1.0 - glass_copy(dark)).powi(GLASS_COPIES as i32)
}

/// A button or a row under the pointer, as a pane of clear glass: a faint see-through tint with
/// no edge around it.
pub fn glass_hover(dark: bool) -> Color32 {
    let glass = |c: Color32, a: u8| Color32::from_rgba_unmultiplied(c.r(), c.g(), c.b(), a);
    if dark {
        let light = if catppuccin() { flavour(true).text } else { Color32::WHITE };
        glass(mix(light, accent(), 0.25), 18)
    } else {
        let tint = if mono() {
            Color32::BLACK
        } else if catppuccin() {
            flavour(false).mauve
        } else {
            STRONG
        };
        glass(tint, 14)
    }
}

/// `top` laid over `under`, as one solid colour.
pub fn over(top: Color32, under: Color32) -> Color32 {
    let [r, g, b, a] = top.to_srgba_unmultiplied();
    mix(under, Color32::from_rgb(r, g, b), a as f32 / 255.0)
}

/// The shadow under a floating card.
pub fn card_shadow(dark: bool) -> egui::Shadow {
    let color = if dark {
        Color32::from_black_alpha(110)
    } else if mono() {
        Color32::from_black_alpha(26)
    } else if catppuccin() {
        Color32::from_rgba_unmultiplied(76, 79, 105, 34)
    } else {
        Color32::from_rgba_unmultiplied(60, 72, 140, 30)
    };
    egui::Shadow { offset: [0, 6], blur: 22, spread: 0, color }
}

/// Fills `rect` with colours that run from left to right.
pub fn paint_gradient(p: &egui::Painter, rect: Rect, stops: &[Color32]) {
    let mut mesh = Mesh::default();
    for (i, c) in stops.iter().enumerate() {
        let x = rect.left() + rect.width() * i as f32 / (stops.len().max(2) - 1) as f32;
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

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    /// The look and the mode are shared by the whole program, so tests that change them take
    /// turns instead of running at the same time.
    static SWITCHING: Mutex<()> = Mutex::new(());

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

    /// Words stay readable on what they sit on, in both looks.
    #[test]
    fn words_read_on_their_grounds() {
        let _turn = SWITCHING.lock().unwrap_or_else(|e| e.into_inner());
        for look in Look::ALL {
            set_look(look);
            // Catppuccin's own Text on Base is a little softer than Soft's ink on white.
            let floor = if look == Look::Catppuccin { 6.5 } else { 7.0 };
            for dark in [false, true] {
                set_dark(dark);
                assert!(contrast(ink(dark), panel_fill(dark)) > floor, "{look:?} ink");
                assert!(contrast(muted(dark), panel_fill(dark)) > 4.0, "{look:?} muted");
                let (fill, words) = chip(dark);
                assert!(contrast(words, fill) > 4.5, "{look:?} chip");
                let (fill, words) = primary();
                assert!(contrast(words, fill) > 4.4, "{look:?} primary");
                assert!(contrast(accent(), panel_fill(dark)) > if dark { 6.0 } else { 4.4 }, "{look:?} accent");
                assert!(contrast(on_accent(dark), accent()) > 4.4, "{look:?} tick");
                let (fill, _, words) = toast(dark);
                assert!(contrast(words, fill) > 4.5, "{look:?} toast");
            }
        }
        set_look(Look::default());
        set_dark(false);
    }

    /// Words on a glass card stay readable, whatever lies under the glass: a shape in a strong
    /// colour, a dark outline, or white.
    #[test]
    fn words_read_on_glass() {
        let _turn = SWITCHING.lock().unwrap_or_else(|e| e.into_inner());
        for look in Look::ALL {
            set_look(look);
            for dark in [false, true] {
                set_dark(dark);
                for under in [rgb(0x7dd3fc), rgb(0x334155), rgb(0xfef9c3), Color32::WHITE, glass_ground(dark)] {
                    // The glass lies on the softened shapes, which never cover their ground fully.
                    let soft = mix(glass_ground(dark), under, glass_shows(dark));
                    let ground = over(glass_fill(dark), soft);
                    assert!(contrast(ink(dark), ground) > 4.5, "{look:?} {dark} ink on glass over {under:?}");
                    assert!(contrast(muted(dark), ground) > 3.0, "{look:?} {dark} muted on glass over {under:?}");
                    let lit = over(glass_hover(dark), ground);
                    assert!(contrast(ink(dark), lit) > 4.0, "{look:?} {dark} ink on a lit button over {under:?}");
                }
            }
        }
        set_look(Look::default());
        set_dark(false);
    }

    /// Mono's interface has no colour at all: every one of its choices is a grey.
    #[test]
    fn mono_is_grey() {
        let _turn = SWITCHING.lock().unwrap_or_else(|e| e.into_inner());
        set_look(Look::Mono);
        for dark in [false, true] {
            set_dark(dark);
            let (chip_fill, chip_words) = chip(dark);
            let (main_fill, main_words) = primary();
            let (toast_fill, toast_button, toast_words) = toast(dark);
            let (map_fill, map_border, map_ink, map_paper) = minimap(dark);
            let (from, to) = backdrop(dark);
            let mut all = vec![accent(), link(), on_accent(dark), chip_fill, chip_words, main_fill, main_words, primary_lift(), family_colour("UML"), panel_fill(dark), canvas_fill(dark), from, to];
            all.extend([bar_muted(dark), hairline(dark), edge(dark), hover_fill(dark), field_fill(dark), ink(dark), body_ink(dark), muted(dark), icon_ink(dark), row_fill(dark), grid_dot(dark)]);
            all.extend([toast_fill, toast_button, toast_words, map_fill, map_border, map_ink, map_paper, glass_fill(dark), glass_rim(dark), picture_fill(dark), glass_hover(dark), card_shadow(dark).color]);
            all.extend(bar_fill(dark));
            all.extend(logo(dark));
            for c in all {
                assert!(c.r() == c.g() && c.g() == c.b(), "{dark} {c:?}");
            }
            assert!(kind_tile(family_colour("UML"), dark).is_none());
        }
        set_look(Look::default());
        set_dark(false);
    }

    /// A look is found by its name, in any case.
    #[test]
    fn looks_have_names() {
        assert_eq!(Look::named("CATPPUCCIN"), Some(Look::Catppuccin));
        assert_eq!(Look::named("soft"), Some(Look::Soft));
        assert_eq!(Look::named("Mono"), Some(Look::Mono));
        assert_eq!(Look::default(), Look::Mono);
        assert_eq!(Look::named("neon"), None);
    }
}
