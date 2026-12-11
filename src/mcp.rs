//! `visualcraft mcp`: a Model Context Protocol server over standard input and output, so an AI
//! agent can make and change diagrams in VisualCraft project files (.vcraft) without the window.
//!
//! Each request is one line of JSON-RPC 2.0 and each answer one line back. Every tool works on a
//! project file given by its path: it is read, changed and written back in one call, so the app
//! shows the result the next time the file is opened.

use crate::catalog::{Catalog, Shape};
use crate::interop::{self, Format};
use crate::model::{Diagram, Edge, Node, Project};
use crate::{layout, pdf, render, shapes};
use eframe::egui::{pos2, Color32};
use serde_json::{json, Map, Value};
use std::collections::HashMap;
use std::io::{BufRead, Write};
use std::path::{Path, PathBuf};

/// The protocol version answered when the client doesn't name one.
const PROTOCOL: &str = "2025-06-18";
/// The grid new shapes and laid-out shapes snap to, as in the app.
const GRID: f32 = 10.0;
/// The room left between a new shape and the shapes already there.
const GAP: f32 = 40.0;

/// Answer requests until the input ends.
pub fn serve() {
    let cat = Catalog::load();
    let stdin = std::io::stdin();
    let mut out = std::io::stdout().lock();
    for line in stdin.lock().lines() {
        let Ok(line) = line else { break };
        if line.trim().is_empty() {
            continue;
        }
        if let Some(reply) = answer(&cat, &line) {
            let _ = writeln!(out, "{reply}");
            let _ = out.flush();
        }
    }
}

/// The answer to one line, or None for a notification.
fn answer(cat: &Catalog, line: &str) -> Option<String> {
    let msg: Value = match serde_json::from_str(line) {
        Ok(v) => v,
        Err(e) => return Some(json!({"jsonrpc": "2.0", "id": null, "error": {"code": -32700, "message": format!("Parse error: {e}")}}).to_string()),
    };
    let id = msg.get("id").cloned();
    let method = msg.get("method").and_then(Value::as_str).unwrap_or("");
    let params = msg.get("params").cloned().unwrap_or(Value::Null);
    let result = match method {
        "initialize" => Ok(json!({
            "protocolVersion": params.get("protocolVersion").and_then(Value::as_str).unwrap_or(PROTOCOL),
            "capabilities": {"tools": {}},
            "serverInfo": {"name": "visualcraft", "version": env!("CARGO_PKG_VERSION")},
            "instructions": "Make and edit VisualCraft diagrams in .vcraft project files. Start with list_diagram_types and list_elements to find type and element names, create_project, add_diagram, then add_shape and connect (or import_text with Mermaid/PlantUML), auto_layout, and export_file to SVG or PDF. Shapes and diagrams are named by id or by name.",
        })),
        "ping" => Ok(json!({})),
        "tools/list" => Ok(json!({"tools": tools()})),
        "tools/call" => {
            let name = params.get("name").and_then(Value::as_str).unwrap_or("");
            let args = params.get("arguments").cloned().unwrap_or_else(|| json!({}));
            Ok(match call(cat, name, &args) {
                Ok(v) => json!({"content": [{"type": "text", "text": text_of(&v)}], "structuredContent": v, "isError": false}),
                Err(e) => json!({"content": [{"type": "text", "text": e}], "isError": true}),
            })
        }
        _ if id.is_none() => return None,
        _ => Err((-32601, format!("Unknown method {method}"))),
    };
    let id = id?;
    Some(match result {
        Ok(r) => json!({"jsonrpc": "2.0", "id": id, "result": r}),
        Err((code, message)) => json!({"jsonrpc": "2.0", "id": id, "error": {"code": code, "message": message}}),
    }
    .to_string())
}

/// What a tool answered, as the text an agent reads.
fn text_of(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        other => serde_json::to_string_pretty(other).unwrap_or_default(),
    }
}

