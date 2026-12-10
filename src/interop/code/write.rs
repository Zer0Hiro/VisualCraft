//! Writing a class diagram as starter code: one file per class, interface or enum.

use super::{parse_member, Field, Lang, Member, Method, Type, TypeKind};
use crate::catalog::Catalog;
use crate::interop::Rel;
use crate::model::{Diagram, Node};
use std::collections::{BTreeSet, HashMap};
use std::fmt::Write;
use std::path::{Path, PathBuf};

const CLASSY: &[&str] = &["Class", "AssociationClass", "InterfaceClass", "Enumeration"];
const PACKAGES: &[&str] = &["Package", "Model", "Subsystem"];

/// The diagram's classes as files (relative path, contents) in `lang`.
pub fn export(d: &Diagram, cat: &Catalog, lang: Lang) -> Result<Vec<(PathBuf, String)>, String> {
    let types = types_of(d, cat);
    if types.is_empty() {
        return Err("This diagram has no classes, interfaces or enums to write as code".into());
    }
    let known: HashMap<String, String> = types.iter().map(|t| (t.name.clone(), t.package.clone())).collect();
    let mut files = vec![];
    let mut used = BTreeSet::new();
    for t in &types {
        let (mut path, text) = match lang {
            Lang::Java => java(t, &known),
            Lang::Python => python(t, &known),
            Lang::TypeScript => typescript(t, &known),
        };
        // Two classes with one name in a flat folder: keep both.
        let mut n = 2;
        while !used.insert(path.clone()) {
            let stem = path.file_stem().and_then(|s| s.to_str()).unwrap_or("").to_string();
            let ext = path.extension().and_then(|s| s.to_str()).unwrap_or("").to_string();
            path.set_file_name(format!("{stem}{n}.{ext}"));
            n += 1;
        }
        files.push((path, text));
    }
    if lang == Lang::Python {
        let mut init = String::new();
        for t in &types {
            let _ = writeln!(init, "from .{} import {}", snake(&t.name), t.name);
        }
        files.push((PathBuf::from("__init__.py"), init));
    }
    Ok(files)
}

/// Write the files under `dir`, making folders as needed; returns how many were written.
pub fn write_files(dir: &Path, files: &[(PathBuf, String)]) -> Result<usize, String> {
    for (rel, text) in files {
        let path = dir.join(rel);
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        std::fs::write(&path, text).map_err(|e| format!("{}: {e}", path.display()))?;
    }
    Ok(files.len())
}

/// A name usable as an identifier: letters, digits and underscores, CamelCased at spaces.
fn ident(s: &str) -> String {
    let mut out = String::new();
    let mut upper = false;
    for c in s.trim().chars() {
        if c.is_alphanumeric() || c == '_' || c == '$' {
            out.push(if upper { c.to_ascii_uppercase() } else { c });
            upper = false;
        } else {
            upper = !out.is_empty();
        }
    }
    if out.chars().next().is_some_and(|c| c.is_ascii_digit()) {
        out.insert(0, '_');
    }
    out
}

fn snake(s: &str) -> String {
    let mut out = String::new();
    let chars: Vec<char> = s.chars().collect();
    for (i, &c) in chars.iter().enumerate() {
        if c.is_uppercase() {
            let prev_lower = i > 0 && (chars[i - 1].is_lowercase() || chars[i - 1].is_ascii_digit());
            let next_lower = chars.get(i + 1).is_some_and(|n| n.is_lowercase());
            if i > 0 && (prev_lower || (next_lower && chars[i - 1].is_uppercase())) {
                out.push('_');
            }
            out.extend(c.to_lowercase());
        } else {
            out.push(c);
        }
    }
    out
}

fn lower_first(s: &str) -> String {
    let mut c = s.chars();
    c.next().map(|f| f.to_lowercase().chain(c).collect()).unwrap_or_default()
}

