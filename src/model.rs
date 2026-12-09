//! The project file: diagrams, their shapes and connectors. Saved as readable JSON.

use eframe::egui::{pos2, vec2, Pos2, Rect};
use serde::{Deserialize, Serialize};

pub const FILE_EXTENSION: &str = "vcraft";

#[derive(Clone, Serialize, Deserialize, PartialEq)]
pub struct Project {
    pub name: String,
    pub diagrams: Vec<Diagram>,
    pub next_id: u64,
}

#[derive(Clone, Serialize, Deserialize, PartialEq)]
pub struct Diagram {
    pub id: u64,
    pub name: String,
    /// Diagram type name from the catalog, e.g. "Class Diagram".
    pub kind: String,
    pub nodes: Vec<Node>,
    pub edges: Vec<Edge>,
    /// How connectors are drawn in this diagram.
    #[serde(default)]
    pub connectors: ConnectorStyle,
}

/// Connector styles (the diagram's `connectorStyle` in a .vpp: 0 Rectilinear, 1 Oblique, 2 Curve, 4 Round Oblique,
/// 5 Round Rectilinear).
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
pub enum ConnectorStyle {
    Rectilinear,
    /// Straight lines through any bend points.
    #[default]
    Oblique,
    Curve,
    RoundOblique,
    RoundRectilinear,
}

impl ConnectorStyle {
    pub const ALL: [ConnectorStyle; 5] = [Self::Rectilinear, Self::Oblique, Self::Curve, Self::RoundOblique, Self::RoundRectilinear];

    pub fn label(self) -> &'static str {
        match self {
            Self::Rectilinear => "Rectilinear",
            Self::Oblique => "Oblique",
            Self::Curve => "Curve",
            Self::RoundOblique => "Round Oblique",
            Self::RoundRectilinear => "Round Rectilinear",
        }
    }

    /// From a .vpp `connectorStyle` number.
    pub fn from_vpp(n: i64) -> Option<Self> {
        Some(match n {
            0 => Self::Rectilinear,
            1 => Self::Oblique,
            2 => Self::Curve,
            4 => Self::RoundOblique,
            5 => Self::RoundRectilinear,
            _ => return None,
        })
    }
}

#[derive(Clone, Serialize, Deserialize, PartialEq)]
pub struct Node {
    pub id: u64,
    /// Element type id from the catalog, e.g. "Class".
    pub elem: String,
    pub name: String,
    #[serde(default)]
    pub stereotype: String,
    /// Compartment text; a line of "--" starts a new compartment.
    #[serde(default)]
    pub body: String,
    #[serde(default)]
    pub doc: String,
    /// x, y, width, height in diagram units.
    pub rect: [f32; 4],
    /// Custom fill as RGBA; None uses the element's default colour.
    #[serde(default)]
    pub fill: Option<[u8; 4]>,
    /// Extra named details, in order (a use case's ID, level, status, preconditions...).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub props: Vec<(String, String)>,
    /// The diagram (by id) this shape opens: a package can open its class diagram, a use case
    /// its activity, and so on.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub link: Option<u64>,
}

/// How a detail is entered, after the reference tagged-value types:
/// 0 one line of text, 2 a choice from a list, 4 several lines.
pub enum DetailKind {
    Text,
    Lines,
    Choice(&'static [&'static str]),
}

/// The details a use case carries, in order. "ID" is the short user id and "Primary actors" the actors it serves;
/// those two are fields of the use case itself, not tagged values.
pub const USE_CASE_DETAILS: &[(&str, DetailKind)] = &[
    ("ID", DetailKind::Text),
    ("Primary actors", DetailKind::Text),
    ("Level", DetailKind::Choice(&["Summary", "User", "Subfunction"])),
    ("Complexity", DetailKind::Choice(&["Low", "Medium", "High"])),
    ("Use Case Status", DetailKind::Choice(&["Name Only", "Initial", "Base", "Complete", "Deferred"])),
    ("Implementation Status", DetailKind::Choice(&["Scheduled", "Started", "Partially Complete", "Complete", "Partially Deferred"])),
    ("Preconditions", DetailKind::Lines),
    ("Post-conditions", DetailKind::Lines),
    ("Author", DetailKind::Text),
    ("Assumptions", DetailKind::Lines),
];

impl Node {
    pub fn prop(&self, key: &str) -> &str {
        self.props.iter().find(|(k, _)| k == key).map(|(_, v)| v.as_str()).unwrap_or("")
    }
    /// Set a detail, adding it at the end when new; an empty value removes it.
    pub fn set_prop(&mut self, key: &str, value: String) {
        match self.props.iter().position(|(k, _)| k == key) {
            Some(i) if value.is_empty() => {
                self.props.remove(i);
            }
            Some(i) => self.props[i].1 = value,
            None if !value.is_empty() => self.props.push((key.to_string(), value)),
            None => {}
        }
    }
}

#[derive(Clone, Serialize, Deserialize, PartialEq)]
pub struct Edge {
    pub id: u64,
    pub elem: String,
    pub from: u64,
    pub to: u64,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub doc: String,
    /// Multiplicity / role text at the source and target ends.
    #[serde(default)]
    pub from_label: String,
    #[serde(default)]
    pub to_label: String,
    /// A saved route, kept the way VPP keeps it (`_points` in a .vpp): the first and
    /// middle points are offsets from the start shape's top-left corner, the last from the end
    /// shape's, so the route travels with its shapes. Empty draws a straight line.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub route: Vec<[f32; 2]>,
    /// How far the name, start-end text and end-end text were dragged from their usual spots.
    #[serde(default, skip_serializing_if = "no_offsets")]
    pub label_offsets: [[f32; 2]; 3],
    /// This connector's own style; None follows the diagram (the reference "Follow Diagram", 3).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub style: Option<ConnectorStyle>,
}

