//! A diagram and its Mermaid or PlantUML text, kept in step both ways (the text editor pane).
//!
//! `write` gives a diagram's text. `apply` reads edited text back into the diagram it came
//! from, changing only what the edit changed: a shape whose name stays keeps its place, size,
//! colour and details, a renamed shape stays where it is, new shapes are placed beside the
//! rest, and shapes the text has no word for (notes in a class diagram, say) are left alone.
//! Text the reader can't follow is refused with the line it stumbled on.

use super::{default_connector, mermaid, natural_size, plantuml, wants_horizontal, Format, SEdge, SNode, Sketch};
use crate::catalog::{Catalog, Shape};
use crate::layout;
use crate::model::{Diagram, Edge, Node};
use crate::shapes;
use eframe::egui::{pos2, vec2, Rect};
use std::collections::HashSet;

/// The languages the text editor writes and reads.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, serde::Serialize, serde::Deserialize)]
pub enum Lang {
    #[default]
    Mermaid,
    PlantUml,
}

impl Lang {
    pub const ALL: [Lang; 2] = [Lang::Mermaid, Lang::PlantUml];

    pub fn label(self) -> &'static str {
        match self {
            Lang::Mermaid => "Mermaid",
            Lang::PlantUml => "PlantUML",
        }
    }

    fn format(self) -> Format {
        match self {
            Lang::Mermaid => Format::Mermaid,
            Lang::PlantUml => Format::PlantUml,
        }
    }

    /// The diagram types this language can describe well enough to edit them as text.
    pub fn kinds(self) -> &'static [&'static str] {
        match self {
            Lang::Mermaid => &["Class Diagram", "Sequence Diagram", "State Machine Diagram", "Entity Relationship Diagram", "Mind Map Diagram", "Flowchart"],
            Lang::PlantUml => &["Class Diagram", "Sequence Diagram", "State Machine Diagram", "Entity Relationship Diagram", "Mind Map Diagram", "Use Case Diagram", "Component Diagram", "Deployment Diagram"],
        }
    }
}

/// Why text couldn't be read: the line (from 1) and what is wrong with it.
#[derive(Clone, PartialEq, Debug)]
pub struct TextError {
    pub line: usize,
    pub message: String,
}

/// Whether `d` can be edited as text in `lang`.
pub fn supports(d: &Diagram, lang: Lang, cat: &Catalog) -> bool {
    // A diagram of mostly classes is written as a class diagram whatever its type; only a real
    // class diagram reads back as one.
    let classes = d.nodes.iter().filter(|n| cat.spec(&n.elem).shape() == Shape::Classifier).count();
    lang.kinds().contains(&d.kind.as_str()) && (d.kind == "Class Diagram" || classes * 2 <= d.nodes.len())
}

/// The diagram as text, without the layout notes a saved file carries.
pub fn write(d: &Diagram, lang: Lang, cat: &Catalog) -> String {
    match lang {
        Lang::Mermaid => mermaid::export(d, cat),
        Lang::PlantUml => plantuml::export(d, cat),
    }
}

/// Read text as a diagram of type `kind`, skipping what the reader doesn't know.
fn parse(text: &str, lang: Lang, kind: &str) -> Sketch {
    match lang {
        Lang::Mermaid => mermaid::import(text).ok().and_then(|mut s| s.pop()).unwrap_or_default(),
        Lang::PlantUml => plantuml::import_as(text, kind),
    }
}

/// Read text typed by hand, or say which line is wrong.
fn read(text: &str, lang: Lang, kind: &str) -> Result<Sketch, TextError> {
    let wrong = match lang {
        Lang::Mermaid => mermaid::check(text, kind),
        Lang::PlantUml => plantuml::check(text, kind),
    };
    match wrong {
        Some((line, message)) => Err(TextError { line, message }),
        None => Ok(parse(text, lang, kind)),
    }
}

/// The diagram's name as the text gives it: Mermaid's `title:` up front, PlantUML's `title`.
fn title(text: &str, lang: Lang) -> Option<String> {
    let mut lines = text.lines().map(str::trim);
    let found = match lang {
        Lang::Mermaid => {
            if lines.next() != Some("---") {
                return None;
            }
            lines.take_while(|l| *l != "---").find_map(|l| l.strip_prefix("title:"))
        }
        Lang::PlantUml => lines.find_map(|l| l.strip_prefix("title ")),
    };
    found.map(|t| t.trim().to_string()).filter(|t| !t.is_empty())
}

