//! PlantUML: class, use case, sequence, activity (new syntax), state, ER (IE notation),
//! component/deployment and mind map diagrams.

use super::{class_arrow, class_arrow_text, members, mermaid, quoted, split_relation, unquote, Rel, Sketch};
use crate::catalog::{Catalog, Shape};
use crate::model::{Diagram, Node};
use std::collections::HashMap;
use std::fmt::Write;

#[derive(PartialEq, Clone, Copy, Debug)]
enum Kind {
    Class,
    UseCase,
    Sequence,
    Activity,
    State,
    Er,
    Mind,
    Generic,
}

/// Each @start…@end block becomes one diagram.
pub fn import(text: &str) -> Result<Vec<Sketch>, String> {
    let mut out = vec![];
    let mut block: Option<(String, Vec<String>)> = None;
    for raw in text.lines() {
        let t = raw.trim();
        if t.starts_with("@start") {
            block = Some((t.to_string(), vec![]));
            continue;
        }
        if t.starts_with("@end") {
            if let Some((start, body)) = block.take() {
                out.push(diagram(&start, &body));
            }
            continue;
        }
        if let Some((_, body)) = &mut block {
            body.push(raw.to_string());
        }
    }
    if out.is_empty() && block.is_none() {
        // No @startuml: read the whole file as one diagram.
        out.push(diagram("@startuml", &text.lines().map(String::from).collect::<Vec<_>>()));
    } else if let Some((start, body)) = block {
        out.push(diagram(&start, &body));
    }
    Ok(out)
}

/// Lines without comments, notes, skin parameters or titles.
fn clean(body: &[String]) -> Vec<String> {
    let numbered: Vec<(usize, String)> = body.iter().cloned().enumerate().collect();
    clean_numbered(&numbered).into_iter().map(|(_, l)| l).collect()
}

/// The same, keeping the number each line came with.
fn clean_numbered(body: &[(usize, String)]) -> Vec<(usize, String)> {
    let mut out = vec![];
    let mut in_note = false;
    let mut in_block_comment = false;
    for (at, l) in body {
        let t = l.trim();
        if in_block_comment {
            in_block_comment = !t.contains("'/");
            continue;
        }
        if t.starts_with("/'") {
            in_block_comment = !t.contains("'/");
            continue;
        }
        if in_note {
            in_note = !(t.starts_with("end note") || t.starts_with("endnote") || t.starts_with("end legend"));
            continue;
        }
        if (t.starts_with("note ") || t.starts_with("legend")) && !t.contains(':') && !t.contains(" as ") {
            in_note = true;
            continue;
        }
        let skip = ["'", "skinparam", "title", "header", "footer", "caption", "hide", "show", "left to right", "top to bottom", "!", "scale", "autonumber", "note ", "allowmixing", "set ", "newpage"];
        if t.is_empty() || skip.iter().any(|s| t.starts_with(s)) {
            continue;
        }
        out.push((*at, l.clone()));
    }
    out
}

fn detect(start: &str, lines: &[String]) -> Kind {
    if start.starts_with("@startmindmap") || start.starts_with("@startwbs") {
        return Kind::Mind;
    }
    let first = |l: &String| l.split_whitespace().next().unwrap_or("").to_string();
    let any = |f: &dyn Fn(&str) -> bool| lines.iter().any(|l| f(l.trim()));
    if any(&|t| t == "start" || (t.starts_with(':') && t.ends_with(';')) || t.starts_with("if (") || t == "stop") {
        return Kind::Activity;
    }
    if any(&|t| t.starts_with("state ") || t.contains("[*]")) {
        return Kind::State;
    }
    if any(&|t| t.starts_with("entity ") && t.contains('{')) || any(&|t| ["||--", "}o--", "|o--", "}|--"].iter().any(|a| t.contains(a))) {
        return Kind::Er;
    }
    if lines.iter().any(|l| ["class", "interface", "abstract", "enum", "annotation", "struct", "protocol", "record"].contains(&first(l).as_str())) {
        return Kind::Class;
    }
    if any(&|t| t.starts_with("usecase") || (t.starts_with('(') && t.contains(')')) || t.contains("--> (") || t.contains("-- (") || (t.starts_with(':') && t.matches(':').count() >= 2 && !t.ends_with(';'))) {
        return Kind::UseCase;
    }
    let seq_words = ["participant", "boundary", "control", "collections", "queue", "entity"];
    if lines.iter().any(|l| seq_words.contains(&first(l).as_str())) || any(&|t| (t.contains("->") || t.contains("<-")) && t.contains(':') && !t.contains('[') && !t.contains("..")) {
        return Kind::Sequence;
    }
    if lines.iter().any(|l| first(l) == "actor") && any(&|t| t.contains("--")) {
        return Kind::UseCase;
    }
    Kind::Generic
}

fn diagram(start: &str, body: &[String]) -> Sketch {
    let lines = clean(body);
    read(detect(start, &lines), &lines, "")
}

fn read(kind: Kind, lines: &[String], generic: &str) -> Sketch {
    match kind {
        Kind::Class => classes(lines),
        Kind::UseCase => things(lines, "Use Case Diagram"),
        Kind::Generic => things(lines, generic),
        Kind::Sequence => sequence(lines),
        Kind::Activity => activity(lines),
        Kind::State => mermaid::state(lines, "State Machine Diagram"),
        Kind::Er => er(lines),
        Kind::Mind => mind(lines),
    }
}

/// How a diagram type is written, whatever its text looks like at the moment.
fn kind_of(diagram_kind: &str) -> Kind {
    match diagram_kind {
        "Class Diagram" => Kind::Class,
        "Use Case Diagram" => Kind::UseCase,
        "Sequence Diagram" => Kind::Sequence,
        "Activity Diagram" => Kind::Activity,
        "State Machine Diagram" => Kind::State,
        "Entity Relationship Diagram" => Kind::Er,
        "Mind Map Diagram" => Kind::Mind,
        _ => Kind::Generic,
    }
}

