// SPDX-License-Identifier: MIT
//! A bounded source highlighter, not a Markdown renderer. Preserve raw byte offsets,
//! and let code/comments/escaped characters shield their contents from inline rules.
use super::{Highlight, TokenKind, MAX_RANGES};

fn emit(out: &mut Vec<Highlight>, base: usize, start: usize, end: usize, kind: TokenKind) {
    if start < end && out.len() < MAX_RANGES {
        out.push(Highlight {
            range: base + start..base + end,
            kind,
        });
    }
}

fn run(bytes: &[u8], ch: u8) -> usize {
    bytes.iter().take_while(|&&c| c == ch).count()
}

fn prefix_end(s: &str) -> Option<usize> {
    let first = *s.as_bytes().first()?;
    if first == b'>' {
        return Some(1);
    }
    let n = if matches!(first, b'-' | b'+' | b'*') {
        1
    } else {
        let n = s.bytes().take(10).take_while(u8::is_ascii_digit).count();
        if !(1..=9).contains(&n) || !matches!(s.as_bytes().get(n), Some(b'.' | b')')) {
            return None;
        }
        n + 1
    };
    s.as_bytes()
        .get(n)
        .is_none_or(u8::is_ascii_whitespace)
        .then_some(n)
}

pub(super) fn scan(text: &str) -> Vec<Highlight> {
    let mut out = Vec::new();
    let mut base = 0;
    let mut fence = None;
    let mut comment = false;
    let mut lines = text.split_inclusive('\n').peekable();
    while let Some(raw) = lines.next() {
        if out.len() >= MAX_RANGES {
            break;
        }
        let line = raw.trim_end_matches(['\n', '\r']);
        let leading = line.bytes().take_while(|&b| b == b' ').count();
        let s = &line[leading..];
        if let Some((mark, min)) = fence {
            let len = run(s.as_bytes(), mark);
            if leading <= 3 && len >= min && s[len..].trim().is_empty() {
                emit(
                    &mut out,
                    base,
                    leading,
                    line.len(),
                    TokenKind::MarkdownFence,
                );
                fence = None;
            } else {
                emit(&mut out, base, 0, line.len(), TokenKind::String);
            }
        } else if !comment && leading <= 3 {
            let marker = s.as_bytes().first().copied().unwrap_or_default();
            if matches!(marker, b'`' | b'~') {
                let len = run(s.as_bytes(), marker);
                if len >= 3 && (marker != b'`' || !s[len..].contains('`')) {
                    emit(
                        &mut out,
                        base,
                        leading,
                        line.len(),
                        TokenKind::MarkdownFence,
                    );
                    fence = Some((marker, len));
                    base += raw.len();
                    continue;
                }
            }
            let hashes = run(s.as_bytes(), b'#');
            let setext = !s.is_empty()
                && !s.starts_with(['>', '<', '-'])
                && lines.peek().is_some_and(|next| {
                    let next = next.trim_end_matches(['\r', '\n', ' ', '\t']);
                    let indent = next.bytes().take_while(|&b| b == b' ').count();
                    let underline = &next[indent..];
                    indent <= 3
                        && !underline.is_empty()
                        && matches!(underline.as_bytes()[0], b'-' | b'=')
                        && run(underline.as_bytes(), underline.as_bytes()[0]) == underline.len()
                });
            if ((1..=6).contains(&hashes)
                && s.as_bytes().get(hashes).is_none_or(u8::is_ascii_whitespace))
                || setext
            {
                emit(
                    &mut out,
                    base,
                    leading,
                    line.len(),
                    TokenKind::MarkdownHeading,
                );
                if let Some(underline) = setext.then(|| lines.next()).flatten() {
                    base += raw.len();
                    let end = underline.trim_end_matches(['\n', '\r']).len();
                    emit(&mut out, base, 0, end, TokenKind::MarkdownHeading);
                    base += underline.len();
                    continue;
                }
            } else if matches!(marker, b'-' | b'_' | b'*')
                && s.bytes()
                    .filter(|b| !b.is_ascii_whitespace())
                    .all(|b| b == marker)
                && s.bytes().filter(|&b| b == marker).take(3).count() == 3
            {
                emit(
                    &mut out,
                    base,
                    leading,
                    line.len(),
                    TokenKind::MarkdownMarker,
                );
            } else {
                let mut start = leading;
                while let Some(n) = prefix_end(&line[start..]) {
                    let quote = line.as_bytes()[start] == b'>';
                    emit(&mut out, base, start, start + n, TokenKind::MarkdownMarker);
                    start += n;
                    start += line[start..]
                        .bytes()
                        .take_while(u8::is_ascii_whitespace)
                        .count();
                    if !quote {
                        break;
                    }
                }
                if start > leading
                    && matches!(
                        line.as_bytes().get(start..start + 3),
                        Some(b"[ ]" | b"[x]" | b"[X]")
                    )
                {
                    emit(&mut out, base, start, start + 3, TokenKind::MarkdownMarker);
                    start += 3;
                }
                inline(line, base, start, &mut comment, &mut out);
            }
        } else if leading >= 4 && !comment {
            emit(&mut out, base, leading, line.len(), TokenKind::String);
        } else {
            inline(line, base, 0, &mut comment, &mut out);
        }
        base += raw.len();
    }
    out
}

