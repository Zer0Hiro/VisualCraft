//! The minimap: the whole diagram in miniature in the canvas corner, with a frame around the part
//! on screen. Click it or drag the frame to go there. It shows only while part of the diagram
//! is out of view.

use crate::catalog::Catalog;
use crate::model::Diagram;
use crate::render::{self, View};
use eframe::egui::{self, vec2, Color32, CornerRadius, Pos2, Rect, Sense, Stroke, StrokeKind, Vec2};
use std::collections::HashMap;

/// The same teal as the selection.
/// The most room the miniature takes, in screen points.
const MAX_SIZE: Vec2 = vec2(208.0, 140.0);
/// A long thin diagram still gets a panel at least this big.
const MIN_SIZE: Vec2 = vec2(112.0, 76.0);
/// Between the panel's edge and the miniature.
const PAD: f32 = 7.0;
/// Between the panel and the canvas corner.
const MARGIN: f32 = 14.0;
const RADIUS: u8 = 10;
/// Past this many shapes the miniature drops outlines and connectors to stay cheap.
const SIMPLE_OVER: usize = 1500;
/// Below this many minimap pixels per diagram unit, shapes lose their outlines, as the reference
/// app's overview stops painting details when its scale reaches 0.05. Connectors always stay.
const DETAIL_SCALE: f32 = 0.05;

/// The mapping between the diagram (the "world") and the miniature on screen: the world scaled
/// to fit `area`, centred in it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Map {
    pub area: Rect,
    pub world: Rect,
    scale: f32,
    /// Where the world's top left corner lands on screen.
    origin: Pos2,
}

impl Map {
    pub fn new(area: Rect, world: Rect) -> Map {
        let scale = (area.width() / world.width().max(1.0)).min(area.height() / world.height().max(1.0));
        let origin = area.center() - world.size() * scale / 2.0;
        Map { area, world, scale, origin }
    }
    pub fn to_map(&self, p: Pos2) -> Pos2 {
        self.origin + (p - self.world.min) * self.scale
    }
    pub fn to_world(&self, p: Pos2) -> Pos2 {
        self.world.min + (p - self.origin) / self.scale
    }
    pub fn rect_to_map(&self, r: Rect) -> Rect {
        Rect::from_min_max(self.to_map(r.min), self.to_map(r.max))
    }
}

/// The part of the diagram the canvas shows.
pub fn visible(canvas: Rect, view: &View) -> Rect {
    Rect::from_min_max(view.to_diagram(canvas.min), view.to_diagram(canvas.max))
}

/// What the miniature covers: every shape with a little air around, and the part on screen even
/// when that has been scrolled off the diagram.
pub fn world(bounds: Rect, visible: Rect) -> Rect {
    bounds.expand(bounds.size().max_elem() * 0.04 + 8.0).union(visible)
}

/// The panel's size for a world of this size: as big as allowed in one direction, and shaped
/// like the world within limits.
pub fn panel_size(world: Vec2) -> Vec2 {
    let inner = MAX_SIZE - Vec2::splat(2.0 * PAD);
    let scale = (inner.x / world.x.max(1.0)).min(inner.y / world.y.max(1.0));
    (world * scale + Vec2::splat(2.0 * PAD)).max(MIN_SIZE).min(MAX_SIZE)
}

/// The pan that puts the diagram point `centre` in the middle of a canvas of this size.
pub fn pan_to(centre: Pos2, canvas: Vec2, zoom: f32) -> Vec2 {
    canvas / 2.0 - centre.to_vec2() * zoom
}

/// What the pointer did on the minimap this frame.
#[derive(Default)]
pub struct Output {
    /// The pointer is on the minimap: the canvas beneath should ignore it.
    pub over: bool,
    /// The diagram point to bring to the middle of the canvas.
    pub centre: Option<Pos2>,
    /// `centre` comes from a press away from the frame, not from dragging it: a jump.
    pub jump: bool,
}

#[derive(Default)]
pub struct Minimap {
    /// While the pointer is held on the minimap: the world as it was when pressed (so the
    /// miniature keeps its scale while the view moves), and where in the frame it was grabbed.
    drag: Option<(Rect, Vec2)>,
    /// Where it shows this frame, if it does.
    shown: Option<Map>,
}

