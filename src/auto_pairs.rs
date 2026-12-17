// SPDX-License-Identifier: MIT
//! Local typed-character pairing. Does not parse or execute markup.
use serde::{Deserialize, Serialize};
use unicode_width::UnicodeWidthChar;

pub(crate) const STANDARD: [(char, char); 5] =
    [('(', ')'), ('[', ']'), ('{', '}'), ('"', '"'), ('\'', '\'')];
const TAG_CONTEXT_BYTES: usize = 4096;
const TAG_NAME_BYTES: usize = 64;

#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct AutoPairs {
    pub standard: [bool; 5],
    pub custom: [[String; 2]; 3],
    pub markup: bool,
}

fn one_printable(text: &str) -> Option<char> {
    let mut chars = text.chars();
    let one = chars.next()?;
    (chars.next().is_none()
        && !one.is_control()
        && !one.is_whitespace()
        && one.width().is_some_and(|width| width > 0))
    .then_some(one)
}

impl AutoPairs {
    pub fn validate(&mut self) {
        for chars in self.custom.iter_mut().flatten() {
            if one_printable(chars).is_none() {
                chars.clear();
            }
        }
    }

    pub(crate) fn closing(
        &self,
        typed: char,
        before: &str,
        after: &str,
        language: &str,
    ) -> Option<String> {
        if self.markup && matches!(language, "html" | "xml") {
            if typed == '>' {
                return tag_name(before, language == "html").and_then(|name| {
                    let close = format!("</{name}>");
                    let existing = after.trim_start().get(..close.len()).is_some_and(|tail| {
                        if language == "html" {
                            tail.eq_ignore_ascii_case(&close)
                        } else {
                            tail == close
                        }
                    });
                    (!existing).then_some(close)
                });
            }
            if typed == '<' {
                // A configured angle-bracket pair must not compete with a
                // tag completion that needs the real final '>' input.
                return None;
            }
        }
        let left = before.chars().next_back();
        let right = after.chars().next();
        let empty_brackets = matches!(
            (left, right),
            (Some('('), Some(')')) | (Some('['), Some(']')) | (Some('{'), Some('}'))
        );
        if !(empty_brackets
            || (left.is_none_or(char::is_whitespace)
                && (right.is_none_or(char::is_whitespace)
                    || matches!(right, Some(')' | ']' | '}')))))
        {
            return None;
        }
        STANDARD
            .into_iter()
            .zip(self.standard)
            .find(|((open, _), enabled)| *enabled && *open == typed)
            .map(|((_, close), _)| close)
            .or_else(|| {
                self.custom.iter().find_map(|[open, close]| {
                    (one_printable(open) == Some(typed))
                        .then(|| one_printable(close))
                        .flatten()
                })
            })
            .map(|c| c.to_string())
    }
}

fn tag_name(before: &str, html: bool) -> Option<&str> {
    let mut start = before.len().saturating_sub(TAG_CONTEXT_BYTES);
    while !before.is_char_boundary(start) {
        start += 1;
    }
    let tail = &before[start..];
    if tail
        .rfind("<!--")
        .is_some_and(|open| tail.rfind("-->").is_none_or(|close| close < open))
        || tail
            .rfind("<![CDATA[")
            .is_some_and(|open| tail.rfind("]]>").is_none_or(|close| close < open))
    {
        return None;
    }
    let raw = tail.rsplit_once('<')?.1;
    if raw.trim_end().ends_with('/') || raw.trim_end().ends_with('=') {
        return None;
    }
    let mut chars = raw.char_indices();
    let (_, first) = chars.next()?;
    if !(first.is_alphabetic() || first == '_' || (!html && first == ':')) {
        return None;
    }
    let name_end = chars
        .find(|&(_, c)| !(c.is_alphanumeric() || matches!(c, '_' | ':' | '.' | '-')))
        .map_or(raw.len(), |(index, _)| index);
    if name_end > TAG_NAME_BYTES {
        return None;
    }
    let (name, attrs) = raw.split_at(name_end);
    if !attrs.is_empty() && !attrs.starts_with(char::is_whitespace) {
        return None;
    }
    let mut quote = None;
    for c in attrs.chars() {
        match quote {
            Some(q) if c == q => quote = None,
            Some(_) => {}
            None if matches!(c, '\'' | '"') => quote = Some(c),
            None if matches!(c, '<' | '>' | '?' | '!') => return None,
            None => {}
        }
    }
    quote.is_none().then_some(name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn follows_documented_pair_context_and_validates_custom_characters() {
        let mut pairs = AutoPairs {
            standard: [true; 5],
            custom: [
                ["「".into(), "」".into()],
                ["x".into(), "\t".into()],
                ["<<".into(), "»".into()],
            ],
            ..Default::default()
        };
        pairs.validate();
        assert_eq!(pairs.custom[1][1], "");
        assert_eq!(pairs.custom[2][0], "");
        for (left, right, typed, expected) in [
            ("(", ")", '"', Some("\"")),
            ("abc ", " xyz", '"', Some("\"")),
            ("[ ", "]", '"', Some("\"")),
            ("a ", ")", '"', Some("\"")),
            ("abc", " xyz", '"', None),
            ("abc ", "xyz", '"', None),
            ("abc", ")", '"', None),
            ("don", "t", '\'', None),
            ("　", "", '「', Some("」")),
            ("", "", '{', Some("}")),
        ] {
            assert_eq!(
                pairs.closing(typed, left, right, "text").as_deref(),
                expected
            );
        }
    }

    #[test]
    fn recognizes_complete_opening_tags_but_not_quotes_self_closers_or_comments() {
        let pairs = AutoPairs {
            markup: true,
            ..Default::default()
        };
        for (lang, before, after, expected) in [
            (
                "xml",
                "<ns:widget variant=\"a>b\"",
                "",
                Some("</ns:widget>"),
            ),
            ("html", "<hr", "", Some("</hr>")),
            ("xml", "<hr /", "", None),
            ("html", "<div title=\"abc", "z", None),
            ("html", "<!-- <div", "", None),
            ("html", "</div", "", None),
            ("html", "<div", "</div>", None),
            ("html", "<DIV", "</div>", None),
            ("xml", "<![CDATA[ <outer", "", None),
            ("javascript", "<div", "", None),
            ("html", "<div attr=", "", None),
        ] {
            assert_eq!(pairs.closing('>', before, after, lang).as_deref(), expected);
        }
    }
}
