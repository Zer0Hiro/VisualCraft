//! Reading Python declarations: classes, their methods, class-level and `self.` attributes.

use super::{simple_name, split_top, Field, Method, Type, TypeKind};
use std::collections::HashMap;

/// Logical lines with their indentation: comments and docstrings gone, bracketed and
/// backslash continuations joined.
fn logical_lines(src: &str) -> Vec<(usize, String)> {
    let c: Vec<char> = src.chars().collect();
    let mut out = vec![];
    let mut line = String::new();
    let mut indent: Option<usize> = None;
    let mut col = 0usize;
    let mut depth = 0i32;
    let mut i = 0;
    let flush = |line: &mut String, indent: &mut Option<usize>, out: &mut Vec<(usize, String)>| {
        let t = line.trim().to_string();
        if !t.is_empty() {
            out.push((indent.unwrap_or(0), t));
        }
        line.clear();
        *indent = None;
    };
    while i < c.len() {
        let ch = c[i];
        if indent.is_none() && depth == 0 {
            match ch {
                ' ' => {
                    col += 1;
                    i += 1;
                    continue;
                }
                '\t' => {
                    col = (col / 8 + 1) * 8;
                    i += 1;
                    continue;
                }
                '\n' | '\r' => {
                    col = 0;
                    i += 1;
                    continue;
                }
                _ => indent = Some(col),
            }
        }
        match ch {
            '#' => {
                while i < c.len() && c[i] != '\n' {
                    i += 1;
                }
            }
            '\\' if c.get(i + 1) == Some(&'\n') => {
                line.push(' ');
                i += 2;
            }
            '\n' => {
                if depth > 0 {
                    line.push(' ');
                } else {
                    flush(&mut line, &mut indent, &mut out);
                    col = 0;
                }
                i += 1;
            }
            '"' | '\'' => {
                let triple = c.get(i + 1) == Some(&ch) && c.get(i + 2) == Some(&ch);
                if triple {
                    i += 3;
                    while i < c.len() && !(c[i] == ch && c.get(i + 1) == Some(&ch) && c.get(i + 2) == Some(&ch)) {
                        i += if c[i] == '\\' { 2 } else { 1 };
                    }
                    i += 3;
                    line.push_str("\"\"");
                } else {
                    let s = i;
                    i += 1;
                    while i < c.len() && c[i] != ch && c[i] != '\n' {
                        i += if c[i] == '\\' { 2 } else { 1 };
                    }
                    i += 1;
                    line.extend(c[s..i.min(c.len())].iter());
                }
            }
            '(' | '[' | '{' => {
                depth += 1;
                line.push(ch);
                i += 1;
            }
            ')' | ']' | '}' => {
                depth = (depth - 1).max(0);
                line.push(ch);
                i += 1;
            }
            _ => {
                line.push(ch);
                i += 1;
            }
        }
    }
    flush(&mut line, &mut indent, &mut out);
    out
}

enum Ctx {
    Class { indent: usize, idx: usize },
    /// A function; `class` is the type it's a method of, and `params` its annotated parameters.
    Def { indent: usize, class: Option<usize>, params: HashMap<String, String> },
}

impl Ctx {
    fn indent(&self) -> usize {
        match self {
            Ctx::Class { indent, .. } | Ctx::Def { indent, .. } => *indent,
        }
    }
}

fn ident(s: &str) -> bool {
    let mut ch = s.chars();
    ch.next().is_some_and(|c| c.is_alphabetic() || c == '_') && ch.all(|c| c.is_alphanumeric() || c == '_')
}

/// `__x` is private, `_x` protected, `__dunder__` and anything else public.
fn visibility(name: &str) -> char {
    if name.starts_with("__") && !name.ends_with("__") {
        '-'
    } else if name.starts_with('_') && !name.starts_with("__") {
        '#'
    } else {
        '+'
    }
}

const ENUM_BASES: &[&str] = &["Enum", "IntEnum", "StrEnum", "Flag", "IntFlag"];
const IGNORED_BASES: &[&str] = &["object", "Generic", "NamedTuple", "TypedDict", "ABC", "Protocol", "Exception"];

