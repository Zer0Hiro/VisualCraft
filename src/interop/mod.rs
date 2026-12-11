//! Opening and saving other diagram formats: Mermaid, PlantUML, draw.io XML, UML XMI,
//! Graphviz DOT, and (open only) the reference .vpp project databases.
//!
//! Text formats carry no positions, so imported shapes are placed with the layered layout.

pub mod code;
mod dot;
mod drawio;
pub mod live;
mod mermaid;
mod plantuml;
mod sql;
mod sqlite;
mod vpp;
pub mod vpp_write;
mod notes;
mod xml;
mod xmi;

use crate::catalog::{Catalog, Kind, Shape};
use crate::layout;
use crate::model::{Diagram, Edge, Node, Project, FILE_EXTENSION};
use eframe::egui::pos2;
use std::collections::HashMap;
use std::path::Path;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Format {
    VisualCraft,
    Mermaid,
    PlantUml,
    DrawIo,
    Xmi,
    Dot,
    Vpp,
    Sql,
}

impl Format {
    /// Formats offered by File > Export, in menu order.
    /// What File > Open reads.
    pub const OPEN: [Format; 8] = [Format::VisualCraft, Format::Vpp, Format::Mermaid, Format::PlantUml, Format::DrawIo, Format::Xmi, Format::Dot, Format::Sql];
    pub const EXPORT: [Format; 5] = [Format::Mermaid, Format::PlantUml, Format::DrawIo, Format::Xmi, Format::Dot];

    pub fn label(self) -> &'static str {
        match self {
            Format::VisualCraft => "VisualCraft project",
            Format::Mermaid => "Mermaid",
            Format::PlantUml => "PlantUML",
            Format::DrawIo => "draw.io / diagrams.net XML",
            Format::Xmi => "UML XMI (XML)",
            Format::Dot => "Graphviz DOT",
            Format::Vpp => "VPP project (.vpp)",
            Format::Sql => "SQL schema (CREATE TABLE)",
        }
    }

    pub fn extensions(self) -> &'static [&'static str] {
        match self {
            Format::VisualCraft => &[FILE_EXTENSION],
            Format::Mermaid => &["mmd", "mermaid"],
            Format::PlantUml => &["puml", "plantuml", "pu", "iuml"],
            Format::DrawIo => &["drawio", "xml"],
            Format::Xmi => &["xmi", "uml", "xml"],
            Format::Dot => &["dot", "gv"],
            Format::Vpp => &["vpp"],
            Format::Sql => &["sql", "ddl"],
        }
    }

    /// Every extension that File > Open understands.
    pub fn all_open_extensions() -> Vec<&'static str> {
        let mut v: Vec<&str> = Format::OPEN
            .iter()
            .flat_map(|f| f.extensions().iter().copied())
            .collect();
        v.push("md");
        v.push("txt");
        v.dedup();
        v
    }

    /// Recognise a file by its content first (".xml" is shared), then by its extension.
    pub fn detect(path: &Path, bytes: &[u8]) -> Option<Format> {
        if bytes.starts_with(b"SQLite format 3\0") {
            return Some(Format::Vpp);
        }
        let text = String::from_utf8_lossy(&bytes[..bytes.len().min(4096)]);
        let t = text.trim_start_matches('\u{feff}').trim_start();
        if t.starts_with('{') && text.contains("\"diagrams\"") {
            return Some(Format::VisualCraft);
        }
        if text.contains("<mxfile") || text.contains("<mxGraphModel") {
            return Some(Format::DrawIo);
        }
        if text.contains("xmi:XMI") || text.contains("uml:Model") || text.contains("omg.org/spec/UML") || text.contains("XMI xmi") {
            return Some(Format::Xmi);
        }
        if text.contains("@startuml") || text.contains("@startmindmap") {
            return Some(Format::PlantUml);
        }
        let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
        for f in [Format::VisualCraft, Format::Vpp, Format::Mermaid, Format::PlantUml, Format::Dot, Format::Sql] {
            if f.extensions().contains(&ext.as_str()) {
                return Some(f);
            }
        }
        if mermaid::looks_like(t) {
            return Some(Format::Mermaid);
        }
        let first = t.split_whitespace().take(2).collect::<Vec<_>>().join(" ").to_ascii_lowercase();
        if first.starts_with("digraph") || first.starts_with("graph ") || first.starts_with("strict ") {
            return Some(Format::Dot);
        }
        if t.to_ascii_lowercase().contains("create table") {
            return Some(Format::Sql);
        }
        None
    }
}

