//! Graphviz DOT: nodes with shapes and labels (record shapes become classes), edges with labels.

use super::{members, Sketch};
use crate::catalog::{Catalog, Head, Kind, Line, Shape};
use crate::model::Diagram;
use std::collections::HashMap;
use std::fmt::Write;

#[derive(Clone, PartialEq, Debug)]
enum Tok {
    Id(String),
    Punct(&'static str),
}

fn tokens(text: &str) -> Vec<Tok> {
    let c: Vec<char> = text.chars().collect();
    let mut out = vec![];
    let mut i = 0;
    while i < c.len() {
        let ch = c[i];
        if ch.is_whitespace() {
            i += 1;
        } else if ch == '/' && c.get(i + 1) == Some(&'/') || ch == '#' && (i == 0 || c[i - 1] == '\n') {
            while i < c.len() && c[i] != '\n' {
                i += 1;
            }
        } else if ch == '/' && c.get(i + 1) == Some(&'*') {
            i += 2;
            while i + 1 < c.len() && !(c[i] == '*' && c[i + 1] == '/') {
                i += 1;
            }
            i += 2;
        } else if ch == '"' {
            let mut s = String::new();
            i += 1;
            while i < c.len() && c[i] != '"' {
                if c[i] == '\\' && i + 1 < c.len() {
                    match c[i + 1] {
                        'n' | 'l' | 'r' => s.push('\n'),
                        '"' => s.push('"'),
                        '\n' => {}
                        o => {
                            s.push('\\');
                            s.push(o);
                        }
                    }
                    i += 2;
                } else {
                    s.push(c[i]);
                    i += 1;
                }
            }
            i += 1;
            // "a" + "b" concatenation.
            out.push(Tok::Id(s));
        } else if ch == '<' {
            // HTML label: keep its text only.
            let mut depth = 0;
            let mut s = String::new();
            while i < c.len() {
                if c[i] == '<' {
                    depth += 1;
                } else if c[i] == '>' {
                    depth -= 1;
                    if depth == 0 {
                        i += 1;
                        break;
                    }
                }
                s.push(c[i]);
                i += 1;
            }
            out.push(Tok::Id(html_text(&s)));
        } else if ch == '-' && matches!(c.get(i + 1), Some('>') | Some('-')) {
            out.push(Tok::Punct(if c[i + 1] == '>' { "->" } else { "--" }));
            i += 2;
        } else if "{}[];,=:".contains(ch) {
            out.push(Tok::Punct(match ch {
                '{' => "{",
                '}' => "}",
                '[' => "[",
                ']' => "]",
                ';' => ";",
                ',' => ",",
                '=' => "=",
                _ => ":",
            }));
            i += 1;
        } else {
            let s = i;
            while i < c.len() && (c[i].is_alphanumeric() || c[i] == '_' || c[i] == '.' || (c[i] == '-' && !matches!(c.get(i + 1), Some('>') | Some('-')))) {
                i += 1;
            }
            if i == s {
                i += 1;
                continue;
            }
            out.push(Tok::Id(c[s..i].iter().collect()));
        }
    }
    out
}

fn html_text(s: &str) -> String {
    let s = s.trim_start_matches('<');
    let mut out = String::new();
    let mut in_tag = false;
    let mut tag = String::new();
    for ch in s.chars() {
        match ch {
            '<' => {
                in_tag = true;
                tag.clear();
            }
            '>' => {
                in_tag = false;
                let t = tag.to_ascii_lowercase();
                if t.starts_with("br") || t.starts_with("/tr") || t.starts_with("hr") {
                    out.push('\n');
                }
            }
            _ if in_tag => tag.push(ch),
            _ => out.push(ch),
        }
    }
    super::xml::unescape(out.trim())
}

fn attrs(t: &[Tok], i: &mut usize) -> HashMap<String, String> {
    let mut m = HashMap::new();
    while *i < t.len() && t[*i] == Tok::Punct("[") {
        *i += 1;
        while *i < t.len() && t[*i] != Tok::Punct("]") {
            if let Tok::Id(k) = &t[*i] {
                if t.get(*i + 1) == Some(&Tok::Punct("=")) {
                    if let Some(Tok::Id(v)) = t.get(*i + 2) {
                        m.insert(k.to_ascii_lowercase(), v.clone());
                        *i += 3;
                        continue;
                    }
                }
            }
            *i += 1;
        }
        *i += 1;
    }
    m
}

fn hex(s: &str) -> Option<[u8; 4]> {
    let h = s.strip_prefix('#')?;
    if h.len() < 6 {
        return None;
    }
    let p = |k: usize| u8::from_str_radix(&h[k..k + 2], 16).ok();
    Some([p(0)?, p(2)?, p(4)?, if h.len() >= 8 { p(6)? } else { 255 }])
}

fn apply_node(sk: &mut Sketch, id: &str, a: &HashMap<String, String>) {
    let shape = a.get("shape").map(|s| s.to_ascii_lowercase());
    let elem = match shape.as_deref() {
        Some("box" | "rect" | "rectangle" | "square" | "box3d") => "FlowchartProcess",
        Some("diamond" | "mdiamond") => "FlowchartDecision",
        Some("circle" | "doublecircle" | "mcircle") => "FlowchartOnPageReference",
        Some("point") => "FlowchartStartCircle",
        Some("cylinder") => "FlowchartDatabase",
        Some("parallelogram") => "FlowchartData",
        Some("hexagon") => "FlowchartPreparation",
        Some("note") => "NOTE",
        Some("folder" | "tab") => "Package",
        Some("component") => "Component",
        Some("plaintext" | "plain" | "none") => "TextBox",
        Some("record" | "mrecord") => "Class",
        Some("ellipse" | "oval") | None => "FlowchartTerminator",
        _ => "FlowchartProcess",
    };
    let n = sk.node(id, elem);
    n.elem = elem.into();
    if let Some(l) = a.get("label") {
        if elem == "Class" {
            // {Name|attr\lattr|op()}
            let inner = l.trim().trim_start_matches('{').trim_end_matches('}');
            let mut parts = inner.split('|').map(|p| p.trim().trim_end_matches('\n').to_string());
            n.name = parts.next().unwrap_or_default().replace('\n', " ");
            let rest: Vec<String> = parts.collect();
            n.body = rest.join("\n--\n");
        } else if l != "\\N" {
            n.name = l.clone();
        }
    }
    if let Some(c) = a.get("fillcolor").or(a.get("color")).and_then(|c| hex(c)) {
        if a.contains_key("fillcolor") {
            n.fill = Some(c);
        }
    }
}

fn edge_elem(a: &HashMap<String, String>) -> &'static str {
    let get = |k: &str| a.get(k).map(|s| s.to_ascii_lowercase()).unwrap_or_default();
    let (head, tail, style) = (get("arrowhead"), get("arrowtail"), get("style"));
    if head == "empty" || head == "onormal" {
        return if style.contains("dash") { "Realization" } else { "Generalization" };
    }
    if tail == "diamond" || head == "diamond" {
        return "Composition";
    }
    if tail == "odiamond" || head == "odiamond" {
        return "Aggregation";
    }
    if style.contains("dash") || style.contains("dot") {
        return "Dependency";
    }
    ""
}