// Look ahead only on the current line, bounded per construct. A huge unfinished
// link/marker never causes a document-wide or repeatedly unbounded search.
const LOOKAHEAD: usize = 768;

fn limit(s: &str, start: usize) -> usize {
    let mut end = s.len().min(start.saturating_add(LOOKAHEAD));
    while !s.is_char_boundary(end) {
        end -= 1;
    }
    end
}

fn closer(s: &str, start: usize, delimiter: &str) -> Option<usize> {
    let end = limit(s, start);
    let mut cursor = start;
    while let Some(off) = s[cursor..end].find(delimiter) {
        let i = cursor + off;
        let slash_count = s[start..i]
            .bytes()
            .rev()
            .take_while(|&b| b == b'\\')
            .count();
        if slash_count % 2 == 0 {
            return Some(i);
        }
        cursor = i + delimiter.len();
    }
    None
}

fn link(s: &str, label: usize) -> Option<(usize, usize)> {
    let end = closer(s, label + 1, "]")? + 1;
    let next = *s.as_bytes().get(end)?;
    match next {
        b'[' => Some((end, closer(s, end + 1, "]")? + 1)),
        b'(' => {
            let mut depth = 1;
            let mut skip = false;
            for (i, ch) in s[end + 1..limit(s, end + 1)].char_indices() {
                if skip {
                    skip = false;
                } else if ch == '\\' {
                    skip = true;
                } else if ch == '(' {
                    depth += 1;
                } else if ch == ')' {
                    depth -= 1;
                    if depth == 0 {
                        return Some((end, end + i + 2));
                    }
                }
            }
            None
        }
        b':' if label == 0 => Some((end, s.len())),
        _ => None,
    }
}

fn html_end(s: &str, i: usize) -> Option<(usize, bool)> {
    let b = s.as_bytes();
    let next = i + 1 + usize::from(b.get(i + 1) == Some(&b'/'));
    if !b.get(next).is_some_and(u8::is_ascii_alphabetic) {
        return None;
    }
    let mut quote = None;
    for (off, ch) in s[next..limit(s, next)].char_indices() {
        if let Some(q) = quote {
            if ch == q {
                quote = None;
            }
        } else if matches!(ch, '\'' | '"') {
            quote = Some(ch);
        } else if ch == '<' {
            return None;
        } else if ch == '>' {
            let end = next + off;
            let value = &s[i + 1..end];
            let is_link = !value.contains(char::is_whitespace)
                && (value.starts_with("https://")
                    || value.starts_with("http://")
                    || value.contains('@'));
            return Some((end + 1, is_link));
        }
    }
    None
}

fn emphasis(s: &str, i: usize) -> Option<(usize, TokenKind)> {
    let marker = s.as_bytes()[i];
    let count = run(&s.as_bytes()[i..], marker).min(if marker == b'~' { 2 } else { 3 });
    let prev = s[..i].chars().next_back();
    let first = s[i + count..].chars().next()?;
    if first.is_whitespace()
        || (marker == b'~' && count != 2)
        || (marker == b'_' && prev.is_some_and(char::is_alphanumeric))
    {
        return None;
    }
    let delimiter = &s[i..i + count];
    let mut start = i + count;
    let cap = limit(s, start);
    while start < cap {
        let end = closer(&s[..cap], start, delimiter)?;
        if end > i + count
            && !s[..end].chars().next_back().unwrap_or(' ').is_whitespace()
            && !(marker == b'_'
                && s[end + count..]
                    .chars()
                    .next()
                    .is_some_and(char::is_alphanumeric))
        {
            let kind = match (marker, count) {
                (b'~', _) => TokenKind::MarkdownStrike,
                (_, 3) => TokenKind::MarkdownStrongEmphasis,
                (_, 2) => TokenKind::MarkdownStrong,
                _ => TokenKind::MarkdownEmphasis,
            };
            return Some((end + count, kind));
        }
        start = end + count;
    }
    None
}

