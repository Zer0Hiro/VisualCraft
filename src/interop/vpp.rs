//! VPP project files (.vpp): a SQLite database whose DIAGRAM, DIAGRAM_ELEMENT and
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

/// Model elements written inside their owner's `Child=( {ID:"name":Type { ... }}, ... )` field,
/// as (type, definition). VPP saves a class's attributes and operations this way
/// as well as in rows of their own.
fn inline_children(raw: &str) -> Vec<(String, Def)> {
    let c: Vec<char> = raw.chars().collect();
    let mut out = vec![];
    let (mut depth, mut quoted, mut start) = (0i32, false, None);
    let mut i = 0;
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
                '{' => {
                    if depth == 0 {
                        start = Some(i + 1);
                    }
                    depth += 1;
                }
                '}' => {
                    depth -= 1;
                    if depth == 0 {
                        if let Some(st) = start.take() {
                            let text: String = c[st..i].iter().collect();
                            let header = text.split('{').next().unwrap_or("");
                            let ty = header.rsplit(':').next().unwrap_or("").trim().to_string();
                            out.push((ty, parse_def(&text)));
                        }
                    }
                }
                _ => {}
            }
        }
        i += 1;
    }
    out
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

/// The reference DIAGRAM_TYPE for each of our diagram types (the first one is what we write).
pub(super) const DIAGRAM_TYPES: [(&str, &str); 13] = [
    ("ClassDiagram", "Class Diagram"),
    ("UseCaseDiagram", "Use Case Diagram"),
    ("InteractionDiagram", "Sequence Diagram"),
    ("ActivityDiagram", "Activity Diagram"),
    ("StateMachineDiagram", "State Machine Diagram"),
    ("StateDiagram", "State Machine Diagram"),
    ("ComponentDiagram", "Component Diagram"),
    ("DeploymentDiagram", "Deployment Diagram"),
    ("PackageDiagram", "Package Diagram"),
    ("ObjectDiagram", "Object Diagram"),
    ("CommunicationDiagram", "Communication Diagram"),
    ("BusinessProcessDiagram", "BPMN Business Process"),
    ("ERDiagram", "Entity Relationship Diagram"),
];

fn kind_for(vp: &str) -> &'static str {
    DIAGRAM_TYPES.iter().find(|(v, _)| *v == vp).map_or("", |(_, k)| k)
}

/// The first quoted text in `v`, with its escapes undone.
fn first_quoted(v: &str) -> Option<String> {
    let start = v.find('"')? + 1;
    let mut out = String::new();
    let mut it = v[start..].chars();
    while let Some(c) = it.next() {
        match c {
            '"' => return Some(out),
            '\\' => match it.next() {
                Some('n') => out.push('\n'),
                Some(o) => out.push(o),
                None => {}
            },
            o => out.push(o),
        }
    }
    None
}

/// Named tagged values in a `taggedValues={…TaggedValueContainer…}` field, in order.
fn tagged_values(v: &str) -> Vec<(String, String)> {
    let parts: Vec<&str> = v.split(":TaggedValue {").collect();
    let mut out = vec![];
    for w in parts.windows(2) {
        // The tag's name is the quoted text right before ":TaggedValue {".
        let before = w[0].trim_end();
        let Some(end) = before.strip_suffix('"') else { continue };
        let Some(open) = end.rfind('"') else { continue };
        let name = end[open + 1..].to_string();
        // Its own fields run to the next tag; a value is a quoted value_string.
        let value = w[1].find("value_string=").and_then(|i| first_quoted(&w[1][i..])).unwrap_or_default();
        if !name.is_empty() {
            out.push((name, value.trim().to_string()));
        }
    }
    out
}

/// A colour written as `(r, g, b, a)`; for a fill, its first colour.
fn colour(v: &str) -> Option<[u8; 4]> {
    let v = v.find("@color1").map(|i| &v[i + "@color1".len()..]).unwrap_or(v);
    let nums: Vec<u8> = v.split(|c: char| !c.is_ascii_digit()).filter(|x| !x.is_empty()).take(4).filter_map(|x| x.parse().ok()).collect();
    (nums.len() == 4).then(|| [nums[0], nums[1], nums[2], nums[3]])
}