/// The numbered lines between the first @start… and its @end…, or all of them without one.
fn first_block(text: &str) -> Vec<(usize, String)> {
    let all = text.lines().enumerate().map(|(i, l)| (i + 1, l.to_string()));
    if !text.lines().any(|l| l.trim().starts_with("@start")) {
        return all.collect();
    }
    all.skip_while(|(_, l)| !l.trim().starts_with("@start")).skip(1).take_while(|(_, l)| !l.trim().starts_with("@end")).collect()
}

/// Read the first diagram of `text` as a diagram of type `diagram_kind`, without guessing the
/// type from the text (half-typed text would change its mind).
pub fn import_as(text: &str, diagram_kind: &str) -> Sketch {
    let lines: Vec<String> = clean_numbered(&first_block(text)).into_iter().map(|(_, l)| l).collect();
    read(kind_of(diagram_kind), &lines, diagram_kind)
}

/// `keyword "Long name" as A <<stereo>> {` → (key, name, stereotype, opens a block).
fn declaration(rest: &str) -> (String, String, String, bool) {
    let mut rest = rest.trim().to_string();
    let opens = rest.ends_with('{');
    if opens {
        rest.pop();
    }
    let mut stereo = String::new();
    if let (Some(a), Some(b)) = (rest.find("<<"), rest.find(">>")) {
        if a < b {
            stereo = rest[a + 2..b].trim().to_string();
            rest = format!("{}{}", &rest[..a], &rest[b + 2..]);
        }
    }
    // Drop colours (#pink) and generics.
    let rest = rest.split(" #").next().unwrap_or(&rest).trim().to_string();
    let (key, name) = if let Some(i) = rest.find(" as ") {
        let (a, b) = (rest[..i].trim(), rest[i + 4..].trim());
        if a.starts_with('"') || a.starts_with('[') || a.starts_with('(') || a.starts_with(':') {
            (b.to_string(), strip_marks(a))
        } else {
            (a.to_string(), strip_marks(b))
        }
    } else {
        let n = strip_marks(&rest);
        (n.clone(), n)
    };
    (key.split_whitespace().next().unwrap_or("").to_string().trim_matches('"').to_string(), name.replace("\\n", "\n"), stereo, opens)
}

fn strip_marks(s: &str) -> String {
    let s = s.trim();
    let inner = if (s.starts_with('[') && s.ends_with(']')) || (s.starts_with('(') && s.ends_with(')')) || (s.starts_with(':') && s.ends_with(':') && s.len() > 1) {
        &s[1..s.len() - 1]
    } else {
        s
    };
    unquote(inner)
}

// ----- class --------------------------------------------------------------------

fn classes(lines: &[String]) -> Sketch {
    let mut sk = Sketch::new("Class Diagram", "Class Diagram");
    let mut open: Option<String> = None;
    let mut depth = 0;
    let mut bodies: HashMap<String, Vec<String>> = HashMap::new();
    for l in lines {
        let t = l.trim();
        if let Some(key) = open.clone() {
            if t.starts_with('}') {
                open = None;
            } else {
                // "{field}" and "{method}" only say which compartment a member belongs in.
                let t = t.strip_prefix("{field}").or_else(|| t.strip_prefix("{method}")).unwrap_or(t).trim();
                let line = if t.starts_with("==") || t.starts_with("..") || t.starts_with("__") { "--" } else { t };
                bodies.entry(key).or_default().push(line.to_string());
            }
            continue;
        }
        let word = t.split_whitespace().next().unwrap_or("");
        let elem = match word {
            "class" | "struct" | "record" | "protocol" => Some("Class"),
            "interface" => Some("InterfaceClass"),
            "enum" => Some("Enumeration"),
            "abstract" | "annotation" => Some("Class"),
            "entity" => Some("Class"),
            _ => None,
        };
        if let Some(elem) = elem {
            let mut rest = t[word.len()..].trim();
            if word == "abstract" {
                rest = rest.strip_prefix("class").unwrap_or(rest).trim();
            }
            let (key, name, stereo, opens) = declaration(rest);
            let n = sk.node(&key, elem);
            n.elem = elem.into();
            n.name = name;
            n.stereotype = if word == "abstract" && stereo.is_empty() { "abstract".into() } else { stereo };
            if opens {
                open = Some(key);
            }
            continue;
        }
        if word == "package" || word == "namespace" || word == "together" {
            if t.ends_with('{') {
                depth += 1;
            }
            continue;
        }
        if t == "}" {
            depth = (depth as i32 - 1).max(0) as usize;
            continue;
        }
        if let Some((l, arrow, r, label, lm, rm)) = split_relation(t) {
            if let Some((rel, swap)) = class_arrow(&arrow) {
                let lk = endpoint(&mut sk, &l, "Class");
                let rk = endpoint(&mut sk, &r, "Class");
                let (from, to, fl, tl) = if swap { (rk, lk, rm, lm) } else { (lk, rk, lm, rm) };
                let e = sk.edge(rel.uml_elem(), &from, &to, &label);
                e.from_label = fl;
                e.to_label = tl;
                continue;
            }
        }
        if let Some(c) = t.find(':') {
            let key = endpoint(&mut sk, &t[..c], "Class");
            bodies.entry(key).or_default().push(t[c + 1..].trim().to_string());
        }
    }
    for (key, lines) in bodies {
        let has_sep = lines.iter().any(|l| l == "--");
        let body = if has_sep {
            lines.join("\n")
        } else {
            let (a, o): (Vec<String>, Vec<String>) = lines.into_iter().partition(|l| !l.contains('('));
            super::body_from(&a, &o)
        };
        sk.node(&key, "Class").body = body;
    }
    sk
}

// ----- use case / component / deployment ------------------------------------------------

