//! Mermaid: flowchart/graph, classDiagram, sequenceDiagram, stateDiagram, erDiagram, mindmap.

use super::{body_from, class_arrow, class_arrow_text, members, split_relation, unquote, Rel, Sketch};
use crate::catalog::{Catalog, Head, Kind, Line, Shape};
use crate::model::{Diagram, Node};
use std::collections::HashMap;
use std::fmt::Write;

const HEADERS: &[&str] = &["flowchart", "graph", "classDiagram", "sequenceDiagram", "stateDiagram", "erDiagram", "mindmap"];

/// Lines of the diagram without comments, front matter or a Markdown code fence.
fn lines(text: &str) -> Vec<String> {
    numbered(text).into_iter().map(|(_, l)| l).collect()
}

/// The same lines, each with its line number in the text (from 1).
fn numbered(text: &str) -> Vec<(usize, String)> {
    let mut out = vec![];
    let mut in_front = false;
    let mut fenced = text.contains("```mermaid");
    let mut inside = !fenced;
    for (i, raw) in text.lines().enumerate() {
        let l = raw.trim_end();
        let t = l.trim();
        if fenced {
            if t.starts_with("```mermaid") {
                inside = true;
                continue;
            }
            if inside && t.starts_with("```") {
                inside = false;
                fenced = false;
                continue;
            }
        }
        if !inside {
            continue;
        }
        if t == "---" && (i == 0 || in_front) {
            in_front = !in_front;
            continue;
        }
        if in_front || t.starts_with("%%") || t.is_empty() {
            continue;
        }
        out.push((i + 1, l.to_string()));
    }
    out
}

pub fn looks_like(text: &str) -> bool {
    lines(text).first().is_some_and(|l| HEADERS.iter().any(|h| l.trim().starts_with(h)))
}

pub fn import(text: &str) -> Result<Vec<Sketch>, String> {
    let ls = lines(text);
    let header = ls.first().ok_or("The Mermaid file is empty")?.trim().to_string();
    let body = &ls[1..];
    let s = if header.starts_with("flowchart") || header.starts_with("graph") {
        flowchart(body)
    } else if header.starts_with("classDiagram") {
        class_diagram(body)
    } else if header.starts_with("sequenceDiagram") {
        sequence(body)
    } else if header.starts_with("stateDiagram") {
        state(body, "State Machine Diagram")
    } else if header.starts_with("erDiagram") {
        er(body)
    } else if header.starts_with("mindmap") {
        mindmap(body)
    } else {
        return Err(format!("This kind of Mermaid diagram (\"{}\") isn't supported yet", header.split_whitespace().next().unwrap_or("")));
    };
    Ok(vec![s])
}

// ----- flowchart --------------------------------------------------------------

fn clean_label(s: &str) -> String {
    unquote(s).replace("#quot;", "\"").replace("<br/>", "\n").replace("<br>", "\n").replace("<br />", "\n")
}

/// Bracket pairs in the order they must be tried, with the shape they mean.
const BRACKETS: &[(&str, &str, &str)] = &[
    ("(((", ")))", "FlowchartOnPageReference"),
    ("([", "])", "FlowchartTerminator"),
    ("[[", "]]", "FlowchartPredefinedProcess"),
    ("[(", ")]", "FlowchartDatabase"),
    ("((", "))", "FlowchartOnPageReference"),
    ("{{", "}}", "FlowchartPreparation"),
    ("[/", "/]", "FlowchartData"),
    ("[\\", "\\]", "FlowchartData"),
    ("[/", "\\]", "FlowchartManualOperation"),
    ("[", "]", "FlowchartProcess"),
    ("(", ")", "FlowchartProcess"),
    ("{", "}", "FlowchartDecision"),
    (">", "]", "FlowchartProcess"),
];