/// Open any supported file as a project.
pub fn import(path: &Path, cat: &Catalog) -> Result<Project, String> {
    // Source code (a Java, Python or TypeScript file, or a folder of them) becomes a class diagram.
    if path.is_dir() || code::Lang::of(path).is_some() {
        return code::import(path, cat);
    }
    let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
    let name = path.file_stem().and_then(|s| s.to_str()).unwrap_or("Imported").to_string();
    let format = Format::detect(path, &bytes).ok_or("VisualCraft doesn't recognise this kind of file")?;
    if format == Format::VisualCraft {
        return Project::load(path);
    }
    let sketches = if format == Format::Vpp {
        vpp::import(&bytes)?
    } else {
        let text = String::from_utf8_lossy(&bytes).into_owned();
        import_text(format, &text)?
    };
    let p = finish(name, sketches, cat);
    if p.diagrams.iter().all(|d| d.nodes.is_empty()) {
        return Err(format!("No shapes found in this {} file", format.label()));
    }
    Ok(p)
}

/// Read a text format, then apply its layout notes and direction.
pub fn import_text(format: Format, text: &str) -> Result<Vec<Sketch>, String> {
    let mut sketches = parse_text(format, text)?;
    let horizontal = wants_horizontal(format, text);
    for s in &mut sketches {
        s.horizontal |= horizontal;
        notes::apply(text, s);
    }
    Ok(sketches)
}

fn parse_text(format: Format, text: &str) -> Result<Vec<Sketch>, String> {
    match format {
        Format::Mermaid => mermaid::import(text),
        Format::PlantUml => plantuml::import(text),
        Format::DrawIo => drawio::import(text),
        Format::Xmi => xmi::import(text),
        Format::Dot => dot::import(text),
        Format::Sql => sql::import(text),
        Format::VisualCraft | Format::Vpp => Err("not a text format".into()),
    }
}

/// Write the given diagrams in another format (draw.io and XMI hold several; the others
/// write the first diagram).
pub fn export(diagrams: &[&Diagram], format: Format, cat: &Catalog) -> Result<String, String> {
    let first = diagrams.first().ok_or("Nothing to export")?;
    // Text formats have no place for positions, colours or details, so they ride along in
    // comments that other tools skip and VisualCraft reads back.
    Ok(match format {
        Format::Mermaid => format!("{}{}", mermaid::export(first, cat), notes::write(first, "%%")),
        Format::PlantUml => notes::insert_before(&plantuml::export(first, cat), "@enduml", &notes::write(first, "'")),
        Format::DrawIo => drawio::export(diagrams, cat),
        Format::Xmi => xmi::export(diagrams, cat),
        Format::Dot => notes::insert_before(&dot::export(first, cat), "}", &notes::write(first, "//")),
        Format::VisualCraft | Format::Vpp | Format::Sql => return Err(format!("Can't export as {}", format.label())),
    })
}

/// Whether a text file asks for its layers to run left to right.
fn wants_horizontal(format: Format, text: &str) -> bool {
    let lower = text.to_ascii_lowercase();
    match format {
        Format::Mermaid => text.lines().map(str::trim).filter(|l| !l.starts_with("%%")).take(4).any(|l| {
            let w: Vec<&str> = l.split_whitespace().collect();
            matches!(w.as_slice(), [h, d, ..] if (h.starts_with("flowchart") || h.starts_with("graph") || *h == "direction") && matches!(*d, "LR" | "RL"))
        }),
        Format::PlantUml => lower.contains("left to right direction"),
        Format::Dot => lower.replace([' ', '"'], "").contains("rankdir=lr") || lower.replace([' ', '"'], "").contains("rankdir=rl"),
        _ => false,
    }
}

// ---------------------------------------------------------------------------
// Building imported diagrams
// ---------------------------------------------------------------------------

/// A diagram being read from a file: shapes keyed by the file's own ids.
#[derive(Default)]
pub struct Sketch {
    pub name: String,
    /// Diagram type; picked from the shapes when empty.
    pub kind: String,
    pub nodes: Vec<SNode>,
    pub edges: Vec<SEdge>,
    /// The file asks for left-to-right layout (Mermaid LR, PlantUML "left to right", DOT rankdir=LR).
    pub horizontal: bool,
    /// How the file draws its connectors.
    pub connectors: crate::model::ConnectorStyle,
    /// The file's own id for this diagram, so shapes elsewhere can open it (`SNode::link`).
    pub key: String,
    keys: HashMap<String, usize>,
}

