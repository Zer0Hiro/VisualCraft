//! Turns a diagram into drawing items once, then paints them on screen or writes them as SVG.

use crate::catalog::{Catalog, ElementSpec, Kind, Line, Shape};
use crate::model::{ConnectorStyle, Diagram, Edge, Node};
use crate::shapes::{self, Dash, Fill, LabelAt};
use eframe::egui::{
    self, epaint::TextShape, pos2, vec2, Align2, Color32, FontFamily, FontId, Painter, Pos2, Rect,
    Stroke, Vec2,
};
use std::fmt::Write as _;

#[derive(Clone, Copy)]
pub struct Palette {
    pub ink: Color32,
    pub paper: Color32,
    pub text_on_fill: Color32,
    pub label: Color32,
}

impl Palette {
    pub fn light() -> Self {
        Palette {
            ink: Color32::from_rgb(51, 65, 85),
            paper: Color32::WHITE,
            text_on_fill: Color32::from_rgb(15, 23, 42),
            label: Color32::from_rgb(30, 41, 59),
        }
    }
    pub fn dark() -> Self {
        Palette {
            ink: Color32::from_rgb(148, 163, 184),
            paper: Color32::from_rgb(30, 41, 59),
            text_on_fill: Color32::from_rgb(15, 23, 42),
            label: Color32::from_rgb(226, 232, 240),
        }
    }
}

pub enum Item {
    Poly {
        pts: Vec<Pos2>,
        closed: bool,
        fill: Option<Color32>,
        stroke: Option<(f32, Color32, Dash)>,
    },
    Text {
        pos: Pos2,
        anchor: Align2,
        text: String,
        size: f32,
        color: Color32,
        italic: bool,
        wrap: Option<f32>,
        vertical: bool,
    },
}

const NAME_SIZE: f32 = 13.0;
const SMALL_SIZE: f32 = 11.0;
const LINE_H: f32 = 15.0;

pub fn node_fill(node: &Node, spec: &ElementSpec) -> Color32 {
    match node.fill {
        Some([r, g, b, a]) => Color32::from_rgba_unmultiplied(r, g, b, a),
        None => spec.fill,
    }
}

/// Text colour that reads well on top of `fill`.
fn text_for(fill: Color32, pal: &Palette) -> Color32 {
    if fill.a() < 60 {
        return pal.label;
    }
    let l = 0.299 * fill.r() as f32 + 0.587 * fill.g() as f32 + 0.114 * fill.b() as f32;
    if l < 130.0 {
        Color32::WHITE
    } else {
        pal.text_on_fill
    }
}

/// Splits classifier text into compartments.
fn compartments(body: &str) -> Vec<Vec<&str>> {
    let mut out = vec![vec![]];
    for line in body.lines() {
        if line.trim() == "--" {
            out.push(vec![]);
        } else {
            out.last_mut().unwrap().push(line);
        }
    }
    if body.trim().is_empty() {
        out.clear();
    }
    out
}

fn header_height(node: &Node, spec: &ElementSpec) -> f32 {
    let kw = !node.stereotype.is_empty() || spec.keyword.is_some();
    10.0 + LINE_H + if kw { LINE_H - 2.0 } else { 0.0 }
}

/// The smallest height that shows all of a class-like shape's text.
pub fn min_height(node: &Node, spec: &ElementSpec) -> f32 {
    if spec.shape() != Shape::Classifier {
        return 6.0;
    }
    let parts = compartments(&node.body);
    let lines: usize = parts.iter().map(|p| p.len().max(1)).sum();
    header_height(node, spec) + lines as f32 * LINE_H + parts.len() as f32 * 8.0
}

fn keyword_text(node: &Node, spec: &ElementSpec) -> Option<String> {
    if !node.stereotype.is_empty() {
        let s = node.stereotype.trim_matches(|c| c == '«' || c == '»');
        Some(format!("«{s}»"))
    } else {
        spec.keyword.clone()
    }
}

fn text(pos: Pos2, anchor: Align2, s: impl Into<String>, size: f32, color: Color32) -> Item {
    Item::Text { pos, anchor, text: s.into(), size, color, italic: false, wrap: None, vertical: false }
}

