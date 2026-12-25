// SPDX-License-Identifier: MIT
//! Strict JSON grammar and lexical emitter for bounded imports. Values and object
//! members are never materialized as a map or a machine number.
use super::{MAX_BYTES, MAX_NODES};

pub(super) fn format_into(
    bytes: &[u8],
    out: &mut String,
    level: usize,
    nodes_left: &mut usize,
) -> Result<(), String> {
    let bytes = bytes.strip_prefix(&[0xef, 0xbb, 0xbf]).unwrap_or(bytes);
    let src = std::str::from_utf8(bytes).map_err(|_| "Invalid JSON UTF-8")?;
    let mut p = Parser {
        src,
        at: 0,
        out: Some(out),
        nodes_left,
        max_depth: 64,
    };
    p.ws();
    p.value(level, 1)?;
    p.ws();
    if p.at != p.src.len() {
        return Err(p.error("Unexpected data after JSON value"));
    }
    Ok(())
}

pub(super) fn format_single(bytes: &[u8]) -> Result<String, String> {
    if bytes.len() > MAX_BYTES {
        return Err("JSON input exceeds 1 MiB".into());
    }
    let mut out = String::new();
    let mut nodes_left = MAX_NODES;
    format_into(bytes, &mut out, 0, &mut nodes_left)?;
    Ok(out)
}

pub(super) fn append(out: &mut String, text: &str) -> Result<(), String> {
    if out
        .len()
        .checked_add(text.len())
        .is_none_or(|n| n > MAX_BYTES)
    {
        return Err("Combined JSON output exceeds 1 MiB".into());
    }
    out.push_str(text);
    Ok(())
}

