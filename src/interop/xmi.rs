//! UML XMI (2.x, and the classes of 1.x): classes, interfaces, enumerations, actors, use cases,
//! components, their members, and generalizations, associations, dependencies, include/extend.

use super::xml::{self, esc, El};
use super::{body_from, members, Rel, Sketch};
use crate::catalog::{Catalog, Shape};
use crate::model::Diagram;
use std::collections::{HashMap, HashSet};
use std::fmt::Write;

// ----- import -------------------------------------------------------------------

fn uml_type(el: &El) -> String {
    el.attr("xmi:type").or(el.attr("xsi:type")).unwrap_or("").trim_start_matches("uml:").to_string()
}

fn xid(el: &El) -> Option<&str> {
    el.attr("xmi:id").or(el.attr("xmi.id")).or(el.attr("id"))
}

/// A reference given as an attribute, or as a child with xmi:idref or href.
fn reference(el: &El, key: &str) -> Vec<String> {
    if let Some(v) = el.attr(key) {
        return v.split_whitespace().map(String::from).collect();
    }
    el.kids(key)
        .filter_map(|c| c.attr("xmi:idref").or(c.attr("idref")).map(String::from).or_else(|| c.attr("href").map(|h| h.rsplit('#').next().unwrap_or(h).to_string())))
        .collect()
}

fn vis(v: Option<&str>) -> &'static str {
    match v {
        Some("private") => "- ",
        Some("protected") => "# ",
        Some("package") => "~ ",
        Some("public") => "+ ",
        _ => "",
    }
}

fn multiplicity(p: &El) -> String {
    let val = |k: &str| p.kids(k).next().map(|v| v.attr("value").unwrap_or(if uml_type(v) == "LiteralUnlimitedNatural" { "*" } else { "0" }).to_string());
    match (val("lowerValue"), val("upperValue")) {
        (None, None) => String::new(),
        (l, u) => {
            let l = l.unwrap_or_else(|| "1".into());
            let u = u.unwrap_or_else(|| "1".into());
            let u = if u == "-1" { "*".to_string() } else { u };
            if l == u {
                l
            } else if l == "0" && u == "*" {
                "*".into()
            } else {
                format!("{l}..{u}")
            }
        }
    }
}