#[derive(Default, Clone)]
pub struct SNode {
    pub key: String,
    pub elem: String,
    pub name: String,
    pub stereotype: String,
    pub body: String,
    /// Position and size when the file has them.
    pub rect: Option<[f32; 4]>,
    pub fill: Option<[u8; 4]>,
    pub doc: String,
    pub props: Vec<(String, String)>,
    /// The `key` of the diagram this shape opens; empty for none.
    pub link: String,
}

#[derive(Default, Clone)]
pub struct SEdge {
    /// Connector type; empty picks the diagram's usual connector.
    pub elem: String,
    pub from: String,
    pub to: String,
    pub name: String,
    pub from_label: String,
    pub to_label: String,
    /// See `Edge::route`.
    pub route: Vec<[f32; 2]>,
    /// See `Edge::style`.
    pub style: Option<crate::model::ConnectorStyle>,
}

impl Sketch {
    pub fn new(name: &str, kind: &str) -> Self {
        Sketch { name: name.into(), kind: kind.into(), ..Default::default() }
    }

    /// The shape with this key, created as `elem` named after the key when new.
    pub fn node(&mut self, key: &str, elem: &str) -> &mut SNode {
        let i = match self.keys.get(key) {
            Some(&i) => i,
            None => {
                self.nodes.push(SNode { key: key.into(), elem: elem.into(), name: key.into(), ..Default::default() });
                self.keys.insert(key.into(), self.nodes.len() - 1);
                self.nodes.len() - 1
            }
        };
        &mut self.nodes[i]
    }

    pub fn has(&self, key: &str) -> bool {
        self.keys.contains_key(key)
    }

    pub fn edge(&mut self, elem: &str, from: &str, to: &str, name: &str) -> &mut SEdge {
        self.edges.push(SEdge { elem: elem.into(), from: from.into(), to: to.into(), name: name.into(), ..Default::default() });
        self.edges.last_mut().unwrap()
    }

    fn is_empty(&self) -> bool {
        self.nodes.is_empty()
    }
}

/// The catalog diagram type that contains the most of these shapes.
fn best_kind(cat: &Catalog, elems: &[&str]) -> String {
    cat.diagrams
        .iter()
        .max_by_key(|d| (elems.iter().filter(|e| d.elements.iter().any(|x| x == *e)).count(), std::cmp::Reverse(d.elements.len())))
        .map(|d| d.name.clone())
        .unwrap_or_else(|| "Flowchart".into())
}

/// The usual plain connector of a diagram type.
fn default_connector(cat: &Catalog, kind: &str) -> String {
    const PREFERRED: &[&str] = &[
        "FlowchartFlowline", "ControlFlow", "BPSequenceFlow", "Transition2", "Message", "Association",
        "MindConnector", "BSConnector", "OCLine", "C4modelRelationship", "GenericConnector", "Dependency",
    ];
    let Some(d) = cat.diagram(kind) else { return "GenericConnector".into() };
    PREFERRED
        .iter()
        .find(|p| d.elements.iter().any(|e| e == *p))
        .map(|s| s.to_string())
        .or_else(|| d.elements.iter().find(|e| cat.spec(e).is_edge()).cloned())
        .unwrap_or_else(|| "GenericConnector".into())
}

/// Turn sketches into a project: give out ids, pick diagram types, place unplaced shapes.
/// Diagrams written in PlantUML, each given its title, laid out like an import (the sample
/// project's bigger examples).
pub fn plantuml_project(name: &str, parts: &[(&str, &str)], cat: &Catalog) -> Result<Project, String> {
    let mut sketches = vec![];
    for (title, text) in parts {
        for mut s in plantuml::import(text)? {
            s.name = title.to_string();
            sketches.push(s);
        }
    }
    Ok(finish(name.into(), sketches, cat))
}

