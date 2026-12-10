use super::*;
use crate::model::Edge;

fn cat() -> Catalog {
    Catalog::load()
}

fn node<'a>(d: &'a Diagram, name: &str) -> &'a Node {
    d.nodes.iter().find(|n| n.name == name).unwrap_or_else(|| panic!("no {name} in {:?}", d.nodes.iter().map(|n| &n.name).collect::<Vec<_>>()))
}

fn edge<'a>(d: &'a Diagram, elem: &str, from: &str, to: &str) -> Option<&'a Edge> {
    let (a, b) = (node(d, from).id, node(d, to).id);
    d.edges.iter().find(|e| e.elem == elem && e.from == a && e.to == b)
}

const JAVA: &[(&str, &str)] = &[
    (
        "",
        r#"
package com.lib.model;

import java.util.*;

/** Anything on a shelf. */
public abstract class Item {
    protected String title;
    private int year = 2000, pages;
    public abstract double price();
}
"#,
    ),
    (
        "",
        r#"
package com.lib.model;

import java.util.List;

@Entity
public class Book extends Item implements Loanable, Comparable<Book> {
    private final List<Copy> copies = new ArrayList<>();
    private Author author;
    private String[] tags;
    static int count;

    public Book(String title, Author author) {
        this.title = title;
        if (author != null) { this.author = author; }
    }

    @Override
    public Loan borrow(Copy c) { return null; }

    public <T> Map<String, List<T>> index(T... xs) { return null; }
}

interface Loanable {
    Loan borrow(Copy c);
}

enum Genre { FICTION, SCIENCE("sci") { }, HISTORY; private String code; Genre() {} Genre(String c) { code = c; } }
"#,
    ),
    (
        "",
        r#"
package com.lib.people;

public class Author { private String name; }
public class Copy { int number; }
public class Loan { private Copy copy; }
"#,
    ),
];

#[test]
fn java_classes_members_and_relations() {
    let p = import_sources(Lang::Java, JAVA, &cat());
    let d = &p.diagrams[0];
    assert_eq!(d.kind, "Class Diagram");
    let item = node(d, "Item");
    assert_eq!(item.stereotype, "abstract");
    assert_eq!(item.body, "# title : String\n- year : int\n- pages : int\n--\n+ price() : double");
    let book = node(d, "Book");
    assert_eq!(
        book.body,
        "- copies : List<Copy>\n- author : Author\n- tags : String[]\n~ count : int\n--\n+ Book(title : String, author : Author)\n+ borrow(c : Copy) : Loan\n+ index(xs : T...) : Map<String, List<T>>"
    );
    assert_eq!(node(d, "Loanable").elem, "InterfaceClass");
    let genre = node(d, "Genre");
    assert_eq!(genre.elem, "Enumeration");
    assert!(genre.body.starts_with("FICTION\nSCIENCE\nHISTORY\n--\n- code : String"), "{}", genre.body);

    assert!(edge(d, "Generalization", "Book", "Item").is_some());
    assert!(edge(d, "Realization", "Book", "Loanable").is_some());
    let copies = d.edges.iter().find(|e| e.elem == "Association" && e.name == "copies").unwrap();
    assert_eq!((copies.from, copies.to, copies.to_label.as_str()), (book.id, node(d, "Copy").id, "*"));
    let author = edge(d, "Association", "Book", "Author").unwrap();
    assert_eq!(author.to_label, "1");
    assert!(edge(d, "Association", "Loan", "Copy").is_some());

    // Two packages: each in a Package shape that holds its classes.
    let pkgs: Vec<&Node> = d.nodes.iter().filter(|n| n.elem == "Package").collect();
    let mut pkg_names: Vec<&str> = pkgs.iter().map(|n| n.name.as_str()).collect();
    pkg_names.sort();
    assert_eq!(pkg_names, ["com.lib.model", "com.lib.people"]);
    let model = pkgs.iter().find(|p| p.name == "com.lib.model").unwrap();
    let people = pkgs.iter().find(|p| p.name == "com.lib.people").unwrap();
    assert!(model.rect().contains_rect(book.rect()));
    assert!(people.rect().contains_rect(node(d, "Author").rect()));
    assert!(!model.rect().intersects(people.rect()));
}

