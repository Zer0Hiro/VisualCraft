//! Smart alignment guides: while shapes are moved or resized, their edges and centres catch on
//! those of the shapes around them, and on equal gaps in a row or column.
//!
//! Everything is worked out in diagram units by pure functions (`snap_move`, `snap_resize`,
//! `marks`); `paint` draws the result over the canvas.

use crate::render::View;
use eframe::egui::{self, pos2, vec2, Align2, Color32, FontId, Pos2, Rect, Stroke};

/// How close, in screen pixels, an edge must come to a guide to catch on it.
pub const THRESHOLD_PX: f32 = 6.0;
/// Two coordinates this close (diagram units) count as lined up.
const EPS: f32 = 0.05;
/// The guides' pink: unlike the teal of the selection, so it reads as a hint, not as a shape.
const GUIDE: Color32 = Color32::from_rgb(236, 72, 153);

/// A line that the moving shapes share with others.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Guide {
    /// A vertical line at x = `at`, or a horizontal one at y = `at`.
    pub vertical: bool,
    pub at: f32,
    /// How far the line runs along its own direction: over every shape that lies on it.
    pub from: f32,
    pub to: f32,
}

/// One of a set of equal gaps between neighbours in a row or column.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Gap {
    /// The gap runs left to right (shapes in a row), or top to bottom.
    pub horizontal: bool,
    pub from: f32,
    pub to: f32,
    /// Where the marker sits across its direction: y for a row, x for a column.
    pub cross: f32,
}

/// What to draw while dragging.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Marks {
    pub guides: Vec<Guide>,
    pub gaps: Vec<Gap>,
}

/// A rectangle seen along one axis: `lo..hi` on that axis, `clo..chi` across it.
#[derive(Clone, Copy)]
struct Span {
    lo: f32,
    hi: f32,
    clo: f32,
    chi: f32,
}

impl Span {
    fn of(r: Rect, x_axis: bool) -> Span {
        if x_axis {
            Span { lo: r.min.x, hi: r.max.x, clo: r.min.y, chi: r.max.y }
        } else {
            Span { lo: r.min.y, hi: r.max.y, clo: r.min.x, chi: r.max.x }
        }
    }
    fn mid(self) -> f32 {
        (self.lo + self.hi) / 2.0
    }
    /// Shares part of its cross range with `o`: they stand in the same row (or column).
    fn beside(self, o: Span) -> bool {
        self.clo < o.chi && o.clo < self.chi
    }
}

/// Which of a span's lines may catch: its low edge, its middle, its high edge.
type Anchors = [bool; 3];
const ALL: Anchors = [true, true, true];

/// Edges line up with edges and centres with centres: the pairs (moving line, other line).
fn pairs(m: Span, o: Span, anchors: Anchors) -> impl Iterator<Item = (f32, f32)> {
    [(0, m.lo, o.lo), (0, m.lo, o.hi), (2, m.hi, o.lo), (2, m.hi, o.hi), (1, m.mid(), o.mid())].into_iter().filter(move |(a, ..)| anchors[*a]).map(|(_, a, b)| (a, b))
}

/// The others in the moving span's row, left to right, as neighbouring pairs with a gap between.
fn row_pairs(m: Span, others: &[Span]) -> Vec<(Span, Span)> {
    let mut row: Vec<Span> = others.iter().copied().filter(|o| o.beside(m)).collect();
    row.sort_by(|a, b| a.lo.total_cmp(&b.lo));
    row.windows(2).filter(|w| w[1].lo - w[0].hi > EPS).map(|w| (w[0], w[1])).collect()
}

/// Where the moving span's low edge would sit to make equal gaps with a pair of neighbours:
/// after the pair, before it, or between the two. With each, the gap markers to draw.
fn spacing(m: Span, a: Span, b: Span) -> Vec<(f32, [(f32, f32); 2])> {
    let (w, gap) = (m.hi - m.lo, b.lo - a.hi);
    let mut out = vec![(b.hi + gap, [(a.hi, b.lo), (b.hi, b.hi + gap)]), (a.lo - gap - w, [(a.lo - gap, a.lo), (a.hi, b.lo)])];
    if gap - w > 2.0 * EPS {
        let side = (gap - w) / 2.0;
        out.push((a.hi + side, [(a.hi, a.hi + side), (b.lo - side, b.lo)]));
    }
    out
}