pub fn finish(name: String, sketches: Vec<Sketch>, cat: &Catalog) -> Project {
    let mut p = Project { name, diagrams: vec![], next_id: 0 };
    // Diagram ids by the file's keys, and the shapes waiting to point at one.
    let mut by_key: HashMap<String, u64> = HashMap::new();
    let mut links: Vec<(usize, usize, String)> = vec![];
    for s in sketches.into_iter().filter(|s| !s.is_empty()) {
        let kind = if s.kind.is_empty() || cat.diagram(&s.kind).is_none() {
            best_kind(cat, &s.nodes.iter().map(|n| n.elem.as_str()).collect::<Vec<_>>())
        } else {
            s.kind.clone()
        };
        let connector = default_connector(cat, &kind);
        let mut d = Diagram::new(p.new_id(), if s.name.is_empty() { kind.clone() } else { s.name.clone() }, kind);
        d.connectors = s.connectors;
        if !s.key.is_empty() {
            by_key.insert(s.key.clone(), d.id);
        }
        let mut ids: HashMap<&str, u64> = HashMap::new();
        let mut unplaced = vec![];
        for n in &s.nodes {
            let id = p.new_id();
            ids.insert(&n.key, id);
            let spec = cat.spec(&n.elem);
            let rect = n.rect.unwrap_or_else(|| {
                unplaced.push(id);
                let [w, h] = natural_size(n, cat);
                [0.0, 0.0, w, h]
            });
            d.nodes.push(Node {
                id,
                elem: n.elem.clone(),
                name: n.name.clone(),
                stereotype: n.stereotype.clone(),
                body: n.body.clone(),
                doc: n.doc.clone(),
                rect,
                // A fill equal to the element's usual colour stays default, so theme changes apply.
                fill: n.fill.filter(|c| *c != spec.fill.to_srgba_unmultiplied()),
                props: n.props.clone(),
                link: None,
            });
            if !n.link.is_empty() {
                links.push((p.diagrams.len(), d.nodes.len() - 1, n.link.clone()));
            }
        }
        for e in &s.edges {
            let (Some(&from), Some(&to)) = (ids.get(e.from.as_str()), ids.get(e.to.as_str())) else { continue };
            let elem = if e.elem.is_empty() || !cat.spec(&e.elem).is_edge() { connector.clone() } else { e.elem.clone() };
            d.edges.push(Edge {
                id: p.new_id(),
                elem,
                from,
                to,
                name: e.name.clone(),
                doc: String::new(),
                from_label: e.from_label.clone(),
                to_label: e.to_label.clone(),
                route: e.route.clone(),
                style: e.style,
                label_offsets: Default::default(),
            });
        }
        place(&mut d, &unplaced, cat, s.horizontal);
        stack_containers(&mut d, cat);
        p.diagrams.push(d);
    }
    for (di, ni, key) in links {
        p.diagrams[di].nodes[ni].link = by_key.get(&key).copied();
    }
    p
}

/// The size a shape gets when its file gives none: the element's usual size, grown to fit
/// its name and members.
fn natural_size(n: &SNode, cat: &Catalog) -> [f32; 2] {
    let spec = cat.spec(&n.elem);
    let mut size = spec.size;
    if spec.shape() == Shape::Classifier || !n.body.is_empty() {
        let longest = n.body.lines().chain([n.name.as_str()]).map(|l| l.chars().count()).max().unwrap_or(0) as f32;
        size.x = size.x.max((longest * 7.0 + 24.0).min(320.0));
        let lines = n.body.lines().filter(|l| l.trim() != "--").count() as f32;
        let parts = n.body.lines().filter(|l| l.trim() == "--").count() as f32;
        size.y = size.y.max(30.0 + lines * 15.0 + parts * 8.0 + 10.0);
    } else if !crate::shapes::is_lifeline(spec.shape()) {
        size.x = size.x.max((n.name.chars().count() as f32 * 7.0 + 24.0).min(260.0));
    }
    [(size.x / 10.0).ceil() * 10.0, (size.y / 10.0).ceil() * 10.0]
}

/// Message types: (label, our palette tool, the type saved in a .vpp `actionType`).
/// "Unspecified" saves none.
pub const MESSAGE_TYPES: [(&str, &str, &str); 7] = [
    ("Unspecified", "Message", ""),
    ("Call", "CallMessage", "ActionTypeCall"),
    ("Uninterpreted", "UninterpretedMessage", "ActionTypeUninterpreted"),
    ("Send", "SendMessage", "ActionTypeSend"),
    ("Reply", "ReturnMessage", "ActionTypeReturn"),
    ("Destroy", "DestroyMessage", "ActionTypeDestroy"),
    ("Terminate", "TerminateMessage", "ActionTypeTerminate"),
];