pub fn import(text: &str) -> Result<Vec<Sketch>, String> {
    let t = tokens(text);
    let mut sk = Sketch::new("Graph", "");
    let mut i = 0;
    // Header: [strict] (graph|digraph) [name] {
    while i < t.len() && t[i] != Tok::Punct("{") {
        if let (Tok::Id(k), Some(Tok::Id(name))) = (&t[i], t.get(i + 1)) {
            if k == "digraph" || k == "graph" {
                sk.name = name.clone();
            }
        }
        i += 1;
    }
    if i >= t.len() {
        return Err("Not a Graphviz graph (no { found)".into());
    }
    i += 1;
    while i < t.len() {
        match &t[i] {
            Tok::Punct(_) => i += 1,
            Tok::Id(word) if ["node", "edge", "graph"].contains(&word.as_str()) && t.get(i + 1) == Some(&Tok::Punct("[")) => {
                i += 1;
                attrs(&t, &mut i);
            }
            Tok::Id(word) if word == "subgraph" => {
                i += 1;
                if matches!(t.get(i), Some(Tok::Id(_))) {
                    i += 1;
                }
            }
            Tok::Id(first) => {
                let first = first.clone();
                i += 1;
                if t.get(i) == Some(&Tok::Punct("=")) {
                    i += 2;
                    continue;
                }
                // Ports: a:port
                while t.get(i) == Some(&Tok::Punct(":")) {
                    i += 2;
                }
                let mut chain = vec![first];
                while matches!(t.get(i), Some(Tok::Punct("->")) | Some(Tok::Punct("--"))) {
                    i += 1;
                    if let Some(Tok::Id(next)) = t.get(i) {
                        chain.push(next.clone());
                        i += 1;
                        while t.get(i) == Some(&Tok::Punct(":")) {
                            i += 2;
                        }
                    } else {
                        break;
                    }
                }
                let a = attrs(&t, &mut i);
                if chain.len() == 1 {
                    if !sk.has(&chain[0]) {
                        sk.node(&chain[0], "FlowchartTerminator");
                    }
                    apply_node(&mut sk, &chain[0].clone(), &a);
                } else {
                    for w in chain.windows(2) {
                        for id in w {
                            if !sk.has(id) {
                                sk.node(id, "FlowchartTerminator");
                            }
                        }
                        let e = sk.edge(edge_elem(&a), &w[0], &w[1], a.get("label").map(String::as_str).unwrap_or(""));
                        e.from_label = a.get("taillabel").cloned().unwrap_or_default();
                        e.to_label = a.get("headlabel").cloned().unwrap_or_default();
                    }
                }
            }
        }
    }
    // Class-like records make it a class diagram.
    if sk.nodes.iter().any(|n| n.elem == "Class") {
        sk.kind = "Class Diagram".into();
    }
    Ok(vec![sk])
}