pub fn node_items(node: &Node, spec: &ElementSpec, pal: &Palette, out: &mut Vec<Item>) {
    let shape = spec.shape();
    let r = node.rect();
    let fill = node_fill(node, spec);
    for p in shapes::outline(shape, r) {
        let f = match p.fill {
            Fill::None => None,
            Fill::Body => Some(fill),
            Fill::Ink => Some(pal.ink),
            Fill::Paper => Some(pal.paper),
        };
        let stroke = p.stroke.then_some((p.width, pal.ink, p.dash));
        out.push(Item::Poly { pts: p.pts, closed: p.closed, fill: f, stroke });
    }
    let on_fill = text_for(fill, pal);
    if let Some(prims) = spec.glyph.and_then(|g| shapes::marker(g, r)) {
        for p in prims {
            let f = match p.fill {
                Fill::Ink => Some(on_fill),
                Fill::Paper => Some(fill),
                _ => None,
            };
            out.push(Item::Poly { pts: p.pts, closed: p.closed, fill: f, stroke: Some((p.width, on_fill, p.dash)) });
        }
    } else if let Some(g) = spec.glyph {
        let col = if matches!(shape, Shape::Text) { pal.label } else { on_fill };
        let size = if g.chars().count() > 2 { 12.0 } else { (r.height() * 0.5).clamp(11.0, 18.0) };
        out.push(text(r.center(), Align2::CENTER_CENTER, g, size, col));
    }
    let kw = keyword_text(node, spec);
    let name = node.name.as_str();
    let wrap = (r.width() - 12.0).max(20.0);
    match shapes::label_at_sized(shape, r.size()) {
        LabelAt::Hidden => {}
        LabelAt::Below => {
            let mut y = r.bottom() + 3.0;
            if let Some(k) = &kw {
                out.push(text(pos2(r.center().x, y), Align2::CENTER_TOP, k.clone(), SMALL_SIZE, pal.label));
                y += LINE_H - 2.0;
            }
            if !name.is_empty() {
                out.push(Item::Text { pos: pos2(r.center().x, y), anchor: Align2::CENTER_TOP, text: name.into(), size: NAME_SIZE, color: pal.label, italic: false, wrap: Some(140.0), vertical: false });
            }
        }
        LabelAt::Center => {
            let (cx, cy, al) = match shape {
                Shape::Checkbox | Shape::Radio => (r.left() + r.height().min(18.0) + 6.0, r.center().y, Align2::LEFT_CENTER),
                Shape::Input | Shape::Combo => (r.left() + 8.0, r.center().y, Align2::LEFT_CENTER),
                Shape::SubProcess => (r.center().x, r.center().y - 6.0, Align2::CENTER_CENTER),
                Shape::Person => (r.center().x, r.top() + r.height() * 0.62, Align2::CENTER_CENTER),
                _ => (r.center().x, r.center().y, Align2::CENTER_CENTER),
            };
            let mut items = Vec::new();
            if let Some(k) = &kw {
                items.push((k.clone(), SMALL_SIZE));
            }
            if !name.is_empty() {
                items.push((name.to_string(), NAME_SIZE));
            }
            let total = items.len() as f32 * LINE_H;
            let mut y = cy - total / 2.0 + LINE_H / 2.0;
            for (s, size) in items {
                out.push(Item::Text { pos: pos2(cx, y), anchor: al, text: s, size, color: on_fill, italic: false, wrap: Some(wrap), vertical: false });
                y += LINE_H;
            }
        }
        LabelAt::Top => {
            let (x, mut y, al) = match shape {
                Shape::Frame => (r.left() + 6.0, r.top() + 3.0, Align2::LEFT_TOP),
                Shape::Group | Shape::DashedRoundRect => (r.left() + 10.0, r.top() + 6.0, Align2::LEFT_TOP),
                Shape::Package => (r.left() + 8.0, r.top() + 24.0, Align2::LEFT_TOP),
                Shape::Window => (r.left() + 46.0, r.top() + 5.0, Align2::LEFT_TOP),
                Shape::Node3D => (r.center().x - 6.0, r.top() + 18.0, Align2::CENTER_TOP),
                Shape::ActorLifeline | Shape::BoundaryLifeline | Shape::ControlLifeline | Shape::EntityLifeline => (r.center().x, r.top() + shapes::ACTOR_HEAD, Align2::CENTER_TOP),
                Shape::Lifeline => (r.center().x, r.top() + 20.0 - if kw.is_some() { LINE_H / 2.0 } else { 0.0 } - 7.0, Align2::CENTER_TOP),
                _ => (r.center().x, r.top() + 5.0, Align2::CENTER_TOP),
            };
            let col = if matches!(shape, Shape::Frame | Shape::Group | Shape::DashedRoundRect | Shape::Window) && fill.a() < 60 { pal.label } else { on_fill };
            if let Some(k) = &kw {
                out.push(text(pos2(x, y), al, k.clone(), SMALL_SIZE, col));
                y += LINE_H - 2.0;
            }
            out.push(Item::Text { pos: pos2(x, y), anchor: al, text: name.into(), size: NAME_SIZE, color: col, italic: false, wrap: Some(wrap), vertical: false });
            if shape == Shape::Classifier {
                let mut y = r.top() + header_height(node, spec);
                for part in compartments(&node.body) {
                    out.push(Item::Poly { pts: vec![pos2(r.left(), y), pos2(r.right(), y)], closed: false, fill: None, stroke: Some((1.0, pal.ink, Dash::Solid)) });
                    y += 4.0;
                    for line in &part {
                        if y + LINE_H > r.bottom() + 2.0 {
                            break;
                        }
                        out.push(text(pos2(r.left() + 8.0, y), Align2::LEFT_TOP, line.to_string(), SMALL_SIZE + 0.5, on_fill));
                        y += LINE_H;
                    }
                    if part.is_empty() {
                        y += LINE_H;
                    }
                    y += 4.0;
                }
            } else if !node.body.trim().is_empty() && !shapes::is_container(shape) {
                out.push(Item::Text { pos: pos2(r.left() + 8.0, y + LINE_H + 4.0), anchor: Align2::LEFT_TOP, text: node.body.clone(), size: SMALL_SIZE, color: on_fill, italic: false, wrap: Some(wrap), vertical: false });
            }
        }
        LabelAt::LeftColumn => {
            out.push(Item::Text { pos: pos2(r.left() + 15.0, r.center().y), anchor: Align2::CENTER_CENTER, text: name.into(), size: NAME_SIZE, color: on_fill, italic: false, wrap: None, vertical: true });
        }
        LabelAt::TopColumn => {
            out.push(text(pos2(r.center().x, r.top() + 15.0), Align2::CENTER_CENTER, name, NAME_SIZE, on_fill));
        }
    }
}