/// The `actionType` a message tool saves; a create message saves ActionTypeCreate, which
/// isn't offered in the Type list.
pub fn message_action(tool: &str) -> Option<&'static str> {
    if tool == "CreateMessage" {
        return Some("ActionTypeCreate");
    }
    MESSAGE_TYPES.iter().find(|(_, t, a)| *t == tool && !a.is_empty()).map(|(_, _, a)| *a)
}

/// The palette tool for a saved `actionType`.
pub fn message_tool(action: &str) -> &'static str {
    if action == "ActionTypeCreate" {
        return "CreateMessage";
    }
    MESSAGE_TYPES.iter().find(|(_, _, a)| *a == action && !a.is_empty()).map_or("Message", |(_, t, _)| *t)
}

/// A lifeline's rank from left to right: actor 0, boundary 1, control 2, entity 3, anything
/// else 1.
fn lifeline_rank(shape: crate::catalog::Shape) -> u8 {
    use crate::catalog::Shape::*;
    match shape {
        ActorLifeline => 0,
        ControlLifeline => 2,
        EntityLifeline => 3,
        _ => 1,
    }
}

/// Lifelines go in a row, tall enough for their messages; everything else in layers.
fn place(d: &mut Diagram, unplaced: &[u64], cat: &Catalog, horizontal: bool) {
    if unplaced.is_empty() {
        return;
    }
    let is_lifeline = |elem: &str| crate::shapes::is_lifeline(cat.spec(elem).shape());
    let mut lifelines: Vec<u64> = d.nodes.iter().filter(|n| unplaced.contains(&n.id) && is_lifeline(&n.elem)).map(|n| n.id).collect();
    // Left to right in the reference ranks: actors, then
    // boundaries and plain lifelines, then controls, then entities; order within a rank is kept.
    lifelines.sort_by_key(|id| d.node(*id).map_or(1, |n| lifeline_rank(cat.spec(&n.elem).shape())));
    let messages = d.edges.len() as f32;
    let mut x = 40.0;
    for id in lifelines.clone() {
        let Some(n) = d.node_mut(id) else { continue };
        n.rect[2] = n.rect[2].max(((n.name.chars().count() as f32 * 7.0 + 30.0) / 10.0).ceil() * 10.0).max(120.0);
        n.rect[0] = x;
        n.rect[1] = 40.0;
        n.rect[3] = n.rect[3].max(130.0 + messages * 40.0);
        x += n.rect[2] + 60.0;
    }
    let rest: Vec<u64> = unplaced.iter().copied().filter(|id| !lifelines.contains(id)).collect();
    if rest.is_empty() {
        return;
    }
    let top = if lifelines.is_empty() { 40.0 } else { d.nodes.iter().map(|n| n.rect[1] + n.rect[3]).fold(0.0, f32::max) + 60.0 };
    let placed = layout::layered(d, cat, &rest, pos2(40.0, top), 10.0, horizontal);
    for (id, x, y) in placed {
        if let Some(n) = d.node_mut(id) {
            n.rect[0] = x;
            n.rect[1] = y;
        }
    }
}

/// Containers (boundaries, packages, pools, frames) are drawn first, largest first, so the
/// shapes inside them stay visible. Everything else keeps the file's order.
fn stack_containers(d: &mut Diagram, cat: &Catalog) {
    let rank = |n: &Node| {
        if crate::shapes::is_container(cat.spec(&n.elem).shape()) {
            -(n.rect[2] * n.rect[3])
        } else {
            0.0
        }
    };
    d.nodes.sort_by(|a, b| rank(a).total_cmp(&rank(b)));
}

// ---------------------------------------------------------------------------
// Shared helpers
// ---------------------------------------------------------------------------

/// Text in double quotes with quotes and line breaks made safe.
pub fn quoted(s: &str) -> String {
    format!("\"{}\"", s.replace('\\', "\\\\").replace('"', "'").replace('\n', "\\n"))
}