fn inline(s: &str, base: usize, mut i: usize, comment: &mut bool, out: &mut Vec<Highlight>) {
    let bytes = s.as_bytes();
    while i < s.len() && out.len() < MAX_RANGES {
        if *comment || bytes[i..].starts_with(b"<!--") {
            let start = if *comment { i } else { i + 4 };
            let end = s[start..].find("-->").map(|n| start + n + 3);
            *comment = end.is_none();
            let end = end.unwrap_or(s.len());
            emit(out, base, i, end, TokenKind::Comment);
            i = end;
            continue;
        }
        let ch = s[i..].chars().next().unwrap();
        if ch == '\\' && bytes.get(i + 1).is_some_and(u8::is_ascii_punctuation) {
            i += 2;
            continue;
        }
        let found = match ch {
            '`' => {
                let n = run(&bytes[i..], b'`');
                let window = &s[i + n..limit(s, i + n)];
                let mut end = None;
                let mut pos = 0;
                while let Some(next) = window[pos..].find('`') {
                    pos += next;
                    let width = run(&window.as_bytes()[pos..], b'`');
                    if width == n && pos > 0 {
                        end = Some((i + n + pos + n, TokenKind::String));
                        break;
                    }
                    pos += width;
                }
                if end.is_none() {
                    i += n;
                    continue;
                }
                end
            }
            '[' | '!' if ch == '[' || bytes.get(i + 1) == Some(&b'[') => {
                if let Some((label, end)) = link(s, i + usize::from(ch == '!')) {
                    emit(out, base, i, label, TokenKind::MarkdownLink);
                    emit(out, base, label, end, TokenKind::MarkdownDestination);
                    i = end;
                    continue;
                }
                None
            }
            '<' => html_end(s, i).map(|(end, link)| {
                (
                    end,
                    if link {
                        TokenKind::MarkdownDestination
                    } else {
                        TokenKind::Markup
                    },
                )
            }),
            '*' | '_' | '~' => {
                let found = emphasis(s, i);
                if found.is_none() {
                    i += run(&bytes[i..], bytes[i]);
                    continue;
                }
                found
            }
            _ => None,
        };
        if let Some((end, kind)) = found {
            emit(out, base, i, end, kind);
            i = end;
        } else {
            i += ch.len_utf8();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn highlights_meaning_not_ordinary_numbers_and_embedded_markers() {
        use TokenKind::*;
        let source = "# 中文标题\r\nA [链接](docs/(draft).md) and ![图](a.png) with **粗体** / *斜体* / ***都有*** / ~~删掉~~.\n> 引用\n12. [x] done\nReport 2026 + a_b_c + \\*escaped\\*. <p title=\">\">字</p>\n<!-- 注释\n# still ignored -->\n~~~rust\n## not a heading\n~~~\n`<hi> **x**` <https://example.test>\n下一节\n===\n---\n";
        let pieces = scan(source)
            .into_iter()
            .map(|h| (h.kind, &source[h.range]))
            .collect::<Vec<_>>();
        assert_eq!(
            pieces,
            [
                (MarkdownHeading, "# 中文标题"),
                (MarkdownLink, "[链接]"),
                (MarkdownDestination, "(docs/(draft).md)"),
                (MarkdownLink, "![图]"),
                (MarkdownDestination, "(a.png)"),
                (MarkdownStrong, "**粗体**"),
                (MarkdownEmphasis, "*斜体*"),
                (MarkdownStrongEmphasis, "***都有***"),
                (MarkdownStrike, "~~删掉~~"),
                (MarkdownMarker, ">"),
                (MarkdownMarker, "12."),
                (MarkdownMarker, "[x]"),
                (Markup, "<p title=\">\">"),
                (Markup, "</p>"),
                (Comment, "<!-- 注释"),
                (Comment, "# still ignored -->"),
                (MarkdownFence, "~~~rust"),
                (String, "## not a heading"),
                (MarkdownFence, "~~~"),
                (String, "`<hi> **x**`"),
                (MarkdownDestination, "<https://example.test>"),
                (MarkdownHeading, "下一节"),
                (MarkdownHeading, "==="),
                (MarkdownMarker, "---"),
            ]
        );
    }

    #[test]
    fn incomplete_and_multibyte_inputs_are_safe_and_ranges_remain_ordered() {
        for s in [
            "##wat\n    <a>",
            "~~~~\n# plain\n~~~\n# still code",
            "[broken](字",
            "x".repeat(768).as_str(),
        ] {
            assert!(scan(s).iter().all(|r| s.get(r.range.clone()).is_some()));
        }
        let s = "[字".repeat(8000);
        let ranges = scan(&s);
        assert!(ranges
            .windows(2)
            .all(|w| w[0].range.end <= w[1].range.start));
    }
}
