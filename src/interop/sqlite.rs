//! A small read-only SQLite reader: enough to list a table's rows (b-tree pages, overflow
//! pages and records). No SQL, no writing, no external library.

#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    Null,
    Int(i64),
    Real(f64),
    Text(String),
    Blob(Vec<u8>),
}

impl Value {
    pub fn text(&self) -> Option<String> {
        match self {
            Value::Text(s) => Some(s.clone()),
            Value::Blob(b) => Some(String::from_utf8_lossy(b).into_owned()),
            Value::Int(i) => Some(i.to_string()),
            _ => None,
        }
    }
}

pub struct Db<'a> {
    data: &'a [u8],
    page_size: usize,
    usable: usize,
}

const MAX_PAGES_VISITED: usize = 2_000_000;

impl<'a> Db<'a> {
    pub fn open(data: &'a [u8]) -> Result<Self, String> {
        if data.len() < 100 || !data.starts_with(b"SQLite format 3\0") {
            return Err("Not a SQLite database".into());
        }
        let ps = u16::from_be_bytes([data[16], data[17]]) as usize;
        let page_size = if ps == 1 { 65536 } else { ps };
        if !page_size.is_power_of_two() || page_size < 512 {
            return Err("Damaged database header".into());
        }
        let usable = page_size - data[20] as usize;
        Ok(Db { data, page_size, usable })
    }

    fn page(&self, n: u32) -> Result<&'a [u8], String> {
        let start = (n as usize).checked_sub(1).ok_or("Bad page number")? * self.page_size;
        self.data.get(start..start + self.page_size).ok_or_else(|| format!("Page {n} is past the end of the file"))
    }

    /// Every row of the table stored at `root`, in rowid order.
    fn rows(&self, root: u32) -> Result<Vec<Vec<Value>>, String> {
        let mut out = vec![];
        let mut stack = vec![root];
        let mut visited = 0;
        while let Some(p) = stack.pop() {
            visited += 1;
            if visited > MAX_PAGES_VISITED {
                return Err("The database's table pages loop".into());
            }
            let page = self.page(p)?;
            let h = if p == 1 { 100 } else { 0 };
            let kind = page[h];
            let cells = u16::from_be_bytes([page[h + 3], page[h + 4]]) as usize;
            match kind {
                0x05 => {
                    let header = h + 12;
                    let right = u32::from_be_bytes(page[h + 8..h + 12].try_into().unwrap());
                    // Push in reverse so rows come out in order.
                    stack.push(right);
                    for c in (0..cells).rev() {
                        let off = u16::from_be_bytes([page[header + 2 * c], page[header + 2 * c + 1]]) as usize;
                        let child = u32::from_be_bytes(page.get(off..off + 4).ok_or("Bad cell")?.try_into().unwrap());
                        stack.push(child);
                    }
                }
                0x0D => {
                    let header = h + 8;
                    for c in 0..cells {
                        let off = u16::from_be_bytes([page[header + 2 * c], page[header + 2 * c + 1]]) as usize;
                        let (len, a) = varint(page, off)?;
                        let (_rowid, b) = varint(page, off + a)?;
                        let payload = self.payload(page, off + a + b, len as usize)?;
                        out.push(record(&payload)?);
                    }
                }
                _ => return Err(format!("Unexpected page type {kind:#x} in a table")),
            }
        }
        Ok(out)
    }

    /// A cell's payload, following overflow pages when it doesn't fit on the page.
    fn payload(&self, page: &[u8], at: usize, len: usize) -> Result<Vec<u8>, String> {
        let u = self.usable;
        let x = u - 35;
        if len <= x {
            return Ok(page.get(at..at + len).ok_or("Bad cell size")?.to_vec());
        }
        let m = ((u - 12) * 32 / 255) - 23;
        let k = m + (len - m) % (u - 4);
        let local = if k <= x { k } else { m };
        let mut out = page.get(at..at + local).ok_or("Bad cell size")?.to_vec();
        let mut next = u32::from_be_bytes(page.get(at + local..at + local + 4).ok_or("Bad overflow pointer")?.try_into().unwrap());
        let mut guard = 0;
        while out.len() < len && next != 0 {
            guard += 1;
            if guard > MAX_PAGES_VISITED {
                return Err("Overflow pages loop".into());
            }
            let p = self.page(next)?;
            next = u32::from_be_bytes(p[0..4].try_into().unwrap());
            let take = (len - out.len()).min(u - 4);
            out.extend_from_slice(&p[4..4 + take]);
        }
        Ok(out)
    }

    /// Rows of the named table as column name → value maps.
    pub fn table(&self, name: &str) -> Result<Vec<std::collections::HashMap<String, Value>>, String> {
        let schema = self.rows(1)?;
        let row = schema
            .iter()
            .find(|r| r.first().and_then(Value::text).as_deref() == Some("table") && r.get(1).and_then(Value::text).is_some_and(|n| n.eq_ignore_ascii_case(name)))
            .ok_or_else(|| format!("No {name} table"))?;
        let root = match row.get(3) {
            Some(Value::Int(r)) => *r as u32,
            _ => return Err("Bad schema row".into()),
        };
        let cols = columns(&row.get(4).and_then(Value::text).unwrap_or_default());
        Ok(self
            .rows(root)?
            .into_iter()
            .map(|r| cols.iter().cloned().zip(r.into_iter().chain(std::iter::repeat(Value::Null))).collect())
            .collect())
    }
}