/// A Java package name from a Package shape's name.
fn package_name(s: &str) -> String {
    s.to_lowercase()
        .split(['.', '/', '\\'])
        .map(|seg| ident(&seg.replace([' ', '-'], "_")).to_lowercase())
        .filter(|seg| !seg.is_empty())
        .collect::<Vec<_>>()
        .join(".")
}

/// The diagram's classes with members read from their bodies and relations from the edges.
fn types_of(d: &Diagram, cat: &Catalog) -> Vec<Type> {
    let packages: Vec<&Node> = d.nodes.iter().filter(|n| PACKAGES.contains(&n.elem.as_str())).collect();
    let mut types: Vec<Type> = vec![];
    let mut index: HashMap<u64, usize> = HashMap::new();
    for n in d.nodes.iter().filter(|n| CLASSY.contains(&n.elem.as_str())) {
        let name = ident(&n.name);
        if name.is_empty() {
            continue;
        }
        let kind = match n.elem.as_str() {
            "InterfaceClass" => TypeKind::Interface,
            "Enumeration" => TypeKind::Enum,
            _ if n.stereotype.to_lowercase().contains("abstract") => TypeKind::Abstract,
            _ => TypeKind::Class,
        };
        // The smallest package around it.
        let package = packages
            .iter()
            .filter(|p| p.rect().contains_rect(n.rect()))
            .min_by(|a, b| (a.rect[2] * a.rect[3]).total_cmp(&(b.rect[2] * b.rect[3])))
            .map(|p| package_name(&p.name))
            .unwrap_or_default();
        let mut t = Type { name, kind, package, ..Default::default() };
        for (part, chunk) in n.body.split("\n--").enumerate() {
            for line in chunk.lines().map(str::trim).filter(|l| !l.is_empty() && *l != "--") {
                if kind == TypeKind::Enum && part == 0 {
                    let lit = ident(line.split(['=', '(']).next().unwrap_or(""));
                    if !lit.is_empty() {
                        t.literals.push(lit);
                    }
                    continue;
                }
                match parse_member(line) {
                    Some(Member::Method(mut m)) => {
                        m.name = ident(&m.name);
                        m.params = m.params.into_iter().map(|(n, ty)| (ident(&n), ty)).filter(|(n, _)| !n.is_empty()).collect();
                        if !m.name.is_empty() {
                            t.methods.push(m);
                        }
                    }
                    Some(Member::Field(mut f)) => {
                        f.name = ident(&f.name);
                        if !f.name.is_empty() {
                            t.fields.push(f);
                        }
                    }
                    None => {}
                }
            }
        }
        index.insert(n.id, types.len());
        types.push(t);
    }
    for e in &d.edges {
        let (Some(&a), Some(&b)) = (index.get(&e.from), index.get(&e.to)) else { continue };
        if a == b && !matches!(Rel::of(&e.elem, cat), Rel::Association | Rel::Directed | Rel::Composition | Rel::Aggregation) {
            continue;
        }
        let target = types[b].name.clone();
        match Rel::of(&e.elem, cat) {
            Rel::Generalization => types[a].extends.push(target),
            Rel::Realization if types[a].kind == TypeKind::Interface => types[a].extends.push(target),
            Rel::Realization => types[a].implements.push(target),
            Rel::Association | Rel::Directed | Rel::Composition | Rel::Aggregation => {
                // A connector with no matching attribute becomes one.
                let has = types[a].fields.iter().any(|f| super::word_spans(&f.ty).iter().any(|(_, w)| *w == target));
                if !has {
                    let label = e.to_label.to_lowercase();
                    let many = label.contains('*') || label.contains("many") || label.contains("..n");
                    let name = Some(ident(&e.name)).filter(|n| !n.is_empty()).unwrap_or_else(|| lower_first(&target) + if many { "s" } else { "" });
                    let ty = if many { format!("List<{target}>") } else { target };
                    types[a].fields.push(Field { vis: '-', name, ty });
                }
            }
            _ => {}
        }
    }
    types
}

// ---------------------------------------------------------------------------
// Types from one language in another
// ---------------------------------------------------------------------------