const KEYWORDS: &[(&str, &str)] = &[
    ("actor", "Actor"),
    ("usecase", "UseCase"),
    ("component", "Component"),
    ("node", "Node"),
    ("database", "FlowchartDatabase"),
    ("storage", "FlowchartDatabase"),
    ("interface", "StructuredInterface"),
    ("artifact", "Artifact"),
    ("file", "Artifact"),
    ("package", "Package"),
    ("folder", "Package"),
    ("frame", "Package"),
    ("rectangle", "Rectangle"),
    ("card", "Rectangle"),
    ("agent", "Rectangle"),
    ("cloud", "Rectangle"),
    ("queue", "Rectangle"),
    ("stack", "Rectangle"),
    ("collections", "Rectangle"),
    ("boundary", "Rectangle"),
    ("control", "Rectangle"),
    ("hexagon", "FlowchartPreparation"),
    ("circle", "FlowchartOnPageReference"),
    ("label", "TextBox"),
    ("person", "C4modelPerson"),
];

/// A relation end: `(Use case)`, `:Actor:`, `[Component]`, a quoted name or an alias.
fn endpoint(sk: &mut Sketch, raw: &str, default: &str) -> String {
    let t = raw.trim();
    let (elem, name) = if t.starts_with('(') && t.ends_with(')') {
        ("UseCase", strip_marks(t))
    } else if t.starts_with(':') && t.ends_with(':') && t.len() > 1 {
        ("Actor", strip_marks(t))
    } else if t.starts_with('[') && t.ends_with(']') {
        ("Component", strip_marks(t))
    } else {
        (default, unquote(t))
    };
    let key = name.clone();
    if !sk.has(&key) {
        sk.node(&key, elem).name = name;
    }
    key
}

fn things(lines: &[String], kind: &str) -> Sketch {
    let mut sk = Sketch::new(if kind.is_empty() { "Imported diagram" } else { kind }, kind);
    let default = if kind == "Use Case Diagram" { "UseCase" } else { "Component" };
    for l in lines {
        let t = l.trim().trim_end_matches('{').trim();
        if t.is_empty() || t == "}" {
            continue;
        }
        let word = t.split_whitespace().next().unwrap_or("");
        if let Some((_, elem)) = KEYWORDS.iter().find(|(k, _)| *k == word) {
            let rest = t[word.len()..].trim();
            if !rest.is_empty() && split_relation(rest).is_none() {
                let (key, name, stereo, _) = declaration(rest);
                if !key.is_empty() {
                    let n = sk.node(&key, elem);
                    n.elem = elem.to_string();
                    n.name = name;
                    n.stereotype = stereo;
                    continue;
                }
            }
        }
        if let Some((l, arrow, r, label, ..)) = split_relation(t) {
            let lk = endpoint(&mut sk, &l, default);
            let rk = endpoint(&mut sk, &r, default);
            let low = label.to_ascii_lowercase();
            let (rel, swap) = class_arrow(&arrow).unwrap_or((Rel::Association, false));
            let (from, to) = if swap { (rk, lk) } else { (lk, rk) };
            let elem = if low.contains("include") {
                "Include"
            } else if low.contains("extend") {
                "Extend"
            } else if kind == "Use Case Diagram" {
                rel.uml_elem()
            } else {
                match rel {
                    Rel::Dependency => "Dependency",
                    Rel::Generalization => "Generalization",
                    Rel::Realization => "Realization",
                    _ => "",
                }
            };
            let name = if low.contains("<<") { String::new() } else { label };
            sk.edge(elem, &from, &to, &name);
            continue;
        }
        // A bare (Use case), :Actor: or [Component] on its own line.
        if (t.starts_with('(') || t.starts_with(':') || t.starts_with('[')) && !t.contains("->") {
            let (key, name, _, _) = declaration(t);
            let e = if t.starts_with('(') { "UseCase" } else if t.starts_with(':') { "Actor" } else { "Component" };
            sk.node(&key, e).name = name;
        }
    }
    sk
}

// ----- sequence -----------------------------------------------------------------

fn sequence(lines: &[String]) -> Sketch {
    let mut sk = Sketch::new("Sequence Diagram", "Sequence Diagram");
    let (words, skip) = (SEQUENCE_WORDS, SEQUENCE_SKIP);
    for l in lines {
        let t = l.trim();
        let word = t.split_whitespace().next().unwrap_or("");
        if words.contains(&word) {
            let (key, name, stereo, _) = declaration(&t[word.len()..]);
            let n = sk.node(&key, "InteractionLifeLine");
            n.name = name;
            n.stereotype = if word == "participant" { stereo } else { word.to_string() };
            continue;
        }
        if skip.iter().any(|s| t.starts_with(s)) {
            continue;
        }
        let (main, text) = match t.find(':') {
            Some(i) => (&t[..i], t[i + 1..].trim()),
            None => (t, ""),
        };
        let chars: Vec<char> = main.chars().collect();
        let Some(pos) = chars.iter().position(|c| *c == '-' || *c == '<') else { continue };
        let mut end = pos;
        while end < chars.len() && matches!(chars[end], '-' | '>' | '<' | '/' | '\\') {
            end += 1;
        }
        // "->x" (lost message) and "->o" end markers.
        if end < chars.len() && matches!(chars[end], 'x' | 'o') && chars.get(end + 1).is_none_or(|c| c.is_whitespace()) {
            end += 1;
        }
        let arrow: String = chars[pos..end].iter().collect();
        if !arrow.contains('>') && !arrow.contains('<') {
            continue;
        }
        let a: String = chars[..pos].iter().collect();
        let b: String = chars[end..].iter().collect();
        let (a, b) = (unquote(&a), unquote(b.trim_start_matches(['+', '-', '*', '!'])));
        if a.is_empty() || b.is_empty() {
            continue;
        }
        let (from, to) = if arrow.starts_with('<') { (b, a) } else { (a, b) };
        sk.node(&from, "InteractionLifeLine");
        sk.node(&to, "InteractionLifeLine");
        sk.edge(if arrow.contains("--") { "ReturnMessage" } else { "Message" }, &from, &to, text);
    }
    sk
}

