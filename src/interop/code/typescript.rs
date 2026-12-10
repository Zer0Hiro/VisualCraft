//! Reading TypeScript declarations: classes, interfaces and enums.

use super::lex::{join, lex, skip_annotation, skip_balanced, split_commas, type_list, Kind, Tok};
use super::{Field, Method, Type, TypeKind};

const MODIFIERS: &[&str] = &[
    "public", "private", "protected", "static", "readonly", "abstract", "declare", "override", "async", "accessor", "get", "set",
];

pub fn parse(src: &str) -> Vec<Type> {
    let t = lex(src, true);
    let mut out = vec![];
    let mut i = 0;
    let mut abstract_next = false;
    while i < t.len() {
        let k = &t[i];
        if k.is("@") {
            i = skip_annotation(&t, i);
            continue;
        }
        if k.is("abstract") {
            abstract_next = true;
            i += 1;
            continue;
        }
        let keyword = k.ident() && matches!(k.text.as_str(), "class" | "interface" | "enum");
        let after_dot = i > 0 && t[i - 1].is(".");
        if keyword && !after_dot && t.get(i + 1).is_some_and(Tok::ident) && !t[i + 1].is("extends") && !t[i + 1].is("implements") {
            i = declaration(&t, i, abstract_next, &mut out);
            abstract_next = false;
            continue;
        }
        if (k.is("namespace") || k.is("module")) && t.get(i + 1).is_some_and(|n| n.ident() || n.kind == Kind::Str) {
            // Step inside: its declarations count as top level.
            while i < t.len() && !t[i].is("{") && !t[i].is(";") {
                i += 1;
            }
            i += 1;
            continue;
        }
        if k.is("{") || k.is("(") || k.is("[") {
            i = skip_balanced(&t, i);
        } else {
            i += 1;
        }
        if !matches!(k.text.as_str(), "export" | "default" | "declare") {
            abstract_next = false;
        }
    }
    out
}

/// A class, interface or enum starting at its keyword; returns where it ends.
fn declaration(t: &[Tok], mut i: usize, is_abstract: bool, out: &mut Vec<Type>) -> usize {
    let keyword = t[i].text.clone();
    let kind = match keyword.as_str() {
        "interface" => TypeKind::Interface,
        "enum" => TypeKind::Enum,
        _ if is_abstract => TypeKind::Abstract,
        _ => TypeKind::Class,
    };
    let mut ty = Type { name: t[i + 1].text.clone(), kind, ..Default::default() };
    i += 2;
    if i < t.len() && t[i].is("<") {
        i = skip_balanced(t, i);
    }
    let stops = ["{", "extends", "implements", ";"];
    while i < t.len() && !t[i].is("{") && !t[i].is(";") {
        if t[i].is("extends") {
            let (names, j) = type_list(t, i + 1, &stops);
            ty.extends.extend(names);
            i = j;
        } else if t[i].is("implements") {
            let (names, j) = type_list(t, i + 1, &stops);
            ty.implements.extend(names);
            i = j;
        } else {
            i += 1;
        }
    }
    if i >= t.len() || !t[i].is("{") {
        out.push(ty);
        return i + 1;
    }
    let end = skip_balanced(t, i);
    let inner = &t[i + 1..end.saturating_sub(1).max(i + 1)];
    if kind == TypeKind::Enum {
        for part in split_commas(inner) {
            if let Some(k) = part.first().filter(|k| k.ident() || k.kind == Kind::Str) {
                ty.literals.push(k.text.clone());
            }
        }
    } else {
        members(inner, &mut ty);
    }
    out.push(ty);
    end
}

/// Whether a line break before `next` (after `prev`) ends a member, the way semicolon
/// insertion would.
fn ends_line(prev: &Tok, next: &Tok) -> bool {
    const OPEN_END: &[&str] = &["=", ":", ",", "|", "&", "(", "<", "=>", "?", ".", "+", "-", "*", "/", "[", "{"];
    const CONTINUE: &[&str] = &["|", "&", ".", "?", ":", "=", "=>", ")", "]", "}", ">", ",", "+", "-", "*", "/", "{"];
    next.nl && !(prev.kind == Kind::Punct && OPEN_END.contains(&prev.text.as_str())) && !(next.kind == Kind::Punct && CONTINUE.contains(&next.text.as_str()))
}

/// Index of the end of an expression or type starting at `i`: a top-level `;`, `,` or the end
/// of the line, or one of `stops`.
fn expression_end(t: &[Tok], mut i: usize, stops: &[&str]) -> usize {
    let start = i;
    while i < t.len() {
        let k = &t[i];
        if i > start && ends_line(&t[i - 1], k) {
            return i;
        }
        if k.is(";") || k.is(",") || stops.iter().any(|s| k.is(s)) {
            return i;
        }
        if k.is("(") || k.is("[") || k.is("{") || k.is("<") {
            i = skip_balanced(t, i);
            continue;
        }
        i += 1;
    }
    i
}