#[derive(Debug, Clone)]
enum Ty {
    Named(String, Vec<Ty>),
    Array(Box<Ty>),
    Union(Vec<Ty>),
}

struct TyParser<'a> {
    toks: Vec<&'a str>,
    i: usize,
}

fn ty_tokens(s: &str) -> Vec<&str> {
    let mut out = vec![];
    let mut start = None;
    for (i, c) in s.char_indices() {
        let word = c.is_alphanumeric() || c == '_' || c == '.' || c == '$';
        if word {
            start.get_or_insert(i);
            continue;
        }
        if let Some(st) = start.take() {
            out.push(&s[st..i]);
        }
        if "<>[]|,()?".contains(c) {
            out.push(&s[i..i + c.len_utf8()]);
        }
    }
    if let Some(st) = start {
        out.push(&s[st..]);
    }
    out
}

impl<'a> TyParser<'a> {
    fn peek(&self) -> Option<&'a str> {
        self.toks.get(self.i).copied()
    }
    fn union(&mut self) -> Option<Ty> {
        let mut parts = vec![self.postfix()?];
        while self.peek() == Some("|") {
            self.i += 1;
            parts.push(self.postfix()?);
        }
        Some(if parts.len() == 1 { parts.pop()? } else { Ty::Union(parts) })
    }
    fn postfix(&mut self) -> Option<Ty> {
        let mut t = self.primary()?;
        loop {
            if self.peek() == Some("[") && self.toks.get(self.i + 1) == Some(&"]") {
                self.i += 2;
                t = Ty::Array(Box::new(t));
            } else if self.peek() == Some("?") {
                self.i += 1;
                t = Ty::Union(vec![t, Ty::Named("None".into(), vec![])]);
            } else {
                return Some(t);
            }
        }
    }
    fn primary(&mut self) -> Option<Ty> {
        let tok = self.peek()?;
        if tok == "(" {
            self.i += 1;
            let t = self.union()?;
            (self.peek() == Some(")")).then(|| self.i += 1)?;
            return Some(t);
        }
        if !tok.chars().next()?.is_alphanumeric() && !tok.starts_with('_') {
            return None;
        }
        self.i += 1;
        let name = tok.rsplit('.').next().unwrap_or(tok).to_string();
        let mut args = vec![];
        let close = match self.peek() {
            Some("<") => ">",
            Some("[") if self.toks.get(self.i + 1) != Some(&"]") => "]",
            _ => return Some(Ty::Named(name, args)),
        };
        self.i += 1;
        loop {
            args.push(self.union()?);
            match self.peek() {
                Some(",") => self.i += 1,
                Some(c) if c == close => {
                    self.i += 1;
                    break;
                }
                _ => return None,
            }
        }
        Some(Ty::Named(name, args))
    }
}

fn parse_ty(s: &str) -> Option<Ty> {
    let cleaned = s.replace(['"', '\''], "").replace("...", "[]");
    let mut p = TyParser { toks: ty_tokens(&cleaned), i: 0 };
    let t = p.union()?;
    (p.i == p.toks.len()).then_some(t)
}

fn is_none(t: &Ty) -> bool {
    matches!(t, Ty::Named(n, a) if a.is_empty() && matches!(n.as_str(), "None" | "null" | "undefined" | "void"))
}

/// `ty` (written in any of the three languages, or plain UML) written in `lang`.
fn convert(ty: &str, lang: Lang) -> String {
    let ty = ty.trim();
    if ty.is_empty() {
        return String::new();
    }
    match parse_ty(ty) {
        Some(t) => render(&t, lang, false),
        None => ty.to_string(),
    }
}