/// The points an edge is drawn through, in the diagram's connector style, ending on the shapes.
pub fn edge_path(d: &Diagram, e: &Edge, cat: &Catalog) -> Option<Vec<Pos2>> {
    let pts = base_path(d, e, cat)?;
    let (a, b) = (d.node(e.from)?, d.node(e.to)?);
    // Sequence messages stay straight whatever the style.
    if shapes::is_lifeline(cat.spec(&a.elem).shape()) || shapes::is_lifeline(cat.spec(&b.elem).shape()) {
        return Some(pts);
    }
    let routed = e.route.len() >= 2 || e.from == e.to;
    let square = |pts: Vec<Pos2>| if routed { orthogonal(pts) } else { elbow(a.rect(), b.rect()) };
    Some(match e.style.unwrap_or(d.connectors) {
        ConnectorStyle::Oblique => pts,
        ConnectorStyle::Rectilinear => square(pts),
        ConnectorStyle::RoundRectilinear => rounded(&square(pts)),
        ConnectorStyle::RoundOblique => rounded(&pts),
        ConnectorStyle::Curve => smooth(&if routed { pts } else { elbow(a.rect(), b.rect()) }),
    })
}

/// A right-angled route between two boxes: out of the sides that face each other, across at the
/// middle, and into the other box.
fn elbow(ra: Rect, rb: Rect) -> Vec<Pos2> {
    let (ca, cb) = (ra.center(), rb.center());
    let d = cb - ca;
    if d.x.abs() >= d.y.abs() {
        let (x0, x1) = if d.x >= 0.0 { (ra.right(), rb.left()) } else { (ra.left(), rb.right()) };
        // Boxes side by side that overlap vertically get one straight line at the shared height.
        let (lo, hi) = (ra.top().max(rb.top()), ra.bottom().min(rb.bottom()));
        if lo <= hi {
            let y = (lo + hi) / 2.0;
            return vec![pos2(x0, y), pos2(x1, y)];
        }
        let mx = (x0 + x1) / 2.0;
        vec![pos2(x0, ca.y), pos2(mx, ca.y), pos2(mx, cb.y), pos2(x1, cb.y)]
    } else {
        let (y0, y1) = if d.y >= 0.0 { (ra.bottom(), rb.top()) } else { (ra.top(), rb.bottom()) };
        let (lo, hi) = (ra.left().max(rb.left()), ra.right().min(rb.right()));
        if lo <= hi {
            let x = (lo + hi) / 2.0;
            return vec![pos2(x, y0), pos2(x, y1)];
        }
        let my = (y0 + y1) / 2.0;
        vec![pos2(ca.x, y0), pos2(ca.x, my), pos2(cb.x, my), pos2(cb.x, y1)]
    }
}

