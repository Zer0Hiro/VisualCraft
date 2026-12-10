//! Source code and class diagrams: read Java, Python or TypeScript into a Class Diagram, and
//! write a class diagram back out as starter code.
//!
//! The readers are small hand-written parsers. They only look at declarations (types, fields,
//! method signatures), skip method bodies, and ignore anything they don't understand.

mod java;
mod lex;
mod python;
mod typescript;
mod write;

pub use write::{export, write_files};

use super::{body_from, finish, Sketch};
use crate::catalog::Catalog;
use crate::layout;
use crate::model::{Diagram, Node, Project};
use eframe::egui::pos2;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash, PartialOrd, Ord)]
pub enum Lang {
    Java,
    Python,
    TypeScript,
}

impl Lang {
    pub const ALL: [Lang; 3] = [Lang::Java, Lang::Python, Lang::TypeScript];

    pub fn label(self) -> &'static str {
        match self {
            Lang::Java => "Java",
            Lang::Python => "Python",
            Lang::TypeScript => "TypeScript",
        }
    }

    pub fn extensions(self) -> &'static [&'static str] {
        match self {
            Lang::Java => &["java"],
            Lang::Python => &["py", "pyi"],
            Lang::TypeScript => &["ts", "tsx", "mts", "cts"],
        }
    }

    /// The language of a source file, by its extension.
    pub fn of(path: &Path) -> Option<Lang> {
        let ext = path.extension()?.to_str()?.to_ascii_lowercase();
        Lang::ALL.into_iter().find(|l| l.extensions().contains(&ext.as_str()))
    }

    fn parse(self, src: &str) -> Vec<Type> {
        match self {
            Lang::Java => java::parse(src),
            Lang::Python => python::parse(src),
            Lang::TypeScript => typescript::parse(src),
        }
    }
}

// ---------------------------------------------------------------------------
// What the readers find and the writers write
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum TypeKind {
    #[default]
    Class,
    Abstract,
    Interface,
    Enum,
}

#[derive(Clone, Default, Debug)]
pub struct Type {
    pub name: String,
    pub kind: TypeKind,
    /// Java package, or the folder a Python / TypeScript file sits in.
    pub package: String,
    pub extends: Vec<String>,
    pub implements: Vec<String>,
    pub fields: Vec<Field>,
    pub methods: Vec<Method>,
    pub literals: Vec<String>,
}

#[derive(Clone, Default, Debug, PartialEq)]
pub struct Field {
    /// '+', '-', '#' or '~'.
    pub vis: char,
    pub name: String,
    pub ty: String,
}

#[derive(Clone, Default, Debug, PartialEq)]
pub struct Method {
    pub vis: char,
    /// A constructor is named after its class.
    pub name: String,
    pub params: Vec<(String, String)>,
    /// Empty for none (constructors, untyped Python).
    pub ret: String,
}

impl Field {
    /// `- title : String`
    pub fn uml(&self) -> String {
        if self.ty.is_empty() {
            format!("{} {}", self.vis, self.name)
        } else {
            format!("{} {} : {}", self.vis, self.name, self.ty)
        }
    }
}

impl Method {
    /// `+ borrow(c : Copy) : Loan`
    pub fn uml(&self) -> String {
        let params: Vec<String> = self.params.iter().map(|(n, t)| if t.is_empty() { n.clone() } else { format!("{n} : {t}") }).collect();
        let ret = if self.ret.is_empty() { String::new() } else { format!(" : {}", self.ret) };
        format!("{} {}({}){ret}", self.vis, self.name, params.join(", "))
    }
}

impl Type {
    fn body(&self) -> String {
        let attrs: Vec<String> = self.fields.iter().map(Field::uml).collect();
        let ops: Vec<String> = self.methods.iter().map(Method::uml).collect();
        if self.kind != TypeKind::Enum {
            return body_from(&attrs, &ops);
        }
        let mut parts = vec![self.literals.join("\n")];
        for part in [attrs, ops] {
            if !part.is_empty() {
                parts.push(part.join("\n"));
            }
        }
        parts.join("\n--\n")
    }
}

/// Split at top-level commas (outside (), [], {} and <>).
pub fn split_top(s: &str) -> Vec<String> {
    let mut out = vec![];
    let mut depth = 0i32;
    let mut cur = String::new();
    for c in s.chars() {
        match c {
            '(' | '[' | '{' | '<' => depth += 1,
            ')' | ']' | '}' | '>' => depth -= 1,
            ',' if depth <= 0 => {
                out.push(std::mem::take(&mut cur).trim().to_string());
                continue;
            }
            _ => {}
        }
        cur.push(c);
    }
    if !cur.trim().is_empty() {
        out.push(cur.trim().to_string());
    }
    out
}

