//! Writing a VPP project (.vpp).
//!
//! A .vpp is an SQLite database. The tables and their columns are the reference own (read from a
//! project it saved). Each diagram is a DIAGRAM row. Each shape is a DIAGRAM_ELEMENT row, and the
//! thing it shows is a MODEL_ELEMENT row. Rows hold a DEFINITION in the reference text format:
//! `ID:"name":Type { key=value; ... }`, with `<id>` references, `(a, b)` lists and inline
//! `{...}` children. Only what VisualCraft knows is written; the reference app fills in its defaults
//! for the rest when it opens the file.

use std::collections::HashMap;
use std::fmt::Write as _;
use std::path::Path;

use crate::catalog::Catalog;
use crate::model::{ConnectorStyle, Node, Project};

/// The reference database and project versions, as in a project it saved (PROJECT_INFO).
const DB_VERSION: &str = "20121026";
const PROJECT_VERSION: &str = "20260622";
const PROJECT_PATCH_NO: i64 = 90;
const PROJECT_BUILD: &str = "20261101";

/// The reference schema, verbatim.
const SCHEMA: &str = "
CREATE TABLE PROJECT_INFO (ID char(16) NOT NULL, NAME varchar(255) NOT NULL, DB_VERSION char(8) NOT NULL, PROJECT_VERSION char(8) NOT NULL, PROJECT_PATCH_NO integer(10) NOT NULL, PROJECT_BUILD varchar(12) NOT NULL, TEAMWORK boolean NOT NULL, DEFINITION blob NOT NULL, ROOT_MODEL_ELEMENTS_DEFINITION text, DIAGRAMS_DEFINITION text);
CREATE TABLE MODEL_ELEMENT (ID char(16) NOT NULL, USER_ID varchar(64), USER_ID_PARENT char(16), MODEL_TYPE varchar(64) NOT NULL, PARENT_ID char(16), NAME text, DEFINITION blob NOT NULL, MIRROR_SOURCE text, AUTHOR varchar(256), CREATE_AT integer(10), LAST_MOD_AT integer(10), PRIMARY KEY (ID), FOREIGN KEY(PARENT_ID) REFERENCES MODEL_ELEMENT(ID));
CREATE TABLE DIAGRAM (ID char(16) NOT NULL, DIAGRAM_TYPE varchar(64) NOT NULL, PARENT_MODEL_ID char(16), NAME text NOT NULL, DEFINITION blob NOT NULL, PRIMARY KEY (ID), FOREIGN KEY(PARENT_MODEL_ID) REFERENCES MODEL_ELEMENT(ID));
CREATE TABLE DIAGRAM_ELEMENT (ID char(16) NOT NULL, SHAPE_TYPE varchar(64) NOT NULL, DIAGRAM_ID char(16) NOT NULL, MODEL_ELEMENT_ID char(16), COMPOSITE_MODEL_ELEMENT_ADDRESS text, REF_MODEL_ELEMENT_ADDRESS text, PARENT_ID char(16), DEFINITION blob NOT NULL, PRIMARY KEY (ID), FOREIGN KEY(DIAGRAM_ID) REFERENCES DIAGRAM(ID), FOREIGN KEY(MODEL_ELEMENT_ID) REFERENCES MODEL_ELEMENT(ID), FOREIGN KEY(PARENT_ID) REFERENCES DIAGRAM_ELEMENT(ID));
CREATE TABLE PROJECT_FILE (PATH text NOT NULL, CONTENT blob, STATUS char(1), PRIMARY KEY (PATH));
CREATE TABLE TW_HISTORY (HISTORY_ID INTEGER NOT NULL PRIMARY KEY AUTOINCREMENT, KIND char(1) NOT NULL, ACTION char(1) NOT NULL, ID char(16) NOT NULL, NEW_PARENT_ID char(16));
CREATE TABLE USER_ID_FORMAT (ID char(16) NOT NULL, MODEL_TYPE varchar(64) NOT NULL, PREFIX varchar(64) NOT NULL, SUFFIX varchar(64) NOT NULL, DIGITS INTEGER NOT NULL, GUID boolean NOT NULL, LAST_NUMERIC_VALUE INTEGER NOT NULL, STATUS char(1) NOT NULL, PRIMARY KEY (ID));
CREATE INDEX MODEL_ELEMENT_MODEL_TYPE ON MODEL_ELEMENT (MODEL_TYPE);
CREATE INDEX MODEL_ELEMENT_PARENT_ID ON MODEL_ELEMENT (PARENT_ID);
CREATE INDEX DIAGRAM_DIAGRAM_TYPE ON DIAGRAM (DIAGRAM_TYPE);
CREATE INDEX DIAGRAM_PARENT_MODEL_ID ON DIAGRAM (PARENT_MODEL_ID);
CREATE INDEX DIAGRAM_ELEMENT_DIAGRAM_ID ON DIAGRAM_ELEMENT (DIAGRAM_ID);
CREATE INDEX DIAGRAM_ELEMENT_PARENT_ID ON DIAGRAM_ELEMENT (PARENT_ID);
CREATE INDEX USER_ID_FORMAT_MODEL_TYPE ON USER_ID_FORMAT (MODEL_TYPE);
";