/// A tool's description for tools/list: its name, what it does and its arguments
/// (name, JSON type, what it is, whether it must be given).
fn tool(name: &str, description: &str, args: &[(&str, &str, &str, bool)]) -> Value {
    let mut props = Map::new();
    for (arg, kind, about) in args.iter().map(|(a, k, d, _)| (a, k, d)) {
        let schema = if *kind == "array" { json!({"type": "array", "items": {"type": ["integer", "string"]}, "description": about}) } else { json!({"type": kind, "description": about}) };
        props.insert(arg.to_string(), schema);
    }
    let required: Vec<&str> = args.iter().filter(|a| a.3).map(|a| a.0).collect();
    json!({"name": name, "description": description, "inputSchema": {"type": "object", "properties": props, "required": required}})
}

fn tools() -> Vec<Value> {
    const PROJECT: (&str, &str, &str, bool) = ("project", "string", "Path of the .vcraft project file", true);
    const DIAGRAM: (&str, &str, &str, bool) = ("diagram", "string", "The diagram's name or id", true);
    vec![
        tool("list_diagram_types", "The diagram types VisualCraft can make, grouped by family (UML, BPMN, ERD...).", &[("family", "string", "Only this family", false)]),
        tool("list_elements", "The shapes and connectors a diagram type offers, by element name, for add_shape and connect.", &[("diagram_type", "string", "A diagram type, e.g. \"Class Diagram\"", true)]),
        tool("create_project", "Make a new, empty project file.", &[PROJECT, ("name", "string", "The project's name (default: the file name)", false), ("overwrite", "boolean", "Replace a file already there", false)]),
        tool("describe_project", "The project's diagrams with their ids, types and how many shapes and connectors each has.", &[PROJECT]),
        tool("get_diagram", "Every shape (id, element, name, stereotype, compartments, x, y, width, height) and connector (id, element, from, to, labels) of a diagram.", &[PROJECT, DIAGRAM]),
        tool("add_diagram", "Add an empty diagram of a type to the project.", &[PROJECT, ("diagram_type", "string", "A diagram type, e.g. \"Class Diagram\"", true), ("name", "string", "The diagram's name", true)]),
        tool("rename_diagram", "Rename a diagram.", &[PROJECT, DIAGRAM, ("name", "string", "The new name", true)]),
        tool("delete_diagram", "Remove a diagram from the project.", &[PROJECT, DIAGRAM]),
        tool(
            "add_shape",
            "Add a shape. Without x and y it goes to the right of what is there. Class-like shapes grow to fit their text.",
            &[
                PROJECT,
                DIAGRAM,
                ("element", "string", "Element name from list_elements, e.g. \"Class\"", true),
                ("name", "string", "The shape's name", false),
                ("body", "string", "Compartment text, one member per line; a line of -- starts the next compartment", false),
                ("stereotype", "string", "Stereotype, without « »", false),
                ("doc", "string", "Description", false),
                ("x", "number", "Left edge", false),
                ("y", "number", "Top edge", false),
                ("width", "number", "Width (default: the element's usual size)", false),
                ("height", "number", "Height (default: the element's usual size)", false),
            ],
        ),
        tool(
            "update_shape",
            "Change a shape's text, position or size. Only the given fields change.",
            &[
                PROJECT,
                DIAGRAM,
                ("shape", "string", "The shape's name or id", true),
                ("name", "string", "New name", false),
                ("body", "string", "New compartment text", false),
                ("stereotype", "string", "New stereotype", false),
                ("doc", "string", "New description", false),
                ("x", "number", "Left edge", false),
                ("y", "number", "Top edge", false),
                ("width", "number", "Width", false),
                ("height", "number", "Height", false),
            ],
        ),
        tool(
            "connect",
            "Connect two shapes with a connector (an association, a generalization, a sequence flow...).",
            &[
                PROJECT,
                DIAGRAM,
                ("element", "string", "Connector element name from list_elements, e.g. \"Association\"", true),
                ("from", "string", "The start shape's name or id", true),
                ("to", "string", "The end shape's name or id", true),
                ("name", "string", "The connector's label", false),
                ("from_label", "string", "Text at the start end (a multiplicity or role)", false),
                ("to_label", "string", "Text at the end end", false),
            ],
        ),
        tool("delete", "Remove shapes or connectors by name or id; a removed shape takes its connectors with it.", &[PROJECT, DIAGRAM, ("items", "array", "Names or ids of shapes and connectors", true)]),
        tool("auto_layout", "Arrange the diagram's shapes in layers, as Arrange > Layout does.", &[PROJECT, DIAGRAM, ("horizontal", "boolean", "Layers left to right instead of top to bottom", false)]),
        tool(
            "import_text",
            "Add diagrams written as text (Mermaid, PlantUML, Graphviz DOT, draw.io XML, XMI or SQL CREATE TABLE) to the project, laid out. Makes the project file if it is missing.",
            &[PROJECT, ("format", "string", "mermaid, plantuml, dot, drawio, xmi or sql", true), ("text", "string", "The diagram text", true)],
        ),
        tool("export_text", "A diagram as Mermaid, PlantUML, DOT, draw.io XML or XMI text.", &[PROJECT, DIAGRAM, ("format", "string", "mermaid, plantuml, dot, drawio or xmi", true)]),
        tool("export_file", "Draw a diagram to an SVG or PDF file (by the output's extension).", &[PROJECT, DIAGRAM, ("output", "string", "Path of the .svg or .pdf file to write", true)]),
    ]
}