impl Minimap {
    /// Place the minimap and take its clicks and drags. Call before the canvas reads its input,
    /// and `paint` after everything else on the canvas is drawn.
    pub fn interact(&mut self, ui: &egui::Ui, canvas: Rect, view: &View, bounds: Option<Rect>) -> Output {
        self.shown = None;
        let seen = visible(canvas, view);
        let room = canvas.width() >= MAX_SIZE.x * 2.0 && canvas.height() >= MAX_SIZE.y * 2.0;
        let Some(bounds) = bounds.filter(|b| room && (self.drag.is_some() || !seen.contains_rect(*b))) else {
            self.drag = None;
            return Output::default();
        };
        let world = self.drag.map_or_else(|| world(bounds, seen), |(w, _)| w);
        let size = panel_size(world.size());
        let panel = Rect::from_min_size(canvas.max - Vec2::splat(MARGIN) - size, size);
        let map = Map::new(panel.shrink(PAD), world);
        self.shown = Some(map);

        let resp = ui.interact(panel, egui::Id::unique("minimap"), Sense::click_and_drag());
        let mut out = Output { over: resp.hovered() || resp.is_pointer_button_down_on(), centre: None, jump: false };
        match resp.interact_pointer_pos().filter(|_| resp.is_pointer_button_down_on()) {
            Some(p) => {
                let at = map.to_world(map.area.clamp(p));
                // Pressing inside the frame drags it from where it was taken; pressing elsewhere
                // brings the frame's middle there.
                out.jump = self.drag.is_none() && !seen.contains(at);
                let (_, grab) = *self.drag.get_or_insert_with(|| (world, if seen.contains(at) { at - seen.center() } else { Vec2::ZERO }));
                out.centre = Some(at - grab);
                ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
            }
            None => {
                self.drag = None;
                if resp.hovered() {
                    ui.ctx().set_cursor_icon(egui::CursorIcon::Grab);
                }
            }
        }
        out
    }