pub fn import(text: &str) -> Result<Vec<Sketch>, String> {
    let root = xml::parse(text)?;
    let mut all = vec![&root];
    root.walk(&mut all);
    let by_id: HashMap<&str, &El> = all.iter().filter_map(|e| xid(e).map(|i| (i, *e))).collect();
    let name_of = |id: &str| -> String {
        by_id.get(id).and_then(|e| e.attr("name")).map(String::from).unwrap_or_else(|| id.rsplit(['#', '/', '.']).next().unwrap_or(id).to_string())
    };
    let type_name = |el: &El| -> String {
        let t = reference(el, "type");
        t.first().map(|id| name_of(id)).unwrap_or_default()
    };

    let mut classes = Sketch::new("Class Diagram", "Class Diagram");
    let mut cases = Sketch::new("Use Case Diagram", "Use Case Diagram");
    let mut where_is: HashMap<String, bool> = HashMap::new(); // id → in use case diagram
    for el in &all {
        let t = uml_type(el);
        // XMI 1.x writes the type as the element name: <UML:Class xmi.id=… name=…>
        let t = if t.is_empty() && el.name.starts_with("UML:") && el.attr("xmi.id").is_some() { el.local().to_string() } else { t };
        let elem = match t.as_str() {
            "Class" | "DataType" | "Signal" => "Class",
            "Interface" => "InterfaceClass",
            "Enumeration" => "Enumeration",
            "Actor" => "Actor",
            "UseCase" => "UseCase",
            "Component" => "Component",
            // A package inside another package is a shape; a top-level one only groups the model.
            "Package" if all.iter().any(|p| uml_type(p) == "Package" && p.children.iter().any(|c| std::ptr::eq(c, *el))) => "Package",
            _ => continue,
        };
        let Some(id) = xid(el) else { continue };
        let use_case = matches!(elem, "Actor" | "UseCase");
        let mut attrs = vec![];
        let mut ops = vec![];
        for a in el.children.iter().filter(|c| matches!(c.local(), "ownedAttribute" | "Attribute" | "ownedLiteral")) {
            if a.attr("association").is_some() {
                continue;
            }
            let ty = type_name(a);
            let n = a.attr("name").unwrap_or("");
            attrs.push(format!("{}{n}{}", vis(a.attr("visibility")), if ty.is_empty() { String::new() } else { format!(" : {ty}") }));
        }
        for o in el.children.iter().filter(|c| matches!(c.local(), "ownedOperation" | "Operation")) {
            let mut params = vec![];
            let mut ret = String::new();
            for p in o.children.iter().filter(|c| matches!(c.local(), "ownedParameter" | "Parameter")) {
                let ty = type_name(p);
                if p.attr("direction") == Some("return") || p.attr("kind") == Some("return") {
                    ret = ty;
                } else {
                    let n = p.attr("name").unwrap_or("");
                    params.push(if ty.is_empty() { n.to_string() } else { format!("{n} : {ty}") });
                }
            }
            ops.push(format!("{}{}({}){}", vis(o.attr("visibility")), o.attr("name").unwrap_or(""), params.join(", "), if ret.is_empty() { String::new() } else { format!(" : {ret}") }));
        }
        let sk = if use_case { &mut cases } else { &mut classes };
        let n = sk.node(id, elem);
        n.name = el.attr("name").unwrap_or("").to_string();
        if el.attr("isAbstract") == Some("true") {
            n.stereotype = "abstract".into();
        }
        n.body = body_from(&attrs, &ops);
        where_is.insert(id.to_string(), use_case);
    }

    let mut add_edge = |elem: &str, from: &str, to: &str, name: &str, labels: (String, String)| {
        let (Some(&a), Some(&b)) = (where_is.get(from), where_is.get(to)) else { return };
        let sk = if a && b { &mut cases } else if !a && !b { &mut classes } else { return };
        let e = sk.edge(elem, from, to, name);
        e.from_label = labels.0;
        e.to_label = labels.1;
    };
    for el in &all {
        match el.local() {
            "generalization" | "Generalization" => {
                // The owner is the specific class; find it as the element holding this child.
                let general = reference(el, "general");
                if let (Some(g), Some(owner)) = (general.first(), all.iter().find(|p| p.children.iter().any(|c| std::ptr::eq(c, *el))).and_then(|p| xid(p))) {
                    add_edge("Generalization", owner, g, "", Default::default());
                }
            }
            "interfaceRealization" => {
                let target = reference(el, "contract").into_iter().chain(reference(el, "supplier")).next();
                let client = reference(el, "client").into_iter().next().or_else(|| all.iter().find(|p| p.children.iter().any(|c| std::ptr::eq(c, *el))).and_then(|p| xid(p)).map(String::from));
                if let (Some(t), Some(c)) = (target, client) {
                    add_edge("Realization", &c, &t, "", Default::default());
                }
            }
            "include" | "extend" => {
                let key = if el.local() == "include" { "addition" } else { "extendedCase" };
                if let (Some(t), Some(owner)) = (reference(el, key).first(), all.iter().find(|p| p.children.iter().any(|c| std::ptr::eq(c, *el))).and_then(|p| xid(p))) {
                    add_edge(if el.local() == "include" { "Include" } else { "Extend" }, owner, t, "", Default::default());
                }
            }
            _ => {}
        }
        match uml_type(el).as_str() {
            "Association" => {
                let ends: Vec<&El> = reference(el, "memberEnd").iter().filter_map(|id| by_id.get(id.as_str()).copied()).collect();
                if ends.len() != 2 {
                    continue;
                }
                let ty = |p: &El| reference(p, "type").first().cloned().unwrap_or_default();
                let (a, b) = (ends[0], ends[1]);
                let agg = |p: &El| p.attr("aggregation").unwrap_or("none").to_string();
                // The end marked composite/shared is typed by the part; the whole is the other end.
                let (elem, from, to, fl, tl) = match (agg(a).as_str(), agg(b).as_str()) {
                    ("composite", _) => ("Composition", ty(b), ty(a), multiplicity(b), multiplicity(a)),
                    (_, "composite") => ("Composition", ty(a), ty(b), multiplicity(a), multiplicity(b)),
                    ("shared", _) => ("Aggregation", ty(b), ty(a), multiplicity(b), multiplicity(a)),
                    (_, "shared") => ("Aggregation", ty(a), ty(b), multiplicity(a), multiplicity(b)),
                    _ => ("Association", ty(a), ty(b), multiplicity(a), multiplicity(b)),
                };
                add_edge(elem, &from, &to, el.attr("name").unwrap_or(""), (fl, tl));
            }
            t @ ("Dependency" | "Usage" | "Realization" | "Abstraction" | "Substitution") => {
                let elem = if t == "Realization" || t == "Substitution" { "Realization" } else if t == "Usage" { "Usage" } else { "Dependency" };
                for c in reference(el, "client") {
                    for s in reference(el, "supplier") {
                        add_edge(elem, &c, &s, el.attr("name").unwrap_or(""), Default::default());
                    }
                }
            }
            _ => {}
        }
    }
    Ok(vec![classes, cases])
}