/// One line of a class body read back: an attribute or an operation.
pub enum Member {
    Field(Field),
    Method(Method),
}

/// Read `- title : String` or `+ borrow(c : Copy) : Loan`.
pub fn parse_member(line: &str) -> Option<Member> {
    let mut t = line.trim();
    // `{static}` and `{abstract}` markers some tools write.
    while let Some(rest) = t.strip_prefix('{').and_then(|r| r.split_once('}')).map(|(_, r)| r.trim_start()) {
        t = rest;
    }
    let vis = match t.chars().next()? {
        c @ ('+' | '-' | '#' | '~') => {
            t = t[1..].trim_start();
            c
        }
        _ => ' ',
    };
    if t.is_empty() {
        return None;
    }
    if let Some(open) = t.find('(') {
        let close = t.rfind(')').filter(|&c| c > open)?;
        let name = t[..open].trim().to_string();
        let params = split_top(&t[open + 1..close])
            .into_iter()
            .filter(|p| !p.is_empty())
            .map(|p| match p.split_once(':') {
                Some((n, ty)) => (n.trim().to_string(), ty.split('=').next().unwrap_or("").trim().to_string()),
                None => (p.split('=').next().unwrap_or("").trim().to_string(), String::new()),
            })
            .collect();
        let ret = t[close + 1..].trim().trim_start_matches(':').trim().to_string();
        return Some(Member::Method(Method { vis, name, params, ret }));
    }
    let (name, ty) = match t.split_once(':') {
        Some((n, ty)) => (n.trim(), ty.split('=').next().unwrap_or("").trim()),
        None => (t.split('=').next().unwrap_or("").trim(), ""),
    };
    Some(Member::Field(Field { vis, name: name.to_string(), ty: ty.to_string() }))
}

// ---------------------------------------------------------------------------
// Reading files and folders
// ---------------------------------------------------------------------------

/// Folders never worth reading: dependencies, build output, caches.
const SKIP_DIRS: &[&str] = &["node_modules", ".git", "target", "venv", ".venv", "env", "__pycache__", "build", "dist", "out", ".idea", ".gradle"];
const MAX_FILES: usize = 5000;

/// Every source file under `root` (or `root` itself), sorted, with its language.
fn source_files(root: &Path) -> Vec<(PathBuf, Lang)> {
    let mut out = vec![];
    if root.is_file() {
        if let Some(l) = Lang::of(root) {
            out.push((root.to_path_buf(), l));
        }
        return out;
    }
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&dir) else { continue };
        for e in entries.flatten() {
            let path = e.path();
            let name = e.file_name().to_string_lossy().to_string();
            let Ok(ft) = e.file_type() else { continue };
            if ft.is_dir() {
                if !name.starts_with('.') && !SKIP_DIRS.contains(&name.as_str()) {
                    stack.push(path);
                }
            } else if ft.is_file() {
                if let Some(l) = Lang::of(&path) {
                    out.push((path, l));
                }
            }
        }
        if out.len() > MAX_FILES {
            break;
        }
    }
    out.sort();
    out.truncate(MAX_FILES);
    out
}

/// Open a source file or a folder of them as a project with a class diagram per language.
pub fn import(path: &Path, cat: &Catalog) -> Result<Project, String> {
    let files = source_files(path);
    if files.is_empty() {
        return Err("No Java, Python or TypeScript files found".into());
    }
    let root = if path.is_dir() { path.to_path_buf() } else { path.parent().map(Path::to_path_buf).unwrap_or_default() };
    let root_name = root.file_name().and_then(|s| s.to_str()).unwrap_or("").to_string();
    let mut by_lang: BTreeMap<Lang, Vec<Type>> = BTreeMap::new();
    for (file, lang) in &files {
        let Ok(bytes) = std::fs::read(file) else { continue };
        let src = String::from_utf8_lossy(&bytes);
        let mut types = lang.parse(&src);
        if *lang != Lang::Java {
            // Python modules and TypeScript files group by the folder they sit in.
            let rel = file.parent().and_then(|p| p.strip_prefix(&root).ok()).map(|p| p.to_string_lossy().replace('\\', "/")).unwrap_or_default();
            let pkg = match (rel.is_empty(), *lang) {
                (true, _) => root_name.clone(),
                (false, Lang::Python) => rel.replace('/', "."),
                (false, _) => rel,
            };
            for t in &mut types {
                t.package = pkg.clone();
            }
        }
        by_lang.entry(*lang).or_default().extend(types);
    }
    let several = by_lang.len() > 1;
    let mut parts = vec![];
    for (lang, types) in by_lang {
        if types.is_empty() {
            continue;
        }
        let name = if several { format!("{} classes", lang.label()) } else { "Class Diagram".to_string() };
        parts.push(sketch(&name, types));
    }
    if parts.is_empty() {
        return Err("No classes, interfaces or enums found".into());
    }
    let name = path.file_stem().and_then(|s| s.to_str()).unwrap_or("Imported code").to_string();
    Ok(project(name, parts, cat))
}