// ----- activity -----------------------------------------------------------------

enum Frame {
    If(String, Vec<String>),
    While(String),
    Repeat(String),
    Fork(String, Vec<String>),
}

/// Text inside the first pair of parentheses after `from`.
fn paren(s: &str) -> String {
    match (s.find('('), s.rfind(')')) {
        (Some(a), Some(b)) if a < b => s[a + 1..b].split(") ").next().unwrap_or("").trim().to_string(),
        _ => String::new(),
    }
}

/// The label after `then (…)`, `is (…)`, `else (…)`.
fn branch_label(s: &str, word: &str) -> String {
    s.find(word).map(|i| paren(&s[i + word.len()..])).unwrap_or_default()
}

fn activity(lines: &[String]) -> Sketch {
    let mut sk = Sketch::new("Activity Diagram", "Activity Diagram");
    let mut n = 0;
    let mut prev: Option<String> = None;
    let mut label = String::new();
    let mut stack: Vec<Frame> = vec![];
    let mut add = |sk: &mut Sketch, elem: &str, name: &str| {
        n += 1;
        let key = format!("a{n}");
        sk.node(&key, elem).name = name.to_string();
        key
    };
    let connect = |sk: &mut Sketch, prev: &Option<String>, to: &str, label: &mut String| {
        if let Some(p) = prev {
            sk.edge("ControlFlow", p, to, label);
        }
        label.clear();
    };
    let mut pending_text: Option<String> = None;
    for l in lines {
        let t = l.trim();
        if let Some(acc) = &mut pending_text {
            acc.push('\n');
            acc.push_str(t.trim_end_matches(';'));
            if t.ends_with(';') || t.ends_with(']') || t.ends_with('|') || t.ends_with('>') || t.ends_with('/') || t.ends_with('}') {
                let text = pending_text.take().unwrap();
                let k = add(&mut sk, "ActivityAction", text.trim());
                connect(&mut sk, &prev, &k, &mut label);
                prev = Some(k);
            }
            continue;
        }
        if let Some(rest) = t.strip_prefix(':') {
            if rest.ends_with(';') || rest.ends_with(']') || rest.ends_with('|') || rest.ends_with('}') || rest.ends_with('>') || rest.ends_with('/') {
                let text = rest.trim_end_matches([';', ']', '|', '}', '>', '/']).replace("\\n", "\n");
                let k = add(&mut sk, "ActivityAction", text.trim());
                connect(&mut sk, &prev, &k, &mut label);
                prev = Some(k);
            } else {
                pending_text = Some(rest.to_string());
            }
            continue;
        }
        let low = t.to_ascii_lowercase();
        if low == "start" {
            let k = add(&mut sk, "InitialNode", "");
            connect(&mut sk, &prev, &k, &mut label);
            prev = Some(k);
        } else if low == "stop" || low == "end" {
            let k = add(&mut sk, "ActivityFinalNode", "");
            connect(&mut sk, &prev, &k, &mut label);
            prev = None;
        } else if low == "kill" || low == "detach" {
            prev = None;
        } else if low.starts_with("if ") || low.starts_with("if(") {
            let k = add(&mut sk, "DecisionNode", &paren(t));
            connect(&mut sk, &prev, &k, &mut label);
            label = branch_label(t, "then");
            prev = Some(k.clone());
            stack.push(Frame::If(k, vec![]));
        } else if low.starts_with("elseif") || low.starts_with("else if") || low.starts_with("else") {
            if let Some(Frame::If(d, ends)) = stack.last_mut() {
                ends.extend(prev.take());
                prev = Some(d.clone());
                label = if low.starts_with("else") && !low.contains("if") { paren(t) } else { branch_label(t, "then") };
            }
        } else if low.starts_with("endif") || low.starts_with("end if") {
            if let Some(Frame::If(_, mut ends)) = stack.pop() {
                ends.extend(prev.take());
                let m = add(&mut sk, "MergeNode", "");
                for e in ends {
                    sk.edge("ControlFlow", &e, &m, "");
                }
                prev = Some(m);
                label.clear();
            }
        } else if low.starts_with("while") {
            let k = add(&mut sk, "DecisionNode", &paren(t));
            connect(&mut sk, &prev, &k, &mut label);
            label = branch_label(t, " is");
            prev = Some(k.clone());
            stack.push(Frame::While(k));
        } else if low.starts_with("endwhile") || low.starts_with("end while") {
            if let Some(Frame::While(d)) = stack.pop() {
                connect(&mut sk, &prev, &d, &mut label);
                label = paren(t);
                prev = Some(d);
            }
        } else if low.starts_with("repeat while") || low.starts_with("repeatwhile") {
            if let Some(Frame::Repeat(r)) = stack.pop() {
                let d = add(&mut sk, "DecisionNode", &paren(t));
                connect(&mut sk, &prev, &d, &mut label);
                sk.edge("ControlFlow", &d, &r, &branch_label(t, " is"));
                label = branch_label(t, "not");
                prev = Some(d);
            }
        } else if low == "repeat" || low.starts_with("repeat ") || low.starts_with("repeat:") {
            let k = add(&mut sk, "MergeNode", "");
            connect(&mut sk, &prev, &k, &mut label);
            prev = Some(k.clone());
            stack.push(Frame::Repeat(k));
        } else if low == "fork" || low == "split" {
            let k = add(&mut sk, "ForkNode", "");
            connect(&mut sk, &prev, &k, &mut label);
            prev = Some(k.clone());
            stack.push(Frame::Fork(k, vec![]));
        } else if low.starts_with("fork again") || low.starts_with("split again") {
            if let Some(Frame::Fork(f, ends)) = stack.last_mut() {
                ends.extend(prev.take());
                prev = Some(f.clone());
            }
        } else if low.starts_with("end fork") || low.starts_with("end split") || low.starts_with("end merge") || low.starts_with("endfork") {
            if let Some(Frame::Fork(_, mut ends)) = stack.pop() {
                ends.extend(prev.take());
                let j = add(&mut sk, "JoinNode", "");
                for e in ends {
                    sk.edge("ControlFlow", &e, &j, "");
                }
                prev = Some(j);
            }
        } else if let Some(rest) = low.strip_prefix("->") {
            label = t[t.len() - rest.len()..].trim().trim_end_matches(';').to_string();
        }
    }
    sk
}