/// Names as the writers soften them, so a shape and its written name compare equal.
fn norm(s: &str) -> String {
    s.replace('"', "'").replace(['(', ')', '[', ']', '{', '}', '\n'], " ").split_whitespace().collect::<Vec<_>>().join(" ")
}

fn same_nodes(a: &SNode, b: &SNode) -> bool {
    (&a.key, &a.elem, &a.name, &a.stereotype, &a.body) == (&b.key, &b.elem, &b.name, &b.stereotype, &b.body)
}

fn same_edges(a: &SEdge, b: &SEdge) -> bool {
    (&a.elem, &a.from, &a.to, &a.name, &a.from_label, &a.to_label) == (&b.elem, &b.from, &b.to, &b.name, &b.from_label, &b.to_label)
}

/// For each item of `new`, the item of `old` it continues, each `old` item taken once.
/// `passes` are tried in order, each over what the earlier ones left.
fn pair<A, B>(new: &[A], old: &[B], passes: &[&dyn Fn(&A, &B) -> bool]) -> Vec<Option<usize>> {
    let mut found: Vec<Option<usize>> = vec![None; new.len()];
    let mut taken = vec![false; old.len()];
    for pass in passes {
        for (i, a) in new.iter().enumerate() {
            if found[i].is_some() {
                continue;
            }
            if let Some(j) = (0..old.len()).find(|&j| !taken[j] && pass(a, &old[j])) {
                found[i] = Some(j);
                taken[j] = true;
            }
        }
    }
    found
}