/// Read sources held in memory, all in one language: used by the tests and the round trip.
#[cfg(test)]
pub fn import_sources(lang: Lang, files: &[(&str, &str)], cat: &Catalog) -> Project {
    let mut types = vec![];
    for (pkg, src) in files {
        let mut found = lang.parse(src);
        if lang != Lang::Java || !pkg.is_empty() {
            for t in &mut found {
                if lang != Lang::Java || t.package.is_empty() {
                    t.package = pkg.to_string();
                }
            }
        }
        types.extend(found);
    }
    project("Code".into(), vec![sketch("Class Diagram", types)], cat)
}

/// Lay out the sketches, then wrap each package's classes in a Package shape.
fn project(name: String, parts: Vec<(Sketch, Vec<String>)>, cat: &Catalog) -> Project {
    let packages: Vec<Vec<String>> = parts.iter().map(|(_, p)| p.clone()).collect();
    let mut p = finish(name, parts.into_iter().map(|(s, _)| s).collect(), cat);
    for (i, pkgs) in packages.iter().enumerate() {
        let mut next = p.next_id;
        if let Some(d) = p.diagrams.get_mut(i) {
            wrap_packages(d, pkgs, cat, &mut next);
        }
        p.next_id = next;
    }
    p
}

/// Collection-like type names: a field of one of these holds many.
const COLLECTIONS: &[&str] = &[
    "list", "arraylist", "linkedlist", "set", "hashset", "treeset", "sortedset", "collection", "iterable", "iterator", "map", "hashmap",
    "treemap", "linkedhashmap", "dict", "defaultdict", "ordereddict", "mapping", "sequence", "tuple", "frozenset", "queue", "deque",
    "stack", "vector", "array", "readonlyarray", "record", "readonlymap", "readonlyset", "stream", "mutablesequence", "mutablemapping",
];

/// The class a field type points at (by simple name) and whether it holds many.
fn type_target<'a>(ty: &str, known: &'a HashSet<String>) -> Option<(&'a str, bool)> {
    let words: Vec<(usize, &str)> = word_spans(ty);
    let (pos, hit) = words.iter().rev().find_map(|(i, w)| known.get(*w).map(|k| (*i, k.as_str())))?;
    let many_before = words.iter().take_while(|(i, _)| *i < pos).any(|(_, w)| COLLECTIONS.contains(&w.to_ascii_lowercase().as_str()));
    let after = &ty[pos + hit.len()..];
    let many_after = after.trim_start().starts_with("[]") || after.trim_start().starts_with("...");
    Some((hit, many_before || many_after))
}

/// Identifier-like words in a type, with their byte offsets.
fn word_spans(s: &str) -> Vec<(usize, &str)> {
    let mut out = vec![];
    let mut start = None;
    for (i, c) in s.char_indices() {
        let word = c.is_alphanumeric() || c == '_' || c == '$';
        match (word, start) {
            (true, None) => start = Some(i),
            (false, Some(st)) => {
                out.push((st, &s[st..i]));
                start = None;
            }
            _ => {}
        }
    }
    if let Some(st) = start {
        out.push((st, &s[st..]));
    }
    out
}

/// The last part of a dotted or generic type name: `java.util.List<X>` → `List`.
pub fn simple_name(s: &str) -> String {
    let base = s.split(['<', '[', '(']).next().unwrap_or(s).trim();
    base.rsplit(['.', ':']).next().unwrap_or(base).trim().trim_matches(['"', '\'']).to_string()
}