/// Save `p` as a .vpp at `path`. It's written beside it first and moved into place, so a failed
/// write never leaves a broken file where the old one was.
pub fn write(p: &Project, cat: &Catalog, path: &Path) -> Result<(), String> {
    let part = path.with_extension("vpp.part");
    let _ = std::fs::remove_file(&part);
    let result = write_db(p, cat, &part).and_then(|()| std::fs::rename(&part, path).map_err(|e| e.to_string()));
    if result.is_err() {
        let _ = std::fs::remove_file(&part);
    }
    result
}

fn write_db(p: &Project, cat: &Catalog, path: &Path) -> Result<(), String> {
    let rows = build(p, cat);
    let mut db = rusqlite::Connection::open(path).map_err(|e| e.to_string())?;
    let tx = db.transaction().map_err(|e| e.to_string())?;
    let err = |e: rusqlite::Error| e.to_string();
    tx.execute_batch(SCHEMA).map_err(err)?;
    tx.execute(
        "INSERT INTO PROJECT_INFO VALUES (?1, ?2, ?3, ?4, ?5, ?6, 0, ?7, ?8, ?9)",
        rusqlite::params![rows.project_id, p.name, DB_VERSION, PROJECT_VERSION, PROJECT_PATCH_NO, PROJECT_BUILD, rows.project_def.as_bytes(), rows.roots_def, rows.diagrams_def],
    )
    .map_err(err)?;
    for m in &rows.models {
        tx.execute(
            "INSERT INTO MODEL_ELEMENT (ID, MODEL_TYPE, NAME, DEFINITION, AUTHOR, CREATE_AT, LAST_MOD_AT) VALUES (?1, ?2, ?3, ?4, 'VisualCraft', ?5, ?5)",
            rusqlite::params![m.id, m.ty, m.name, m.def.as_bytes(), rows.now / 1000],
        )
        .map_err(err)?;
    }
    for d in &rows.diagrams {
        tx.execute("INSERT INTO DIAGRAM (ID, DIAGRAM_TYPE, PARENT_MODEL_ID, NAME, DEFINITION) VALUES (?1, ?2, ?3, ?4, ?5)", rusqlite::params![d.id, d.ty, rows.diagram_parents.get(&d.id), d.name, d.def.as_bytes()]).map_err(err)?;
    }
    for e in &rows.shapes {
        tx.execute(
            "INSERT INTO DIAGRAM_ELEMENT (ID, SHAPE_TYPE, DIAGRAM_ID, MODEL_ELEMENT_ID, PARENT_ID, DEFINITION) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            rusqlite::params![e.id, e.ty, e.diagram, e.model, e.parent, e.def.as_bytes()],
        )
        .map_err(err)?;
    }
    tx.commit().map_err(err)
}

struct Row {
    id: String,
    ty: String,
    name: String,
    def: String,
}

struct ShapeRow {
    id: String,
    ty: String,
    diagram: String,
    model: Option<String>,
    parent: Option<String>,
    def: String,
}

struct Rows {
    now: i64,
    project_id: String,
    project_def: String,
    roots_def: String,
    diagrams_def: String,
    models: Vec<Row>,
    diagrams: Vec<Row>,
    /// A diagram's PARENT_MODEL_ID: the model of the shape that opens it.
    diagram_parents: HashMap<String, String>,
    shapes: Vec<ShapeRow>,
}