fn render(t: &Ty, lang: Lang, generic_arg: bool) -> String {
    let args = |a: &[Ty], boxed: bool| a.iter().map(|x| render(x, lang, boxed)).collect::<Vec<_>>();
    match t {
        Ty::Array(inner) => match lang {
            Lang::Java => format!("List<{}>", render(inner, lang, true)),
            Lang::Python => format!("list[{}]", render(inner, lang, true)),
            Lang::TypeScript => {
                let s = render(inner, lang, true);
                if matches!(**inner, Ty::Union(_)) { format!("({s})[]") } else { format!("{s}[]") }
            }
        },
        Ty::Union(parts) => {
            let real: Vec<&Ty> = parts.iter().filter(|p| !is_none(p)).collect();
            match lang {
                Lang::Java => real.first().map(|p| render(p, lang, generic_arg)).unwrap_or_else(|| "Object".into()),
                Lang::Python => {
                    let mut v: Vec<String> = real.iter().map(|p| render(p, lang, true)).collect();
                    if real.len() < parts.len() {
                        v.push("None".into());
                    }
                    v.join(" | ")
                }
                Lang::TypeScript => {
                    let mut v: Vec<String> = real.iter().map(|p| render(p, lang, true)).collect();
                    if real.len() < parts.len() {
                        v.push("null".into());
                    }
                    v.join(" | ")
                }
            }
        }
        Ty::Named(name, a) => {
            let lower = name.to_ascii_lowercase();
            let collection = |kind: &str| -> Option<String> {
                let a = args(a, true);
                let one = a.first().cloned();
                Some(match (lang, kind) {
                    (Lang::Java, "list") => format!("List<{}>", one.unwrap_or_else(|| "Object".into())),
                    (Lang::Java, "set") => format!("Set<{}>", one.unwrap_or_else(|| "Object".into())),
                    (Lang::Java, "map") => format!("Map<{}>", if a.len() == 2 { a.join(", ") } else { "String, Object".into() }),
                    (Lang::Python, "list") => one.map_or("list".into(), |x| format!("list[{x}]")),
                    (Lang::Python, "set") => one.map_or("set".into(), |x| format!("set[{x}]")),
                    (Lang::Python, "map") => if a.len() == 2 { format!("dict[{}]", a.join(", ")) } else { "dict".into() },
                    (Lang::TypeScript, "list") => one.map_or("any[]".into(), |x| if x.contains(' ') { format!("({x})[]") } else { format!("{x}[]") }),
                    (Lang::TypeScript, "set") => format!("Set<{}>", one.unwrap_or_else(|| "any".into())),
                    (Lang::TypeScript, "map") => format!("Map<{}>", if a.len() == 2 { a.join(", ") } else { "string, any".into() }),
                    _ => return None,
                })
            };
            let coll = match lower.as_str() {
                "list" | "arraylist" | "linkedlist" | "array" | "readonlyarray" | "sequence" | "collection" | "iterable" | "tuple" | "vector" | "mutablesequence" => collection("list"),
                "set" | "hashset" | "treeset" | "frozenset" | "linkedhashset" | "readonlyset" => collection("set"),
                "map" | "hashmap" | "treemap" | "linkedhashmap" | "dict" | "mapping" | "record" | "readonlymap" | "mutablemapping" | "defaultdict" | "ordereddict" => collection("map"),
                "optional" if a.len() == 1 => return render(&Ty::Union(vec![a[0].clone(), Ty::Named("None".into(), vec![])]), lang, generic_arg),
                _ => None,
            };
            if let Some(c) = coll {
                return c;
            }
            let prim = match (lang, lower.as_str()) {
                (Lang::Java, "char" | "character") => Some(if generic_arg { "Character" } else { "char" }),
                (Lang::Java, "str" | "string") => Some("String"),
                (Lang::Java, "int" | "integer") => Some(if generic_arg { "Integer" } else { "int" }),
                (Lang::Java, "long") => Some(if generic_arg { "Long" } else { "long" }),
                (Lang::Java, "float" | "double" | "number" | "decimal") => Some(if generic_arg { "Double" } else { "double" }),
                (Lang::Java, "bool" | "boolean") => Some(if generic_arg { "Boolean" } else { "boolean" }),
                (Lang::Java, "none" | "void" | "null" | "undefined") => Some(if generic_arg { "Void" } else { "void" }),
                (Lang::Java, "any" | "object" | "unknown") => Some("Object"),
                (Lang::Python, "string" | "str" | "char" | "character") => Some("str"),
                (Lang::Python, "int" | "integer" | "long" | "short" | "byte" | "bigint") => Some("int"),
                (Lang::Python, "float" | "double" | "number" | "decimal") => Some("float"),
                (Lang::Python, "bool" | "boolean") => Some("bool"),
                (Lang::Python, "void" | "none" | "null" | "undefined") => Some("None"),
                (Lang::Python, "object" | "any" | "unknown") => Some("object"),
                (Lang::TypeScript, "string" | "str" | "char" | "character") => Some("string"),
                (Lang::TypeScript, "int" | "integer" | "long" | "short" | "byte" | "float" | "double" | "number" | "decimal") => Some("number"),
                (Lang::TypeScript, "bool" | "boolean") => Some("boolean"),
                (Lang::TypeScript, "void" | "none") => Some(if generic_arg { "undefined" } else { "void" }),
                (Lang::TypeScript, "object" | "any") => Some("any"),
                _ => None,
            };
            if let Some(p) = prim {
                return p.to_string();
            }
            if a.is_empty() {
                return name.clone();
            }
            let a = args(a, true).join(", ");
            match lang {
                Lang::Python => format!("{name}[{a}]"),
                _ => format!("{name}<{a}>"),
            }
        }
    }
}