/// A saved route with every slanted step turned into a corner.
fn orthogonal(pts: Vec<Pos2>) -> Vec<Pos2> {
    let mut out: Vec<Pos2> = vec![];
    for p in pts {
        if let Some(&q) = out.last() {
            if (q.x - p.x).abs() > 0.5 && (q.y - p.y).abs() > 0.5 {
                out.push(pos2(p.x, q.y));
            }
        }
        out.push(p);
    }
    out
}

/// Corners rounded off with a radius of up to 12.
fn rounded(pts: &[Pos2]) -> Vec<Pos2> {
    if pts.len() < 3 {
        return pts.to_vec();
    }
    let mut out = vec![pts[0]];
    for w in pts.windows(3) {
        let (a, p, b) = (w[0], w[1], w[2]);
        let r = 12.0f32.min((p - a).length() / 2.0).min((b - p).length() / 2.0);
        if r < 0.5 {
            out.push(p);
            continue;
        }
        let (s, t) = (p - (p - a).normalized() * r, p + (b - p).normalized() * r);
        for i in 0..=6 {
            let u = i as f32 / 6.0;
            out.push(pos2((1.0 - u) * (1.0 - u) * s.x + 2.0 * u * (1.0 - u) * p.x + u * u * t.x, (1.0 - u) * (1.0 - u) * s.y + 2.0 * u * (1.0 - u) * p.y + u * u * t.y));
        }
    }
    out.push(pts[pts.len() - 1]);
    out
}

/// A smooth curve through the points' corners (each corner pulls the curve, as control points do).
fn smooth(pts: &[Pos2]) -> Vec<Pos2> {
    if pts.len() < 3 {
        return pts.to_vec();
    }
    // Quadratic pieces between the midpoints of each step, so the curve starts and ends on the
    // first and last points and bends towards every corner.
    let mut out = vec![pts[0]];
    let n = pts.len();
    for i in 1..n - 1 {
        let s = if i == 1 { pts[0] } else { pts[i - 1] + (pts[i] - pts[i - 1]) / 2.0 };
        let t = if i == n - 2 { pts[n - 1] } else { pts[i] + (pts[i + 1] - pts[i]) / 2.0 };
        let p = pts[i];
        for k in 1..=10 {
            let u = k as f32 / 10.0;
            out.push(pos2((1.0 - u) * (1.0 - u) * s.x + 2.0 * u * (1.0 - u) * p.x + u * u * t.x, (1.0 - u) * (1.0 - u) * s.y + 2.0 * u * (1.0 - u) * p.y + u * u * t.y));
        }
    }
    out
}

/// The points an edge is drawn through before the diagram's connector style is applied.
fn base_path(d: &Diagram, e: &Edge, cat: &Catalog) -> Option<Vec<Pos2>> {
    let a = d.node(e.from)?;
    let b = d.node(e.to)?;
    let (ra, rb) = (a.rect(), b.rect());
    let (sa, sb) = (cat.spec(&a.elem).shape(), cat.spec(&b.elem).shape());
    // A saved route (from a .vpp, or a dragged end) is drawn as saved. Sequence messages too:
    // their saved height is where the reference app draws them.
    if e.route.len() >= 2 {
        let n = e.route.len();
        let mut pts: Vec<Pos2> = e.route.iter().enumerate().map(|(i, p)| (if i + 1 == n { rb.min } else { ra.min }) + vec2(p[0], p[1])).collect();
        // Both ends always land on their shapes (a saved end can sit off an oval, or away from a
        // shape that has since been resized); see `attach_point`.
        pts[0] = shapes::attach_point(sa, ra, pts[0]);
        pts[n - 1] = shapes::attach_point(sb, rb, pts[n - 1]);
        return Some(pts);
    }
    if e.from == e.to {
        let x = ra.right();
        let y = ra.center().y;
        let (y0, y1) = if shapes::is_lifeline(sa) {
            let y = message_y(d, e, cat).unwrap_or(ra.top() + 70.0);
            (y, y + 22.0)
        } else {
            (y - 12.0, y + 12.0)
        };
        let x = if shapes::is_lifeline(sa) { ra.center().x } else { x };
        return Some(vec![pos2(x, y0), pos2(x + 36.0, y0), pos2(x + 36.0, y1), pos2(x, y1)]);
    }
    // Sequence messages run horizontally between lifelines at a stored height.
    let (mut ca, mut cb) = (ra.center(), rb.center());
    if shapes::is_lifeline(sa) && shapes::is_lifeline(sb) {
        let y = message_y(d, e, cat).unwrap_or(ra.top() + 70.0);
        ca = pos2(ra.center().x, y);
        cb = pos2(rb.center().x, y);
        return Some(vec![ca, cb]);
    }
    if shapes::is_lifeline(sa) {
        ca = pos2(ra.center().x, rb.center().y.clamp(ra.top() + 50.0, ra.bottom()));
    }
    if shapes::is_lifeline(sb) {
        cb = pos2(rb.center().x, ra.center().y.clamp(rb.top() + 50.0, rb.bottom()));
    }
    let p0 = if shapes::is_lifeline(sa) { ca } else { shapes::boundary_point(sa, ra, cb) };
    let p1 = if shapes::is_lifeline(sb) { cb } else { shapes::boundary_point(sb, rb, ca) };
    Some(vec![p0, p1])
}

