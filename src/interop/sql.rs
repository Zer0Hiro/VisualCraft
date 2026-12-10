//! Reading SQL schema scripts (CREATE TABLE and ALTER TABLE ... ADD FOREIGN KEY, in the MySQL,
//! PostgreSQL and SQLite dialects) as an Entity Relationship Diagram: a table per CREATE TABLE
//! with its columns, primary and foreign keys marked, and a relationship per foreign key.

use super::Sketch;
use std::collections::HashMap;

#[derive(Clone, Debug, PartialEq)]
enum Tok {
    /// A bare or quoted name, or a keyword.
    Word(String, bool),
    Str,
    Num(String),
    Punct(char),
}

impl Tok {
    /// A keyword (bare word, any case).
    fn kw(&self, k: &str) -> bool {
        matches!(self, Tok::Word(w, false) if w.eq_ignore_ascii_case(k))
    }
    fn punct(&self, c: char) -> bool {
        *self == Tok::Punct(c)
    }
    fn name(&self) -> Option<&str> {
        match self {
            Tok::Word(w, _) => Some(w),
            _ => None,
        }
    }
    fn text(&self) -> String {
        match self {
            Tok::Word(w, _) | Tok::Num(w) => w.clone(),
            Tok::Str => "''".into(),
            Tok::Punct(c) => c.to_string(),
        }
    }
}

fn lex(src: &str) -> Vec<Tok> {
    let c: Vec<char> = src.chars().collect();
    let mut out = vec![];
    let mut i = 0;
    let mut line_start = true;
    while i < c.len() {
        let ch = c[i];
        let at_line_start = line_start;
        line_start = ch == '\n' || (line_start && ch.is_whitespace());
        if ch.is_whitespace() {
            i += 1;
        } else if (ch == '-' && c.get(i + 1) == Some(&'-')) || (ch == '#' && at_line_start) {
            while i < c.len() && c[i] != '\n' {
                i += 1;
            }
        } else if ch == '/' && c.get(i + 1) == Some(&'*') {
            i += 2;
            while i < c.len() && !(c[i] == '*' && c.get(i + 1) == Some(&'/')) {
                i += 1;
            }
            i += 2;
        } else if ch == '\'' {
            i += 1;
            while i < c.len() {
                if c[i] == '\\' {
                    i += 2;
                    continue;
                }
                if c[i] == '\'' {
                    if c.get(i + 1) == Some(&'\'') {
                        i += 2;
                        continue;
                    }
                    break;
                }
                i += 1;
            }
            i += 1;
            out.push(Tok::Str);
        } else if ch == '"' || ch == '`' || (ch == '[' && c.get(i + 1) != Some(&']')) {
            let close = if ch == '[' { ']' } else { ch };
            let s = i + 1;
            i = s;
            while i < c.len() && c[i] != close {
                i += 1;
            }
            out.push(Tok::Word(c[s..i.min(c.len())].iter().collect(), true));
            i += 1;
        } else if ch.is_alphabetic() || ch == '_' {
            let s = i;
            while i < c.len() && (c[i].is_alphanumeric() || c[i] == '_' || c[i] == '$') {
                i += 1;
            }
            out.push(Tok::Word(c[s..i].iter().collect(), false));
        } else if ch.is_ascii_digit() {
            let s = i;
            while i < c.len() && (c[i].is_ascii_alphanumeric() || c[i] == '.') {
                i += 1;
            }
            out.push(Tok::Num(c[s..i].iter().collect()));
        } else {
            out.push(Tok::Punct(ch));
            i += 1;
        }
    }
    out
}

/// Statements split at top-level semicolons.
fn statements(t: &[Tok]) -> Vec<&[Tok]> {
    let mut out = vec![];
    let (mut depth, mut start) = (0i32, 0);
    for (i, k) in t.iter().enumerate() {
        match k {
            Tok::Punct('(') => depth += 1,
            Tok::Punct(')') => depth -= 1,
            Tok::Punct(';') if depth <= 0 => {
                out.push(&t[start..i]);
                start = i + 1;
                depth = 0;
            }
            _ => {}
        }
    }
    out.push(&t[start..]);
    out.into_iter().filter(|s| !s.is_empty()).collect()
}

/// Split at top-level commas.
fn split_commas(t: &[Tok]) -> Vec<&[Tok]> {
    let mut out = vec![];
    let (mut depth, mut start) = (0i32, 0);
    for (i, k) in t.iter().enumerate() {
        match k {
            Tok::Punct('(') => depth += 1,
            Tok::Punct(')') => depth -= 1,
            Tok::Punct(',') if depth == 0 => {
                out.push(&t[start..i]);
                start = i + 1;
            }
            _ => {}
        }
    }
    out.push(&t[start..]);
    out.into_iter().filter(|s| !s.is_empty()).collect()
}