/// Run one tool.
fn call(cat: &Catalog, name: &str, a: &Value) -> Result<Value, String> {
    match name {
        "list_diagram_types" => {
            let family = opt_str(a, "family");
            let mut out = Map::new();
            for f in &cat.families {
                if family.is_some_and(|w| !f.eq_ignore_ascii_case(w)) {
                    continue;
                }
                let names: Vec<&str> = cat.diagrams.iter().filter(|d| &d.family == f).map(|d| d.name.as_str()).collect();
                out.insert(f.clone(), json!(names));
            }
            if out.is_empty() {
                return Err(format!("No family called \"{}\". Families: {}", family.unwrap_or(""), cat.families.join(", ")));
            }
            Ok(Value::Object(out))
        }
        "list_elements" => {
            let kind = diagram_type(cat, req_str(a, "diagram_type")?)?;
            let (mut shapes, mut connectors) = (vec![], vec![]);
            for e in &cat.diagram(kind).map(|d| d.elements.clone()).unwrap_or_default() {
                let spec = cat.spec(e);
                let row = json!({"element": e, "label": spec.label});
                if spec.is_edge() { connectors.push(row) } else { shapes.push(row) }
            }
            Ok(json!({"diagram_type": kind, "shapes": shapes, "connectors": connectors}))
        }
        "create_project" => {
            let path = project_path(a)?;
            if path.exists() && !a.get("overwrite").and_then(Value::as_bool).unwrap_or(false) {
                return Err(format!("{} already exists; pass overwrite: true to replace it", path.display()));
            }
            let name = opt_str(a, "name").map(str::to_string).unwrap_or_else(|| stem(&path));
            let p = Project { name, diagrams: vec![], next_id: 0 };
            p.save(&path)?;
            Ok(json!({"project": path, "name": p.name}))
        }
        "describe_project" => {
            let p = Project::load(&project_path(a)?)?;
            let list: Vec<Value> = p.diagrams.iter().map(|d| json!({"id": d.id, "name": d.name, "type": d.kind, "shapes": d.nodes.len(), "connectors": d.edges.len()})).collect();
            Ok(json!({"name": p.name, "diagrams": list}))
        }
        "get_diagram" => {
            let p = Project::load(&project_path(a)?)?;
            let d = &p.diagrams[find_diagram(&p, a)?];
            Ok(diagram_json(d))
        }
        "export_text" => {
            let p = Project::load(&project_path(a)?)?;
            let d = &p.diagrams[find_diagram(&p, a)?];
            let format = text_format(req_str(a, "format")?)?;
            Ok(Value::String(interop::export(&[d], format, cat)?))
        }
        "export_file" => {
            let p = Project::load(&project_path(a)?)?;
            let d = &p.diagrams[find_diagram(&p, a)?];
            let out = PathBuf::from(req_str(a, "output")?);
            let ext = out.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
            let bytes = match ext.as_str() {
                "svg" => {
                    let bounds = d.bounds().ok_or("The diagram is empty")?.expand2(eframe::egui::vec2(50.0, 26.0));
                    render::to_svg(&render::diagram_items(d, cat, &render::Palette::light()), bounds, Color32::WHITE).into_bytes()
                }
                "pdf" => pdf::export(&[d], cat, pdf::PageSize::Fit, &d.name)?,
                _ => return Err("The output must end in .svg or .pdf".into()),
            };
            std::fs::write(&out, bytes).map_err(|e| e.to_string())?;
            Ok(json!({"written": out}))
        }
        "import_text" => {
            let path = project_path(a)?;
            let format = text_format(req_str(a, "format")?)?;
            let mut p = if path.exists() { Project::load(&path)? } else { Project { name: stem(&path), diagrams: vec![], next_id: 0 } };
            let read = interop::finish(p.name.clone(), interop::import_text(format, req_str(a, "text")?)?, cat);
            if read.diagrams.iter().all(|d| d.nodes.is_empty()) {
                return Err(format!("No shapes found in this {} text", format.label()));
            }
            let added = merge(&mut p, read);
            p.save(&path)?;
            let list: Vec<Value> = p.diagrams.iter().filter(|d| added.contains(&d.id)).map(|d| json!({"id": d.id, "name": d.name, "type": d.kind, "shapes": d.nodes.len()})).collect();
            Ok(json!({"added": list}))
        }
        _ => edit(cat, name, a),
    }
}