// ----- export -------------------------------------------------------------------

struct Writer<'a> {
    s: String,
    types: HashMap<String, String>,
    classes: &'a HashMap<String, String>,
}

impl Writer<'_> {
    /// The id for a type name: a class in the model, or a primitive type made for it.
    fn type_ref(&mut self, name: &str) -> Option<String> {
        let name = name.trim().trim_end_matches(['[', ']', '*']).trim();
        if name.is_empty() {
            return None;
        }
        if let Some(id) = self.classes.get(name) {
            return Some(id.clone());
        }
        let id = format!("T_{}", name.chars().map(|c| if c.is_alphanumeric() { c } else { '_' }).collect::<String>());
        self.types.insert(id.clone(), name.to_string());
        Some(id)
    }
}

fn visibility(line: &str) -> (&'static str, &str) {
    let t = line.trim();
    match t.chars().next() {
        Some('+') => ("public", t[1..].trim()),
        Some('-') => ("private", t[1..].trim()),
        Some('#') => ("protected", t[1..].trim()),
        Some('~') => ("package", t[1..].trim()),
        _ => ("public", t),
    }
}

/// "name : Type = 1" or "Type name" → (name, type).
fn name_and_type(s: &str) -> (String, String) {
    let s = s.split('=').next().unwrap_or(s).trim();
    if let Some((n, t)) = s.split_once(':') {
        return (n.trim().to_string(), t.trim().to_string());
    }
    let w: Vec<&str> = s.split_whitespace().collect();
    if w.len() == 2 {
        return (w[1].to_string(), w[0].to_string());
    }
    (s.to_string(), String::new())
}

fn mult_values(label: &str) -> Option<(String, String)> {
    let l = label.trim();
    let ok = |v: &str| v == "*" || v.chars().all(|c| c.is_ascii_digit()) && !v.is_empty();
    if let Some((a, b)) = l.split_once("..") {
        return (ok(a) && ok(b)).then(|| (a.to_string(), b.to_string()));
    }
    if l == "*" {
        return Some(("0".into(), "*".into()));
    }
    ok(l).then(|| (l.to_string(), l.to_string()))
}