/// Index just past the parenthesis closing the one at `i`.
fn close_paren(t: &[Tok], i: usize) -> usize {
    let mut depth = 0;
    for (j, k) in t.iter().enumerate().skip(i) {
        if k.punct('(') {
            depth += 1;
        } else if k.punct(')') {
            depth -= 1;
            if depth == 0 {
                return j + 1;
            }
        }
    }
    t.len()
}

/// A possibly qualified name at `i` (`schema.table`): its last part and where it ends.
fn qualified(t: &[Tok], mut i: usize) -> Option<(String, usize)> {
    let mut name = t.get(i)?.name()?.to_string();
    i += 1;
    while t.get(i).is_some_and(|k| k.punct('.')) {
        if let Some(n) = t.get(i + 1).and_then(Tok::name) {
            name = n.to_string();
            i += 2;
        } else {
            break;
        }
    }
    Some((name, i))
}

/// The names in a parenthesised list at `i` (`(a, b)`), and where it ends.
fn name_list(t: &[Tok], i: usize) -> (Vec<String>, usize) {
    if !t.get(i).is_some_and(|k| k.punct('(')) {
        return (vec![], i);
    }
    let end = close_paren(t, i);
    let names = split_commas(&t[i + 1..end.saturating_sub(1).max(i + 1)]).into_iter().filter_map(|p| p.first().and_then(Tok::name).map(String::from)).collect();
    (names, end)
}

#[derive(Default)]
struct Column {
    name: String,
    ty: String,
    pk: bool,
    fk: bool,
}

#[derive(Default)]
struct Table {
    name: String,
    columns: Vec<Column>,
    unique: Vec<Vec<String>>,
}

struct ForeignKey {
    table: String,
    columns: Vec<String>,
    target: String,
}

#[derive(Default)]
struct Schema {
    tables: Vec<Table>,
    index: HashMap<String, usize>,
    keys: Vec<ForeignKey>,
}

/// Words that end a column's type and start its constraints.
const COLUMN_STOPS: &[&str] = &[
    "not", "null", "default", "primary", "references", "unique", "check", "constraint", "auto_increment", "autoincrement", "generated",
    "collate", "comment", "identity", "key", "on", "as", "character", "charset", "encode", "storage",
];

impl Schema {
    fn table(&mut self, name: &str) -> &mut Table {
        let key = name.to_lowercase();
        let i = match self.index.get(&key) {
            Some(&i) => i,
            None => {
                self.tables.push(Table { name: name.to_string(), ..Default::default() });
                self.index.insert(key, self.tables.len() - 1);
                self.tables.len() - 1
            }
        };
        &mut self.tables[i]
    }

    fn statement(&mut self, s: &[Tok]) {
        let mut i = 0;
        if s.first().is_some_and(|k| k.kw("create")) {
            i += 1;
            while s.get(i).is_some_and(|k| ["temp", "temporary", "unlogged", "global", "local", "or", "replace", "virtual"].iter().any(|w| k.kw(w))) {
                i += 1;
            }
            if !s.get(i).is_some_and(|k| k.kw("table")) {
                return;
            }
            i += 1;
            if s.get(i).is_some_and(|k| k.kw("if")) {
                i += 3; // IF NOT EXISTS
            }
            let Some((name, j)) = qualified(s, i) else { return };
            if !s.get(j).is_some_and(|k| k.punct('(')) {
                return; // CREATE TABLE ... AS SELECT, LIKE ...
            }
            let end = close_paren(s, j);
            self.table(&name);
            for def in split_commas(&s[j + 1..end.saturating_sub(1).max(j + 1)]) {
                self.definition(&name, def);
            }
        } else if s.first().is_some_and(|k| k.kw("alter")) && s.get(1).is_some_and(|k| k.kw("table")) {
            i = 2;
            while s.get(i).is_some_and(|k| k.kw("only") || k.kw("if") || k.kw("exists")) {
                i += 1;
            }
            let Some((name, j)) = qualified(s, i) else { return };
            for clause in split_commas(&s[j..]) {
                if clause.first().is_some_and(|k| k.kw("add")) {
                    let mut c = &clause[1..];
                    if c.first().is_some_and(|k| k.kw("column")) {
                        c = &c[1..];
                        if c.first().is_some_and(|k| k.kw("if")) {
                            c = &c[3.min(c.len())..];
                        }
                    }
                    self.definition(&name, c);
                }
            }
        }
    }