/// The reference ids: 16 characters from letters, digits, `.` and `_`.
struct Ids(u64);

impl Ids {
    fn next(&mut self) -> String {
        const ABC: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789._";
        // xorshift64*: different every save, never repeating within one.
        let mut x = self.0;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.0 = x;
        let mut v = x.wrapping_mul(0x2545_F491_4F6C_DD1D);
        let mut w = v ^ 0x9E37_79B9_7F4A_7C15;
        (0..16)
            .map(|i| {
                let src = if i < 8 { &mut v } else { &mut w };
                let c = ABC[(*src & 63) as usize] as char;
                *src = src.rotate_right(6);
                c
            })
            .collect()
    }
}

/// Text in the reference quotes.
fn quote(s: &str) -> String {
    let mut out = String::from("\"");
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => {}
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// `ID:"name":Type {` (or `ID:NULL:Type {` with no name), the fields, and `}`.
fn def(id: &str, name: &str, ty: &str, fields: &[(&str, String)]) -> String {
    let mut s = format!("{id}:{}:{ty} {{\n", if name.is_empty() { "NULL".into() } else { quote(name) });
    for (k, v) in fields {
        let _ = writeln!(s, "\t{k}={v};");
    }
    s.push('}');
    s
}

fn list(items: &[String]) -> String {
    if items.is_empty() {
        "NULL".into()
    } else {
        format!("(\n{}\n)", items.join(", \n"))
    }
}

fn rgba(c: [u8; 4]) -> String {
    format!("(\n{}, \n{}, \n{}, \n{}\n)", c[0], c[1], c[2], c[3])
}

/// Our element ids are the reference palette tools; a few tools make a shape of another type.
fn vp_shape(elem: &str) -> &str {
    match elem {
        "AltCombinedFragment" | "LoopCombinedFragment" => "CombinedFragment",
        "Aggregation" | "Composition" => "Association",
        "InterfaceClass" => "Class",
        "BoundaryInteractionLifeline" | "ControlInteractionLifeline" | "EntityInteractionLifeline" => "InteractionLifeLine",
        e if e.ends_with("Message") && !e.contains("Communication") && e != "LostMessage" => "Message",
        e => e,
    }
}

/// Shapes the reference app saves without a model element of their own.
fn has_model(shape: &str) -> bool {
    !matches!(shape, "Activation" | "TextBox" | "ActivitySwimlane2Compartment")
}

/// The model element a shape shows: Activity partition headers show a partition; everything
/// else a model element of its own type.
fn model_type(shape: &str) -> &str {
    match shape {
        "ActivityPartitionHeader" => "ActivityPartition",
        s => s,
    }
}

/// A member line's visibility marker as the reference code (see `vpp::member`).
fn visibility(line: &str) -> (Option<u8>, &str) {
    let t = line.trim();
    let code = match t.chars().next() {
        Some('+') => Some(71),
        Some('-') => Some(66),
        Some('#') => Some(67),
        Some('~') => Some(68),
        _ => None,
    };
    (code, if code.is_some() { t[1..].trim_start() } else { t })
}

/// Name and type of "name : type".
fn split_typed(s: &str) -> (String, String) {
    match s.split_once(':') {
        Some((n, t)) => (n.trim().to_string(), t.trim().to_string()),
        None => (s.trim().to_string(), String::new()),
    }
}

/// A class's members as the reference inline children.
fn members(body: &str, ids: &mut Ids) -> Vec<String> {
    let (attrs, ops) = super::members(body);
    let mut out = vec![];
    for a in attrs {
        let (vis, rest) = visibility(&a);
        let (name, ty) = split_typed(rest);
        let mut f = vec![("_modelEditable", "T".to_string())];
        if let Some(v) = vis {
            f.push(("visibility", v.to_string()));
        }
        if !ty.is_empty() {
            f.push(("type_string", quote(&ty)));
        }
        out.push(format!("{{{}}}", def(&ids.next(), &name, "Attribute", &f)));
    }
    for o in ops {
        let (vis, rest) = visibility(&o);
        let (name, after) = rest.split_once('(').unwrap_or((rest, ")"));
        let (params, ret) = after.rsplit_once(')').unwrap_or((after, ""));
        let ret = ret.trim().trim_start_matches(':').trim();
        let mut f = vec![("_modelEditable", "T".to_string())];
        if let Some(v) = vis {
            f.push(("visibility", v.to_string()));
        }
        if !ret.is_empty() {
            f.push(("returnType_string", quote(ret)));
        }
        let ps: Vec<String> = params
            .split(',')
            .map(str::trim)
            .filter(|p| !p.is_empty())
            .map(|p| {
                let (n, t) = split_typed(p);
                let mut pf = vec![("_modelEditable", "T".to_string())];
                if !t.is_empty() {
                    pf.push(("type_string", quote(&t)));
                }
                format!("{{{}}}", def(&ids.next(), &n, "Parameter", &pf))
            })
            .collect();
        if !ps.is_empty() {
            f.push(("Child", list(&ps)));
        }
        out.push(format!("{{{}}}", def(&ids.next(), name.trim(), "Operation", &f)));
    }
    out
}

fn view(ids: &mut Ids, diagram: &str, shape: &str) -> String {
    list(&[format!("{{{}}}", def(&ids.next(), "View", "ModelView", &[("container", format!("<{diagram}>")), ("view", quote(shape))]))])
}

fn build(p: &Project, cat: &Catalog) -> Rows {
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64);
    let mut ids = Ids(now as u64 | 1);
    let project_id = ids.next();
    let mut models: Vec<Row> = vec![];
    let mut diagrams = vec![];
    let mut shapes = vec![];
    // Every diagram's id up front, so a shape can name a diagram written after it.
    let dids: HashMap<u64, String> = p.diagrams.iter().map(|d| (d.id, ids.next())).collect();
    let mut diagram_parents: HashMap<String, String> = HashMap::new();
    for d in &p.diagrams {
        let did = dids[&d.id].clone();
        // Our node ids → (shape id, model id).
        let mut placed: HashMap<u64, (String, Option<String>)> = HashMap::new();
        let mut children = vec![];
        // Containers first: the reference app draws shapes in this order, so a system boundary or
        // partition listed later would cover what's inside it.
        let is_container = |n: &Node| crate::shapes::is_container(cat.spec(&n.elem).shape());
        let area = |n: &Node| n.rect[2] * n.rect[3];
        let mut order: Vec<&Node> = d.nodes.iter().collect();
        order.sort_by(|a, b| is_container(b).cmp(&is_container(a)).then(area(b).total_cmp(&area(a))));
        let sids: HashMap<u64, String> = order.iter().map(|n| (n.id, ids.next())).collect();
        // A shape inside a container (a use case in its system, an action in its partition) is
        // saved as the container's child, placed from its top-left: the reference app draws it above
        // the container only then.
        let parent = |n: &Node| -> Option<&Node> {
            let inside = |c: &Node| {
                let (r, o) = (n.rect, c.rect);
                c.id != n.id && is_container(c) && area(c) > area(n) && r[0] >= o[0] - 1.0 && r[1] >= o[1] - 1.0 && r[0] + r[2] <= o[0] + o[2] + 1.0 && r[1] + r[3] <= o[1] + o[3] + 1.0
            };
            d.nodes.iter().filter(|c| inside(c)).min_by(|a, b| area(a).total_cmp(&area(b)))
        };
        let parents: HashMap<u64, &Node> = d.nodes.iter().filter_map(|n| parent(n).map(|p| (n.id, p))).collect();
        for n in order {
            let sid = sids[&n.id].clone();
            let shape = vp_shape(&n.elem);
            let mid = has_model(shape).then(|| ids.next());
            let sub = n.link.and_then(|l| dids.get(&l)).filter(|t| **t != did);
            if let Some(mid) = &mid {
                models.push(node_model(n, shape, mid, &did, &sid, sub.map(String::as_str), &mut ids));
                if let Some(t) = sub {
                    diagram_parents.entry(t.clone()).or_insert_with(|| mid.clone());
                }
            }
            let up = parents.get(&n.id).map(|p| (sids[&p.id].clone(), p.rect));
            let kids: Vec<String> = d.nodes.iter().filter(|k| parents.get(&k.id).is_some_and(|p| p.id == n.id)).map(|k| format!("<{did}:{}>", sids[&k.id])).collect();
            let def = node_shape(n, shape, &sid, &did, mid.as_deref(), up.as_ref().map(|(s, r)| (s.as_str(), *r)), &kids);
            shapes.push(ShapeRow { id: sid.clone(), ty: shape.into(), diagram: did.clone(), model: mid.clone(), parent: up.map(|(s, _)| s), def });
            children.push(format!("<{did}:{sid}>"));
            placed.insert(n.id, (sid, mid));
        }
        for e in &d.edges {
            let (Some((fs, fm)), Some((ts, tm))) = (placed.get(&e.from), placed.get(&e.to)) else { continue };
            let (Some(a), Some(b)) = (d.node(e.from), d.node(e.to)) else { continue };
            let sid = ids.next();
            let mid = ids.next();
            let shape = vp_shape(&e.elem);
            // Saved points: the first and middle ones from the from-shape's top-left, the last
            // from the to-shape's (as `vpp::import` reads them).
            let path = crate::render::edge_path(d, e, cat).unwrap_or_default();
            let n = path.len();
            let pts: String = path.iter().enumerate().map(|(i, q)| {
                let o = if i + 1 == n { b.rect } else { a.rect };
                format!("{},{};", (q.x - o[0]).round(), (q.y - o[1]).round())
            }).collect();
            let mut f = vec![
                ("_fromShape", format!("<{did}:{fs}>")),
                ("_toShape", format!("<{did}:{ts}>")),
                ("metaModelElement", format!("<{mid}>")),
            ];
            if !pts.is_empty() {
                f.push(("_points", quote(&pts)));
            }
            if let Some(st) = e.style {
                f.push(("connectorStyle", style_code(st).to_string()));
            }
            if !e.name.is_empty() {
                let tw = text_w(&e.name) as i64;
                f.push(("_captionUIModel", caption(-tw / 2, -16, tw, 15, 1, true)));
            }
            shapes.push(ShapeRow { id: sid.clone(), ty: shape.into(), diagram: did.clone(), model: Some(mid.clone()), parent: None, def: def(&sid, &e.name, shape, &f) });
            children.push(format!("<{did}:{sid}>"));
            let end = |m: &Option<String>| m.as_ref().map(|m| format!("<{m}>")).unwrap_or_else(|| "NULL".into());
            let mut mf = vec![("_modelEditable", "T".to_string()), ("_modelViews", view(&mut ids, &did, &sid)), ("_masterViewId", quote(&sid))];
            match shape {
                "Association" => {
                    for (k, m, dir, label) in [("from", fm, 0, &e.from_label), ("to", tm, 1, &e.to_label)] {
                        let mut ef = vec![("_modelEditable", "T".to_string()), ("Direction", dir.to_string()), ("type", end(m)), ("EndModelElement", end(m))];
                        if !label.is_empty() {
                            ef.push(("multiplicity", quote(label)));
                        }
                        if k == "from" {
                            // The reference app draws 65 'A' as none, 66 'B' as shared (hollow diamond) and 67 'C'
                            // as composite (filled), checked by opening a written file in it.
                            ef.push(("aggregationKind", match e.elem.as_str() { "Composition" => 67, "Aggregation" => 66, _ => 65 }.to_string()));
                        }
                        mf.push((k, format!("{{{}}}", def(&ids.next(), "", "AssociationEnd", &ef))));
                    }
                }
                "Message" => {
                    // Saved as `actionType={id:"Call":ActionTypeCall {...}}`, the model named after its type.
                    if let Some(action) = super::message_action(&e.elem) {
                        let name = action.trim_start_matches("ActionType");
                        mf.push(("actionType", format!("{{{}}}", def(&ids.next(), name, action, &[("_modelEditable", "T".to_string())]))));
                    }
                    for (k, m, dir) in [("from", fm, 0), ("to", tm, 1)] {
                        let ef = vec![("_modelEditable", "T".to_string()), ("Direction", dir.to_string()), ("EndModelElement", end(m))];
                        mf.push((k, format!("{{{}}}", def(&ids.next(), "", "MessageEnd", &ef))));
                    }
                }
                _ => {
                    mf.push(("fromModel", end(fm)));
                    mf.push(("toModel", end(tm)));
                }
            }
            if !e.doc.is_empty() {
                mf.push(("documentation_plain", quote(&e.doc)));
            }
            models.push(Row { id: mid.clone(), ty: shape.into(), name: e.name.clone(), def: def(&mid, &e.name, shape, &mf) });
        }
        let ty = super::vpp::DIAGRAM_TYPES.iter().find(|(_, k)| *k == d.kind).map_or("ClassDiagram", |(v, _)| v);
        let f = vec![("connectorStyle", style_code(d.connectors).to_string()), ("Child", list(&children))];
        diagrams.push(Row { id: did.clone(), ty: ty.into(), name: d.name.clone(), def: def(&did, &d.name, ty, &f) });
    }
    // A diagram opened from a shape names that shape's model as its parent.
    for d in &mut diagrams {
        if let Some(m) = diagram_parents.get(&d.id) {
            d.def = d.def.replacen(" {\n", &format!(" {{\n\tparentModel=<{project_id}:{m}>;\n"), 1);
        }
    }
    let roots: Vec<String> = models.iter().map(|m| format!("<{}>", m.id)).collect();
    let diags: Vec<String> = diagrams.iter().map(|d| format!("<{}>", d.id)).collect();
    Rows {
        now,
        project_def: project_def(&project_id, &p.name),
        roots_def: def("rootModelElements", "rootModelElements", "rootModelElements", &[("Child", list(&roots))]),
        diagrams_def: def("rootDiagrams", "rootDiagrams", "rootDiagrams", &[("Child", list(&diags))]),
        project_id,
        models,
        diagrams,
        diagram_parents,
        shapes,
    }
}

