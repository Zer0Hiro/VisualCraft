//! draw.io / diagrams.net files (.drawio, .xml): every page, compressed or not.

use super::xml::{self, esc, El};
use super::{members, Sketch};
use crate::catalog::{Catalog, Head, Kind, Line, Shape};
use crate::model::Diagram;
use base64::Engine;
use std::collections::HashMap;
use std::fmt::Write;
use std::io::Read;

// ----- import -------------------------------------------------------------------

pub fn import(text: &str) -> Result<Vec<Sketch>, String> {
    let root = xml::parse(text)?;
    let mut out = vec![];
    match root.local() {
        "mxfile" => {
            for (i, d) in root.kids("diagram").enumerate() {
                let name = d.attr("name").map(String::from).unwrap_or_else(|| format!("Page {}", i + 1));
                let model = match d.kids("mxGraphModel").next() {
                    Some(m) => m.clone(),
                    None if !d.text.trim().is_empty() => xml::parse(&inflate(d.text.trim())?)?,
                    None => continue,
                };
                out.push(page(&name, &model));
            }
        }
        "mxGraphModel" => out.push(page("Page 1", &root)),
        _ => return Err("Not a draw.io file".into()),
    }
    Ok(out)
}

/// Compressed pages: base64, then raw deflate, then URL encoding.
fn inflate(data: &str) -> Result<String, String> {
    let bytes = base64::engine::general_purpose::STANDARD.decode(data.split_whitespace().collect::<String>()).map_err(|e| format!("Bad draw.io page data: {e}"))?;
    let mut s = String::new();
    flate2::read::DeflateDecoder::new(&bytes[..]).read_to_string(&mut s).map_err(|e| format!("Couldn't unpack a draw.io page: {e}"))?;
    Ok(percent_decode(&s))
}