pub fn parse(src: &str) -> Vec<Type> {
    let mut out: Vec<Type> = vec![];
    let mut stack: Vec<Ctx> = vec![];
    let mut decorators: Vec<String> = vec![];
    // Methods marked @abstractmethod, by type.
    let mut abstract_methods: Vec<usize> = vec![];
    for (indent, line) in logical_lines(src) {
        while stack.last().is_some_and(|c| c.indent() >= indent) {
            stack.pop();
        }
        if let Some(d) = line.strip_prefix('@') {
            decorators.push(d.trim().to_string());
            continue;
        }
        let decos = std::mem::take(&mut decorators);
        if let Some(rest) = line.strip_prefix("class ") {
            let name: String = rest.chars().take_while(|c| c.is_alphanumeric() || *c == '_').collect();
            if name.is_empty() {
                continue;
            }
            let mut ty = Type { name, ..Default::default() };
            if let (Some(o), Some(c)) = (rest.find('('), rest.rfind(')')) {
                for base in split_top(&rest[o + 1..c.max(o + 1)]) {
                    if base.contains('=') {
                        if base.replace(' ', "").contains("metaclass=ABCMeta") || base.contains("abc.ABCMeta") {
                            ty.kind = TypeKind::Abstract;
                        }
                        continue;
                    }
                    let b = simple_name(&base);
                    if ENUM_BASES.contains(&b.as_str()) {
                        ty.kind = TypeKind::Enum;
                    } else if b == "Protocol" {
                        ty.kind = TypeKind::Interface;
                    } else if b == "ABC" && ty.kind == TypeKind::Class {
                        ty.kind = TypeKind::Abstract;
                    }
                    if !b.is_empty() && !IGNORED_BASES.contains(&b.as_str()) && !ENUM_BASES.contains(&b.as_str()) {
                        ty.extends.push(b);
                    }
                }
            }
            out.push(ty);
            stack.push(Ctx::Class { indent, idx: out.len() - 1 });
            continue;
        }
        let def = line.strip_prefix("def ").or_else(|| line.strip_prefix("async def "));
        if let Some(rest) = def {
            let class = match stack.last() {
                Some(Ctx::Class { idx, .. }) => Some(*idx),
                _ => None,
            };
            let mut params = HashMap::new();
            if let Some(idx) = class {
                if let Some((m, ps)) = method(rest, &out[idx].name, &decos) {
                    for (n, t) in &ps {
                        params.insert(n.clone(), t.clone());
                    }
                    let t = &mut out[idx];
                    if decos.iter().any(|d| d.ends_with("abstractmethod")) {
                        abstract_methods.push(idx);
                    }
                    if decos.iter().any(|d| d == "property" || d.ends_with(".cached_property") || d == "cached_property") {
                        if !t.fields.iter().any(|f| f.name == m.name) {
                            t.fields.push(Field { vis: m.vis, name: m.name, ty: m.ret });
                        }
                    } else if !decos.iter().any(|d| d.ends_with(".setter") || d.ends_with(".deleter") || d.ends_with("overload"))
                        && !t.methods.iter().any(|x| x.name == m.name)
                        // A constructor without parameters says nothing worth drawing.
                        && !(m.name == t.name && m.params.is_empty())
                    {
                        t.methods.push(m);
                    }
                }
            }
            stack.push(Ctx::Def { indent, class, params });
            continue;
        }
        match stack.last() {
            Some(Ctx::Class { idx, .. }) => class_statement(&line, &mut out[*idx]),
            _ => {
                // `self.x = ...` inside a method (or a function nested in one).
                let found = stack.iter().rev().find_map(|c| match c {
                    Ctx::Def { class: Some(idx), params, .. } => Some((*idx, params)),
                    _ => None,
                });
                if let Some((idx, params)) = found {
                    if let Some(f) = self_attribute(&line, params) {
                        let t = &mut out[idx];
                        match t.fields.iter_mut().find(|x| x.name == f.name) {
                            Some(old) if old.ty.is_empty() => old.ty = f.ty,
                            Some(_) => {}
                            None => t.fields.push(f),
                        }
                    }
                }
            }
        }
    }
    for idx in abstract_methods {
        if out[idx].kind == TypeKind::Class {
            out[idx].kind = TypeKind::Abstract;
        }
    }
    out
}

/// `name(self, a: int, b: "Book" = None) -> Loan:` as an operation.
fn method(rest: &str, class: &str, decos: &[String]) -> Option<(Method, Vec<(String, String)>)> {
    let open = rest.find('(')?;
    let name = rest[..open].trim().to_string();
    let close = matching(rest, open)?;
    let staticm = decos.iter().any(|d| d == "staticmethod");
    let mut params = vec![];
    for (i, p) in split_top(&rest[open + 1..close]).into_iter().enumerate() {
        let p = p.trim_start_matches('*').trim();
        if p.is_empty() || p == "/" || (i == 0 && !staticm && (p == "self" || p == "cls")) {
            continue;
        }
        let p = p.split('=').next().unwrap_or("").trim();
        let (n, t) = match p.split_once(':') {
            Some((n, t)) => (n.trim(), t.trim().trim_matches(['"', '\''])),
            None => (p, ""),
        };
        params.push((n.to_string(), t.to_string()));
    }
    let after = rest[close + 1..].trim();
    let ret = after.strip_prefix("->").map(|r| r.trim_end_matches(':').trim().trim_matches(['"', '\'']).to_string()).unwrap_or_default();
    if name.starts_with("__") && name.ends_with("__") && name != "__init__" {
        return None;
    }
    let m = if name == "__init__" {
        Method { vis: '+', name: class.to_string(), params: params.clone(), ret: String::new() }
    } else {
        Method { vis: visibility(&name), name, params: params.clone(), ret }
    };
    Some((m, params))
}