/// The project row's definition. Its `Child` list is read when a project opens, so the
/// properties, teamwork and uimodel children are always written, as in a saved project. The
/// settings have no fallback when missing (`defaultInteractionLifeLinesPresentationOption`), so
/// they carry the values a saved project holds.
fn project_def(id: &str, name: &str) -> String {
    let child = "(\n{properties:\"properties\":properties {\n}}, \n{teamwork:\"teamwork\":teamwork {\n\tversion=0;\n\tprojectId=NULL;\n\tprojectName=NULL;\n\tcommitComment=NULL;\n\tdateTime=0;\n}}, \n{uimodel:\"uimodel\":uimodel {\n\tdiagramOpenInfos=NULL;\n\tlogicalView={logicalView:\"logicalView\":logicalView {\n}};\n}}\n)";
    def(
        id,
        name,
        "project",
        &[
            ("persistenceType", "0".into()),
            ("patchNo", PROJECT_PATCH_NO.to_string()),
            ("language", quote("UML")),
            ("umlVersion", quote("2.x")),
            ("projectVersion", PROJECT_VERSION.into()),
            ("exported", "F".into()),
            ("moreThan1Diagram", "T".into()),
            ("defaultInteractionLifeLinesPresentationOption", "0".into()),
            // One character, read with charAt(0) (the reference app saves \u{1}).
            ("documentationType", quote("\u{1}")),
            ("subLevelId", "T".into()),
            ("ueXcelerVersion", "1".into()),
            ("reportDiagramApplyUserLanguage", "T".into()),
            ("originalUserLanguage", "12".into()),
            ("commentTableSortAscending", "F".into()),
            ("commentTableSortColumn", quote("Date Time")),
            ("localProjectProjectFilesFollowProjectFilename", "T".into()),
            ("modelQualityBackgroundCheck", "F".into()),
            ("usedOpenDocsPipeline", "F".into()),
            ("archiMatePrincipleEaIdCount", "0".into()),
            ("archiMateNEXTMotivationPrincipleEaIdCount", "0".into()),
            ("Child", child.into()),
        ],
    )
}