// ----- ER -----------------------------------------------------------------------

fn er(lines: &[String]) -> Sketch {
    let mut sk = Sketch::new("Entity Relationship Diagram", "Entity Relationship Diagram");
    let mut open: Option<String> = None;
    for l in lines {
        let t = l.trim();
        if let Some(key) = open.clone() {
            if t.starts_with('}') {
                open = None;
            } else if !t.starts_with("--") && !t.starts_with("==") {
                let col = t.trim_start_matches(['*', '+', '#', '-', '~']).trim();
                let pk = t.starts_with('*');
                let n = sk.node(&key, "DBTable");
                if !n.body.is_empty() {
                    n.body.push('\n');
                }
                n.body.push_str(col);
                if pk && !col.contains("PK") {
                    n.body.push_str(" PK");
                }
            }
            continue;
        }
        let word = t.split_whitespace().next().unwrap_or("");
        if word == "entity" || word == "class" || word == "table" {
            let (key, name, _, opens) = declaration(&t[word.len()..]);
            sk.node(&key, "DBTable").name = name;
            if opens {
                open = Some(key);
            }
            continue;
        }
        let (main, label) = match t.find(':') {
            Some(i) => (&t[..i], unquote(&t[i + 1..])),
            None => (t, String::new()),
        };
        let parts: Vec<&str> = main.split_whitespace().collect();
        if parts.len() == 3 && parts[1].len() >= 4 && (parts[1].contains("--") || parts[1].contains("..")) {
            let rel = parts[1];
            let (lc, rc) = (&rel[..2], &rel[rel.len() - 2..]);
            let elem = match (lc.contains('}'), rc.contains('{')) {
                (false, false) => "OneToOneRelationship",
                (false, true) => "OneToManyRelationship",
                (true, false) => "ManyToOneRelationship",
                (true, true) => "ManyToManyRelationship",
            };
            let a = unquote(parts[0]);
            let b = unquote(parts[2]);
            sk.node(&a, "DBTable");
            sk.node(&b, "DBTable");
            sk.edge(elem, &a, &b, &label);
        }
    }
    sk
}

// ----- mind map -----------------------------------------------------------------

fn mind(lines: &[String]) -> Sketch {
    let mut sk = Sketch::new("Mind Map", "Mind Map Diagram");
    let mut stack: Vec<(usize, String)> = vec![];
    for (i, l) in lines.iter().enumerate() {
        let t = l.trim();
        let depth = t.chars().take_while(|c| matches!(c, '*' | '+' | '-' | '#')).count();
        if depth == 0 {
            continue;
        }
        let text = t[depth..].trim_start_matches(['_', ':']).trim().trim_end_matches(';').to_string();
        let key = format!("m{i}");
        sk.node(&key, "MindMapNode").name = text;
        while stack.last().is_some_and(|(d, _)| *d >= depth) {
            stack.pop();
        }
        if let Some((_, p)) = stack.last() {
            let p = p.clone();
            sk.edge("MindConnector", &p, &key, "");
        }
        stack.push((depth, key));
    }
    sk
}

// ----- checking -----------------------------------------------------------------

/// The first line of `text` the reader can't make sense of, as (line number from 1, what is
/// wrong), for text typed by hand that describes a diagram of type `diagram_kind`. The reader
/// itself skips such lines without a word.
pub fn check(text: &str, diagram_kind: &str) -> Option<(usize, String)> {
    let kind = kind_of(diagram_kind);
    let (start, end) = if kind == Kind::Mind { ("@startmindmap", "@endmindmap") } else { ("@startuml", "@enduml") };
    let mut all = text.lines().enumerate().map(|(i, l)| (i + 1, l.trim())).filter(|(_, l)| !l.is_empty());
    match all.next() {
        Some((_, l)) if l.starts_with("@start") => {}
        Some((at, _)) => return Some((at, format!("The first line is {start}"))),
        None => return Some((text.lines().count().max(1), format!("Start with {start} and finish with {end}"))),
    }
    if !all.any(|(_, l)| l.starts_with("@end")) {
        return Some((text.lines().count().max(1), format!("The last line is {end}")));
    }
    let lines = clean_numbered(&first_block(text));
    match kind {
        Kind::Class => check_classes(&lines),
        Kind::UseCase | Kind::Generic => check_things(&lines),
        Kind::Sequence => check_sequence(&lines),
        Kind::State => mermaid::check_state(&lines),
        Kind::Er => check_er(&lines),
        Kind::Mind => lines.iter().find(|(_, l)| !l.trim().starts_with(['*', '+', '-', '#'])).map(|(at, _)| (*at, "Every line starts with stars: * Root, ** Branch".into())),
        Kind::Activity => None,
    }
}

const CLASS_WORDS: &[&str] = &["class", "struct", "record", "protocol", "interface", "enum", "abstract", "annotation", "entity"];