/// How far to shift the moving span along the axis to catch the nearest guide, if one is
/// within `threshold`. Lining up wins over equal spacing when both are as near.
fn axis_delta(m: Span, others: &[Span], threshold: f32, anchors: Anchors, with_spacing: bool) -> Option<f32> {
    let mut best: Option<f32> = None;
    let mut offer = |d: f32, margin: f32| {
        if d.abs() <= threshold && best.is_none_or(|b| d.abs() < b.abs() - margin) {
            best = Some(d);
        }
    };
    for o in others {
        for (mine, theirs) in pairs(m, *o, anchors) {
            offer(theirs - mine, 0.0);
        }
    }
    if with_spacing {
        for (a, b) in row_pairs(m, others) {
            for (lo, _) in spacing(m, a, b) {
                offer(lo - m.lo, EPS);
            }
        }
    }
    best
}

/// The guides and gap markers along one axis for a span where it now is.
fn axis_marks(m: Span, others: &[Span], anchors: Anchors, with_spacing: bool, x_axis: bool, out: &mut Marks) {
    for o in others {
        for (mine, theirs) in pairs(m, *o, anchors) {
            if (mine - theirs).abs() > EPS {
                continue;
            }
            let (from, to) = (m.clo.min(o.clo), m.chi.max(o.chi));
            match out.guides.iter_mut().find(|g| g.vertical == x_axis && (g.at - theirs).abs() <= EPS) {
                Some(g) => (g.from, g.to) = (g.from.min(from), g.to.max(to)),
                None => out.guides.push(Guide { vertical: x_axis, at: theirs, from, to }),
            }
        }
    }
    if !with_spacing {
        return;
    }
    for (a, b) in row_pairs(m, others) {
        for (lo, gaps) in spacing(m, a, b) {
            if (lo - m.lo).abs() > EPS {
                continue;
            }
            // The markers sit in the band all three shapes share, or else through the moving one.
            let (top, bottom) = (m.clo.max(a.clo).max(b.clo), m.chi.min(a.chi).min(b.chi));
            let cross = if top < bottom { (top + bottom) / 2.0 } else { (m.clo + m.chi) / 2.0 };
            for (from, to) in gaps {
                let gap = Gap { horizontal: x_axis, from, to, cross };
                if !out.gaps.contains(&gap) {
                    out.gaps.push(gap);
                }
            }
        }
    }
}

fn spans(others: &[Rect], x_axis: bool) -> Vec<Span> {
    others.iter().map(|r| Span::of(*r, x_axis)).collect()
}

/// For shapes being moved, whose bounding box is `moving`: how far to shift them on each axis
/// (x, then y) to catch a guide of `others`; None where nothing is within `threshold`.
pub fn snap_move(moving: Rect, others: &[Rect], threshold: f32) -> [Option<f32>; 2] {
    [true, false].map(|x_axis| axis_delta(Span::of(moving, x_axis), &spans(others, x_axis), threshold, ALL, true))
}

/// For a shape being resized by the edges in `edges` (left, right, top, bottom): how far to
/// shift the moving edge on each axis to line up with an edge of `others`.
pub fn snap_resize(rect: Rect, edges: [bool; 4], others: &[Rect], threshold: f32) -> [Option<f32>; 2] {
    [(true, edges[0], edges[1]), (false, edges[2], edges[3])].map(|(x_axis, lo, hi)| {
        if !lo && !hi {
            return None;
        }
        axis_delta(Span::of(rect, x_axis), &spans(others, x_axis), threshold, [lo, false, hi], false)
    })
}

/// What lines up for `rect` where it now is. `edges` is None for moved shapes (edges, centres
/// and equal gaps count), or the edges a resize is moving (only those count).
pub fn marks(rect: Rect, others: &[Rect], edges: Option<[bool; 4]>) -> Marks {
    let mut out = Marks::default();
    for x_axis in [true, false] {
        let anchors = match edges {
            None => ALL,
            Some(e) if x_axis => [e[0], false, e[1]],
            Some(e) => [e[2], false, e[3]],
        };
        axis_marks(Span::of(rect, x_axis), &spans(others, x_axis), anchors, edges.is_none(), x_axis, &mut out);
    }
    out
}

