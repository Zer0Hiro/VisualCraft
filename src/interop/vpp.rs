//! Visual Paradigm project files (.vpp): a SQLite database whose DIAGRAM, DIAGRAM_ELEMENT and
//! MODEL_ELEMENT rows hold a readable text definition (`ID:"name":Type { key=value; … }`).
//! Shape types in those rows use the same names as VisualCraft's catalog.

use super::sqlite::{Db, Value};
use super::{body_from, Sketch};
use std::collections::HashMap;

/// A parsed definition: its name from the header and its top-level fields (raw text).
struct Def {
    name: Option<String>,
    fields: HashMap<String, String>,
}

fn parse_def(text: &str) -> Def {
    let c: Vec<char> = text.chars().collect();
    let mut i = 0;
    // Header: ID:"name":Type {   or   ID:NULL:Type {
    while i < c.len() && c[i] != ':' && c[i] != '{' {
        i += 1;
    }
    let mut name = None;
    if i < c.len() && c[i] == ':' {
        i += 1;
        if c.get(i) == Some(&'"') {
            let mut s = String::new();
            i += 1;
            while i < c.len() && c[i] != '"' {
                if c[i] == '\\' && i + 1 < c.len() {
                    i += 1;
                }
                s.push(c[i]);
                i += 1;
            }
            name = Some(s);
        }
    }
    while i < c.len() && c[i] != '{' {
        i += 1;
    }
    i += 1;
    let mut fields = HashMap::new();
    loop {
        while i < c.len() && (c[i].is_whitespace() || c[i] == ';') {
            i += 1;
        }
        if i >= c.len() || c[i] == '}' {
            break;
        }
        let ks = i;
        while i < c.len() && c[i] != '=' && c[i] != '}' {
            i += 1;
        }
        if i >= c.len() || c[i] == '}' {
            break;
        }
        let key: String = c[ks..i].iter().collect::<String>().trim().to_string();
        i += 1;
        let vs = i;
        let mut depth = 0i32;
        let mut quoted = false;
        while i < c.len() {
            let ch = c[i];
            if quoted {
                if ch == '\\' {
                    i += 1;
                } else if ch == '"' {
                    quoted = false;
                }
            } else {
                match ch {
                    '"' => quoted = true,
                    '(' | '{' | '<' => depth += 1,
                    ')' | '}' | '>' => {
                        if depth == 0 {
                            break;
                        }
                        depth -= 1;
                    }
                    ';' if depth == 0 => break,
                    _ => {}
                }
            }
            i += 1;
        }
        let value: String = c[vs..i.min(c.len())].iter().collect::<String>().trim().to_string();
        fields.insert(key, value);
        if i < c.len() && c[i] == ';' {
            i += 1;
        }
    }
    Def { name, fields }
}

fn num(d: &Def, k: &str) -> f32 {
    d.fields.get(k).and_then(|v| v.trim().parse().ok()).unwrap_or(0.0)
}

/// The last id in a reference such as `<diagramId:shapeId>`.
fn ref_id(v: &str) -> String {
    v.trim().trim_start_matches('<').trim_end_matches('>').rsplit(':').next().unwrap_or("").to_string()
}

fn unquote(v: &str) -> String {
    let v = v.trim();
    if v.len() >= 2 && v.starts_with('"') && v.ends_with('"') {
        v[1..v.len() - 1].replace("\\\"", "\"").replace("\\n", "\n")
    } else {
        String::new()
    }
}

fn kind_for(vp: &str) -> &'static str {
    match vp {
        "ClassDiagram" => "Class Diagram",
        "UseCaseDiagram" => "Use Case Diagram",
        "InteractionDiagram" => "Sequence Diagram",
        "ActivityDiagram" => "Activity Diagram",
        "StateDiagram" | "StateMachineDiagram" => "State Machine Diagram",
        "ComponentDiagram" => "Component Diagram",
        "DeploymentDiagram" => "Deployment Diagram",
        "PackageDiagram" => "Package Diagram",
        "ObjectDiagram" => "Object Diagram",
        "CommunicationDiagram" => "Communication Diagram",
        "BusinessProcessDiagram" => "BPMN Business Process",
        "ERDiagram" => "Entity Relationship Diagram",
        _ => "",
    }
}

fn s(row: &HashMap<String, Value>, k: &str) -> String {
    row.get(k).and_then(Value::text).unwrap_or_default()
}

