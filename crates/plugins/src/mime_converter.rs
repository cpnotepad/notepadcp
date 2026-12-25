//! Original UTF-8 transformations. No I/O, external commands or network access.
use flate2::read::{DeflateDecoder, ZlibDecoder};
use std::{fmt::Write, io::Read};
const MAX_IN: usize = 256 * 1024;
const MAX_OUT: usize = 1024 * 1024;
const B64: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
fn utf8(b: Vec<u8>) -> Result<String, String> {
    String::from_utf8(b).map_err(|_| "Result is not UTF-8 text".into())
}
fn hex(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'A'..=b'F' => Some(b - b'A' + 10),
        b'a'..=b'f' => Some(b - b'a' + 10),
        _ => None,
    }
}
fn byte(a: u8, b: u8) -> Result<u8, String> {
    Ok(hex(a).ok_or("Invalid hexadecimal digit")? * 16
        + hex(b).ok_or("Invalid hexadecimal digit")?)
}
fn b64_encode(s: &str, pad: bool, wrap: Option<usize>) -> String {
    b64_encode_bytes(s.as_bytes(), pad, wrap)
}
fn b64_encode_bytes(s: &[u8], pad: bool, wrap: Option<usize>) -> String {
    let mut out = String::new();
    let mut col = 0;
    for chunk in s.chunks(3) {
        let a = chunk[0] as usize;
        let b = *chunk.get(1).unwrap_or(&0) as usize;
        let c = *chunk.get(2).unwrap_or(&0) as usize;
        // Ordinary encoders never fold. The dedicated Unix-EOL mode
        // folds at 64 characters with LF, without a terminal separator.
        if wrap == Some(col) {
            out.push('\n');
            col = 0;
        }
        out.push(B64[a >> 2] as char);
        out.push(B64[((a & 3) << 4) | (b >> 4)] as char);
        if chunk.len() > 1 {
            out.push(B64[((b & 15) << 2) | (c >> 6)] as char);
        } else if pad {
            out.push('=');
        }
        if chunk.len() > 2 {
            out.push(B64[c & 63] as char);
        } else if pad {
            out.push('=');
        }
        col += 4;
    }
    out
}
fn base64_space(b: u8) -> bool {
    matches!(b, b' ' | b'\t' | b'\r' | b'\n')
}
fn base64_value(b: u8, url: bool) -> Option<u8> {
    Some(match b {
        b'A'..=b'Z' => b - b'A',
        b'a'..=b'z' => b - b'a' + 26,
        b'0'..=b'9' => b - b'0' + 52,
        b'+' => 62,
        b'/' => 63,
        b'-' if url => 62,
        b'_' if url => 63,
        _ => return None,
    })
}
/// Validate one alphabet run, allowing optional padding and the four
/// ordinary Base64 whitespace bytes. Fail closed on malformed padding or
/// nonzero unused bits even where older lenient implementations accept them.
fn b64_decode(s: &[u8], url: bool) -> Result<Vec<u8>, String> {
    let mut output = Vec::with_capacity(s.len() / 4 * 3);
    let (mut accumulator, mut bits, mut symbols, mut pads) = (0u32, 0usize, 0usize, 0usize);
    for &b in s {
        if base64_space(b) {
            continue;
        }
        if b == b'=' {
            pads += 1;
            continue;
        }
        if pads != 0 {
            return Err("Base64 data follows padding".into());
        }
        let value = base64_value(b, url).ok_or("Invalid Base64 character")?;
        symbols += 1;
        accumulator = (accumulator << 6) | value as u32;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            output.push((accumulator >> bits) as u8);
            accumulator &= (1u32 << bits) - 1;
        }
    }
    if symbols % 4 == 1
        || pads > 2
        || (pads > 0 && (symbols % 4 == 0 || (symbols + pads) % 4 != 0))
        || accumulator != 0
    {
        return Err("Invalid Base64 length, padding or trailing bits".into());
    }
    Ok(output)
}
/// Best-effort mode keeps delimiters as literal bytes rather than silently
/// stripping them; whitespace-reset mode also retains each space/tab/CR/LF.
/// Each independent alphabet run still obeys canonical trailing-bit and
/// padding validation so damaged encoded data is never modified partially.
fn b64_decode_segments(s: &str, reset_whitespace: bool) -> Result<String, String> {
    let mut output = Vec::with_capacity(s.len());
    let mut run = Vec::new();
    for b in s.bytes() {
        if base64_space(b) && !reset_whitespace {
            continue;
        }
        if b == b'=' || base64_value(b, false).is_some() {
            run.push(b);
        } else {
            output.extend(b64_decode(&run, false)?);
            run.clear();
            output.push(b);
        }
    }
    output.extend(b64_decode(&run, false)?);
    utf8(output)
}
fn lines(s: &str, f: impl Fn(&str) -> Result<String, String>) -> Result<String, String> {
    let mut out = String::new();
    let mut start = 0;
    let bytes = s.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if matches!(bytes[i], b'\r' | b'\n') {
            out.push_str(&f(&s[start..i])?);
            let end = i + 1 + usize::from(bytes[i] == b'\r' && bytes.get(i + 1) == Some(&b'\n'));
            out.push_str(&s[i..end]);
            i = end;
            start = i;
        } else {
            i += 1;
        }
        if out.len() > MAX_OUT {
            return Err("Output exceeds 1 MiB".into());
        }
    }
    out.push_str(&f(&s[start..])?);
    Ok(out)
}
fn url_encode(s: &str, mode: u8) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        let safe = match mode {
            0 => b.is_ascii_alphanumeric() || b"$-_.+!*'(),".contains(&b),
            1 => b.is_ascii_alphanumeric() || b"-_.".contains(&b),
            _ => false,
        };
        if safe {
            out.push(b as char)
        } else {
            write!(out, "%{b:02X}").unwrap()
        }
    }
    out
}
fn url_bytes(s: &str, plus: bool) -> Result<Vec<u8>, String> {
    let bytes = s.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'%' if i + 2 < bytes.len() => {
                out.push(byte(bytes[i + 1], bytes[i + 2])?);
                i += 3
            }
            b'%' => return Err("Incomplete percent escape".into()),
            b'+' if plus => {
                out.push(b' ');
                i += 1
            }
            b => {
                out.push(b);
                i += 1
            }
        }
    }
    Ok(out)
}
fn qp_encode(s: &str) -> Result<String, String> {
    // RFC 2045 transport-safe whitespace: escape the entire trailing run
    // of spaces and tabs, not only its final byte. Preserve hard EOLs.
    lines(s, |line| {
        let trailing = line.trim_end_matches([' ', '\t']).len();
        let mut out = String::new();
        let mut col = 0;
        for (i, b) in line.bytes().enumerate() {
            let escape = b == b'='
                || (!(33..=126).contains(&b) && !matches!(b, b' ' | b'\t'))
                || (matches!(b, b' ' | b'\t') && i >= trailing);
            let n = if escape { 3 } else { 1 };
            if col + n > 75 {
                out.push_str("=\r\n");
                col = 0;
            }
            if escape {
                write!(out, "={b:02X}").unwrap();
            } else {
                out.push(b as char);
            }
            col += n;
        }
        Ok(out)
    })
}
fn qp_decode(s: &str) -> Result<String, String> {
    let b = s.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < b.len() {
        if b[i] != b'=' {
            out.push(b[i]);
            i += 1;
            continue;
        }
        match b.get(i + 1..) {
            Some(rest) if rest.starts_with(b"\r\n") => i += 3,
            Some(rest) if rest.starts_with(b"\n") => i += 2,
            Some(rest) if rest.len() >= 2 => {
                out.push(byte(rest[0], rest[1])?);
                i += 3
            }
            _ => return Err("Incomplete quoted-printable escape".into()),
        }
    }
    utf8(out)
}
fn saml_decode(s: &str) -> Result<String, String> {
    let s = s.trim();
    let s = s
        .strip_prefix("SAMLRequest=")
        .or_else(|| s.strip_prefix("SAMLResponse="))
        .unwrap_or(s);
    // A query-value may contain an adjacent parameter, but never perform URL/network access.
    let s = s.split('&').next().unwrap_or(s);
    let s = utf8(url_bytes(s, false)?)?;
    let data = b64_decode(s.as_bytes(), true)?;
    if let Ok(plain) = std::str::from_utf8(&data) {
        if plain
            .trim_start_matches('\u{feff}')
            .trim_start()
            .starts_with('<')
        {
            return Ok(plain.to_owned());
        }
    }
    // Bound decompression regardless of compression ratio. XML is returned as literal text, never parsed.
    fn inflate(reader: impl Read) -> Result<String, String> {
        let mut out = Vec::new();
        reader
            .take((MAX_OUT + 1) as u64)
            .read_to_end(&mut out)
            .map_err(|_| "Invalid compressed SAML payload")?;
        if out.len() > MAX_OUT {
            return Err("Decompressed SAML exceeds 1 MiB".into());
        }
        if out.is_empty() {
            return Err("Empty SAML payload".into());
        }
        utf8(out)
    }
    let result = inflate(DeflateDecoder::new(data.as_slice()))
        .or_else(|_| inflate(ZlibDecoder::new(data.as_slice())))?;
    if !result
        .trim_start_matches('\u{feff}')
        .trim_start()
        .starts_with('<')
    {
        return Err("SAML payload is not XML text".into());
    }
    Ok(result)
}
/// Maximum wrap width in input UTF-8 bytes (0 disables folding).
pub const MAX_HEX_BYTES_PER_LINE: usize = 4096;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HexFormat {
    pub prefix: String,
    pub suffix: String,
    pub separator: String,
    pub uppercase: bool,
    pub bytes_per_line: usize,
    // The active document supplies its own EOL in the editor. Pure command
    // callers without document context use deterministic LF.
    line_ending: &'static str,
    // Retain the old custom separator convention: separators between bytes
    // only, not after a partial final line.
    legacy_spacing: bool,
}
impl Default for HexFormat {
    fn default() -> Self {
        Self {
            prefix: String::new(),
            suffix: String::new(),
            separator: String::new(),
            uppercase: true,
            bytes_per_line: 16,
            line_ending: "\n",
            legacy_spacing: false,
        }
    }
}
pub const DEFAULT_CONFIG: &str = "[ascii2Hex]\ninsertSpace=0\nuppercase=1\nbytesPerLine=16\n";