/// The diagram `d` after its text was edited to `text`, or None when the edit changes nothing
/// in it. `new_id` gives out ids for new shapes and connectors.
pub fn apply(d: &Diagram, text: &str, lang: Lang, cat: &Catalog, new_id: &mut dyn FnMut() -> u64) -> Result<Option<Diagram>, TextError> {
    let new = read(text, lang, &d.kind)?;
    // What the text said before the edit; the differences from it are the edit.
    let before = write(d, lang, cat);
    let base = parse(&before, lang, &d.kind);
    let renamed = title(text, lang).filter(|t| Some(t) != title(&before, lang).as_ref());
    let unchanged = base.nodes.len() == new.nodes.len()
        && base.edges.len() == new.edges.len()
        && base.nodes.iter().zip(&new.nodes).all(|(a, b)| same_nodes(a, b))
        && base.edges.iter().zip(&new.edges).all(|(a, b)| same_edges(a, b));
    if unchanged && renamed.is_none() {
        return Ok(None);
    }

    // The diagram's shapes behind the old text, by name; shapes of the same name in order.
    let label = |n: &Node| if n.name.is_empty() { cat.spec(&n.elem).label } else { n.name.clone() };
    let base_node: Vec<Option<usize>> = pair(
        &base.nodes,
        &d.nodes,
        &[&|b: &SNode, n: &Node| norm(&b.name) == norm(&n.name) && b.elem == n.elem, &|b: &SNode, n: &Node| norm(&b.name) == norm(&n.name), &|b: &SNode, n: &Node| norm(&b.name) == norm(&label(n))],
    );
    let node_of = |sk: &Sketch, key: &str| sk.nodes.iter().position(|n| n.key == key);
    let ends = |sk: &Sketch, e: &SEdge| Some((node_of(sk, &e.from)?, node_of(sk, &e.to)?));
    let base_edge: Vec<Option<usize>> = pair(&base.edges, &d.edges, &[&|b: &SEdge, e: &Edge| {
        let shape = |i: usize| base_node[i].map(|j| d.nodes[j].id);
        ends(&base, b).is_some_and(|(f, t)| shape(f) == Some(e.from) && shape(t) == Some(e.to))
    }]);

    // The new text's shapes against the old text's: the same name first, then the same id with
    // another label; whatever is left over on both sides in equal numbers was renamed.
    let mut continues: Vec<Option<usize>> = pair(
        &new.nodes,
        &base.nodes,
        &[&|n: &SNode, b: &SNode| n.key == b.key && n.name == b.name, &|n: &SNode, b: &SNode| n.name == b.name, &|n: &SNode, b: &SNode| n.key == b.key],
    );
    let spare_new: Vec<usize> = (0..new.nodes.len()).filter(|i| continues[*i].is_none()).collect();
    let spare_base: Vec<usize> = (0..base.nodes.len()).filter(|j| !continues.contains(&Some(*j))).collect();
    if spare_new.len() == spare_base.len() {
        for (i, j) in spare_new.into_iter().zip(spare_base) {
            continues[i] = Some(j);
        }
    }

    let mut out = d.clone();
    if let Some(name) = renamed {
        out.name = name;
    }
    let mut ids: Vec<u64> = vec![];
    let mut kept: Vec<Node> = vec![];
    let mut added: Vec<Node> = vec![];
    for (i, n) in new.nodes.iter().enumerate() {
        let old = continues[i].and_then(|j| Some((&base.nodes[j], &d.nodes[base_node[j]?])));
        let Some((b, old)) = old else {
            let [w, h] = natural_size(n, cat);
            let id = new_id();
            ids.push(id);
            added.push(Node { id, elem: n.elem.clone(), name: n.name.clone(), stereotype: n.stereotype.clone(), body: n.body.clone(), doc: String::new(), rect: [0.0, 0.0, w, h], fill: None, props: vec![], link: None });
            continue;
        };
        let mut node = old.clone();
        // Only what the edit touched: the text can't say everything a shape holds.
        if n.elem != b.elem {
            node.elem = n.elem.clone();
        }
        if n.stereotype != b.stereotype {
            node.stereotype = n.stereotype.clone();
        }
        if n.name != b.name || n.body != b.body {
            let fitted = natural_size(b, cat) == [old.rect[2], old.rect[3]];
            node.name = if n.name != b.name { n.name.clone() } else { node.name };
            node.body = if n.body != b.body { n.body.clone() } else { node.body };
            let [w, h] = natural_size(n, cat);
            if shapes::is_lifeline(cat.spec(&node.elem).shape()) {
                node.rect[2] = node.rect[2].max(w);
            } else if fitted {
                // A shape still at its automatic size follows its text; a resized one only grows.
                (node.rect[2], node.rect[3]) = (w, h);
            } else {
                (node.rect[2], node.rect[3]) = (node.rect[2].max(w), node.rect[3].max(h));
            }
        }
        ids.push(node.id);
        kept.push(node);
    }

    // Shapes the old text held and the new one doesn't are gone; the rest keep their order.
    let written: HashSet<u64> = base_node.iter().flatten().map(|j| d.nodes[*j].id).collect();
    out.nodes = d
        .nodes
        .iter()
        .filter_map(|n| match kept.iter().find(|k| k.id == n.id) {
            Some(k) => Some(k.clone()),
            None if written.contains(&n.id) => None,
            None => Some(n.clone()),
        })
        .collect();
    let fresh: Vec<u64> = added.iter().map(|n| n.id).collect();
    out.nodes.extend(added);

    // Connectors in the text's order (a sequence diagram's messages run in it).
    let usual = default_connector(cat, &d.kind);
    let elem = |e: &str| if e.is_empty() || !cat.spec(e).is_edge() { usual.clone() } else { e.to_string() };
    let through = |i: usize| continues[i];
    let same_ends = |n: &SEdge, b: &SEdge| match (ends(&new, n), ends(&base, b)) {
        (Some((f, t)), Some((bf, bt))) => through(f) == Some(bf) && through(t) == Some(bt),
        _ => false,
    };
    let continued: Vec<Option<usize>> = pair(
        &new.edges,
        &base.edges,
        &[&|n: &SEdge, b: &SEdge| same_ends(n, b) && n.elem == b.elem && n.name == b.name, &|n: &SEdge, b: &SEdge| same_ends(n, b) && n.elem == b.elem, &|n: &SEdge, b: &SEdge| same_ends(n, b)],
    );
    let mut edges: Vec<Edge> = vec![];
    for (i, n) in new.edges.iter().enumerate() {
        let Some((f, t)) = ends(&new, n) else { continue };
        let old = continued[i].and_then(|j| Some((&base.edges[j], &d.edges[base_edge[j]?])));
        let Some((b, old)) = old else {
            edges.push(Edge {
                id: new_id(),
                elem: elem(&n.elem),
                from: ids[f],
                to: ids[t],
                name: n.name.clone(),
                doc: String::new(),
                from_label: n.from_label.clone(),
                to_label: n.to_label.clone(),
                route: vec![],
                label_offsets: Default::default(),
                style: None,
            });
            continue;
        };
        let mut e = old.clone();
        if n.elem != b.elem {
            e.elem = elem(&n.elem);
        }
        if n.name != b.name {
            e.name = n.name.clone();
        }
        if n.from_label != b.from_label {
            e.from_label = n.from_label.clone();
        }
        if n.to_label != b.to_label {
            e.to_label = n.to_label.clone();
        }
        edges.push(e);
    }
    let drawn: HashSet<u64> = base_edge.iter().flatten().map(|j| d.edges[*j].id).collect();
    edges.extend(d.edges.iter().filter(|e| !drawn.contains(&e.id)).cloned());
    let alive: HashSet<u64> = out.nodes.iter().map(|n| n.id).collect();
    edges.retain(|e| alive.contains(&e.from) && alive.contains(&e.to));
    out.edges = edges;

    place(&mut out, &fresh, cat, wants_horizontal(lang.format(), text));
    Ok(Some(out))
}