fn varint(b: &[u8], at: usize) -> Result<(u64, usize), String> {
    let mut v: u64 = 0;
    for i in 0..9 {
        let byte = *b.get(at + i).ok_or("Truncated number")?;
        if i == 8 {
            return Ok(((v << 8) | byte as u64, 9));
        }
        v = (v << 7) | (byte & 0x7f) as u64;
        if byte & 0x80 == 0 {
            return Ok((v, i + 1));
        }
    }
    unreachable!()
}

fn record(p: &[u8]) -> Result<Vec<Value>, String> {
    let (hlen, mut at) = varint(p, 0)?;
    let mut types = vec![];
    while at < hlen as usize {
        let (t, n) = varint(p, at)?;
        types.push(t);
        at += n;
    }
    let mut body = hlen as usize;
    let mut out = vec![];
    let int = |b: &[u8]| -> i64 {
        let mut v: i64 = if b.first().is_some_and(|x| x & 0x80 != 0) { -1 } else { 0 };
        for x in b {
            v = (v << 8) | *x as i64;
        }
        v
    };
    for t in types {
        let size = match t {
            0 | 8 | 9 | 10 | 11 => 0,
            1 => 1,
            2 => 2,
            3 => 3,
            4 => 4,
            5 => 6,
            6 | 7 => 8,
            n => ((n - 12) / 2) as usize,
        };
        let bytes = p.get(body..body + size).ok_or("Truncated record")?;
        body += size;
        out.push(match t {
            0 | 10 | 11 => Value::Null,
            8 => Value::Int(0),
            9 => Value::Int(1),
            1..=6 => Value::Int(int(bytes)),
            7 => Value::Real(f64::from_bits(u64::from_be_bytes(bytes.try_into().unwrap()))),
            n if n % 2 == 0 => Value::Blob(bytes.to_vec()),
            _ => Value::Text(String::from_utf8_lossy(bytes).into_owned()),
        });
    }
    Ok(out)
}

/// Column names from a CREATE TABLE statement.
fn columns(sql: &str) -> Vec<String> {
    let Some(open) = sql.find('(') else { return vec![] };
    let inner = &sql[open + 1..sql.rfind(')').unwrap_or(sql.len())];
    let mut out = vec![];
    let mut depth = 0;
    let mut cur = String::new();
    for c in inner.chars().chain(std::iter::once(',')) {
        match c {
            '(' => {
                depth += 1;
                cur.push(c);
            }
            ')' => {
                depth -= 1;
                cur.push(c);
            }
            ',' if depth == 0 => {
                let first = cur.split_whitespace().next().unwrap_or("").trim_matches(['"', '`', '[', ']']).to_string();
                let up = first.to_ascii_uppercase();
                if !first.is_empty() && !["PRIMARY", "FOREIGN", "UNIQUE", "CHECK", "CONSTRAINT"].contains(&up.as_str()) {
                    out.push(first);
                }
                cur.clear();
            }
            _ => cur.push(c),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn column_names() {
        assert_eq!(columns("CREATE TABLE T (ID char(16) NOT NULL, NAME text, DEF blob, PRIMARY KEY (ID), FOREIGN KEY(NAME) REFERENCES X(ID))"), vec!["ID", "NAME", "DEF"]);
    }

    #[test]
    fn varints_and_records() {
        assert_eq!(varint(&[0x81, 0x00], 0).unwrap(), (128, 2));
        // header len 3, types: int8 (1), text len 2 (17)
        let r = record(&[3, 1, 17, 0xff, b'h', b'i']).unwrap();
        assert_eq!(r, vec![Value::Int(-1), Value::Text("hi".into())]);
    }
}