fn style_code(s: ConnectorStyle) -> i64 {
    match s {
        ConnectorStyle::Rectilinear => 0,
        ConnectorStyle::Oblique => 1,
        ConnectorStyle::Curve => 2,
        ConnectorStyle::RoundOblique => 4,
        ConnectorStyle::RoundRectilinear => 5,
    }
}

fn node_model(n: &Node, shape: &str, mid: &str, did: &str, sid: &str, sub: Option<&str>, ids: &mut Ids) -> Row {
    let ty = model_type(shape);
    // A note's words are its documentation (as `vpp::import` reads them back).
    let note = shape.eq_ignore_ascii_case("NOTE");
    let name = if note { String::new() } else { n.name.clone() };
    let mut f = vec![("_modelEditable", "T".to_string()), ("_modelViews", view(ids, did, sid)), ("_masterViewId", quote(sid))];
    let doc = if note { &n.name } else { &n.doc };
    if !doc.is_empty() {
        f.push(("documentation_plain", quote(doc)));
    }
    let kids = if n.body.trim().is_empty() { vec![] } else { members(&n.body, ids) };
    if !kids.is_empty() {
        f.push(("Child", list(&kids)));
    }
    // The diagram it opens, as a project saved with a sub diagram lists it.
    if let Some(s) = sub {
        f.push(("_subDiagrams", list(&[quote(s)])));
    }
    Row { id: mid.into(), ty: ty.into(), name: name.clone(), def: def(mid, &name, ty, &f) }
}