/// The tools that change a project: read it, change it, write it back.
fn edit(cat: &Catalog, name: &str, a: &Value) -> Result<Value, String> {
    let path = project_path(a)?;
    let mut p = Project::load(&path)?;
    let answer = match name {
        "add_diagram" => {
            let kind = diagram_type(cat, req_str(a, "diagram_type")?)?.to_string();
            let id = p.new_id();
            p.diagrams.push(Diagram::new(id, req_str(a, "name")?.to_string(), kind.clone()));
            json!({"id": id, "type": kind})
        }
        "rename_diagram" => {
            let i = find_diagram(&p, a)?;
            p.diagrams[i].name = req_str(a, "name")?.to_string();
            json!({"id": p.diagrams[i].id, "name": p.diagrams[i].name})
        }
        "delete_diagram" => {
            let i = find_diagram(&p, a)?;
            let gone = p.diagrams.remove(i);
            // Shapes that opened it open nothing now.
            for n in p.diagrams.iter_mut().flat_map(|d| d.nodes.iter_mut()) {
                if n.link == Some(gone.id) {
                    n.link = None;
                }
            }
            json!({"removed": gone.name})
        }
        "add_shape" => {
            let i = find_diagram(&p, a)?;
            let elem = req_str(a, "element")?;
            let spec = cat.spec(&element(cat, &p.diagrams[i].kind, elem, false)?);
            let id = p.new_id();
            let d = &mut p.diagrams[i];
            let (x, y) = match (num(a, "x"), num(a, "y")) {
                (Some(x), Some(y)) => (x, y),
                (x, y) => {
                    let b = d.bounds();
                    (x.unwrap_or_else(|| b.map_or(40.0, |b| snap(b.right() + GAP))), y.unwrap_or_else(|| b.map_or(40.0, |b| snap(b.top()))))
                }
            };
            let mut node = Node {
                id,
                elem: spec.id.clone(),
                name: opt_str(a, "name").map_or_else(|| format!("{} {}", spec.label, d.nodes.iter().filter(|n| n.elem == spec.id).count() + 1), str::to_string),
                stereotype: opt_str(a, "stereotype").unwrap_or("").to_string(),
                body: opt_str(a, "body").map_or_else(|| spec.body.clone(), str::to_string),
                doc: opt_str(a, "doc").unwrap_or("").to_string(),
                rect: [x, y, num(a, "width").unwrap_or(spec.size.x), num(a, "height").unwrap_or(spec.size.y)],
                fill: None,
                props: vec![],
                link: None,
            };
            if spec.shape() == Shape::Classifier {
                // Grow to fit the text, as the app does when a class is placed.
                let longest = node.body.lines().chain(std::iter::once(node.name.as_str())).map(|l| l.chars().count()).max().unwrap_or(0);
                let up = |v: f32| (v / GRID).ceil() * GRID;
                if num(a, "width").is_none() {
                    node.rect[2] = node.rect[2].max(up(longest as f32 * 7.0 + 20.0));
                }
                if num(a, "height").is_none() {
                    node.rect[3] = node.rect[3].max(up(render::min_height(&node, &spec)));
                }
            }
            let rect = node.rect;
            if shapes::is_container(spec.shape()) {
                d.nodes.insert(0, node); // containers sit behind everything else
            } else {
                d.nodes.push(node);
            }
            json!({"id": id, "element": spec.id, "rect": rect})
        }
        "update_shape" => {
            let i = find_diagram(&p, a)?;
            let d = &mut p.diagrams[i];
            let id = find_node(d, &req_str_or_num(a, "shape")?)?;
            let n = d.node_mut(id).ok_or("No such shape")?;
            for (key, field) in [("name", &mut n.name), ("body", &mut n.body), ("stereotype", &mut n.stereotype), ("doc", &mut n.doc)] {
                if let Some(v) = opt_str(a, key) {
                    *field = v.to_string();
                }
            }
            for (k, key) in ["x", "y", "width", "height"].iter().enumerate() {
                if let Some(v) = num(a, key) {
                    n.rect[k] = v;
                }
            }
            node_json(n)
        }
        "connect" => {
            let i = find_diagram(&p, a)?;
            let elem = element(cat, &p.diagrams[i].kind, req_str(a, "element")?, true)?;
            let (from, to) = (find_node(&p.diagrams[i], &req_str_or_num(a, "from")?)?, find_node(&p.diagrams[i], &req_str_or_num(a, "to")?)?);
            let id = p.new_id();
            let edge = Edge {
                id,
                elem,
                from,
                to,
                name: opt_str(a, "name").unwrap_or("").to_string(),
                doc: String::new(),
                from_label: opt_str(a, "from_label").unwrap_or("").to_string(),
                to_label: opt_str(a, "to_label").unwrap_or("").to_string(),
                route: vec![],
                label_offsets: Default::default(),
                style: None,
            };
            let row = edge_json(&edge);
            p.diagrams[i].edges.push(edge);
            row
        }
        "delete" => {
            let i = find_diagram(&p, a)?;
            let d = &mut p.diagrams[i];
            let items = a.get("items").and_then(Value::as_array).ok_or("items must be a list of names or ids")?;
            let mut ids = vec![];
            for item in items {
                let key = match item {
                    Value::Number(n) => n.to_string(),
                    Value::String(s) => s.clone(),
                    _ => return Err("items must be names or ids".into()),
                };
                ids.push(find_node(d, &key).or_else(|_| find_edge(d, &key))?);
            }
            d.remove(&ids);
            json!({"removed": ids})
        }
        "auto_layout" => {
            let i = find_diagram(&p, a)?;
            let d = &mut p.diagrams[i];
            let ids = layout::movable(d, cat);
            let origin = d.bounds().map_or(pos2(40.0, 40.0), |b| b.min);
            let horizontal = a.get("horizontal").and_then(Value::as_bool).unwrap_or(false);
            for (id, x, y) in layout::layered(d, cat, &ids, origin, GRID, horizontal) {
                if let Some(n) = d.node_mut(id) {
                    n.rect[0] = x;
                    n.rect[1] = y;
                }
            }
            json!({"arranged": ids.len()})
        }
        _ => return Err(format!("Unknown tool {name}")),
    };
    p.save(&path)?;
    Ok(answer)
}