fn end_xml(w: &mut Writer, id: &str, type_id: u64, label: &str, agg: &str) {
    let mut extra = String::new();
    let mut name = String::new();
    match mult_values(label) {
        Some((lo, up)) => {
            let _ = write!(extra, "<lowerValue xmi:type=\"uml:LiteralInteger\" xmi:id=\"{id}_lo\" value=\"{lo}\"/><upperValue xmi:type=\"uml:LiteralUnlimitedNatural\" xmi:id=\"{id}_up\" value=\"{up}\"/>");
        }
        None if !label.is_empty() => name = format!(" name=\"{}\"", esc(label)),
        None => {}
    }
    let agg = if agg.is_empty() { String::new() } else { format!(" aggregation=\"{agg}\"") };
    let _ = writeln!(w.s, "        <ownedEnd xmi:type=\"uml:Property\" xmi:id=\"{id}\"{name} type=\"N{type_id}\"{agg}>{extra}</ownedEnd>");
}

pub fn export(diagrams: &[&Diagram], cat: &Catalog) -> String {
    let mut class_ids: HashMap<String, String> = HashMap::new();
    for d in diagrams {
        for n in &d.nodes {
            if cat.spec(&n.elem).shape() == Shape::Classifier {
                class_ids.entry(n.name.clone()).or_insert(format!("N{}", n.id));
            }
        }
    }
    let mut w = Writer { s: String::new(), types: HashMap::new(), classes: &class_ids };
    let mut done: HashSet<u64> = HashSet::new();
    for d in diagrams {
        let _ = writeln!(w.s, "    <packagedElement xmi:type=\"uml:Package\" xmi:id=\"D{}\" name=\"{}\">", d.id, esc(&d.name));
        let outgoing = |id: u64, rel: Rel| d.edges.iter().filter(move |e| e.from == id && Rel::of(&e.elem, cat) == rel);
        for n in &d.nodes {
            if !done.insert(n.id) {
                continue;
            }
            let spec = cat.spec(&n.elem);
            let shape = spec.shape();
            if matches!(shape, Shape::Note | Shape::Annotation | Shape::Callout | Shape::Text) {
                let _ = writeln!(w.s, "      <ownedComment xmi:type=\"uml:Comment\" xmi:id=\"N{}\" body=\"{}\"/>", n.id, esc(&n.name));
                continue;
            }
            let ty = match (shape, n.elem.as_str()) {
                (_, "InterfaceClass") => "Interface",
                (_, "Enumeration") => "Enumeration",
                (Shape::Actor | Shape::Person, _) => "Actor",
                (_, e) if e.contains("UseCase") => "UseCase",
                (Shape::Ellipse, _) if d.kind == "Use Case Diagram" => "UseCase",
                (Shape::Component, _) => "Component",
                (Shape::Package, _) => "Package",
                _ => "Class",
            };
            let name = if n.name.is_empty() { spec.label.clone() } else { n.name.clone() };
            let abs = if n.stereotype == "abstract" { " isAbstract=\"true\"" } else { "" };
            let _ = writeln!(w.s, "      <packagedElement xmi:type=\"uml:{ty}\" xmi:id=\"N{}\" name=\"{}\"{abs}>", n.id, esc(&name));
            if shape == Shape::Classifier {
                let (attrs, ops) = members(&n.body);
                for (i, a) in attrs.iter().enumerate() {
                    let (v, rest) = visibility(a);
                    if ty == "Enumeration" {
                        let _ = writeln!(w.s, "        <ownedLiteral xmi:type=\"uml:EnumerationLiteral\" xmi:id=\"N{}_a{i}\" name=\"{}\"/>", n.id, esc(rest));
                        continue;
                    }
                    let (an, at) = name_and_type(rest);
                    let tref = w.type_ref(&at).map(|t| format!(" type=\"{t}\"")).unwrap_or_default();
                    let _ = writeln!(w.s, "        <ownedAttribute xmi:type=\"uml:Property\" xmi:id=\"N{}_a{i}\" name=\"{}\" visibility=\"{v}\"{tref}/>", n.id, esc(&an));
                }
                for (i, o) in ops.iter().enumerate() {
                    let (v, rest) = visibility(o);
                    let (head, ret) = match rest.rfind(')') {
                        Some(p) => (&rest[..=p], rest[p + 1..].trim().trim_start_matches(':').trim()),
                        None => (rest, ""),
                    };
                    let (on, params) = match head.find('(') {
                        Some(p) => (head[..p].trim(), head[p + 1..].trim_end_matches(')')),
                        None => (head.trim(), ""),
                    };
                    let _ = writeln!(w.s, "        <ownedOperation xmi:type=\"uml:Operation\" xmi:id=\"N{}_o{i}\" name=\"{}\" visibility=\"{v}\">", n.id, esc(on));
                    for (j, p) in params.split(',').map(str::trim).filter(|p| !p.is_empty()).enumerate() {
                        let (pn, pt) = name_and_type(p);
                        let tref = w.type_ref(&pt).map(|t| format!(" type=\"{t}\"")).unwrap_or_default();
                        let _ = writeln!(w.s, "          <ownedParameter xmi:type=\"uml:Parameter\" xmi:id=\"N{}_o{i}_p{j}\" name=\"{}\"{tref}/>", n.id, esc(&pn));
                    }
                    if let Some(t) = w.type_ref(ret) {
                        let _ = writeln!(w.s, "          <ownedParameter xmi:type=\"uml:Parameter\" xmi:id=\"N{}_o{i}_r\" direction=\"return\" type=\"{t}\"/>", n.id);
                    }
                    w.s.push_str("        </ownedOperation>\n");
                }
            }
            for e in outgoing(n.id, Rel::Generalization) {
                let _ = writeln!(w.s, "        <generalization xmi:type=\"uml:Generalization\" xmi:id=\"E{}\" general=\"N{}\"/>", e.id, e.to);
            }
            for e in outgoing(n.id, Rel::Include) {
                let _ = writeln!(w.s, "        <include xmi:type=\"uml:Include\" xmi:id=\"E{}\" addition=\"N{}\"/>", e.id, e.to);
            }
            for e in outgoing(n.id, Rel::Extend) {
                let _ = writeln!(w.s, "        <extend xmi:type=\"uml:Extend\" xmi:id=\"E{}\" extendedCase=\"N{}\"/>", e.id, e.to);
            }
            w.s.push_str("      </packagedElement>\n");
        }
        for e in &d.edges {
            let (Some(a), Some(b)) = (d.node(e.from), d.node(e.to)) else { continue };
            let note = |id: u64| d.node(id).is_some_and(|n| matches!(cat.spec(&n.elem).shape(), Shape::Note | Shape::Annotation | Shape::Callout | Shape::Text));
            if note(a.id) || note(b.id) {
                continue;
            }
            let rel = Rel::of(&e.elem, cat);
            let name = if e.name.is_empty() { String::new() } else { format!(" name=\"{}\"", esc(&e.name)) };
            match rel {
                Rel::Generalization | Rel::Include | Rel::Extend => {}
                Rel::Association | Rel::Directed | Rel::Composition | Rel::Aggregation => {
                    let _ = writeln!(w.s, "      <packagedElement xmi:type=\"uml:Association\" xmi:id=\"E{}\"{name} memberEnd=\"E{}_a E{}_b\">", e.id, e.id, e.id);
                    let agg = match rel {
                        Rel::Composition => "composite",
                        Rel::Aggregation => "shared",
                        _ => "",
                    };
                    end_xml(&mut w, &format!("E{}_a", e.id), e.from, &e.from_label, "");
                    end_xml(&mut w, &format!("E{}_b", e.id), e.to, &e.to_label, agg);
                    w.s.push_str("      </packagedElement>\n");
                }
                Rel::Realization => {
                    let _ = writeln!(w.s, "      <packagedElement xmi:type=\"uml:Realization\" xmi:id=\"E{}\"{name} client=\"N{}\" supplier=\"N{}\"/>", e.id, e.from, e.to);
                }
                Rel::Dependency => {
                    let ty = if e.elem.contains("Usage") { "Usage" } else { "Dependency" };
                    let _ = writeln!(w.s, "      <packagedElement xmi:type=\"uml:{ty}\" xmi:id=\"E{}\"{name} client=\"N{}\" supplier=\"N{}\"/>", e.id, e.from, e.to);
                }
            }
        }
        w.s.push_str("    </packagedElement>\n");
    }
    let mut types: Vec<_> = w.types.iter().collect();
    types.sort();
    let mut prims = String::new();
    for (id, name) in types {
        let _ = writeln!(prims, "    <packagedElement xmi:type=\"uml:PrimitiveType\" xmi:id=\"{id}\" name=\"{}\"/>", esc(name));
    }
    let model = diagrams.first().map(|d| d.name.as_str()).unwrap_or("Model");
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<xmi:XMI xmi:version=\"2.5.1\" xmlns:xmi=\"http://www.omg.org/spec/XMI/20131001\" xmlns:uml=\"http://www.omg.org/spec/UML/20161101\">\n  <uml:Model xmi:type=\"uml:Model\" xmi:id=\"model\" name=\"{}\">\n{}{}  </uml:Model>\n</xmi:XMI>\n",
        esc(model),
        w.s,
        prims
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_xmi2() {
        let text = r#"<?xml version="1.0"?>
<xmi:XMI xmlns:xmi="http://www.omg.org/spec/XMI/20131001" xmlns:uml="http://www.omg.org/spec/UML/20131001">
<uml:Model xmi:id="m" name="Shop">
  <packagedElement xmi:type="uml:Class" xmi:id="c1" name="Order">
    <ownedAttribute xmi:id="a1" name="total" visibility="private" type="t1"/>
    <ownedAttribute xmi:id="a2" name="lines" association="as1" type="c2" aggregation="composite"/>
    <ownedOperation xmi:id="o1" name="pay"><ownedParameter xmi:id="p1" direction="return" type="t2"/></ownedOperation>
  </packagedElement>
  <packagedElement xmi:type="uml:Class" xmi:id="c2" name="Line"/>
  <packagedElement xmi:type="uml:Class" xmi:id="c3" name="BigOrder"><generalization xmi:id="g1" general="c1"/></packagedElement>
  <packagedElement xmi:type="uml:Association" xmi:id="as1" memberEnd="a2 e2"><ownedEnd xmi:id="e2" type="c1"/></packagedElement>
  <packagedElement xmi:type="uml:PrimitiveType" xmi:id="t1" name="Money"/>
  <packagedElement xmi:type="uml:PrimitiveType" xmi:id="t2" name="Boolean"/>
  <packagedElement xmi:type="uml:Actor" xmi:id="u1" name="Clerk"/>
  <packagedElement xmi:type="uml:UseCase" xmi:id="u2" name="Sell"><include xmi:id="i1" addition="u3"/></packagedElement>
  <packagedElement xmi:type="uml:UseCase" xmi:id="u3" name="Print"/>
</uml:Model></xmi:XMI>"#;
        let s = import(text).unwrap();
        let (classes, cases) = (&s[0], &s[1]);
        assert_eq!(classes.nodes.len(), 3);
        assert_eq!(classes.nodes[0].body, "- total : Money\n--\npay() : Boolean");
        assert!(classes.edges.iter().any(|e| e.elem == "Generalization" && e.from == "c3" && e.to == "c1"));
        assert!(classes.edges.iter().any(|e| e.elem == "Composition" && e.from == "c1" && e.to == "c2"));
        assert_eq!(cases.nodes.len(), 3);
        assert_eq!(cases.edges[0].elem, "Include");
    }
}