    pub fn paint(&self, painter: &egui::Painter, canvas: Rect, view: &View, diagram: &Diagram, cat: &Catalog, dark: bool) {
        let Some(map) = self.shown else { return };
        let panel = map.area.expand(PAD);
        let radius = CornerRadius::same(RADIUS);
        let (fill, border, ink, shade) = if dark {
            (Color32::from_rgba_unmultiplied(27, 31, 39, 232), Color32::from_rgb(58, 64, 77), Color32::from_rgb(148, 163, 184), 120)
        } else {
            (Color32::from_rgba_unmultiplied(255, 255, 255, 228), Color32::from_rgb(214, 218, 225), Color32::from_rgb(71, 85, 105), 34)
        };
        let shadow = egui::epaint::Shadow { offset: [0, 5], blur: 18, spread: 0, color: Color32::from_black_alpha(shade) };
        painter.add(shadow.as_shape(panel, radius));
        painter.rect(panel, radius, fill, Stroke::new(1.0, border), StrokeKind::Inside);

        let inside = painter.with_clip_rect(panel.shrink(2.0).intersect(painter.clip_rect()));
        let simple = diagram.nodes.len() > SIMPLE_OVER;
        let detailed = !simple && map.scale > DETAIL_SCALE;
        if !simple {
            // The same routes as on the canvas, in the diagram's connector style.
            let line = Stroke::new(1.0, ink.gamma_multiply(0.45));
            for e in &diagram.edges {
                if let Some(path) = render::edge_path(diagram, e, cat) {
                    inside.add(egui::Shape::line(path.into_iter().map(|p| map.to_map(p)).collect(), line));
                }
            }
        }
        let outline = Stroke::new(if detailed { 0.75 } else { 0.0 }, ink.gamma_multiply(0.75));
        let paper = if dark { Color32::from_rgb(51, 60, 77) } else { Color32::from_rgb(226, 232, 240) };
        let mut kinds: HashMap<&str, Color32> = HashMap::new();
        for n in &diagram.nodes {
            let r = map.rect_to_map(n.rect());
            // Even the smallest shape stays a visible speck.
            let r = Rect::from_center_size(r.center(), r.size().max(Vec2::splat(2.0)));
            // One look in the catalog per kind of shape, not per shape.
            let kind = *kinds.entry(n.elem.as_str()).or_insert_with(|| cat.spec(&n.elem).fill);
            let own = n.fill.map_or(kind, |_| render::node_fill(n, &cat.spec(&n.elem)));
            let colour = if own.a() < 60 { paper.gamma_multiply(0.5) } else { own };
            inside.rect(r, 1.0, colour, outline, StrokeKind::Inside);
        }

        // The part on screen: a teal frame, lightly tinted, kept inside the panel.
        let frame = map.rect_to_map(visible(canvas, view)).intersect(panel.shrink(2.5));
        if frame.is_positive() {
            painter.rect(frame, 2.5, crate::theme::accent().gamma_multiply(if dark { 0.22 } else { 0.10 }), Stroke::new(1.5, crate::theme::accent()), StrokeKind::Inside);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui::pos2;

    fn r(x: f32, y: f32, w: f32, h: f32) -> Rect {
        Rect::from_min_size(pos2(x, y), vec2(w, h))
    }
    fn near(a: Pos2, b: Pos2) -> bool {
        (a - b).length() < 0.01
    }

    #[test]
    fn the_world_is_fitted_and_centred_in_the_map() {
        // A world twice as wide as tall in a square area: fitted by width, centred down.
        let map = Map::new(r(1000.0, 500.0, 100.0, 100.0), r(-200.0, 100.0, 400.0, 200.0));
        assert!(near(map.to_map(pos2(-200.0, 100.0)), pos2(1000.0, 525.0)));
        assert!(near(map.to_map(pos2(200.0, 300.0)), pos2(1100.0, 575.0)));
        assert!(near(map.to_map(pos2(0.0, 200.0)), pos2(1050.0, 550.0)));
        // And back again.
        for p in [pos2(-200.0, 100.0), pos2(37.0, 251.0), pos2(200.0, 300.0)] {
            assert!(near(map.to_world(map.to_map(p)), p));
        }
        assert!(near(map.to_world(pos2(1025.0, 550.0)), pos2(-100.0, 200.0)));
        let small = map.rect_to_map(r(0.0, 200.0, 40.0, 20.0));
        assert!(near(small.min, pos2(1050.0, 550.0)) && near(small.max, pos2(1060.0, 555.0)));
    }

    #[test]
    fn the_world_holds_the_diagram_and_the_part_on_screen() {
        let bounds = r(0.0, 0.0, 1000.0, 500.0);
        let w = world(bounds, r(400.0, 100.0, 200.0, 100.0));
        assert_eq!(w, bounds.expand(48.0));
        // Scrolled off to the right, the world grows to keep the frame in the miniature.
        let off = r(1500.0, 200.0, 300.0, 200.0);
        let w = world(bounds, off);
        assert!(w.contains_rect(off) && w.contains_rect(bounds));
        assert_eq!(w.max.x, 1800.0);
    }

    #[test]
    fn the_panel_takes_the_worlds_shape_within_limits() {
        // Wide: full width, lower than the most allowed.
        let wide = panel_size(vec2(2000.0, 1000.0));
        assert_eq!(wide.x, MAX_SIZE.x);
        assert!((wide.y - (97.0 + 14.0)).abs() < 0.01);
        // Tall: full height, narrower.
        let tall = panel_size(vec2(600.0, 1260.0));
        assert_eq!(tall.y, MAX_SIZE.y);
        assert!((tall.x - MIN_SIZE.x).abs() < 0.01, "a tall diagram keeps the smallest width");
        // A very long strip keeps a usable height.
        assert_eq!(panel_size(vec2(10000.0, 100.0)), vec2(MAX_SIZE.x, MIN_SIZE.y));
    }

    #[test]
    fn a_view_and_its_frame_agree() {
        // A 800 x 600 canvas at (300, 50), zoomed 2x and panned.
        let canvas = r(300.0, 50.0, 800.0, 600.0);
        let view = View { origin: canvas.min, pan: vec2(-200.0, 100.0), zoom: 2.0 };
        let seen = visible(canvas, &view);
        assert_eq!(seen, r(100.0, -50.0, 400.0, 300.0));
        // Asking for the middle it already has changes nothing.
        assert_eq!(pan_to(seen.center(), canvas.size(), view.zoom), view.pan);
        // Asking for another point puts that point in the middle of the canvas.
        let pan = pan_to(pos2(900.0, 700.0), canvas.size(), 2.0);
        let moved = View { origin: canvas.min, pan, zoom: 2.0 };
        assert!(near(moved.to_screen(pos2(900.0, 700.0)), canvas.center()));
        assert!(near(visible(canvas, &moved).center(), pos2(900.0, 700.0)));
    }
}