// ----- finding things --------------------------------------------------------------------------

fn opt_str<'a>(a: &'a Value, key: &str) -> Option<&'a str> {
    a.get(key).and_then(Value::as_str)
}

fn req_str<'a>(a: &'a Value, key: &str) -> Result<&'a str, String> {
    opt_str(a, key).filter(|s| !s.trim().is_empty()).ok_or_else(|| format!("{key} is needed"))
}

/// A name or an id given as text or as a number.
fn req_str_or_num(a: &Value, key: &str) -> Result<String, String> {
    match a.get(key) {
        Some(Value::Number(n)) => Ok(n.to_string()),
        Some(Value::String(s)) if !s.trim().is_empty() => Ok(s.clone()),
        _ => Err(format!("{key} is needed")),
    }
}

fn num(a: &Value, key: &str) -> Option<f32> {
    a.get(key).and_then(Value::as_f64).map(|v| v as f32).filter(|v| v.is_finite())
}

fn snap(v: f32) -> f32 {
    (v / GRID).round() * GRID
}

fn project_path(a: &Value) -> Result<PathBuf, String> {
    let path = PathBuf::from(req_str(a, "project")?);
    match path.extension().and_then(|e| e.to_str()) {
        Some(e) if e.eq_ignore_ascii_case(crate::model::FILE_EXTENSION) => Ok(path),
        _ => Err(format!("The project must be a .{} file", crate::model::FILE_EXTENSION)),
    }
}