/// Messages between lifelines are stacked top to bottom in the order they were drawn.
fn message_y(d: &Diagram, e: &Edge, cat: &Catalog) -> Option<f32> {
    let is_lifeline = |id| d.node(id).is_some_and(|n| shapes::is_lifeline(cat.spec(&n.elem).shape()));
    let idx = d.edges.iter().filter(|x| is_lifeline(x.from) && is_lifeline(x.to)).position(|x| x.id == e.id)?;
    let a = d.node(e.from)?;
    let b = d.node(e.to)?;
    Some(a.rect().top().max(b.rect().top()) + 70.0 + idx as f32 * 40.0)
}

pub fn edge_items(d: &Diagram, e: &Edge, cat: &Catalog, pal: &Palette, out: &mut Vec<Item>) {
    let spec = cat.spec(&e.elem);
    let Kind::Edge(style) = spec.kind else { return };
    let Some(mut pts) = edge_path(d, e, cat) else { return };
    if pts.len() < 2 {
        return;
    }
    let n = pts.len();
    let dir_end = (pts[n - 1] - pts[n - 2]).normalized();
    let dir_start = (pts[0] - pts[1]).normalized();
    let (head, inset_end) = shapes::head_prims(style.head, pts[n - 1], dir_end);
    let (tail, inset_start) = shapes::head_prims(style.tail, pts[0], dir_start);
    pts[n - 1] -= dir_end * inset_end;
    pts[0] -= dir_start * inset_start;
    let (w, dash) = match style.line {
        Line::Solid => (1.3, Dash::Solid),
        Line::Dashed => (1.3, Dash::Dashed),
        Line::Dotted => (1.3, Dash::Dotted),
        Line::Thick => (3.0, Dash::Solid),
    };
    out.push(Item::Poly { pts, closed: false, fill: None, stroke: Some((w, pal.ink, dash)) });
    for p in head.into_iter().chain(tail) {
        let fill = match p.fill {
            Fill::Ink => Some(pal.ink),
            Fill::Paper => Some(pal.paper),
            _ => None,
        };
        out.push(Item::Poly { pts: p.pts, closed: p.closed, fill, stroke: Some((p.width.max(1.2), pal.ink, Dash::Solid)) });
    }
    for l in edge_labels(d, e, cat) {
        out.push(Item::Text { pos: l.pos, anchor: l.anchor, text: l.text, size: SMALL_SIZE, color: pal.label, italic: false, wrap: (l.slot == 0).then_some(220.0), vertical: false });
    }
}

/// One piece of text on a connector: its name (slot 0) or the text at its start (1) or end (2).
pub struct EdgeLabel {
    pub slot: usize,
    /// Where it sits on the connector when it hasn't been moved; a moved label is tied back here.
    pub home: Pos2,
    pub pos: Pos2,
    pub anchor: Align2,
    pub text: String,
}

impl EdgeLabel {
    /// Roughly the area the text covers, for clicking it.
    pub fn rect(&self) -> Rect {
        let lines = self.text.lines().count().max(1) as f32;
        let w = self.text.lines().map(|l| l.chars().count()).max().unwrap_or(0) as f32 * SMALL_SIZE * 0.55;
        let size = vec2(w.min(220.0) + 4.0, lines * SMALL_SIZE * 1.3);
        self.anchor.anchor_size(self.pos, size)
    }
}

