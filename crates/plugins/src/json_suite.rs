// SPDX-License-Identifier: MIT
//! Original bounded JSON editor tools; never resolve external schema references.
use serde_json::{json, Value};
use std::{io::Read, ops::Range, path::Path};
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
    parse(s)?;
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
/// Return strict JSON parser error with a UTF-8 byte position relative to input.
pub fn syntax_location(s: &str) -> Result<Option<(String, usize, usize, usize)>> {
    limit(s)?;
    let bom = if s.starts_with('\u{feff}') { 3 } else { 0 };
    let body = &s[bom..];
    match serde_json::from_str::<Value>(body) {
        Ok(_) => Ok(None),
        Err(e) => {
            let line = e.line().max(1);
            let column = e.column().max(1);
            let mut start = 0usize;
            for _ in 1..line {
                if let Some(n) = body[start..].find('\n') {
                    start += n + 1
                } else {
                    break;
                }
            }
            let mut offset = (start + column.saturating_sub(1)).min(body.len());
            while !body.is_char_boundary(offset) {
                offset -= 1
            }
            Ok(Some((e.to_string(), line, column, bom + offset)))
        }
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
}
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
                    return serde_json::from_str(&self.s[start..self.at]).map_err(|e| e.to_string())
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
        self.nodes[index].range.end = self.at;
        Ok(())
    }
}
pub fn tree(s: &str) -> Result<Vec<Node>> {
    parse(s)?;
    let mut p = Scanner {
        s,
        at: if s.starts_with('\u{feff}') { 3 } else { 0 },
        nodes: vec![],
    };
    p.value(String::new(), "$".into(), 0, None)?;
    Ok(p.nodes)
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
                && s[..at]
                    .chars()
                    .next_back()
                    .is_some_and(|p| p.is_alphanumeric() || p == '_'))
        {
            at += c.len_utf8();
            continue;
        }
        attempts += 1;
        if attempts > 16_384 {
            return Err("Fragment search work limit exceeded".into());
        }
        let mut stream = serde_json::Deserializer::from_str(&s[at..]).into_iter::<Value>();
        if let Some(Ok(_)) = stream.next() {
            let end = at + stream.byte_offset();
            budget = budget
                .checked_sub(end - at)
                .ok_or("Fragment search work limit exceeded")?;
            let end_ok = s[end..]
                .chars()
                .next()
                .is_none_or(|x| !x.is_alphanumeric() && x != '_');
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
pub fn json_to_lines(s: &str) -> Result<String> {
    let a = parse(s)?
        .as_array()
        .cloned()
        .ok_or("JSON Lines export requires a root array")?;
    let output = a
        .iter()
        .map(Value::to_string)
        .collect::<Vec<_>>()
        .join("\n");
    limit(&output)?;
    Ok(output)
}
pub fn lines_to_json(s: &str) -> Result<String> {
    limit(s)?;
    let mut a = vec![];
    for (i, l) in s.lines().enumerate() {
        if l.trim().is_empty() {
            continue;
        }
        a.push(parse(l).map_err(|e| format!("Line {}: {e}", i + 1))?);
    }
    pretty(&Value::Array(a))
}
/// JSON flow syntax is valid YAML 1.2; emit conventional block style with quoted keys/strings.
pub fn yaml(v: &Value) -> Result<String> {
    fn emit(v: &Value, d: usize, out: &mut String) -> Result<()> {
        match v {
            Value::Object(o) if !o.is_empty() => {
                for (k, x) in o {
                    out.push_str(&" ".repeat(d));
                    out.push_str(&json!(k).to_string());
                    out.push(':');
                    if matches!(x, Value::Array(a) if !a.is_empty())
                        || matches!(x, Value::Object(a) if !a.is_empty())
                    {
                        out.push('\n');
                        emit(x, d + 2, out)?;
                    } else {
                        out.push(' ');
                        out.push_str(&x.to_string());
                        out.push('\n')
                    }
                    limit(out)?;
                }
            }
            Value::Array(a) if !a.is_empty() => {
                for x in a {
                    out.push_str(&" ".repeat(d));
                    out.push('-');
                    if matches!(x, Value::Array(a) if !a.is_empty())
                        || matches!(x, Value::Object(a) if !a.is_empty())
                    {
                        out.push('\n');
                        emit(x, d + 2, out)?;
                    } else {
                        out.push(' ');
                        out.push_str(&x.to_string());
                        out.push('\n')
                    }
                    limit(out)?;
                }
            }
            _ => {
                out.push_str(&" ".repeat(d));
                out.push_str(&v.to_string());
                out.push('\n')
            }
        };
        Ok(())
    }
    let mut s = String::new();
    emit(v, 0, &mut s)?;
    limit(&s)?;
    Ok(s)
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
    if !p.is_absolute()
        || (p.to_string_lossy().starts_with("\\\\") || p.to_string_lossy().starts_with("//"))
    {
        return Err("An absolute local path is required".into());
    }
    let metadata = std::fs::metadata(p).map_err(|e| e.to_string())?;
    if !metadata.is_file() || metadata.len() > MAX_INPUT as u64 {
        return Err("A regular JSON file of at most 1 MiB is required".into());
    }
    let mut s = String::new();
    std::fs::File::open(p)
        .map_err(|e| e.to_string())?
        .take((MAX_INPUT + 1) as u64)
        .read_to_string(&mut s)
        .map_err(|e| e.to_string())?;
    parse(&s)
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
        std::fs::write(p.path(), "{\"a\":1}").unwrap();
        assert_eq!(read_json_file(p.path()).unwrap()["a"], 1);
        assert!(read_json_file(Path::new("relative.json")).is_err());
        std::fs::write(p.path(), vec![b' '; MAX_INPUT + 1]).unwrap();
        assert!(read_json_file(p.path()).is_err());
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