/// Put the new shapes `fresh` beside the ones already there: lifelines at the end of their
/// row, the rest in layers under a shape they connect to, or past the edge of the diagram.
fn place(d: &mut Diagram, fresh: &[u64], cat: &Catalog, horizontal: bool) {
    let is_lifeline = |n: &Node| shapes::is_lifeline(cat.spec(&n.elem).shape());
    let is_container = |n: &Node| shapes::is_container(cat.spec(&n.elem).shape());
    // Lifelines reach below their last message.
    let messages = d.edges.len() as f32;
    let row = d.nodes.iter().filter(|n| is_lifeline(n) && !fresh.contains(&n.id)).map(|n| n.rect()).reduce(|a, b| a.union(b));
    let mut x = row.map_or(40.0, |r| r.right() + 60.0);
    for n in d.nodes.iter_mut().filter(|n| is_lifeline(n)) {
        if fresh.contains(&n.id) {
            n.rect[2] = n.rect[2].max(((n.name.chars().count() as f32 * 7.0 + 30.0) / 10.0).ceil() * 10.0).max(120.0);
            n.rect[0] = x;
            n.rect[1] = row.map_or(40.0, |r| r.top());
            x += n.rect[2] + 60.0;
        }
        n.rect[3] = n.rect[3].max(130.0 + messages * 40.0);
    }

    let rest: Vec<u64> = d.nodes.iter().filter(|n| fresh.contains(&n.id) && !is_lifeline(n)).map(|n| n.id).collect();
    if rest.is_empty() {
        return;
    }
    let there: Vec<Rect> = d.nodes.iter().filter(|n| !rest.contains(&n.id) && !is_container(n)).map(|n| n.rect()).collect();
    let all = d.nodes.iter().filter(|n| !rest.contains(&n.id)).map(|n| n.rect()).reduce(|a, b| a.union(b));
    // The first shape already there that a new one connects to.
    let neighbour = d.edges.iter().find_map(|e| match (rest.contains(&e.from), rest.contains(&e.to)) {
        (true, false) => d.node(e.to),
        (false, true) => d.node(e.from),
        _ => None,
    });
    let gap = layout::LAYER_DISTANCE;
    let origin = match (neighbour.map(|n| n.rect()), all) {
        (Some(r), _) if horizontal => pos2(r.right() + gap, r.top()),
        (Some(r), _) => pos2(r.left(), r.bottom() + gap),
        (None, Some(r)) if r.width() < 900.0 => pos2(r.right() + gap, r.top()),
        (None, Some(r)) => pos2(r.left(), r.bottom() + gap),
        (None, None) => pos2(40.0, 40.0),
    };
    let mut placed = layout::layered(d, cat, &rest, origin, 10.0, horizontal);
    // Slide the group along until it covers nothing.
    let size = |id: u64| d.node(id).map_or(vec2(0.0, 0.0), |n| n.rect().size());
    let step = if horizontal { vec2(0.0, 20.0) } else { vec2(20.0, 0.0) };
    for _ in 0..400 {
        let clear = placed.iter().all(|(id, x, y)| {
            let r = Rect::from_min_size(pos2(*x, *y), size(*id)).expand(layout::NODE_DISTANCE / 2.0);
            !there.iter().any(|t| t.intersects(r))
        });
        if clear {
            break;
        }
        for p in &mut placed {
            p.1 += step.x;
            p.2 += step.y;
        }
    }
    for (id, x, y) in placed {
        if let Some(n) = d.node_mut(id) {
            n.rect[0] = x;
            n.rect[1] = y;
        }
    }
    if d.nodes.iter().any(|n| rest.contains(&n.id) && is_container(n)) {
        super::stack_containers(d, cat);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Project;

    fn class_diagram(cat: &Catalog) -> (Project, Diagram) {
        let p = crate::sample::sample_project(cat);
        let d = p.diagrams.iter().find(|d| d.kind == "Class Diagram").unwrap().clone();
        (p, d)
    }

    /// Edits `d` by replacing every `from` with `to` in its text.
    fn edit(d: &Diagram, lang: Lang, cat: &Catalog, p: &mut Project, from: &str, to: &str) -> Result<Option<Diagram>, TextError> {
        let text = write(d, lang, cat);
        assert!(text.contains(from), "{from:?} isn't in:\n{text}");
        apply(d, &text.replace(from, to), lang, cat, &mut || p.new_id())
    }

    fn relations(d: &Diagram) -> Vec<(String, String, String, String)> {
        let name = |id| d.node(id).map(|n| n.name.clone()).unwrap_or_default();
        let mut v: Vec<_> = d.edges.iter().map(|e| (name(e.from), e.elem.clone(), name(e.to), e.name.clone())).collect();
        v.sort();
        v
    }

    /// Every sample diagram the pane offers reads back from its own text as no change at all.
    #[test]
    fn own_text_changes_nothing() {
        let cat = Catalog::load();
        let mut p = crate::sample::sample_project(&cat);
        let mut tried = 0;
        for d in p.diagrams.clone() {
            for lang in Lang::ALL {
                if !supports(&d, lang, &cat) {
                    continue;
                }
                tried += 1;
                let text = write(&d, lang, &cat);
                let back = apply(&d, &text, lang, &cat, &mut || p.new_id());
                assert!(matches!(back, Ok(None)), "{} in {}: {:?}\n{text}", d.name, lang.label(), back.err());
            }
        }
        assert!(tried >= 6, "only {tried} diagrams were tried");
    }

    /// Text → diagram → text: a class diagram typed from nothing comes back with its names,
    /// members and relations, in both languages.
    #[test]
    fn class_text_round_trips() {
        let cat = Catalog::load();
        let texts = [
            (Lang::Mermaid, "classDiagram\n    class Book\n    Book : +title\n    Book : +borrow()\n    class Member\n    <<interface>> Lendable\n    Book ..|> Lendable\n    Member \"1\" --> \"*\" Book : borrows\n    Member --|> Person\n"),
            (Lang::PlantUml, "@startuml\nclass Book {\n  +title\n  --\n  +borrow()\n}\nclass Member\ninterface Lendable\nBook ..|> Lendable\nMember \"1\" --> \"*\" Book : borrows\nMember --|> Person\n@enduml\n"),
        ];
        for (lang, text) in texts {
            let mut next = 100;
            let empty = Diagram::new(1, "Library".into(), "Class Diagram".into());
            let d = apply(&empty, text, lang, &cat, &mut || {
                next += 1;
                next
            })
            .unwrap()
            .unwrap();
            let mut names: Vec<&str> = d.nodes.iter().map(|n| n.name.as_str()).collect();
            names.sort();
            assert_eq!(names, ["Book", "Lendable", "Member", "Person"], "{lang:?}");
            assert_eq!(d.nodes.iter().find(|n| n.name == "Book").unwrap().body, "+title\n--\n+borrow()", "{lang:?}");
            assert_eq!(d.nodes.iter().find(|n| n.name == "Lendable").unwrap().elem, "InterfaceClass", "{lang:?}");
            let borrows = d.edges.iter().find(|e| e.name == "borrows").unwrap();
            assert_eq!((borrows.from_label.as_str(), borrows.to_label.as_str()), ("1", "*"), "{lang:?}");
            // No two shapes share a spot.
            for (i, a) in d.nodes.iter().enumerate() {
                assert!(d.nodes[i + 1..].iter().all(|b| !a.rect().intersects(b.rect())), "{lang:?}: {} overlaps", a.name);
            }
            // Its own text reads back as the same diagram.
            let again = write(&d, lang, &cat);
            assert!(matches!(apply(&d, &again, lang, &cat, &mut || 0), Ok(None)), "{lang:?}\n{again}");
            let fresh = apply(&empty, &again, lang, &cat, &mut || {
                next += 1;
                next
            })
            .unwrap()
            .unwrap();
            let mut names2: Vec<&str> = fresh.nodes.iter().map(|n| n.name.as_str()).collect();
            names2.sort();
            assert_eq!(names, names2, "{lang:?}\n{again}");
            assert_eq!(relations(&d), relations(&fresh), "{lang:?}\n{again}");
            assert_eq!(relations(&d).len(), 3, "{lang:?}");
        }
    }

    /// Renaming one class in the text leaves every shape where it was, the renamed one too.
    #[test]
    fn renaming_a_class_keeps_positions() {
        let cat = Catalog::load();
        for lang in Lang::ALL {
            let (mut p, mut d) = class_diagram(&cat);
            let at = d.nodes.iter().position(|n| n.name == "Product").unwrap();
            d.nodes[at].fill = Some([1, 2, 3, 255]);
            let out = edit(&d, lang, &cat, &mut p, "Product", "Article").unwrap().unwrap();
            assert_eq!(out.nodes.len(), d.nodes.len(), "{lang:?}");
            assert_eq!(out.edges.len(), d.edges.len(), "{lang:?}");
            for (a, b) in d.nodes.iter().zip(&out.nodes) {
                assert_eq!((a.id, a.rect), (b.id, b.rect), "{lang:?}: {} moved", a.name);
                assert_eq!(a.body, b.body, "{lang:?}: {}", a.name);
            }
            assert_eq!(out.nodes[at].name, "Article", "{lang:?}");
            assert_eq!(out.nodes[at].fill, Some([1, 2, 3, 255]), "{lang:?}");
            assert!(out.nodes.iter().all(|n| n.name != "Product"), "{lang:?}");
            // Connectors keep their ids and still reach the renamed shape.
            assert_eq!(d.edges.iter().map(|e| (e.id, e.from, e.to)).collect::<HashSet<_>>(), out.edges.iter().map(|e| (e.id, e.from, e.to)).collect::<HashSet<_>>(), "{lang:?}");
        }
    }

    /// A line that can't be read is reported with its number, and nothing changes.
    #[test]
    fn a_bad_line_is_reported_and_changes_nothing() {
        let cat = Catalog::load();
        for lang in Lang::ALL {
            let (mut p, d) = class_diagram(&cat);
            let text = write(&d, lang, &cat);
            let mut lines: Vec<&str> = text.lines().collect();
            let at = lines.len() - 1;
            lines.insert(at, "this is not a diagram");
            let before = d.clone();
            let err = apply(&d, &lines.join("\n"), lang, &cat, &mut || p.new_id()).err().unwrap();
            assert_eq!(err.line, at + 1, "{lang:?}: {}", err.message);
            assert!(!err.message.is_empty());
            assert!(d == before);
            // Half an arrow is an error too, on its own line.
            lines[at] = "Item -->";
            assert_eq!(apply(&d, &lines.join("\n"), lang, &cat, &mut || p.new_id()).err().unwrap().line, at + 1, "{lang:?}");
        }
        let (_, d) = class_diagram(&cat);
        assert_eq!(apply(&d, "flowchart TD\n  A --> B\n", Lang::Mermaid, &cat, &mut || 0).err().unwrap().line, 1);
        assert_eq!(apply(&d, "@startuml\nclass A {\n  x\n", Lang::PlantUml, &cat, &mut || 0).err().unwrap().line, 3);
        assert_eq!(apply(&d, "", Lang::Mermaid, &cat, &mut || 0).err().unwrap().line, 1);
    }

    /// New shapes land clear of the others; removed ones go with their connectors; shapes the
    /// text never mentioned stay.
    #[test]
    fn adding_and_removing_through_text() {
        let cat = Catalog::load();
        for lang in Lang::ALL {
            let (mut p, mut d) = class_diagram(&cat);
            // A note the class text has no word for.
            let note = p.new_id();
            d.nodes.push(Node { id: note, elem: "NOTE".into(), name: "Remember".into(), stereotype: String::new(), body: String::new(), doc: String::new(), rect: [900.0, 900.0, 120.0, 60.0], fill: None, props: vec![], link: None });
            let first = d.nodes[0].name.clone();
            let add = match lang {
                Lang::Mermaid => format!("    class Shelf\n    Shelf --> {first}\n"),
                Lang::PlantUml => format!("class Shelf\nShelf --> {first}\n@enduml"),
            };
            let text = write(&d, lang, &cat);
            let text = match lang {
                Lang::Mermaid => format!("{text}{add}"),
                Lang::PlantUml => text.replacen("@enduml", &add, 1),
            };
            let out = apply(&d, &text, lang, &cat, &mut || p.new_id()).unwrap().unwrap();
            assert_eq!(out.nodes.len(), d.nodes.len() + 1, "{lang:?}");
            assert_eq!(out.edges.len(), d.edges.len() + 1, "{lang:?}");
            let shelf = out.nodes.iter().find(|n| n.name == "Shelf").unwrap();
            assert!(out.nodes.iter().all(|n| n.id == shelf.id || !n.rect().intersects(shelf.rect())), "{lang:?}: Shelf covers a shape");
            for n in &d.nodes {
                assert_eq!(out.node(n.id).map(|m| m.rect), Some(n.rect), "{lang:?}: {} moved", n.name);
            }
            // Taking the new lines out again removes the shape and its connector, not the note.
            let back = apply(&out, &write(&d, lang, &cat), lang, &cat, &mut || p.new_id()).unwrap().unwrap();
            assert_eq!((back.nodes.len(), back.edges.len()), (d.nodes.len(), d.edges.len()), "{lang:?}");
            assert!(back.node(note).is_some(), "{lang:?}");
        }
    }

    /// A message typed into a sequence diagram joins the others in the text's order.
    #[test]
    fn sequence_messages_follow_the_text() {
        let cat = Catalog::load();
        for lang in Lang::ALL {
            let mut next = 10;
            let mut id = || {
                next += 1;
                next
            };
            let empty = Diagram::new(1, "Talk".into(), "Sequence Diagram".into());
            let (open, close, arrow) = match lang {
                Lang::Mermaid => ("sequenceDiagram\n", "", "->>"),
                Lang::PlantUml => ("@startuml\n", "@enduml\n", "->"),
            };
            let d = apply(&empty, &format!("{open}Ann{arrow}Bob: one\nBob{arrow}Ann: three\n{close}"), lang, &cat, &mut id).unwrap().unwrap();
            assert_eq!((d.nodes.len(), d.edges.len()), (2, 2), "{lang:?}");
            let text = write(&d, lang, &cat);
            let line = text.lines().find(|l| l.contains("three")).unwrap().to_string();
            let out = apply(&d, &text.replacen(&line, &format!("{}\n{line}", line.replace("three", "two")), 1), lang, &cat, &mut id).unwrap().unwrap();
            assert_eq!(out.edges.iter().map(|e| e.name.as_str()).collect::<Vec<_>>(), ["one", "two", "three"], "{lang:?}");
            assert_eq!(out.edges[0].id, d.edges[0].id, "{lang:?}");
            assert_eq!(out.edges[2].id, d.edges[1].id, "{lang:?}");
            assert_eq!(out.nodes.iter().map(|n| n.rect[0]).collect::<Vec<_>>(), d.nodes.iter().map(|n| n.rect[0]).collect::<Vec<_>>(), "{lang:?}");
        }
    }
}