    /// One item of a CREATE TABLE list (or an ALTER TABLE ADD): a column or a constraint.
    fn definition(&mut self, table: &str, d: &[Tok]) {
        let mut d = d;
        if d.first().is_some_and(|k| k.kw("constraint")) {
            d = &d[2.min(d.len())..];
        }
        let Some(first) = d.first() else { return };
        if first.kw("primary") && d.get(1).is_some_and(|k| k.kw("key")) {
            let (cols, _) = name_list(d, 2);
            let t = self.table(table);
            for c in &cols {
                if let Some(col) = t.columns.iter_mut().find(|x| x.name.eq_ignore_ascii_case(c)) {
                    col.pk = true;
                } else {
                    t.columns.push(Column { name: c.clone(), pk: true, ..Default::default() });
                }
            }
            return;
        }
        if first.kw("foreign") && d.get(1).is_some_and(|k| k.kw("key")) {
            let (cols, j) = name_list(d, 2);
            if let Some(r) = d.iter().skip(j).position(|k| k.kw("references")) {
                if let Some((target, _)) = qualified(d, j + r + 1) {
                    self.foreign_key(table, cols, &target);
                }
            }
            return;
        }
        if first.kw("unique") {
            let at = if d.get(1).is_some_and(|k| k.kw("key") || k.kw("index")) { 2 } else { 1 };
            let at = if d.get(at).is_some_and(|k| !k.punct('(')) { at + 1 } else { at };
            let (cols, _) = name_list(d, at);
            if !cols.is_empty() {
                self.table(table).unique.push(cols);
            }
            return;
        }
        if ["key", "index", "check", "exclude", "fulltext", "spatial", "period", "like"].iter().any(|w| first.kw(w)) {
            return;
        }
        // A column: name, type words, then constraints.
        let Some(name) = first.name().map(String::from) else { return };
        let mut i = 1;
        let mut ty = String::new();
        while let Some(k) = d.get(i) {
            if COLUMN_STOPS.iter().any(|w| k.kw(w)) && !(k.kw("character") && d.get(i + 1).is_some_and(|n| n.kw("varying"))) {
                break;
            }
            if k.punct('(') {
                let end = close_paren(d, i);
                let inner: Vec<String> = d[i + 1..end.saturating_sub(1).max(i + 1)].iter().map(Tok::text).collect();
                ty.push('(');
                ty.push_str(&inner.join("").replace(',', ", "));
                ty.push(')');
                i = end;
                continue;
            }
            if !ty.is_empty() && !k.punct('[') && !k.punct(']') {
                ty.push(' ');
            }
            ty.push_str(&k.text());
            i += 1;
        }
        let mut col = Column { name: name.clone(), ty, ..Default::default() };
        let mut unique = false;
        let mut target = None;
        while let Some(k) = d.get(i) {
            if k.kw("primary") {
                col.pk = true;
            } else if k.kw("unique") {
                unique = true;
            } else if k.kw("references") {
                target = qualified(d, i + 1).map(|(t, j)| {
                    i = j;
                    t
                });
                continue;
            }
            i += 1;
        }
        let t = self.table(table);
        match t.columns.iter_mut().find(|x| x.name.eq_ignore_ascii_case(&name)) {
            Some(old) => {
                old.ty = col.ty;
                old.pk |= col.pk;
            }
            None => t.columns.push(col),
        }
        if unique {
            t.unique.push(vec![name.clone()]);
        }
        if let Some(target) = target {
            self.foreign_key(table, vec![name], &target);
        }
    }

    fn foreign_key(&mut self, table: &str, columns: Vec<String>, target: &str) {
        let t = self.table(table);
        for c in &columns {
            match t.columns.iter_mut().find(|x| x.name.eq_ignore_ascii_case(c)) {
                Some(col) => col.fk = true,
                None => t.columns.push(Column { name: c.clone(), fk: true, ..Default::default() }),
            }
        }
        self.table(target);
        self.keys.push(ForeignKey { table: table.to_string(), columns, target: target.to_string() });
    }
}

