// SPDX-License-Identifier: MIT
//! Bounded independent JSON5 reader, based on the published JSON5 1.0 grammar.
//! The syntax tree always refers to the original UTF-8 byte ranges. A separate,
//! optional finite strict view is generated for read-only source-index queries.
//! No read operation changes the user's text or silently substitutes non-finite values.
use super::{Node, Result, MAX_INPUT, MAX_NODES};
use regex::Regex;
use std::sync::LazyLock;

const MAX_DEPTH: usize = 128;
const MAX_PATH: usize = 8192;
const MAX_TREE_TEXT: usize = 8 * 1024 * 1024;
const MAX_HEX_VIEW_WORK: usize = 2_000_000;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Json5Error {
    pub offset: usize,
    pub message: String,
}
impl std::fmt::Display for Json5Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{} at byte {}", self.message, self.offset)
    }
}
type PResult<T> = std::result::Result<T, Json5Error>;

#[derive(Debug)]
pub struct Json5Document {
    pub nodes: Vec<Node>,
    /// Compact strict view available only if every value can be represented
    /// without silently replacing non-finite numbers or exceeding bounds.
    strict: Result<String>,
}
impl Json5Document {
    pub fn strict_query_view(&self) -> Result<&str> {
        self.strict.as_deref().map_err(Clone::clone)
    }
}