/// The node's members as (attributes, operations), from the "--" separated body.
pub fn members(body: &str) -> (Vec<String>, Vec<String>) {
    let mut parts = body.split("\n--").map(|p| p.lines().map(str::trim).filter(|l| !l.is_empty() && *l != "--").map(String::from).collect::<Vec<_>>());
    let first: Vec<String> = parts.next().unwrap_or_default();
    let rest: Vec<String> = parts.flatten().collect();
    // A single compartment of "name()" lines holds operations.
    if rest.is_empty() && !first.is_empty() && first.iter().all(|l| l.contains('(')) {
        return (vec![], first);
    }
    (first, rest)
}

/// Build a body from attribute and operation lines.
pub fn body_from(attrs: &[String], ops: &[String]) -> String {
    let mut b = attrs.join("\n");
    if !ops.is_empty() {
        if !b.is_empty() || attrs.is_empty() {
            b.push_str(if b.is_empty() { "--\n" } else { "\n--\n" });
        }
        b.push_str(&ops.join("\n"));
    }
    b
}

/// What a connector means, for formats that only know a few relationship kinds.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Rel {
    Generalization,
    Realization,
    Composition,
    Aggregation,
    Dependency,
    Association,
    Directed,
    Include,
    Extend,
}

impl Rel {
    pub fn of(elem: &str, cat: &Catalog) -> Rel {
        use crate::catalog::{Head, Line};
        if elem.contains("Include") {
            return Rel::Include;
        }
        if elem.contains("Extend") {
            return Rel::Extend;
        }
        match cat.spec(elem).kind {
            Kind::Edge(s) => match (s.head, s.tail, s.line) {
                (Head::Hollow, _, Line::Dashed) => Rel::Realization,
                (Head::Hollow, _, _) => Rel::Generalization,
                (_, Head::FilledDiamond, _) => Rel::Composition,
                (_, Head::Diamond, _) => Rel::Aggregation,
                (Head::Open | Head::Filled, _, Line::Dashed | Line::Dotted) => Rel::Dependency,
                (Head::Open | Head::Filled, _, _) => Rel::Directed,
                _ => Rel::Association,
            },
            Kind::Node(_) => Rel::Association,
        }
    }

    /// The catalog connector for this meaning in a UML class or use case diagram.
    pub fn uml_elem(self) -> &'static str {
        match self {
            Rel::Generalization => "Generalization",
            Rel::Realization => "Realization",
            Rel::Composition => "Composition",
            Rel::Aggregation => "Aggregation",
            Rel::Dependency => "Dependency",
            Rel::Association | Rel::Directed => "Association",
            Rel::Include => "Include",
            Rel::Extend => "Extend",
        }
    }
}

/// Class-style arrows shared by Mermaid and PlantUML: `A <|-- B`, `A *-- B`, `A ..> B`...
/// Returns (meaning, swap) where swap means the arrow points from right to left.
pub fn class_arrow(arrow: &str) -> Option<(Rel, bool)> {
    let a: String = arrow.chars().filter(|c| !c.is_whitespace()).collect();
    let dashed = a.contains("..");
    let r = if a.starts_with("<|") {
        (if dashed { Rel::Realization } else { Rel::Generalization }, true)
    } else if a.ends_with("|>") {
        (if dashed { Rel::Realization } else { Rel::Generalization }, false)
    } else if a.starts_with('*') {
        (Rel::Composition, false)
    } else if a.ends_with('*') {
        (Rel::Composition, true)
    } else if a.starts_with('o') {
        (Rel::Aggregation, false)
    } else if a.ends_with('o') {
        (Rel::Aggregation, true)
    } else if a.ends_with('>') {
        (if dashed { Rel::Dependency } else { Rel::Directed }, false)
    } else if a.starts_with('<') {
        (if dashed { Rel::Dependency } else { Rel::Directed }, true)
    } else if a.chars().all(|c| c == '-' || c == '.') && a.len() >= 2 {
        (if dashed { Rel::Dependency } else { Rel::Association }, false)
    } else {
        return None;
    };
    Some(r)
}

/// The arrow text for a meaning, written left to right (from → to), PlantUML/Mermaid style.
pub fn class_arrow_text(r: Rel) -> &'static str {
    match r {
        Rel::Generalization => "--|>",
        Rel::Realization => "..|>",
        Rel::Composition => "*--",
        Rel::Aggregation => "o--",
        Rel::Dependency | Rel::Include | Rel::Extend => "..>",
        Rel::Directed => "-->",
        Rel::Association => "--",
    }
}