/// A `_fillColor` with its `@transparency` percentage applied to the colour's alpha.
fn fill(v: &str) -> Option<[u8; 4]> {
    let mut c = colour(v)?;
    let see_through = v.split("@transparency=").nth(1).and_then(|t| t.split(|ch: char| !ch.is_ascii_digit()).next()?.parse::<u32>().ok()).unwrap_or(0).min(100);
    c[3] = (c[3] as u32 * (100 - see_through) / 100) as u8;
    Some(c)
}

fn s(row: &HashMap<String, Value>, k: &str) -> String {
    row.get(k).and_then(Value::text).unwrap_or_default()
}

/// One class member as a body line ("- size : int", "+ total(qty : int) : Money"). The type is a
/// reference (`type`), or text (`type_string`; `returnType_string` for an operation's result).
/// `visibility` holds a letter's code: 65 'A' unspecified, 66 'B' private,
/// 67 'C' protected, 68 'D' package, 69 protected internal, 70 internal, 71 'G' public.
fn member(t: &str, name: &str, def: &Def, model_name: &dyn Fn(&str) -> String, attrs: &mut Vec<String>, ops: &mut Vec<String>) {
    let text = |k: &str| def.fields.get(k).map(|v| if v.starts_with('"') { unquote(v) } else { model_name(&ref_id(v)) }).filter(|v| !v.is_empty());
    let vis = match def.fields.get("visibility").map(|v| v.trim()) {
        Some("71") => "+ ",
        Some("66") => "- ",
        Some("67") => "# ",
        Some("68") => "~ ",
        _ => "",
    };
    match t {
        "Attribute" | "DBColumn" | "EnumerationLiteral" => {
            let ty = text("type").or_else(|| text("type_string"));
            attrs.push(match ty {
                Some(ty) => format!("{vis}{name} : {ty}"),
                None => format!("{vis}{name}"),
            });
        }
        "Operation" => {
            let params: Vec<String> = def
                .fields
                .get("Child")
                .map(|v| inline_children(v))
                .unwrap_or_default()
                .into_iter()
                .filter(|(k, _)| k == "Parameter")
                .map(|(_, p)| {
                    let n = p.name.clone().unwrap_or_default();
                    match p.fields.get("type_string").or(p.fields.get("type")).map(|v| if v.starts_with('"') { unquote(v) } else { model_name(&ref_id(v)) }).filter(|v| !v.is_empty()) {
                        Some(ty) => format!("{n} : {ty}"),
                        None => n,
                    }
                })
                .collect();
            let ret = text("returnType").or_else(|| text("returnType_string")).or_else(|| text("type"));
            ops.push(match ret {
                Some(r) => format!("{vis}{name}({}) : {r}", params.join(", ")),
                None => format!("{vis}{name}({})", params.join(", ")),
            });
        }
        _ => {}
    }
}