static IDENT_START: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^[\p{L}\p{Nl}$_]$").expect("fixed identifier category regex"));
static IDENT_CONT: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^[\p{L}\p{Nl}\p{Mn}\p{Mc}\p{Nd}\p{Pc}$_\u{200C}\u{200D}]$")
        .expect("fixed identifier category regex")
});
fn id_char(c: char, start: bool) -> bool {
    if c.is_ascii() {
        return if start {
            c.is_ascii_alphabetic() || matches!(c, '_' | '$')
        } else {
            c.is_ascii_alphanumeric() || matches!(c, '_' | '$')
        };
    }
    let mut buf = [0; 4];
    if start {
        IDENT_START.is_match(c.encode_utf8(&mut buf))
    } else {
        IDENT_CONT.is_match(c.encode_utf8(&mut buf))
    }
}
fn line_terminator(c: char) -> bool {
    matches!(c, '\n' | '\r' | '\u{2028}' | '\u{2029}')
}
fn whitespace(c: char) -> bool {
    matches!(
        c,
        '\t' | '\u{000B}' | '\u{000C}' | ' ' | '\u{00A0}' | '\u{1680}' | '\u{2000}'
            ..='\u{200A}' | '\u{202F}' | '\u{205F}' | '\u{3000}' | '\u{FEFF}'
    ) || line_terminator(c)
}
struct Parser<'a> {
    source: &'a str,
    at: usize,
    nodes: Vec<Node>,
    strict: Option<String>,
    strict_error: Option<String>,
    hex_work: usize,
    tree_text: usize,
}
impl<'a> Parser<'a> {
    fn fail<T>(&self, msg: impl Into<String>) -> PResult<T> {
        Err(Json5Error {
            offset: self.at,
            message: msg.into(),
        })
    }
    fn charge_tree(&mut self, bytes: usize) -> PResult<()> {
        self.tree_text = self
            .tree_text
            .checked_add(bytes)
            .ok_or_else(|| Json5Error {
                offset: self.at,
                message: "JSON5 tree text limit exceeded".into(),
            })?;
        if self.tree_text > MAX_TREE_TEXT {
            return self.fail("JSON5 expanded tree path/label text exceeds 8 MiB");
        }
        Ok(())
    }
    fn peek(&self) -> Option<char> {
        self.source[self.at..].chars().next()
    }
    fn take(&mut self) -> Option<char> {
        let c = self.peek()?;
        self.at += c.len_utf8();
        Some(c)
    }
    fn starts(&self, s: &str) -> bool {
        self.source[self.at..].starts_with(s)
    }
    fn consume(&mut self, c: char) -> bool {
        if self.peek() == Some(c) {
            self.take();
            true
        } else {
            false
        }
    }
    fn expect(&mut self, c: char) -> PResult<()> {
        if self.consume(c) {
            Ok(())
        } else {
            self.fail(format!("Expected '{c}'"))
        }
    }
    fn stop_strict(&mut self, reason: impl Into<String>) {
        if self.strict.take().is_some() {
            self.strict_error = Some(reason.into());
        }
    }
    fn emit(&mut self, text: &str) {
        if let Some(out) = self.strict.as_mut() {
            if out.len().saturating_add(text.len()) > MAX_INPUT {
                self.stop_strict("JSON5 strict view exceeds 1 MiB");
            } else {
                out.push_str(text)
            }
        }
    }
    fn ws(&mut self) -> PResult<()> {
        loop {
            while self.peek().is_some_and(whitespace) {
                self.take();
            }
            if self.starts("//") {
                self.at += 2;
                while self.peek().is_some_and(|c| !line_terminator(c)) {
                    self.take();
                }
            } else if self.starts("/*") {
                let start = self.at;
                self.at += 2;
                if let Some(n) = self.source[self.at..].find("*/") {
                    self.at += n + 2;
                } else {
                    return Err(Json5Error {
                        offset: start,
                        message: "Unterminated block comment".into(),
                    });
                }
            } else {
                break;
            }
        }
        Ok(())
    }
    fn hex(&mut self, count: usize) -> PResult<u16> {
        let mut value = 0u16;
        for _ in 0..count {
            let Some(c) = self.peek() else {
                return self.fail("Incomplete hexadecimal escape");
            };
            let Some(n) = c.to_digit(16) else {
                return self.fail("Invalid hexadecimal escape");
            };
            self.take();
            value = value * 16 + n as u16;
        }
        Ok(value)
    }
    fn unicode_escape(&mut self) -> PResult<char> {
        let first = self.hex(4)?;
        if (0xD800..=0xDBFF).contains(&first) {
            if !self.starts("\\u") {
                return self.fail("Lone high surrogate is unsupported in a UTF-8 editor");
            }
            self.at += 2;
            let second = self.hex(4)?;
            if !(0xDC00..=0xDFFF).contains(&second) {
                return self.fail("Expected low surrogate after high surrogate");
            }
            let cp = 0x10000 + (((first as u32) - 0xD800) << 10) + (second as u32 - 0xDC00);
            return char::from_u32(cp).ok_or_else(|| Json5Error {
                offset: self.at,
                message: "Invalid Unicode scalar".into(),
            });
        }
        char::from_u32(first as u32).ok_or_else(|| Json5Error {
            offset: self.at,
            message: "Lone low surrogate is unsupported in a UTF-8 editor".into(),
        })
    }
    fn string(&mut self) -> PResult<String> {
        let quote = self.take().ok_or_else(|| Json5Error {
            offset: self.at,
            message: "Expected string".into(),
        })?;
        let mut out = String::new();
        loop {
            let at = self.at;
            let c = self.take().ok_or_else(|| Json5Error {
                offset: self.at,
                message: "Unterminated string".into(),
            })?;
            if c == quote {
                return Ok(out);
            }
            if matches!(c, '\r' | '\n') {
                return Err(Json5Error {
                    offset: at,
                    message: "Unescaped line break inside string".into(),
                });
            }
            if c == '\0' {
                return Err(Json5Error {
                    offset: at,
                    message: "Raw NUL is unsupported; use an escaped NUL".into(),
                });
            }
            if c != '\\' {
                out.push(c);
                continue;
            }
            let at = self.at;
            let e = self.take().ok_or_else(|| Json5Error {
                offset: at,
                message: "Unterminated string escape".into(),
            })?;
            match e {
                '\'' | '"' | '\\' | '/' => out.push(e),
                'b' => out.push('\u{0008}'),
                'f' => out.push('\u{000C}'),
                'n' => out.push('\n'),
                'r' => out.push('\r'),
                't' => out.push('\t'),
                'v' => out.push('\u{000B}'),
                '0' if !self.peek().is_some_and(|c| c.is_ascii_digit()) => out.push('\0'),
                '0'..='9' => {
                    return Err(Json5Error {
                        offset: at,
                        message: "Octal or decimal string escapes are not JSON5".into(),
                    })
                }
                'x' => out.push(char::from_u32(self.hex(2)? as u32).unwrap()),
                'u' => out.push(self.unicode_escape()?),
                '\r' => {
                    self.consume('\n');
                }
                '\n' | '\u{2028}' | '\u{2029}' => {}
                // JSON5 NonEscapeCharacter: remove the backslash.
                _ => out.push(e),
            }
        }
    }
    fn identifier(&mut self) -> PResult<String> {
        let mut out = String::new();
        loop {
            let start = out.is_empty();
            let at = self.at;
            let c = if self.starts("\\u") {
                self.at += 2;
                let c = self.unicode_escape()?;
                if !id_char(c, start) {
                    return Err(Json5Error {
                        offset: at,
                        message: "Escaped character is not legal in an identifier".into(),
                    });
                }
                c
            } else if let Some(c) = self.peek().filter(|&c| id_char(c, start)) {
                self.take();
                c
            } else {
                break;
            };
            out.push(c);
            if out.len() > MAX_PATH {
                return self.fail("Identifier length limit exceeded");
            }
        }
        if out.is_empty() {
            return self.fail("Expected quoted or identifier object key");
        }
        Ok(out)
    }
    fn decimal_digits(&mut self) -> usize {
        let start = self.at;
        while self.peek().is_some_and(|c| c.is_ascii_digit()) {
            self.take();
        }
        self.at - start
    }
    /// Convert finite hex to exact decimal with a bounded digit-work counter.
    /// Large values remain visible as hex but cannot be used in strict queries
    /// if conversion exceeds the bound or the existing strict parser range.
    fn exact_hex(&mut self, digits: &str, negative: bool) -> Option<String> {
        let mut out = vec![0u8];
        for c in digits.bytes() {
            let carry = (c as char).to_digit(16)?;
            self.hex_work = self.hex_work.checked_add(out.len())?;
            if self.hex_work > MAX_HEX_VIEW_WORK {
                return None;
            }
            let mut carry = carry;
            for digit in &mut out {
                let n = u32::from(*digit) * 16 + carry;
                *digit = (n % 10) as u8;
                carry = n / 10;
            }
            while carry > 0 {
                out.push((carry % 10) as u8);
                carry /= 10;
            }
            // Strict serde_json's finite numeric range cannot represent arbitrary
            // huge decimal integers; stop constructing an oversized strict view.
            if out.len() > 310 {
                return None;
            }
        }
        let mut text = String::new();
        if negative {
            text.push('-')
        }
        text.extend(out.into_iter().rev().map(|d| char::from(b'0' + d)));
        Some(text)
    }
    fn number(&mut self) -> PResult<bool> {
        let start = self.at;
        let negative = self.consume('-');
        if !negative {
            self.consume('+');
        }
        let unsigned = self.at;
        for word in ["Infinity", "NaN"] {
            if self.starts(word) {
                self.at += word.len();
                self.stop_strict("JSON5 non-finite number has no strict JSON representation; no value was substituted");
                return Ok(true);
            }
        }
        if self.starts("0x") || self.starts("0X") {
            self.at += 2;
            let hstart = self.at;
            while self.peek().is_some_and(|c| c.is_ascii_hexdigit()) {
                self.take();
            }
            if self.at == hstart {
                return self.fail("Hexadecimal number requires digits");
            }
            if self.strict.is_some() {
                let source = self.source;
                let digits = &source[hstart..self.at];
                if let Some(exact) = self.exact_hex(digits, negative) {
                    self.emit(&exact)
                } else {
                    self.stop_strict("JSON5 hex number exceeds bounded exact strict-view range")
                }
            }
            return Ok(false);
        }
        let mut lead_dot = false;
        let mut tail_dot = false;
        if self.consume('.') {
            lead_dot = true;
            if self.decimal_digits() == 0 {
                return self.fail("Decimal point requires at least one digit");
            }
        } else {
            if self.consume('0') {
                if self.peek().is_some_and(|c| c.is_ascii_digit()) {
                    return self.fail("Leading decimal zero is not JSON5");
                }
            } else if self.decimal_digits() == 0 {
                return self.fail("Expected JSON5 number or literal");
            }
            if self.consume('.') && self.decimal_digits() == 0 {
                tail_dot = true;
            }
        }
        let mantissa_end = self.at;
        if matches!(self.peek(), Some('e' | 'E')) {
            self.take();
            if matches!(self.peek(), Some('+' | '-')) {
                self.take();
            }
            if self.decimal_digits() == 0 {
                return self.fail("Exponent requires digits");
            }
        }
        if self.strict.is_some() {
            let mut normalized = String::new();
            if self.source.as_bytes()[start] == b'-' {
                normalized.push('-')
            }
            if lead_dot {
                normalized.push('0')
            }
            normalized.push_str(&self.source[unsigned..mantissa_end]);
            if tail_dot {
                normalized.push('0')
            }
            normalized.push_str(&self.source[mantissa_end..self.at]);
            self.emit(&normalized);
        }
        Ok(false)
    }
    fn value(
        &mut self,
        path: String,
        label: String,
        depth: usize,
        parent: Option<usize>,
    ) -> PResult<()> {
        self.ws()?;
        if depth > MAX_DEPTH || self.nodes.len() >= MAX_NODES || path.len() > MAX_PATH {
            return self.fail("JSON5 tree size or depth limit exceeded");
        }
        let start = self.at;
        let expandable = matches!(self.peek(), Some('{' | '['));
        let idx = self.nodes.len();
        self.charge_tree(path.len().saturating_add(label.len()))?;
        let initial_label = label.len();
        self.nodes.push(Node {
            path: path.clone(),
            label,
            range: start..start,
            depth,
            parent,
            expandable,
        });
        match self.peek() {
            Some('{' | '[') => {
                let open = self.take().unwrap();
                let object = open == '{';
                let close = if object { '}' } else { ']' };
                self.emit(if object { "{" } else { "[" });
                self.ws()?;
                let mut count = 0usize;
                if !self.consume(close) {
                    loop {
                        self.ws()?;
                        if count != 0 {
                            self.emit(",");
                        }
                        let key = if object {
                            let key = if matches!(self.peek(), Some('\'' | '"')) {
                                self.string()?
                            } else {
                                self.identifier()?
                            };
                            self.ws()?;
                            self.expect(':')?;
                            if self.strict.is_some() {
                                self.emit(
                                    &serde_json::to_string(&key).expect("string serialization"),
                                );
                                self.emit(":");
                            }
                            key
                        } else {
                            count.to_string()
                        };
                        let pointer =
                            format!("{}/{}", path, key.replace('~', "~0").replace('/', "~1"));
                        self.value(
                            pointer,
                            key.chars().take(160).collect(),
                            depth + 1,
                            Some(idx),
                        )?;
                        count += 1;
                        self.ws()?;
                        if self.consume(close) {
                            break;
                        }
                        self.expect(',')?;
                        self.ws()?;
                        if self.consume(close) {
                            break;
                        }
                    }
                }
                self.emit(if object { "}" } else { "]" });
                self.nodes[idx]
                    .label
                    .push_str(&format!("  {} ({count})", if object { "{}" } else { "[]" }));
            }
            Some('\'' | '"') => {
                let string = self.string()?;
                if self.strict.is_some() {
                    self.emit(&serde_json::to_string(&string).expect("string serialization"));
                }
                self.nodes[idx].label.push_str(&format!(
                    ": {:?}",
                    string.chars().take(120).collect::<String>()
                ));
            }
            Some('t' | 'f' | 'n') => {
                let literal = match self.peek() {
                    Some('t') => "true",
                    Some('f') => "false",
                    _ => "null",
                };
                if !self.starts(literal) {
                    return self.fail("Unknown JSON5 literal");
                }
                self.at += literal.len();
                self.emit(literal);
                self.nodes[idx].label.push_str(&format!(": {literal}"));
            }
            Some('+' | '-' | '.' | '0'..='9' | 'I' | 'N') => {
                let nonfinite = self.number()?;
                let raw = self.source[start..self.at]
                    .chars()
                    .take(120)
                    .collect::<String>();
                self.nodes[idx].label.push_str(&format!(
                    ": {raw}{}",
                    if nonfinite { " (non-finite)" } else { "" }
                ));
            }
            _ => return self.fail("Expected JSON5 value"),
        }
        self.charge_tree(self.nodes[idx].label.len().saturating_sub(initial_label))?;
        self.nodes[idx].range.end = self.at;
        Ok(())
    }
}