#[test]
fn python_classes_members_and_relations() {
    let src = r#"
from __future__ import annotations
from abc import ABC, abstractmethod
from dataclasses import dataclass, field
from enum import Enum
from typing import Protocol

class Loanable(Protocol):
    def borrow(self, c: "Copy") -> "Loan": ...

class Item(ABC):
    """Anything on a shelf."""
    def __init__(self, title: str):
        self._title = title
        self.__secret = 0

    @abstractmethod
    def price(self) -> float:
        pass

@dataclass
class Book(Item, Loanable):
    copies: list[Copy] = field(default_factory=list)
    author: Author | None = None

    def borrow(self, c: Copy) -> Loan:
        if c:
            self.last = Loan(c)
        return Loan(c)

    @property
    def size(self) -> int:
        return len(self.copies)

class Copy:
    number = 0

class Loan:
    def __init__(self, copy: Copy) -> None:
        self.copy = copy

class Author:
    pass

class Genre(Enum):
    FICTION = 1
    SCIENCE = "sci"
"#;
    let p = import_sources(Lang::Python, &[("library", src)], &cat());
    let d = &p.diagrams[0];
    assert_eq!(node(d, "Loanable").elem, "InterfaceClass");
    let item = node(d, "Item");
    assert_eq!(item.stereotype, "abstract");
    assert_eq!(item.body, "# _title : str\n- __secret : int\n--\n+ Item(title : str)\n+ price() : float");
    let book = node(d, "Book");
    assert_eq!(book.body, "+ copies : list[Copy]\n+ author : Author | None\n+ last : Loan\n+ size : int\n--\n+ borrow(c : Copy) : Loan");
    assert_eq!(node(d, "Genre").body, "FICTION\nSCIENCE");
    assert!(edge(d, "Generalization", "Book", "Item").is_some());
    assert!(edge(d, "Realization", "Book", "Loanable").is_some());
    let copies = d.edges.iter().find(|e| e.name == "copies").unwrap();
    assert_eq!((copies.to, copies.to_label.as_str()), (node(d, "Copy").id, "*"));
    assert_eq!(edge(d, "Association", "Book", "Author").unwrap().to_label, "1");
    assert!(edge(d, "Association", "Loan", "Copy").is_some());
    // One package: no Package shape.
    assert!(d.nodes.iter().all(|n| n.elem != "Package"));
}

#[test]
fn typescript_classes_members_and_relations() {
    let src = r#"
import { Thing } from "./thing";

export interface Loanable {
  borrow(c: Copy): Loan;
  readonly id: string;
}

export abstract class Item {
  protected title: string = "";
  abstract price(): number;
}

@Component({ selector: "book" })
export class Book extends Item implements Loanable {
  readonly id = "b";
  private copies: Copy[] = [];
  author?: Author;
  #secret = 1;
  static count: number;

  constructor(private readonly shelf: Shelf, title: string) {
    super();
    const re = /}{/g;
  }

  borrow(c: Copy): Loan {
    return new Loan(c);
  }

  get size(): number { return this.copies.length; }

  price(): number { return 1 }
}

export class Copy { number = 0 }
export class Loan { constructor(public copy: Copy) {} }
export class Author {}
export class Shelf { books: Map<string, Array<Book>> = new Map(); }
export enum Genre { Fiction = "f", Science }
"#;
    let p = import_sources(Lang::TypeScript, &[("src", src)], &cat());
    let d = &p.diagrams[0];
    let loanable = node(d, "Loanable");
    assert_eq!(loanable.elem, "InterfaceClass");
    assert_eq!(loanable.body, "+ id : string\n--\n+ borrow(c : Copy) : Loan");
    assert_eq!(node(d, "Item").stereotype, "abstract");
    let book = node(d, "Book");
    assert_eq!(
        book.body,
        "+ id : string\n- copies : Copy[]\n+ author : Author\n- secret : number\n+ count : number\n- shelf : Shelf\n+ size : number\n--\n+ Book(shelf : Shelf, title : string)\n+ borrow(c : Copy) : Loan\n+ price() : number"
    );
    assert_eq!(node(d, "Genre").body, "Fiction\nScience");
    assert!(edge(d, "Generalization", "Book", "Item").is_some());
    assert!(edge(d, "Realization", "Book", "Loanable").is_some());
    assert_eq!(edge(d, "Association", "Book", "Copy").unwrap().to_label, "*");
    assert_eq!(edge(d, "Association", "Book", "Shelf").unwrap().to_label, "1");
    assert_eq!(edge(d, "Association", "Shelf", "Book").unwrap().to_label, "*");
    assert!(edge(d, "Association", "Loan", "Copy").is_some());
}