fn check_classes(lines: &[(usize, String)]) -> Option<(usize, String)> {
    let mut open: Option<usize> = None;
    for (at, l) in lines {
        let t = l.trim();
        if open.is_some() {
            if t.starts_with('}') {
                open = None;
            }
            continue;
        }
        let word = t.split_whitespace().next().unwrap_or("");
        if CLASS_WORDS.contains(&word) {
            let mut rest = t[word.len()..].trim();
            if word == "abstract" {
                rest = rest.strip_prefix("class").unwrap_or(rest).trim();
            }
            let (key, _, _, opens) = declaration(rest);
            if key.is_empty() {
                return Some((*at, format!("It needs a name: {word} Name")));
            }
            if opens {
                open = Some(*at);
            }
            continue;
        }
        if matches!(word, "package" | "namespace" | "together") || t == "}" {
            continue;
        }
        if let Some((_, arrow, ..)) = split_relation(t) {
            if class_arrow(&arrow).is_some() {
                continue;
            }
        }
        match t.find(':') {
            Some(c) if !t[..c].trim().is_empty() && split_relation(t).is_none() => {}
            _ => return Some((*at, "Not a class, a member or a relationship: write A --> B or A : member".into())),
        }
    }
    open.map(|at| (at, "This class's { is never closed with }".into()))
}

fn check_things(lines: &[(usize, String)]) -> Option<(usize, String)> {
    for (at, l) in lines {
        let t = l.trim().trim_end_matches('{').trim();
        if t.is_empty() || t == "}" {
            continue;
        }
        let word = t.split_whitespace().next().unwrap_or("");
        if KEYWORDS.iter().any(|(k, _)| *k == word) {
            let rest = t[word.len()..].trim();
            if rest.is_empty() {
                return Some((*at, format!("It needs a name: {word} Name")));
            }
            if split_relation(rest).is_none() && !declaration(rest).0.is_empty() {
                continue;
            }
        }
        let bare = (t.starts_with('(') || t.starts_with(':') || t.starts_with('[')) && !t.contains("->");
        if split_relation(t).is_none() && !bare {
            return Some((*at, "Not a shape or a connector: write actor Name, or A --> B".into()));
        }
    }
    None
}

const SEQUENCE_WORDS: &[&str] = &["participant", "actor", "boundary", "control", "entity", "database", "collections", "queue"];
const SEQUENCE_SKIP: &[&str] = &["activate", "deactivate", "destroy", "create", "alt", "else", "opt", "loop", "par", "break", "critical", "group", "end", "ref", "box", "return", "...", "|||", "==", "hnote", "rnote", "||"];

fn check_sequence(lines: &[(usize, String)]) -> Option<(usize, String)> {
    for (at, l) in lines {
        let t = l.trim();
        let word = t.split_whitespace().next().unwrap_or("");
        if SEQUENCE_WORDS.contains(&word) {
            if declaration(&t[word.len()..]).0.is_empty() {
                return Some((*at, format!("Who is it? Write {word} Name")));
            }
            continue;
        }
        if SEQUENCE_SKIP.iter().any(|s| t.starts_with(s)) {
            continue;
        }
        let main: Vec<char> = t.split(':').next().unwrap_or(t).chars().collect();
        let Some(pos) = main.iter().position(|c| *c == '-' || *c == '<') else {
            return Some((*at, "Not a message: write Alice -> Bob : Hello".into()));
        };
        let mut end = pos;
        while end < main.len() && matches!(main[end], '-' | '>' | '<' | '/' | '\\') {
            end += 1;
        }
        let arrow: String = main[pos..end].iter().collect();
        let (a, b): (String, String) = (main[..pos].iter().collect(), main[end..].iter().collect());
        if !(arrow.contains('>') || arrow.contains('<')) || unquote(&a).is_empty() || unquote(b.trim_start_matches(['+', '-', '*', '!', 'x', 'o'])).is_empty() {
            return Some((*at, "A message needs an arrow and both ends: Alice -> Bob : Hello".into()));
        }
    }
    None
}

fn check_er(lines: &[(usize, String)]) -> Option<(usize, String)> {
    let mut open: Option<usize> = None;
    for (at, l) in lines {
        let t = l.trim();
        if open.is_some() {
            if t.starts_with('}') {
                open = None;
            }
            continue;
        }
        let word = t.split_whitespace().next().unwrap_or("");
        if matches!(word, "entity" | "class" | "table") {
            let (key, _, _, opens) = declaration(&t[word.len()..]);
            if key.is_empty() {
                return Some((*at, "An entity needs a name: entity Name".into()));
            }
            if opens {
                open = Some(*at);
            }
            continue;
        }
        let parts: Vec<&str> = t.split(':').next().unwrap_or(t).split_whitespace().collect();
        if !(parts.len() == 3 && parts[1].len() >= 4 && (parts[1].contains("--") || parts[1].contains(".."))) {
            return Some((*at, "Not an entity or a relationship: write Book ||--o{ Loan".into()));
        }
    }
    open.map(|at| (at, "This entity's { is never closed with }".into()))
}

// ----- export -------------------------------------------------------------------

/// A name that can stand for its shape as it is: one plain word that PlantUML doesn't read as
/// a keyword.
fn plain(name: &str) -> bool {
    const WORDS: &[&str] = &[
        "class", "interface", "abstract", "enum", "entity", "state", "participant", "note", "title", "end", "as", "start", "stop", "if", "else", "while", "repeat",
        "fork", "hide", "show", "skinparam", "legend", "header", "footer", "left", "right", "top", "together", "namespace", "return", "activate", "deactivate",
        "table", "struct", "record", "protocol", "annotation", "alt", "opt", "loop", "par", "group", "box", "ref", "create", "destroy", "scale", "set", "newpage",
    ];
    let mut chars = name.chars();
    chars.next().is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
        && chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
        && !WORDS.contains(&name.to_ascii_lowercase().as_str())
        && !KEYWORDS.iter().any(|(k, _)| k.eq_ignore_ascii_case(name))
}

/// What each shape is called in the text: its own name when that is one plain word no other
/// shape has, otherwise a made-up alias.
fn ids(d: &Diagram) -> HashMap<u64, String> {
    let mut count: HashMap<&str, u32> = HashMap::new();
    for n in &d.nodes {
        *count.entry(n.name.as_str()).or_default() += 1;
    }
    d.nodes.iter().map(|n| (n.id, if plain(&n.name) && count[n.name.as_str()] == 1 { n.name.clone() } else { format!("N{}", n.id) })).collect()
}

