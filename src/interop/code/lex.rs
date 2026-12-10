//! A tokenizer for brace languages (Java, TypeScript): comments dropped, strings kept as single
//! tokens, and each token knows whether a line break came before it.

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    Ident,
    Punct,
    Str,
    Num,
}

#[derive(Clone, Debug)]
pub struct Tok {
    pub text: String,
    pub kind: Kind,
    /// A line break came before this token.
    pub nl: bool,
}

impl Tok {
    pub fn is(&self, s: &str) -> bool {
        self.text == s && self.kind != Kind::Str
    }
    pub fn ident(&self) -> bool {
        self.kind == Kind::Ident
    }
}

/// Tokens of `src`. `regex` turns on JavaScript regular-expression literals.
pub fn lex(src: &str, regex: bool) -> Vec<Tok> {
    let c: Vec<char> = src.chars().collect();
    let mut out: Vec<Tok> = vec![];
    let mut i = 0;
    let mut nl = true;
    let push = |out: &mut Vec<Tok>, text: String, kind: Kind, nl: &mut bool| {
        out.push(Tok { text, kind, nl: *nl });
        *nl = false;
    };
    while i < c.len() {
        let ch = c[i];
        if ch == '\n' {
            nl = true;
            i += 1;
        } else if ch.is_whitespace() {
            i += 1;
        } else if ch == '/' && c.get(i + 1) == Some(&'/') {
            while i < c.len() && c[i] != '\n' {
                i += 1;
            }
        } else if ch == '/' && c.get(i + 1) == Some(&'*') {
            i += 2;
            while i < c.len() && !(c[i] == '*' && c.get(i + 1) == Some(&'/')) {
                if c[i] == '\n' {
                    nl = true;
                }
                i += 1;
            }
            i += 2;
        } else if ch == '"' && c.get(i + 1) == Some(&'"') && c.get(i + 2) == Some(&'"') {
            // Java text block.
            let s = i + 3;
            i = s;
            while i < c.len() && !(c[i] == '"' && c.get(i + 1) == Some(&'"') && c.get(i + 2) == Some(&'"')) {
                i += if c[i] == '\\' { 2 } else { 1 };
            }
            let text: String = c[s..i.min(c.len())].iter().collect();
            i += 3;
            push(&mut out, text, Kind::Str, &mut nl);
        } else if ch == '"' || ch == '\'' || ch == '`' {
            let s = i + 1;
            i += 1;
            let mut braces = 0;
            while i < c.len() {
                if c[i] == '\\' {
                    i += 2;
                    continue;
                }
                if ch == '`' && c[i] == '$' && c.get(i + 1) == Some(&'{') {
                    braces += 1;
                    i += 2;
                    continue;
                }
                if ch == '`' && braces > 0 {
                    match c[i] {
                        '{' => braces += 1,
                        '}' => braces -= 1,
                        _ => {}
                    }
                    i += 1;
                    continue;
                }
                if c[i] == ch || (ch != '`' && c[i] == '\n') {
                    break;
                }
                i += 1;
            }
            let text: String = c[s..i.min(c.len())].iter().collect();
            i += 1;
            push(&mut out, text, Kind::Str, &mut nl);
        } else if regex && ch == '/' && regex_allowed(out.last()) {
            let s = i;
            i += 1;
            let mut class = false;
            while i < c.len() && c[i] != '\n' {
                match c[i] {
                    '\\' => i += 1,
                    '[' => class = true,
                    ']' => class = false,
                    '/' if !class => break,
                    _ => {}
                }
                i += 1;
            }
            i += 1;
            while i < c.len() && c[i].is_alphabetic() {
                i += 1;
            }
            let text: String = c[s..i.min(c.len())].iter().collect();
            push(&mut out, text, Kind::Str, &mut nl);
        } else if ch.is_alphabetic() || ch == '_' || ch == '$' || (ch == '#' && c.get(i + 1).is_some_and(|n| n.is_alphabetic() || *n == '_')) {
            let s = i;
            i += 1;
            while i < c.len() && (c[i].is_alphanumeric() || c[i] == '_' || c[i] == '$') {
                i += 1;
            }
            push(&mut out, c[s..i].iter().collect(), Kind::Ident, &mut nl);
        } else if ch.is_ascii_digit() {
            let s = i;
            while i < c.len() && (c[i].is_alphanumeric() || c[i] == '.' || c[i] == '_') {
                i += 1;
            }
            push(&mut out, c[s..i].iter().collect(), Kind::Num, &mut nl);
        } else {
            let two: String = c[i..(i + 2).min(c.len())].iter().collect();
            let three: String = c[i..(i + 3).min(c.len())].iter().collect();
            let text = if three == "..." {
                three
            } else if two == "=>" {
                two
            } else {
                ch.to_string()
            };
            i += text.chars().count();
            push(&mut out, text, Kind::Punct, &mut nl);
        }
    }
    out
}