fn q(s: &str) -> String {
    format!("\"{}\"", s.replace('\\', "\\\\").replace('"', "\\\"").replace('\n', "\\n"))
}

fn record_escape(s: &str) -> String {
    s.chars().map(|c| if "{}|<>\"\\".contains(c) { format!("\\{c}") } else { c.to_string() }).collect()
}

pub fn export(d: &Diagram, cat: &Catalog) -> String {
    let mut s = format!("digraph {} {{\n    rankdir=TB;\n    node [fontname=\"Helvetica\", fontsize=11];\n    edge [fontname=\"Helvetica\", fontsize=10];\n", q(&d.name));
    for n in &d.nodes {
        let spec = cat.spec(&n.elem);
        let name = if n.name.is_empty() { spec.label.clone() } else { n.name.clone() };
        let fill = n.fill.map(|c| [c[0], c[1], c[2]]).unwrap_or([spec.fill.r(), spec.fill.g(), spec.fill.b()]);
        let color = format!("#{:02x}{:02x}{:02x}", fill[0], fill[1], fill[2]);
        let shape = spec.shape();
        let (shape_name, label) = if shape == Shape::Classifier {
            let (a, o) = members(&n.body);
            let lines = |v: &[String]| v.iter().map(|l| format!("{}\\l", record_escape(l))).collect::<String>();
            ("record", format!("\"{{{}|{}|{}}}\"", record_escape(&name).replace('\n', " "), lines(&a), lines(&o)))
        } else {
            let sh = match shape {
                Shape::Diamond | Shape::DoubleDiamond => "diamond",
                Shape::Ellipse | Shape::DashedEllipse | Shape::DoubleEllipse => "ellipse",
                Shape::Stadium => "ellipse",
                Shape::Circle | Shape::EventStart | Shape::EventEnd | Shape::EventIntermediate => "circle",
                Shape::InitialDot | Shape::Dot => "point",
                Shape::Bullseye => "doublecircle",
                Shape::Cylinder | Shape::StoredData | Shape::Pipe => "cylinder",
                Shape::Parallelogram => "parallelogram",
                Shape::Hexagon => "hexagon",
                Shape::Note | Shape::Annotation => "note",
                Shape::Package | Shape::Frame => "folder",
                Shape::Component => "component",
                Shape::Text => "plaintext",
                _ => "box",
            };
            (sh, q(&name))
        };
        let _ = writeln!(s, "    n{} [label={label}, shape={shape_name}, style=filled, fillcolor=\"{color}\"];", n.id);
    }
    for e in &d.edges {
        let mut a = vec![];
        if !e.name.is_empty() {
            a.push(format!("label={}", q(&e.name)));
        }
        if !e.from_label.is_empty() {
            a.push(format!("taillabel={}", q(&e.from_label)));
        }
        if !e.to_label.is_empty() {
            a.push(format!("headlabel={}", q(&e.to_label)));
        }
        if let Kind::Edge(st) = cat.spec(&e.elem).kind {
            if matches!(st.line, Line::Dashed | Line::Dotted) {
                a.push("style=dashed".into());
            }
            let head = match st.head {
                Head::None => "none",
                Head::Hollow => "empty",
                Head::Open => "vee",
                Head::Diamond => "odiamond",
                Head::FilledDiamond => "diamond",
                Head::Crow => "crow",
                Head::Bar => "tee",
                Head::Circle => "odot",
                Head::FilledCircle => "dot",
                _ => "normal",
            };
            a.push(format!("arrowhead={head}"));
            let tail = match st.tail {
                Head::Diamond => Some("odiamond"),
                Head::FilledDiamond => Some("diamond"),
                Head::Crow => Some("crow"),
                Head::Bar => Some("tee"),
                Head::Filled => Some("normal"),
                _ => None,
            };
            if let Some(t) = tail {
                a.push(format!("arrowtail={t}"));
                a.push("dir=both".into());
            }
        }
        let attrs = if a.is_empty() { String::new() } else { format!(" [{}]", a.join(", ")) };
        let _ = writeln!(s, "    n{} -> n{}{attrs};", e.from, e.to);
    }
    s.push_str("}\n");
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_dot() {
        let s = &import("digraph G {\n  // comment\n  node [shape=box];\n  a [label=\"Start\", shape=ellipse];\n  b [shape=diamond, label=\"Ok?\"];\n  a -> b -> c [label=\"go\"];\n  c [shape=record, label=\"{Car|- wheels : int\\l|+ drive()\\l}\"];\n}\n").unwrap()[0];
        assert_eq!(s.nodes.len(), 3);
        assert_eq!(s.edges.len(), 2);
        assert_eq!(s.nodes[1].elem, "FlowchartDecision");
        assert_eq!(s.nodes[2].name, "Car");
        assert_eq!(s.nodes[2].body, "- wheels : int\n--\n+ drive()");
        assert_eq!(s.edges[1].name, "go");
    }
}
