//! Shape geometry shared by the canvas and the SVG export.
//!
//! Every node is reduced to a list of primitives in diagram coordinates, so the
//! screen renderer and the file exporter draw exactly the same picture.

use crate::catalog::{Head, Shape};
use eframe::egui::{pos2, vec2, Pos2, Rect, Vec2};
use std::f32::consts::{PI, TAU};

/// Height of a sequence-diagram actor's stick figure; its name sits right under it (a .vpp
/// InteractionActor saves its caption at y = 35, 15 high).
pub const ACTOR_HEAD: f32 = 35.0;
pub const LIFELINE_NAME: f32 = 15.0;

/// Shapes messages attach to at their own height.
pub fn is_lifeline(shape: Shape) -> bool {
    matches!(shape, Shape::Lifeline | Shape::ActorLifeline | Shape::BoundaryLifeline | Shape::ControlLifeline | Shape::EntityLifeline)
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Fill {
    None,
    Body,
    Ink,
    Paper,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Dash {
    Solid,
    Dashed,
    Dotted,
}

#[derive(Clone, Debug)]
pub struct Prim {
    pub pts: Vec<Pos2>,
    pub closed: bool,
    pub fill: Fill,
    pub stroke: bool,
    pub dash: Dash,
    pub width: f32,
}

impl Prim {
    fn poly(pts: Vec<Pos2>, fill: Fill) -> Self {
        Prim { pts, closed: true, fill, stroke: true, dash: Dash::Solid, width: 1.0 }
    }
    fn line(pts: Vec<Pos2>) -> Self {
        Prim { pts, closed: false, fill: Fill::None, stroke: true, dash: Dash::Solid, width: 1.0 }
    }
    fn dashed(mut self) -> Self {
        self.dash = Dash::Dashed;
        self
    }
    fn width(mut self, w: f32) -> Self {
        self.width = w;
        self
    }
    fn no_stroke(mut self) -> Self {
        self.stroke = false;
        self
    }
}

/// Vector art for the small markers inside shapes (BPMN event types, gateways, history...).
/// Drawn as lines so it looks the same everywhere, whatever fonts are installed.
pub fn marker(name: &str, r: Rect) -> Option<Vec<Prim>> {
    let s = r.width().min(r.height()) * 0.42;
    let c = r.center();
    let h = s / 2.0;
    let p = |x: f32, y: f32| c + vec2(x * h, y * h);
    let thick = (s * 0.12).clamp(1.2, 3.0);
    let prims = match name {
        "@plus" => vec![Prim::line(vec![p(0.0, -1.0), p(0.0, 1.0)]).width(thick), Prim::line(vec![p(-1.0, 0.0), p(1.0, 0.0)]).width(thick)],
        "@cross" => vec![Prim::line(vec![p(-0.8, -0.8), p(0.8, 0.8)]).width(thick), Prim::line(vec![p(0.8, -0.8), p(-0.8, 0.8)]).width(thick)],
        "@asterisk" => vec![
            Prim::line(vec![p(0.0, -1.0), p(0.0, 1.0)]).width(thick),
            Prim::line(vec![p(-1.0, 0.0), p(1.0, 0.0)]).width(thick),
            Prim::line(vec![p(-0.7, -0.7), p(0.7, 0.7)]).width(thick),
            Prim::line(vec![p(0.7, -0.7), p(-0.7, 0.7)]).width(thick),
        ],
        "@ring" => vec![Prim::poly(ellipse_pts(c, vec2(h * 0.8, h * 0.8), 32), Fill::None).width(thick)],
        "@disc" => vec![Prim::poly(ellipse_pts(c, vec2(h * 0.9, h * 0.9), 32), Fill::Ink)],
        "@pentagon" => {
            let pts = (0..5).map(|i| {
                let a = -PI / 2.0 + i as f32 * TAU / 5.0;
                p(a.cos() * 0.9, a.sin() * 0.9)
            });
            vec![Prim::poly(pts.collect(), Fill::None)]
        }
        "@envelope" => vec![
            Prim::poly(vec![p(-1.0, -0.65), p(1.0, -0.65), p(1.0, 0.65), p(-1.0, 0.65)], Fill::None),
            Prim::line(vec![p(-1.0, -0.65), p(0.0, 0.1), p(1.0, -0.65)]),
        ],
        "@clock" => vec![
            Prim::poly(ellipse_pts(c, vec2(h * 0.95, h * 0.95), 32), Fill::Paper),
            Prim::line(vec![p(0.0, -0.7), p(0.0, 0.0), p(0.5, 0.25)]),
        ],
        "@bolt" => vec![Prim::poly(vec![p(0.15, -1.0), p(-0.6, 0.15), p(-0.05, 0.1), p(-0.25, 1.0), p(0.6, -0.2), p(0.05, -0.15)], Fill::None)],
        "@triangle" => vec![Prim::poly(vec![p(0.0, -0.9), p(0.9, 0.7), p(-0.9, 0.7)], Fill::None)],
        "@escalation" => vec![Prim::poly(vec![p(0.0, -1.0), p(0.7, 0.8), p(0.0, 0.2), p(-0.7, 0.8)], Fill::None)],
        "@rewind" => vec![
            Prim::poly(vec![p(0.0, -0.6), p(0.0, 0.6), p(-0.9, 0.0)], Fill::None),
            Prim::poly(vec![p(0.9, -0.6), p(0.9, 0.6), p(0.0, 0.0)], Fill::None),
        ],
        "@arrow" => vec![Prim::poly(vec![p(-0.9, -0.3), p(0.1, -0.3), p(0.1, -0.7), p(0.9, 0.0), p(0.1, 0.7), p(0.1, 0.3), p(-0.9, 0.3)], Fill::None)],
        "@rule" => {
            let mut v = vec![Prim::poly(vec![p(-0.8, -0.9), p(0.8, -0.9), p(0.8, 0.9), p(-0.8, 0.9)], Fill::Paper)];
            for y in [-0.45, 0.0, 0.45] {
                v.push(Prim::line(vec![p(-0.55, y), p(0.55, y)]));
            }
            v
        }
        "@and" => vec![Prim::line(vec![p(-0.7, 0.7), p(0.0, -0.7), p(0.7, 0.7)]).width(thick)],
        "@or" => vec![Prim::line(vec![p(-0.7, -0.7), p(0.0, 0.7), p(0.7, -0.7)]).width(thick)],
        "@person" => vec![
            Prim::poly(ellipse_pts(p(0.0, -0.45), vec2(h * 0.4, h * 0.4), 24), Fill::None),
            Prim::line(arc(p(0.0, 0.95), vec2(h * 0.8, h * 0.8), PI, TAU, 16)),
        ],
        "@stars" => {
            // Five small stars across the shape, the last one left empty.
            let step = r.width() / 5.0;
            let rad = (step * 0.4).min(r.height() * 0.4);
            (0..5)
                .map(|i| {
                    let sc = pos2(r.left() + step * (i as f32 + 0.5), c.y);
                    let pts = (0..10)
                        .map(|k| {
                            let a = -PI / 2.0 + k as f32 * PI / 5.0;
                            let rr = if k % 2 == 0 { rad } else { rad * 0.45 };
                            sc + vec2(a.cos() * rr, a.sin() * rr)
                        })
                        .collect();
                    Prim::poly(pts, if i < 4 { Fill::Ink } else { Fill::None })
                })
                .collect()
        }
        _ => return None,
    };
    Some(prims)
}

/// Where the name goes relative to the shape.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum LabelAt {
    Center,
    Top,
    Below,
    LeftColumn,
    TopColumn,
    Hidden,
}

fn ellipse_pts(c: Pos2, r: Vec2, n: usize) -> Vec<Pos2> {
    (0..n)
        .map(|i| {
            let a = i as f32 / n as f32 * TAU;
            c + vec2(a.cos() * r.x, a.sin() * r.y)
        })
        .collect()
}

fn arc(c: Pos2, r: Vec2, from: f32, to: f32, n: usize) -> Vec<Pos2> {
    (0..=n)
        .map(|i| {
            let a = from + (to - from) * i as f32 / n as f32;
            c + vec2(a.cos() * r.x, a.sin() * r.y)
        })
        .collect()
}

fn rect_pts(r: Rect) -> Vec<Pos2> {
    vec![r.left_top(), r.right_top(), r.right_bottom(), r.left_bottom()]
}

fn round_rect_pts(r: Rect, rad: f32) -> Vec<Pos2> {
    let rad = rad.min(r.width() / 2.0).min(r.height() / 2.0);
    let mut v = Vec::new();
    let corners = [
        (pos2(r.right() - rad, r.top() + rad), -PI / 2.0),
        (pos2(r.right() - rad, r.bottom() - rad), 0.0),
        (pos2(r.left() + rad, r.bottom() - rad), PI / 2.0),
        (pos2(r.left() + rad, r.top() + rad), PI),
    ];
    for (c, start) in corners {
        v.extend(arc(c, vec2(rad, rad), start, start + PI / 2.0, 6));
    }
    v
}

fn chamfer_pts(r: Rect, c: f32) -> Vec<Pos2> {
    let c = c.min(r.width() / 3.0).min(r.height() / 3.0);
    vec![
        pos2(r.left() + c, r.top()),
        pos2(r.right() - c, r.top()),
        pos2(r.right(), r.top() + c),
        pos2(r.right(), r.bottom() - c),
        pos2(r.right() - c, r.bottom()),
        pos2(r.left() + c, r.bottom()),
        pos2(r.left(), r.bottom() - c),
        pos2(r.left(), r.top() + c),
    ]
}

fn wave_bottom(r: Rect, amp: f32) -> Vec<Pos2> {
    let mut v = vec![r.left_top(), r.right_top()];
    let n = 16;
    for i in 0..=n {
        let t = 1.0 - i as f32 / n as f32;
        let x = r.left() + r.width() * t;
        let y = r.bottom() - amp + (t * TAU).sin() * amp;
        v.push(pos2(x, y));
    }
    v
}

/// The primitives that draw `shape` filling `r`.
pub fn outline(shape: Shape, r: Rect) -> Vec<Prim> {
    use Fill::*;
    use Shape::*;
    let c = r.center();
    let (w, h) = (r.width(), r.height());
    let mut v: Vec<Prim> = Vec::new();
    match shape {
        Rect | Classifier | Input | Combo | List | Toolbar | Image | Slider | Progress
        | InternalStorage | Subroutine => {
            v.push(Prim::poly(rect_pts(r), if shape == Image { Paper } else { Body }));
            match shape {
                Subroutine => {
                    let d = (w * 0.08).min(12.0);
                    v.push(Prim::line(vec![pos2(r.left() + d, r.top()), pos2(r.left() + d, r.bottom())]));
                    v.push(Prim::line(vec![pos2(r.right() - d, r.top()), pos2(r.right() - d, r.bottom())]));
                }
                InternalStorage => {
                    v.push(Prim::line(vec![pos2(r.left() + 12.0, r.top()), pos2(r.left() + 12.0, r.bottom())]));
                    v.push(Prim::line(vec![pos2(r.left(), r.top() + 12.0), pos2(r.right(), r.top() + 12.0)]));
                }
                Image => {
                    v.push(Prim::line(vec![r.left_top(), r.right_bottom()]));
                    v.push(Prim::line(vec![r.right_top(), r.left_bottom()]));
                }
                Combo => {
                    let bx = egui_rect(pos2(r.right() - h, r.top()), r.right_bottom());
                    v.push(Prim::line(vec![bx.left_top(), bx.left_bottom()]));
                    let m = bx.center();
                    v.push(Prim::poly(
                        vec![m + vec2(-5.0, -2.5), m + vec2(5.0, -2.5), m + vec2(0.0, 3.5)],
                        Ink,
                    ));
                }
                List => {
                    let mut y = r.top() + 26.0;
                    while y < r.bottom() - 4.0 {
                        v.push(Prim::line(vec![pos2(r.left(), y), pos2(r.right(), y)]).width(0.6));
                        y += 24.0;
                    }
                }
                Toolbar => {
                    let n = ((w / 80.0).floor() as i32).max(2);
                    for i in 1..n {
                        let x = r.left() + w * i as f32 / n as f32;
                        v.push(Prim::line(vec![pos2(x, r.top() + 6.0), pos2(x, r.bottom() - 6.0)]).width(0.6));
                    }
                }
                Progress => {
                    let f = egui_rect(r.left_top(), pos2(r.left() + w * 0.6, r.bottom()));
                    v.push(Prim::poly(rect_pts(f), Ink).no_stroke());
                }
                Slider => {
                    let y = c.y;
                    v.clear();
                    v.push(Prim::poly(rect_pts(egui_rect(pos2(r.left(), y - 2.0), pos2(r.right(), y + 2.0))), Body));
                    v.push(Prim::poly(ellipse_pts(pos2(r.left() + w * 0.4, y), vec2(h / 2.0, h / 2.0), 20), Paper));
                }
                _ => {}
            }
        }
        RoundRect | Button | SubProcess => {
            let rad = if shape == Button { 8.0 } else { 10.0 };
            v.push(Prim::poly(round_rect_pts(r, rad), Body));
            if shape == SubProcess {
                let b = egui_rect(pos2(c.x - 7.0, r.bottom() - 16.0), pos2(c.x + 7.0, r.bottom() - 2.0));
                v.push(Prim::poly(rect_pts(b), None));
                v.push(Prim::line(vec![pos2(b.left() + 3.0, b.center().y), pos2(b.right() - 3.0, b.center().y)]));
                v.push(Prim::line(vec![pos2(b.center().x, b.top() + 3.0), pos2(b.center().x, b.bottom() - 3.0)]));
            }
        }
        Stadium => v.push(Prim::poly(round_rect_pts(r, h / 2.0), Body)),
        DashedRoundRect => v.push(Prim::poly(round_rect_pts(r, 14.0), Body).dashed()),
        Group => v.push(Prim::poly(round_rect_pts(r, 8.0), Body).dashed()),
        Ellipse | Circle | DashedEllipse | DoubleEllipse | HollowDot | Radio => {
            let (cc, rr) = if shape == Radio {
                let rr = (h / 2.0).min(9.0);
                (pos2(r.left() + rr, c.y), vec2(rr, rr))
            } else {
                (c, vec2(w / 2.0, h / 2.0))
            };
            let p = Prim::poly(ellipse_pts(cc, rr, 48), if shape == HollowDot { Paper } else { Body });
            v.push(if shape == DashedEllipse { p.dashed() } else { p });
            if shape == DoubleEllipse {
                v.push(Prim::poly(ellipse_pts(c, vec2(w / 2.0 - 4.0, h / 2.0 - 4.0), 48), None));
            }
            if shape == Radio {
                v.push(Prim::poly(ellipse_pts(cc, rr * 0.45, 20), Ink).no_stroke());
            }
        }
        Checkbox => {
            let s = h.min(18.0);
            let b = egui_rect(pos2(r.left(), c.y - s / 2.0), pos2(r.left() + s, c.y + s / 2.0));
            v.push(Prim::poly(rect_pts(b), Paper));
            v.push(Prim::line(vec![
                b.left_center() + vec2(3.0, 0.0),
                pos2(b.left() + s * 0.42, b.bottom() - 4.0),
                b.right_top() + vec2(-3.0, 4.0),
            ]).width(1.6));
        }
        Diamond | DoubleDiamond => {
            let pts = vec![pos2(c.x, r.top()), pos2(r.right(), c.y), pos2(c.x, r.bottom()), pos2(r.left(), c.y)];
            v.push(Prim::poly(pts, Body));
            if shape == DoubleDiamond {
                let i = r.shrink2(vec2(w * 0.12, h * 0.12));
                v.push(Prim::poly(vec![pos2(c.x, i.top()), pos2(i.right(), c.y), pos2(c.x, i.bottom()), pos2(i.left(), c.y)], None));
            }
        }
        AssociativeEntity => {
            v.push(Prim::poly(rect_pts(r), Body));
            v.push(Prim::poly(vec![pos2(c.x, r.top()), pos2(r.right(), c.y), pos2(c.x, r.bottom()), pos2(r.left(), c.y)], None));
        }
        DoubleRect => {
            v.push(Prim::poly(rect_pts(r), Body));
            v.push(Prim::poly(rect_pts(r.shrink(4.0)), None));
        }
        Hexagon => {
            let d = (w * 0.18).min(h * 0.5);
            v.push(Prim::poly(
                vec![pos2(r.left() + d, r.top()), pos2(r.right() - d, r.top()), pos2(r.right(), c.y),
                     pos2(r.right() - d, r.bottom()), pos2(r.left() + d, r.bottom()), pos2(r.left(), c.y)],
                Body,
            ));
        }
        Octagon => v.push(Prim::poly(chamfer_pts(r, 10.0), Body)),
        Parallelogram => {
            let d = w * 0.15;
            v.push(Prim::poly(vec![pos2(r.left() + d, r.top()), r.right_top(), pos2(r.right() - d, r.bottom()), r.left_bottom()], Body));
        }
        Trapezoid => {
            let d = w * 0.15;
            v.push(Prim::poly(vec![r.left_top(), r.right_top(), pos2(r.right() - d, r.bottom()), pos2(r.left() + d, r.bottom())], Body));
        }
        ManualInput => v.push(Prim::poly(vec![pos2(r.left(), r.top() + h * 0.3), r.right_top(), r.right_bottom(), r.left_bottom()], Body)),
        TriangleDown => v.push(Prim::poly(vec![r.left_top(), r.right_top(), pos2(c.x, r.bottom())], Body)),
        OffPage => v.push(Prim::poly(vec![r.left_top(), r.right_top(), pos2(r.right(), r.top() + h * 0.6), pos2(c.x, r.bottom()), pos2(r.left(), r.top() + h * 0.6)], Body)),
        Chevron => {
            let d = (w * 0.2).min(h * 0.5);
            v.push(Prim::poly(vec![r.left_top(), pos2(r.right() - d, r.top()), pos2(r.right(), c.y), pos2(r.right() - d, r.bottom()), r.left_bottom(), pos2(r.left() + d, c.y)], Body));
        }
        SendSignal => {
            let d = (w * 0.2).min(h * 0.5);
            v.push(Prim::poly(vec![r.left_top(), pos2(r.right() - d, r.top()), pos2(r.right(), c.y), pos2(r.right() - d, r.bottom()), r.left_bottom()], Body));
        }
        AcceptEvent => {
            let d = (w * 0.2).min(h * 0.5);
            v.push(Prim::poly(vec![r.left_top(), r.right_top(), r.right_bottom(), r.left_bottom(), pos2(r.left() + d, c.y)], Body));
        }
        Hourglass => v.push(Prim::poly(vec![r.left_top(), r.right_top(), r.left_bottom(), r.right_bottom()], Body)),
        Delay => {
            let rad = h / 2.0;
            let mut pts = vec![r.left_top(), pos2(r.right() - rad, r.top())];
            pts.extend(arc(pos2(r.right() - rad, c.y), vec2(rad, rad), -PI / 2.0, PI / 2.0, 16));
            pts.push(r.left_bottom());
            v.push(Prim::poly(pts, Body));
        }
        Display => {
            let rad = h / 2.0;
            let mut pts = vec![pos2(r.left(), c.y), pos2(r.left() + w * 0.15, r.top()), pos2(r.right() - rad, r.top())];
            pts.extend(arc(pos2(r.right() - rad, c.y), vec2(rad, rad), -PI / 2.0, PI / 2.0, 16));
            pts.push(pos2(r.left() + w * 0.15, r.bottom()));
            v.push(Prim::poly(pts, Body));
        }
        StoredData => {
            let rx = (w * 0.12).max(6.0);
            let mut pts = arc(pos2(r.left() + rx, c.y), vec2(rx, h / 2.0), PI / 2.0, 1.5 * PI, 16);
            pts.extend(arc(pos2(r.right(), c.y), vec2(rx, h / 2.0), -PI / 2.0, -1.5 * PI, 16));
            v.push(Prim::poly(pts, Body));
        }
        Document => v.push(Prim::poly(wave_bottom(r, (h * 0.08).max(3.0)), Body)),
        MultiDocument => {
            let o = 6.0;
            let back = egui_rect(r.left_top() + vec2(2.0 * o, 0.0), r.right_bottom() - vec2(0.0, 2.0 * o));
            let mid = back.translate(vec2(-o, o));
            let front = mid.translate(vec2(-o, o));
            v.push(Prim::poly(rect_pts(back), Body));
            v.push(Prim::poly(rect_pts(mid), Body));
            v.push(Prim::poly(wave_bottom(front, 4.0), Body));
        }
        Cylinder => {
            let ry = (h * 0.12).min(14.0);
            let mut body = arc(pos2(c.x, r.top() + ry), vec2(w / 2.0, ry), PI, 0.0, 20);
            body.extend(arc(pos2(c.x, r.bottom() - ry), vec2(w / 2.0, ry), 0.0, PI, 20));
            v.push(Prim::poly(body, Body));
            v.push(Prim::line(arc(pos2(c.x, r.top() + ry), vec2(w / 2.0, ry), 0.0, PI, 20)));
        }
        Pipe => {
            let rx = (w * 0.08).min(14.0);
            let mut body = arc(pos2(r.left() + rx, c.y), vec2(rx, h / 2.0), PI / 2.0, 1.5 * PI, 16);
            body.extend(arc(pos2(r.right() - rx, c.y), vec2(rx, h / 2.0), -PI / 2.0, PI / 2.0, 16));
            v.push(Prim::poly(body, Body));
            v.push(Prim::line(arc(pos2(r.right() - rx, c.y), vec2(rx, h / 2.0), PI / 2.0, 1.5 * PI, 16)));
        }
        Note => {
            let f = 12.0f32.min(w / 3.0).min(h / 3.0);
            v.push(Prim::poly(vec![r.left_top(), pos2(r.right() - f, r.top()), pos2(r.right(), r.top() + f), r.right_bottom(), r.left_bottom()], Body));
            v.push(Prim::line(vec![pos2(r.right() - f, r.top()), pos2(r.right() - f, r.top() + f), pos2(r.right(), r.top() + f)]));
        }
        Annotation => {
            v.push(Prim::line(vec![pos2(r.left() + 12.0, r.top()), r.left_top(), r.left_bottom(), pos2(r.left() + 12.0, r.bottom())]));
        }
        Callout => {
            let b = egui_rect(r.left_top(), pos2(r.right(), r.bottom() - h * 0.25));
            let mut pts = round_rect_pts(b, 10.0);
            // Splice a tail into the bottom edge (bottom edge runs right→left in round_rect_pts).
            let idx = pts.iter().position(|p| p.y >= b.bottom() - 0.01 && p.x < b.center().x).unwrap_or(pts.len() / 2);
            pts.insert(idx, pos2(b.left() + w * 0.3, b.bottom()));
            pts.insert(idx, pos2(b.left() + w * 0.2, r.bottom()));
            pts.insert(idx, pos2(b.left() + w * 0.42, b.bottom()));
            v.push(Prim::poly(pts, Body));
        }
        Text => {}
        Package => {
            let tab = egui_rect(r.left_top(), pos2(r.left() + (w * 0.4).min(110.0), r.top() + 20.0));
            let body = egui_rect(pos2(r.left(), tab.bottom()), r.right_bottom());
            v.push(Prim::poly(rect_pts(tab), Body));
            v.push(Prim::poly(rect_pts(body), Body));
        }
        Component => {
            v.push(Prim::poly(rect_pts(r), Body));
            let ic = egui_rect(pos2(r.right() - 26.0, r.top() + 8.0), pos2(r.right() - 10.0, r.top() + 26.0));
            v.push(Prim::poly(rect_pts(ic), Body));
            for dy in [4.0, 11.0] {
                let t = egui_rect(pos2(ic.left() - 4.0, ic.top() + dy), pos2(ic.left() + 4.0, ic.top() + dy + 4.0));
                v.push(Prim::poly(rect_pts(t), Body));
            }
        }
        Node3D => {
            let d = 12.0f32.min(w / 4.0).min(h / 4.0);
            let front = egui_rect(pos2(r.left(), r.top() + d), pos2(r.right() - d, r.bottom()));
            v.push(Prim::poly(vec![pos2(r.left(), r.top() + d), pos2(r.left() + d, r.top()), r.right_top(), pos2(r.right() - d, r.top() + d)], Body));
            v.push(Prim::poly(vec![pos2(r.right() - d, r.top() + d), r.right_top(), pos2(r.right(), r.bottom() - d), pos2(r.right() - d, r.bottom())], Body));
            v.push(Prim::poly(rect_pts(front), Body));
        }
        Frame => {
            v.push(Prim::poly(rect_pts(r), Body));
            let tw = (w * 0.35).clamp(40.0, 140.0);
            v.push(Prim::poly(vec![r.left_top(), pos2(r.left() + tw, r.top()), pos2(r.left() + tw, r.top() + 12.0), pos2(r.left() + tw - 8.0, r.top() + 20.0), pos2(r.left(), r.top() + 20.0)], Paper));
        }
        Window => {
            v.push(Prim::poly(round_rect_pts(r, 6.0), Body));
            v.push(Prim::line(vec![pos2(r.left(), r.top() + 24.0), pos2(r.right(), r.top() + 24.0)]));
            for i in 0..3 {
                let cc = pos2(r.left() + 12.0 + i as f32 * 12.0, r.top() + 12.0);
                v.push(Prim::poly(ellipse_pts(cc, vec2(3.5, 3.5), 12), Paper));
            }
        }
        OpenRect => {
            v.push(Prim::poly(rect_pts(r), Body).no_stroke());
            v.push(Prim::line(vec![r.right_top(), r.left_top(), r.left_bottom(), r.right_bottom()]));
            v.push(Prim::line(vec![pos2(r.left() + 24.0, r.top()), pos2(r.left() + 24.0, r.bottom())]));
        }
        PoolH => {
            v.push(Prim::poly(rect_pts(r), Body));
            v.push(Prim::line(vec![pos2(r.left() + 30.0, r.top()), pos2(r.left() + 30.0, r.bottom())]));
        }
        PoolV => {
            v.push(Prim::poly(rect_pts(r), Body));
            v.push(Prim::line(vec![pos2(r.left(), r.top() + 30.0), pos2(r.right(), r.top() + 30.0)]));
        }
        Lifeline => {
            let head = egui_rect(r.left_top(), pos2(r.right(), r.top() + 40.0));
            v.push(Prim::poly(rect_pts(head), Body));
            v.push(Prim::line(vec![pos2(c.x, head.bottom()), pos2(c.x, r.bottom())]).dashed());
        }
        BoundaryLifeline | ControlLifeline | EntityLifeline => {
            // The robustness icon (its circle centred on the lifeline), the name under it, then
            // the dashed lifeline.
            let icon = match shape {
                BoundaryLifeline => Boundary,
                ControlLifeline => Control,
                _ => EntityIcon,
            };
            let head = eframe::egui::Rect::from_center_size(pos2(c.x - 6.0, r.top() + ACTOR_HEAD / 2.0), vec2(46.0, ACTOR_HEAD - 5.0));
            v.extend(outline(icon, head));
            if h > ACTOR_HEAD + LIFELINE_NAME {
                v.push(Prim::line(vec![pos2(c.x, r.top() + ACTOR_HEAD + LIFELINE_NAME), pos2(c.x, r.bottom())]).dashed());
            }
        }
        ActorLifeline => {
            // A stick figure in the top 50 units, then the dashed lifeline down the rest.
            let fig = egui_rect(pos2(c.x - 12.0, r.top()), pos2(c.x + 12.0, r.top() + (ACTOR_HEAD).min(h)));
            let s = fig.width() / 2.0;
            let head_c = pos2(c.x, fig.top() + s * 0.6);
            v.push(Prim::poly(ellipse_pts(head_c, vec2(s * 0.55, s * 0.55), 24), Body));
            let hip = fig.top() + fig.height() * 0.62;
            v.push(Prim::line(vec![pos2(c.x, fig.top() + s * 1.2), pos2(c.x, hip)]));
            v.push(Prim::line(vec![pos2(fig.left(), fig.top() + fig.height() * 0.36), pos2(fig.right(), fig.top() + fig.height() * 0.36)]));
            v.push(Prim::line(vec![fig.left_bottom(), pos2(c.x, hip), fig.right_bottom()]));
            if h > ACTOR_HEAD + LIFELINE_NAME {
                v.push(Prim::line(vec![pos2(c.x, r.top() + ACTOR_HEAD + LIFELINE_NAME), pos2(c.x, r.bottom())]).dashed());
            }
        }
        Actor => {
            let s = (w.min(h * 0.5)) / 2.0;
            let head_c = pos2(c.x, r.top() + s * 0.6);
            v.push(Prim::poly(ellipse_pts(head_c, vec2(s * 0.55, s * 0.55), 24), Body));
            let neck = r.top() + s * 1.2;
            let hip = r.top() + h * 0.62;
            v.push(Prim::line(vec![pos2(c.x, neck), pos2(c.x, hip)]));
            v.push(Prim::line(vec![pos2(r.left(), r.top() + h * 0.36), pos2(r.right(), r.top() + h * 0.36)]));
            v.push(Prim::line(vec![r.left_bottom(), pos2(c.x, hip), r.right_bottom()]));
        }
        Person => {
            let hr = (h * 0.2).min(w * 0.25);
            v.push(Prim::poly(ellipse_pts(pos2(c.x, r.top() + hr), vec2(hr, hr), 32), Body));
            let body = egui_rect(pos2(r.left(), r.top() + hr * 1.8), r.right_bottom());
            v.push(Prim::poly(round_rect_pts(body, 18.0), Body));
        }
        Boundary | Control | EntityIcon => {
            let rr = (h / 2.0).min(w / 2.0 - 6.0);
            let cc = pos2(c.x + 6.0, c.y);
            v.push(Prim::poly(ellipse_pts(cc, vec2(rr, rr), 32), Body));
            match shape {
                Boundary => {
                    v.push(Prim::line(vec![pos2(r.left(), c.y - rr), pos2(r.left(), c.y + rr)]));
                    v.push(Prim::line(vec![pos2(r.left(), c.y), pos2(cc.x - rr, c.y)]));
                }
                Control => {
                    let t = pos2(cc.x, cc.y - rr);
                    v.push(Prim::line(vec![t + vec2(6.0, -5.0), t, t + vec2(6.0, 5.0)]));
                }
                _ => v.push(Prim::line(vec![pos2(cc.x - rr, c.y + rr), pos2(cc.x + rr, c.y + rr)])),
            }
        }
        InitialDot | Dot => v.push(Prim::poly(ellipse_pts(c, vec2(w / 2.0, h / 2.0), 24), Ink)),
        Bullseye => {
            v.push(Prim::poly(ellipse_pts(c, vec2(w / 2.0, h / 2.0), 32), Paper));
            v.push(Prim::poly(ellipse_pts(c, vec2(w / 2.0 - 5.0, h / 2.0 - 5.0), 32), Ink).no_stroke());
        }
        CircleX | Cross => {
            let k = std::f32::consts::FRAC_1_SQRT_2;
            if shape == CircleX {
                v.push(Prim::poly(ellipse_pts(c, vec2(w / 2.0, h / 2.0), 32), Paper));
            }
            let (dx, dy) = (w / 2.0 * k, h / 2.0 * k);
            v.push(Prim::line(vec![c + vec2(-dx, -dy), c + vec2(dx, dy)]).width(1.5));
            v.push(Prim::line(vec![c + vec2(dx, -dy), c + vec2(-dx, dy)]).width(1.5));
        }
        EventStart => v.push(Prim::poly(ellipse_pts(c, vec2(w / 2.0, h / 2.0), 32), Body).width(1.2)),
        EventIntermediate => {
            v.push(Prim::poly(ellipse_pts(c, vec2(w / 2.0, h / 2.0), 32), Body));
            v.push(Prim::poly(ellipse_pts(c, vec2(w / 2.0 - 3.0, h / 2.0 - 3.0), 32), None));
        }
        EventEnd => v.push(Prim::poly(ellipse_pts(c, vec2(w / 2.0, h / 2.0), 32), Body).width(3.0)),
        Pin => v.push(Prim::poly(rect_pts(r), Paper)),
        Bar => v.push(Prim::poly(rect_pts(r), Ink)),
        HLine => v.push(Prim::line(vec![r.left_center(), r.right_center()]).width(1.5)),
        Freehand => {
            let pts = (0..=24)
                .map(|i| {
                    let t = i as f32 / 24.0;
                    pos2(r.left() + w * t, c.y + (t * TAU * 1.5).sin() * h * 0.35)
                })
                .collect();
            v.push(Prim::line(pts).width(1.6));
        }
    }
    v
}

fn egui_rect(a: Pos2, b: Pos2) -> Rect {
    Rect::from_two_pos(a, b)
}

pub fn label_at(shape: Shape) -> LabelAt {
    use Shape::*;
    match shape {
        Actor | EventStart | EventIntermediate | EventEnd | Dot | HollowDot | InitialDot
        | Bullseye | CircleX | Pin | Boundary | Control | EntityIcon | Hourglass | Cross => {
            LabelAt::Below
        }
        Bar | HLine | Freehand | Progress | Slider => LabelAt::Hidden,
        Package | Frame | Group | DashedRoundRect | Node3D | Window | Lifeline | ActorLifeline | BoundaryLifeline
        | ControlLifeline | EntityLifeline | Classifier => {
            LabelAt::Top
        }
        PoolH => LabelAt::LeftColumn,
        PoolV => LabelAt::TopColumn,
        _ => LabelAt::Center,
    }
}

/// Small shapes whose label goes below should still get one when they are big diamonds.
pub fn label_at_sized(shape: Shape, size: Vec2) -> LabelAt {
    if shape == Shape::Diamond && size.x < 50.0 {
        return LabelAt::Below;
    }
    if (shape == Shape::Circle) && size.x < 40.0 {
        return LabelAt::Below;
    }
    label_at(shape)
}

/// Shapes that hold other shapes: dragging them drags what's inside.
pub fn is_container(shape: Shape) -> bool {
    use Shape::*;
    matches!(
        shape,
        Package | Frame | Group | DashedRoundRect | Node3D | PoolH | PoolV | Window | SubProcess
    )
}

/// Where a saved connector end at `p` attaches to a node. Lifelines take it at its own height. A
/// point on or near a box's edge (a .vpp message saves its ends right on a thin activation bar)
/// goes to the nearest spot on that edge. Anything else goes onto the outline toward the shape's
/// centre, so an end never floats in empty space.
pub fn attach_point(shape: Shape, r: Rect, p: Pos2) -> Pos2 {
    use Shape::*;
    let round = matches!(
        shape,
        Ellipse | Circle | DashedEllipse | DoubleEllipse | InitialDot | Bullseye | CircleX | EventStart | EventIntermediate | EventEnd | Dot | HollowDot | Diamond | DoubleDiamond
    );
    if is_lifeline(shape) || round || !r.expand(6.0).contains(p) {
        return boundary_point(shape, r, p);
    }
    if !r.contains(p) {
        return r.clamp(p);
    }
    // Inside: the closest side.
    let (l, rt, t, b) = (p.x - r.left(), r.right() - p.x, p.y - r.top(), r.bottom() - p.y);
    let m = l.min(rt).min(t).min(b);
    if m > 6.0 {
        return boundary_point(shape, r, p);
    }
    if m == l {
        pos2(r.left(), p.y)
    } else if m == rt {
        pos2(r.right(), p.y)
    } else if m == t {
        pos2(p.x, r.top())
    } else {
        pos2(p.x, r.bottom())
    }
}

/// Where a line from `toward` meets the outline of a node at `r`.
pub fn boundary_point(shape: Shape, r: Rect, toward: Pos2) -> Pos2 {
    use Shape::*;
    let c = r.center();
    let d = toward - c;
    if d.length_sq() < 1e-6 {
        return c;
    }
    let (hw, hh) = (r.width() / 2.0, r.height() / 2.0);
    match shape {
        Ellipse | Circle | DashedEllipse | DoubleEllipse | InitialDot | Bullseye | CircleX
        | EventStart | EventIntermediate | EventEnd | Dot | HollowDot => {
            let t = 1.0 / ((d.x / hw).powi(2) + (d.y / hh).powi(2)).sqrt();
            c + d * t
        }
        Diamond | DoubleDiamond => {
            let t = 1.0 / (d.x.abs() / hw + d.y.abs() / hh);
            c + d * t
        }
        Lifeline => {
            // Messages attach to the dashed line at their own height.
            if toward.y > r.top() + 40.0 && toward.y < r.bottom() {
                pos2(c.x, toward.y)
            } else {
                rect_hit(r, c, d)
            }
        }
        ActorLifeline | BoundaryLifeline | ControlLifeline | EntityLifeline => {
            if toward.y > r.top() + ACTOR_HEAD + LIFELINE_NAME && toward.y < r.bottom() {
                pos2(c.x, toward.y)
            } else {
                rect_hit(r, c, d)
            }
        }
        Actor => rect_hit(r.expand2(vec2(4.0, 0.0)), c, d),
        _ => rect_hit(r, c, d),
    }
}

fn rect_hit(r: Rect, c: Pos2, d: Vec2) -> Pos2 {
    let (hw, hh) = (r.width() / 2.0, r.height() / 2.0);
    let tx = if d.x.abs() > 1e-6 { hw / d.x.abs() } else { f32::INFINITY };
    let ty = if d.y.abs() > 1e-6 { hh / d.y.abs() } else { f32::INFINITY };
    c + d * tx.min(ty)
}

/// Arrow-end decoration at `tip`, pointing along `dir` (unit vector from the line into the tip).
pub fn head_prims(head: Head, tip: Pos2, dir: Vec2) -> (Vec<Prim>, f32) {
    use Fill::*;
    let n = vec2(-dir.y, dir.x);
    let len = 12.0;
    let half = 6.0;
    let back = tip - dir * len;
    match head {
        Head::None => (vec![], 0.0),
        Head::Open => (vec![Prim::line(vec![back + n * half, tip, back - n * half]).width(1.2)], 0.0),
        Head::Filled => (vec![Prim::poly(vec![tip, back + n * half, back - n * half], Ink)], len),
        Head::Hollow => (vec![Prim::poly(vec![tip, back + n * (half + 1.0), back - n * (half + 1.0)], Paper)], len),
        Head::Diamond | Head::FilledDiamond => {
            let mid = tip - dir * len;
            let end = tip - dir * len * 2.0;
            let f = if head == Head::Diamond { Paper } else { Ink };
            (vec![Prim::poly(vec![tip, mid + n * half, end, mid - n * half], f)], len * 2.0)
        }
        Head::Circle | Head::FilledCircle => {
            let c = tip - dir * 4.0;
            let f = if head == Head::Circle { Paper } else { Ink };
            (vec![Prim::poly(ellipse_pts(c, vec2(4.0, 4.0), 16), f)], 8.0)
        }
        Head::CirclePlus => {
            let c = tip - dir * 7.0;
            (
                vec![
                    Prim::poly(ellipse_pts(c, vec2(7.0, 7.0), 20), Paper),
                    Prim::line(vec![c - dir * 7.0, c + dir * 7.0]),
                    Prim::line(vec![c - n * 7.0, c + n * 7.0]),
                ],
                14.0,
            )
        }
        Head::Crow => (
            vec![
                Prim::line(vec![tip + n * half, back, tip - n * half]),
                Prim::line(vec![back, tip]),
                Prim::line(vec![back - dir * 4.0 + n * half, back - dir * 4.0 - n * half]),
            ],
            0.0,
        ),
        Head::Bar => (
            vec![
                Prim::line(vec![back + n * half, back - n * half]),
                Prim::line(vec![back - dir * 4.0 + n * half, back - dir * 4.0 - n * half]),
            ],
            0.0,
        ),
    }
}

/// Split a polygon into triangles (ear clipping). Works for any simple polygon.
pub fn triangulate(pts: &[Pos2]) -> Vec<[usize; 3]> {
    let n = pts.len();
    if n < 3 {
        return vec![];
    }
    let area: f32 = (0..n)
        .map(|i| {
            let (a, b) = (pts[i], pts[(i + 1) % n]);
            a.x * b.y - b.x * a.y
        })
        .sum();
    let mut idx: Vec<usize> = (0..n).collect();
    if area < 0.0 {
        idx.reverse();
    }
    let cross = |a: Pos2, b: Pos2, c: Pos2| (b.x - a.x) * (c.y - a.y) - (b.y - a.y) * (c.x - a.x);
    let inside = |p: Pos2, a: Pos2, b: Pos2, c: Pos2| {
        cross(a, b, p) >= 0.0 && cross(b, c, p) >= 0.0 && cross(c, a, p) >= 0.0
    };
    let mut tris = Vec::new();
    let mut guard = 0;
    while idx.len() > 3 && guard < n * n {
        guard += 1;
        let m = idx.len();
        let mut clipped = false;
        for i in 0..m {
            let (ia, ib, ic) = (idx[(i + m - 1) % m], idx[i], idx[(i + 1) % m]);
            let (a, b, c) = (pts[ia], pts[ib], pts[ic]);
            if cross(a, b, c) <= 1e-6 {
                continue;
            }
            if idx.iter().any(|&j| j != ia && j != ib && j != ic && inside(pts[j], a, b, c)) {
                continue;
            }
            tris.push([ia, ib, ic]);
            idx.remove(i);
            clipped = true;
            break;
        }
        if !clipped {
            // Degenerate input: fall back to a fan over what's left.
            for i in 1..idx.len() - 1 {
                tris.push([idx[0], idx[i], idx[i + 1]]);
            }
            return tris;
        }
    }
    if idx.len() == 3 {
        tris.push([idx[0], idx[1], idx[2]]);
    }
    tris
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn triangulates_concave() {
        let pts = vec![pos2(0.0, 0.0), pos2(10.0, 0.0), pos2(10.0, 10.0), pos2(5.0, 4.0), pos2(0.0, 10.0)];
        assert_eq!(triangulate(&pts).len(), 3);
    }

    #[test]
    fn boundary_of_rect() {
        let r = Rect::from_min_size(pos2(0.0, 0.0), vec2(100.0, 50.0));
        let p = boundary_point(Shape::Rect, r, pos2(500.0, 25.0));
        assert!((p.x - 100.0).abs() < 0.01);
    }
}