fn stem(path: &Path) -> String {
    path.file_stem().and_then(|s| s.to_str()).unwrap_or("Project").to_string()
}

/// A diagram type by its name, in any case; a wrong one lists close names.
fn diagram_type<'a>(cat: &'a Catalog, name: &str) -> Result<&'a str, String> {
    if let Some(d) = cat.diagrams.iter().find(|d| d.name.eq_ignore_ascii_case(name)) {
        return Ok(&d.name);
    }
    let close: Vec<&str> = cat.search_types(name).iter().take(8).map(|d| d.name.as_str()).collect();
    Err(format!("No diagram type \"{name}\". {}", if close.is_empty() { "See list_diagram_types.".to_string() } else { format!("Did you mean: {}?", close.join(", ")) }))
}

/// An element the diagram's type offers, by its name or label in any case; `edge` asks for a
/// connector rather than a shape.
fn element(cat: &Catalog, kind: &str, name: &str, edge: bool) -> Result<String, String> {
    let offered: Vec<String> = cat.diagram(kind).map(|d| d.elements.clone()).unwrap_or_default();
    let fits = |e: &String| cat.spec(e).is_edge() == edge;
    let squash = |s: &str| s.chars().filter(|c| c.is_alphanumeric()).collect::<String>().to_lowercase();
    let named = |e: &&String| squash(e) == squash(name) || squash(&cat.spec(e).label) == squash(name);
    if let Some(e) = offered.iter().filter(|e| fits(e)).find(named) {
        return Ok(e.clone());
    }
    // The reference sends a connector type given to "create shape" down its connector path
    // (`v.bgi.ba.createDiagramElement`, `v.mm.isConnector`); a connector needs its two ends here,
    // so the agent is pointed at the tool that takes them.
    if let Some(e) = offered.iter().filter(|e| !fits(e)).find(named) {
        return Err(if edge { format!("{e} is a shape, not a connector: add it with add_shape") } else { format!("{e} is a connector, not a shape: draw it with connect, giving from and to") });
    }
    let names: Vec<&str> = offered.iter().filter(|e| fits(e)).map(String::as_str).collect();
    Err(format!("A {kind} has no {} called \"{name}\". It offers: {}", if edge { "connector" } else { "shape" }, names.join(", ")))
}