/// The texts on a connector and where they go, moved by its `label_offsets`.
pub fn edge_labels(d: &Diagram, e: &Edge, cat: &Catalog) -> Vec<EdgeLabel> {
    let spec = cat.spec(&e.elem);
    let Kind::Edge(_) = spec.kind else { return vec![] };
    let Some(pts) = edge_path(d, e, cat) else { return vec![] };
    let n = pts.len();
    if n < 2 {
        return vec![];
    }
    let dir_end = (pts[n - 1] - pts[n - 2]).normalized();
    let dir_start = (pts[0] - pts[1]).normalized();
    let mid = if n % 2 == 0 { pts[n / 2 - 1].lerp(pts[n / 2], 0.5) } else { pts[n / 2] };
    let mut out = vec![];
    let mut push = |slot: usize, home: Pos2, at: Pos2, anchor: Align2, text: String| {
        if !text.is_empty() {
            let o = e.label_offsets[slot];
            out.push(EdgeLabel { slot, home, pos: at + vec2(o[0], o[1]), anchor, text });
        }
    };
    let mut label = e.name.clone();
    if let Some(k) = &spec.keyword {
        label = if label.is_empty() { k.clone() } else { format!("{k} {label}") };
    } else if label.is_empty() {
        let implied = match e.elem.as_str() {
            "Include" => "«include»",
            "Extend" => "«extend»",
            "Import" => "«import»",
            "Access" => "«access»",
            "Usage" => "«use»",
            "Trace" | "RQTrace" => "«trace»",
            "Refine" | "RQRefine" => "«refine»",
            "Derive" | "RequirementDerive" => "«deriveReqt»",
            "Satisfy" => "«satisfy»",
            "Verify" => "«verify»",
            "Deployment" => "«deploy»",
            "Manifestation" => "«manifest»",
            "SysMLAllocate" => "«allocate»",
            _ => "",
        };
        label = implied.to_string();
    }
    push(0, mid, mid + vec2(0.0, -4.0), Align2::CENTER_BOTTOM, label);
    // End texts sit beside the line just short of each end (the path here isn't shortened for
    // arrowheads, so its first and last points are the ends themselves).
    for (slot, tip, dir, s) in [(1, pts[0], dir_start, &e.from_label), (2, pts[n - 1], dir_end, &e.to_label)] {
        let nrm = vec2(-dir.y, dir.x);
        let home = tip - dir * 18.0;
        push(slot, home, home + nrm * 10.0, Align2::CENTER_CENTER, s.clone());
    }
    out
}

pub fn diagram_items(d: &Diagram, cat: &Catalog, pal: &Palette) -> Vec<Item> {
    let mut out = Vec::new();
    for n in &d.nodes {
        node_items(n, &cat.spec(&n.elem), pal, &mut out);
    }
    for e in &d.edges {
        edge_items(d, e, cat, pal, &mut out);
    }
    out
}

// ---------------------------------------------------------------------------
// Screen
// ---------------------------------------------------------------------------

#[derive(Clone, Copy)]
pub struct View {
    pub origin: Pos2,
    pub pan: Vec2,
    pub zoom: f32,
}

impl View {
    pub fn to_screen(self, p: Pos2) -> Pos2 {
        self.origin + self.pan + p.to_vec2() * self.zoom
    }
    pub fn to_diagram(self, p: Pos2) -> Pos2 {
        ((p - self.origin - self.pan) / self.zoom).to_pos2()
    }
    pub fn rect_to_screen(self, r: Rect) -> Rect {
        Rect::from_min_max(self.to_screen(r.min), self.to_screen(r.max))
    }
}

/// Paints what lies under a pane of glass at `area` (on the screen): the shapes that reach into
/// it, without their words, smeared `spread` points to every side so that only a soft outline of
/// each is left. There is no real blur to be had, so the shapes are drawn many times, faintly, a
/// little apart: `copies` times, each drawn at `strength`.
pub fn paint_soft(painter: &Painter, items: &[Item], view: &View, area: Rect, spread: f32, copies: usize, strength: f32) {
    let reach = area.expand(spread + 2.0);
    // Filled shapes are smeared without their outlines, which would show as stripes; lines that
    // enclose nothing are drawn once, wide and faint.
    let (mut bodies, mut lines) = (Vec::new(), Vec::new());
    for it in items {
        let Item::Poly { pts, closed, fill, stroke } = it else { continue };
        if !reach.intersects(Rect::from_points(&pts.iter().map(|p| view.to_screen(*p)).collect::<Vec<_>>())) {
            continue;
        }
        match (fill, stroke) {
            (Some(f), _) if *closed && f.a() > 0 => bodies.push(Item::Poly { pts: pts.clone(), closed: true, fill: Some(*f), stroke: None }),
            (_, Some((w, c, _))) => {
                // A wide faint line with a narrower one inside it: darkest along the middle.
                for (width, strength) in [(1.3, 0.09), (0.6, 0.12)] {
                    let wide = (w * view.zoom).max(spread * width) / view.zoom;
                    lines.push(Item::Poly { pts: pts.clone(), closed: *closed, fill: None, stroke: Some((wide, c.gamma_multiply(strength), Dash::Solid)) });
                }
            }
            _ => {}
        }
    }
    let mut soft = painter.with_clip_rect(area);
    paint(&soft, &lines, view);
    if bodies.is_empty() {
        return;
    }
    soft.multiply_opacity(strength);
    // Copies spread evenly over a disc, each turned by the golden angle from the last, so no two
    // of them line up and the edge of a shape fades out smoothly.
    for i in 0..copies {
        let radius = spread * ((i as f32 + 0.5) / copies as f32).sqrt();
        let a = i as f32 * 2.399_963;
        paint(&soft, &bodies, &View { pan: view.pan + vec2(a.cos(), a.sin()) * radius, ..*view });
    }
}