/// Known classes a type mentions (for imports).
fn mentions(types: &[&str], known: &HashMap<String, String>, own: &str) -> BTreeSet<String> {
    types
        .iter()
        .flat_map(|t| super::word_spans(t).into_iter().map(|(_, w)| w.to_string()).collect::<Vec<_>>())
        .filter(|w| w != own && known.contains_key(w))
        .collect()
}

fn member_types(t: &Type) -> Vec<&str> {
    t.fields.iter().map(|f| f.ty.as_str()).chain(t.methods.iter().flat_map(|m| m.params.iter().map(|p| p.1.as_str()).chain([m.ret.as_str()]))).collect()
}

fn is_ctor(m: &Method, t: &Type) -> bool {
    m.name == t.name || m.name == "constructor" || m.name == "__init__"
}

// ---------------------------------------------------------------------------
// Java
// ---------------------------------------------------------------------------

fn java_vis(v: char, default: &'static str) -> &'static str {
    match v {
        '+' => "public ",
        '-' => "private ",
        '#' => "protected ",
        '~' => "",
        _ => default,
    }
}

fn java(t: &Type, known: &HashMap<String, String>) -> (PathBuf, String) {
    let mut s = String::new();
    if !t.package.is_empty() {
        let _ = writeln!(s, "package {};\n", t.package);
    }
    let fields: Vec<(String, String, char)> = t.fields.iter().map(|f| (f.name.clone(), Some(convert(&f.ty, Lang::Java)).filter(|x| !x.is_empty()).unwrap_or_else(|| "Object".into()), f.vis)).collect();
    let methods: Vec<(&Method, Vec<String>, String)> = t
        .methods
        .iter()
        .map(|m| {
            let ps = m.params.iter().map(|(n, ty)| format!("{} {n}", Some(convert(ty, Lang::Java)).filter(|x| !x.is_empty()).unwrap_or_else(|| "Object".into()))).collect();
            (m, ps, Some(convert(&m.ret, Lang::Java)).filter(|x| !x.is_empty()).unwrap_or_else(|| "void".into()))
        })
        .collect();
    let all_text: String = fields.iter().map(|f| f.1.clone()).chain(methods.iter().flat_map(|m| m.1.iter().cloned().chain([m.2.clone()]))).collect::<Vec<_>>().join(" ");
    let mut imports = BTreeSet::new();
    for (word, class) in [("List<", "List"), ("Set<", "Set"), ("Map<", "Map")] {
        if all_text.contains(word) {
            imports.insert(format!("java.util.{class}"));
        }
    }
    let mut refs: Vec<&str> = member_types(t);
    refs.extend(t.extends.iter().map(String::as_str));
    refs.extend(t.implements.iter().map(String::as_str));
    for r in mentions(&refs, known, &t.name) {
        let pkg = &known[&r];
        if !pkg.is_empty() && *pkg != t.package {
            imports.insert(format!("{pkg}.{r}"));
        }
    }
    for i in &imports {
        let _ = writeln!(s, "import {i};");
    }
    if !imports.is_empty() {
        s.push('\n');
    }
    let keyword = match t.kind {
        TypeKind::Class => "class",
        TypeKind::Abstract => "abstract class",
        TypeKind::Interface => "interface",
        TypeKind::Enum => "enum",
    };
    let _ = write!(s, "public {keyword} {}", t.name);
    if !t.extends.is_empty() {
        let list = if t.kind == TypeKind::Interface { t.extends.join(", ") } else { t.extends[0].clone() };
        let _ = write!(s, " extends {list}");
    }
    let mut implements = t.implements.clone();
    if t.kind != TypeKind::Interface {
        // Java has one superclass; the rest become interfaces it implements.
        implements.extend(t.extends.iter().skip(1).cloned());
    }
    if !implements.is_empty() && t.kind != TypeKind::Interface {
        let _ = write!(s, " implements {}", implements.join(", "));
    }
    s.push_str(" {\n");
    if t.kind == TypeKind::Enum {
        let _ = writeln!(s, "    {};", t.literals.join(",\n    "));
        if !fields.is_empty() || !methods.is_empty() {
            s.push('\n');
        }
    }
    for (name, ty, vis) in &fields {
        if t.kind == TypeKind::Interface {
            let _ = writeln!(s, "    // {name} : {ty}");
        } else {
            let _ = writeln!(s, "    {}{ty} {name};", java_vis(*vis, "private "));
        }
    }
    for (m, ps, ret) in &methods {
        s.push('\n');
        let ps = ps.join(", ");
        if is_ctor(m, t) {
            let vis = if t.kind == TypeKind::Enum { "" } else { java_vis(m.vis, "public ") };
            let _ = writeln!(s, "    {vis}{}({ps}) {{\n        // TODO\n    }}", t.name);
        } else if t.kind == TypeKind::Interface {
            let _ = writeln!(s, "    {ret} {}({ps});", m.name);
        } else {
            let body = if ret == "void" { "        // TODO\n".to_string() } else { "        // TODO\n        throw new UnsupportedOperationException(\"Not implemented\");\n".to_string() };
            let _ = writeln!(s, "    {}{ret} {}({ps}) {{\n{body}    }}", java_vis(m.vis, "public "), m.name);
        }
    }
    s.push_str("}\n");
    let mut path: PathBuf = t.package.split('.').filter(|p| !p.is_empty()).collect();
    path.push(format!("{}.java", t.name));
    (path, s)
}

// ---------------------------------------------------------------------------
// Python
// ---------------------------------------------------------------------------

/// A Python name for a member: private and protected ones start with an underscore.
fn py_name(name: &str, vis: char) -> String {
    if matches!(vis, '-' | '#') && !name.starts_with('_') {
        format!("_{name}")
    } else {
        name.to_string()
    }
}

fn py_default(ty: &str) -> &'static str {
    match ty.split(['[', ' ']).next().unwrap_or("") {
        "str" => "\"\"",
        "int" => "0",
        "float" => "0.0",
        "bool" => "False",
        "list" => "[]",
        "dict" => "{}",
        "set" => "set()",
        _ => "None",
    }
}

