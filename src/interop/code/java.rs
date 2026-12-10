//! Reading Java declarations.

use super::lex::{join, lex, skip_annotation, skip_balanced, split_commas, type_list, Tok};
use super::{Field, Method, Type, TypeKind};

const MODIFIERS: &[&str] = &[
    "public", "private", "protected", "static", "final", "abstract", "native", "synchronized", "transient", "volatile", "strictfp",
    "default", "sealed",
];

pub fn parse(src: &str) -> Vec<Type> {
    let t = lex(src, false);
    let mut p = Parser { t: &t, i: 0, out: vec![], package: String::new() };
    p.top();
    p.out
}

struct Parser<'a> {
    t: &'a [Tok],
    i: usize,
    out: Vec<Type>,
    package: String,
}

fn type_keyword(t: &Tok) -> bool {
    matches!(t.text.as_str(), "class" | "interface" | "enum" | "record") && t.ident()
}

impl Parser<'_> {
    fn at(&self, s: &str) -> bool {
        self.t.get(self.i).is_some_and(|k| k.is(s))
    }

    fn top(&mut self) {
        while self.i < self.t.len() {
            if self.at("package") {
                let s = self.i + 1;
                while self.i < self.t.len() && !self.at(";") {
                    self.i += 1;
                }
                self.package = self.t[s..self.i].iter().map(|k| k.text.as_str()).collect();
                self.i += 1;
                continue;
            }
            if self.at("import") {
                while self.i < self.t.len() && !self.at(";") {
                    self.i += 1;
                }
                self.i += 1;
                continue;
            }
            let mods = self.modifiers();
            if self.declaration(&mods) {
                continue;
            }
            if self.at("{") {
                self.i = skip_balanced(self.t, self.i);
            } else if mods.is_empty() {
                self.i += 1;
            }
        }
    }

    /// Modifiers and annotations before a declaration.
    fn modifiers(&mut self) -> Vec<String> {
        let mut mods = vec![];
        while let Some(k) = self.t.get(self.i) {
            if k.is("@") && !self.t.get(self.i + 1).is_some_and(|n| n.is("interface")) {
                self.i = skip_annotation(self.t, self.i);
            } else if k.ident() && MODIFIERS.contains(&k.text.as_str()) {
                mods.push(k.text.clone());
                self.i += 1;
            } else if k.is("non") && self.t.get(self.i + 1).is_some_and(|n| n.is("-")) {
                self.i += 3; // non-sealed
            } else {
                break;
            }
        }
        mods
    }

    /// A class, interface, enum or record at `i`; false when there isn't one.
    fn declaration(&mut self, mods: &[String]) -> bool {
        let Some(k) = self.t.get(self.i) else { return false };
        if k.is("@") {
            // An annotation type: nothing for a class diagram.
            self.i += 2;
            while self.i < self.t.len() && !self.at("{") {
                self.i += 1;
            }
            self.i = skip_balanced(self.t, self.i);
            return true;
        }
        if !type_keyword(k) || !self.t.get(self.i + 1).is_some_and(Tok::ident) {
            return false;
        }
        let keyword = k.text.clone();
        let name = self.t[self.i + 1].text.clone();
        self.i += 2;
        let kind = match keyword.as_str() {
            "interface" => TypeKind::Interface,
            "enum" => TypeKind::Enum,
            _ if mods.iter().any(|m| m == "abstract") => TypeKind::Abstract,
            _ => TypeKind::Class,
        };
        let mut ty = Type { name, kind, package: self.package.clone(), ..Default::default() };
        if self.at("<") {
            self.i = skip_balanced(self.t, self.i);
        }
        if keyword == "record" && self.at("(") {
            let end = skip_balanced(self.t, self.i);
            for (name, t) in params(&self.t[self.i + 1..end - 1]) {
                ty.fields.push(Field { vis: '-', name, ty: t });
            }
            self.i = end;
        }
        while self.i < self.t.len() && !self.at("{") && !self.at(";") {
            let stops = ["{", "implements", "extends", "permits", ";"];
            if self.at("extends") {
                let (names, j) = type_list(self.t, self.i + 1, &stops);
                ty.extends.extend(names);
                self.i = j;
            } else if self.at("implements") {
                let (names, j) = type_list(self.t, self.i + 1, &stops);
                ty.implements.extend(names);
                self.i = j;
            } else if self.at("permits") {
                self.i = type_list(self.t, self.i + 1, &stops).1;
            } else {
                self.i += 1;
            }
        }
        if self.at("{") {
            let idx = self.out.len();
            self.out.push(ty);
            let mut ty = std::mem::take(&mut self.out[idx]);
            self.body(&mut ty);
            self.out[idx] = ty;
        } else {
            self.i += 1;
            self.out.push(ty);
        }
        true
    }

    /// A type's members, from its `{` to just past its `}`.
    fn body(&mut self, ty: &mut Type) {
        self.i += 1;
        let interface = ty.kind == TypeKind::Interface;
        if ty.kind == TypeKind::Enum {
            self.enum_constants(ty);
        }
        while self.i < self.t.len() {
            if self.at("}") {
                self.i += 1;
                return;
            }
            if self.at(";") {
                self.i += 1;
                continue;
            }
            let start = self.i;
            let mods = self.modifiers();
            if self.at("{") {
                self.i = skip_balanced(self.t, self.i);
                continue;
            }
            if self.declaration(&mods) {
                continue;
            }
            if self.at("<") {
                self.i = skip_balanced(self.t, self.i);
            }
            let vis = visibility(&mods, interface);
            let s = self.i;
            while self.i < self.t.len() && !["(", "=", ";", "{", "}"].iter().any(|x| self.at(x)) {
                self.i += if self.at("<") { skip_balanced(self.t, self.i) - self.i } else { 1 };
            }
            let head = &self.t[s..self.i];
            if self.at("(") {
                let end = skip_balanced(self.t, self.i);
                let ps = params(&self.t[self.i + 1..end.saturating_sub(1).max(self.i + 1)]);
                self.i = end;
                while self.i < self.t.len() && !self.at("{") && !self.at(";") && !self.at("}") {
                    self.i += 1;
                }
                if self.at("{") {
                    self.i = skip_balanced(self.t, self.i);
                } else if self.at(";") {
                    self.i += 1;
                }
                let Some(name) = head.last().filter(|k| k.ident()) else { continue };
                let ret = join(&head[..head.len() - 1]);
                let ret = if ret.is_empty() && name.text == ty.name { String::new() } else { ret };
                ty.methods.push(Method { vis, name: name.text.clone(), params: ps, ret });
            } else if self.at("=") || self.at(";") {
                let mut depth = 0;
                while self.i < self.t.len() {
                    let k = &self.t[self.i];
                    if k.is("(") || k.is("[") || k.is("{") {
                        depth += 1;
                    } else if k.is(")") || k.is("]") || k.is("}") {
                        if depth == 0 {
                            break;
                        }
                        depth -= 1;
                    } else if k.is(";") && depth == 0 {
                        break;
                    }
                    self.i += 1;
                }
                let decl = &self.t[s..self.i];
                self.i += 1;
                fields(decl, vis, ty);
            } else if self.i == start {
                self.i += 1;
            }
        }
    }

    fn enum_constants(&mut self, ty: &mut Type) {
        while self.i < self.t.len() {
            while self.at("@") {
                self.i = skip_annotation(self.t, self.i);
            }
            let Some(k) = self.t.get(self.i) else { return };
            if k.is(";") {
                self.i += 1;
                return;
            }
            if k.is("}") {
                return;
            }
            if k.ident() {
                ty.literals.push(k.text.clone());
                self.i += 1;
                if self.at("(") {
                    self.i = skip_balanced(self.t, self.i);
                }
                if self.at("{") {
                    self.i = skip_balanced(self.t, self.i);
                }
                continue;
            }
            self.i += 1;
        }
    }
}

