// SPDX-License-Identifier: MIT
//! Original bounded JSON editor tools; never resolve external schema references.
use serde_json::{json, Value};
use std::{ops::Range, path::Path};
pub const MAX_INPUT: usize = 1024 * 1024;
pub const MAX_NODES: usize = 20_000;
pub const MAX_FRAGMENTS: usize = 2048;
pub type Result<T> = std::result::Result<T, String>;

fn limit(s: &str) -> Result<()> {
    if s.len() > MAX_INPUT {
        Err("Input exceeds 1 MiB".into())
    } else {
        Ok(())
    }
}
pub fn parse(s: &str) -> Result<Value> {
    limit(s)?;
    serde_json::from_str(s.strip_prefix('\u{feff}').unwrap_or(s)).map_err(|e| e.to_string())
}
pub fn pretty(v: &Value) -> Result<String> {
    let s = serde_json::to_string_pretty(v).map_err(|e| e.to_string())?;
    limit(&s)?;
    Ok(s)
}

/// Format by changing only whitespace outside strings: preserves object ordering,
/// duplicate keys, exact number spellings, and string escape spellings.
pub fn format_lexemes(s: &str, indent: Option<&str>, compact_spaces: bool) -> Result<String> {
    validate_strict(s)?;
    if indent.is_some_and(|i| i.len() > 8 || !i.bytes().all(|b| matches!(b, b' ' | b'\t'))) {
        return Err("Invalid indentation".into());
    }
    let s = s.strip_prefix('\u{feff}').unwrap_or(s);
    let mut tokens: Vec<&str> = vec![];
    let mut at = 0;
    let bytes = s.as_bytes();
    while at < bytes.len() {
        let start = at;
        match bytes[at] {
            b' ' | b'\n' | b'\r' | b'\t' => {
                at += 1;
                continue;
            }
            b'{' | b'}' | b'[' | b']' | b':' | b',' => at += 1,
            b'"' => {
                at += 1;
                while at < bytes.len() {
                    let b = bytes[at];
                    at += 1;
                    if b == b'\\' {
                        at += 1;
                    } else if b == b'"' {
                        break;
                    }
                }
            }
            _ => {
                while at < bytes.len()
                    && !matches!(
                        bytes[at],
                        b' ' | b'\n' | b'\r' | b'\t' | b'{' | b'}' | b'[' | b']' | b':' | b','
                    )
                {
                    at += 1;
                }
            }
        }
        tokens.push(&s[start..at]);
    }
    let mut out = String::new();
    let mut depth = 0usize;
    fn line(out: &mut String, indent: &str, depth: usize) -> Result<()> {
        out.push('\n');
        for _ in 0..depth {
            out.push_str(indent);
            if out.len() > MAX_INPUT {
                return Err("Output exceeds 1 MiB".into());
            }
        }
        Ok(())
    }
    for (i, t) in tokens.iter().copied().enumerate() {
        let prev = i.checked_sub(1).and_then(|p| tokens.get(p)).copied();
        let next = tokens.get(i + 1).copied();
        match t {
            "{" | "[" => {
                out.push_str(t);
                depth += 1;
                if let Some(indent) = indent {
                    if !matches!(next, Some("}" | "]")) {
                        line(&mut out, indent, depth)?
                    }
                }
            }
            "}" | "]" => {
                depth = depth.checked_sub(1).ok_or("Invalid JSON depth")?;
                if let Some(indent) = indent {
                    if !matches!(prev, Some("{" | "[")) {
                        line(&mut out, indent, depth)?
                    }
                }
                out.push_str(t);
            }
            "," => {
                out.push(',');
                if let Some(indent) = indent {
                    line(&mut out, indent, depth)?
                } else if compact_spaces {
                    out.push(' ')
                }
            }
            ":" => {
                out.push(':');
                if indent.is_some() || compact_spaces {
                    out.push(' ')
                }
            }
            _ => out.push_str(t),
        }
        limit(&out)?;
    }
    Ok(out)
}
/// Validate a strict JSON source without constructing a machine number or map.
pub fn validate_strict(source: &str) -> Result<()> {
    limit(source)?;
    crate::json_import::lexical::validate_source(source, 128, MAX_NODES).map_err(|e| e.detail)
}
/// Strict grammar error relative to original UTF-8 bytes, including starting BOM.
pub fn syntax_location(s: &str) -> Result<Option<(String, usize, usize, usize)>> {
    limit(s)?;
    match crate::json_import::lexical::validate_source(s, 128, MAX_NODES) {
        Ok(()) => Ok(None),
        Err(e) => Ok(Some((e.detail, e.line, e.column, e.offset))),
    }
}
#[derive(Debug, Clone)]
pub struct Node {
    pub path: String,
    pub label: String,
    pub range: Range<usize>,
    pub depth: usize,
    pub parent: Option<usize>,
    pub expandable: bool,
}
struct Scanner<'a> {
    s: &'a str,
    at: usize,
    nodes: Vec<Node>,
    text_cost: usize,
}
const MAX_TREE_TEXT: usize = 8 * MAX_INPUT;
impl<'a> Scanner<'a> {
    fn ws(&mut self) {
        while self
            .s
            .as_bytes()
            .get(self.at)
            .is_some_and(|b| b.is_ascii_whitespace())
        {
            self.at += 1
        }
    }
    fn byte(&self) -> Option<u8> {
        self.s.as_bytes().get(self.at).copied()
    }
    fn string(&mut self) -> Result<String> {
        let start = self.at;
        if self.byte() != Some(b'"') {
            return Err("Expected JSON string".into());
        }
        self.at += 1;
        while let Some(b) = self.byte() {
            self.at += 1;
            match b {
                b'\\' => self.at += 1,
                b'"' => {
                    return serde_json::from_str(&self.s[start..self.at])
                        .map_err(|e| e.to_string());
                }
                _ => {}
            }
        }
        Err("Unterminated string".into())
    }
    fn value(
        &mut self,
        path: String,
        label: String,
        depth: usize,
        parent: Option<usize>,
    ) -> Result<()> {
        if depth > 128 || self.nodes.len() >= MAX_NODES || path.len() > 8192 {
            return Err("Tree size or depth limit exceeded".into());
        }
        // Bound repeated prefixes (e.g. thousands of children under a long object key).
        // Label previews and numeric lexemes are further charged after construction.
        self.text_cost = self
            .text_cost
            .saturating_add(path.len())
            .saturating_add(label.len());
        if self.text_cost > MAX_TREE_TEXT {
            return Err("Expanded tree path/label budget exceeded (8 MiB)".into());
        }
        let original_label_bytes = label.len();
        self.ws();
        let start = self.at;
        let expandable = matches!(self.byte(), Some(b'{' | b'['));
        let index = self.nodes.len();
        self.nodes.push(Node {
            path: path.clone(),
            label,
            range: start..start,
            depth,
            parent,
            expandable,
        });
        match self.byte() {
            Some(b'{' | b'[') => {
                let obj = self.byte() == Some(b'{');
                let close = if obj { b'}' } else { b']' };
                self.at += 1;
                self.ws();
                let mut i = 0;
                if self.byte() != Some(close) {
                    loop {
                        self.ws();
                        let key = if obj {
                            let key = self.string()?;
                            self.ws();
                            if self.byte() != Some(b':') {
                                return Err("Expected colon".into());
                            }
                            self.at += 1;
                            key
                        } else {
                            i.to_string()
                        };
                        let escaped = key.replace('~', "~0").replace('/', "~1");
                        self.value(format!("{path}/{escaped}"), key, depth + 1, Some(index))?;
                        i += 1;
                        self.ws();
                        if self.byte() == Some(close) {
                            break;
                        }
                        if self.byte() != Some(b',') {
                            return Err("Expected comma".into());
                        }
                        self.at += 1;
                    }
                }
                self.at += 1;
                self.nodes[index]
                    .label
                    .push_str(&format!("  {} ({i})", if obj { "{}" } else { "[]" }));
            }
            Some(b'"') => {
                let v = self.string()?;
                self.nodes[index]
                    .label
                    .push_str(&format!(": {:?}", v.chars().take(120).collect::<String>()));
            }
            Some(_) => {
                while self
                    .byte()
                    .is_some_and(|b| !b.is_ascii_whitespace() && !matches!(b, b',' | b'}' | b']'))
                {
                    self.at += 1
                }
                self.nodes[index].label.push_str(": ");
                self.nodes[index].label.push_str(&self.s[start..self.at]);
            }
            None => return Err("Expected value".into()),
        }
        self.text_cost = self
            .text_cost
            .saturating_add(self.nodes[index].label.len() - original_label_bytes);
        if self.text_cost > MAX_TREE_TEXT {
            return Err("Expanded tree path/label budget exceeded (8 MiB)".into());
        }
        self.nodes[index].range.end = self.at;
        Ok(())
    }
}
pub fn tree(s: &str) -> Result<Vec<Node>> {
    validate_strict(s)?;
    let mut p = Scanner {
        s,
        at: if s.starts_with('\u{feff}') { 3 } else { 0 },
        nodes: vec![],
        text_cost: 0,
    };
    p.value(String::new(), "$".into(), 0, None)?;
    Ok(p.nodes)
}
/// Schema operations use a semantic Value, unlike token-preserving formatting.
/// Refuse duplicate object names and numeric round-trip changes before validating,
/// inferring or generating from a schema that cannot faithfully represent the input.
pub fn semantic_value(source: &str) -> Result<Value> {
    let data = parse(source)?;
    let nodes = tree(source)?;
    let mut paths = std::collections::BTreeSet::new();
    for n in &nodes {
        if !paths.insert(n.path.as_str()) {
            return Err(
                "Duplicate object member: the schema engine cannot represent both values".into(),
            );
        }
    }
    for n in &nodes {
        let original = &source[n.range.clone()];
        if original
            .as_bytes()
            .first()
            .is_some_and(|b| b.is_ascii_digit() || *b == b'-')
        {
            let number = data
                .pointer(&n.path)
                .and_then(Value::as_number)
                .ok_or("Cannot match schema number to original source")?;
            let written = query::Decimal::parse(original)?;
            let represented = query::Decimal::parse(&number.to_string())?;
            if written.cmp(&represented) != std::cmp::Ordering::Equal {
                return Err("Numeric precision exceeds the schema engine; source was not rounded or modified".into());
            }
        }
    }
    Ok(data)
}
pub fn path_at(nodes: &[Node], at: usize) -> Option<&str> {
    nodes
        .iter()
        .filter(|n| n.range.contains(&at))
        .max_by_key(|n| n.depth)
        .map(|n| n.path.as_str())
}
/// Locate maximal non-overlapping JSON values. Retry budget bounds malformed input.
pub fn fragments(s: &str) -> Result<Vec<Range<usize>>> {
    limit(s)?;
    let mut out = vec![];
    let mut at = 0;
    let mut attempts = 0;
    let mut budget = MAX_INPUT * 8;
    while at < s.len() {
        let c = s[at..].chars().next().unwrap();
        if !matches!(c, '{' | '[' | '"' | 't' | 'f' | 'n' | '-' | '0'..='9')
            || (at > 0
                && s[..at].chars().next_back().is_some_and(|p| {
                    p.is_alphanumeric()
                        || p == '_'
                        || (p == '.' && (c.is_ascii_digit() || c == '-'))
                }))
        {
            at += c.len_utf8();
            continue;
        }
        attempts += 1;
        if attempts > 16_384 {
            return Err("Fragment search work limit exceeded".into());
        }
        if let Ok(consumed) = crate::json_import::lexical::validate_prefix(&s[at..], 128, MAX_NODES)
        {
            let end = at + consumed;
            budget = budget
                .checked_sub(end - at)
                .ok_or("Fragment search work limit exceeded")?;
            let end_ok = s[end..].chars().next().is_none_or(|x| {
                !x.is_alphanumeric() && x != '_' && !(x == '.' && (c.is_ascii_digit() || c == '-'))
            });
            if end_ok {
                if out.len() == MAX_FRAGMENTS {
                    return Err("More than 2048 fragments".into());
                }
                out.push(at..end);
                at = end;
                continue;
            }
        } else {
            budget = budget
                .checked_sub(s.len() - at)
                .ok_or("Fragment search work limit exceeded")?;
        }
        at += c.len_utf8();
    }
    Ok(out)
}