fn python(t: &Type, known: &HashMap<String, String>) -> (PathBuf, String) {
    let mut s = String::from("from __future__ import annotations\n\n");
    let mut std_imports = vec![];
    if t.kind == TypeKind::Abstract {
        std_imports.push("from abc import ABC");
    }
    if t.kind == TypeKind::Enum {
        std_imports.push("from enum import Enum, auto");
    }
    let mut typing = vec![];
    if t.kind == TypeKind::Interface {
        typing.push("Protocol");
    }
    let bases: Vec<String> = t.extends.iter().chain(&t.implements).cloned().collect();
    let refs = mentions(&member_types(t), known, &t.name);
    let type_only: Vec<&String> = refs.iter().filter(|r| !bases.contains(r)).collect();
    if !type_only.is_empty() {
        typing.push("TYPE_CHECKING");
    }
    for i in &std_imports {
        let _ = writeln!(s, "{i}");
    }
    if !typing.is_empty() {
        let _ = writeln!(s, "from typing import {}", typing.join(", "));
    }
    for b in bases.iter().filter(|b| known.contains_key(*b)) {
        let _ = writeln!(s, "from .{} import {b}", snake(b));
    }
    if !type_only.is_empty() {
        s.push_str("\nif TYPE_CHECKING:\n");
        for r in &type_only {
            let _ = writeln!(s, "    from .{} import {r}", snake(r));
        }
    }
    let mut parents = bases.clone();
    match t.kind {
        TypeKind::Abstract => parents.push("ABC".into()),
        TypeKind::Interface => parents.push("Protocol".into()),
        TypeKind::Enum => parents.push("Enum".into()),
        TypeKind::Class => {}
    }
    let _ = write!(s, "\n\nclass {}", t.name);
    if !parents.is_empty() {
        let _ = write!(s, "({})", parents.join(", "));
    }
    s.push_str(":\n");
    let mut empty = true;
    for l in &t.literals {
        let _ = writeln!(s, "    {l} = auto()");
        empty = false;
    }
    let ctor = t.methods.iter().find(|m| is_ctor(m, t));
    let param_list = |m: &Method| -> String {
        let mut v = vec!["self".to_string()];
        v.extend(m.params.iter().map(|(n, ty)| {
            let ty = convert(ty, Lang::Python);
            if ty.is_empty() { n.clone() } else { format!("{n}: {ty}") }
        }));
        v.join(", ")
    };
    if t.kind == TypeKind::Interface {
        for f in &t.fields {
            let ty = Some(convert(&f.ty, Lang::Python)).filter(|x| !x.is_empty()).unwrap_or_else(|| "object".into());
            let _ = writeln!(s, "    {}: {ty}", py_name(&f.name, f.vis));
            empty = false;
        }
    } else if !t.fields.is_empty() || ctor.is_some() {
        if !empty {
            s.push('\n');
        }
        let params = ctor.map_or("self".to_string(), param_list);
        let _ = writeln!(s, "    def __init__({params}) -> None:");
        if t.extends.iter().any(|b| known.contains_key(b)) {
            s.push_str("        super().__init__()\n");
        }
        for f in &t.fields {
            let ty = convert(&f.ty, Lang::Python);
            let name = py_name(&f.name, f.vis);
            let value = ctor.and_then(|c| c.params.iter().find(|p| p.0 == f.name || p.0 == name)).map(|p| p.0.clone());
            let value = value.unwrap_or_else(|| py_default(&ty).to_string());
            if ty.is_empty() {
                let _ = writeln!(s, "        self.{name} = {value}");
            } else {
                let _ = writeln!(s, "        self.{name}: {ty} = {value}");
            }
        }
        if t.fields.is_empty() {
            s.push_str("        pass\n");
        }
        empty = false;
    }
    for m in t.methods.iter().filter(|m| !is_ctor(m, t)) {
        if !empty {
            s.push('\n');
        }
        let ret = convert(&m.ret, Lang::Python);
        let ret = if ret.is_empty() { String::new() } else { format!(" -> {ret}") };
        let _ = writeln!(s, "    def {}({}){ret}:", py_name(&m.name, m.vis), param_list(m));
        if t.kind == TypeKind::Interface {
            s.push_str("        ...\n");
        } else {
            s.push_str("        # TODO\n        pass\n");
        }
        empty = false;
    }
    if empty {
        s.push_str("    pass\n");
    }
    (PathBuf::from(format!("{}.py", snake(&t.name))), s)
}