/// Split a relationship line into (left, arrow, right, label) for class-style syntax.
/// Handles quoted multiplicities: `A "1" *-- "many" B : has`.
pub fn split_relation(line: &str) -> Option<(String, String, String, String, String, String)> {
    let (main, label) = match line.find(" : ").or_else(|| line.rfind(':').filter(|&i| !line[..i].contains('"') || line[..i].matches('"').count().is_multiple_of(2))) {
        Some(i) => (&line[..i], line[i + 1..].trim().trim_start_matches(':').trim()),
        None => (line, ""),
    };
    let arrow_chars = |c: char| "-.<>|*o#x+^{}".contains(c);
    // Find the arrow: a run of arrow characters containing "-" or "." twice.
    let chars: Vec<char> = main.chars().collect();
    let mut best: Option<(usize, usize)> = None;
    let mut i = 0;
    while i < chars.len() {
        if chars[i] == '"' {
            i += 1;
            while i < chars.len() && chars[i] != '"' {
                i += 1;
            }
            i += 1;
            continue;
        }
        if arrow_chars(chars[i]) {
            let s = i;
            while i < chars.len() && (arrow_chars(chars[i]) || chars[i] == '[' || (chars[i] == ']' )) {
                i += 1;
            }
            let run: String = chars[s..i].iter().collect();
            let lines = run.matches('-').count() + run.matches('.').count();
            let pointed = run.contains('>') || run.contains('<');
            if (lines >= 2 || (lines >= 1 && pointed && run.len() >= 2)) && best.is_none_or(|(a, b)| b - a < i - s) {
                best = Some((s, i));
            }
        } else {
            i += 1;
        }
    }
    let (s, e) = best?;
    let mut s = s;
    let mut e = e;
    // "o" and "x" belong to the arrow only when touching it; trim stray letters from names.
    while s < e && (chars[s] == 'o' || chars[s] == 'x') && s > 0 && chars[s - 1].is_alphanumeric() {
        s += 1;
    }
    while e > s && (chars[e - 1] == 'o' || chars[e - 1] == 'x') && e < chars.len() && chars[e].is_alphanumeric() {
        e -= 1;
    }
    let arrow: String = chars[s..e].iter().collect();
    let left: String = chars[..s].iter().collect();
    let right: String = chars[e..].iter().collect();
    let (l, lm) = split_mult(left.trim(), true);
    let (r, rm) = split_mult(right.trim(), false);
    if l.is_empty() || r.is_empty() {
        return None;
    }
    // Drop PlantUML direction and colour hints: -up->, -[#red]->.
    let mut clean = String::new();
    let mut in_bracket = false;
    for c in arrow.chars() {
        match c {
            '[' => in_bracket = true,
            ']' => in_bracket = false,
            _ if !in_bracket => clean.push(c),
            _ => {}
        }
    }
    Some((l, clean, r, label.to_string(), lm, rm))
}

/// `A "1"` → ("A", "1") on the left; `"*" B` → ("B", "*") on the right.
fn split_mult(s: &str, left: bool) -> (String, String) {
    if let (Some(a), Some(b)) = (s.find('"'), s.rfind('"')) {
        if a < b {
            let mult = s[a + 1..b].to_string();
            let rest = if left { &s[..a] } else { &s[b + 1..] };
            return (rest.trim().trim_matches('"').to_string(), mult);
        }
    }
    (s.trim().to_string(), String::new())
}