fn is_id_char(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

/// A node reference at `i`: its id and, when written, its (label, shape).
fn node_ref(s: &[char], i: &mut usize) -> Option<(String, Option<(String, &'static str)>)> {
    while *i < s.len() && s[*i].is_whitespace() {
        *i += 1;
    }
    let start = *i;
    while *i < s.len() && (is_id_char(s[*i]) || (s[*i] == '-' && *i + 1 < s.len() && is_id_char(s[*i + 1]) && *i > start)) {
        *i += 1;
    }
    if *i == start {
        return None;
    }
    let id: String = s[start..*i].iter().collect();
    let rest: String = s[*i..].iter().collect();
    let mut shape = None;
    for (open, close, elem) in BRACKETS {
        if let Some(inner) = rest.strip_prefix(open) {
            let end = if let Some(quoted) = inner.strip_prefix('"') {
                quoted.find('"').map(|q| q + 2).and_then(|q| inner[q..].find(close).map(|c| q + c))
            } else {
                inner.find(close)
            };
            if let Some(end) = end {
                shape = Some((clean_label(&inner[..end]), *elem));
                *i += open.chars().count() + inner[..end].chars().count() + close.chars().count();
                break;
            }
        }
    }
    // ":::className" styling.
    if s.get(*i..*i + 3) == Some(&[':', ':', ':']) {
        *i += 3;
        while *i < s.len() && is_id_char(s[*i]) {
            *i += 1;
        }
    }
    Some((id, shape))
}

/// A link at `i`: (label, dashed, has_arrow).
fn link(s: &[char], i: &mut usize) -> Option<(String, bool, bool)> {
    while *i < s.len() && s[*i].is_whitespace() {
        *i += 1;
    }
    let start = *i;
    if *i < s.len() && matches!(s[*i], '<' | 'x' | 'o') && s.get(*i + 1).is_some_and(|c| matches!(c, '-' | '=' | '.')) {
        *i += 1;
    }
    let run_start = *i;
    while *i < s.len() && matches!(s[*i], '-' | '=' | '.' | '~') {
        *i += 1;
    }
    let run: String = s[run_start..*i].iter().collect();
    if run.len() < 2 {
        *i = start;
        return None;
    }
    let mut label = String::new();
    let mut arrow = false;
    if *i < s.len() && matches!(s[*i], '>' | 'x' | 'o') {
        arrow = s[*i] == '>';
        *i += 1;
    } else if matches!(run.as_str(), "--" | "==" | "-.") {
        // "-- text -->" form.
        let rest: String = s[*i..].iter().collect();
        let closers = ["-->", "---", "==>", "===", ".->", "-.-"];
        if let Some((pos, c)) = closers.iter().filter_map(|c| rest.find(c).map(|p| (p, *c))).min_by_key(|x| x.0) {
            label = clean_label(&rest[..pos]);
            arrow = c.ends_with('>');
            *i += rest[..pos].chars().count() + c.len();
            while *i < s.len() && matches!(s[*i], '-' | '=' | '.' | '>') {
                *i += 1;
            }
        }
    }
    while *i < s.len() && s[*i].is_whitespace() {
        *i += 1;
    }
    if *i < s.len() && s[*i] == '|' {
        let rest: String = s[*i + 1..].iter().collect();
        if let Some(end) = rest.find('|') {
            label = clean_label(&rest[..end]);
            *i += rest[..end].chars().count() + 2;
        }
    }
    Some((label, run.contains('.'), arrow))
}

/// Flowchart statements that draw nothing.
const FLOW_SKIP: &[&str] = &["subgraph", "end", "direction", "classDef", "class ", "style", "linkStyle", "click", "accTitle", "accDescr", "title"];

fn flowchart(body: &[String]) -> Sketch {
    let mut sk = Sketch::new("Flowchart", "Flowchart");
    const SKIP: &[&str] = FLOW_SKIP;
    for line in body {
        for stmt in line.split(';') {
            let t = stmt.trim();
            if t.is_empty() || SKIP.iter().any(|k| t == k.trim() || t.starts_with(k)) {
                continue;
            }
            let s: Vec<char> = t.chars().collect();
            let mut i = 0;
            let mut prev: Vec<String> = vec![];
            let mut pending: Option<(String, bool, bool)> = None;
            loop {
                let mut group = vec![];
                while let Some((id, shape)) = node_ref(&s, &mut i) {
                    let n = sk.node(&id, "FlowchartProcess");
                    if let Some((label, elem)) = shape {
                        n.name = label;
                        n.elem = elem.into();
                    }
                    group.push(id);
                    let mut j = i;
                    while j < s.len() && s[j].is_whitespace() {
                        j += 1;
                    }
                    if j < s.len() && s[j] == '&' {
                        i = j + 1;
                    } else {
                        break;
                    }
                }
                if group.is_empty() {
                    break;
                }
                if let Some((label, dashed, _arrow)) = pending.take() {
                    for a in &prev {
                        for b in &group {
                            let e = sk.edge("", a, b, &label);
                            if dashed {
                                e.elem = "Dependency".into();
                            }
                        }
                    }
                }
                prev = group;
                match link(&s, &mut i) {
                    Some(l) => pending = Some(l),
                    None => break,
                }
            }
        }
    }
    // Dashed links in a flowchart are still flow lines.
    for e in &mut sk.edges {
        e.elem.clear();
    }
    sk
}

// ----- class diagram ------------------------------------------------------------

fn class_key(sk: &mut Sketch, raw: &str) -> String {
    let raw = raw.trim();
    // Name["Label"], Name~T~, Name:::style
    let (key, label) = match raw.find('[') {
        Some(b) => (raw[..b].trim().to_string(), Some(clean_label(raw[b + 1..].trim_end_matches(']')))),
        None => (raw.to_string(), None),
    };
    let key = key.split(":::").next().unwrap_or("").replace('~', "").trim().trim_matches('`').to_string();
    let n = sk.node(&key, "Class");
    if let Some(l) = label {
        n.name = l;
    }
    key
}

fn apply_annotation(sk: &mut Sketch, key: &str, ann: &str) {
    let a = ann.trim().trim_start_matches("<<").trim_end_matches(">>").trim();
    let n = sk.node(key, "Class");
    match a.to_ascii_lowercase().as_str() {
        "interface" => n.elem = "InterfaceClass".into(),
        "enumeration" | "enum" => n.elem = "Enumeration".into(),
        _ => n.stereotype = a.to_string(),
    }
}

/// Class diagram statements that draw nothing.
const CLASS_SKIP: &[&str] = &["note", "direction", "classDef", "style", "click", "link ", "callback", "namespace", "cssClass"];

fn class_diagram(body: &[String]) -> Sketch {
    let mut sk = Sketch::new("Class Diagram", "Class Diagram");
    let mut members_of: HashMap<String, (Vec<String>, Vec<String>)> = HashMap::new();
    let mut open: Option<String> = None;
    let add_member = |m: &mut HashMap<String, (Vec<String>, Vec<String>)>, key: &str, line: &str| {
        let e = m.entry(key.to_string()).or_default();
        if line.contains('(') {
            e.1.push(line.to_string());
        } else {
            e.0.push(line.to_string());
        }
    };
    for line in body {
        let t = line.trim();
        if let Some(key) = open.clone() {
            if t.starts_with('}') {
                open = None;
            } else if t.starts_with("<<") {
                apply_annotation(&mut sk, &key, t);
            } else {
                add_member(&mut members_of, &key, t);
            }
            continue;
        }
        if CLASS_SKIP.iter().any(|k| t.starts_with(k)) || t == "}" {
            continue;
        }
        if let Some(rest) = t.strip_prefix("class ") {
            let rest = rest.trim();
            let (head, has_body) = match rest.strip_suffix('{') {
                Some(h) => (h.trim(), true),
                None => (rest, false),
            };
            let key = class_key(&mut sk, head);
            if has_body {
                open = Some(key);
            }
            continue;
        }
        if t.starts_with("<<") {
            if let Some(end) = t.find(">>") {
                let key = class_key(&mut sk, &t[end + 2..]);
                apply_annotation(&mut sk, &key, &t[..end + 2]);
            }
            continue;
        }
        if let Some((l, arrow, r, label, lm, rm)) = split_relation(t) {
            if let Some((rel, swap)) = class_arrow(&arrow) {
                let (lk, rk) = (class_key(&mut sk, &l), class_key(&mut sk, &r));
                let (from, to, fl, tl) = if swap { (rk, lk, rm, lm) } else { (lk, rk, lm, rm) };
                let e = sk.edge(rel.uml_elem(), &from, &to, &label);
                e.from_label = fl;
                e.to_label = tl;
                continue;
            }
        }
        if let Some(c) = t.find(':') {
            let key = class_key(&mut sk, &t[..c]);
            add_member(&mut members_of, &key, t[c + 1..].trim());
        }
    }
    for (key, (a, o)) in members_of {
        let n = sk.node(&key, "Class");
        n.body = body_from(&a, &o);
    }
    sk
}

// ----- sequence -----------------------------------------------------------------

/// First words of sequence diagram lines that draw nothing, and the message arrows.
const SEQUENCE_SKIP: &[&str] = &["loop", "alt", "else", "opt", "par", "and", "end", "critical", "break", "rect", "note", "Note", "activate", "deactivate", "autonumber", "box", "title", "link", "links", "create", "destroy", "option"];
const SEQUENCE_ARROWS: &[&str] = &["->>", "-->>", "->", "-->", "-x", "--x", "-)", "--)", "<<->>"];

fn sequence(body: &[String]) -> Sketch {
    let mut sk = Sketch::new("Sequence Diagram", "Sequence Diagram");
    const SKIP: &[&str] = SEQUENCE_SKIP;
    for line in body {
        let t = line.trim();
        let first = t.split_whitespace().next().unwrap_or("");
        if first == "participant" || first == "actor" {
            let rest = t[first.len()..].trim();
            let (key, label) = match rest.find(" as ") {
                Some(i) => (rest[..i].trim(), rest[i + 4..].trim()),
                None => (rest, rest),
            };
            let n = sk.node(key, "InteractionLifeLine");
            n.name = unquote(label);
            if first == "actor" {
                n.stereotype = "actor".into();
            }
            continue;
        }
        if SKIP.contains(&first) {
            continue;
        }
        let (head, text) = match t.find(':') {
            Some(i) => (&t[..i], t[i + 1..].trim()),
            None => (t, ""),
        };
        let Some(pos) = SEQUENCE_ARROWS.iter().filter_map(|a| head.find(a)).min() else { continue };
        let from = head[..pos].trim();
        let mut end = pos;
        let hb: Vec<char> = head.chars().collect();
        while end < hb.len() && matches!(hb[end], '-' | '>' | 'x' | ')' | '<') {
            end += 1;
        }
        let arrow: String = hb[pos..end].iter().collect();
        let to: String = hb[end..].iter().collect::<String>().trim().trim_start_matches(['+', '-']).trim().to_string();
        if from.is_empty() || to.is_empty() {
            continue;
        }
        sk.node(from, "InteractionLifeLine");
        sk.node(&to, "InteractionLifeLine");
        let elem = if arrow.starts_with("--") { "ReturnMessage" } else { "Message" };
        sk.edge(elem, from, &to, text);
    }
    sk
}

// ----- state --------------------------------------------------------------------

/// State diagram statements that draw nothing.
const STATE_SKIP: &[&str] = &["note", "direction", "classDef", "class ", "skinparam", "hide", "title", "end note"];

/// Shared with PlantUML, whose state syntax is the same.
pub fn state(body: &[String], kind: &str) -> Sketch {
    let mut sk = Sketch::new(kind, kind);
    let mut depth_names: Vec<String> = vec![];
    let endpoint = |sk: &mut Sketch, raw: &str, as_target: bool, scope: &str| -> String {
        let raw = raw.trim();
        if raw == "[*]" {
            let key = format!("{}{scope}", if as_target { "__end" } else { "__start" });
            let n = sk.node(&key, if as_target { "FinalState2" } else { "InitialPseudoState" });
            n.name.clear();
            key
        } else {
            let key = raw.split(":::").next().unwrap_or(raw).trim().trim_matches('"').to_string();
            sk.node(&key, "State2");
            key
        }
    };
    for line in body {
        let t = line.trim();
        if STATE_SKIP.iter().any(|k| t.starts_with(k)) || t == "--" || t == "||" {
            continue;
        }
        if t.starts_with('}') {
            depth_names.pop();
            continue;
        }
        let scope = depth_names.last().cloned().unwrap_or_default();
        if let Some(rest) = t.strip_prefix("state ") {
            let rest = rest.trim();
            let opens = rest.ends_with('{');
            let rest = rest.trim_end_matches('{').trim();
            let (key, label) = if let Some(i) = rest.find(" as ") {
                let (a, b) = (rest[..i].trim(), rest[i + 4..].trim());
                if a.starts_with('"') { (b.to_string(), unquote(a)) } else { (a.to_string(), unquote(b)) }
            } else {
                (rest.split_whitespace().next().unwrap_or("").to_string(), String::new())
            };
            let key = key.split_whitespace().next().unwrap_or("").to_string();
            if key.is_empty() {
                continue;
            }
            let elem = if rest.contains("<<choice>>") {
                "Choice"
            } else if rest.contains("<<fork>>") {
                "Fork"
            } else if rest.contains("<<join>>") {
                "Join"
            } else {
                "State2"
            };
            let n = sk.node(&key, elem);
            n.elem = elem.into();
            if !label.is_empty() {
                n.name = label;
            }
            if elem != "State2" {
                n.name.clear();
            }
            if opens {
                depth_names.push(key);
            }
            continue;
        }
        if let Some(pos) = t.find("-->").or_else(|| t.find("->")) {
            let alen = if t[pos..].starts_with("-->") { 3 } else { 2 };
            let (lhs, rest) = (&t[..pos], &t[pos + alen..]);
            let (rhs, label) = match rest.find(':') {
                Some(i) => (&rest[..i], rest[i + 1..].trim()),
                None => (rest, ""),
            };
            let a = endpoint(&mut sk, lhs, false, &scope);
            let b = endpoint(&mut sk, rhs, true, &scope);
            sk.edge("Transition2", &a, &b, label);
            continue;
        }
        if let Some(i) = t.find(':') {
            let key = t[..i].trim().to_string();
            if !key.is_empty() && !key.contains(' ') {
                let n = sk.node(&key, "State2");
                if !n.body.is_empty() {
                    n.body.push('\n');
                }
                n.body.push_str(t[i + 1..].trim());
            }
        }
    }
    sk
}

// ----- entity relationship ------------------------------------------------------------

fn entity_key(sk: &mut Sketch, raw: &str) -> String {
    let raw = raw.trim();
    let (key, label) = match raw.find('[') {
        Some(b) => (raw[..b].trim().to_string(), Some(clean_label(raw[b + 1..].trim_end_matches(']')))),
        None => (unquote(raw), None),
    };
    let n = sk.node(&key, "DBTable");
    if let Some(l) = label {
        n.name = l;
    }
    key
}

fn er(body: &[String]) -> Sketch {
    let mut sk = Sketch::new("Entity Relationship Diagram", "Entity Relationship Diagram");
    let mut open: Option<String> = None;
    for line in body {
        let t = line.trim();
        if let Some(key) = open.clone() {
            if t.starts_with('}') {
                open = None;
                continue;
            }
            let words: Vec<&str> = t.split_whitespace().collect();
            if words.len() >= 2 {
                let keys: Vec<&str> = words[2..].iter().copied().filter(|w| !w.starts_with('"')).collect();
                let mut l = format!("{} : {}", words[1], words[0]);
                if !keys.is_empty() {
                    l.push(' ');
                    l.push_str(&keys.join(" "));
                }
                let n = sk.node(&key, "DBTable");
                if !n.body.is_empty() {
                    n.body.push('\n');
                }
                n.body.push_str(&l);
            }
            continue;
        }
        if let Some(head) = t.strip_suffix('{') {
            open = Some(entity_key(&mut sk, head));
            continue;
        }
        let (main, label) = match t.find(':') {
            Some(i) => (&t[..i], unquote(&t[i + 1..])),
            None => (t, String::new()),
        };
        let parts: Vec<&str> = main.split_whitespace().collect();
        if parts.len() == 3 && (parts[1].contains("--") || parts[1].contains("..")) && parts[1].len() >= 6 {
            let rel = parts[1];
            let (lc, rc) = (&rel[..2], &rel[rel.len() - 2..]);
            let elem = match (lc.contains('}'), rc.contains('{')) {
                (false, false) => "OneToOneRelationship",
                (false, true) => "OneToManyRelationship",
                (true, false) => "ManyToOneRelationship",
                (true, true) => "ManyToManyRelationship",
            };
            let a = entity_key(&mut sk, parts[0]);
            let b = entity_key(&mut sk, parts[2]);
            sk.edge(elem, &a, &b, &label);
        } else if parts.len() == 1 {
            entity_key(&mut sk, parts[0]);
        }
    }
    sk
}

// ----- mind map -----------------------------------------------------------------

/// Text of a mind map line without its id, brackets, icons or classes.
pub fn mind_text(t: &str) -> String {
    let t = t.trim();
    if t.starts_with("::") {
        return String::new();
    }
    let t = t.split(":::").next().unwrap_or(t);
    for (open, close) in [("((", "))"), ("))", "(("), ("{{", "}}"), ("(", ")"), ("[", "]"), (")", "(")] {
        if let Some(i) = t.find(open) {
            if t.ends_with(close) && i + open.len() <= t.len() - close.len() {
                return clean_label(&t[i + open.len()..t.len() - close.len()]);
            }
        }
    }
    clean_label(t)
}

fn mindmap(body: &[String]) -> Sketch {
    let mut sk = Sketch::new("Mind Map", "Mind Map Diagram");
    let mut stack: Vec<(usize, String)> = vec![];
    for (i, line) in body.iter().enumerate() {
        let indent = line.len() - line.trim_start().len();
        let text = mind_text(line);
        if text.is_empty() {
            continue;
        }
        let key = format!("m{i}");
        sk.node(&key, "MindMapNode").name = text;
        while stack.last().is_some_and(|(d, _)| *d >= indent) {
            stack.pop();
        }
        if let Some((_, parent)) = stack.last() {
            let parent = parent.clone();
            sk.edge("MindConnector", &parent, &key, "");
        }
        stack.push((indent, key));
    }
    sk
}

// ----- checking -----------------------------------------------------------------

/// The first line of `text` the reader can't make sense of, as (line number from 1, what is
/// wrong), for text typed by hand. `kind` is the diagram type the text must describe. The
/// reader itself skips such lines without a word.
pub fn check(text: &str, kind: &str) -> Option<(usize, String)> {
    let ls = numbered(text);
    let Some((at, header)) = ls.first() else {
        return Some((text.lines().count().max(1), format!("Start with the diagram type: {}", header_for(kind))));
    };
    let h = header.trim();
    let found = if h.starts_with("flowchart") || h.starts_with("graph") {
        "Flowchart"
    } else if h.starts_with("classDiagram") {
        "Class Diagram"
    } else if h.starts_with("sequenceDiagram") {
        "Sequence Diagram"
    } else if h.starts_with("stateDiagram") {
        "State Machine Diagram"
    } else if h.starts_with("erDiagram") {
        "Entity Relationship Diagram"
    } else if h.starts_with("mindmap") {
        "Mind Map Diagram"
    } else {
        return Some((*at, format!("The first line names the diagram type: {}", header_for(kind))));
    };
    if found != kind {
        return Some((*at, format!("This is a {}, so the first line stays {}", kind.to_lowercase(), header_for(kind))));
    }
    let body = &ls[1..];
    match kind {
        "Flowchart" => check_flowchart(body),
        "Class Diagram" => check_class(body),
        "Sequence Diagram" => check_sequence(body),
        "State Machine Diagram" => check_state(body),
        "Entity Relationship Diagram" => check_er(body),
        _ => None,
    }
}

/// The line a diagram type's text starts with.
fn header_for(kind: &str) -> &'static str {
    match kind {
        "Class Diagram" => "classDiagram",
        "Sequence Diagram" => "sequenceDiagram",
        "State Machine Diagram" => "stateDiagram-v2",
        "Entity Relationship Diagram" => "erDiagram",
        "Mind Map Diagram" => "mindmap",
        _ => "flowchart TD",
    }
}

fn check_flowchart(body: &[(usize, String)]) -> Option<(usize, String)> {
    for (at, line) in body {
        for stmt in line.split(';') {
            let t = stmt.trim();
            if t.is_empty() || FLOW_SKIP.iter().any(|k| t == k.trim() || t.starts_with(k)) {
                continue;
            }
            let s: Vec<char> = t.chars().collect();
            let mut i = 0;
            let (mut nodes, mut dangling) = (0, false);
            loop {
                let mut group = 0;
                while node_ref(&s, &mut i).is_some() {
                    group += 1;
                    let mut j = i;
                    while j < s.len() && s[j].is_whitespace() {
                        j += 1;
                    }
                    if j < s.len() && s[j] == '&' {
                        i = j + 1;
                    } else {
                        break;
                    }
                }
                if group == 0 {
                    break;
                }
                nodes += group;
                dangling = link(&s, &mut i).is_some();
                if !dangling {
                    break;
                }
            }
            while i < s.len() && s[i].is_whitespace() {
                i += 1;
            }
            if dangling {
                return Some((*at, "This arrow has nothing to point at yet".into()));
            }
            if nodes == 0 || i < s.len() {
                return Some((*at, "Not a step or an arrow: write A[Text] or A --> B".into()));
            }
        }
    }
    None
}

fn check_class(body: &[(usize, String)]) -> Option<(usize, String)> {
    let mut open: Option<usize> = None;
    for (at, line) in body {
        let t = line.trim();
        if open.is_some() {
            if t.starts_with('}') {
                open = None;
            }
            continue;
        }
        if CLASS_SKIP.iter().any(|k| t.starts_with(k)) || t == "}" {
            continue;
        }
        if t == "class" {
            return Some((*at, "A class needs a name: class Name".into()));
        }
        if let Some(rest) = t.strip_prefix("class ") {
            let rest = rest.trim();
            if rest.trim_end_matches('{').trim().is_empty() {
                return Some((*at, "A class needs a name: class Name".into()));
            }
            if rest.ends_with('{') {
                open = Some(*at);
            }
            continue;
        }
        if t.starts_with("<<") {
            match t.find(">>") {
                Some(end) if !t[end + 2..].trim().is_empty() => continue,
                _ => return Some((*at, "An annotation names its class: <<interface>> Name".into())),
            }
        }
        if let Some((_, arrow, ..)) = split_relation(t) {
            if class_arrow(&arrow).is_some() {
                continue;
            }
            return Some((*at, format!("“{arrow}” isn't an arrow: try --|>, *--, o--, --> or ..>")));
        }
        match t.find(':') {
            Some(c) if !t[..c].trim().is_empty() && !t[..c].trim().contains(char::is_whitespace) => continue,
            _ => return Some((*at, "Not a class, a member or a relationship: write A --> B or A : +member".into())),
        }
    }
    open.map(|at| (at, "This class's { is never closed with }".into()))
}

fn check_sequence(body: &[(usize, String)]) -> Option<(usize, String)> {
    for (at, line) in body {
        let t = line.trim();
        let first = t.split_whitespace().next().unwrap_or("");
        if first == "participant" || first == "actor" {
            if t[first.len()..].trim().is_empty() {
                return Some((*at, format!("Who is it? Write {first} Name")));
            }
            continue;
        }
        if SEQUENCE_SKIP.contains(&first) {
            continue;
        }
        let head = t.split(':').next().unwrap_or(t);
        let ends = SEQUENCE_ARROWS.iter().filter_map(|a| head.find(a)).min().map(|pos| {
            let to = head[pos..].trim_start_matches(['-', '>', 'x', ')', '<']).trim_start_matches(['+', '-']).trim();
            (head[..pos].trim().is_empty(), to.is_empty())
        });
        match ends {
            Some((false, false)) => {}
            Some(_) => return Some((*at, "A message needs both ends: Alice->>Bob: Hello".into())),
            None => return Some((*at, "Not a message: write Alice->>Bob: Hello".into())),
        }
    }
    None
}

/// Shared with PlantUML, like `state`.
pub fn check_state(body: &[(usize, String)]) -> Option<(usize, String)> {
    for (at, line) in body {
        let t = line.trim();
        if STATE_SKIP.iter().any(|k| t.starts_with(k)) || t == "--" || t == "||" || t.starts_with('}') {
            continue;
        }
        if t == "state" {
            return Some((*at, "A state needs a name: state Name".into()));
        }
        if let Some(rest) = t.strip_prefix("state ") {
            if rest.trim().trim_end_matches('{').trim().is_empty() {
                return Some((*at, "A state needs a name: state Name".into()));
            }
            continue;
        }
        if let Some(pos) = t.find("-->").or_else(|| t.find("->")) {
            let alen = if t[pos..].starts_with("-->") { 3 } else { 2 };
            let to = t[pos + alen..].split(':').next().unwrap_or("");
            if t[..pos].trim().is_empty() || to.trim().is_empty() {
                return Some((*at, "A transition needs both ends: Idle --> Busy".into()));
            }
            continue;
        }
        match t.find(':') {
            Some(i) if !t[..i].trim().is_empty() && !t[..i].trim().contains(' ') => {}
            _ => return Some((*at, "Not a state or a transition: write Idle --> Busy".into())),
        }
    }
    None
}

fn check_er(body: &[(usize, String)]) -> Option<(usize, String)> {
    let mut open: Option<usize> = None;
    for (at, line) in body {
        let t = line.trim();
        if open.is_some() {
            if t.starts_with('}') {
                open = None;
            } else if t.split_whitespace().count() < 2 {
                return Some((*at, "A column has a type and a name: string title".into()));
            }
            continue;
        }
        if let Some(head) = t.strip_suffix('{') {
            if head.trim().is_empty() {
                return Some((*at, "An entity needs a name before {".into()));
            }
            open = Some(*at);
            continue;
        }
        let main = t.split(':').next().unwrap_or(t);
        let parts: Vec<&str> = main.split_whitespace().collect();
        let relation = parts.len() == 3 && (parts[1].contains("--") || parts[1].contains("..")) && parts[1].len() >= 6;
        if !relation && parts.len() != 1 {
            return Some((*at, "Not an entity or a relationship: write BOOK ||--o{ LOAN : has".into()));
        }
    }
    open.map(|at| (at, "This entity's { is never closed with }".into()))
}

// ----- export -------------------------------------------------------------------

fn label(s: &str) -> String {
    s.replace('"', "#quot;").replace('\n', "<br>")
}

/// An id that's safe in every Mermaid diagram type.
fn mid(n: &Node) -> String {
    let clean: String = n.name.chars().filter(|c| c.is_ascii_alphanumeric() || *c == '_').collect();
    if !clean.is_empty() && clean == n.name && !clean.chars().next().unwrap().is_ascii_digit() && !matches!(clean.as_str(), "end" | "class" | "graph" | "style" | "state" | "note") {
        clean
    } else {
        format!("n{}", n.id)
    }
}

fn ids(d: &Diagram) -> HashMap<u64, String> {
    let mut seen: HashMap<String, u32> = HashMap::new();
    d.nodes
        .iter()
        .map(|n| {
            let mut id = mid(n);
            let c = seen.entry(id.clone()).or_default();
            *c += 1;
            if *c > 1 {
                id = format!("n{}", n.id);
            }
            (n.id, id)
        })
        .collect()
}

pub fn export(d: &Diagram, cat: &Catalog) -> String {
    let shape_of = |n: &Node| cat.spec(&n.elem).shape();
    let classifiers = d.nodes.iter().filter(|n| shape_of(n) == Shape::Classifier).count();
    match d.kind.as_str() {
        "Sequence Diagram" => sequence_out(d, cat),
        "State Machine Diagram" => state_out(d, cat),
        "Entity Relationship Diagram" => er_out(d),
        "Mind Map Diagram" => mind_out(d),
        _ if d.kind == "Class Diagram" || classifiers * 2 > d.nodes.len() => class_out(d, cat),
        _ => flowchart_out(d, cat),
    }
}

fn flowchart_out(d: &Diagram, cat: &Catalog) -> String {
    let id = ids(d);
    let mut s = format!("---\ntitle: {}\n---\nflowchart TD\n", d.name.replace('\n', " "));
    for n in &d.nodes {
        let spec = cat.spec(&n.elem);
        let text = label(if n.name.is_empty() { &spec.label } else { &n.name });
        let (o, c) = match spec.shape() {
            Shape::Diamond | Shape::DoubleDiamond => ("{", "}"),
            Shape::Ellipse | Shape::Circle | Shape::DoubleEllipse | Shape::EventStart | Shape::EventEnd | Shape::EventIntermediate | Shape::InitialDot | Shape::Bullseye | Shape::DashedEllipse => ("((", "))"),
            Shape::Stadium | Shape::RoundRect => ("([", "])"),
            Shape::Cylinder | Shape::Pipe | Shape::StoredData => ("[(", ")]"),
            Shape::Parallelogram => ("[/", "/]"),
            Shape::Hexagon => ("{{", "}}"),
            Shape::Subroutine | Shape::SubProcess => ("[[", "]]"),
            _ => ("[", "]"),
        };
        let _ = writeln!(s, "    {}{o}\"{text}\"{c}", id[&n.id]);
    }
    for e in &d.edges {
        let (Some(a), Some(b)) = (id.get(&e.from), id.get(&e.to)) else { continue };
        let arrow = match cat.spec(&e.elem).kind {
            Kind::Edge(st) => match (st.line, st.head) {
                (Line::Dashed | Line::Dotted, Head::None) => "-.-",
                (Line::Dashed | Line::Dotted, _) => "-.->",
                (Line::Thick, _) => "==>",
                (_, Head::None) => "---",
                _ => "-->",
            },
            _ => "-->",
        };
        if e.name.is_empty() {
            let _ = writeln!(s, "    {a} {arrow} {b}");
        } else {
            let _ = writeln!(s, "    {a} {arrow}|\"{}\"| {b}", label(&e.name));
        }
    }
    s
}

fn class_out(d: &Diagram, cat: &Catalog) -> String {
    let id = ids(d);
    let mut s = format!("---\ntitle: {}\n---\nclassDiagram\n", d.name.replace('\n', " "));
    for n in d.nodes.iter().filter(|n| cat.spec(&n.elem).shape() == Shape::Classifier) {
        let k = &id[&n.id];
        let ann = if n.elem == "InterfaceClass" {
            "interface".to_string()
        } else if n.elem == "Enumeration" {
            "enumeration".to_string()
        } else {
            n.stereotype.clone()
        };
        let (attrs, ops) = members(&n.body);
        let lines: Vec<&String> = attrs.iter().chain(&ops).collect();
        // A class under its own name is written as one block; a member holding a brace, or a
        // class with a label, takes a line for each part.
        if *k == n.name && !(ann.is_empty() && lines.is_empty()) && lines.iter().all(|m| !m.contains(['{', '}'])) {
            let _ = writeln!(s, "    class {k} {{");
            if !ann.is_empty() {
                let _ = writeln!(s, "        <<{ann}>>");
            }
            for m in lines {
                let _ = writeln!(s, "        {m}");
            }
            s.push_str("    }\n");
            continue;
        }
        if *k == n.name {
            let _ = writeln!(s, "    class {k}");
        } else {
            let _ = writeln!(s, "    class {k}[\"{}\"]", label(&n.name));
        }
        if !ann.is_empty() {
            let _ = writeln!(s, "    <<{ann}>> {k}");
        }
        for m in lines {
            let _ = writeln!(s, "    {k} : {m}");
        }
    }
    for e in &d.edges {
        let (Some(a), Some(b)) = (id.get(&e.from), id.get(&e.to)) else { continue };
        let (Some(na), Some(nb)) = (d.node(e.from), d.node(e.to)) else { continue };
        if [na, nb].iter().any(|n| cat.spec(&n.elem).shape() != Shape::Classifier) {
            continue;
        }
        let rel = Rel::of(&e.elem, cat);
        let fl = if e.from_label.is_empty() { String::new() } else { format!(" \"{}\"", e.from_label) };
        let tl = if e.to_label.is_empty() { String::new() } else { format!("\"{}\" ", e.to_label) };
        let name = if e.name.is_empty() { String::new() } else { format!(" : {}", e.name.replace('\n', " ")) };
        let _ = writeln!(s, "    {a}{fl} {} {tl}{b}{name}", class_arrow_text(rel));
    }
    s
}

fn sequence_out(d: &Diagram, cat: &Catalog) -> String {
    let id = ids(d);
    let mut s = String::from("sequenceDiagram\n");
    let mut people: Vec<&Node> = d.nodes.iter().filter(|n| d.edges.iter().any(|e| e.from == n.id || e.to == n.id) || crate::shapes::is_lifeline(cat.spec(&n.elem).shape())).collect();
    people.sort_by(|a, b| a.rect[0].total_cmp(&b.rect[0]));
    for n in &people {
        let word = if n.stereotype == "actor" || n.elem.contains("Actor") { "actor" } else { "participant" };
        let _ = writeln!(s, "    {word} {} as {}", id[&n.id], n.name.replace('\n', " "));
    }
    for e in &d.edges {
        let (Some(a), Some(b)) = (id.get(&e.from), id.get(&e.to)) else { continue };
        let arrow = if Rel::of(&e.elem, cat) == Rel::Dependency || e.elem.contains("Return") { "-->>" } else { "->>" };
        let _ = writeln!(s, "    {a}{arrow}{b}: {}", e.name.replace('\n', " "));
    }
    s
}

fn state_out(d: &Diagram, cat: &Catalog) -> String {
    let id = ids(d);
    let mut s = String::from("stateDiagram-v2\n");
    let point = |n: &Node| match cat.spec(&n.elem).shape() {
        Shape::InitialDot | Shape::Bullseye => Some("[*]".to_string()),
        _ => None,
    };
    for n in &d.nodes {
        if point(n).is_some() {
            continue;
        }
        let k = &id[&n.id];
        let tag = match n.elem.as_str() {
            "Choice" | "Junction" => " <<choice>>",
            "Fork" => " <<fork>>",
            "Join" => " <<join>>",
            _ => "",
        };
        if !tag.is_empty() {
            let _ = writeln!(s, "    state {k}{tag}");
        } else if *k != n.name {
            let _ = writeln!(s, "    state \"{}\" as {k}", n.name.replace('"', "'").replace('\n', " "));
        } else {
            let _ = writeln!(s, "    state {k}");
        }
        for l in n.body.lines().filter(|l| !l.trim().is_empty() && l.trim() != "--") {
            let _ = writeln!(s, "    {k} : {}", l.trim());
        }
    }
    for e in &d.edges {
        let (Some(na), Some(nb)) = (d.node(e.from), d.node(e.to)) else { continue };
        let a = point(na).unwrap_or_else(|| id[&na.id].clone());
        let b = point(nb).unwrap_or_else(|| id[&nb.id].clone());
        let name = if e.name.is_empty() { String::new() } else { format!(" : {}", e.name.replace('\n', " ")) };
        let _ = writeln!(s, "    {a} --> {b}{name}");
    }
    s
}

fn er_out(d: &Diagram) -> String {
    let id = ids(d);
    let mut s = String::from("erDiagram\n");
    for n in &d.nodes {
        let k = &id[&n.id];
        let head = if *k == n.name { k.clone() } else { format!("{k}[\"{}\"]", n.name.replace('"', "'")) };
        let cols: Vec<String> = n
            .body
            .lines()
            .map(str::trim)
            .filter(|l| !l.is_empty() && *l != "--")
            .map(|l| {
                let (name, rest) = l.split_once(':').unwrap_or((l, "string"));
                let mut words = rest.split_whitespace();
                let ty = words.next().unwrap_or("string");
                let keys: Vec<&str> = words.filter(|w| matches!(*w, "PK" | "FK" | "UK")).collect();
                let name: String = name.trim().chars().map(|c| if c.is_alphanumeric() || c == '_' { c } else { '_' }).collect();
                let ty: String = ty.chars().map(|c| if c.is_alphanumeric() || c == '_' { c } else { '_' }).collect();
                format!("        {ty} {name}{}", if keys.is_empty() { String::new() } else { format!(" {}", keys.join(",")) })
            })
            .collect();
        if cols.is_empty() {
            let _ = writeln!(s, "    {head}");
        } else {
            let _ = writeln!(s, "    {head} {{\n{}\n    }}", cols.join("\n"));
        }
    }
    for e in &d.edges {
        let (Some(a), Some(b)) = (id.get(&e.from), id.get(&e.to)) else { continue };
        let rel = match e.elem.as_str() {
            "OneToManyRelationship" => "||--o{",
            "ManyToOneRelationship" => "}o--||",
            "ManyToManyRelationship" => "}o--o{",
            _ => "||--||",
        };
        let name = if e.name.is_empty() { "relates".to_string() } else { format!("\"{}\"", e.name.replace('"', "'")) };
        let _ = writeln!(s, "    {a} {rel} {b} : {name}");
    }
    s
}

fn mind_out(d: &Diagram) -> String {
    let mut s = String::from("mindmap\n");
    let children = |id: u64| d.edges.iter().filter(move |e| e.from == id).map(|e| e.to);
    let roots: Vec<u64> = d.nodes.iter().filter(|n| !d.edges.iter().any(|e| e.to == n.id)).map(|n| n.id).collect();
    let mut seen = std::collections::HashSet::new();
    fn walk(d: &Diagram, id: u64, depth: usize, s: &mut String, seen: &mut std::collections::HashSet<u64>, children: &dyn Fn(u64) -> Vec<u64>) {
        if !seen.insert(id) {
            return;
        }
        let Some(n) = d.node(id) else { return };
        let text = n.name.replace(['(', ')', '[', ']', '{', '}'], " ").replace('\n', " ");
        let line = if depth == 1 { format!("root(({}))", text.trim()) } else { text.trim().to_string() };
        let _ = writeln!(s, "{}{}", "  ".repeat(depth), line);
        for c in children(id) {
            walk(d, c, depth + 1, s, seen, children);
        }
    }
    let kids = |id: u64| children(id).collect::<Vec<_>>();
    // Mermaid allows one root; extra roots hang under the first.
    if let Some(&first) = roots.first() {
        walk(d, first, 1, &mut s, &mut seen, &kids);
        for &r in &roots[1..] {
            walk(d, r, 2, &mut s, &mut seen, &kids);
        }
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_flowchart() {
        let s = &import("flowchart LR\n  A[Start] --> B{Ok?}\n  B -->|yes| C([Done])\n  B -- no --> A & C\n").unwrap()[0];
        assert_eq!(s.nodes.len(), 3);
        assert_eq!(s.edges.len(), 4);
        assert_eq!(s.nodes[1].elem, "FlowchartDecision");
        assert_eq!(s.edges[1].name, "yes");
        assert_eq!(s.edges[2].name, "no");
    }

    #[test]
    fn reads_class_diagram() {
        let s = &import("classDiagram\n  class Animal {\n    +String name\n    +eat() void\n  }\n  <<interface>> Pet\n  Animal <|-- Duck\n  Animal \"1\" *-- \"many\" Leg : has\n").unwrap()[0];
        let animal = s.nodes.iter().find(|n| n.key == "Animal").unwrap();
        assert_eq!(animal.body, "+String name\n--\n+eat() void");
        assert_eq!(s.nodes.iter().find(|n| n.key == "Pet").unwrap().elem, "InterfaceClass");
        assert_eq!((s.edges[0].from.as_str(), s.edges[0].elem.as_str()), ("Duck", "Generalization"));
        assert_eq!((s.edges[1].from.as_str(), s.edges[1].to_label.as_str()), ("Animal", "many"));
    }

    #[test]
    fn reads_sequence_state_er_mindmap() {
        let s = &import("sequenceDiagram\n  actor A as Alice\n  A->>+B: Hi\n  B-->>-A: Hello\n").unwrap()[0];
        assert_eq!((s.nodes.len(), s.edges.len(), s.edges[1].elem.as_str()), (2, 2, "ReturnMessage"));
        let s = &import("stateDiagram-v2\n  [*] --> Idle\n  Idle --> Busy : go\n  Busy --> [*]\n").unwrap()[0];
        assert_eq!((s.nodes.len(), s.edges.len()), (4, 3));
        let s = &import("erDiagram\n  CUSTOMER ||--o{ ORDER : places\n  CUSTOMER {\n    string name PK\n  }\n").unwrap()[0];
        assert_eq!(s.edges[0].elem, "OneToManyRelationship");
        assert_eq!(s.nodes[0].body, "name : string PK");
        let s = &import("mindmap\n  root((Plan))\n    Goals\n      Speed\n    Risks\n").unwrap()[0];
        assert_eq!((s.nodes.len(), s.edges.len(), s.nodes[0].name.as_str()), (4, 3, "Plan"));
    }
}