/// Read a schema script as an Entity Relationship Diagram.
pub fn import(text: &str) -> Result<Vec<Sketch>, String> {
    let toks = lex(text);
    let mut schema = Schema::default();
    for s in statements(&toks) {
        schema.statement(s);
    }
    if schema.tables.is_empty() {
        return Err("No CREATE TABLE statements found".into());
    }
    let mut sk = Sketch::new("Entity Relationship Diagram", "Entity Relationship Diagram");
    for t in &schema.tables {
        let n = sk.node(&t.name.to_lowercase(), "DBTable");
        n.name = t.name.clone();
        n.body = t
            .columns
            .iter()
            .map(|c| {
                let mut l = if c.ty.is_empty() { c.name.clone() } else { format!("{} : {}", c.name, c.ty) };
                if c.pk {
                    l.push_str(" PK");
                }
                if c.fk {
                    l.push_str(" FK");
                }
                l
            })
            .collect::<Vec<_>>()
            .join("\n");
    }
    for k in &schema.keys {
        let from = &schema.tables[schema.index[&k.table.to_lowercase()]];
        let lower = |v: &[String]| {
            let mut v: Vec<String> = v.iter().map(|s| s.to_lowercase()).collect();
            v.sort();
            v
        };
        let cols = lower(&k.columns);
        let pk: Vec<String> = lower(&from.columns.iter().filter(|c| c.pk).map(|c| c.name.clone()).collect::<Vec<_>>());
        // A key that is also the table's whole primary key, or unique, allows one row per target.
        let one = (!pk.is_empty() && pk == cols) || from.unique.iter().any(|u| lower(u) == cols);
        let elem = if one { "OneToOneRelationship" } else { "ManyToOneRelationship" };
        sk.edge(elem, &k.table.to_lowercase(), &k.target.to_lowercase(), &k.columns.join(", "));
    }
    Ok(vec![sk])
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::catalog::Catalog;

    const SCHEMA: &str = r#"
-- A small library
CREATE TABLE IF NOT EXISTS `author` (
  `id` INT NOT NULL AUTO_INCREMENT,
  `name` VARCHAR(120) NOT NULL DEFAULT 'x, y',
  PRIMARY KEY (`id`)
) ENGINE=InnoDB;

CREATE TABLE public.book (
  id SERIAL PRIMARY KEY,
  title character varying(200) NOT NULL,
  price NUMERIC(10,2),
  author_id INTEGER REFERENCES author(id) ON DELETE CASCADE,
  publisher_id INTEGER
);

/* table-level key */
CREATE TABLE "copy" (
  "id" integer PRIMARY KEY AUTOINCREMENT,
  "book_id" integer NOT NULL,
  CONSTRAINT fk_copy_book FOREIGN KEY ("book_id") REFERENCES "book" ("id")
);

CREATE TABLE publisher (id int PRIMARY KEY, name text);
CREATE TABLE book_detail (book_id int PRIMARY KEY REFERENCES book(id), blurb text);

ALTER TABLE ONLY public.book
  ADD CONSTRAINT fk_book_publisher FOREIGN KEY (publisher_id) REFERENCES public.publisher(id);
"#;

    #[test]
    fn tables_columns_and_keys() {
        let cat = Catalog::load();
        let p = super::super::finish("x".into(), import(SCHEMA).unwrap(), &cat);
        let d = &p.diagrams[0];
        assert_eq!(d.kind, "Entity Relationship Diagram");
        let names: Vec<&str> = d.nodes.iter().map(|n| n.name.as_str()).collect();
        assert_eq!(names, ["author", "book", "copy", "publisher", "book_detail"]);
        assert!(d.nodes.iter().all(|n| n.elem == "DBTable"));
        let body = |n: &str| d.nodes.iter().find(|x| x.name == n).unwrap().body.clone();
        assert_eq!(body("author"), "id : INT PK\nname : VARCHAR(120)");
        assert_eq!(body("book"), "id : SERIAL PK\ntitle : character varying(200)\nprice : NUMERIC(10, 2)\nauthor_id : INTEGER FK\npublisher_id : INTEGER FK");
        assert_eq!(body("copy"), "id : integer PK\nbook_id : integer FK");

        let id = |n: &str| d.nodes.iter().find(|x| x.name == n).unwrap().id;
        let edge = |a: &str, b: &str| d.edges.iter().find(|e| e.from == id(a) && e.to == id(b)).map(|e| (e.elem.clone(), e.name.clone()));
        assert_eq!(d.edges.len(), 4);
        assert_eq!(edge("book", "author"), Some(("ManyToOneRelationship".into(), "author_id".into())));
        assert_eq!(edge("copy", "book"), Some(("ManyToOneRelationship".into(), "book_id".into())));
        assert_eq!(edge("book", "publisher"), Some(("ManyToOneRelationship".into(), "publisher_id".into())));
        assert_eq!(edge("book_detail", "book"), Some(("OneToOneRelationship".into(), "book_id".into())));
    }

    #[test]
    fn sql_opens_through_import() {
        let dir = std::env::temp_dir().join(format!("vc-sql-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("schema.sql");
        std::fs::write(&path, SCHEMA).unwrap();
        let p = super::super::import(&path, &Catalog::load()).unwrap();
        assert_eq!(p.diagrams[0].nodes.len(), 5);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn composite_keys() {
        let sql = "CREATE TABLE a (x int, y int, PRIMARY KEY (x, y));\nCREATE TABLE b (id int primary key, ax int, ay int, FOREIGN KEY (ax, ay) REFERENCES a (x, y));";
        let sk = import(sql).unwrap().pop().unwrap();
        assert_eq!(sk.nodes[0].body, "x : int PK\ny : int PK");
        assert_eq!(sk.nodes[1].body, "id : int PK\nax : int FK\nay : int FK");
        assert_eq!(sk.edges.len(), 1);
        assert_eq!(sk.edges[0].name, "ax, ay");
    }
}