fn node_shape(n: &Node, shape: &str, sid: &str, did: &str, mid: Option<&str>, parent: Option<(&str, [f32; 4])>, kids: &[String]) -> String {
    let [mut x, mut y, w, h] = n.rect.map(|v| v.round() as i64);
    let mut f = vec![];
    if let Some((psid, pr)) = parent {
        x -= pr[0].round() as i64;
        y -= pr[1].round() as i64;
        f.push(("_parent", format!("<{did}:{psid}>")));
    }
    if !kids.is_empty() {
        f.push(("ContainedDiagramElements", list(kids)));
    }
    f.extend([("x", x.to_string()), ("y", y.to_string()), ("width", w.to_string()), ("height", h.to_string())]);
    if let Some(m) = mid {
        f.push(("metaModelElement", format!("<{m}>")));
    }
    if let Some(c) = n.fill {
        f.push(("_fillColor", format!("(\n@gradientStyle=1;, \n@transparency={};, \n@type=1;, \n@color1={};\n)", 100 - (c[3] as u32 * 100 / 255), rgba([c[0], c[1], c[2], 255]))));
    }
    let name = if shape.eq_ignore_ascii_case("NOTE") { "" } else { &n.name };
    f.push(("_captionUIModel", node_caption(shape, &n.name, w, h)));
    def(sid, name, shape, &f)
}