/// Build a class diagram sketch, and each shape's package, from what the readers found.
fn sketch(name: &str, mut types: Vec<Type>) -> (Sketch, Vec<String>) {
    // One shape per (package, name); a later declaration of the same type is merged away.
    let mut seen = HashSet::new();
    types.retain(|t| !t.name.is_empty() && seen.insert((t.package.clone(), t.name.clone())));
    let key = |t: &Type| format!("{}::{}", t.package, t.name);
    let mut by_name: HashMap<String, Vec<usize>> = HashMap::new();
    for (i, t) in types.iter().enumerate() {
        by_name.entry(t.name.clone()).or_default().push(i);
    }
    // The type a name means, preferring one in the same package.
    let resolve = |types: &[Type], name: &str, pkg: &str| -> Option<usize> {
        let list = by_name.get(&simple_name(name))?;
        list.iter().copied().find(|&i| types[i].package == pkg).or_else(|| list.first().copied())
    };
    // A class "extending" an interface (Python has no implements) realizes it.
    for i in 0..types.len() {
        if types[i].kind == TypeKind::Interface {
            continue;
        }
        let (mut ext, mut imp) = (vec![], std::mem::take(&mut types[i].implements));
        for e in std::mem::take(&mut types[i].extends) {
            match resolve(&types, &e, &types[i].package) {
                Some(j) if types[j].kind == TypeKind::Interface => imp.push(e),
                _ => ext.push(e),
            }
        }
        types[i].extends = ext;
        types[i].implements = imp;
    }
    let mut sk = Sketch::new(name, "Class Diagram");
    let mut packages = vec![];
    for t in &types {
        let (elem, stereo) = match t.kind {
            TypeKind::Class => ("Class", ""),
            TypeKind::Abstract => ("Class", "abstract"),
            TypeKind::Interface => ("InterfaceClass", ""),
            TypeKind::Enum => ("Enumeration", ""),
        };
        let n = sk.node(&key(t), elem);
        n.name = t.name.clone();
        n.stereotype = stereo.into();
        n.body = t.body();
        packages.push(t.package.clone());
    }
    let known: HashSet<String> = types.iter().map(|t| t.name.clone()).collect();
    let mut done = HashSet::new();
    for t in &types {
        let from = key(t);
        for (list, elem) in [(&t.extends, "Generalization"), (&t.implements, "Realization")] {
            for parent in list {
                if let Some(j) = resolve(&types, parent, &t.package) {
                    let to = key(&types[j]);
                    if to != from && done.insert((from.clone(), to.clone(), elem)) {
                        sk.edge(elem, &from, &to, "");
                    }
                }
            }
        }
        for f in &t.fields {
            let ty = f.ty.replace(['"', '\''], "");
            let Some((target, many)) = type_target(&ty, &known) else { continue };
            let Some(j) = resolve(&types, target, &t.package) else { continue };
            let to = key(&types[j]);
            let e = sk.edge("Association", &from, &to, &f.name);
            e.to_label = if many { "*".into() } else { "1".into() };
        }
    }
    (sk, packages)
}

/// Put each package's shapes in a Package of their own, laid out inside it, when there is
/// more than one package. `packages` runs parallel to the diagram's (unsorted) nodes.
fn wrap_packages(d: &mut Diagram, packages: &[String], cat: &Catalog, next_id: &mut u64) {
    let mut groups: BTreeMap<&str, Vec<u64>> = BTreeMap::new();
    for (n, pkg) in d.nodes.iter().zip(packages) {
        groups.entry(pkg.as_str()).or_default().push(n.id);
    }
    if groups.len() < 2 {
        return;
    }
    const PAD: f32 = 20.0;
    const TOP: f32 = 40.0;
    const GAP: f32 = 60.0;
    let area: f32 = d.nodes.iter().map(|n| (n.rect[2] + 40.0) * (n.rect[3] + 60.0)).sum();
    let max_width = (area.sqrt() * 1.6).max(1200.0);
    let (mut x, mut y, mut row) = (40.0f32, 40.0f32, 0.0f32);
    let mut boxes = vec![];
    for (pkg, ids) in groups {
        for (id, nx, ny) in layout::layered(d, cat, &ids, pos2(0.0, 0.0), 10.0, false) {
            if let Some(n) = d.node_mut(id) {
                n.rect[0] = nx;
                n.rect[1] = ny;
            }
        }
        let members: Vec<&Node> = d.nodes.iter().filter(|n| ids.contains(&n.id)).collect();
        let w = members.iter().map(|n| n.rect[0] + n.rect[2]).fold(0.0, f32::max).max(160.0);
        let h = members.iter().map(|n| n.rect[1] + n.rect[3]).fold(0.0, f32::max).max(60.0);
        let (pw, ph) = (w + 2.0 * PAD, h + TOP + PAD);
        if x > 40.0 && x + pw > max_width {
            x = 40.0;
            y += row + GAP;
            row = 0.0;
        }
        for n in d.nodes.iter_mut().filter(|n| ids.contains(&n.id)) {
            n.translate(x + PAD, y + TOP);
        }
        let id = *next_id;
        *next_id += 1;
        boxes.push(Node {
            id,
            elem: "Package".into(),
            name: pkg.to_string(),
            stereotype: String::new(),
            body: String::new(),
            doc: String::new(),
            rect: [x, y, pw, ph],
            fill: None,
            props: vec![],
            link: None,
        });
        x += pw + GAP;
        row = row.max(ph);
    }
    // Containers sit behind what they hold, largest first.
    boxes.sort_by(|a, b| (b.rect[2] * b.rect[3]).total_cmp(&(a.rect[2] * a.rect[3])));
    d.nodes.splice(0..0, boxes);
}

#[cfg(test)]
mod tests;
