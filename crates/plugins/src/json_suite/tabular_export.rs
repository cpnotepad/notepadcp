// SPDX-License-Identifier: MIT
//! Source-preserving strict JSON export; no serde Value map or numeric conversion.
//! Strings alone are decoded to Unicode scalars; duplicate keys are rejected.
use super::{Result, MAX_INPUT, MAX_NODES};
use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write;
const MAX_DEPTH: usize = 128;
const MAX_COLUMNS: usize = 2048;
const MAX_CELLS: usize = 262_144;

struct Node<'a> {
    raw: &'a str,
    kind: Kind<'a>,
}
enum Kind<'a> {
    String(String),
    Atom,
    Number { float: bool },
    Array(Vec<Node<'a>>),
    Object(Vec<(String, Node<'a>)>),
}
struct Parser<'a> {
    s: &'a str,
    at: usize,
    nodes: usize,
}
impl<'a> Parser<'a> {
    fn byte(&self) -> Option<u8> {
        self.s.as_bytes().get(self.at).copied()
    }
    fn ws(&mut self) {
        while matches!(self.byte(), Some(b' ' | b'\t' | b'\r' | b'\n')) {
            self.at += 1;
        }
    }
    fn eat(&mut self, b: u8) -> bool {
        if self.byte() == Some(b) {
            self.at += 1;
            true
        } else {
            false
        }
    }
    fn expect(&mut self, b: u8) -> Result<()> {
        if self.eat(b) {
            Ok(())
        } else {
            Err(format!("Expected JSON delimiter at byte {}", self.at))
        }
    }
    fn string(&mut self) -> Result<String> {
        let start = self.at;
        self.expect(b'"')?;
        while let Some(b) = self.byte() {
            self.at += 1;
            match b {
                b'\\' => {
                    if self.byte().is_none() {
                        break;
                    }
                    self.at += 1;
                }
                b'"' => {
                    return serde_json::from_str::<String>(&self.s[start..self.at]).map_err(|_| {
                        "Invalid JSON string escape or unpaired Unicode surrogate; export refused"
                            .into()
                    })
                }
                _ => {}
            }
        }
        Err("Unterminated JSON string".into())
    }
    fn digits(&mut self) -> bool {
        let start = self.at;
        while self.byte().is_some_and(|b| b.is_ascii_digit()) {
            self.at += 1;
        }
        self.at > start
    }
    fn number(&mut self) -> Result<bool> {
        self.eat(b'-');
        match self.byte() {
            Some(b'0') => {
                self.at += 1;
            }
            Some(b'1'..=b'9') => {
                self.digits();
            }
            _ => return Err("Invalid JSON number".into()),
        }
        let mut float = false;
        if self.eat(b'.') {
            float = true;
            if !self.digits() {
                return Err("Missing JSON fraction digits".into());
            }
        }
        if matches!(self.byte(), Some(b'e' | b'E')) {
            float = true;
            self.at += 1;
            if matches!(self.byte(), Some(b'+' | b'-')) {
                self.at += 1;
            }
            if !self.digits() {
                return Err("Missing JSON exponent digits".into());
            }
        }
        Ok(float)
    }
    fn value(&mut self, depth: usize) -> Result<Node<'a>> {
        self.ws();
        if depth > MAX_DEPTH || self.nodes >= MAX_NODES {
            return Err("Export tree depth or node limit exceeded".into());
        }
        self.nodes += 1;
        let start = self.at;
        let kind = match self.byte() {
            Some(b'"') => Kind::String(self.string()?),
            Some(b'[') => {
                self.at += 1;
                self.ws();
                let mut items = Vec::new();
                if !self.eat(b']') {
                    loop {
                        items.push(self.value(depth + 1)?);
                        self.ws();
                        if self.eat(b']') {
                            break;
                        }
                        self.expect(b',')?;
                    }
                }
                Kind::Array(items)
            }
            Some(b'{') => {
                self.at += 1;
                self.ws();
                let mut items = Vec::new();
                let mut keys = BTreeSet::new();
                if !self.eat(b'}') {
                    loop {
                        self.ws();
                        let key = self.string()?;
                        if !keys.insert(key.clone()) {
                            return Err("Duplicate JSON object key; export would be ambiguous and was refused".into());
                        }
                        self.ws();
                        self.expect(b':')?;
                        items.push((key, self.value(depth + 1)?));
                        self.ws();
                        if self.eat(b'}') {
                            break;
                        }
                        self.expect(b',')?;
                    }
                }
                Kind::Object(items)
            }
            Some(b'-' | b'0'..=b'9') => Kind::Number {
                float: self.number()?,
            },
            Some(b'n' | b't' | b'f') => {
                let literal = match self.byte() {
                    Some(b'n') => "null",
                    Some(b't') => "true",
                    _ => "false",
                };
                if !self.s[self.at..].starts_with(literal) {
                    return Err("Invalid JSON literal".into());
                }
                self.at += literal.len();
                Kind::Atom
            }
            _ => return Err(format!("Expected JSON value at byte {}", self.at)),
        };
        Ok(Node {
            raw: &self.s[start..self.at],
            kind,
        })
    }
}
fn parse(source: &str) -> Result<Node<'_>> {
    if source.len() > MAX_INPUT {
        return Err("Export input exceeds 1 MiB".into());
    }
    let source = source.strip_prefix('\u{feff}').unwrap_or(source);
    let mut parser = Parser {
        s: source,
        at: 0,
        nodes: 0,
    };
    let node = parser.value(0)?;
    parser.ws();
    if parser.at != source.len() {
        return Err(format!(
            "Unexpected JSON trailing text at byte {}",
            parser.at
        ));
    }
    Ok(node)
}

