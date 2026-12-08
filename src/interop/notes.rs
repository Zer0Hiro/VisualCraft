//! Layout notes for text formats (Mermaid, PlantUML, DOT) that have nowhere to keep where a
//! shape sits, its colour or its extra details. They are written as comment lines other
//! tools skip, and read back when VisualCraft opens the file:
//!
//! ```text
//! %% vc:shape "Order" 40 60 160 90 #FFCC00FF
//! %% vc:doc "Order" "Placed by a customer"
//! %% vc:detail "Order" "Level" "User goal"
//! ```
//!
//! Shapes are matched by name; repeated names match in the order they were written.

use super::Sketch;
use crate::model::Diagram;
use std::collections::HashMap;
use std::fmt::Write;

fn q(s: &str) -> String {
    format!("\"{}\"", s.replace('\\', "\\\\").replace('"', "\\\"").replace('\n', "\\n").replace('\r', ""))
}

/// The note lines for a diagram, each starting with the format's comment marker.
pub fn write(d: &Diagram, comment: &str) -> String {
    let mut s = String::new();
    for n in d.nodes.iter().filter(|n| !n.name.trim().is_empty()) {
        let [x, y, w, h] = n.rect;
        let fill = n.fill.map(|c| format!(" #{:02X}{:02X}{:02X}{:02X}", c[0], c[1], c[2], c[3])).unwrap_or_default();
        let _ = writeln!(s, "{comment} vc:shape {} {x} {y} {w} {h}{fill}", q(&n.name));
        if !n.doc.is_empty() {
            let _ = writeln!(s, "{comment} vc:doc {} {}", q(&n.name), q(&n.doc));
        }
        for (k, v) in &n.props {
            let _ = writeln!(s, "{comment} vc:detail {} {} {}", q(&n.name), q(k), q(v));
        }
    }
    s
}

/// `text` with `lines` put before the last line that starts with `marker` (or at the end).
pub fn insert_before(text: &str, marker: &str, lines: &str) -> String {
    match text.rfind(&format!("\n{marker}")) {
        Some(i) => format!("{}\n{}{}", &text[..i], lines, &text[i + 1..]),
        None => format!("{text}{lines}"),
    }
}

/// Split a note into words; quoted words keep their spaces and escapes.
fn words(s: &str) -> Vec<String> {
    let mut out = vec![];
    let mut it = s.chars().peekable();
    while let Some(&c) = it.peek() {
        if c.is_whitespace() {
            it.next();
            continue;
        }
        let mut w = String::new();
        if c == '"' {
            it.next();
            while let Some(c) = it.next() {
                match c {
                    '"' => break,
                    '\\' => match it.next() {
                        Some('n') => w.push('\n'),
                        Some(o) => w.push(o),
                        None => {}
                    },
                    o => w.push(o),
                }
            }
        } else {
            while let Some(&c) = it.peek() {
                if c.is_whitespace() {
                    break;
                }
                w.push(c);
                it.next();
            }
        }
        out.push(w);
    }
    out
}

fn hex(s: &str) -> Option<[u8; 4]> {
    let h = s.strip_prefix('#')?;
    let b = |i: usize| u8::from_str_radix(h.get(i..i + 2)?, 16).ok();
    match h.len() {
        8 => Some([b(0)?, b(2)?, b(4)?, b(6)?]),
        6 => Some([b(0)?, b(2)?, b(4)?, 255]),
        _ => None,
    }
}

/// Exporters may soften quotes in names; compare names the same way.
fn same(a: &str, b: &str) -> bool {
    let norm = |s: &str| s.trim().replace('"', "'").replace("\\n", "\n");
    norm(a) == norm(b)
}

/// Apply every note in `text` to the matching shapes of `sketch`.
pub fn apply(text: &str, sketch: &mut Sketch) {
    // Which occurrence of a name each kind of note has reached.
    let mut seen: HashMap<(&'static str, String), usize> = HashMap::new();
    for line in text.lines() {
        let t = line.trim();
        let Some(rest) = ["%%", "//", "'"].iter().find_map(|c| t.strip_prefix(c)).map(str::trim) else { continue };
        let Some(rest) = rest.strip_prefix("vc:") else { continue };
        let w = words(rest);
        let (kind, name) = match (w.first().map(String::as_str), w.get(1)) {
            (Some("shape"), Some(n)) => ("shape", n.clone()),
            (Some("doc"), Some(n)) => ("doc", n.clone()),
            (Some("detail"), Some(n)) => ("detail", n.clone()),
            _ => continue,
        };
        // A detail line repeats for each key; it belongs to the shape the last shape note named.
        let nth = if kind == "detail" || kind == "doc" {
            seen.get(&("shape", name.clone())).map(|c| c.saturating_sub(1)).unwrap_or(0)
        } else {
            let c = seen.entry((kind, name.clone())).or_insert(0);
            *c += 1;
            *c - 1
        };
        let Some(node) = sketch.nodes.iter_mut().filter(|n| same(&n.name, &name)).nth(nth) else { continue };
        match kind {
            "shape" => {
                let nums: Vec<f32> = w[2..].iter().take(4).filter_map(|v| v.parse().ok()).collect();
                if let [x, y, wd, h] = nums[..] {
                    if wd > 0.0 && h > 0.0 {
                        node.rect = Some([x, y, wd, h]);
                    }
                }
                if let Some(c) = w.get(6).and_then(|v| hex(v)) {
                    node.fill = Some(c);
                }
            }
            "doc" => node.doc = w.get(2).cloned().unwrap_or_default(),
            _ => {
                if let (Some(k), Some(v)) = (w.get(2), w.get(3)) {
                    match node.props.iter_mut().find(|(pk, _)| pk == k) {
                        Some(p) => p.1 = v.clone(),
                        None => node.props.push((k.clone(), v.clone())),
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn words_and_colours() {
        assert_eq!(words(r#"shape "A \"b\"" 1 2"#), vec!["shape", "A \"b\"", "1", "2"]);
        assert_eq!(hex("#FF000080"), Some([255, 0, 0, 128]));
        assert_eq!(insert_before("@startuml\nA\n@enduml\n", "@enduml", "' x\n"), "@startuml\nA\n' x\n@enduml\n");
    }
}