fn visibility(mods: &[String], interface: bool) -> char {
    if mods.iter().any(|m| m == "public") || interface {
        '+'
    } else if mods.iter().any(|m| m == "private") {
        '-'
    } else if mods.iter().any(|m| m == "protected") {
        '#'
    } else {
        '~'
    }
}

/// `int a, b[] = {1}, c` → fields a, b and c.
fn fields(decl: &[Tok], vis: char, ty: &mut Type) {
    let mut first_type = String::new();
    for (n, part) in split_declarators(decl).into_iter().enumerate() {
        let before_eq = part.iter().position(|k| k.is("=")).map_or(part, |e| &part[..e]);
        let mut toks = before_eq;
        let mut dims = String::new();
        while toks.len() >= 2 && toks[toks.len() - 1].is("]") && toks[toks.len() - 2].is("[") {
            dims.push_str("[]");
            toks = &toks[..toks.len() - 2];
        }
        let Some(name) = toks.last().filter(|k| k.ident()) else { continue };
        if n == 0 {
            first_type = join(&toks[..toks.len() - 1]);
        }
        if first_type.is_empty() {
            continue;
        }
        ty.fields.push(Field { vis, name: name.text.clone(), ty: format!("{first_type}{dims}") });
    }
}

/// Declarators split at commas that aren't inside generics (before `=`) or brackets.
fn split_declarators(t: &[Tok]) -> Vec<&[Tok]> {
    let mut out = vec![];
    let (mut depth, mut angle, mut start, mut init) = (0i32, 0i32, 0, false);
    for (i, k) in t.iter().enumerate() {
        match k.text.as_str() {
            "(" | "[" | "{" => depth += 1,
            ")" | "]" | "}" => depth -= 1,
            "<" if !init => angle += 1,
            ">" if !init => angle -= 1,
            "=" if depth == 0 => init = true,
            "," if depth == 0 && angle <= 0 => {
                out.push(&t[start..i]);
                start = i + 1;
                init = false;
            }
            _ => {}
        }
    }
    out.push(&t[start..]);
    out
}

/// Parameters: `@NotNull final String name, int... xs`.
fn params(t: &[Tok]) -> Vec<(String, String)> {
    split_commas(t)
        .into_iter()
        .filter_map(|p| {
            let mut i = 0;
            while i < p.len() && (p[i].is("@") || p[i].is("final")) {
                i = if p[i].is("@") { skip_annotation(p, i) } else { i + 1 };
            }
            let p = &p[i.min(p.len())..];
            let name = p.last().filter(|k| k.ident())?;
            let ty = join(&p[..p.len() - 1]);
            (!ty.is_empty() && name.text != "this").then(|| (name.text.clone(), ty))
        })
        .collect()
}