fn find_diagram(p: &Project, a: &Value) -> Result<usize, String> {
    let key = req_str_or_num(a, "diagram")?;
    p.diagrams
        .iter()
        .position(|d| d.id.to_string() == key)
        .or_else(|| p.diagrams.iter().position(|d| d.name.eq_ignore_ascii_case(&key)))
        .ok_or_else(|| format!("No diagram \"{key}\". Diagrams: {}", p.diagrams.iter().map(|d| format!("{} ({})", d.name, d.id)).collect::<Vec<_>>().join(", ")))
}

/// A shape by id, or by a name only one shape has.
fn find_node(d: &Diagram, key: &str) -> Result<u64, String> {
    if let Some(n) = d.nodes.iter().find(|n| n.id.to_string() == key) {
        return Ok(n.id);
    }
    let named: Vec<u64> = d.nodes.iter().filter(|n| n.name.eq_ignore_ascii_case(key)).map(|n| n.id).collect();
    match named.as_slice() {
        [id] => Ok(*id),
        [] => Err(format!("No shape \"{key}\" in {}", d.name)),
        many => Err(format!("{} shapes are called \"{key}\" (ids {:?}); use an id", many.len(), many)),
    }
}

fn find_edge(d: &Diagram, key: &str) -> Result<u64, String> {
    d.edges
        .iter()
        .find(|e| e.id.to_string() == key || (!e.name.is_empty() && e.name.eq_ignore_ascii_case(key)))
        .map(|e| e.id)
        .ok_or_else(|| format!("No shape or connector \"{key}\" in {}", d.name))
}

fn text_format(name: &str) -> Result<Format, String> {
    Ok(match name.to_ascii_lowercase().as_str() {
        "mermaid" | "mmd" => Format::Mermaid,
        "plantuml" | "puml" => Format::PlantUml,
        "dot" | "graphviz" => Format::Dot,
        "drawio" | "draw.io" => Format::DrawIo,
        "xmi" => Format::Xmi,
        "sql" => Format::Sql,
        _ => return Err(format!("Unknown format \"{name}\": use mermaid, plantuml, dot, drawio, xmi or sql")),
    })
}

// ----- answers ---------------------------------------------------------------------------------

fn node_json(n: &Node) -> Value {
    json!({"id": n.id, "element": n.elem, "name": n.name, "stereotype": n.stereotype, "body": n.body, "doc": n.doc, "x": n.rect[0], "y": n.rect[1], "width": n.rect[2], "height": n.rect[3]})
}

fn edge_json(e: &Edge) -> Value {
    json!({"id": e.id, "element": e.elem, "from": e.from, "to": e.to, "name": e.name, "from_label": e.from_label, "to_label": e.to_label})
}

fn diagram_json(d: &Diagram) -> Value {
    json!({"id": d.id, "name": d.name, "type": d.kind, "shapes": d.nodes.iter().map(node_json).collect::<Vec<_>>(), "connectors": d.edges.iter().map(edge_json).collect::<Vec<_>>()})
}