/// About how wide the reference 11 pt Dialog font sets `s`.
fn text_w(s: &str) -> f32 {
    s.lines().map(|l| l.chars().count()).max().unwrap_or(0) as f32 * 7.0 + 10.0
}

/// A caption box: where a shape's name goes. The reference app draws no name without one. `side` is
/// its own code, as in a project it saved: 12 a header across the top, 6 centred inside, 4 under
/// the shape, 1 placed freely (connector names), 7 hidden.
fn caption(x: i64, y: i64, w: i64, h: i64, side: u8, visible: bool) -> String {
    format!(
        "(\n@x={x};, \n@y={y};, \n@width={w};, \n@height={h};, \n@side={side};, \n@visible={};, \n@internalWidth=-2147483648;, \n@internalHeight=-2147483648;\n)",
        if visible { "T" } else { "F" }
    )
}

fn node_caption(shape: &str, name: &str, w: i64, h: i64) -> String {
    let tw = (text_w(name) as i64).max(20);
    match shape {
        "Activation" | "InteractionOperand" | "ActivitySwimlane2" => caption(0, 0, w, 0, 7, false),
        "Actor" => caption((w - tw) / 2, h, tw, 15, 4, true),
        "InteractionActor" => caption((w - tw) / 2, 35, tw, 15, 1, true),
        "InteractionLifeLine" => caption(0, 35, w, 15, 4, true),
        "Class" | "Package" | "NOTE" | "Enumeration" | "Interface" | "Component" | "Node" | "System" | "CombinedFragment" | "Frame" => caption(0, 0, w, 20, 12, true),
        _ => caption(0, ((h - 15) / 2).max(0), w, 15, 6, true),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Saving as .vpp and opening it again keeps the diagrams, shapes, names, class members and
    /// connectors. VPP_KEEP=<path> also leaves a copy there, to open in the reference app.
    #[test]
    fn vpp_round_trip() {
        let cat = Catalog::load();
        let p = crate::sample::sample_project(&cat);
        let path = std::env::temp_dir().join(format!("visualcraft-test-{}.vpp", std::process::id()));
        write(&p, &cat, &path).unwrap();
        let back = super::super::import(&path, &cat);
        if let Ok(keep) = std::env::var("VPP_KEEP") {
            std::fs::copy(&path, keep).unwrap();
        }
        let _ = std::fs::remove_file(&path);
        let back = back.unwrap();
        assert_eq!(back.diagrams.len(), p.diagrams.len());
        for (a, b) in p.diagrams.iter().zip(&back.diagrams) {
            assert_eq!(a.name, b.name);
            assert_eq!(a.kind, b.kind);
            assert_eq!(a.nodes.len(), b.nodes.len(), "{}", a.name);
            assert_eq!(a.edges.len(), b.edges.len(), "{}", a.name);
            let names = |d: &crate::model::Diagram| {
                let mut v: Vec<String> = d.nodes.iter().map(|n| n.name.clone()).collect();
                v.sort();
                v
            };
            assert_eq!(names(a), names(b), "{}", a.name);
        }
        // Class members keep their visibility, types and parameters.
        let class = |pr: &Project| pr.diagrams[0].nodes.iter().find(|n| n.name == "Payable").map(|n| n.body.clone()).unwrap();
        assert_eq!(class(&back), class(&p));
        let cust = |pr: &Project| pr.diagrams[0].nodes.iter().find(|n| n.name == "Customer").map(|n| n.body.clone()).unwrap();
        assert_eq!(cust(&back), cust(&p));
    }

    #[test]
    fn message_types_survive_a_vpp() {
        let cat = Catalog::load();
        let dir = std::env::temp_dir().join(format!("visualcraft-msg-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let mmd = dir.join("seq.mmd");
        std::fs::write(&mmd, "sequenceDiagram\n  A->>B: ask()\n  B-->>A: answer\n").unwrap();
        let mut p = super::super::import(&mmd, &cat).unwrap();
        p.diagrams[0].edges[0].elem = "SendMessage".into();
        let vpp = dir.join("seq.vpp");
        write(&p, &cat, &vpp).unwrap();
        let back = super::super::import(&vpp, &cat);
        if let Ok(keep) = std::env::var("VPP_KEEP") {
            std::fs::copy(&vpp, keep).unwrap();
        }
        let _ = std::fs::remove_dir_all(&dir);
        let elems: Vec<String> = back.unwrap().diagrams[0].edges.iter().map(|e| e.elem.clone()).collect();
        assert_eq!(elems, ["SendMessage", "ReturnMessage"]);
    }

    /// A shape that opens another diagram still opens it after a .vpp save and reopen.
    #[test]
    fn diagram_links_survive_a_vpp() {
        let cat = Catalog::load();
        let p = crate::sample::sample_project(&cat);
        let dir = std::env::temp_dir().join(format!("visualcraft-links-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let vpp = dir.join("links.vpp");
        write(&p, &cat, &vpp).unwrap();
        let back = super::super::import(&vpp, &cat);
        if let Ok(keep) = std::env::var("VPP_KEEP") {
            std::fs::copy(&vpp, keep).unwrap();
        }
        let _ = std::fs::remove_dir_all(&dir);
        let back = back.unwrap();
        let opens = |p: &crate::model::Project, shape: &str| -> Option<String> {
            let n = p.diagrams.iter().flat_map(|d| &d.nodes).find(|n| n.name == shape)?;
            p.diagrams.iter().find(|d| Some(d.id) == n.link).map(|d| d.name.clone())
        };
        for shape in ["Domain model", "Borrowing", "Returns", "Buy products"] {
            assert!(opens(&p, shape).is_some(), "{shape} links in the sample");
            assert_eq!(opens(&back, shape), opens(&p, shape), "{shape} after a .vpp");
        }
    }
}

#[cfg(test)]
mod visibility_tests {
    /// The reference codes: 66 private, 67 protected,
    /// 68 package, 71 public.
    #[test]
    fn visibility_codes_match_the_reference() {
        assert_eq!(super::visibility("+ a"), (Some(71), "a"));
        assert_eq!(super::visibility("- a"), (Some(66), "a"));
        assert_eq!(super::visibility("# a"), (Some(67), "a"));
        assert_eq!(super::visibility("~ a"), (Some(68), "a"));
        assert_eq!(super::visibility("a"), (None, "a"));
    }
}