fn config_bool(value: &str, key: &str) -> Result<bool, String> {
    match value.to_ascii_lowercase().as_str() {
        "0" | "false" => Ok(false),
        "1" | "true" => Ok(true),
        _ => Err(format!("{key} must be 0/1 or true/false")),
    }
}
impl HexFormat {
    /// Select a supported editor EOL; no arbitrary string is accepted.
    pub fn with_line_ending(mut self, eol: &str) -> Result<Self, String> {
        self.line_ending = match eol {
            "\n" => "\n",
            "\r\n" => "\r\n",
            "\r" => "\r",
            _ => return Err("Unsupported document line ending".into()),
        };
        Ok(self)
    }

    pub fn parse(s: &str) -> Result<Self, String> {
        if s.len() > 4096 {
            return Err("Converter configuration exceeds 4 KiB".into());
        }
        let mut result = Self::default();
        let (mut section, mut legacy_fields) = (false, false);
        let mut separator: Option<String> = None;
        let mut insert_space: Option<bool> = None;
        let mut width: Option<usize> = None;
        let mut uppercase: Option<bool> = None;
        for line in s.lines() {
            let line = line.trim_start_matches('\u{feff}').trim();
            if line.starts_with('[') {
                section = line.eq_ignore_ascii_case("[ascii2Hex]");
                continue;
            }
            if !section || line.starts_with([';', '#']) || line.is_empty() {
                continue;
            }
            let Some((key, value)) = line.split_once('=') else {
                return Err("Expected key=value in [ascii2Hex]".into());
            };
            let value = value.trim();
            if value.len() > 16 {
                return Err("Converter format value exceeds 16 bytes".into());
            }
            let affix = match value {
                "space" => " ",
                "tab" => "\t",
                _ => value,
            };
            match key.trim().to_ascii_lowercase().as_str() {
                "prefix" => {
                    legacy_fields = true;
                    result.prefix = affix.into();
                }
                "suffix" => {
                    legacy_fields = true;
                    result.suffix = affix.into();
                }
                "separator" => {
                    legacy_fields = true;
                    separator = Some(affix.into());
                }
                "insertspace" => {
                    insert_space = Some(config_bool(value, "insertSpace")?);
                }
                "uppercase" => {
                    uppercase = Some(config_bool(value, "uppercase")?);
                }
                "bytesperline" | "nbcharperline" => {
                    if value.is_empty() || !value.bytes().all(|b| b.is_ascii_digit()) {
                        return Err("bytesPerLine must be an integer from 0 to 4096".into());
                    }
                    let n = value
                        .parse::<usize>()
                        .ok()
                        .filter(|&n| n <= MAX_HEX_BYTES_PER_LINE)
                        .ok_or("bytesPerLine must be an integer from 0 to 4096")?;
                    if width.is_some_and(|old| old != n) {
                        return Err("Conflicting bytesPerLine/nbCharPerLine values".into());
                    }
                    width = Some(n);
                }
                _ => {}
            }
        }
        if separator.is_some() && insert_space.is_some() {
            return Err("Use insertSpace or the legacy separator field, not both".into());
        }
        // Existing saved files used prefix/suffix/separator and no width.
        // Also recognize an old hand-edited uppercase-only profile; its
        // implicit pre-upgrade default was spaced and unwrapped.
        let legacy =
            legacy_fields || (uppercase.is_some() && insert_space.is_none() && width.is_none());
        result.uppercase = uppercase.unwrap_or(true);
        result.legacy_spacing = separator.is_some() || (legacy && insert_space.is_none());
        result.separator = if let Some(s) = separator {
            s
        } else if let Some(space) = insert_space {
            if space {
                " ".into()
            } else {
                String::new()
            }
        } else if legacy {
            " ".into()
        } else {
            String::new()
        };
        result.bytes_per_line = width.unwrap_or(if result.legacy_spacing { 0 } else { 16 });
        Ok(result)
    }
}
fn hex_encode(s: &str, f: &HexFormat) -> Result<String, String> {
    if f.prefix.len() + f.suffix.len() + f.separator.len() > 48 {
        return Err("Hex format exceeds bounds".into());
    }
    if f.bytes_per_line > MAX_HEX_BYTES_PER_LINE {
        return Err("bytesPerLine exceeds 4096".into());
    }
    let mut out = String::new();
    for (i, b) in s.bytes().enumerate() {
        // Insert separator between byte codes unless the previous byte
        // completed a full line.
        if i != 0 && (f.bytes_per_line == 0 || i % f.bytes_per_line != 0) {
            out.push_str(&f.separator);
        }
        out.push_str(&f.prefix);
        if f.uppercase {
            write!(out, "{b:02X}").unwrap()
        } else {
            write!(out, "{b:02x}").unwrap()
        }
        out.push_str(&f.suffix);
        // The upstream compact default emits the active EOL after every
        // complete line, including an exactly full final line.
        if f.bytes_per_line != 0 && (i + 1) % f.bytes_per_line == 0 {
            out.push_str(f.line_ending);
        } else if i + 1 == s.len() && !f.legacy_spacing && f.separator == " " {
            // The new insertSpace mode follows the observed Converter
            // convention of a final space for a partial/unwrapped line.
            out.push(' ');
        }
        if out.len() > MAX_OUT {
            return Err("Output exceeds 1 MiB".into());
        }
    }
    Ok(out)
}
fn hex_decode(s: &str, f: &HexFormat) -> Result<String, String> {
    let mut b = s.trim();
    let mut out = Vec::new();
    while !b.is_empty() {
        if !f.prefix.is_empty() && b.starts_with(&f.prefix) {
            b = &b[f.prefix.len()..]
        } else if b.starts_with("0x") || b.starts_with("0X") || b.starts_with("\\x") {
            b = &b[2..]
        }
        if b.len() < 2 {
            return Err("Incomplete hexadecimal byte".into());
        }
        let bytes = b.as_bytes();
        out.push(byte(bytes[0], bytes[1])?);
        b = &b[2..];
        if !f.suffix.is_empty() && b.starts_with(&f.suffix) {
            b = &b[f.suffix.len()..]
        }
        if !f.separator.is_empty() && b.starts_with(&f.separator) {
            b = &b[f.separator.len()..]
        }
        b = b.trim_start_matches(|ch: char| {
            ch.is_ascii_whitespace() || ch == ',' || ch == ':' || ch == '-'
        });
    }
    utf8(out)
}
/// Shared checked unsigned parser for direct numeric commands (64-bit)
/// and the interactive panel (128-bit). Optional radix prefixes are case
/// insensitive; outer whitespace is accepted, not embedded separators.
pub fn parse_unsigned_radix(s: &str, base: u32) -> Result<u128, String> {
    if !matches!(base, 2 | 8 | 10 | 16) {
        return Err("Unsupported numeric radix".into());
    }
    let s = s.trim();
    let clean = match base {
        16 => s
            .strip_prefix("0x")
            .or_else(|| s.strip_prefix("0X"))
            .unwrap_or(s),
        8 => s
            .strip_prefix("0o")
            .or_else(|| s.strip_prefix("0O"))
            .unwrap_or(s),
        2 => s
            .strip_prefix("0b")
            .or_else(|| s.strip_prefix("0B"))
            .unwrap_or(s),
        _ => s,
    };
    u128::from_str_radix(clean, base).map_err(|_| "Invalid or out-of-range unsigned integer".into())
}
fn num(s: &str, from: u32, to: u32) -> Result<String, String> {
    let n = u64::try_from(parse_unsigned_radix(s, from)?)
        .map_err(|_| "Unsigned integer exceeds 64 bits")?;
    Ok(match to {
        2 => format!("{n:b}"),
        8 => format!("{n:o}"),
        10 => n.to_string(),
        16 => format!("{n:X}"),
        _ => unreachable!(),
    })
}
pub fn transform(id: &str, input: &str) -> Result<String, String> {
    transform_with_format(id, input, &HexFormat::default())
}
pub fn transform_with_format(id: &str, input: &str, format: &HexFormat) -> Result<String, String> {
    if input.len() > MAX_IN {
        return Err("Input exceeds 256 KiB".into());
    }
    let (plugin, action) = id.split_once('.').ok_or("Invalid command identifier")?;
    let result = match (plugin, action) {
        ("cpnotepad-mime-tools", "base64-encode") => b64_encode(input, false, None),
        ("cpnotepad-mime-tools", "base64-encode-padding") => b64_encode(input, true, None),
        ("cpnotepad-mime-tools", "base64-encode-unix") => b64_encode(input, true, Some(64)),
        ("cpnotepad-mime-tools", "base64-encode-line") => {
            lines(input, |s| Ok(b64_encode(s, false, None)))?
        }
        ("cpnotepad-mime-tools", "base64-decode") => b64_decode_segments(input, false)?,
        ("cpnotepad-mime-tools", "base64-decode-strict") => {
            utf8(b64_decode(input.as_bytes(), false)?)?
        }
        ("cpnotepad-mime-tools", "base64-decode-line") => b64_decode_segments(input, true)?,
        ("cpnotepad-mime-tools", "qp-encode") => qp_encode(input)?,
        ("cpnotepad-mime-tools", "qp-decode") => qp_decode(input)?,
        ("cpnotepad-mime-tools", "url-encode") => url_encode(input, 0),
        ("cpnotepad-mime-tools", "url-encode-line") => lines(input, |s| Ok(url_encode(s, 0)))?,
        ("cpnotepad-mime-tools", "url-encode-extended") => url_encode(input, 1),
        ("cpnotepad-mime-tools", "url-encode-extended-line") => {
            lines(input, |s| Ok(url_encode(s, 1)))?
        }
        ("cpnotepad-mime-tools", "url-encode-full") => url_encode(input, 2),
        ("cpnotepad-mime-tools", "url-encode-full-line") => lines(input, |s| Ok(url_encode(s, 2)))?,
        ("cpnotepad-mime-tools", "url-decode") => utf8(url_bytes(input, false)?)?,
        ("cpnotepad-mime-tools", "saml-decode") => saml_decode(input)?,
        ("cpnotepad-converter", "hex-encode") => hex_encode(input, format)?,
        ("cpnotepad-converter", "hex-decode") => hex_decode(input, format)?,
        ("cpnotepad-converter", "dec-hex") => num(input, 10, 16)?,
        ("cpnotepad-converter", "hex-dec") => num(input, 16, 10)?,
        ("cpnotepad-converter", "dec-bin") => num(input, 10, 2)?,
        ("cpnotepad-converter", "bin-dec") => num(input, 2, 10)?,
        ("cpnotepad-converter", "dec-oct") => num(input, 10, 8)?,
        ("cpnotepad-converter", "oct-dec") => num(input, 8, 10)?,
        _ => return Err("Unknown MIME/Converter transform".into()),
    };
    if result.len() > MAX_OUT {
        return Err("Output exceeds 1 MiB".into());
    }
    Ok(result)
}
#[cfg(test)]
mod tests {
    use super::*;
    fn mime(id: &str, s: &str) -> Result<String, String> {
        transform(&format!("cpnotepad-mime-tools.{id}"), s)
    }
    fn cv(id: &str, s: &str) -> Result<String, String> {
        transform(&format!("cpnotepad-converter.{id}"), s)
    }
    #[test]
    fn base64_variants() {
        assert_eq!(mime("base64-encode", "f").unwrap(), "Zg");
        assert_eq!(mime("base64-encode-padding", "f").unwrap(), "Zg==");
        assert_eq!(mime("base64-decode", "Zg\n").unwrap(), "f");
        assert_eq!(mime("base64-decode-strict", "Zg").unwrap(), "f");
        assert!(mime("base64-decode-strict", "Zh==").is_err());
        assert_eq!(
            mime("base64-encode-line", "a\r\nb\n").unwrap(),
            "YQ\r\nYg\n"
        );
        assert_eq!(
            mime("base64-decode-line", "YQ\r\nYg\n").unwrap(),
            "a\r\nb\n"
        );
        assert!(mime("base64-encode-unix", &"a".repeat(60))
            .unwrap()
            .contains('\n'));
        assert!(!mime("base64-encode", &"a".repeat(60))
            .unwrap()
            .contains(['\r', '\n']));
    }
    #[test]
    fn url_and_quoted_printable() {
        assert_eq!(mime("url-encode-full", "a\n").unwrap(), "%61%0A");
        assert_eq!(
            mime("url-encode-full-line", "a\r\n中").unwrap(),
            "%61\r\n%E4%B8%AD"
        );
        assert_eq!(mime("url-decode", "%E4%B8%AD+").unwrap(), "中+");
        for s in ["中文", "a \r\nb \t", "a=b", &"a".repeat(80)] {
            assert_eq!(
                mime("qp-decode", &mime("qp-encode", s).unwrap()).unwrap(),
                s
            )
        }
    }
    #[test]
    fn converter_roundtrip() {
        assert_eq!(cv("hex-encode", "A中").unwrap(), "41E4B8AD");
        for h in [
            "41E4B8AD",
            "0x41 0xE4 0xB8 0xAD",
            "41:E4:B8:AD",
            "\\x41\\xE4\\xB8\\xAD",
        ] {
            assert_eq!(cv("hex-decode", h).unwrap(), "A中")
        }
        let fmt =
            HexFormat::parse("[ascii2Hex]\nprefix=0x\nsuffix=;\nseparator=,\nuppercase=false")
                .unwrap();
        let h = transform_with_format("cpnotepad-converter.hex-encode", "中", &fmt).unwrap();
        assert_eq!(h, "0xe4;,0xb8;,0xad;");
        assert_eq!(
            transform_with_format("cpnotepad-converter.hex-decode", &h, &fmt).unwrap(),
            "中"
        );
        assert_eq!(cv("dec-hex", "255").unwrap(), "FF");
        assert_eq!(cv("hex-dec", "0xFF").unwrap(), "255");
        assert_eq!(cv("dec-bin", "8").unwrap(), "1000");
        assert_eq!(cv("bin-dec", "1000").unwrap(), "8");
        assert_eq!(cv("dec-oct", "9").unwrap(), "11");
        assert_eq!(cv("oct-dec", "11").unwrap(), "9");
    }
    #[test]
    fn saml_and_bounds() {
        use std::io::Write;
        let payload = "<saml>hello</saml>";
        assert_eq!(
            mime("saml-decode", &b64_encode(payload, true, None)).unwrap(),
            payload
        );
        let mut e = flate2::write::DeflateEncoder::new(Vec::new(), flate2::Compression::default());
        e.write_all(payload.as_bytes()).unwrap();
        let bytes = e.finish().unwrap();
        let encoded = b64_encode_bytes(&bytes, true, None);
        assert_eq!(mime("saml-decode", &encoded).unwrap(), payload);
        let query = format!("SAMLRequest={}&RelayState=local", url_encode(&encoded, 2));
        assert_eq!(mime("saml-decode", &query).unwrap(), payload);
        let mut z = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::default());
        z.write_all(b"<").unwrap();
        z.write_all(&vec![b'x'; MAX_OUT + 1]).unwrap();
        let bomb = b64_encode_bytes(&z.finish().unwrap(), true, None);
        assert!(mime("saml-decode", &bomb).is_err());
        for bad in ["Zg=A", "Zg=", "Zg==AA==", "Zx==", "/w=="] {
            assert!(mime("base64-decode", bad).is_err(), "{bad}");
        }
        assert!(cv("dec-hex", "18446744073709551616").is_err());
        assert!(mime("url-encode", &"a".repeat(MAX_IN + 1)).is_err());
        assert!(mime("base64-decode", "/w==").is_err());
        assert!(cv("hex-decode", "🦀").is_err());
    }
}
