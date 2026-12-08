//! Automatic placement: layers that follow the connectors (parents above children).
//! Used by Arrange > Tidy up layout and when importing files that carry no positions.

use crate::catalog::{Catalog, Head, Kind, Shape};
use crate::model::{snap, Diagram};
use crate::shapes;
use eframe::egui::Pos2;
use std::collections::HashMap;

/// The original's hierarchical layout defaults (vpplatform.jar `v.ddg.z.<init>`, saved by
/// `v.ddg.z.a(v.dzb.i)` as MinimalNodeDistance / MinimalLayerDistance).
pub const NODE_DISTANCE: f32 = 20.0;
pub const LAYER_DISTANCE: f32 = 60.0;

/// Shapes the layered layout may move: not containers and not lifelines.
pub fn movable(d: &Diagram, cat: &Catalog) -> Vec<u64> {
    d.nodes
        .iter()
        .filter(|n| {
            let s = cat.spec(&n.elem).shape();
            !shapes::is_container(s) && s != Shape::Lifeline
        })
        .map(|n| n.id)
        .collect()
}

/// New top-left corners for `ids`, in layers starting at `origin`, snapped to `grid`.
/// Layers run top to bottom, or left to right when `horizontal`; within a layer shapes keep
/// their current order across it.
pub fn layered(d: &Diagram, cat: &Catalog, ids: &[u64], origin: Pos2, grid: f32, horizontal: bool) -> Vec<(u64, f32, f32)> {
    // Edges as (upper, lower). Inheritance-like arrows point at the parent, which goes on top.
    let links: Vec<(u64, u64)> = d
        .edges
        .iter()
        .filter(|e| ids.contains(&e.from) && ids.contains(&e.to) && e.from != e.to)
        .map(|e| match cat.spec(&e.elem).kind {
            Kind::Edge(s) if s.head == Head::Hollow => (e.to, e.from),
            _ => (e.from, e.to),
        })
        .collect();
    let mut level: HashMap<u64, usize> = ids.iter().map(|&id| (id, 0)).collect();
    for _ in 0..ids.len() {
        let mut changed = false;
        for &(a, b) in &links {
            let want = level[&a] + 1;
            if want > level[&b] && want < ids.len() {
                level.insert(b, want);
                changed = true;
            }
        }
        if !changed {
            break;
        }
    }
    let mut rows: Vec<Vec<u64>> = vec![];
    for &id in ids {
        let l = level[&id];
        if rows.len() <= l {
            rows.resize(l + 1, vec![]);
        }
        rows[l].push(id);
    }
    // Work in (across, along) axes: across a layer, then from layer to layer.
    let (a, b) = if horizontal { (1, 0) } else { (0, 1) };
    let rect = |id: u64| d.node(id).map(|n| n.rect).unwrap_or_default();
    for row in &mut rows {
        row.sort_by(|p, q| rect(*p)[a].total_cmp(&rect(*q)[a]));
    }
    let (gap_across, gap_along) = (NODE_DISTANCE, LAYER_DISTANCE);
    let start = [origin.x, origin.y];
    let mut placed = vec![];
    let mut along = start[b];
    for row in &rows {
        let mut across = start[a];
        let depth = row.iter().map(|&id| rect(id)[2 + b]).fold(0.0, f32::max);
        for &id in row {
            let mut pos = [0.0; 2];
            pos[a] = across;
            pos[b] = along;
            placed.push((id, snap(pos[0], grid), snap(pos[1], grid)));
            across += rect(id)[2 + a] + gap_across;
        }
        along += depth + gap_along;
    }
    placed
}