mod lexical_sort;
pub use lexical_sort::sort_array_source;

pub fn sort_arrays(v: &mut Value, descending: bool, recursive: bool, key: &str) -> Result<()> {
    fn visit(v: &mut Value, descending: bool, recursive: bool, key: &str) {
        if recursive {
            match v {
                Value::Array(a) => {
                    for x in a.iter_mut() {
                        visit(x, descending, recursive, key)
                    }
                }
                Value::Object(o) => {
                    for x in o.values_mut() {
                        visit(x, descending, recursive, key)
                    }
                }
                _ => {}
            }
        }
        if let Value::Array(a) = v {
            fn rank(v: &Value) -> u8 {
                match v {
                    Value::Null => 0,
                    Value::Bool(_) => 1,
                    Value::Number(_) => 2,
                    Value::String(_) => 3,
                    Value::Array(_) => 4,
                    Value::Object(_) => 5,
                }
            }
            let mut tagged: Vec<_> = std::mem::take(a)
                .into_iter()
                .map(|x| {
                    let selected = if key.is_empty() {
                        &x
                    } else {
                        x.get(key).unwrap_or(&Value::Null)
                    };
                    (
                        rank(selected),
                        selected.as_f64(),
                        selected
                            .as_str()
                            .map(str::to_owned)
                            .unwrap_or_else(|| selected.to_string()),
                        x,
                    )
                })
                .collect();
            tagged.sort_by(|a, b| {
                let order = a.0.cmp(&b.0).then_with(|| match (a.1, b.1) {
                    (Some(x), Some(y)) => x.total_cmp(&y).then_with(|| a.2.cmp(&b.2)),
                    _ => a.2.cmp(&b.2),
                });
                if descending {
                    order.reverse()
                } else {
                    order
                }
            });
            *a = tagged.into_iter().map(|x| x.3).collect();
        }
    }
    if !recursive && !v.is_array() {
        return Err("Select an array or enable recursive sort".into());
    }
    visit(v, descending, recursive, key);
    Ok(())
}
/// Transform the original value tokens, not a `Value` map: JSON allows duplicate
/// member spellings and significant long numeric tokens must not be rounded.
pub fn json_to_lines(s: &str) -> Result<String> {
    let nodes = tree(s)?;
    let root = nodes.first().ok_or("Expected JSON array")?;
    if s.as_bytes().get(root.range.start) != Some(&b'[') {
        return Err("JSON Lines export requires a root array".into());
    }
    let mut out = String::new();
    for n in nodes.iter().filter(|n| n.parent == Some(0)) {
        if !out.is_empty() {
            out.push('\n');
        }
        out.push_str(&format_lexemes(&s[n.range.clone()], None, false)?);
        limit(&out)?;
    }
    Ok(out)
}
pub fn lines_to_json(s: &str) -> Result<String> {
    limit(s)?;
    let normalized = s
        .strip_prefix('\u{feff}')
        .unwrap_or(s)
        .replace("\r\n", "\n")
        .replace('\r', "\n");
    let mut out = String::from("[");
    let mut count = 0;
    for (idx, line) in normalized.split('\n').enumerate() {
        let line = line.trim_matches([' ', '\t']);
        if line.is_empty() {
            continue;
        }
        if count >= MAX_NODES {
            return Err("JSON Lines record limit exceeded".into());
        }
        if line.starts_with('\u{feff}') {
            return Err(format!("Line {}: unexpected BOM", idx + 1));
        }
        let compact =
            format_lexemes(line, None, false).map_err(|e| format!("Line {}: {e}", idx + 1))?;
        if count != 0 {
            out.push(',');
        }
        out.push_str(&compact);
        limit(&out)?;
        count += 1;
    }
    out.push(']');
    format_lexemes(&out, Some("  "), false)
}
mod tabular_export;
pub use tabular_export::{csv_source, yaml_source};
/// Convenience for already materialized values. Source editor exports use
/// yaml_source so source numeric spellings and duplicate keys are never lost.
pub fn yaml(v: &Value) -> Result<String> {
    yaml_source(&v.to_string())
}
pub fn quote(s: &str) -> Result<String> {
    limit(s)?;
    let q = json!(s).to_string();
    limit(&q)?;
    Ok(q)
}
pub fn unquote(s: &str) -> Result<String> {
    let v = parse(s)?;
    v.as_str()
        .map(str::to_owned)
        .ok_or("Expected a JSON string".into())
}
/// The upstream dump command accepts two-digit hexadecimal string escapes.
/// Keep this extension local to the explicit dump; normal JSON parsing remains strict.
pub fn unquote_dump(s: &str) -> Result<String> {
    limit(s)?;
    let source = s
        .strip_prefix('\u{feff}')
        .unwrap_or(s)
        .trim_matches([' ', '\t', '\r', '\n']);
    if !source.starts_with('"') {
        return Err("Expected a double-quoted JSON string".into());
    }
    let mut chars = source.chars();
    let mut strict = String::with_capacity(source.len());
    strict.push(chars.next().unwrap());
    while let Some(c) = chars.next() {
        strict.push(c);
        if c == '"' {
            strict.extend(chars);
            break;
        }
        if c == '\\' {
            let escape = chars.next().ok_or("Incomplete string escape")?;
            if escape == 'x' {
                let a = chars
                    .next()
                    .filter(char::is_ascii_hexdigit)
                    .ok_or("Expected two hexadecimal digits after \\x")?;
                let b = chars
                    .next()
                    .filter(char::is_ascii_hexdigit)
                    .ok_or("Expected two hexadecimal digits after \\x")?;
                strict.push_str("u00");
                strict.push(a);
                strict.push(b);
            } else {
                strict.push(escape);
            }
        }
    }
    // At most 3/2 expansion per hexadecimal escape; original input was bounded.
    let value: String = serde_json::from_str(&strict).map_err(|e| e.to_string())?;
    limit(&value)?;
    Ok(value)
}
#[cfg(test)]
#[test]
fn explicit_string_dump_hex_escape_only() {
    assert_eq!(
        unquote_dump(r#""f\x20fw\xFF\uD83D\uDE00\r\n""#).unwrap(),
        "f fwÿ😀\r\n"
    );
    assert_eq!(unquote_dump(r#""\\x20""#).unwrap(), r"\x20");
    assert!(unquote(r#""\x20""#).is_err());
    assert!(format_lexemes(r#""\x20""#, None, false).is_err());
    for bad in [
        r#""\x2""#,
        r#""\xZZ""#,
        r#""\uD800""#,
        r#""\x20" "another""#,
        "'a'",
        "[\"a\"]",
    ] {
        assert!(unquote_dump(bad).is_err(), "{bad}");
    }
}
pub fn ini(s: &str) -> Result<Value> {
    parse_ini(s).map(|r| r.0)
}
pub fn ini_tree(s: &str) -> Result<Vec<Node>> {
    parse_ini(s).map(|r| r.1)
}
/// Conventional sections, equals/colon delimiters, and more-indented multiline values.
/// The tree uses source byte positions, not locations in synthetic JSON.
fn parse_ini(s: &str) -> Result<(Value, Vec<Node>)> {
    limit(s)?;
    let mut root = serde_json::Map::new();
    let mut section = String::new();
    let mut nodes = vec![Node {
        path: String::new(),
        label: "$".into(),
        range: 0..s.len(),
        depth: 0,
        parent: None,
        expandable: true,
    }];
    let mut section_node = None;
    let mut previous: Option<(String, usize, usize)> = None;
    let mut offset = 0;
    for (i, raw) in s.split_inclusive('\n').enumerate() {
        let start = offset;
        offset += raw.len();
        let line = raw.trim_end_matches(['\n', '\r']);
        let text = line.trim();
        let indent = line.len() - line.trim_start().len();
        if text.is_empty() || text.starts_with([';', '#']) {
            previous = None;
            continue;
        }
        if let Some((key, pi, old_indent)) = &previous {
            if indent > *old_indent {
                let map = if section.is_empty() {
                    &mut root
                } else {
                    root.get_mut(&section)
                        .and_then(Value::as_object_mut)
                        .ok_or("Section conflicts with key")?
                };
                if let Some(Value::String(v)) = map.get_mut(key) {
                    v.push('\n');
                    v.push_str(text);
                    nodes[*pi].range.end = start + line.len();
                    nodes[*pi].label =
                        format!("{key}: {:?}", v.chars().take(120).collect::<String>());
                    if let Some(si) = section_node {
                        let n: &mut Node = &mut nodes[si];
                        n.range.end = start + line.len();
                    }
                    continue;
                }
            }
        }
        if text.starts_with('[') && text.ends_with(']') {
            section = text[1..text.len() - 1].trim().to_owned();
            if section.is_empty() || root.contains_key(&section) {
                return Err(format!("Empty or duplicate section at line {}", i + 1));
            }
            root.insert(section.clone(), json!({}));
            let path = format!("/{}", section.replace('~', "~0").replace('/', "~1"));
            section_node = Some(nodes.len());
            nodes.push(Node {
                path,
                label: section.clone(),
                range: start + indent..start + line.len(),
                depth: 1,
                parent: Some(0),
                expandable: true,
            });
            previous = None;
        } else {
            let (k, v) = text
                .split_once(['=', ':'])
                .ok_or_else(|| format!("Expected key=value at line {}", i + 1))?;
            let key = k.trim().to_owned();
            let map = if section.is_empty() {
                &mut root
            } else {
                root.get_mut(&section)
                    .and_then(Value::as_object_mut)
                    .ok_or("Section conflicts with key")?
            };
            if key.is_empty() || map.contains_key(&key) {
                return Err(format!("Empty or duplicate key at line {}", i + 1));
            }
            let value = v.trim().to_owned();
            map.insert(key.clone(), json!(value));
            let parent = section_node.unwrap_or(0);
            let path = format!(
                "{}/{}",
                nodes[parent].path,
                key.replace('~', "~0").replace('/', "~1")
            );
            let idx = nodes.len();
            nodes.push(Node {
                path,
                label: format!("{key}: {:?}", value.chars().take(120).collect::<String>()),
                range: start + indent..start + line.len(),
                depth: if section_node.is_some() { 2 } else { 1 },
                parent: Some(parent),
                expandable: false,
            });
            if let Some(si) = section_node {
                let n: &mut Node = &mut nodes[si];
                n.range.end = start + line.len();
            }
            previous = Some((key, idx, indent));
        }
        if nodes.len() > MAX_NODES {
            return Err("INI tree size limit exceeded".into());
        }
    }
    Ok((Value::Object(root), nodes))
}
pub fn regex_matches(s: &str, pattern: &str) -> Result<Value> {
    limit(s)?;
    if pattern.len() > 4096 {
        return Err("Pattern exceeds 4096 bytes".into());
    }
    let re = regex::RegexBuilder::new(pattern)
        .size_limit(1024 * 1024)
        .dfa_size_limit(1024 * 1024)
        .build()
        .map_err(|e| e.to_string())?;
    let mut out = vec![];
    let mut total = 0;
    for c in re.captures_iter(s) {
        if out.len() >= MAX_FRAGMENTS {
            return Err("More than 2048 matches".into());
        }
        let m = c.get(0).unwrap();
        let groups = c
            .iter()
            .skip(1)
            .map(|m| m.map(|m| m.as_str()))
            .collect::<Vec<_>>();
        let v = json!({"start":m.start(),"end":m.end(),"match":m.as_str(),"groups":groups});
        total += v.to_string().len();
        if total > MAX_INPUT {
            return Err("Regex output exceeds 1 MiB".into());
        }
        out.push(v);
    }
    Ok(Value::Array(out))
}
pub fn read_json_file(p: &Path) -> Result<Value> {
    let raw = crate::json_import::read_one_lexical(p)?;
    semantic_value(&raw)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn tree_locations_and_pointer_escaping() {
        let s = r#"{"β/~": [0, {"x":"é"}], "k":null}"#;
        let n = tree(s).unwrap();
        let x = n.iter().find(|n| n.path == "/β~1~0/1/x").unwrap();
        assert_eq!(&s[x.range.clone()], r#""é""#);
        assert_eq!(path_at(&n, x.range.start), Some("/β~1~0/1/x"));
        assert!(tree("{").is_err());
    }
    #[test]
    fn fragments_and_limits() {
        let s = "prefix { \"a\": 2 } junk [1,2] trailing true";
        let r = fragments(s).unwrap();
        assert_eq!(
            r.iter().map(|r| &s[r.clone()]).collect::<Vec<_>>(),
            vec!["{ \"a\": 2 }", "[1,2]", "true"]
        );
        assert!(parse(&"a".repeat(MAX_INPUT + 1)).is_err());
        assert!(fragments("wordtrue word123").unwrap().is_empty());
    }
    #[test]
    fn array_sort_and_transform() {
        assert_eq!(self_test_report().unwrap().len(), 8);
        let mut v = json!([{"n":10},{"n":2},{"n":1}]);
        sort_arrays(&mut v, false, false, "n").unwrap();
        assert_eq!(v[0]["n"], 1);
        let s = json_to_lines("[1,{\"x\":2}]").unwrap();
        assert_eq!(
            parse(&lines_to_json(&s).unwrap()).unwrap(),
            json!([1,{"x":2}])
        );
        assert_eq!(unquote(&quote("λ\r\n\t").unwrap()).unwrap(), "λ\r\n\t");
        assert!(unquote("123").is_err());
        assert!(yaml(&json!({"a":[1,true]})).unwrap().contains("  - true"));
    }
    #[test]
    fn formatting_preserves_lexemes_and_duplicate_keys() {
        let s = r#"{"z":1e+03, "a":"\u0061","z":-0,"empty":[]}"#;
        let compact = format_lexemes(s, None, false).unwrap();
        assert_eq!(compact, r#"{"z":1e+03,"a":"\u0061","z":-0,"empty":[]}"#);
        let pretty = format_lexemes(s, Some("\t"), false).unwrap();
        assert!(pretty.contains("\n\t\"z\": 1e+03,"));
        assert_eq!(format_lexemes(&pretty, None, false).unwrap(), compact);
        assert!(format_lexemes(s, None, true).unwrap().contains(": "));
        assert!(format_lexemes("{", None, false).is_err());
        let error = syntax_location("{\n  \"β\": ]}").unwrap().unwrap();
        assert_eq!(error.1, 2);
        assert_eq!(&"{\n  \"β\": ]}"[error.3..error.3 + 1], "]");
    }
    #[test]
    fn ini_and_regex() {
        assert_eq!(ini("[x]\na=1").unwrap()["x"]["a"], "1");
        let ini_src = "[s]\nkey: one\n  two\n; comment\nkey2=three\n";
        assert_eq!(ini(ini_src).unwrap()["s"]["key"], "one\ntwo");
        let tree = ini_tree(ini_src).unwrap();
        let n = tree.iter().find(|n| n.path == "/s/key").unwrap();
        assert_eq!(&ini_src[n.range.clone()], "key: one\n  two");
        assert!(ini("[s]\n[s]\n").is_err());
        assert!(ini("a=1\na=2").is_err());
        let v = regex_matches("hé 42", r"(\d+)").unwrap();
        assert_eq!(v[0]["start"], 4);
        assert_eq!(v[0]["groups"][0], "42");
        assert!(regex_matches("a", "[").is_err());
    }
    #[test]
    fn files_are_explicit_bounded() {
        let p = tempfile::NamedTempFile::new().unwrap();
        let physical = p.path().canonicalize().unwrap();
        std::fs::write(&physical, "{\"a\":1}").unwrap();
        assert_eq!(read_json_file(&physical).unwrap()["a"], 1);
        assert!(read_json_file(Path::new("relative.json")).is_err());
        std::fs::write(&physical, vec![b' '; MAX_INPUT + 1]).unwrap();
        assert!(read_json_file(&physical).is_err());
    }
}

/// A bounded in-app diagnostic, using independent known fixtures rather than the active file.
pub fn self_test_report() -> Result<Vec<String>> {
    let mut passed = vec![];
    let source = r#"{"a/~":[true,{"β":42}]}"#;
    let tree = tree(source)?;
    let leaf = tree
        .iter()
        .find(|n| n.path == "/a~1~0/1/β")
        .ok_or("Self-test: expected pointer not found")?;
    if &source[leaf.range.clone()] != "42" || path_at(&tree, leaf.range.start) != Some("/a~1~0/1/β")
    {
        return Err("Self-test: tree source locations".into());
    }
    passed.push("PASS: UTF-8 source locations and JSON Pointer escaping".into());
    if parse("{").is_ok() || parse("[1,]").is_ok() {
        return Err("Self-test: strict JSON syntax".into());
    }
    passed.push("PASS: strict syntax errors rejected".into());
    let source = "a [1] b {\"x\":2}";
    let ranges = fragments(source)?;
    if ranges.len() != 2
        || &source[ranges[0].clone()] != "[1]"
        || &source[ranges[1].clone()] != "{\"x\":2}"
    {
        return Err("Self-test: non-overlapping fragments".into());
    }
    passed.push("PASS: exact non-overlapping fragments".into());
    let mut sorted = json!([10, 2, 1]);
    sort_arrays(&mut sorted, false, false, "")?;
    if sorted != json!([1, 2, 10]) {
        return Err("Self-test: numeric array sorting".into());
    }
    passed.push("PASS: numeric array sorting".into());
    let source = "a\r\nβ\t";
    if unquote(&quote(source)?)? != source {
        return Err("Self-test: escape/unescape round trip".into());
    }
    passed.push("PASS: string escape/unescape round trip".into());
    if parse(&lines_to_json(&json_to_lines("[1,{\"x\":2}]")?)?)? != json!([1,{"x":2}]) {
        return Err("Self-test: JSON Lines round trip".into());
    }
    passed.push("PASS: JSON Lines round trip".into());
    if ini("[test]\nx=1")?["test"]["x"] != "1"
        || regex_matches("a 42", r"(\d+)")?[0]["groups"][0] != "42"
    {
        return Err("Self-test: INI and regex".into());
    }
    passed.push("PASS: INI parsing and regular-expression capture".into());
    if !yaml(&json!({"a":[true]}))?.contains("  - true") {
        return Err("Self-test: YAML export".into());
    }
    passed.push("PASS: YAML block output".into());
    Ok(passed)
}

// Read-only source-selector implementation lives separately from formatting and
// document mutation logic. It never executes a script or constructs values.
mod computed;
mod expr;
mod json5;
mod query;
pub use computed::query_result_json;
pub use expr::expression_result_json;
pub use json5::{
    json5_query_nodes, json5_query_view, json5_syntax_location, json5_tree, parse_json5,
};
pub use query::query_nodes;

/// Convenience for already materialized values; use csv_source for editor source.
pub fn csv(value: &Value, delimiter: char) -> Result<String> {
    csv_source(&value.to_string(), delimiter)
}

#[cfg(test)]
mod query_export_tests {
    use super::*;
    #[test]
    fn selected_schema_file_refuses_silent_semantic_changes() {
        let tmp = tempfile::tempdir().unwrap();
        let p = tmp.path().canonicalize().unwrap().join("example.json");
        std::fs::write(&p, r#"{"minimum":90071992547409930000000000001}"#).unwrap();
        assert!(read_json_file(&p).unwrap_err().contains("precision"));
        std::fs::write(&p, r#"{"type":"object","\u0074ype":"string"}"#).unwrap();
        assert!(read_json_file(&p).unwrap_err().contains("Duplicate"));
        std::fs::write(&p, r#"{"type":"integer"}"#).unwrap();
        assert_eq!(read_json_file(&p).unwrap(), json!({"type":"integer"}));
    }
    #[test]
    fn semantic_schema_inputs_refuse_duplicate_keys_and_rounded_numbers() {
        assert!(semantic_value(r#"{"n":1,"\u006e":2}"#)
            .unwrap_err()
            .contains("Duplicate"));
        assert!(semantic_value(r#"{"x":[12345678901234567890123456789]}"#)
            .unwrap_err()
            .contains("precision"));
        assert!(semantic_value("1e-1025").unwrap_err().contains("precision"));
        assert!(semantic_value(r#"{"0/ε~x":[5.00e1,9007199254740993,0.1]}"#).is_ok());
    }
    #[test]
    fn repeated_long_parent_paths_are_bounded_in_aggregate() {
        let input = format!(
            r#"{{"{}":[{}]}}"#,
            "x".repeat(6000),
            vec!["0"; 1800].join(",")
        );
        assert!(input.len() < 12_000);
        assert!(tree(&input).unwrap_err().contains("path/label budget"));
        assert_eq!(tree(r#"{"a":[1,2]}"#).unwrap().len(), 4);
    }
    #[test]
    fn bounded_query_selects_source_nodes() {
        let s = r#"[{"name":"Ab","n":7},{"name":"Cd","n":2},{"name":"Ef","n":1}]"#;
        let t = tree(s).unwrap();
        let indices = query_nodes(s, &t, "@[@.n < 3].name").unwrap();
        assert_eq!(
            indices
                .iter()
                .map(|&i| &s[t[i].range.clone()])
                .collect::<Vec<_>>(),
            vec![r#""Cd""#, r#""Ef""#]
        );
        assert_eq!(query_nodes(s, &t, "@[:].n").unwrap().len(), 3);
        assert_eq!(query_nodes(s, &t, "@[1]").unwrap().len(), 1);
        assert!(query_nodes(s, &t, "@.n();exec").is_err());
        let s = r#"{"a b":3}"#;
        let t = tree(s).unwrap();
        assert_eq!(query_nodes(s, &t, "@.`a b`").unwrap().len(), 1);
    }
    #[test]
    fn csv_escaping_and_order() {
        let v = json!([{"z":"a,\"b\"","a":"x\ny"},{"z":"c"}]);
        assert_eq!(
            csv(&v, ',').unwrap(),
            "a,z\r\n\"x\ny\",\"a,\"\"b\"\"\"\r\n,c\r\n"
        );
        assert_eq!(
            csv(&json!([[1, 2], [3]]), ';').unwrap(),
            "1;2\r\n1;2\r\n3;\r\n"
        );
        assert!(csv(&json!([1,{"x":2}]), ',').is_err());
    }
}

/// Replace JSON comments and trailing commas with spaces (except line breaks).
/// Byte-length and all original value offsets are retained for editor navigation.
/// This is a bounded JSONC subset, not JSON5, and is never used to rewrite a document.
pub fn jsonc_view(source: &str) -> Result<String> {
    limit(source)?;
    let mut bytes = source.as_bytes().to_vec();
    let mut i = 0usize;
    fn blank(bytes: &mut [u8], range: Range<usize>) {
        for b in &mut bytes[range] {
            if !matches!(b, b'\n' | b'\r') {
                *b = b' ';
            }
        }
    }
    // First pass: comment recognition outside JSON string literals.
    while i < bytes.len() {
        if bytes[i] == b'"' {
            i += 1;
            while i < bytes.len() {
                if bytes[i] == b'\\' {
                    i = (i + 2).min(bytes.len());
                } else if bytes[i] == b'"' {
                    i += 1;
                    break;
                } else {
                    i += 1
                }
            }
        } else if bytes.get(i..i + 2) == Some(b"//") {
            let start = i;
            i += 2;
            while i < bytes.len() && !matches!(bytes[i], b'\n' | b'\r') {
                i += 1
            }
            blank(&mut bytes, start..i);
        } else if bytes.get(i..i + 2) == Some(b"/*") {
            let start = i;
            i += 2;
            while i + 1 < bytes.len() && bytes.get(i..i + 2) != Some(b"*/") {
                i += 1
            }
            if bytes.get(i..i + 2) != Some(b"*/") {
                return Err(format!("Unterminated block comment at byte {start}"));
            }
            i += 2;
            blank(&mut bytes, start..i);
        } else {
            i += 1
        }
    }
    // Second pass: trailing commas outside strings.
    i = 0;
    let mut previous = None;
    while i < bytes.len() {
        if bytes[i] == b'"' {
            i += 1;
            while i < bytes.len() {
                if bytes[i] == b'\\' {
                    i = (i + 2).min(bytes.len())
                } else if bytes[i] == b'"' {
                    i += 1;
                    break;
                } else {
                    i += 1
                }
            }
            previous = Some(b'"');
        } else {
            if bytes[i] == b',' {
                let next = bytes[i + 1..]
                    .iter()
                    .copied()
                    .find(|b| !b.is_ascii_whitespace());
                // Do not turn [,] or {,} into valid documents.
                if matches!(next, Some(b']' | b'}'))
                    && !matches!(previous, None | Some(b'[' | b'{' | b',' | b':'))
                {
                    bytes[i] = b' ';
                }
                previous = Some(b',');
            } else if !bytes[i].is_ascii_whitespace() {
                previous = Some(bytes[i]);
            }
            i += 1;
        }
    }
    String::from_utf8(bytes).map_err(|e| e.to_string())
}
#[cfg(test)]
mod jsonc_tests {
    use super::*;
    #[test]
    fn preserves_comment_offsets_and_literal_slashes() {
        let s = "{/* β */ \"x\":[1,//tail\n2,],\"u\":\"http://example\",}";
        let clean = jsonc_view(s).unwrap();
        assert_eq!(clean.len(), s.len());
        let v = parse(&clean).unwrap();
        assert_eq!(v["x"], json!([1, 2]));
        assert_eq!(v["u"], "http://example");
        let t = tree(&clean).unwrap();
        let n = t.iter().find(|n| n.path == "/x/1").unwrap();
        assert_eq!(&s[n.range.clone()], "2");
        assert!(parse(&jsonc_view("[,]").unwrap()).is_err());
        assert!(parse(&jsonc_view("[1,,]").unwrap()).is_err());
        assert!(jsonc_view("/* unterminated").is_err());
        assert!(parse(&jsonc_view("{x:1}").unwrap()).is_err());
        let ambiguous = r#"{
  /* " [ } β
     // still block */
  "quote": "\"// not a comment",
  "literal": "/*not block*/",
  // " pretend unclosed quote
  "next": 42,
}"#;
        let clean = jsonc_view(ambiguous).unwrap();
        assert_eq!(clean.len(), ambiguous.len());
        assert_eq!(
            clean
                .match_indices('\n')
                .map(|(i, _)| i)
                .collect::<Vec<_>>(),
            ambiguous
                .match_indices('\n')
                .map(|(i, _)| i)
                .collect::<Vec<_>>()
        );
        let value = parse(&clean).unwrap();
        assert_eq!(value["quote"], "\"// not a comment");
        assert_eq!(value["literal"], "/*not block*/");
        let nodes = tree(&clean).unwrap();
        let n = nodes.iter().find(|n| n.path == "/next").unwrap();
        assert_eq!(&ambiguous[n.range.clone()], "42");
        assert!(parse(&jsonc_view(r#"["unclosed // comment]"#).unwrap()).is_err());
        assert!(parse(&jsonc_view("[/*foo*/,]").unwrap()).is_err());
    }
}

/// Validate a single editor node replacement without interpreting/re-serializing
/// its value. Existing JSONC comments/trailing commas inside a selected node
/// must not be silently removed. Strict JSON strings containing comment-like
/// text are of course valid. The returned draft preserves lexical spellings,
/// strips only exterior JSON whitespace and normalizes actual line breaks to
/// the document's chosen EOL; escaped string sequences remain untouched.
pub fn node_replacement(old: &str, draft: &str, eol: &str) -> Result<String> {
    limit(old)?;
    limit(draft)?;
    if old.starts_with('\u{feff}') || validate_strict(old).is_err() {
        return Err("Selected node contains comments, a trailing comma, or non-strict JSON; edit it in the text editor to preserve the original text".into());
    }
    let value = draft.trim_matches([' ', '\t', '\r', '\n']);
    if value.starts_with('\u{feff}') || validate_strict(value).is_err() {
        return Err("Replacement must be one valid strict JSON value".into());
    }
    if !matches!(eol, "\n" | "\r\n" | "\r") {
        return Err("Invalid document line ending".into());
    }
    // A visually unchanged draft must not rewrite mixed line endings.
    let canonical = |s: &str| s.replace("\r\n", "\n").replace('\r', "\n");
    if canonical(old) == canonical(value) {
        return Ok(old.to_owned());
    }
    let value = canonical(value).replace('\n', eol);
    limit(&value)?;
    Ok(value)
}
#[cfg(test)]
mod node_edit_tests {
    use super::*;
    #[test]
    fn strict_node_edit_retains_lexical_precision_and_refuses_comment_loss() {
        let old = r#"{"a":1,"a":"/*literal*/"}"#;
        let draft = r#"{"a":1e+003,"a":"\u0061","x":-0}"#;
        assert_eq!(node_replacement(old, draft, "\n").unwrap(), draft);
        assert_eq!(
            node_replacement("0", "\n [1,\n2] \n", "\r\n").unwrap(),
            "[1,\r\n2]"
        );
        assert_eq!(
            node_replacement("[1,\r\n2,\n3]", "[1,\n2,\n3]", "\r").unwrap(),
            "[1,\r\n2,\n3]"
        );
        assert!(node_replacement("[1,/*comment*/2]", "[0]", "\n").is_err());
        assert!(node_replacement("[1,]", "[0]", "\n").is_err());
        assert!(node_replacement("1", "true false", "\n").is_err());
        assert!(node_replacement("1", "\u{feff}0", "\n").is_err());
        assert!(node_replacement("1", "", "\n").is_err());
    }
}

#[cfg(test)]
mod lexical_line_tests {
    use super::*;
    #[test]
    fn json_lines_preserve_duplicate_keys_number_and_escape_lexemes_and_logical_line_errors() {
        let items = r#"{"a":904719925474099312345,"a":"\u0061","b":1e+03}"#;
        let raw = format!("\u{feff}[ \n {items} , -0, [1, 2] ]");
        let lines = json_to_lines(&raw).unwrap();
        assert_eq!(lines, format!("{items}\n-0\n[1,2]"));
        let back = lines_to_json(&format!("\u{feff}{}\r", lines.replace('\n', "\r"))).unwrap();
        assert_eq!(
            format_lexemes(&back, None, false).unwrap(),
            format!("[{items},-0,[1,2]]")
        );
        assert!(lines_to_json("0\r\n \t\r\n{bad}")
            .unwrap_err()
            .contains("Line 3"));
        assert!(lines_to_json("0\r\u{feff}1")
            .unwrap_err()
            .contains("Line 2"));
        assert!(json_to_lines("{}").is_err());
        assert_eq!(lines_to_json(" \r\n\t").unwrap(), "[]");
    }
}

#[cfg(test)]
mod strict_lexical_boundary_tests {
    use super::*;
    #[test]
    fn huge_numbers_format_tree_node_edit_and_jsonl_remain_source_tokens() {
        let source = "\u{feff}{\r\n \"β\":1.00E+99999,\"β\":-0,\"s\":\"\\uD83D\\uDE00\"}";
        validate_strict(source).unwrap();
        assert!(syntax_location(source).unwrap().is_none());
        let compact = format_lexemes(source, None, false).unwrap();
        assert_eq!(compact, r#"{"β":1.00E+99999,"β":-0,"s":"\uD83D\uDE00"}"#);
        let pretty = format_lexemes(source, Some("  "), false).unwrap();
        assert!(pretty.contains("1.00E+99999"));
        let nodes = tree(source).unwrap();
        let huge = nodes.iter().find(|n| n.path == "/β").unwrap();
        assert_eq!(&source[huge.range.clone()], "1.00E+99999");
        assert_eq!(nodes.iter().filter(|n| n.path == "/β").count(), 2);
        assert_eq!(
            node_replacement("1e999", "2.300E-99999", "\r\n").unwrap(),
            "2.300E-99999"
        );
        assert!(node_replacement("1e999", "1e+", "\n").is_err());
        assert!(node_replacement("1e999", "01", "\n").is_err());
        let lines =
            json_to_lines("[1e999,{\"n\":-1.00e+99999},9007199254740993123456789]").unwrap();
        assert_eq!(
            lines,
            "1e999\n{\"n\":-1.00e+99999}\n9007199254740993123456789"
        );
        assert_eq!(
            format_lexemes(&lines_to_json(&lines).unwrap(), None, false).unwrap(),
            "[1e999,{\"n\":-1.00e+99999},9007199254740993123456789]"
        );
        let embedded = "prefix [1e999] middle -2.0E+999 end";
        assert_eq!(
            fragments(embedded)
                .unwrap()
                .iter()
                .map(|r| &embedded[r.clone()])
                .collect::<Vec<_>>(),
            vec!["[1e999]", "-2.0E+999"]
        );
        assert_eq!(
            format_lexemes(
                &sort_array_source("[1e999, 2, 1e-999]", false, false, "").unwrap(),
                None,
                false
            )
            .unwrap(),
            "[1e-999,2,1e999]"
        );
        assert!(semantic_value("1e999").is_err());
    }
    #[test]
    fn strict_diagnostics_original_bom_crlf_utf8_and_resource_limits() {
        let malformed = "\u{feff}{\r\n  \"β\": 1e+,\r\n}";
        let (_, line, column, offset) = syntax_location(malformed).unwrap().unwrap();
        assert_eq!(line, 2);
        assert_eq!(offset, malformed.find(',').unwrap());
        assert_eq!(
            column,
            malformed[malformed.find('\n').unwrap() + 1..offset].len() + 1
        );
        assert!(malformed.is_char_boundary(offset));
        let bare = "{\r \"β\": ]}";
        let (_, line, _, offset) = syntax_location(bare).unwrap().unwrap();
        assert_eq!(line, 2);
        assert_eq!(offset, bare.find(']').unwrap());
        for invalid in [
            "1e+",
            "-01",
            "01",
            "1.",
            "1e-",
            "[1,]",
            "{\"x\":1,}",
            "[NaN]",
            "\u{feff}\u{feff}1",
            r#""\uD800""#,
            r#""\x01""#,
            "[1\u{000b}]",
        ] {
            assert!(validate_strict(invalid).is_err(), "{invalid:?}");
            assert!(tree(invalid).is_err());
            assert!(format_lexemes(invalid, None, false).is_err());
            let (_, _, _, off) = syntax_location(invalid).unwrap().unwrap();
            assert!(invalid.is_char_boundary(off));
        }
        assert!(validate_strict(r#""\uD83D\uDE00\u0061""#).is_ok());
        let exactly = format!("{}1{}", "[".repeat(128), "]".repeat(128));
        assert!(validate_strict(&exactly).is_ok());
        assert!(tree(&exactly).is_ok());
        let deep = format!("[{exactly}]");
        assert!(validate_strict(&deep).is_err());
        let many = format!("[{}0]", "0,".repeat(MAX_NODES));
        assert!(validate_strict(&many).is_err());
        assert!(validate_strict(&" ".repeat(MAX_INPUT + 1)).is_err());
        let jsonc = "{/*keep*/\"n\":1e999,}";
        assert!(validate_strict(jsonc).is_err());
        let view = jsonc_view(jsonc).unwrap();
        assert!(validate_strict(&view).is_ok());
        let n = tree(&view).unwrap();
        assert_eq!(
            &jsonc[n.iter().find(|n| n.path == "/n").unwrap().range.clone()],
            "1e999"
        );
        assert!(validate_strict("{n:Infinity}").is_err());
        assert!(json5_tree("{n:Infinity}").is_ok());
    }
}