pub fn import(bytes: &[u8]) -> Result<Vec<Sketch>, String> {
    let db = Db::open(bytes)?;
    let diagrams = db.table("DIAGRAM").map_err(|e| format!("This doesn't look like a .vpp project: {e}"))?;
    let elements = db.table("DIAGRAM_ELEMENT")?;
    let models = db.table("MODEL_ELEMENT").unwrap_or_default();

    let model_by_id: HashMap<String, &HashMap<String, Value>> = models.iter().map(|m| (s(m, "ID"), m)).collect();
    // The diagrams a model element opens: `_subDiagrams=( "id", "id" );`.
    let sub_diagrams = |model_id: &str| -> Vec<String> {
        let Some(m) = model_by_id.get(model_id) else { return vec![] };
        let def = parse_def(&s(m, "DEFINITION"));
        def.fields.get("_subDiagrams").map(|v| v.split('"').skip(1).step_by(2).map(String::from).collect()).unwrap_or_default()
    };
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
            member(&t, &name, &def, &model_name, &mut attrs, &mut ops);
        }
        // Members saved inside the class's own definition, when they have no rows of their own.
        if attrs.is_empty() && ops.is_empty() {
            if let Some(m) = model_by_id.get(model_id) {
                let def = parse_def(&s(m, "DEFINITION"));
                for (t, child) in def.fields.get("Child").map(|v| inline_children(v)).unwrap_or_default() {
                    let name = child.name.clone().unwrap_or_default();
                    member(&t, &name, &child, &model_name, &mut attrs, &mut ops);
                }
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

    // Description, ID and the named details (a use case's level, status, preconditions...).
    let details_of = |model_id: &str| -> (String, Vec<(String, String)>) {
        let Some(m) = model_by_id.get(model_id) else { return (String::new(), vec![]) };
        let def = parse_def(&s(m, "DEFINITION"));
        let doc = def.fields.get("documentation_plain").or(def.fields.get("documentation")).map(|v| unquote(v)).unwrap_or_default();
        let mut props = vec![];
        let user_id = s(m, "USER_ID");
        if !user_id.is_empty() {
            props.push(("ID".to_string(), user_id));
        }
        if let Some(v) = def.fields.get("primaryActors") {
            let names: Vec<String> = v.split(['<', '>', ',', '(', ')']).map(str::trim).filter(|x| !x.is_empty()).map(|r| model_name(r.rsplit(':').next().unwrap_or(r))).filter(|n| !n.is_empty()).collect();
            if !names.is_empty() {
                props.push(("Primary actors".to_string(), names.join(", ")));
            }
        }
        if let Some(v) = def.fields.get("taggedValues") {
            props.extend(tagged_values(v).into_iter().filter(|(_, v)| !v.is_empty()));
        }
        (doc, props)
    };

    let mut out = vec![];
    for d in &diagrams {
        let id = s(d, "ID");
        let mut sk = Sketch::new(&s(d, "NAME"), kind_for(&s(d, "DIAGRAM_TYPE")));
        sk.key = s(d, "ID");
        if let Some(style) = parse_def(&s(d, "DEFINITION")).fields.get("connectorStyle").and_then(|v| v.trim().parse().ok()).and_then(crate::model::ConnectorStyle::from_vpp) {
            sk.connectors = style;
        }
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
        // Containers before what they hold, so boundaries and packages are drawn underneath.
        let depth = |i: usize| {
            let mut n = 0;
            let mut cur = by_id.get(&s(mine[i].0, "PARENT_ID")).copied();
            while let Some(c) = cur {
                n += 1;
                if n > 64 {
                    break;
                }
                cur = by_id.get(&s(mine[c].0, "PARENT_ID")).copied();
            }
            n
        };
        let mut order: Vec<usize> = (0..mine.len()).collect();
        order.sort_by_key(|&i| depth(i));
        let mut connectors = vec![];
        for i in order {
            let (e, def) = &mine[i];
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
            // A model element opens the first of its `_subDiagrams`.
            n.link = sub_diagrams(&model_id).into_iter().next().unwrap_or_default();
            // A lifeline stereotyped boundary, control or entity is drawn with that icon as its head.
            if s(e, "SHAPE_TYPE") == "InteractionLifeLine" {
                let icon = match n.stereotype.to_ascii_lowercase().as_str() {
                    "boundary" => Some("BoundaryInteractionLifeline"),
                    "control" => Some("ControlInteractionLifeline"),
                    "entity" => Some("EntityInteractionLifeline"),
                    _ => None,
                };
                if let Some(icon) = icon {
                    n.elem = icon.into();
                    n.stereotype.clear();
                }
            }
            // A caption saved hidden (an activation's or operand's) isn't drawn. A text box keeps
            // its words: they are its content, not a caption.
            let hidden = def.fields.get("_captionUIModel").is_some_and(|v| v.contains("@visible=F"));
            if hidden && s(e, "SHAPE_TYPE") != "TextBox" {
                n.name.clear();
            }
            // Only an explicit fill counts; `background` is written for every shape, even unfilled ones.
            // Its `@transparency` is a percentage (a combined fragment is saved at 100: see-through),
            // and the reference app never fills an operand, whatever its colour says.
            n.fill = def.fields.get("_fillColor").and_then(|v| fill(v));
            if s(e, "SHAPE_TYPE") == "InteractionOperand" {
                n.fill = Some([0, 0, 0, 0]);
            }
            (n.doc, n.props) = details_of(&model_id);
            // A note's words are saved as its documentation; show them on the note.
            if n.name.is_empty() && s(e, "SHAPE_TYPE").eq_ignore_ascii_case("NOTE") {
                n.name = std::mem::take(&mut n.doc);
            }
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
            let model_id = s(e, "MODEL_ELEMENT_ID");
            let name = def.name.clone().unwrap_or_else(|| model_name(&model_id));
            let mut shape = s(e, "SHAPE_TYPE");
            // A message is drawn by its saved type: a reply dashed, a send with an open arrow...
            if shape == "Message" {
                let action = model_by_id.get(model_id.as_str()).and_then(|m| parse_def(&s(m, "DEFINITION")).fields.get("actionType").and_then(|v| inline_children(v).into_iter().next())).map(|(t, _)| t);
                shape = super::message_tool(action.as_deref().unwrap_or("")).to_string();
            }
            let edge = sk.edge(&shape, &from, &to, &name);
            edge.route = def.fields.get("_points").map(|v| route(v)).unwrap_or_default();
            // A connector's own `connectorStyle`; 3 ("Follow Diagram") and unknown numbers follow the diagram.
            edge.style = def.fields.get("connectorStyle").and_then(|v| v.trim_matches('"').parse().ok()).and_then(crate::model::ConnectorStyle::from_vpp);
        }
        out.push(sk);
    }
    if out.is_empty() {
        return Err("This .vpp project has no diagrams".into());
    }
    Ok(out)
}

/// A connector's `_points` ("x,y;x,y;..."): the first and middle points are offsets from the start
/// shape's top-left corner, the last from the end shape's (worked out from saved
/// projects). Fewer than two points mean no saved route.
fn route(v: &str) -> Vec<[f32; 2]> {
    let pts: Vec<[f32; 2]> = v
        .trim_matches('"')
        .split(';')
        .filter_map(|p| {
            let (x, y) = p.split_once(',')?;
            Some([x.trim().parse().ok()?, y.trim().parse().ok()?])
        })
        .collect();
    if pts.len() < 2 { vec![] } else { pts }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_routes_and_inline_members() {
        assert_eq!(route("\"233,164;233,720;1068,720;436,0;\""), vec![[233.0, 164.0], [233.0, 720.0], [1068.0, 720.0], [436.0, 0.0]]);
        assert!(route("\"5,5;\"").is_empty());
        // A fill's transparency is a percentage taken off its alpha.
        assert_eq!(fill("(@transparency=100;, @color1=(122, 207, 245, 0);)").unwrap()[3], 0);
        assert_eq!(fill("(@transparency=0;, @color1=(122, 207, 245, 255);)").unwrap(), [122, 207, 245, 255]);
        assert_eq!(fill("(@transparency=50;, @color1=(10, 20, 30, 200);)").unwrap()[3], 100);
        // Per-connector styles: 0 Rectilinear overrides the diagram, 3 follows it.
        assert_eq!(crate::model::ConnectorStyle::from_vpp(0), Some(crate::model::ConnectorStyle::Rectilinear));
        assert_eq!(crate::model::ConnectorStyle::from_vpp(3), None);
        let kids = inline_children("(\n{a1:\"RED\":EnumerationLiteral {\n\tx=1;\n}}, \n{b2:\"size\":Attribute {\n\ttype=\"int\";\n\tnote=\"{not a child}\";\n}}\n)");
        let got: Vec<(String, String)> = kids.iter().map(|(t, d)| (t.clone(), d.name.clone().unwrap_or_default())).collect();
        assert_eq!(got, vec![("EnumerationLiteral".into(), "RED".into()), ("Attribute".into(), "size".into())]);
        assert_eq!(unquote(&kids[1].1.fields["type"]), "int");
    }

    #[test]
    fn reads_definitions() {
        let d = parse_def("tEUB:\"Entity\":Class {\n\tforeground=(\n\t\t0, \n\t\t255\n\t);\n\ty=75;\r\n\tx=382;\n\tname=\"a;b\";\n\t_fromShape=<16YB:tEUB0>;\n}");
        assert_eq!(d.name.as_deref(), Some("Entity"));
        assert_eq!(num(&d, "x"), 382.0);
        assert_eq!(num(&d, "y"), 75.0);
        assert_eq!(unquote(&d.fields["name"]), "a;b");
        assert_eq!(ref_id(&d.fields["_fromShape"]), "tEUB0");
        assert_eq!(parse_def("x:NULL:ControlFlow {\n}").name, None);
        let tv = "{a:\"\":TaggedValueContainer {\n Child=(\n {b:\"Level\":TaggedValue {\n value_string=\"High\";\n type=2;\n }}, \n {c:\"Author\":TaggedValue {\n pmAuthor=\"x\";\n value_string=\"\";\n }})}}";
        assert_eq!(tagged_values(tv), vec![("Level".to_string(), "High".to_string()), ("Author".to_string(), String::new())]);
        assert_eq!(colour("(\n@gradientStyle=1;, @color1=(\n 1, \n 2, 3, 4));"), Some([1, 2, 3, 4]));
    }

    /// A sample project named by VPP_SAMPLE, when one is given.
    #[test]
    fn reads_installed_sample_project() {
        let Some(path) = std::env::var_os("VPP_SAMPLE") else { return };
        let Ok(bytes) = std::fs::read(path) else { return };
        let sketches = import(&bytes).unwrap();
        assert_eq!(sketches.len(), 18);
        let class = sketches.iter().find(|s| s.kind == "Class Diagram").unwrap();
        assert_eq!(class.nodes.len(), 3);
        assert!(class.nodes.iter().any(|n| n.name == "Controller" && n.rect == Some([94.0, 75.0, 80.0, 40.0])));
        // Its class shapes are saved at the creation size VisualCraft uses.
        let size = crate::catalog::Catalog::load().spec("Class").size;
        assert!(class.nodes.iter().all(|n| n.rect.is_some_and(|r| r[2] == size.x && r[3] == size.y)));
        // A use case keeps its ID and who its primary actor is.
        let uc = sketches.iter().flat_map(|s| &s.nodes).find(|n| n.elem == "UseCase").unwrap();
        assert!(uc.props.iter().any(|(k, v)| k == "ID" && v.starts_with("UC")));
        assert!(uc.props.iter().any(|(k, _)| k == "Primary actors"));
        assert_eq!(uc.fill, Some([122, 207, 245, 255]));
        let activity = sketches.iter().find(|s| s.kind == "Activity Diagram").unwrap();
        assert!(!activity.edges.is_empty());
    }
}

#[cfg(test)]
mod debug_dump {
    /// Prints a sequence diagram's lifelines from a real .vpp named by VPP_DEBUG (run by hand).
    #[test]
    #[ignore]
    fn dump() {
        let Ok(path) = std::env::var("VPP_DEBUG") else { return };
        let sk = super::import(&std::fs::read(path).unwrap()).unwrap();
        let mut kinds: std::collections::BTreeMap<String, usize> = Default::default();
        for e in sk.iter().flat_map(|s| &s.edges).filter(|e| e.elem.contains("Message")) {
            *kinds.entry(e.elem.clone()).or_default() += 1;
        }
        println!("messages: {kinds:?}");
        for s in sk.iter().filter(|s| s.name.starts_with("Sequence Diagram 1")) {
            for n in &s.nodes {
                if n.elem.contains("Life") || n.elem.contains("Actor") || n.elem.contains("Fragment") {
                    println!("{} {:?} {:?}", n.elem, n.name, n.rect);
                }
            }
        }
    }
}