/// Add another project's diagrams to `p` under fresh ids, keeping links between them; returns
/// the new diagrams' ids.
fn merge(p: &mut Project, other: Project) -> Vec<u64> {
    let mut map: HashMap<u64, u64> = HashMap::new();
    let mut fresh = |p: &mut Project, old: u64| *map.entry(old).or_insert_with(|| p.new_id());
    let mut added = vec![];
    let mut incoming = other.diagrams;
    for d in &mut incoming {
        d.id = fresh(p, d.id);
        added.push(d.id);
        for n in &mut d.nodes {
            n.id = fresh(p, n.id);
        }
        for e in &mut d.edges {
            e.id = fresh(p, e.id);
            e.from = fresh(p, e.from);
            e.to = fresh(p, e.to);
        }
    }
    for n in incoming.iter_mut().flat_map(|d| d.nodes.iter_mut()) {
        n.link = n.link.and_then(|l| map.get(&l).copied());
    }
    p.diagrams.extend(incoming);
    added
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rpc(cat: &Catalog, method: &str, params: Value) -> Value {
        let line = json!({"jsonrpc": "2.0", "id": 1, "method": method, "params": params}).to_string();
        serde_json::from_str(&answer(cat, &line).unwrap()).unwrap()
    }

    fn tool_call(cat: &Catalog, name: &str, args: Value) -> Value {
        let r = rpc(cat, "tools/call", json!({"name": name, "arguments": args}));
        assert_eq!(r["result"]["isError"], false, "{name}: {}", r["result"]["content"][0]["text"]);
        r["result"]["structuredContent"].clone()
    }

    #[test]
    fn an_agent_draws_and_exports_a_class_diagram() {
        let cat = Catalog::load();
        let dir = std::env::temp_dir().join(format!("vc-mcp-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let project = dir.join("shop.vcraft");
        let project = project.to_str().unwrap();

        assert_eq!(rpc(&cat, "initialize", json!({}))["result"]["serverInfo"]["name"], "visualcraft");
        assert!(rpc(&cat, "tools/list", json!({}))["result"]["tools"].as_array().unwrap().len() >= 15);
        assert!(answer(&cat, r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#).is_none());

        tool_call(&cat, "create_project", json!({"project": project, "overwrite": true}));
        tool_call(&cat, "add_diagram", json!({"project": project, "diagram_type": "class diagram", "name": "Shop"}));
        tool_call(&cat, "add_shape", json!({"project": project, "diagram": "Shop", "element": "Class", "name": "Customer", "body": "- name : String\n--\n+ buy() : void"}));
        tool_call(&cat, "add_shape", json!({"project": project, "diagram": "Shop", "element": "class", "name": "Order"}));
        tool_call(&cat, "connect", json!({"project": project, "diagram": "Shop", "element": "Association", "from": "Customer", "to": "Order", "to_label": "0..*"}));
        tool_call(&cat, "auto_layout", json!({"project": project, "diagram": "Shop"}));

        let d = tool_call(&cat, "get_diagram", json!({"project": project, "diagram": "Shop"}));
        assert_eq!(d["shapes"].as_array().unwrap().len(), 2);
        assert_eq!(d["connectors"][0]["to_label"], "0..*");
        let text = rpc(&cat, "tools/call", json!({"name": "export_text", "arguments": {"project": project, "diagram": "Shop", "format": "mermaid"}}));
        assert!(text["result"]["content"][0]["text"].as_str().unwrap().contains("Customer"));
        let svg = dir.join("shop.svg");
        tool_call(&cat, "export_file", json!({"project": project, "diagram": "Shop", "output": svg}));
        assert!(std::fs::read_to_string(&svg).unwrap().contains("<svg"));

        // Mistakes come back as tool errors that say what would work.
        let wrong = rpc(&cat, "tools/call", json!({"name": "add_shape", "arguments": {"project": project, "diagram": "Shop", "element": "Lifeline"}}));
        assert_eq!(wrong["result"]["isError"], true);
        assert!(wrong["result"]["content"][0]["text"].as_str().unwrap().contains("It offers"));
        let edge = rpc(&cat, "tools/call", json!({"name": "add_shape", "arguments": {"project": project, "diagram": "Shop", "element": "Association"}}));
        assert!(edge["result"]["content"][0]["text"].as_str().unwrap().contains("use connect") || edge["result"]["content"][0]["text"].as_str().unwrap().contains("with connect"));

        let added = tool_call(&cat, "import_text", json!({"project": project, "format": "mermaid", "text": "flowchart TD\n  A[Start] --> B[End]"}));
        assert_eq!(added["added"].as_array().unwrap().len(), 1);
        assert_eq!(tool_call(&cat, "describe_project", json!({"project": project}))["diagrams"].as_array().unwrap().len(), 2);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