pub fn import(bytes: &[u8]) -> Result<Vec<Sketch>, String> {
    let db = Db::open(bytes)?;
    let diagrams = db.table("DIAGRAM").map_err(|e| format!("This doesn't look like a Visual Paradigm project: {e}"))?;
    let elements = db.table("DIAGRAM_ELEMENT")?;
    let models = db.table("MODEL_ELEMENT").unwrap_or_default();

    let model_by_id: HashMap<String, &HashMap<String, Value>> = models.iter().map(|m| (s(m, "ID"), m)).collect();
    let mut model_children: HashMap<String, Vec<&HashMap<String, Value>>> = HashMap::new();
    for m in &models {
        model_children.entry(s(m, "PARENT_ID")).or_default().push(m);
    }
    let model_name = |id: &str| model_by_id.get(id).map(|m| s(m, "NAME")).unwrap_or_default();

    // Members of a class-like model element, as body text.
    let body_of = |model_id: &str| -> String {
        let mut attrs = vec![];
        let mut ops = vec![];
        for m in model_children.get(model_id).into_iter().flatten() {
            let t = s(m, "MODEL_TYPE");
            let name = s(m, "NAME");
            let def = parse_def(&s(m, "DEFINITION"));
            let ty = def.fields.get("type").map(|v| if v.starts_with('"') { unquote(v) } else { model_name(&ref_id(v)) }).unwrap_or_default();
            let typed = if ty.is_empty() { name.clone() } else { format!("{name} : {ty}") };
            match t.as_str() {
                "Attribute" | "DBColumn" | "EnumerationLiteral" => attrs.push(typed),
                "Operation" => ops.push(if ty.is_empty() { format!("{name}()") } else { format!("{name}() : {ty}") }),
                _ => {}
            }
        }
        body_from(&attrs, &ops)
    };
    let stereotypes_of = |model_id: &str| -> String {
        let Some(m) = model_by_id.get(model_id) else { return String::new() };
        let def = parse_def(&s(m, "DEFINITION"));
        def.fields
            .get("stereotypes")
            .map(|v| v.split(['<', '>', ',', '(', ')']).map(str::trim).filter(|x| !x.is_empty()).map(|id| model_name(id.rsplit(':').next().unwrap_or(id))).filter(|n| !n.is_empty()).collect::<Vec<_>>().join(", "))
            .unwrap_or_default()
    };

    let mut out = vec![];
    for d in &diagrams {
        let id = s(d, "ID");
        let mut sk = Sketch::new(&s(d, "NAME"), kind_for(&s(d, "DIAGRAM_TYPE")));
        let mine: Vec<(&HashMap<String, Value>, Def)> = elements.iter().filter(|e| s(e, "DIAGRAM_ID") == id).map(|e| (e, parse_def(&s(e, "DEFINITION")))).collect();
        let by_id: HashMap<String, usize> = mine.iter().enumerate().map(|(i, (e, _))| (s(e, "ID"), i)).collect();
        // Absolute position: shapes inside containers are stored relative to them.
        let abs = |i: usize| -> (f32, f32) {
            let (mut x, mut y) = (0.0, 0.0);
            let mut cur = Some(i);
            let mut guard = 0;
            while let Some(c) = cur {
                let (e, def) = &mine[c];
                x += num(def, "x");
                y += num(def, "y");
                cur = by_id.get(&s(e, "PARENT_ID")).copied();
                guard += 1;
                if guard > 64 {
                    break;
                }
            }
            (x, y)
        };
        let mut connectors = vec![];
        for (i, (e, def)) in mine.iter().enumerate() {
            if def.fields.contains_key("_fromShape") && def.fields.contains_key("_toShape") {
                connectors.push(i);
                continue;
            }
            let model_id = s(e, "MODEL_ELEMENT_ID");
            let name = def.name.clone().filter(|n| !n.is_empty()).unwrap_or_else(|| model_name(&model_id));
            let (x, y) = abs(i);
            let n = sk.node(&s(e, "ID"), &s(e, "SHAPE_TYPE"));
            n.name = name;
            n.rect = Some([x, y, num(def, "width").max(10.0), num(def, "height").max(10.0)]);
            n.body = body_of(&model_id);
            n.stereotype = stereotypes_of(&model_id);
        }
        // Messages and other connectors keep their top-to-bottom order.
        connectors.sort_by(|a, b| num(&mine[*a].1, "y").total_cmp(&num(&mine[*b].1, "y")));
        for i in connectors {
            let (e, def) = &mine[i];
            let from = ref_id(&def.fields["_fromShape"]);
            let to = ref_id(&def.fields["_toShape"]);
            if !sk.has(&from) || !sk.has(&to) {
                continue;
            }
            let name = def.name.clone().unwrap_or_else(|| model_name(&s(e, "MODEL_ELEMENT_ID")));
            sk.edge(&s(e, "SHAPE_TYPE"), &from, &to, &name);
        }
        out.push(sk);
    }
    if out.is_empty() {
        return Err("This Visual Paradigm project has no diagrams".into());
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_definitions() {
        let d = parse_def("tEUB:\"Entity\":Class {\n\tforeground=(\n\t\t0, \n\t\t255\n\t);\n\ty=75;\r\n\tx=382;\n\tname=\"a;b\";\n\t_fromShape=<16YB:tEUB0>;\n}");
        assert_eq!(d.name.as_deref(), Some("Entity"));
        assert_eq!(num(&d, "x"), 382.0);
        assert_eq!(num(&d, "y"), 75.0);
        assert_eq!(unquote(&d.fields["name"]), "a;b");
        assert_eq!(ref_id(&d.fields["_fromShape"]), "tEUB0");
        assert_eq!(parse_def("x:NULL:ControlFlow {\n}").name, None);
    }

    /// The sample project that ships with the original, when it's installed here.
    #[test]
    fn reads_installed_sample_project() {
        let path = std::path::Path::new("/usr/share/visual-paradigm/Application/resources/BaggageSchemas.vpp");
        let Ok(bytes) = std::fs::read(path) else { return };
        let sketches = import(&bytes).unwrap();
        assert_eq!(sketches.len(), 18);
        let class = sketches.iter().find(|s| s.kind == "Class Diagram").unwrap();
        assert_eq!(class.nodes.len(), 3);
        assert!(class.nodes.iter().any(|n| n.name == "Controller" && n.rect == Some([94.0, 75.0, 80.0, 40.0])));
        // The original saved its class shapes at the creation size VisualCraft uses.
        let size = crate::catalog::Catalog::load().spec("Class").size;
        assert!(class.nodes.iter().all(|n| n.rect.is_some_and(|r| r[2] == size.x && r[3] == size.y)));
        let activity = sketches.iter().find(|s| s.kind == "Activity Diagram").unwrap();
        assert!(!activity.edges.is_empty());
    }
}