/// The index of the bracket closing the one at `open`.
fn matching(s: &str, open: usize) -> Option<usize> {
    let mut depth = 0;
    for (i, c) in s.char_indices().skip_while(|(i, _)| *i < open) {
        match c {
            '(' | '[' | '{' => depth += 1,
            ')' | ']' | '}' => {
                depth -= 1;
                if depth == 0 {
                    return Some(i);
                }
            }
            _ => {}
        }
    }
    None
}

/// `NAME: T = v`, `NAME: T` or `NAME = v` directly in a class body.
fn class_statement(line: &str, t: &mut Type) {
    let Some((target, ty, value)) = assignment(line) else { return };
    if !ident(target) {
        return;
    }
    if t.kind == TypeKind::Enum {
        if !target.starts_with('_') && value.is_some() {
            t.literals.push(target.to_string());
        }
        return;
    }
    if t.fields.iter().any(|f| f.name == target) {
        return;
    }
    let ty = ty.map(|s| s.trim_matches(['"', '\'']).to_string()).or_else(|| value.map(|v| infer(v, &HashMap::new()))).unwrap_or_default();
    t.fields.push(Field { vis: visibility(target), name: target.to_string(), ty });
}

/// `self.x: T = v` or `self.x = v` inside a method.
fn self_attribute(line: &str, params: &HashMap<String, String>) -> Option<Field> {
    let rest = line.strip_prefix("self.")?;
    let (target, ty, value) = assignment(rest)?;
    if !ident(target) {
        return None;
    }
    let ty = ty.map(|s| s.trim_matches(['"', '\'']).to_string()).or_else(|| value.map(|v| infer(v, params))).unwrap_or_default();
    Some(Field { vis: visibility(target), name: target.to_string(), ty })
}

/// (target, annotation, value) of an assignment or annotation line.
fn assignment(line: &str) -> Option<(&str, Option<&str>, Option<&str>)> {
    let bytes = line.as_bytes();
    let mut depth = 0;
    let mut colon = None;
    for (i, &b) in bytes.iter().enumerate() {
        match b {
            b'(' | b'[' | b'{' => depth += 1,
            b')' | b']' | b'}' => depth -= 1,
            b':' if depth == 0 && colon.is_none() => colon = Some(i),
            b'=' if depth == 0 => {
                let prev = if i > 0 { bytes[i - 1] } else { b' ' };
                let next = bytes.get(i + 1).copied().unwrap_or(b' ');
                if next == b'=' || matches!(prev, b'=' | b'!' | b'<' | b'>' | b'+' | b'-' | b'*' | b'/' | b'%' | b'&' | b'|' | b'^' | b':') {
                    return None;
                }
                return Some(match colon {
                    Some(c) => (line[..c].trim(), Some(line[c + 1..i].trim()), Some(line[i + 1..].trim())),
                    None => (line[..i].trim(), None, Some(line[i + 1..].trim())),
                });
            }
            _ => {}
        }
    }
    colon.map(|c| (line[..c].trim(), Some(line[c + 1..].trim()), None))
}

/// A type guessed from a value: `Book(...)`, `[]`, `"text"`, `0`, or an annotated parameter.
fn infer(v: &str, params: &HashMap<String, String>) -> String {
    let v = v.trim();
    if let Some(t) = params.get(v) {
        return t.clone();
    }
    if v.starts_with('[') || v.starts_with("list(") {
        return "list".into();
    }
    if v.starts_with('{') || v.starts_with("dict(") {
        return "dict".into();
    }
    if v.starts_with("set(") {
        return "set".into();
    }
    if v.starts_with('"') || v.starts_with('\'') || v.starts_with("f\"") || v.starts_with("f'") {
        return "str".into();
    }
    if v == "True" || v == "False" {
        return "bool".into();
    }
    if v.parse::<i64>().is_ok() {
        return "int".into();
    }
    if v.parse::<f64>().is_ok() {
        return "float".into();
    }
    if let Some(open) = v.find('(') {
        let callee = simple_name(&v[..open]);
        if callee.chars().next().is_some_and(char::is_uppercase) && ident(&callee) {
            return callee;
        }
    }
    String::new()
}