/// Draw the guides as hairlines with a dot where they end, and the equal gaps as measured bars.
pub fn paint(painter: &egui::Painter, view: &View, marks: &Marks) {
    let line = Stroke::new(1.0, GUIDE);
    // Hairlines sit on whole pixels so they stay crisp.
    let crisp = |p: Pos2| pos2(p.x.round() + 0.5, p.y.round() + 0.5);
    for g in &marks.guides {
        let (a, b) = if g.vertical { (pos2(g.at, g.from), pos2(g.at, g.to)) } else { (pos2(g.from, g.at), pos2(g.to, g.at)) };
        let (a, b) = (crisp(view.to_screen(a)), crisp(view.to_screen(b)));
        let out = if g.vertical { vec2(0.0, 10.0) } else { vec2(10.0, 0.0) };
        painter.line_segment([a - out, b + out], line);
        for p in [a, b] {
            painter.circle_filled(p, 2.0, GUIDE);
        }
    }
    for g in &marks.gaps {
        let (a, b) = if g.horizontal { (pos2(g.from, g.cross), pos2(g.to, g.cross)) } else { (pos2(g.cross, g.from), pos2(g.cross, g.to)) };
        let (a, b) = (crisp(view.to_screen(a)), crisp(view.to_screen(b)));
        let tick = if g.horizontal { vec2(0.0, 4.0) } else { vec2(4.0, 0.0) };
        painter.line_segment([a, b], line);
        for p in [a, b] {
            painter.line_segment([p - tick, p + tick], line);
        }
        // The gap's size, on a small pill beside the bar where there is room for it.
        let text = format!("{}", (g.to - g.from).round() as i32);
        let galley = painter.layout_no_wrap(text, FontId::proportional(10.5), Color32::WHITE);
        let size = galley.size() + vec2(8.0, 3.0);
        let long = if g.horizontal { (b.x - a.x).abs() } else { (b.y - a.y).abs() };
        if long >= if g.horizontal { size.x + 6.0 } else { size.y + 6.0 } {
            let mid = a + (b - a) / 2.0;
            let centre = if g.horizontal { mid - vec2(0.0, size.y / 2.0 + 5.0) } else { mid + vec2(size.x / 2.0 + 5.0, 0.0) };
            let pill = Rect::from_center_size(centre, size);
            painter.rect_filled(pill, size.y / 2.0, GUIDE);
            painter.galley(Align2::CENTER_CENTER.anchor_size(pill.center(), galley.size()).min, galley, Color32::WHITE);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn r(x: f32, y: f32, w: f32, h: f32) -> Rect {
        Rect::from_min_size(pos2(x, y), vec2(w, h))
    }

    #[test]
    fn edges_and_centres_catch_within_the_threshold() {
        let other = [r(100.0, 100.0, 80.0, 40.0)];
        // Left edges 3 apart: caught. Nothing near on y.
        assert_eq!(snap_move(r(103.0, 300.0, 50.0, 30.0), &other, 5.0), [Some(-3.0), None]);
        // Right edge to the other's left edge.
        assert_eq!(snap_move(r(46.0, 300.0, 50.0, 30.0), &other, 5.0), [Some(4.0), None]);
        // Centres: 140 against 138.
        assert_eq!(snap_move(r(113.0, 300.0, 50.0, 30.0), &other, 5.0), [Some(2.0), None]);
        // Middles on y: 120 against 121.
        assert_eq!(snap_move(r(400.0, 111.0, 50.0, 20.0), &other, 5.0), [None, Some(-1.0)]);
        // Too far on both axes.
        assert_eq!(snap_move(r(120.0, 300.0, 20.0, 30.0), &other, 5.0), [None, None]);
        // A centre doesn't catch on an edge.
        assert_eq!(snap_move(r(76.0, 300.0, 50.0, 30.0), &[r(100.0, 100.0, 200.0, 40.0)], 2.0), [None, None]);
    }

    #[test]
    fn the_nearest_guide_wins() {
        let others = [r(100.0, 0.0, 80.0, 40.0), r(104.0, 500.0, 80.0, 40.0)];
        // Left edge at 103: 1 from the second shape, 3 from the first.
        assert_eq!(snap_move(r(103.0, 200.0, 50.0, 30.0), &others, 5.0)[0], Some(1.0));
    }

    #[test]
    fn guides_span_every_shape_on_the_line() {
        let others = [r(100.0, 0.0, 80.0, 40.0), r(100.0, 500.0, 60.0, 40.0), r(300.0, 200.0, 50.0, 30.0)];
        let m = marks(r(100.0, 200.0, 50.0, 30.0), &others, None);
        // One vertical line on the shared left edge, from the top shape to the bottom one, and
        // horizontal lines along the top, middle and bottom shared with the shape to the right.
        assert!(m.guides.contains(&Guide { vertical: true, at: 100.0, from: 0.0, to: 540.0 }));
        let across: Vec<f32> = m.guides.iter().filter(|g| !g.vertical).map(|g| g.at).collect();
        assert_eq!(across, [200.0, 230.0, 215.0]);
        assert!(m.guides.iter().filter(|g| !g.vertical).all(|g| g.from == 100.0 && g.to == 350.0));
        assert_eq!(m.guides.len(), 4);
        // Nothing lines up a little further on.
        assert!(marks(r(111.0, 261.0, 50.0, 30.0), &others, None).guides.is_empty());
    }

    #[test]
    fn equal_spacing_after_before_and_between() {
        // Two shapes in a row, 40 apart: 0..100 and 140..240.
        let row = [r(0.0, 0.0, 100.0, 60.0), r(140.0, 0.0, 100.0, 60.0)];
        // A third dropped near 280 (40 after the second) catches there.
        let moving = r(283.0, 17.0, 70.0, 60.0);
        let [dx, dy] = snap_move(moving, &row, 5.0);
        assert_eq!((dx, dy), (Some(-3.0), None));
        let m = marks(moving.translate(vec2(-3.0, 0.0)), &row, None);
        assert!(m.guides.is_empty());
        // Both gaps are marked, in the band the three shapes share (y 17..60).
        assert_eq!(m.gaps, [Gap { horizontal: true, from: 100.0, to: 140.0, cross: 38.5 }, Gap { horizontal: true, from: 240.0, to: 280.0, cross: 38.5 }]);
        // Before the first: right edge at -40.
        assert_eq!(snap_move(r(-112.0, 10.0, 70.0, 60.0), &row, 5.0)[0], Some(2.0));
        // Between two shapes 200 apart, a 60 wide shape settles 70 from each.
        let wide = [r(0.0, 0.0, 100.0, 60.0), r(300.0, 0.0, 100.0, 60.0)];
        assert_eq!(snap_move(r(174.0, 10.0, 60.0, 30.0), &wide, 5.0)[0], Some(-4.0));
        let m = marks(r(170.0, 10.0, 60.0, 30.0), &wide, None);
        assert_eq!(m.gaps, [Gap { horizontal: true, from: 100.0, to: 170.0, cross: 25.0 }, Gap { horizontal: true, from: 230.0, to: 300.0, cross: 25.0 }]);
        // Shapes in another row don't count.
        assert_eq!(snap_move(r(283.0, 200.0, 70.0, 60.0), &row, 5.0)[0], None);
    }

    #[test]
    fn equal_spacing_works_down_a_column() {
        let column = [r(0.0, 0.0, 100.0, 50.0), r(0.0, 80.0, 100.0, 50.0)];
        // 30 below the second: top at 160. The x axis lines up by itself (left edges 2 apart).
        let moving = r(2.0, 163.0, 100.0, 50.0);
        assert_eq!(snap_move(moving, &column, 5.0), [Some(-2.0), Some(-3.0)]);
        let m = marks(r(0.0, 160.0, 100.0, 50.0), &column, None);
        assert_eq!(m.gaps, [Gap { horizontal: false, from: 50.0, to: 80.0, cross: 50.0 }, Gap { horizontal: false, from: 130.0, to: 160.0, cross: 50.0 }]);
        // Left, centre and right all line up with the column.
        assert_eq!(m.guides.iter().filter(|g| g.vertical).count(), 3);
    }

    #[test]
    fn lining_up_beats_equal_spacing_when_as_near() {
        // After the pair the equal gap puts the left edge at 280; a shape below has its left edge
        // at 280 too. Both are 3 away: one shift, and both kinds of mark show.
        let others = [r(0.0, 0.0, 100.0, 60.0), r(140.0, 0.0, 100.0, 60.0), r(280.0, 300.0, 90.0, 40.0)];
        assert_eq!(snap_move(r(283.0, 0.0, 70.0, 60.0), &others, 5.0)[0], Some(-3.0));
        let m = marks(r(280.0, 0.0, 70.0, 60.0), &others, None);
        assert_eq!(m.gaps.len(), 2);
        assert!(m.guides.iter().any(|g| g.vertical && g.at == 280.0));
    }

    #[test]
    fn resizing_catches_only_the_moving_edges() {
        let other = [r(200.0, 200.0, 100.0, 100.0)];
        let rect = r(0.0, 0.0, 297.0, 150.0);
        // Dragging the right edge: 297 catches on 300; the left edge at 0 is left alone.
        assert_eq!(snap_resize(rect, [false, true, false, false], &other, 5.0), [Some(3.0), None]);
        // Dragging the left edge: nothing near 0.
        assert_eq!(snap_resize(rect, [true, false, false, false], &other, 5.0), [None, None]);
        // The bottom-right corner: right to 300, bottom (204) to the other's top at 200.
        assert_eq!(snap_resize(r(0.0, 0.0, 297.0, 204.0), [false, true, false, true], &other, 5.0), [Some(3.0), Some(-4.0)]);
        // Only the moving edge's guide is drawn, and no gaps.
        let m = marks(r(200.0, 0.0, 100.0, 150.0), &other, Some([false, true, false, false]));
        assert_eq!(m.guides, [Guide { vertical: true, at: 300.0, from: 0.0, to: 300.0 }]);
        assert!(m.gaps.is_empty());
    }

    #[test]
    fn nothing_to_catch_on_alone() {
        assert_eq!(snap_move(r(0.0, 0.0, 10.0, 10.0), &[], 5.0), [None, None]);
        assert_eq!(marks(r(0.0, 0.0, 10.0, 10.0), &[], None), Marks::default());
    }
}