#[test]
fn uml_members_read_back() {
    let Some(Member::Method(m)) = parse_member("+ borrow(c : Copy, n : int = 1) : Loan") else { panic!() };
    assert_eq!((m.vis, m.name.as_str(), m.ret.as_str()), ('+', "borrow", "Loan"));
    assert_eq!(m.params, vec![("c".to_string(), "Copy".to_string()), ("n".to_string(), "int".to_string())]);
    let Some(Member::Field(f)) = parse_member("- copies : Map<String, List<Copy>>") else { panic!() };
    assert_eq!((f.vis, f.name.as_str(), f.ty.as_str()), ('-', "copies", "Map<String, List<Copy>>"));
}

/// A summary that survives a trip through code: types with kinds and members' names, and
/// the inheritance connectors.
fn shape_of(p: &Project) -> (Vec<(String, String, Vec<String>)>, Vec<(String, String, String)>) {
    let d = &p.diagrams[0];
    let name = |id: u64| d.node(id).map(|n| n.name.clone()).unwrap_or_default();
    let mut types: Vec<(String, String, Vec<String>)> = d
        .nodes
        .iter()
        .filter(|n| n.elem != "Package")
        .map(|n| {
            let mut members: Vec<String> = n
                .body
                .lines()
                .filter_map(|l| match parse_member(l)? {
                    Member::Field(f) => Some(f.name.trim_start_matches('_').to_string()),
                    Member::Method(m) => Some(format!("{}()", m.name.trim_start_matches('_'))),
                })
                .filter(|m| !m.is_empty())
                .collect();
            members.sort();
            (n.name.clone(), n.elem.clone(), members)
        })
        .collect();
    types.sort();
    let mut edges: Vec<(String, String, String)> =
        d.edges.iter().filter(|e| e.elem != "Association").map(|e| (e.elem.clone(), name(e.from), name(e.to))).collect();
    edges.sort();
    (types, edges)
}

#[test]
fn class_diagram_to_code_and_back() {
    let cat = cat();
    let src = r#"
public abstract class Item { protected String title; public abstract double price(); }
public interface Loanable { Loan borrow(Copy c); }
public class Book extends Item implements Loanable {
    private List<Copy> copies;
    private Author author;
    public Book(String title) { }
    public Loan borrow(Copy c) { return null; }
    public double price() { return 0; }
}
public class Copy { private int number; }
public class Loan { private Copy copy; }
public class Author { private String name; }
public enum Genre { FICTION, SCIENCE }
"#;
    let original = import_sources(Lang::Java, &[("", src)], &cat);
    let want = shape_of(&original);
    for lang in Lang::ALL {
        let files = export(&original.diagrams[0], &cat, lang).unwrap();
        let ext = lang.extensions()[0];
        let sources: Vec<(String, String)> =
            files.iter().filter(|(p, _)| p.extension().is_some_and(|e| e == ext) && !p.ends_with("__init__.py")).map(|(_, t)| (String::new(), t.clone())).collect();
        assert_eq!(sources.len(), 7, "{lang:?}");
        let refs: Vec<(&str, &str)> = sources.iter().map(|(a, b)| (a.as_str(), b.as_str())).collect();
        let back = import_sources(lang, &refs, &cat);
        let got = shape_of(&back);
        let all = sources.iter().map(|s| s.1.as_str()).collect::<Vec<_>>().join("\n----\n");
        // Java interfaces carry no fields, and Python has no interfaces beyond Protocol.
        assert_eq!(got.0, want.0, "{lang:?} types\n{all}");
        assert_eq!(got.1, want.1, "{lang:?} connectors\n{all}");
        let assoc = |p: &Project| p.diagrams[0].edges.iter().filter(|e| e.elem == "Association").count();
        assert_eq!(assoc(&back), assoc(&original), "{lang:?} associations\n{all}");
    }
}