fn append(out: &mut String, s: &str) -> Result<()> {
    if out.len().saturating_add(s.len()) > MAX_INPUT {
        return Err("Export output exceeds 1 MiB".into());
    }
    out.push_str(s);
    Ok(())
}
fn append_char(out: &mut String, c: char) -> Result<()> {
    if out.len().saturating_add(c.len_utf8()) > MAX_INPUT {
        return Err("Export output exceeds 1 MiB".into());
    }
    out.push(c);
    Ok(())
}
fn yaml_quote(out: &mut String, text: &str) -> Result<()> {
    append(out, "\"")?;
    for c in text.chars() {
        match c {
            '"' => append(out, "\\\"")?,
            '\\' => append(out, "\\\\")?,
            c if c as u32 > 0xffff => {
                // YAML's \U escape is one scalar; JSON surrogate-pair
                // escapes cannot be copied verbatim into YAML.
                let mut escaped = String::with_capacity(10);
                let _ = write!(escaped, "\\U{:08X}", c as u32);
                append(out, &escaped)?;
            }
            c if c.is_control()
                || matches!(
                    c,
                    '\u{2028}' | '\u{2029}' | '\u{feff}' | '\u{fffe}' | '\u{ffff}'
                ) =>
            {
                let mut escaped = String::with_capacity(6);
                let _ = write!(escaped, "\\u{:04X}", c as u32);
                append(out, &escaped)?;
            }
            c => append_char(out, c)?,
        }
    }
    append(out, "\"")
}
fn nonempty_container(node: &Node<'_>) -> bool {
    match &node.kind {
        Kind::Array(v) => !v.is_empty(),
        Kind::Object(v) => !v.is_empty(),
        _ => false,
    }
}
fn yaml_scalar(node: &Node<'_>, out: &mut String) -> Result<()> {
    match &node.kind {
        Kind::String(s) => yaml_quote(out, s),
        Kind::Number { float: true } => {
            // The standard core float tag disambiguates exponent notation
            // even for older resolvers; preserve the complete original token.
            append(out, "!!float ")?;
            append(out, node.raw)
        }
        Kind::Array(v) if v.is_empty() => append(out, "[]"),
        Kind::Object(v) if v.is_empty() => append(out, "{}"),
        Kind::Atom | Kind::Number { float: false } => append(out, node.raw),
        _ => Err("Expected scalar or empty container".into()),
    }
}
fn yaml_item(node: &Node<'_>, depth: usize, out: &mut String) -> Result<()> {
    if nonempty_container(node) {
        append(out, "\n")?;
        yaml_emit(node, depth + 2, out)
    } else {
        append(out, " ")?;
        yaml_scalar(node, out)?;
        append(out, "\n")
    }
}
fn yaml_emit(node: &Node<'_>, depth: usize, out: &mut String) -> Result<()> {
    let indent = " ".repeat(depth);
    match &node.kind {
        Kind::Object(v) if !v.is_empty() => {
            for (key, value) in v {
                append(out, &indent)?;
                yaml_quote(out, key)?;
                append(out, ":")?;
                yaml_item(value, depth, out)?;
            }
        }
        Kind::Array(v) if !v.is_empty() => {
            for value in v {
                append(out, &indent)?;
                append(out, "-")?;
                yaml_item(value, depth, out)?;
            }
        }
        _ => {
            append(out, &indent)?;
            yaml_scalar(node, out)?;
            append(out, "\n")?;
        }
    }
    Ok(())
}
/// Convert a validated strict source view, preserving all numeric spellings.
pub fn yaml_source(source: &str) -> Result<String> {
    let node = parse(source)?;
    let mut out = String::new();
    yaml_emit(&node, 0, &mut out)?;
    Ok(out)
}