fn members(t: &[Tok], ty: &mut Type) {
    let mut i = 0;
    while i < t.len() {
        if t[i].is(";") || t[i].is(",") {
            i += 1;
            continue;
        }
        let start = i;
        let mut mods: Vec<String> = vec![];
        loop {
            if i < t.len() && t[i].is("@") {
                i = skip_annotation(t, i);
                continue;
            }
            let modifier = t.get(i).is_some_and(|k| k.ident() && MODIFIERS.contains(&k.text.as_str()));
            let named_next = t.get(i + 1).is_some_and(|n| (n.ident() || n.kind == Kind::Str || n.is("[") || n.is("*")) && !n.nl);
            if modifier && named_next {
                mods.push(t[i].text.clone());
                i += 1;
            } else {
                break;
            }
        }
        if i < t.len() && t[i].is("*") {
            i += 1;
        }
        let Some(k) = t.get(i) else { break };
        if k.is("[") || !(k.ident() || k.kind == Kind::Str || k.kind == Kind::Num) {
            // Index signature or something unexpected: skip it.
            i = expression_end(t, i.max(start), &[]).max(start + 1);
            continue;
        }
        let name = k.text.clone();
        i += 1;
        while i < t.len() && (t[i].is("?") || t[i].is("!")) {
            i += 1;
        }
        let vis = visibility(&mods, &name);
        let name = name.trim_start_matches('#').to_string();
        let accessor = mods.iter().any(|m| m == "get" || m == "set");
        if i < t.len() && (t[i].is("(") || t[i].is("<")) {
            if t[i].is("<") {
                i = skip_balanced(t, i);
            }
            if i >= t.len() || !t[i].is("(") {
                continue;
            }
            let close = skip_balanced(t, i);
            let raw = &t[i + 1..close.saturating_sub(1).max(i + 1)];
            let params = params(raw, if name == "constructor" { Some(ty) } else { None });
            i = close;
            let mut ret = String::new();
            if i < t.len() && t[i].is(":") {
                let s = i + 1;
                let e = return_type_end(t, s);
                ret = join(&t[s..e]);
                i = e;
            }
            if i < t.len() && t[i].is("{") {
                i = skip_balanced(t, i);
            }
            if accessor {
                if mods.iter().any(|m| m == "get") && !ty.fields.iter().any(|f| f.name == name) {
                    ty.fields.push(Field { vis, name, ty: ret });
                }
                continue;
            }
            if name == "constructor" {
                let n = ty.name.clone();
                ty.methods.push(Method { vis, name: n, params, ret: String::new() });
            } else if !ty.methods.iter().any(|m| m.name == name) {
                ty.methods.push(Method { vis, name, params, ret });
            }
            continue;
        }
        let mut field_ty = String::new();
        if i < t.len() && t[i].is(":") {
            let e = expression_end(t, i + 1, &["="]);
            field_ty = join(&t[i + 1..e]);
            i = e;
        }
        if i < t.len() && t[i].is("=") {
            let e = expression_end(t, i + 1, &[]);
            if field_ty.is_empty() {
                field_ty = infer(&t[i + 1..e]);
            }
            i = e;
        }
        if i == start {
            i += 1;
        }
        ty.fields.push(Field { vis, name, ty: field_ty });
    }
}

/// Where a method's return type ends: at its body, or the end of the signature.
fn return_type_end(t: &[Tok], mut i: usize) -> usize {
    let start = i;
    while i < t.len() {
        let k = &t[i];
        if i > start && ends_line(&t[i - 1], k) && !k.is("{") {
            return i;
        }
        if k.is(";") || k.is(",") {
            return i;
        }
        if k.is("{") {
            let open = i == start || t[i - 1].is("|") || t[i - 1].is("&") || t[i - 1].is("<") || t[i - 1].is("=>");
            if !open {
                return i;
            }
            i = skip_balanced(t, i);
            continue;
        }
        if k.is("(") || k.is("[") || k.is("<") {
            i = skip_balanced(t, i);
            continue;
        }
        i += 1;
    }
    i
}

/// `new Book(...)` → Book.
fn infer(t: &[Tok]) -> String {
    match t {
        [n, name, ..] if n.is("new") && name.ident() => name.text.clone(),
        [s, ..] if s.kind == Kind::Str => "string".into(),
        [n] if n.kind == Kind::Num => "number".into(),
        [b] if b.is("true") || b.is("false") => "boolean".into(),
        [o, ..] if o.is("[") => "any[]".into(),
        _ => String::new(),
    }
}

fn visibility(mods: &[String], name: &str) -> char {
    if name.starts_with('#') || mods.iter().any(|m| m == "private") {
        '-'
    } else if mods.iter().any(|m| m == "protected") {
        '#'
    } else {
        '+'
    }
}

/// Parameters; a constructor's `private x: T` ones also become fields of `owner`.
fn params(t: &[Tok], mut owner: Option<&mut Type>) -> Vec<(String, String)> {
    let mut out = vec![];
    for (n, p) in split_commas(t).into_iter().enumerate() {
        let mut i = 0;
        let mut mods = vec![];
        while i < p.len() {
            if p[i].is("@") {
                i = skip_annotation(p, i);
            } else if p[i].ident() && matches!(p[i].text.as_str(), "public" | "private" | "protected" | "readonly" | "override") && p.get(i + 1).is_some_and(Tok::ident) {
                mods.push(p[i].text.clone());
                i += 1;
            } else {
                break;
            }
        }
        if i < p.len() && p[i].is("...") {
            i += 1;
        }
        let Some(first) = p.get(i) else { continue };
        let name = if first.ident() {
            first.text.clone()
        } else {
            format!("arg{n}")
        };
        if name == "this" {
            continue;
        }
        let mut j = if first.ident() { i + 1 } else { skip_balanced(p, i) };
        if j < p.len() && p[j].is("?") {
            j += 1;
        }
        let ty = if j < p.len() && p[j].is(":") {
            let e = p[j + 1..].iter().position(|k| k.is("=")).map_or(p.len(), |e| j + 1 + e);
            join(&p[j + 1..e])
        } else {
            String::new()
        };
        if !mods.is_empty() {
            if let Some(o) = owner.as_deref_mut() {
                o.fields.push(Field { vis: visibility(&mods, &name), name: name.clone(), ty: ty.clone() });
            }
        }
        out.push((name, ty));
    }
    out
}