fn percent_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' && i + 2 < b.len() {
            if let Ok(v) = u8::from_str_radix(&s[i + 1..i + 3], 16) {
                out.push(v);
                i += 3;
                continue;
            }
        }
        out.push(b[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// HTML labels to plain text.
fn plain(v: &str) -> String {
    let mut out = String::new();
    let mut tag = String::new();
    let mut in_tag = false;
    for c in v.chars() {
        match c {
            '<' => {
                in_tag = true;
                tag.clear();
            }
            '>' if in_tag => {
                in_tag = false;
                let t = tag.trim_start_matches('/').to_ascii_lowercase();
                if (t.starts_with("br") || t.starts_with("div") || t.starts_with("p") || t.starts_with("hr") || t.starts_with("li")) && !out.ends_with('\n') && !out.is_empty() {
                    out.push('\n');
                }
            }
            _ if in_tag => tag.push(c),
            _ => out.push(c),
        }
    }
    xml::unescape(&out).replace('\u{a0}', " ").trim().to_string()
}

fn style_map(style: &str) -> (String, HashMap<String, String>) {
    let mut base = String::new();
    let mut m = HashMap::new();
    for part in style.split(';').filter(|p| !p.is_empty()) {
        match part.split_once('=') {
            Some((k, v)) => {
                m.insert(k.to_string(), v.to_string());
            }
            None if base.is_empty() => base = part.to_string(),
            None => {
                m.insert(part.to_string(), "1".into());
            }
        }
    }
    (base, m)
}

struct Cell {
    id: String,
    value: String,
    style: String,
    parent: String,
    vertex: bool,
    edge: bool,
    source: String,
    target: String,
    geo: [f32; 4],
}

fn cells(model: &El) -> Vec<Cell> {
    let mut all = vec![];
    model.walk(&mut all);
    let mut out = vec![];
    for el in all {
        let (cell, value) = match el.local() {
            "mxCell" => (el, el.attr("value").unwrap_or("").to_string()),
            // <UserObject label=…><mxCell …/></UserObject>
            "UserObject" | "object" => match el.kids("mxCell").next() {
                Some(c) => (c, el.attr("label").unwrap_or("").to_string()),
                None => continue,
            },
            _ => continue,
        };
        if el.local() == "mxCell" && el.attr("id").is_none() {
            continue;
        }
        let id = if el.local() == "mxCell" { cell.attr("id") } else { el.attr("id") }.unwrap_or("").to_string();
        // Skip mxCells already taken through their UserObject.
        if out.iter().any(|c: &Cell| c.id == id) {
            continue;
        }
        let g = cell.kids("mxGeometry").next();
        let f = |k: &str, d: f32| g.and_then(|g| g.attr(k)).and_then(|v| v.parse().ok()).unwrap_or(d);
        out.push(Cell {
            id,
            value,
            style: cell.attr("style").unwrap_or("").to_string(),
            parent: cell.attr("parent").unwrap_or("").to_string(),
            vertex: cell.attr("vertex") == Some("1"),
            edge: cell.attr("edge") == Some("1"),
            source: cell.attr("source").unwrap_or("").to_string(),
            target: cell.attr("target").unwrap_or("").to_string(),
            geo: [f("x", 0.0), f("y", 0.0), f("width", 120.0), f("height", 60.0)],
        });
    }
    out
}

fn elem_for(base: &str, m: &HashMap<String, String>) -> &'static str {
    let shape = m.get("shape").map(String::as_str).unwrap_or(base);
    let fill = m.get("fillColor").map(|s| s.to_ascii_lowercase()).unwrap_or_default();
    let has = |s: &str| shape.contains(s);
    if has("umlActor") {
        "Actor"
    } else if has("umlLifeline") {
        "InteractionLifeLine"
    } else if has("umlFrame") {
        "Frame"
    } else if has("note") {
        "NOTE"
    } else if has("cylinder") || has("datastore") || has("database") {
        "FlowchartDatabase"
    } else if has("multi-document") {
        "FlowchartMultipleDocuments"
    } else if has("document") {
        "FlowchartDocument"
    } else if has("parallelogram") || shape.ends_with("flowchart.data") {
        "FlowchartData"
    } else if has("predefined") || shape == "process" {
        "FlowchartPredefinedProcess"
    } else if has("hexagon") || has("preparation") {
        "FlowchartPreparation"
    } else if has("manualInput") || has("manual_input") {
        "FlowchartManualInput"
    } else if has("delay") {
        "FlowchartDelay"
    } else if has("display") {
        "FlowchartDisplay"
    } else if has("offPage") || has("off-page") {
        "FlowchartOffPageLink"
    } else if has("terminator") {
        "FlowchartTerminator"
    } else if has("rhombus") || has("decision") {
        "FlowchartDecision"
    } else if has("cube") {
        "Node"
    } else if has("component") {
        "Component"
    } else if has("folder") {
        "Package"
    } else if has("doubleEllipse") {
        "ActivityFinalNode"
    } else if has("ellipse") || has("start_") || has("on-page") {
        if fill == "#000000" || fill == "#000" {
            "InitialNode"
        } else {
            "Oval"
        }
    } else if base == "text" {
        "TextBox"
    } else if m.get("rounded").map(String::as_str) == Some("1") && m.get("arcSize").and_then(|a| a.parse::<f32>().ok()).unwrap_or(0.0) >= 40.0 {
        "FlowchartTerminator"
    } else {
        "FlowchartProcess"
    }
}

fn hex(s: &str) -> Option<[u8; 4]> {
    let h = s.strip_prefix('#')?;
    let h = if h.len() == 3 { h.chars().flat_map(|c| [c, c]).collect::<String>() } else { h.to_string() };
    if h.len() < 6 {
        return None;
    }
    let p = |k: usize| u8::from_str_radix(&h[k..k + 2], 16).ok();
    Some([p(0)?, p(2)?, p(4)?, 255])
}

fn edge_elem(m: &HashMap<String, String>) -> (&'static str, bool) {
    let get = |k: &str| m.get(k).map(String::as_str).unwrap_or("");
    let (end, start) = (get("endArrow"), get("startArrow"));
    let dashed = get("dashed") == "1";
    let filled = |k: &str| m.get(k).map(String::as_str) != Some("0");
    let many = |a: &str| a.contains("Many") || a == "ERmany";
    if end.starts_with("ER") || start.starts_with("ER") {
        let e = match (many(start), many(end)) {
            (false, false) => "OneToOneRelationship",
            (false, true) => "OneToManyRelationship",
            (true, false) => "ManyToOneRelationship",
            (true, true) => "ManyToManyRelationship",
        };
        return (e, false);
    }
    if end == "block" && !filled("endFill") {
        return (if dashed { "Realization" } else { "Generalization" }, false);
    }
    if start.contains("diamond") {
        return (if filled("startFill") { "Composition" } else { "Aggregation" }, false);
    }
    if end.contains("diamond") {
        return (if filled("endFill") { "Composition" } else { "Aggregation" }, true);
    }
    if dashed {
        return ("Dependency", false);
    }
    ("", false)
}

fn page(name: &str, model: &El) -> Sketch {
    let cs = cells(model);
    let by_id: HashMap<&str, &Cell> = cs.iter().map(|c| (c.id.as_str(), c)).collect();
    let mut sk = Sketch::new(name, "");
    // Absolute position: children are relative to their vertex parents.
    let abs = |c: &Cell| {
        let mut r = c.geo;
        let mut p = by_id.get(c.parent.as_str());
        let mut guard = 0;
        while let Some(pc) = p {
            if !pc.vertex || guard > 32 {
                break;
            }
            r[0] += pc.geo[0];
            r[1] += pc.geo[1];
            p = by_id.get(pc.parent.as_str());
            guard += 1;
        }
        r
    };
    // UML classes: a swimlane whose children are text rows and separator lines.
    let mut owner: HashMap<&str, &str> = HashMap::new();
    for c in cs.iter().filter(|c| c.vertex) {
        let (base, m) = style_map(&c.style);
        let rows: Vec<&Cell> = cs.iter().filter(|k| k.vertex && k.parent == c.id).collect();
        let is_class = (base == "swimlane" || m.contains_key("swimlane")) && !rows.is_empty() && rows.iter().all(|r| {
            let (b, _) = style_map(&r.style);
            b == "text" || b == "line"
        });
        if is_class {
            let mut rows = rows;
            rows.sort_by(|a, b| a.geo[1].total_cmp(&b.geo[1]));
            let body: Vec<String> = rows.iter().map(|r| if style_map(&r.style).0 == "line" { "--".to_string() } else { plain(&r.value) }).collect();
            for r in &rows {
                owner.insert(&r.id, &c.id);
            }
            let raw = plain(&c.value);
            let mut lines: Vec<&str> = raw.lines().collect();
            let mut elem = "Class";
            let mut stereo = String::new();
            if lines.len() > 1 && (lines[0].contains('«') || lines[0].contains("<<")) {
                let k = lines.remove(0).trim_matches(['«', '»', '<', '>', ' ']).to_string();
                match k.as_str() {
                    "interface" => elem = "InterfaceClass",
                    "enumeration" | "enum" => elem = "Enumeration",
                    _ => stereo = k,
                }
            }
            let n = sk.node(&c.id, elem);
            n.name = lines.join(" ");
            n.stereotype = stereo;
            n.body = body.join("\n").trim_matches('-').trim().to_string();
            n.rect = Some(abs(c));
            n.fill = m.get("fillColor").and_then(|f| hex(f));
        }
    }
    let mut edge_labels: HashMap<&str, String> = HashMap::new();
    for c in cs.iter().filter(|c| c.vertex) {
        if owner.contains_key(c.id.as_str()) || sk.has(&c.id) {
            continue;
        }
        let (base, m) = style_map(&c.style);
        if by_id.get(c.parent.as_str()).is_some_and(|p| p.edge) {
            edge_labels.insert(&c.parent, plain(&c.value));
            continue;
        }
        if base == "group" || base == "line" {
            continue;
        }
        let elem = elem_for(&base, &m);
        let n = sk.node(&c.id, elem);
        n.name = plain(&c.value);
        n.rect = Some(abs(c));
        n.fill = m.get("fillColor").and_then(|f| hex(f));
    }
    for c in cs.iter().filter(|c| c.edge) {
        let resolve = |id: &str| owner.get(id).copied().unwrap_or(id).to_string();
        let (s, t) = (resolve(&c.source), resolve(&c.target));
        if !sk.has(&s) || !sk.has(&t) {
            continue;
        }
        let (_, m) = style_map(&c.style);
        let (elem, swap) = edge_elem(&m);
        let name = if c.value.is_empty() { edge_labels.get(c.id.as_str()).cloned().unwrap_or_default() } else { plain(&c.value) };
        let (from, to) = if swap { (t, s) } else { (s, t) };
        sk.edge(elem, &from, &to, &name);
    }
    sk
}

// ----- export -------------------------------------------------------------------

fn html(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('\n', "<br>")
}

fn shape_style(shape: Shape) -> &'static str {
    match shape {
        Shape::RoundRect | Shape::SubProcess | Shape::DashedRoundRect => "rounded=1;whiteSpace=wrap;",
        Shape::Stadium => "rounded=1;arcSize=50;whiteSpace=wrap;",
        Shape::Ellipse | Shape::DashedEllipse | Shape::Circle | Shape::EventStart | Shape::EventIntermediate | Shape::EventEnd | Shape::HollowDot => "ellipse;whiteSpace=wrap;",
        Shape::DoubleEllipse | Shape::Bullseye => "ellipse;shape=doubleEllipse;whiteSpace=wrap;",
        Shape::InitialDot | Shape::Dot => "ellipse;fillColor=#000000;",
        Shape::Diamond | Shape::DoubleDiamond => "rhombus;whiteSpace=wrap;",
        Shape::Cylinder | Shape::StoredData | Shape::Pipe => "shape=cylinder3;boundedLbl=1;backgroundOutline=1;size=12;whiteSpace=wrap;",
        Shape::Parallelogram => "shape=parallelogram;perimeter=parallelogramPerimeter;fixedSize=1;whiteSpace=wrap;",
        Shape::Hexagon => "shape=hexagon;perimeter=hexagonPerimeter2;fixedSize=1;whiteSpace=wrap;",
        Shape::Document => "shape=document;boundedLbl=1;whiteSpace=wrap;",
        Shape::MultiDocument => "shape=mxgraph.flowchart.multi-document;whiteSpace=wrap;",
        Shape::Note | Shape::Annotation | Shape::Callout => "shape=note;size=14;whiteSpace=wrap;",
        Shape::Actor | Shape::Person => "shape=umlActor;verticalLabelPosition=bottom;verticalAlign=top;",
        Shape::Lifeline => "shape=umlLifeline;perimeter=lifelinePerimeter;container=1;collapsible=0;recursiveResize=0;",
        Shape::Package => "shape=folder;tabWidth=60;tabHeight=14;tabPosition=left;verticalAlign=top;whiteSpace=wrap;",
        Shape::Frame => "shape=umlFrame;whiteSpace=wrap;",
        Shape::Component => "shape=component;align=left;spacingLeft=36;whiteSpace=wrap;",
        Shape::Node3D => "shape=cube;size=10;flipH=1;whiteSpace=wrap;",
        Shape::Subroutine => "shape=process;whiteSpace=wrap;",
        Shape::Delay => "shape=delay;whiteSpace=wrap;",
        Shape::Display => "shape=display;whiteSpace=wrap;",
        Shape::ManualInput => "shape=manualInput;size=12;whiteSpace=wrap;",
        Shape::Trapezoid => "shape=trapezoid;whiteSpace=wrap;",
        Shape::OffPage => "shape=offPageConnector;whiteSpace=wrap;",
        Shape::Text => "text;align=center;verticalAlign=middle;",
        Shape::Bar => "rounded=0;fillColor=#000000;",
        _ => "rounded=0;whiteSpace=wrap;",
    }
}