fn cell<'n>(node: Option<&'n Node<'_>>) -> &'n str {
    match node {
        None => "",
        Some(Node {
            kind: Kind::String(s),
            ..
        }) => s,
        Some(n) => n.raw,
    }
}
fn append_row<'a>(
    out: &mut String,
    cells: impl IntoIterator<Item = &'a str>,
    delimiter: char,
    columns: usize,
) -> Result<()> {
    for (index, value) in cells.into_iter().enumerate() {
        if index > 0 {
            append_char(out, delimiter)?;
        }
        // CSV cannot safely carry embedded NUL/control bytes other than the
        // line breaks and tab accepted by common UTF-8 CSV/TSV parsers.
        if value
            .chars()
            .any(|c| c.is_control() && !matches!(c, '\r' | '\n' | '\t'))
        {
            return Err("CSV cell contains an unsupported control character".into());
        }
        if (columns == 1 && value.is_empty()) || value.contains([delimiter, '"', '\r', '\n']) {
            append(out, "\"")?;
            for part in value.split_inclusive('"') {
                append(out, part)?;
                if part.ends_with('"') {
                    append(out, "\"")?;
                }
            }
            append(out, "\"")?;
        } else {
            append(out, value)?;
        }
    }
    append(out, "\r\n")
}
fn table_budget(rows: usize, columns: usize) -> Result<()> {
    if columns == 0 || columns > MAX_COLUMNS {
        return Err("CSV requires 1–2048 columns".into());
    }
    let total_rows = rows.checked_add(1).ok_or("CSV row limit exceeded")?;
    // Reject sparse, huge Cartesian tables before iterating missing cells.
    if total_rows
        .checked_mul(columns)
        .is_none_or(|n| n > MAX_CELLS)
        || total_rows
            .checked_mul(columns + 1)
            .is_none_or(|n| n > MAX_INPUT)
    {
        return Err("CSV table work or minimum output limit exceeded".into());
    }
    Ok(())
}
/// Convert strict JSON source to a bounded UTF-8 CSV/TSV/semicolon table.
pub fn csv_source(source: &str, delimiter: char) -> Result<String> {
    if !matches!(delimiter, ',' | '\t' | ';') {
        return Err("Unsupported CSV delimiter".into());
    }
    let root = parse(source)?;
    let rows: &[Node<'_>] = match &root.kind {
        Kind::Array(a) => a,
        _ => std::slice::from_ref(&root),
    };
    if rows.is_empty() {
        return Ok(String::new());
    }
    let mut out = String::new();
    if rows.iter().all(|n| matches!(n.kind, Kind::Object(_))) {
        let mut keys = BTreeSet::new();
        for row in rows {
            if let Kind::Object(members) = &row.kind {
                for (key, _) in members {
                    keys.insert(key.as_str());
                    if keys.len() > MAX_COLUMNS {
                        return Err("CSV column limit exceeded".into());
                    }
                }
            }
        }
        let columns = keys.len();
        table_budget(rows.len(), columns)?;
        let index: BTreeMap<_, _> = keys.iter().enumerate().map(|(i, &key)| (key, i)).collect();
        append_row(&mut out, keys.iter().copied(), delimiter, columns)?;
        for row in rows {
            let mut cells = vec![""; columns];
            if let Kind::Object(members) = &row.kind {
                for (key, node) in members {
                    cells[index[key.as_str()]] = cell(Some(node));
                }
            }
            append_row(&mut out, cells, delimiter, columns)?;
        }
    } else if rows.iter().all(|n| matches!(n.kind, Kind::Array(_))) {
        let columns = rows
            .iter()
            .filter_map(|n| {
                if let Kind::Array(v) = &n.kind {
                    Some(v.len())
                } else {
                    None
                }
            })
            .max()
            .unwrap_or(0);
        table_budget(rows.len(), columns)?;
        let headers = (1..=columns).map(|i| i.to_string()).collect::<Vec<_>>();
        append_row(
            &mut out,
            headers.iter().map(String::as_str),
            delimiter,
            columns,
        )?;
        for row in rows {
            if let Kind::Array(v) = &row.kind {
                append_row(
                    &mut out,
                    (0..columns).map(|i| cell(v.get(i))),
                    delimiter,
                    columns,
                )?;
            }
        }
    } else if rows
        .iter()
        .all(|n| !matches!(n.kind, Kind::Object(_) | Kind::Array(_)))
    {
        table_budget(rows.len(), 1)?;
        append_row(&mut out, ["value"], delimiter, 1)?;
        for row in rows {
            append_row(&mut out, [cell(Some(row))], delimiter, 1)?;
        }
    } else {
        return Err("CSV export requires uniform object rows, array rows, or scalar values".into());
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn source_numbers_and_duplicate_rejection() {
        let source = r#"{ "z":9007199254740993123456789,"a":1.000E+003,"b":-0,"huge":1e99999,"arr":[2,1.2300e-04,"\uD83D\uDE00"] }"#;
        let yaml = yaml_source(source).unwrap();
        assert!(yaml.contains("\"z\": 9007199254740993123456789"));
        assert!(yaml.contains("\"a\": !!float 1.000E+003"));
        assert!(yaml.contains("\"huge\": !!float 1e99999"));
        assert!(yaml.contains("\"b\": -0"));
        assert!(yaml.contains("  - 2\n  - !!float 1.2300e-04\n  - \"\\U0001F600\""));
        assert!(yaml.find("\"z\"").unwrap() < yaml.find("\"a\"").unwrap());
        let csv = csv_source(
            r#"[{"n":9007199254740993123456789,"v":1.000E+003,"nested":[2,1.2300e-04]}]"#,
            ',',
        )
        .unwrap();
        assert_eq!(
            csv,
            "n,nested,v\r\n9007199254740993123456789,\"[2,1.2300e-04]\",1.000E+003\r\n"
        );
        for bad in [
            r#"{"a":1,"\u0061":2}"#,
            r#"[{"x":{"a":1,"a":2}}]"#,
            r#"["\uD800"]"#,
        ] {
            assert!(yaml_source(bad).is_err());
            assert!(csv_source(bad, ',').is_err());
        }
    }
    #[test]
    fn strict_grammar_and_yaml_safe_keys() {
        for invalid in [
            "01",
            "1.",
            "1e",
            "[1,]",
            "{\"a\":1,}",
            "[1 2]",
            "true false",
            "\u{000b}1",
        ] {
            assert!(yaml_source(invalid).is_err(), "{invalid}");
        }
        let y = yaml_source(
            r#"{"<<":"&anchor","*: a":"quoted\n\"\u0085\u2028\u0000","empty":[],"obj":{}}"#,
        )
        .unwrap();
        assert!(y.contains("\"<<\": \"&anchor\""));
        assert!(y.contains("\"*: a\": \"quoted\\u000A\\\"\\u0085\\u2028\\u0000\""));
        assert!(y.contains("\"empty\": []"));
        assert!(y.contains("\"obj\": {}"));
    }
    #[test]
    fn csv_sparse_and_quote_budget() {
        let doc = format!(
            "[{}]",
            (0..600)
                .map(|i| format!("{{\"k{i}\":1}}"))
                .collect::<Vec<_>>()
                .join(",")
        );
        assert!(csv_source(&doc, ',').unwrap_err().contains("work"));
        assert_eq!(
            csv_source(r#"["a,b","x\r\ny","a\"b",""]"#, ',').unwrap(),
            "value\r\n\"a,b\"\r\n\"x\r\ny\"\r\n\"a\"\"b\"\r\n\"\"\r\n"
        );
        assert!(csv_source(r#"["\u0000"]"#, ',').is_err());
        assert_eq!(csv_source("[]", ',').unwrap(), "");
        assert!(csv_source("[{}]", ',').is_err());
    }
}

#[cfg(test)]
#[test]
fn offline_parser_fixtures() {
    let source = r#"{"big":9007199254740993123456789,"exp":1.000E+003,"array":[2,1],"emoji":"\uD83D\uDE00","<<":"&alias","empty":[],"obj":{}}"#;
    let yaml = yaml_source(source).unwrap();
    let csv=csv_source(r#"[{"n":9007199254740993123456789,"v":1.000E+003,"field":"line\r\n\"quoted\", end","nested":[2,1.2300e-04]}]"#,',').unwrap();
    if let Some(path) = std::env::var_os("NCP_TABULAR_TEST_OUTPUT") {
        let dir = std::path::PathBuf::from(path);
        std::fs::write(dir.join("source.yaml"), yaml).unwrap();
        std::fs::write(dir.join("source.csv"), csv).unwrap();
    }
}