/// A shape where it is introduced: `Name`, or `"Long name" as N12`.
fn declared(name: &str, id: &str) -> String {
    if name == id {
        id.to_string()
    } else {
        format!("{} as {id}", quoted(&one_line(name)))
    }
}

fn one_line(s: &str) -> String {
    s.replace('\n', "\\n").replace('"', "'")
}

pub fn export(d: &Diagram, cat: &Catalog) -> String {
    let shape = |n: &Node| cat.spec(&n.elem).shape();
    let classifiers = d.nodes.iter().filter(|n| shape(n) == Shape::Classifier).count();
    let body = match d.kind.as_str() {
        "Sequence Diagram" => sequence_out(d, cat),
        "State Machine Diagram" => state_out(d, cat),
        "Entity Relationship Diagram" => er_out(d),
        "Mind Map Diagram" => return mind_out(d),
        "Use Case Diagram" => generic_out(d, cat, true),
        _ if d.kind == "Class Diagram" || classifiers * 2 > d.nodes.len() => class_out(d, cat),
        _ => generic_out(d, cat, false),
    };
    format!("@startuml\ntitle {}\n{body}@enduml\n", one_line(&d.name))
}

fn class_out(d: &Diagram, cat: &Catalog) -> String {
    let id = ids(d);
    let mut s = String::new();
    let is_class = |n: &Node| cat.spec(&n.elem).shape() == Shape::Classifier;
    for n in d.nodes.iter().filter(|n| is_class(n)) {
        let word = match n.elem.as_str() {
            "InterfaceClass" => "interface",
            "Enumeration" => "enum",
            _ if n.stereotype == "abstract" => "abstract class",
            _ => "class",
        };
        let stereo = if n.stereotype.is_empty() || n.stereotype == "abstract" { String::new() } else { format!(" <<{}>>", n.stereotype) };
        let (attrs, ops) = members(&n.body);
        let _ = write!(s, "{word} {}{stereo}", declared(&n.name, &id[&n.id]));
        if attrs.is_empty() && ops.is_empty() {
            s.push('\n');
        } else {
            s.push_str(" {\n");
            // PlantUML sorts members by their brackets; a marker is only needed against that.
            for a in &attrs {
                let _ = writeln!(s, "  {}{a}", if a.contains('(') { "{field} " } else { "" });
            }
            if !ops.is_empty() {
                s.push_str("  --\n");
            }
            for o in &ops {
                let _ = writeln!(s, "  {}{o}", if o.contains('(') { "" } else { "{method} " });
            }
            s.push_str("}\n");
        }
    }
    for e in &d.edges {
        let (Some(a), Some(b)) = (d.node(e.from), d.node(e.to)) else { continue };
        if !is_class(a) || !is_class(b) {
            continue;
        }
        let fl = if e.from_label.is_empty() { String::new() } else { format!(" {}", quoted(&e.from_label)) };
        let tl = if e.to_label.is_empty() { String::new() } else { format!("{} ", quoted(&e.to_label)) };
        let name = if e.name.is_empty() { String::new() } else { format!(" : {}", one_line(&e.name)) };
        let _ = writeln!(s, "{}{fl} {} {tl}{}{name}", id[&a.id], class_arrow_text(Rel::of(&e.elem, cat)), id[&b.id]);
    }
    s
}

fn generic_out(d: &Diagram, cat: &Catalog, use_case: bool) -> String {
    let id = ids(d);
    let mut s = String::new();
    for n in &d.nodes {
        let spec = cat.spec(&n.elem);
        let word = match spec.shape() {
            Shape::Actor | Shape::Person => "actor",
            Shape::Ellipse | Shape::DashedEllipse if use_case || n.elem.contains("UseCase") => "usecase",
            Shape::Cylinder | Shape::StoredData | Shape::Pipe => "database",
            Shape::Node3D => "node",
            Shape::Component => "component",
            Shape::Package | Shape::Frame => "package",
            Shape::Hexagon => "hexagon",
            Shape::Circle | Shape::Ellipse | Shape::InitialDot | Shape::Bullseye | Shape::EventStart | Shape::EventEnd | Shape::EventIntermediate => "circle",
            Shape::Text => "label",
            _ => "rectangle",
        };
        let name = if n.name.is_empty() { spec.label.clone() } else { n.name.clone() };
        let stereo = if n.stereotype.is_empty() { String::new() } else { format!(" <<{}>>", n.stereotype) };
        let _ = writeln!(s, "{word} {}{stereo}{}", declared(&name, &id[&n.id]), if word == "package" { " {\n}" } else { "" });
    }
    for e in &d.edges {
        let (Some(a), Some(b)) = (d.node(e.from), d.node(e.to)) else { continue };
        let rel = Rel::of(&e.elem, cat);
        let (arrow, label) = match rel {
            Rel::Include => ("..>", "<<include>>".to_string()),
            Rel::Extend => ("..>", "<<extend>>".to_string()),
            _ => (class_arrow_text(rel), one_line(&e.name)),
        };
        let label = if label.is_empty() { String::new() } else { format!(" : {label}") };
        let _ = writeln!(s, "{} {arrow} {}{label}", id[&a.id], id[&b.id]);
    }
    s
}

fn sequence_out(d: &Diagram, cat: &Catalog) -> String {
    let id = ids(d);
    let mut s = String::new();
    let mut people: Vec<&Node> = d.nodes.iter().filter(|n| crate::shapes::is_lifeline(cat.spec(&n.elem).shape()) || d.edges.iter().any(|e| e.from == n.id || e.to == n.id)).collect();
    people.sort_by(|a, b| a.rect[0].total_cmp(&b.rect[0]));
    for n in &people {
        let word = if n.stereotype == "actor" || n.elem.contains("Actor") { "actor" } else { "participant" };
        let _ = writeln!(s, "{word} {}", declared(&n.name, &id[&n.id]));
    }
    for e in &d.edges {
        let (Some(a), Some(b)) = (d.node(e.from), d.node(e.to)) else { continue };
        let arrow = if e.elem.contains("Return") || Rel::of(&e.elem, cat) == Rel::Dependency { "-->" } else { "->" };
        let _ = writeln!(s, "{} {arrow} {} : {}", id[&a.id], id[&b.id], one_line(&e.name));
    }
    s
}