fn arrow(h: Head) -> (&'static str, &'static str) {
    match h {
        Head::None => ("none", "0"),
        Head::Open => ("open", "0"),
        Head::Filled => ("block", "1"),
        Head::Hollow => ("block", "0"),
        Head::Diamond => ("diamondThin", "0"),
        Head::FilledDiamond => ("diamondThin", "1"),
        Head::Circle => ("oval", "0"),
        Head::FilledCircle => ("oval", "1"),
        Head::Crow => ("ERmany", "0"),
        Head::Bar => ("ERone", "0"),
        Head::CirclePlus => ("circlePlus", "0"),
    }
}

pub fn export(diagrams: &[&Diagram], cat: &Catalog) -> String {
    let mut s = String::from("<mxfile host=\"VisualCraft\" type=\"device\">\n");
    for d in diagrams {
        let _ = writeln!(s, "  <diagram id=\"d{}\" name=\"{}\">\n    <mxGraphModel grid=\"1\" gridSize=\"10\" guides=\"1\" connect=\"1\" arrows=\"1\" page=\"0\">\n      <root>\n        <mxCell id=\"0\"/>\n        <mxCell id=\"1\" parent=\"0\"/>", d.id, esc(&d.name));
        for n in &d.nodes {
            let spec = cat.spec(&n.elem);
            let fill = n.fill.map(|c| [c[0], c[1], c[2]]).unwrap_or([spec.fill.r(), spec.fill.g(), spec.fill.b()]);
            let color = format!("fillColor=#{:02X}{:02X}{:02X};", fill[0], fill[1], fill[2]);
            let [x, y, w, h] = n.rect;
            let name = if n.name.is_empty() && !matches!(spec.shape(), Shape::InitialDot | Shape::Bullseye | Shape::Bar | Shape::Dot) { spec.label.clone() } else { n.name.clone() };
            if spec.shape() == Shape::Classifier {
                let keyword = spec.keyword.clone().or_else(|| (!n.stereotype.is_empty()).then(|| n.stereotype.clone()));
                let title = match keyword {
                    Some(k) => format!("«{}»<br><b>{}</b>", html(&k), html(&name)),
                    None => format!("<b>{}</b>", html(&name)),
                };
                let head = if title.contains("<br>") { 40.0 } else { 26.0 };
                let _ = writeln!(s, "        <mxCell id=\"n{}\" value=\"{}\" style=\"swimlane;fontStyle=0;align=center;verticalAlign=top;childLayout=stackLayout;horizontal=1;startSize={head};horizontalStack=0;resizeParent=1;resizeParentMax=0;resizeLast=0;collapsible=1;marginBottom=0;html=1;{color}\" vertex=\"1\" parent=\"1\">\n          <mxGeometry x=\"{x}\" y=\"{y}\" width=\"{w}\" height=\"{h}\" as=\"geometry\"/>\n        </mxCell>", n.id, esc(&title));
                let (attrs, ops) = members(&n.body);
                let mut rows: Vec<Option<&String>> = attrs.iter().map(Some).collect();
                if !ops.is_empty() {
                    rows.push(None);
                    rows.extend(ops.iter().map(Some));
                }
                let mut ry = head;
                for (i, r) in rows.iter().enumerate() {
                    match r {
                        Some(text) => {
                            let _ = writeln!(s, "        <mxCell id=\"n{}r{i}\" value=\"{}\" style=\"text;strokeColor=none;fillColor=none;align=left;verticalAlign=top;spacingLeft=4;spacingRight=4;overflow=hidden;rotatable=0;points=[[0,0.5],[1,0.5]];portConstraint=eastwest;html=1;\" vertex=\"1\" parent=\"n{}\">\n          <mxGeometry y=\"{ry}\" width=\"{w}\" height=\"20\" as=\"geometry\"/>\n        </mxCell>", n.id, esc(&html(text)), n.id);
                            ry += 20.0;
                        }
                        None => {
                            let _ = writeln!(s, "        <mxCell id=\"n{}r{i}\" value=\"\" style=\"line;strokeWidth=1;fillColor=none;align=left;verticalAlign=middle;spacingTop=-1;spacingLeft=3;spacingRight=3;rotatable=0;labelPosition=right;points=[];portConstraint=eastwest;\" vertex=\"1\" parent=\"n{}\">\n          <mxGeometry y=\"{ry}\" width=\"{w}\" height=\"8\" as=\"geometry\"/>\n        </mxCell>", n.id, n.id);
                            ry += 8.0;
                        }
                    }
                }
            } else {
                let _ = writeln!(s, "        <mxCell id=\"n{}\" value=\"{}\" style=\"{}html=1;{color}\" vertex=\"1\" parent=\"1\">\n          <mxGeometry x=\"{x}\" y=\"{y}\" width=\"{w}\" height=\"{h}\" as=\"geometry\"/>\n        </mxCell>", n.id, esc(&html(&name)), shape_style(spec.shape()));
            }
        }
        for e in &d.edges {
            let mut style = String::from("html=1;rounded=0;");
            if let Kind::Edge(st) = cat.spec(&e.elem).kind {
                let (end, end_fill) = arrow(st.head);
                let (start, start_fill) = arrow(st.tail);
                let _ = write!(style, "endArrow={end};endFill={end_fill};startArrow={start};startFill={start_fill};");
                match st.line {
                    Line::Dashed => style.push_str("dashed=1;"),
                    Line::Dotted => style.push_str("dashed=1;dashPattern=1 3;"),
                    Line::Thick => style.push_str("strokeWidth=3;"),
                    Line::Solid => {}
                }
            }
            let _ = writeln!(s, "        <mxCell id=\"e{}\" value=\"{}\" style=\"{style}\" edge=\"1\" parent=\"1\" source=\"n{}\" target=\"n{}\">\n          <mxGeometry relative=\"1\" as=\"geometry\"/>\n        </mxCell>", e.id, esc(&html(&e.name)), e.from, e.to);
            for (label, x) in [(&e.from_label, "-0.8"), (&e.to_label, "0.8")] {
                if !label.is_empty() {
                    let _ = writeln!(s, "        <mxCell id=\"e{}{}\" value=\"{}\" style=\"edgeLabel;resizable=0;html=1;align=center;verticalAlign=bottom;\" vertex=\"1\" connectable=\"0\" parent=\"e{}\">\n          <mxGeometry x=\"{x}\" relative=\"1\" as=\"geometry\"/>\n        </mxCell>", e.id, if x.starts_with('-') { "f" } else { "t" }, esc(&html(label)), e.id);
                }
            }
        }
        s.push_str("      </root>\n    </mxGraphModel>\n  </diagram>\n");
    }
    s.push_str("</mxfile>\n");
    s
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write as _;

    #[test]
    fn reads_plain_and_compressed_pages() {
        let model = r#"<mxGraphModel><root><mxCell id="0"/><mxCell id="1" parent="0"/>
<mxCell id="a" value="Start" style="ellipse;whiteSpace=wrap;html=1;" vertex="1" parent="1"><mxGeometry x="10" y="20" width="80" height="40" as="geometry"/></mxCell>
<mxCell id="b" value="Is it &lt;b&gt;ok&lt;/b&gt;?" style="rhombus;whiteSpace=wrap;html=1;fillColor=#dae8fc;" vertex="1" parent="1"><mxGeometry x="10" y="120" width="80" height="80" as="geometry"/></mxCell>
<mxCell id="c" value="yes" style="endArrow=classic;html=1;" edge="1" parent="1" source="a" target="b"><mxGeometry relative="1" as="geometry"/></mxCell>
</root></mxGraphModel>"#;
        let s = &import(&format!("<mxfile><diagram name=\"One\">{model}</diagram></mxfile>")).unwrap()[0];
        assert_eq!(s.name, "One");
        assert_eq!(s.nodes.len(), 2);
        assert_eq!(s.nodes[1].elem, "FlowchartDecision");
        assert_eq!(s.nodes[1].name, "Is it ok?");
        assert_eq!(s.nodes[1].rect, Some([10.0, 120.0, 80.0, 80.0]));
        assert_eq!(s.edges[0].name, "yes");

        // The same page the way draw.io compresses it.
        let encoded: String = model.bytes().map(|b| if b.is_ascii_alphanumeric() { (b as char).to_string() } else { format!("%{b:02X}") }).collect();
        let mut z = flate2::write::DeflateEncoder::new(Vec::new(), flate2::Compression::default());
        z.write_all(encoded.as_bytes()).unwrap();
        let packed = base64::engine::general_purpose::STANDARD.encode(z.finish().unwrap());
        let s = &import(&format!("<mxfile><diagram name=\"Two\">{packed}</diagram></mxfile>")).unwrap()[0];
        assert_eq!((s.nodes.len(), s.edges.len()), (2, 1));
    }
}