pub fn paint<'a>(painter: &Painter, items: impl IntoIterator<Item = &'a Item>, view: &View) {
    let z = view.zoom;
    for it in items {
        match it {
            Item::Poly { pts, closed, fill, stroke } => {
                let sp: Vec<Pos2> = pts.iter().map(|p| view.to_screen(*p)).collect();
                if let (Some(f), true) = (fill, *closed) {
                    if f.a() > 0 && sp.len() >= 3 {
                        let mut mesh = egui::Mesh::default();
                        for p in &sp {
                            mesh.colored_vertex(*p, *f);
                        }
                        for t in shapes::triangulate(&sp) {
                            mesh.add_triangle(t[0] as u32, t[1] as u32, t[2] as u32);
                        }
                        painter.add(egui::Shape::mesh(mesh));
                    }
                }
                if let Some((w, c, dash)) = stroke {
                    let st = Stroke::new((w * z).max(0.6), *c);
                    let mut line = sp.clone();
                    if *closed {
                        line.push(sp[0]);
                    }
                    match dash {
                        Dash::Solid => {
                            painter.add(egui::Shape::line(line, st));
                        }
                        Dash::Dashed => {
                            painter.extend(egui::Shape::dashed_line(&line, st, 7.0 * z, 5.0 * z));
                        }
                        Dash::Dotted => {
                            painter.extend(egui::Shape::dashed_line(&line, st, 2.0 * z, 3.0 * z));
                        }
                    }
                }
            }
            Item::Text { pos, anchor, text, size, color, italic, wrap, vertical } => {
                let size = size * z;
                if text.is_empty() {
                    continue;
                }
                if size < 3.0 {
                    // Too small to read: a faint bar per line, so zoomed-out diagrams still show
                    // where the text is, as the reference app does.
                    if *vertical {
                        continue;
                    }
                    let wrap_w = wrap.map(|w| w * z).unwrap_or(f32::INFINITY);
                    let line_h = size * 1.25;
                    let lines: Vec<&str> = text.lines().collect();
                    let top = view.to_screen(*pos).y
                        - match anchor.y() {
                            egui::Align::Min => 0.0,
                            egui::Align::Center => line_h * lines.len() as f32 / 2.0,
                            egui::Align::Max => line_h * lines.len() as f32,
                        };
                    let x = view.to_screen(*pos).x;
                    let faint = color.gamma_multiply(0.45);
                    for (i, line) in lines.iter().enumerate() {
                        let w = (line.chars().count() as f32 * size * 0.5).min(wrap_w);
                        if w <= 0.0 {
                            continue;
                        }
                        let left = match anchor.x() {
                            egui::Align::Min => x,
                            egui::Align::Center => x - w / 2.0,
                            egui::Align::Max => x - w,
                        };
                        let y = top + line_h * (i as f32 + 0.5);
                        painter.rect_filled(Rect::from_min_size(pos2(left, y - size * 0.3), vec2(w, (size * 0.6).max(0.5))), 0.0, faint);
                    }
                    continue;
                }
                let font = FontId::new(size, FontFamily::Proportional);
                let wrap_w = wrap.map(|w| w * z).unwrap_or(f32::INFINITY);
                let mut job = egui::text::LayoutJob::simple(text.clone(), font, *color, wrap_w);
                job.halign = anchor.x();
                if *italic {
                    job.sections[0].format.italics = true;
                }
                let galley = painter.layout_job(job);
                let at = view.to_screen(*pos);
                let sz = galley.size();
                if *vertical {
                    let p = at + vec2(-sz.y / 2.0, sz.x / 2.0);
                    painter.add(TextShape::new(p, galley, *color).with_angle(-std::f32::consts::FRAC_PI_2));
                } else {
                    let rect = anchor.anchor_size(at, sz);
                    // Centered galleys are laid out around x = 0.
                    let x = match anchor.x() {
                        egui::Align::Center => rect.center().x,
                        egui::Align::Max => rect.right(),
                        egui::Align::Min => rect.left(),
                    };
                    painter.galley(pos2(x, rect.top()), galley, *color);
                }
            }
        }
    }
}