#[test]
fn starter_code_looks_right() {
    let cat = cat();
    let src = "package app.model;\npublic class Book extends Item implements Loanable { private List<Copy> copies; public Loan borrow(Copy c) { return null; } }\nclass Item {}\ninterface Loanable {}\nclass Copy {}\nclass Loan {}";
    let p = import_sources(Lang::Java, &[("", src)], &cat);
    let files = export(&p.diagrams[0], &cat, Lang::Java).unwrap();
    let (path, book) = files.iter().find(|(p, _)| p.ends_with("Book.java")).unwrap();
    assert_eq!(path, &std::path::PathBuf::from("Book.java"));
    assert!(book.contains("public class Book extends Item implements Loanable {"), "{book}");
    assert!(book.contains("import java.util.List;"), "{book}");
    assert!(book.contains("    private List<Copy> copies;"), "{book}");
    assert!(book.contains("    public Loan borrow(Copy c) {"), "{book}");

    let files = export(&p.diagrams[0], &cat, Lang::Python).unwrap();
    let (_, book) = files.iter().find(|(p, _)| p.ends_with("book.py")).unwrap();
    assert!(book.contains("class Book(Item, Loanable):"), "{book}");
    assert!(book.contains("self._copies: list[Copy] = []"), "{book}");
    assert!(book.contains("def borrow(self, c: Copy) -> Loan:"), "{book}");

    let files = export(&p.diagrams[0], &cat, Lang::TypeScript).unwrap();
    let (_, book) = files.iter().find(|(p, _)| p.ends_with("Book.ts")).unwrap();
    assert!(book.contains("export class Book extends Item implements Loanable {"), "{book}");
    assert!(book.contains("import { Copy } from \"./Copy\";"), "{book}");
    assert!(book.contains("  private copies!: Copy[];"), "{book}");
    assert!(book.contains("  borrow(c: Copy): Loan {"), "{book}");

    // A diagram without classes has nothing to write.
    let empty = Diagram::new(1, "x".into(), "Class Diagram".into());
    assert!(export(&empty, &cat, Lang::Java).is_err());
}

#[test]
fn folders_are_read_recursively_and_skip_dependencies() {
    let dir = std::env::temp_dir().join(format!("vc-code-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    for (rel, text) in [
        ("shop/models.py", "class Order:\n    items: list[Item]\n"),
        ("shop/items/item.py", "class Item:\n    pass\n"),
        ("node_modules/x/y.ts", "export class Hidden {}"),
        ("venv/lib/z.py", "class AlsoHidden: pass"),
        ("notes.txt", "class NotCode"),
    ] {
        let path = dir.join(rel);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, text).unwrap();
    }
    let p = crate::interop::import(&dir, &cat()).unwrap();
    let d = &p.diagrams[0];
    let mut names: Vec<&str> = d.nodes.iter().map(|n| n.name.as_str()).collect();
    names.sort();
    assert_eq!(names, ["Item", "Order", "shop", "shop.items"]);
    assert_eq!(edge(d, "Association", "Order", "Item").unwrap().to_label, "*");

    // Writing code into a folder makes the files.
    let out = dir.join("out");
    let files = export(d, &cat(), Lang::TypeScript).unwrap();
    assert_eq!(write_files(&out, &files).unwrap(), 2);
    assert!(out.join("Order.ts").is_file());
    let _ = std::fs::remove_dir_all(&dir);
}
