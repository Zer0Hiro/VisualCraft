//! The look of the interface: rounded cards that float on a soft backdrop, pastel tiles and one
//! periwinkle accent, in light and dark.
//!
//! Every colour the interface uses comes from here, so the look is one column of choices rather
//! than changes scattered over the panels.

use eframe::egui::{self, pos2, Color32, Mesh, Rect};
use std::sync::atomic::{AtomicBool, Ordering};

static DARK: AtomicBool = AtomicBool::new(false);

/// Called once a frame: whether the interface is dark.
pub fn set_dark(dark: bool) {
    DARK.store(dark, Ordering::Relaxed);
}

const fn rgb(v: u32) -> Color32 {
    Color32::from_rgb((v >> 16) as u8, (v >> 8) as u8, v as u8)
}

/// `a` moved `t` of the way towards `b`.
pub fn mix(a: Color32, b: Color32, t: f32) -> Color32 {
    let f = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    Color32::from_rgb(f(a.r(), b.r()), f(a.g(), b.g()), f(a.b(), b.b()))
}

/// The accent as a fill that carries white words.
const STRONG: Color32 = rgb(0x4667e0);
/// The accent on dark panels.
const BRIGHT: Color32 = rgb(0x8ea8ff);

/// How round buttons, fields and rows are.
pub const RADIUS: u8 = 10;

/// The accent: selection outlines, links, handles, ticked boxes, words and thin lines on a
/// panel. Strong enough to carry white words in light mode; in dark mode a brighter shade that
/// reads on dark panels.
pub fn accent() -> Color32 {
    if DARK.load(Ordering::Relaxed) {
        BRIGHT
    } else {
        STRONG
    }
}

/// The fill and the words of a small pill, as around the diagram type in the status line.
pub fn chip(dark: bool) -> (Color32, Color32) {
    if dark {
        (rgb(0x2a3157), rgb(0xb3c2ff))
    } else {
        (rgb(0xe3e9ff), rgb(0x3550c8))
    }
}

/// The fill and the words of the main action's button: one solid colour, in both modes.
pub fn primary() -> (Color32, Color32) {
    (STRONG, Color32::WHITE)
}

/// A family's colour, for the round tile beside a diagram's name.
pub fn family_colour(f: &str) -> Color32 {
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

/// Panels and cards: white, or a dark blue-grey.
pub fn panel_fill(dark: bool) -> Color32 {
    if dark {
        rgb(0x1b1e2f)
    } else {
        Color32::WHITE
    }
}

/// What stands behind small things drawn on the canvas (handles, key caps): the backdrop's
/// middle, as one colour.
pub fn canvas_fill(dark: bool) -> Color32 {
    if dark {
        rgb(0x10121f)
    } else {
        rgb(0xf1f3fd)
    }
}

/// The two corners of the backdrop the cards float on and the canvas shows (top left, bottom
/// right).
pub fn backdrop(dark: bool) -> (Color32, Color32) {
    if dark {
        (rgb(0x0d171c), rgb(0x161226))
    } else {
        (rgb(0xeaf6f6), rgb(0xf3eefe))
    }
}

/// The colours the top bar runs through, left to right.
pub fn bar_fill(dark: bool) -> [Color32; 3] {
    if dark {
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
    if dark {
        rgb(0xb4bfdc)
    } else {
        rgb(0x4b5a78)
    }
}

/// The hairline around fields and outlined buttons.
pub fn hairline(dark: bool) -> Color32 {
    if dark {
        rgb(0x2c3048)
    } else {
        rgb(0xe3e6f3)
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
    if dark {
        rgb(0x2a3157)
    } else {
        rgb(0xe3e9ff)
    }
}

/// The dots of the canvas grid.
pub fn grid_dot(dark: bool) -> Color32 {
    if dark {
        rgb(0x343a5c)
    } else {
        rgb(0xc5cbea)
    }
}

/// The shadow under a floating card.
pub fn card_shadow(dark: bool) -> egui::Shadow {
    egui::Shadow { offset: [0, 6], blur: 22, spread: 0, color: if dark { Color32::from_black_alpha(110) } else { Color32::from_rgba_unmultiplied(60, 72, 140, 30) } }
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

    /// Words stay readable on what they sit on.
    #[test]
    fn words_read_on_their_grounds() {
        for dark in [false, true] {
            assert!(contrast(ink(dark), panel_fill(dark)) > 7.0);
            assert!(contrast(muted(dark), panel_fill(dark)) > 4.0);
            let (fill, words) = chip(dark);
            assert!(contrast(words, fill) > 4.5);
        }
        let (fill, words) = primary();
        assert!(contrast(words, fill) > 4.4);
        assert!(contrast(BRIGHT, panel_fill(true)) > 6.0);
        assert!(contrast(STRONG, panel_fill(false)) > 4.4);
    }
}