fn no_offsets(o: &[[f32; 2]; 3]) -> bool {
    o.iter().all(|p| *p == [0.0, 0.0])
}

impl Node {
    pub fn rect(&self) -> Rect {
        Rect::from_min_size(pos2(self.rect[0], self.rect[1]), vec2(self.rect[2], self.rect[3]))
    }
    pub fn set_rect(&mut self, r: Rect) {
        self.rect = [r.min.x, r.min.y, r.width(), r.height()];
    }
    pub fn translate(&mut self, dx: f32, dy: f32) {
        self.rect[0] += dx;
        self.rect[1] += dy;
    }
}

impl Diagram {
    pub fn new(id: u64, name: String, kind: String) -> Self {
        Diagram { id, name, kind, nodes: vec![], edges: vec![], connectors: ConnectorStyle::default() }
    }
    pub fn node(&self, id: u64) -> Option<&Node> {
        self.nodes.iter().find(|n| n.id == id)
    }
    pub fn node_mut(&mut self, id: u64) -> Option<&mut Node> {
        self.nodes.iter_mut().find(|n| n.id == id)
    }
    pub fn edge(&self, id: u64) -> Option<&Edge> {
        self.edges.iter().find(|e| e.id == id)
    }
    pub fn edge_mut(&mut self, id: u64) -> Option<&mut Edge> {
        self.edges.iter_mut().find(|e| e.id == id)
    }
    /// Removes nodes and edges by id, plus every edge left dangling.
    pub fn remove(&mut self, ids: &[u64]) {
        self.nodes.retain(|n| !ids.contains(&n.id));
        let alive: Vec<u64> = self.nodes.iter().map(|n| n.id).collect();
        self.edges.retain(|e| {
            !ids.contains(&e.id) && alive.contains(&e.from) && alive.contains(&e.to)
        });
    }
    pub fn bounds(&self) -> Option<Rect> {
        self.nodes.iter().map(|n| n.rect()).reduce(|a, b| a.union(b))
    }
}

impl Project {
    pub fn new_id(&mut self) -> u64 {
        self.next_id += 1;
        self.next_id
    }

    pub fn load(path: &std::path::Path) -> Result<Self, String> {
        let text = std::fs::read_to_string(path).map_err(|e| e.to_string())?;
        let mut p: Project = serde_json::from_str(&text).map_err(|e| format!("Not a VisualCraft project: {e}"))?;
        // Keep ids unique even if the file was edited by hand.
        let max = p
            .diagrams
            .iter()
            .flat_map(|d| {
                std::iter::once(d.id)
                    .chain(d.nodes.iter().map(|n| n.id))
                    .chain(d.edges.iter().map(|e| e.id))
            })
            .max()
            .unwrap_or(0);
        p.next_id = p.next_id.max(max);
        Ok(p)
    }

    pub fn save(&self, path: &std::path::Path) -> Result<(), String> {
        let text = serde_json::to_string_pretty(self).map_err(|e| e.to_string())?;
        // Write next to the file first so a crash never leaves half a project.
        let tmp = path.with_extension("vcraft.tmp");
        std::fs::write(&tmp, text).map_err(|e| e.to_string())?;
        std::fs::rename(&tmp, path).map_err(|e| e.to_string())
    }
}

/// A small helper used by the sample project and when placing shapes.
pub fn snap(v: f32, grid: f32) -> f32 {
    (v / grid).round() * grid
}

pub fn snap_pos(p: Pos2, grid: f32) -> Pos2 {
    pos2(snap(p.x, grid), snap(p.y, grid))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn remove_drops_dangling_edges() {
        let mut d = Diagram::new(1, "d".into(), "Class Diagram".into());
        for id in [2, 3] {
            d.nodes.push(Node { id, elem: "Class".into(), name: "A".into(), stereotype: String::new(), body: String::new(), doc: String::new(), rect: [0.0, 0.0, 10.0, 10.0], fill: None, props: vec![], link: None });
        }
        d.edges.push(Edge { id: 4, elem: "Association".into(), from: 2, to: 3, name: String::new(), doc: String::new(), from_label: String::new(), to_label: String::new(), route: vec![], label_offsets: Default::default(), style: None });
        d.remove(&[2]);
        assert!(d.edges.is_empty());
        assert_eq!(d.nodes.len(), 1);
    }

    #[test]
    fn round_trip() {
        let p = Project { name: "p".into(), diagrams: vec![], next_id: 7 };
        let dir = std::env::temp_dir().join("visualcraft_test.vcraft");
        p.save(&dir).unwrap();
        let q = Project::load(&dir).unwrap();
        assert!(q == p);
        let _ = std::fs::remove_file(dir);
    }
}

/// The kind of diagram a new link from a shape makes: what the shape usually stands for in
/// more detail. Anything else gets a diagram like the one it sits in.
pub fn linked_kind(elem: &str, here: &str) -> String {
    let kind = match elem {
        "Package" | "Model" | "Subsystem" | "Component" => "Class Diagram",
        "UseCase" => "Activity Diagram",
        "Class" | "Interface" => "State Machine Diagram",
        "BPSubProcess" | "BPTask" => "BPMN Business Process",
        "Actor" => "Use Case Diagram",
        "Node" => "Deployment Diagram",
        _ => here,
    };
    kind.to_string()
}