fn state_out(d: &Diagram, cat: &Catalog) -> String {
    let id = ids(d);
    let mut s = String::new();
    let point = |n: &Node| matches!(cat.spec(&n.elem).shape(), Shape::InitialDot | Shape::Bullseye);
    for n in d.nodes.iter().filter(|n| !point(n)) {
        let tag = match n.elem.as_str() {
            "Choice" | "Junction" => " <<choice>>",
            "Fork" => " <<fork>>",
            "Join" => " <<join>>",
            _ => "",
        };
        if tag.is_empty() {
            let _ = writeln!(s, "state {}", declared(&n.name, &id[&n.id]));
        } else {
            let _ = writeln!(s, "state N{}{tag}", n.id);
        }
        for l in n.body.lines().filter(|l| !l.trim().is_empty() && l.trim() != "--") {
            let _ = writeln!(s, "{} : {}", id[&n.id], l.trim());
        }
    }
    for e in &d.edges {
        let (Some(a), Some(b)) = (d.node(e.from), d.node(e.to)) else { continue };
        let end = |n: &Node| if point(n) { "[*]".to_string() } else if matches!(n.elem.as_str(), "Choice" | "Junction" | "Fork" | "Join") { format!("N{}", n.id) } else { id[&n.id].clone() };
        let (fa, fb) = (end(a), end(b));
        let name = if e.name.is_empty() { String::new() } else { format!(" : {}", one_line(&e.name)) };
        let _ = writeln!(s, "{fa} --> {fb}{name}");
    }
    s
}

fn er_out(d: &Diagram) -> String {
    let id = ids(d);
    let mut s = String::new();
    for n in &d.nodes {
        let _ = writeln!(s, "entity {} {{", declared(&n.name, &id[&n.id]));
        for l in n.body.lines().map(str::trim).filter(|l| !l.is_empty() && *l != "--") {
            let pk = l.contains("PK");
            let l = l.replace(" PK", "");
            let _ = writeln!(s, "  {}{l}", if pk { "* " } else { "" });
        }
        s.push_str("}\n");
    }
    for e in &d.edges {
        let (Some(a), Some(b)) = (d.node(e.from), d.node(e.to)) else { continue };
        let rel = match e.elem.as_str() {
            "OneToManyRelationship" => "||--o{",
            "ManyToOneRelationship" => "}o--||",
            "ManyToManyRelationship" => "}o--o{",
            _ => "||--||",
        };
        let name = if e.name.is_empty() { String::new() } else { format!(" : {}", one_line(&e.name)) };
        let _ = writeln!(s, "{} {rel} {}{name}", id[&a.id], id[&b.id]);
    }
    s
}

fn mind_out(d: &Diagram) -> String {
    let mut s = String::from("@startmindmap\n");
    let roots: Vec<u64> = d.nodes.iter().filter(|n| !d.edges.iter().any(|e| e.to == n.id)).map(|n| n.id).collect();
    let mut seen = std::collections::HashSet::new();
    let mut todo: Vec<(u64, usize)> = roots.iter().rev().map(|&r| (r, 1)).collect();
    while let Some((id, depth)) = todo.pop() {
        if !seen.insert(id) {
            continue;
        }
        if let Some(n) = d.node(id) {
            let _ = writeln!(s, "{} {}", "*".repeat(depth), n.name.replace('\n', " "));
        }
        let kids: Vec<u64> = d.edges.iter().filter(|e| e.from == id).map(|e| e.to).collect();
        for k in kids.into_iter().rev() {
            todo.push((k, depth + 1));
        }
    }
    s.push_str("@endmindmap\n");
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_class_and_use_case() {
        let s = &import("@startuml\nabstract class Shape {\n  - x : int\n  + area() : double\n}\ninterface Drawable\nShape <|-- Circle\nShape ..|> Drawable\n@enduml").unwrap()[0];
        assert_eq!(s.kind, "Class Diagram");
        assert_eq!(s.nodes[0].body, "- x : int\n--\n+ area() : double");
        assert_eq!(s.nodes[1].elem, "InterfaceClass");
        assert_eq!((s.edges[0].from.as_str(), s.edges[0].elem.as_str()), ("Circle", "Generalization"));
        assert_eq!(s.edges[1].elem, "Realization");
        let s = &import("@startuml\nactor Customer\nusecase \"Check out\" as CO\nCustomer --> CO\nCO .> (Pay) : <<include>>\n@enduml").unwrap()[0];
        assert_eq!(s.kind, "Use Case Diagram");
        assert_eq!(s.nodes.len(), 3);
        assert_eq!(s.edges[1].elem, "Include");
    }

    #[test]
    fn reads_sequence_and_activity() {
        let s = &import("@startuml\nparticipant Alice\nAlice -> Bob : hello\nBob --> Alice : hi\n@enduml").unwrap()[0];
        assert_eq!((s.kind.as_str(), s.nodes.len(), s.edges.len()), ("Sequence Diagram", 2, 2));
        let s = &import("@startuml\nstart\n:Read;\nif (ok?) then (yes)\n  :Use;\nelse (no)\n  :Fix;\nendif\nstop\n@enduml").unwrap()[0];
        assert_eq!(s.kind, "Activity Diagram");
        // start, read, decision, use, fix, merge, stop
        assert_eq!(s.nodes.len(), 7);
        assert!(s.edges.iter().any(|e| e.name == "yes") && s.edges.iter().any(|e| e.name == "no"));
    }
}