pub fn parse_json5(source: &str) -> PResult<Json5Document> {
    if source.len() > MAX_INPUT {
        return Err(Json5Error {
            offset: 0,
            message: "JSON5 input exceeds 1 MiB".into(),
        });
    }
    if let Some(offset) = source.find('\0') {
        return Err(Json5Error {
            offset,
            message: "Raw NUL is unsupported; use an escaped NUL in a string".into(),
        });
    }
    let mut p = Parser {
        source,
        at: 0,
        nodes: vec![],
        strict: Some(String::new()),
        strict_error: None,
        hex_work: 0,
        tree_text: 0,
    };
    p.value(String::new(), "$".into(), 0, None)?;
    p.ws()?;
    if p.at != source.len() {
        return p.fail("Unexpected characters after JSON5 value");
    }
    Ok(Json5Document {
        nodes: p.nodes,
        strict: p.strict.ok_or_else(|| {
            p.strict_error
                .unwrap_or_else(|| "No strict JSON representation".into())
        }),
    })
}

pub fn json5_tree(source: &str) -> Result<Vec<Node>> {
    parse_json5(source)
        .map(|doc| doc.nodes)
        .map_err(|e| e.to_string())
}
pub fn json5_syntax_location(source: &str) -> Result<Option<(String, usize, usize, usize)>> {
    match parse_json5(source) {
        Ok(_) => Ok(None),
        Err(e) => {
            let mut offset = e.offset.min(source.len());
            while !source.is_char_boundary(offset) {
                offset -= 1
            }
            let mut line = 1usize;
            let mut column = 1usize;
            let mut cr = false;
            for c in source[..offset].chars() {
                if c == '\r' {
                    line += 1;
                    column = 1;
                    cr = true;
                } else if c == '\n' {
                    if !cr {
                        line += 1
                    }
                    column = 1;
                    cr = false;
                } else if matches!(c, '\u{2028}' | '\u{2029}') {
                    line += 1;
                    column = 1;
                    cr = false;
                } else {
                    column += 1;
                    cr = false;
                }
            }
            Ok(Some((e.to_string(), line, column, offset)))
        }
    }
}
/// Only finite, bounded strict-compatible reads can enter the existing query
/// evaluator. Verify structural identity before handing out the normalized
/// source AND its corresponding nodes. Never use original offsets on this view.
pub fn json5_query_view(source: &str, nodes: &[Node]) -> Result<(String, Vec<Node>)> {
    let parsed = parse_json5(source).map_err(|e| e.to_string())?;
    if nodes.len() != parsed.nodes.len()
        || nodes
            .iter()
            .zip(&parsed.nodes)
            .any(|(a, b)| a.path != b.path || a.parent != b.parent || a.range != b.range)
    {
        return Err("JSON5 source tree changed; reopen tree".into());
    }
    let strict = parsed.strict?;
    let normalized = super::tree(&strict).map_err(|_| {
        "JSON5 finite value exceeds the current strict query parser's representation range"
    })?;
    if normalized.len() != nodes.len()
        || normalized
            .iter()
            .zip(nodes)
            .any(|(a, b)| a.path != b.path || a.parent != b.parent || a.expandable != b.expandable)
    {
        return Err("JSON5 query source mapping could not be verified".into());
    }
    Ok((strict, normalized))
}
/// Read-only source selection. Index ordering was verified one-to-one, so
/// returned indices refer to the original tree regardless of normalized length.
pub fn json5_query_nodes(source: &str, nodes: &[Node], query: &str) -> Result<Vec<usize>> {
    let (strict, normalized) = json5_query_view(source, nodes)?;
    super::query_nodes(&strict, &normalized, query)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn spec_features_preserve_order_duplicate_keys_and_exact_source_ranges() {
        let source="\u{feff}{/*注释*/ unquoted: 'β', 'unquoted': \"second\", $key: +.5, _x: -0x10, trailing: 5., exponent: +4.e2,\n ü: '\\x41\\u0042', \\u006B: 'line\\\ncontinuation', a: [1,2,],}";
        let d = parse_json5(source).unwrap();
        let duplicate = d
            .nodes
            .iter()
            .filter(|n| n.path == "/unquoted")
            .collect::<Vec<_>>();
        assert_eq!(duplicate.len(), 2);
        assert_eq!(&source[duplicate[0].range.clone()], "'β'");
        assert_eq!(&source[duplicate[1].range.clone()], r#""second""#);
        let view = d.strict_query_view().unwrap();
        assert!(view.contains(r#""unquoted":"β","unquoted":"second""#));
        assert!(view.contains(r#""$key":0.5"#));
        assert!(view.contains(r#""_x":-16"#));
        assert!(view.contains(r#""trailing":5.0"#));
        assert!(view.contains(r#""exponent":4.0e2"#));
        assert!(view.contains(r#""ü":"AB","k":"linecontinuation""#));
        let (normalized, mapped) = json5_query_view(source, &d.nodes).unwrap();
        assert_ne!(mapped[1].range, d.nodes[1].range);
        assert_eq!(mapped[1].path, d.nodes[1].path);
        assert_eq!(&normalized[mapped[1].range.clone()], r#""β""#);
        let hits = json5_query_nodes(source, &d.nodes, "@.unquoted").unwrap();
        assert_eq!(
            hits.iter()
                .map(|&i| &source[d.nodes[i].range.clone()])
                .collect::<Vec<_>>(),
            vec!["'β'", r#""second""#]
        );
        let hits = json5_query_nodes(source, &d.nodes, "@.$key").unwrap_err();
        assert!(!hits.is_empty()); // bracket/backtick selector is required for '$'
        let hits = json5_query_nodes(source, &d.nodes, "@[`$key`]").unwrap();
        assert_eq!(&source[d.nodes[hits[0]].range.clone()], "+.5");
    }
    #[test]
    fn nonfinite_are_visible_but_never_coerced_into_json() {
        let src = "{x:Infinity, y:-Infinity, z:+NaN, n:-NaN, finite:0}";
        let d = parse_json5(src).unwrap();
        for path in ["/x", "/y", "/z", "/n"] {
            let n = d.nodes.iter().find(|n| n.path == path).unwrap();
            assert!(n.label.contains("non-finite"));
        }
        assert!(d.strict_query_view().unwrap_err().contains("non-finite"));
        assert!(json5_query_nodes(src, &d.nodes, "@.finite").is_err());
        assert!(json5_query_view(src, &d.nodes).is_err());
        assert_eq!(json5_syntax_location(src).unwrap(), None);
    }
    #[test]
    fn identifier_escapes_whitespace_and_string_boundaries() {
        let src="{\u{00a0}\u{2003}初始: 'a\\v\\0\\q\\x21', a\u{200C}b: '\\uD83D\\uDE00', 'line': 'a\\\r\nb', separator: 'x\u{2028}y',}";
        let d = parse_json5(src).unwrap();
        let v = super::super::parse(d.strict_query_view().unwrap()).unwrap();
        assert_eq!(v["初始"], "a\u{000B}\0q!");
        assert_eq!(v["line"], "ab");
        assert_eq!(v["a\u{200C}b"], "😀");
        assert_eq!(v["separator"], "x\u{2028}y");
    }
    #[test]
    fn invalid_forms_and_error_offsets() {
        for src in [
            "{x:01}",
            "{x:0x}",
            "{x:.}",
            "{x:1e}",
            "{x:Infinityx}",
            "{x:undefined}",
            "{x:'\\1'}",
            r#"{x:'\01'}"#,
            "{\\u0031x:1}",
            "{a:1,,}",
            "[1,,]",
            "{a:1 b:2}",
            "/* unterminated",
            "{x:'\\uD800'}",
            "{x:'\n'}",
        ] {
            assert!(parse_json5(src).is_err(), "accepted {src}");
        }
        assert_eq!(parse_json5("/*a\0b*/ 1").unwrap_err().offset, 3);
        let src = "{初:1,\r\n bad: ]}";
        let (_, line, col, at) = json5_syntax_location(src).unwrap().unwrap();
        assert_eq!((line, col), (2, 7));
        assert_eq!(&src[at..at + 1], "]");
    }
    #[test]
    fn tree_expansion_and_strict_view_are_bounded() {
        let s = format!("{{'{}':[{}]}}", "x".repeat(8000), vec!["0"; 1200].join(","));
        assert!(parse_json5(&s).unwrap_err().message.contains("8 MiB"));
        let huge = format!("{{h:0x{}}}", "f".repeat(400));
        let d = parse_json5(&huge).unwrap();
        assert!(d.strict_query_view().is_err());
        assert!(d.nodes[1].label.starts_with("h: 0x"));
        assert!(parse_json5(&" ".repeat(MAX_INPUT + 1)).is_err());
        assert!(parse_json5(&format!("{}0{}", "[".repeat(130), "]".repeat(130))).is_err());
    }
}