/// One syntax error in the original UTF-8 source. Columns count bytes
/// (one-based), offsets count bytes (zero-based, including a starting BOM).
#[derive(Debug)]
pub(crate) struct SyntaxDiagnostic {
    pub detail: String,
    pub line: usize,
    pub column: usize,
    pub offset: usize,
}
/// Strict grammar-only validation. No normalizing/pretty output or machine
/// numeric conversion; duplicate keys are preserved by lexical consumers.
pub(crate) fn validate_source(
    source: &str,
    max_depth: usize,
    max_nodes: usize,
) -> Result<(), SyntaxDiagnostic> {
    if source.len() > MAX_BYTES {
        return Err(SyntaxDiagnostic {
            detail: "JSON input exceeds 1 MiB".into(),
            line: 1,
            column: 1,
            offset: 0,
        });
    }
    let bom = if source.starts_with('\u{feff}') { 3 } else { 0 };
    let mut nodes_left = max_nodes;
    let mut p = Parser {
        src: &source[bom..],
        at: 0,
        out: None,
        nodes_left: &mut nodes_left,
        max_depth,
    };
    p.ws();
    let result = p.value(0, 0).and_then(|_| {
        p.ws();
        if p.at != p.src.len() {
            Err(p.error("Unexpected data after JSON value"))
        } else {
            Ok(())
        }
    });
    result.map_err(|detail| {
        let (line, column, offset) = p.location();
        SyntaxDiagnostic {
            detail,
            line,
            column,
            offset: bom + offset,
        }
    })
}
/// Parse one bounded value prefix for fragment search. The caller checks
/// boundaries against surrounding non-JSON text and budgets total retries.
pub(crate) fn validate_prefix(
    source: &str,
    max_depth: usize,
    max_nodes: usize,
) -> Result<usize, String> {
    if source.len() > MAX_BYTES {
        return Err("JSON input exceeds 1 MiB".into());
    }
    let mut nodes_left = max_nodes;
    let mut p = Parser {
        src: source,
        at: 0,
        out: None,
        nodes_left: &mut nodes_left,
        max_depth,
    };
    p.value(0, 0)?;
    Ok(p.at)
}
struct Parser<'a, 'b> {
    src: &'a str,
    at: usize,
    out: Option<&'b mut String>,
    nodes_left: &'b mut usize,
    max_depth: usize,
}
impl Parser<'_, '_> {
    fn location(&self) -> (usize, usize, usize) {
        let mut offset = self.at.min(self.src.len());
        while !self.src.is_char_boundary(offset) {
            offset -= 1;
        }
        let mut line = 1;
        let mut start = 0;
        let mut previous_cr = false;
        for (index, &byte) in self.src.as_bytes()[..offset].iter().enumerate() {
            match byte {
                b'\r' => {
                    line += 1;
                    start = index + 1;
                    previous_cr = true;
                }
                b'\n' => {
                    if !previous_cr {
                        line += 1;
                    }
                    start = index + 1;
                    previous_cr = false;
                }
                _ => previous_cr = false,
            }
        }
        (line, offset - start + 1, offset)
    }
    fn error(&self, message: &str) -> String {
        let (line, col, _) = self.location();
        format!("{message} at line {line}, column {col}")
    }
    fn byte(&self) -> Option<u8> {
        self.src.as_bytes().get(self.at).copied()
    }
    fn ws(&mut self) {
        while matches!(self.byte(), Some(b' ' | b'\n' | b'\r' | b'\t')) {
            self.at += 1;
        }
    }
    fn take(&mut self, b: u8) -> bool {
        if self.byte() == Some(b) {
            self.at += 1;
            true
        } else {
            false
        }
    }
    fn emit(&mut self, text: &str) -> Result<(), String> {
        if let Some(out) = self.out.as_deref_mut() {
            append(out, text)
        } else {
            Ok(())
        }
    }
    fn newline(&mut self, level: usize) -> Result<(), String> {
        if self.out.is_none() {
            return Ok(());
        }
        self.emit("\n")?;
        for _ in 0..level {
            self.emit("  ")?;
        }
        Ok(())
    }
    fn value(&mut self, level: usize, depth: usize) -> Result<(), String> {
        if depth > self.max_depth || *self.nodes_left == 0 {
            return Err(self.error("JSON structure exceeds depth or node limits"));
        }
        *self.nodes_left -= 1;
        self.ws();
        match self.byte() {
            Some(b'{') => self.container(level, depth, true),
            Some(b'[') => self.container(level, depth, false),
            Some(b'"') => self.string(),
            Some(b'-' | b'0'..=b'9') => self.number(),
            Some(b't') => self.literal("true"),
            Some(b'f') => self.literal("false"),
            Some(b'n') => self.literal("null"),
            _ => Err(self.error("Expected JSON value")),
        }
    }
    fn container(&mut self, level: usize, depth: usize, object: bool) -> Result<(), String> {
        self.at += 1;
        let closer = if object { b'}' } else { b']' };
        self.emit(if object { "{" } else { "[" })?;
        self.ws();
        if self.take(closer) {
            return self.emit(if object { "}" } else { "]" });
        }
        loop {
            self.newline(level + 1)?;
            self.ws();
            if object {
                self.string()?;
                self.ws();
                if !self.take(b':') {
                    return Err(self.error("Expected ':' after member name"));
                }
                self.emit(": ")?;
            }
            self.value(level + 1, depth + 1)?;
            self.ws();
            if self.take(closer) {
                self.newline(level)?;
                return self.emit(if object { "}" } else { "]" });
            }
            if !self.take(b',') {
                return Err(self.error("Expected ',' or closing delimiter"));
            }
            self.emit(",")?;
        }
    }
    fn literal(&mut self, literal: &str) -> Result<(), String> {
        if !self.src.as_bytes()[self.at..].starts_with(literal.as_bytes()) {
            return Err(self.error("Invalid JSON literal"));
        }
        self.at += literal.len();
        self.emit(literal)
    }
    fn digits(&mut self) -> bool {
        let start = self.at;
        while matches!(self.byte(), Some(b'0'..=b'9')) {
            self.at += 1;
        }
        self.at > start
    }
    fn number(&mut self) -> Result<(), String> {
        let start = self.at;
        self.take(b'-');
        if !self.take(b'0') {
            if !matches!(self.byte(), Some(b'1'..=b'9')) {
                return Err(self.error("Invalid JSON number"));
            }
            self.digits();
        }
        // A following digit after the leading zero is rejected by the caller's
        // delimiter check. Do not normalize/convert any numeric lexeme.
        if self.take(b'.') && !self.digits() {
            return Err(self.error("Expected fraction digits"));
        }
        if matches!(self.byte(), Some(b'e' | b'E')) {
            self.at += 1;
            if matches!(self.byte(), Some(b'+' | b'-')) {
                self.at += 1;
            }
            if !self.digits() {
                return Err(self.error("Expected exponent digits"));
            }
        }
        self.emit(&self.src[start..self.at])
    }
    fn string(&mut self) -> Result<(), String> {
        let start = self.at;
        if !self.take(b'"') {
            return Err(self.error("Expected JSON string"));
        }
        while let Some(b) = self.byte() {
            self.at += 1;
            match b {
                b'"' => {
                    let token = &self.src[start..self.at];
                    // Only decode the individual string to check escape syntax,
                    // controls and surrogate pairing. Emit its original bytes.
                    if let Err(e) = serde_json::from_str::<String>(token) {
                        // Raw control/newline is handled below before decoding.
                        // serde column is relative to this string token, not the document.
                        self.at = (start + e.column().saturating_sub(1)).min(self.at);
                        return Err(self.error("Invalid JSON string escape or Unicode"));
                    }
                    return self.emit(token);
                }
                b'\\' => {
                    if self.byte().is_none() {
                        break;
                    }
                    self.at += 1;
                }
                0..=0x1f => {
                    self.at -= 1;
                    return Err(self.error("Unescaped JSON control character"));
                }
                _ => {}
            }
        }
        Err(self.error("Unterminated JSON string"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn strict_grammar_retains_all_lexemes_without_machine_number_conversion() {
        let src = r#"{ "z": -0, "a": 123456789012345678901234567890, "z":1.00E+9999, "str":"\u0061\/\ud83d\ude42", "arr":[null,false,true,0.01e-0002] }"#;
        let out = format_single(src.as_bytes()).unwrap();
        assert_eq!(
            out,
            r#"{
  "z": -0,
  "a": 123456789012345678901234567890,
  "z": 1.00E+9999,
  "str": "\u0061\/\ud83d\ude42",
  "arr": [
    null,
    false,
    true,
    0.01e-0002
  ]
}"#
        );
        for bad in [
            "01",
            "-01",
            "1.",
            "1e",
            "1e+",
            "[1,]",
            "{\"x\":1,}",
            "{\"x\" 1}",
            "{x:1}",
            "'abc'",
            "[true false]",
            "[NaN]",
            "true false",
            "/*x*/ 1",
            "\"\\x10\"",
            "\"\\ud800\"",
            "\u{000c}1",
            "[1\u{000b}]",
            "\"\n\"",
        ] {
            assert!(format_single(bad.as_bytes()).is_err(), "{bad:?}");
        }
        assert!(format_single(&[b'"', 0xff, b'"']).is_err());
    }
    #[test]
    fn counts_duplicate_members_and_output_and_depth() {
        let source = br#"{"a":1,"a":2,"a":3}"#;
        assert!(format_into(source, &mut String::new(), 0, &mut 3).is_err());
        assert!(format_into(source, &mut String::new(), 0, &mut 4).is_ok());
        let deep = format!("{}0{}", "[".repeat(64), "]".repeat(64));
        assert!(format_single(deep.as_bytes()).is_err());
        let huge = format!("[{}0]", "0,".repeat(100_000));
        assert!(format_single(huge.as_bytes()).is_err());
        // Pretty indentation may exceed the raw-byte budget independently.
        let wide = format!("[{}0]", "0,".repeat(80_000));
        assert!(format_single(wide.as_bytes()).is_ok());
        let output_too_large = format!("[{}0]", format!("\"{}\",", "x".repeat(120)).repeat(8450));
        assert!(output_too_large.len() <= MAX_BYTES);
        assert!(format_single(output_too_large.as_bytes()).is_err());
    }
}