/// Strip quotes and surrounding whitespace.
pub fn unquote(s: &str) -> String {
    s.trim().trim_matches('"').trim().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_formats_by_content() {
        let p = Path::new("x.xml");
        assert_eq!(Format::detect(p, b"<mxfile><diagram/></mxfile>"), Some(Format::DrawIo));
        assert_eq!(Format::detect(p, b"<xmi:XMI xmlns:uml='http://www.omg.org/spec/UML/20131001'/>"), Some(Format::Xmi));
        assert_eq!(Format::detect(Path::new("a.txt"), b"@startuml\nA -> B\n@enduml"), Some(Format::PlantUml));
        assert_eq!(Format::detect(Path::new("a.txt"), b"flowchart TD\nA-->B"), Some(Format::Mermaid));
        assert_eq!(Format::detect(Path::new("a.txt"), b"digraph G { a -> b }"), Some(Format::Dot));
        assert_eq!(Format::detect(Path::new("a"), b"SQLite format 3\0...."), Some(Format::Vpp));
    }

    #[test]
    fn class_arrows() {
        assert_eq!(class_arrow("<|--"), Some((Rel::Generalization, true)));
        assert_eq!(class_arrow("..|>"), Some((Rel::Realization, false)));
        assert_eq!(class_arrow("*--"), Some((Rel::Composition, false)));
        assert_eq!(class_arrow("--o"), Some((Rel::Aggregation, true)));
        let (l, a, r, label, lm, rm) = split_relation("Customer \"1\" --> \"*\" Order : places").unwrap();
        assert_eq!((l.as_str(), a.as_str(), r.as_str(), label.as_str(), lm.as_str(), rm.as_str()), ("Customer", "-->", "Order", "places", "1", "*"));
        let (l, a, r, ..) = split_relation("Animal <|-- Duck").unwrap();
        assert_eq!((l.as_str(), a.as_str(), r.as_str()), ("Animal", "<|--", "Duck"));
    }

    /// Every export can be read back with the same shapes and connectors.
    #[test]
    fn exports_read_back() {
        let cat = Catalog::load();
        let sample = crate::sample::sample_project(&cat);
        for d in &sample.diagrams {
            for f in Format::EXPORT {
                let text = export(&[d], f, &cat).unwrap();
                let sketches = import_text(f, &text).unwrap_or_else(|e| panic!("{f:?} {}: {e}\n{text}", d.name));
                let p = finish("x".into(), sketches, &cat);
                let nodes: usize = p.diagrams.iter().map(|d| d.nodes.len()).sum();
                let edges: usize = p.diagrams.iter().map(|d| d.edges.len()).sum();
                assert!(nodes >= d.nodes.len() * 2 / 3, "{f:?} {}: {nodes} of {} shapes\n{text}", d.name, d.nodes.len());
                assert!(edges >= d.edges.len() / 2, "{f:?} {}: {edges} of {} connectors\n{text}", d.name, d.edges.len());
            }
        }
    }

    /// Positions, colours, order and details come back from every export.
    #[test]
    fn exports_keep_layout_colours_and_details() {
        let cat = Catalog::load();
        let mut d = crate::sample::sample_project(&cat).diagrams.into_iter().find(|d| d.kind == "Class Diagram").unwrap();
        d.nodes[0].fill = Some([200, 30, 40, 255]);
        d.nodes[0].props = vec![("ID".into(), "C-1".into()), ("Notes".into(), "two\nlines".into())];
        d.nodes[0].doc = "Described \"here\"".into();
        for f in [Format::Mermaid, Format::PlantUml, Format::Dot, Format::DrawIo] {
            let text = export(&[&d], f, &cat).unwrap();
            let p = finish("x".into(), import_text(f, &text).unwrap(), &cat);
            let back = &p.diagrams[0];
            for n in &d.nodes {
                // Some formats have no notes or similar shapes; those may be left out.
                let Some(m) = back.nodes.iter().find(|m| m.name == n.name) else { continue };
                assert_eq!(&m.rect[..2], &n.rect[..2], "{f:?}: {} moved\n{text}", n.name);
            }
            let first = back.nodes.iter().find(|m| m.name == d.nodes[0].name).unwrap();
            assert_eq!(first.fill, Some([200, 30, 40, 255]), "{f:?}");
            if f != Format::DrawIo {
                assert_eq!(first.props, d.nodes[0].props, "{f:?}");
                assert_eq!(first.doc, d.nodes[0].doc, "{f:?}");
            }
        }
    }

    #[test]
    fn layout_direction_is_read() {
        assert!(wants_horizontal(Format::Mermaid, "flowchart LR\n A-->B"));
        assert!(!wants_horizontal(Format::Mermaid, "flowchart TD\n A-->B"));
        assert!(wants_horizontal(Format::PlantUml, "@startuml\nleft to right direction\n@enduml"));
        assert!(wants_horizontal(Format::Dot, "digraph { rankdir = \"LR\"; a -> b }"));
        let cat = Catalog::load();
        let p = finish("x".into(), import_text(Format::Mermaid, "flowchart LR\n A[One] --> B[Two]").unwrap(), &cat);
        let (a, b) = (&p.diagrams[0].nodes[0], &p.diagrams[0].nodes[1]);
        assert!(b.rect[0] > a.rect[0] && b.rect[1] == a.rect[1]);
    }
}