// ---------------------------------------------------------------------------
// SVG
// ---------------------------------------------------------------------------

fn hex(c: Color32) -> String {
    format!("#{:02x}{:02x}{:02x}", c.r(), c.g(), c.b())
}

fn esc(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

/// Rough word wrap for SVG, which has no automatic wrapping.
fn wrap_lines(s: &str, size: f32, width: Option<f32>) -> Vec<String> {
    let max_chars = width.map(|w| ((w / (size * 0.55)) as usize).max(4)).unwrap_or(usize::MAX);
    let mut out = Vec::new();
    for para in s.lines() {
        let mut line = String::new();
        for word in para.split(' ') {
            if !line.is_empty() && line.chars().count() + 1 + word.chars().count() > max_chars {
                out.push(std::mem::take(&mut line));
            }
            if !line.is_empty() {
                line.push(' ');
            }
            line.push_str(word);
        }
        out.push(line);
    }
    out
}

pub fn to_svg(items: &[Item], bounds: Rect, background: Color32) -> String {
    let b = bounds.expand(30.0);
    let mut s = String::new();
    let _ = writeln!(
        s,
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="{} {} {} {}" width="{}" height="{}" font-family="Inter, Segoe UI, Helvetica, Arial, sans-serif">"#,
        b.left(), b.top(), b.width(), b.height(), b.width().ceil(), b.height().ceil()
    );
    let _ = writeln!(s, r#"<rect x="{}" y="{}" width="{}" height="{}" fill="{}"/>"#, b.left(), b.top(), b.width(), b.height(), hex(background));
    for it in items {
        match it {
            Item::Poly { pts, closed, fill, stroke } => {
                let p: Vec<String> = pts.iter().map(|p| format!("{:.1},{:.1}", p.x, p.y)).collect();
                let tag = if *closed { "polygon" } else { "polyline" };
                let fill_attr = match fill {
                    Some(f) if *closed && f.a() > 0 => {
                        let op = f.a() as f32 / 255.0;
                        if op < 0.99 { format!(r#"fill="{}" fill-opacity="{:.2}""#, hex(*f), op) } else { format!(r#"fill="{}""#, hex(*f)) }
                    }
                    _ => r#"fill="none""#.to_string(),
                };
                let stroke_attr = match stroke {
                    Some((w, c, dash)) => {
                        let da = match dash {
                            Dash::Solid => String::new(),
                            Dash::Dashed => r#" stroke-dasharray="7 5""#.into(),
                            Dash::Dotted => r#" stroke-dasharray="2 3""#.into(),
                        };
                        format!(r#"stroke="{}" stroke-width="{}" stroke-linejoin="round"{}"#, hex(*c), w, da)
                    }
                    None => r#"stroke="none""#.into(),
                };
                let _ = writeln!(s, r#"<{tag} points="{}" {fill_attr} {stroke_attr}/>"#, p.join(" "));
            }
            Item::Text { pos, anchor, text, size, color, italic, wrap, vertical } => {
                if text.is_empty() {
                    continue;
                }
                let lines = wrap_lines(text, *size, *wrap);
                let lh = size * 1.25;
                let total = lh * lines.len() as f32;
                let ta = match anchor.x() {
                    egui::Align::Min => "start",
                    egui::Align::Center => "middle",
                    egui::Align::Max => "end",
                };
                let top = match anchor.y() {
                    egui::Align::Min => pos.y,
                    egui::Align::Center => pos.y - total / 2.0,
                    egui::Align::Max => pos.y - total,
                };
                let style = if *italic { r#" font-style="italic""# } else { "" };
                let rot = if *vertical { format!(r#" transform="rotate(-90 {} {})""#, pos.x, pos.y) } else { String::new() };
                let _ = write!(s, r#"<text font-size="{size}" fill="{}" text-anchor="{ta}"{style}{rot}>"#, hex(*color));
                for (i, l) in lines.iter().enumerate() {
                    let y = top + lh * i as f32 + size * 0.95;
                    let _ = write!(s, r#"<tspan x="{}" y="{:.1}">{}</tspan>"#, pos.x, y, esc(l));
                }
                let _ = writeln!(s, "</text>");
            }
        }
    }
    s.push_str("</svg>\n");
    s
}