/// Whether a `/` after this token starts a regular expression rather than a division.
fn regex_allowed(prev: Option<&Tok>) -> bool {
    match prev {
        None => true,
        Some(t) if t.kind == Kind::Punct => !matches!(t.text.as_str(), ")" | "]" | "}"),
        Some(t) if t.kind == Kind::Ident => matches!(t.text.as_str(), "return" | "typeof" | "case" | "in" | "of" | "yield" | "await"),
        _ => false,
    }
}

/// Index just past the bracket that closes the one at `i` (`(`, `[`, `{` or `<`).
pub fn skip_balanced(t: &[Tok], i: usize) -> usize {
    let Some(open) = t.get(i) else { return i };
    let (o, c) = match open.text.as_str() {
        "(" => ("(", ")"),
        "[" => ("[", "]"),
        "{" => ("{", "}"),
        "<" => ("<", ">"),
        _ => return i + 1,
    };
    let mut depth = 0;
    let mut j = i;
    while j < t.len() {
        if t[j].is(o) {
            depth += 1;
        } else if t[j].is(c) {
            depth -= 1;
            if depth == 0 {
                return j + 1;
            }
        } else if o == "<" && (t[j].is(";") || t[j].is("{") || t[j].is("}")) {
            // Not generics after all.
            return j;
        } else if o != "<" && t[j].kind == Kind::Punct && matches!(t[j].text.as_str(), "(" | "[" | "{") {
            j = skip_balanced(t, j);
            continue;
        }
        j += 1;
    }
    t.len()
}

/// Type text from tokens: `Map<String, List<Book>>`, `string[]`, `A | B`.
pub fn join(t: &[Tok]) -> String {
    let mut s = String::new();
    let mut prev: Option<&Tok> = None;
    for tok in t {
        let word = |k: &Tok| matches!(k.kind, Kind::Ident | Kind::Num);
        if let Some(p) = prev {
            if (word(p) && word(tok)) || p.is(",") || tok.is("|") || p.is("|") || tok.is("&") || p.is("&") || tok.is("=>") || p.is("=>") || (p.is(":") ) {
                s.push(' ');
            }
        }
        match tok.kind {
            Kind::Str => {
                s.push('"');
                s.push_str(&tok.text);
                s.push('"');
            }
            _ => s.push_str(&tok.text),
        }
        prev = Some(tok);
    }
    s
}

/// Split tokens at top-level commas.
pub fn split_commas(t: &[Tok]) -> Vec<&[Tok]> {
    let mut out = vec![];
    let mut depth = 0i32;
    let mut start = 0;
    for (i, tok) in t.iter().enumerate() {
        if tok.kind != Kind::Punct {
            continue;
        }
        match tok.text.as_str() {
            "(" | "[" | "{" | "<" => depth += 1,
            ")" | "]" | "}" | ">" => depth -= 1,
            "," if depth <= 0 => {
                out.push(&t[start..i]);
                start = i + 1;
            }
            _ => {}
        }
    }
    if start < t.len() {
        out.push(&t[start..]);
    }
    out
}

/// Skip a decorator or annotation at `i` (`@Name`, `@a.b.Name(args)`); returns where it ends.
pub fn skip_annotation(t: &[Tok], mut i: usize) -> usize {
    i += 1;
    if i < t.len() && t[i].ident() {
        i += 1;
    }
    while i + 1 < t.len() && t[i].is(".") && t[i + 1].ident() {
        i += 2;
    }
    if i < t.len() && t[i].is("(") && !t[i].nl {
        i = skip_balanced(t, i);
    }
    i
}

/// A list of type references (`extends A, B<C>`) up to one of `stops`: their simple names.
pub fn type_list(t: &[Tok], mut i: usize, stops: &[&str]) -> (Vec<String>, usize) {
    let s = i;
    while i < t.len() && !stops.iter().any(|x| t[i].is(x)) {
        if t[i].is("<") || t[i].is("(") {
            i = skip_balanced(t, i);
        } else {
            i += 1;
        }
    }
    let names = split_commas(&t[s..i])
        .into_iter()
        .filter_map(|part| {
            let end = part.iter().position(|k| k.is("<") || k.is("(")).unwrap_or(part.len());
            part[..end].iter().rev().find(|k| k.ident()).map(|k| k.text.clone())
        })
        .collect();
    (names, i)
}