// ---------------------------------------------------------------------------
// TypeScript
// ---------------------------------------------------------------------------

fn ts_vis(v: char) -> &'static str {
    match v {
        '-' => "private ",
        '#' => "protected ",
        _ => "",
    }
}

fn typescript(t: &Type, known: &HashMap<String, String>) -> (PathBuf, String) {
    let mut s = String::new();
    let mut refs: Vec<&str> = member_types(t);
    refs.extend(t.extends.iter().map(String::as_str));
    refs.extend(t.implements.iter().map(String::as_str));
    let imports = mentions(&refs, known, &t.name);
    for r in &imports {
        let _ = writeln!(s, "import {{ {r} }} from \"./{r}\";");
    }
    if !imports.is_empty() {
        s.push('\n');
    }
    let keyword = match t.kind {
        TypeKind::Class => "class",
        TypeKind::Abstract => "abstract class",
        TypeKind::Interface => "interface",
        TypeKind::Enum => "enum",
    };
    let _ = write!(s, "export {keyword} {}", t.name);
    if t.kind == TypeKind::Interface {
        let all: Vec<String> = t.extends.iter().chain(&t.implements).cloned().collect();
        if !all.is_empty() {
            let _ = write!(s, " extends {}", all.join(", "));
        }
    } else if t.kind != TypeKind::Enum {
        if let Some(first) = t.extends.first() {
            let _ = write!(s, " extends {first}");
        }
        let implements: Vec<String> = t.implements.iter().chain(t.extends.iter().skip(1)).cloned().collect();
        if !implements.is_empty() {
            let _ = write!(s, " implements {}", implements.join(", "));
        }
    }
    s.push_str(" {\n");
    for l in &t.literals {
        let _ = writeln!(s, "  {l},");
    }
    let params = |m: &Method| -> String {
        m.params
            .iter()
            .map(|(n, ty)| format!("{n}: {}", Some(convert(ty, Lang::TypeScript)).filter(|x| !x.is_empty()).unwrap_or_else(|| "any".into())))
            .collect::<Vec<_>>()
            .join(", ")
    };
    for f in &t.fields {
        let ty = Some(convert(&f.ty, Lang::TypeScript)).filter(|x| !x.is_empty()).unwrap_or_else(|| "any".into());
        if t.kind == TypeKind::Interface {
            let _ = writeln!(s, "  {}: {ty};", f.name);
        } else {
            let _ = writeln!(s, "  {}{}!: {ty};", ts_vis(f.vis), f.name);
        }
    }
    for m in &t.methods {
        if t.kind != TypeKind::Interface && (!t.fields.is_empty() || !t.literals.is_empty() || !std::ptr::eq(m, &t.methods[0])) {
            s.push('\n');
        }
        if is_ctor(m, t) {
            let sup = if t.extends.is_empty() || t.kind == TypeKind::Interface { "" } else { "    super();\n" };
            let _ = writeln!(s, "  {}constructor({}) {{\n{sup}    // TODO\n  }}", ts_vis(m.vis), params(m));
            continue;
        }
        let ret = Some(convert(&m.ret, Lang::TypeScript)).filter(|x| !x.is_empty()).unwrap_or_else(|| "void".into());
        if t.kind == TypeKind::Interface {
            let _ = writeln!(s, "  {}({}): {ret};", m.name, params(m));
        } else {
            let body = if ret == "void" { "    // TODO\n" } else { "    throw new Error(\"Not implemented\");\n" };
            let _ = writeln!(s, "  {}{}({}): {ret} {{\n{body}  }}", ts_vis(m.vis), m.name, params(m));
        }
    }
    s.push_str("}\n");
    (PathBuf::from(format!("{}.ts", t.name)), s)
}
