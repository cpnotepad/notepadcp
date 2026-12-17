//! Bounded literal decoding for the Notepad++ Extended search dialect.
//! The editor works on decoded Unicode, not arbitrary encoded-file bytes.

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Deserialize, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Dialect {
    #[default]
    Normal,
    Extended,
    Regex,
}

#[derive(Debug)]
pub enum Invalid {
    Digits(char),
    ByteOverflow(char),
    Scalar,
}
impl std::fmt::Display for Invalid {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Digits(c) => write!(f, "invalid \\{c} digits"),
            Self::ByteOverflow(c) => write!(f, "\\{c} value exceeds a byte"),
            Self::Scalar => f.write_str("invalid Unicode character"),
        }
    }
}

fn digits(
    input: &mut impl Iterator<Item = char>,
    specifier: char,
    width: usize,
    radix: u32,
) -> Result<u32, Invalid> {
    let mut value = 0;
    for _ in 0..width {
        let digit = input
            .next()
            .and_then(|c| c.to_digit(radix))
            .ok_or(Invalid::Digits(specifier))?;
        value = radix * value + digit;
    }
    Ok(value)
}

/// Unknown escapes stay literal. Malformed known numeric escapes fail closed,
/// never turning an invalid Replace All pattern into an unrelated edit.
pub fn decode(input: &str) -> Result<String, Invalid> {
    let mut iter = input.chars();
    let mut out = String::with_capacity(input.len());
    while let Some(c) = iter.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        let scalar = match iter.next() {
            Some('n') => '\n',
            Some('r') => '\r',
            Some('t') => '\t',
            Some('0') => '\0',
            Some('\\') | None => '\\',
            Some('u') => {
                let high = digits(&mut iter, 'u', 4, 16)?;
                let scalar = if (0xd800..=0xdbff).contains(&high) {
                    if iter.next() != Some('\\') || iter.next() != Some('u') {
                        return Err(Invalid::Scalar);
                    }
                    let low = digits(&mut iter, 'u', 4, 16)?;
                    if !(0xdc00..=0xdfff).contains(&low) {
                        return Err(Invalid::Scalar);
                    }
                    0x1_0000 + ((high - 0xd800) << 10) + (low - 0xdc00)
                } else {
                    high
                };
                char::from_u32(scalar).ok_or(Invalid::Scalar)?
            }
            Some(n @ ('b' | 'o' | 'd' | 'x')) => {
                let (width, radix) = match n {
                    'b' => (8, 2),
                    'o' => (3, 8),
                    'd' => (3, 10),
                    _ => (2, 16),
                };
                let code = digits(&mut iter, n, width, radix)?;
                char::from(u8::try_from(code).map_err(|_| Invalid::ByteOverflow(n))?)
            }
            Some(other) => {
                out.push('\\');
                other
            }
        };
        out.push(scalar);
    }
    Ok(out)
}

pub fn encode_literal(input: &str, dialect: Dialect) -> String {
    if dialect == Dialect::Normal {
        return input.to_owned();
    }
    let escaped;
    let source = if dialect == Dialect::Regex {
        escaped = regex::escape(input);
        escaped.as_str()
    } else {
        input
    };
    let mut out = String::with_capacity(source.len());
    for c in source.chars() {
        match c {
            '\r' => out.push_str(r"\r"),
            '\n' => out.push_str(r"\n"),
            '\t' => out.push_str(r"\t"),
            '\0' => out.push_str(r"\x00"),
            '\\' if dialect == Dialect::Extended => out.push_str(r"\\"),
            other => out.push(other),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_actual_extended_syntax_in_decoded_unicode() {
        assert_eq!(
            decode(r"\n\r\t\0\\\b00100000\o101\d066\x43\u4E2D\uD83D\uDE82").unwrap(),
            "\n\r\t\0\\ ABC中🚂"
        );
        let literal = "some\\r\n中\t\0🚂\\";
        assert_eq!(
            decode(&encode_literal(literal, Dialect::Extended)).unwrap(),
            literal
        );
        assert_eq!(decode(r"\q").unwrap(), r"\q");
        assert_eq!(decode("tail\\").unwrap(), "tail\\");
        assert!(
            regex::Regex::new(&encode_literal(literal, Dialect::Regex))
                .unwrap()
                .is_match(literal)
        );
    }
    #[test]
    fn rejects_bad_digits_widths_and_unpaired_surrogates() {
        for s in [
            r"\b00000002",
            r"\o500",
            r"\d256",
            r"\xF",
            r"\uZZZZ",
            r"\uD800",
            r"\uD800\u1000",
            r"\uDC00",
        ] {
            assert!(decode(s).is_err(), "{s}");
        }
    }
}
