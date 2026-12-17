//! UI-independent editing commands, suitable for key bindings and macro replay.
use notepadcp_core::{Document, Movement};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet},
    ops::Range,
    time::{SystemTime, UNIX_EPOCH},
};
use unicode_segmentation::UnicodeSegmentation;
use unicode_width::UnicodeWidthStr;

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub enum Edit {
    Column(crate::column::Column),
    Insert(String),
    InsertPair { typed: char, close: String },
    Backspace,
    Delete,
    WordBack,
    WordDelete,
    Newline,
    Tab,
    Unindent,
    Upper,
    Lower,
    TitleCase,
    SwapCase,
    SortAsc,
    SortDesc,
    ReverseLines,
    RemoveDuplicates,
    RemoveEmpty,
    TrimEnd,
    TrimStart,
    TrimBoth,
    JoinLines,
    Duplicate,
    DeleteLine,
    MoveUp,
    MoveDown,
    ToggleComment,
    BlockComment,
    SpacesToTabs,
    TabsToSpaces,
    InsertStamp,
    SelectAll,
    SelectLine,
    GoLeft,
    GoRight,
    GoUp,
    GoDown,
    GoHome,
    GoEnd,
    GoWordLeft,
    GoWordRight,
    GoStart,
    GoEndDoc,
    SelectLeft,
    SelectRight,
    SelectUp,
    SelectDown,
    SelectHome,
    SelectEnd,
    SelectWordLeft,
    SelectWordRight,
    SelectStart,
    SelectEndDoc,
    MatchBrace,
    DeleteBookmarked,
    KeepBookmarked,
    InvertBookmarks,
}
impl Edit {
    pub fn mutates(&self) -> bool {
        !matches!(
            self,
            Self::SelectAll
                | Self::SelectLine
                | Self::GoLeft
                | Self::GoRight
                | Self::GoUp
                | Self::GoDown
                | Self::GoHome
                | Self::GoEnd
                | Self::GoWordLeft
                | Self::GoWordRight
                | Self::GoStart
                | Self::GoEndDoc
                | Self::SelectLeft
                | Self::SelectRight
                | Self::SelectUp
                | Self::SelectDown
                | Self::SelectHome
                | Self::SelectEnd
                | Self::SelectWordLeft
                | Self::SelectWordRight
                | Self::SelectStart
                | Self::SelectEndDoc
                | Self::MatchBrace
        )
    }
    pub fn apply(&self, doc: &mut Document, language: &str) {
        use Edit::*;
        use Movement::*;
        let step = match self {
            GoLeft | SelectLeft => Some(Left),
            GoRight | SelectRight => Some(Right),
            GoUp | SelectUp => Some(Up),
            GoDown | SelectDown => Some(Down),
            GoHome | SelectHome => Some(LineStart),
            GoEnd | SelectEnd => Some(LineEnd),
            GoWordLeft | SelectWordLeft => Some(WordLeft),
            GoWordRight | SelectWordRight => Some(WordRight),
            GoStart | SelectStart => Some(DocumentStart),
            GoEndDoc | SelectEndDoc => Some(DocumentEnd),
            _ => None,
        };
        if let Some(movement) = step {
            doc.move_cursor(
                movement,
                matches!(
                    self,
                    SelectLeft
                        | SelectRight
                        | SelectUp
                        | SelectDown
                        | SelectHome
                        | SelectEnd
                        | SelectWordLeft
                        | SelectWordRight
                        | SelectStart
                        | SelectEndDoc
                ),
            );
            return;
        }
        match self {
            Column(config) => {
                config.apply(doc);
            }
            Insert(s) => doc.insert(s),
            InsertPair { typed, close } if !close.is_empty() && close.len() <= 80 => {
                let range = doc.selection();
                let text = format!("{typed}{close}");
                let _ = doc.replace_range_with_caret(range, &text, typed.len_utf8());
            }
            InsertPair { .. } => {}
            Backspace => doc.backspace(),
            Delete => doc.delete_forward(),
            WordBack | WordDelete => {
                let range = doc.selection();
                if range.is_empty() {
                    let pos = doc.cursor();
                    // Use exactly the same Unicode word boundaries as caret movement.
                    let target = if matches!(self, WordBack) {
                        doc.text()
                            .split_word_bound_indices()
                            .take_while(|(i, _)| *i < pos)
                            .filter(|(_, s)| word(s))
                            .last()
                            .map_or(0, |(i, _)| i)
                    } else {
                        doc.text()
                            .split_word_bound_indices()
                            .find(|(i, s)| *i > pos && word(s))
                            .map_or(doc.text().len(), |(i, _)| i)
                    };
                    let _ = doc.replace_range(pos.min(target)..pos.max(target), "");
                } else {
                    let _ = doc.replace_range(range, "");
                }
            }
            Newline => doc.newline(),
            Tab => doc.indent(),
            Unindent => doc.unindent(),
            Upper | Lower | TitleCase | SwapCase => {
                let range = if doc.selection().is_empty() {
                    doc.word_range(doc.cursor())
                } else {
                    doc.selection()
                };
                let text = &doc.text()[range.clone()];
                let new = match self {
                    Upper => text.to_uppercase(),
                    Lower => text.to_lowercase(),
                    SwapCase => text
                        .chars()
                        .flat_map(|c| {
                            if c.is_uppercase() {
                                c.to_lowercase().collect::<Vec<_>>()
                            } else {
                                c.to_uppercase().collect()
                            }
                        })
                        .collect(),
                    _ => text
                        .split_word_bounds()
                        .map(|s| {
                            let mut chars = s.chars();
                            chars.next().map_or_else(String::new, |c| {
                                c.to_uppercase().to_string() + &chars.as_str().to_lowercase()
                            })
                        })
                        .collect(),
                };
                replace(doc, range, new, !doc.selection().is_empty());
            }
            SortAsc => doc.sort_lines(false),
            SortDesc => doc.sort_lines(true),
            ReverseLines | RemoveDuplicates | RemoveEmpty | TrimEnd | TrimStart | TrimBoth
            | JoinLines => {
                let selected = !doc.selection().is_empty();
                let rows = if !selected && matches!(self, JoinLines) {
                    let line = doc.line_index(doc.cursor());
                    line..(line + 2).min(doc.line_count())
                } else {
                    rows(doc, true)
                };
                let mut bodies: Vec<_> = rows.clone().map(|i| doc.line(i)).collect();
                let mut seen = BTreeSet::new();
                match self {
                    ReverseLines => bodies.reverse(),
                    RemoveDuplicates => bodies.retain(|s| seen.insert(*s)),
                    RemoveEmpty => bodies.retain(|s| !s.trim().is_empty()),
                    TrimStart => bodies.iter_mut().for_each(|s| *s = s.trim_start()),
                    TrimEnd => bodies.iter_mut().for_each(|s| *s = s.trim_end()),
                    TrimBoth => bodies.iter_mut().for_each(|s| *s = s.trim()),
                    JoinLines => {
                        let n = bodies.len();
                        if n < 2 {
                            return;
                        }
                        for (i, s) in bodies.iter_mut().enumerate() {
                            if i > 0 {
                                *s = s.trim_start();
                            }
                            if i + 1 < n {
                                *s = s.trim_end();
                            }
                        }
                        let joined = bodies
                            .iter()
                            .filter(|s| !s.is_empty())
                            .copied()
                            .collect::<Vec<_>>()
                            .join(" ");
                        let start = doc.line_start(rows.start);
                        let end = doc.line_end(rows.end - 1);
                        replace(doc, start..end, joined, selected);
                        return;
                    }
                    _ => {}
                }
                let (affected, out) = build_rows(doc, rows, &bodies);
                replace(doc, affected, out, selected);
            }
            Duplicate => {
                if doc.selection().is_empty() {
                    doc.duplicate_lines();
                } else {
                    let s = doc.selected_text().to_owned();
                    let at = doc.selection().end;
                    let _ = doc.replace_range(at..at, &s);
                }
            }
            DeleteLine => doc.delete_lines(),
            MoveUp => doc.move_lines(true),
            MoveDown => doc.move_lines(false),
            ToggleComment => toggle_comment(doc, language),
            BlockComment => block_comment(doc, language),
            SpacesToTabs | TabsToSpaces => {
                let range = if doc.selection().is_empty() {
                    0..doc.text().len()
                } else {
                    doc.selection()
                };
                let origin = range.start;
                let line_base = doc.line_start(doc.line_index(origin));
                let width = doc.tab_width().clamp(1, 32);
                let mut col = 0;
                for g in doc.text()[line_base..origin].graphemes(true) {
                    col += if g == "\t" {
                        width - col % width
                    } else {
                        UnicodeWidthStr::width(g)
                    };
                }
                let out = convert_tabs(
                    &doc.text()[range.clone()],
                    col,
                    width,
                    matches!(self, SpacesToTabs),
                );
                replace(doc, range, out, !doc.selection().is_empty());
            }
            InsertStamp => doc.insert(&stamp(SystemTime::now())),
            SelectAll => {
                let _ = doc.set_selection(0, doc.text().len());
            }
            SelectLine => {
                let i = doc.line_index(doc.cursor());
                let _ = doc.set_selection(doc.line_start(i), doc.line_start(i + 1));
            }
            MatchBrace => {
                if let Some((a, b)) = brace_pair(doc) {
                    let p = doc.cursor();
                    let t = if p == a || (p == a + 1 && p != b) {
                        b
                    } else {
                        a
                    };
                    let _ = doc.set_selection(t, t);
                }
            }
            DeleteBookmarked | KeepBookmarked => {
                let rows = rows_for_file(doc);
                let keep = matches!(self, KeepBookmarked);
                let bodies: Vec<_> = rows
                    .clone()
                    .filter(|i| doc.bookmarks().contains(i) == keep)
                    .map(|i| doc.line(i))
                    .collect();
                let (affected, out) = build_rows(doc, rows, &bodies);
                replace(doc, affected, out, false);
            }
            InvertBookmarks => {
                for i in 0..doc.line_count() {
                    doc.toggle_bookmark(i);
                }
            }
            _ => {}
        }
    }
}

fn word(s: &str) -> bool {
    s.chars().any(|c| c.is_alphanumeric() || c == '_')
}
fn rows_for_file(doc: &Document) -> Range<usize> {
    let n = doc.line_count();
    0..if n > 1 && doc.line(n - 1).is_empty() && doc.text().ends_with(['\r', '\n']) {
        n - 1
    } else {
        n
    }
}
fn rows(doc: &Document, file_if_empty: bool) -> Range<usize> {
    let r = doc.selection();
    if r.is_empty() && file_if_empty {
        return rows_for_file(doc);
    }
    let a = doc.line_index(r.start);
    let b = doc.line_index(r.end);
    a..if b > a && r.end == doc.line_start(b) {
        b
    } else {
        b + 1
    }
}
fn replace(doc: &mut Document, r: Range<usize>, s: String, select: bool) {
    if doc.text()[r.clone()] == s {
        return;
    }
    let start = r.start;
    let len = s.len();
    let reversed = doc.anchor() > doc.cursor();
    if doc.replace_range(r, &s).is_ok() && select {
        let _ = if reversed {
            doc.set_selection(start + len, start)
        } else {
            doc.set_selection(start, start + len)
        };
    }
}
fn build_rows(doc: &Document, r: Range<usize>, bodies: &[&str]) -> (Range<usize>, String) {
    if r.is_empty() {
        return (0..0, String::new());
    }
    let mut out = String::new();
    for (i, body) in bodies.iter().enumerate() {
        out.push_str(body);
        if i + 1 < bodies.len() {
            let original = r.start + i;
            out.push_str(&doc.text()[doc.line_end(original)..doc.line_start(original + 1)]);
        }
    }
    if !bodies.is_empty() {
        let last = r.end - 1;
        out.push_str(&doc.text()[doc.line_end(last)..doc.line_start(last + 1)]);
    }
    (doc.line_start(r.start)..doc.line_start(r.end), out)
}

fn delimiters(language: &str) -> (Option<&'static str>, Option<(&'static str, &'static str)>) {
    match language {
        "rust" | "c" | "cpp" | "c++" | "javascript" | "typescript" | "js" | "ts" | "java"
        | "csharp" | "cs" | "go" | "jsonc" => (Some("//"), Some(("/*", "*/"))),
        "python" | "python3" | "py" | "shell" | "sh" | "bash" | "yaml" | "toml" | "ruby" => {
            (Some("#"), None)
        }
        "powershell" => (Some("#"), Some(("<#", "#>"))),
        "sql" | "lua" => (
            Some("--"),
            Some(if language == "lua" {
                ("--[[", "]]")
            } else {
                ("/*", "*/")
            }),
        ),
        "html" | "xml" | "markdown" | "md" => (None, Some(("<!--", "-->"))),
        "css" => (None, Some(("/*", "*/"))),
        "ini" => (Some(";"), None),
        _ => (None, None),
    }
}
fn toggle_comment(doc: &mut Document, language: &str) {
    let (prefix, block) = delimiters(language);
    let Some(prefix) = prefix else {
        if block.is_some() {
            block_comment(doc, language);
        }
        return;
    };
    let r = rows(doc, false);
    let remove = r
        .clone()
        .filter_map(|i| {
            let s = doc.line(i).trim_start();
            (!s.is_empty()).then_some(s)
        })
        .all(|s| s.starts_with(prefix));
    let mut out = String::new();
    for i in r.clone() {
        let line = doc.line(i);
        let content = line.trim_start();
        let offset = line.len() - content.len();
        out.push_str(&line[..offset]);
        if !content.is_empty() {
            if remove {
                let stripped = content.strip_prefix(prefix).unwrap_or(content);
                out.push_str(stripped.strip_prefix(' ').unwrap_or(stripped));
            } else {
                out.push_str(prefix);
                out.push(' ');
                out.push_str(content);
            }
        }
        out.push_str(&doc.text()[doc.line_end(i)..doc.line_start(i + 1)]);
    }
    replace(
        doc,
        doc.line_start(r.start)..doc.line_start(r.end),
        out,
        !doc.selection().is_empty(),
    );
}
fn block_comment(doc: &mut Document, language: &str) {
    let (_, block) = delimiters(language);
    let Some((open, close)) = block else {
        return;
    };
    let range = if doc.selection().is_empty() {
        let i = doc.line_index(doc.cursor());
        doc.line_start(i)..doc.line_end(i)
    } else {
        doc.selection()
    };
    let body = &doc.text()[range.clone()];
    let out = if let Some(inner) = body.strip_prefix(open).and_then(|s| s.strip_suffix(close)) {
        inner.to_owned()
    } else {
        format!("{open}{body}{close}")
    };
    replace(doc, range, out, true);
}
fn convert_tabs(text: &str, mut col: usize, tab: usize, to_tabs: bool) -> String {
    let mut out = String::new();
    let mut iter = text.graphemes(true).peekable();
    while let Some(g) = iter.next() {
        if g.contains(['\r', '\n']) {
            out.push_str(g);
            col = 0;
        } else if g == "\t" {
            let len = tab - col % tab;
            if to_tabs {
                out.push('\t');
            } else {
                out.extend(std::iter::repeat_n(' ', len));
            }
            col += len;
        } else if to_tabs && g == " " {
            let mut n = 1;
            while iter.peek() == Some(&" ") {
                iter.next();
                n += 1;
            }
            while n > 0 {
                let stop = tab - col % tab;
                if stop <= n && stop > 1 {
                    out.push('\t');
                    col += stop;
                    n -= stop;
                } else {
                    out.push(' ');
                    col += 1;
                    n -= 1;
                }
            }
        } else {
            out.push_str(g);
            col += UnicodeWidthStr::width(g);
        }
    }
    out
}
pub fn bookmarked_text(doc: &Document) -> String {
    doc.bookmarks()
        .iter()
        .map(|&i| doc.line(i))
        .collect::<Vec<_>>()
        .join(doc.eol().as_str())
}

fn stamp(t: SystemTime) -> String {
    let s = t.duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs());
    let z = (s / 86400) as i64 + 719468;
    let era = z / 146097;
    let doe = z - era * 146097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = mp + if mp < 10 { 3 } else { -9 };
    let year = y + i64::from(month <= 2);
    format!(
        "{year:04}-{month:02}-{day:02} {:02}:{:02}:{:02} UTC",
        s / 3600 % 24,
        s / 60 % 60,
        s % 60
    )
}

fn brace_pairs(doc: &Document) -> Vec<(usize, usize)> {
    let text = doc.text();
    let extension = doc
        .path()
        .and_then(|p| p.extension())
        .and_then(|s| s.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    let hash = matches!(
        extension.as_str(),
        "py" | "pyi" | "sh" | "zsh" | "bash" | "yaml" | "yml" | "toml" | "rb" | "ps1"
    );
    let sql = matches!(extension.as_str(), "sql" | "lua");
    let rust = extension == "rs" || (extension.is_empty() && text.contains("fn "));
    let mut stack = Vec::new();
    let mut pairs = Vec::new();
    let mut i = 0;
    if text.len() > 16 * 1024 * 1024 {
        return pairs;
    }
    while i < text.len() {
        let rest = &text[i..];
        if let Some((start, end)) = [
            ("<!--", "-->"),
            ("/*", "*/"),
            ("\"\"\"", "\"\"\""),
            ("'''", "'''"),
        ]
        .into_iter()
        .find(|(start, _)| rest.starts_with(start))
        {
            i += rest[start.len()..]
                .find(end)
                .map_or(rest.len(), |n| start.len() + n + end.len());
            continue;
        }
        if rest.starts_with("//")
            || (hash && rest.starts_with('#'))
            || (sql && rest.starts_with("--"))
        {
            i += rest.find(['\r', '\n']).unwrap_or(rest.len());
            continue;
        }
        let c = rest.chars().next().unwrap();
        match c {
            '\'' | '"' | '`' => {
                // Rust lifetime labels are not string quotes.
                if rust && c == '\'' {
                    let after = &rest[1..];
                    let lifetime = after
                        .chars()
                        .take_while(|&c| c.is_alphanumeric() || c == '_')
                        .map(char::len_utf8)
                        .sum::<usize>();
                    if lifetime > 0 && !after[lifetime..].starts_with('\'') {
                        i += 1 + lifetime;
                        continue;
                    }
                }
                i += c.len_utf8();
                while i < text.len() {
                    let next = text[i..].chars().next().unwrap();
                    if next == '\n' && c != '`' {
                        break;
                    }
                    i += next.len_utf8();
                    if next == c {
                        break;
                    }
                    if next == '\\' {
                        i += text[i..].chars().next().map_or(0, char::len_utf8);
                    }
                }
                continue;
            }
            '(' | '[' | '{' => {
                if stack.len() < 16_384 {
                    stack.push((c, i));
                } else {
                    return pairs;
                }
            }
            ')' | ']' | '}' => {
                let expected = match c {
                    ')' => '(',
                    ']' => '[',
                    _ => '{',
                };
                if let Some((ch, a)) = stack.pop()
                    && ch == expected
                {
                    pairs.push((a, i));
                }
                if pairs.len() >= 100_000 {
                    return pairs;
                }
            }
            _ => {}
        }
        i += c.len_utf8();
    }
    pairs
}
pub fn brace_pair(doc: &Document) -> Option<(usize, usize)> {
    let p = doc.cursor();
    let pairs = brace_pairs(doc);
    for c in [Some(p), p.checked_sub(1)].into_iter().flatten() {
        if let Some(&pair) = pairs.iter().find(|&&(a, b)| a == c || b == c) {
            return Some(pair);
        }
    }
    None
}
fn indentation(line: &str, tab: usize) -> usize {
    let mut col = 0;
    for c in line.chars() {
        match c {
            ' ' => col += 1,
            '\t' => col += tab - col % tab,
            _ => break,
        }
    }
    col
}
fn fold_add(result: &mut BTreeMap<usize, usize>, start: usize, end: usize) {
    if end > start {
        result
            .entry(start)
            .and_modify(|line| *line = (*line).max(end))
            .or_insert(end);
    }
}
pub fn folded_regions(doc: &Document) -> BTreeMap<usize, usize> {
    let mut result = BTreeMap::new();
    if doc.line_count() > 200_000 || doc.text().len() > 16 * 1024 * 1024 {
        return result;
    }
    let extension = doc
        .path()
        .and_then(|p| p.extension())
        .and_then(|s| s.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    let markdown = matches!(extension.as_str(), "md" | "markdown" | "mdx")
        || (extension.is_empty() && doc.text().lines().any(|l| l.starts_with("# ")));
    if !markdown {
        for (a, b) in brace_pairs(doc) {
            fold_add(&mut result, doc.line_index(a), doc.line_index(b));
        }
    }
    if markdown {
        let mut headers: Vec<(usize, usize)> = Vec::new();
        let mut fence = None;
        for i in 0..doc.line_count() {
            let line = doc.line(i).trim_start();
            if line.starts_with("```") || line.starts_with("~~~") {
                let ch = line.as_bytes()[0];
                if let Some((prev, a)) = fence {
                    if ch == prev {
                        fold_add(&mut result, a, i);
                        fence = None;
                    }
                } else {
                    fence = Some((ch, i));
                }
                continue;
            }
            if fence.is_some() {
                continue;
            }
            let hashes = line.bytes().take_while(|&x| x == b'#').count();
            if !(1..=6).contains(&hashes) || !line[hashes..].starts_with(' ') {
                continue;
            }
            while headers.last().is_some_and(|&(level, _)| level >= hashes) {
                let (_, a) = headers.pop().unwrap();
                fold_add(&mut result, a, i.saturating_sub(1));
            }
            headers.push((hashes, i));
        }
        for (_, a) in headers {
            fold_add(&mut result, a, doc.line_count() - 1);
        }
    }
    let python = matches!(extension.as_str(), "py" | "pyi")
        || (extension.is_empty()
            && doc.text().lines().any(|l| {
                let l = l.trim_start();
                (l.starts_with("def ") || l.starts_with("class ") || l.starts_with("async def "))
                    && l.trim_end().ends_with(':')
            }));
    if python {
        let mut stack: Vec<(usize, usize)> = Vec::new();
        let mut previous = None;
        let mut last = 0;
        for i in 0..doc.line_count() {
            let line = doc.line(i);
            if line.trim().is_empty() || line.trim_start().starts_with('#') {
                continue;
            }
            let indent = indentation(line, doc.tab_width().clamp(1, 32));
            while stack.last().is_some_and(|&(level, _)| level >= indent) {
                let (_, start) = stack.pop().unwrap();
                fold_add(&mut result, start, last);
            }
            if let Some((prev, start, true)) = previous
                && indent > prev
            {
                stack.push((prev, start));
            }
            previous = Some((
                indent,
                i,
                line.split('#')
                    .next()
                    .unwrap_or(line)
                    .trim_end()
                    .ends_with(':'),
            ));
            last = i;
        }
        for (_, start) in stack {
            fold_add(&mut result, start, last);
        }
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn transforms_preserve_eol_and_undo() {
        let mut d = Document::from_text("head\r\n  a  \r\n  b  \r\nlast\r\n");
        d.set_selection(d.line_start(1), d.line_start(3)).unwrap();
        Edit::TrimBoth.apply(&mut d, "");
        assert_eq!(d.text(), "head\r\na\r\nb\r\nlast\r\n");
        assert!(d.undo());
        assert_eq!(d.text(), "head\r\n  a  \r\n  b  \r\nlast\r\n");
        assert!(!d.undo());
        Edit::ReverseLines.apply(&mut d, "");
        assert_eq!(d.text(), "head\r\n  b  \r\n  a  \r\nlast\r\n");
    }
    #[test]
    fn dedupe_bookmarks_and_tab_stops() {
        let mut d = Document::from_text("a\nb\na\n\n");
        Edit::RemoveDuplicates.apply(&mut d, "");
        Edit::RemoveEmpty.apply(&mut d, "");
        assert_eq!(d.text(), "a\nb\n");
        d.toggle_bookmark(1);
        assert_eq!(bookmarked_text(&d), "b");
        Edit::KeepBookmarked.apply(&mut d, "");
        assert_eq!(d.text(), "b\n");
        assert!(d.undo());
        assert_eq!(bookmarked_text(&d), "b");
        let mut d = Document::from_text("中  X\r\n");
        d.set_tab_width(4);
        Edit::SpacesToTabs.apply(&mut d, "");
        assert_eq!(d.text(), "中\tX\r\n");
        Edit::TabsToSpaces.apply(&mut d, "");
        assert_eq!(d.text(), "中  X\r\n");
    }
    #[test]
    fn comment_commands_and_unicode_case() {
        let mut d = Document::from_text("  hé\r\n  ß\r\n");
        Edit::SelectAll.apply(&mut d, "rust");
        Edit::ToggleComment.apply(&mut d, "rust");
        assert_eq!(d.text(), "  // hé\r\n  // ß\r\n");
        Edit::ToggleComment.apply(&mut d, "rust");
        assert_eq!(d.text(), "  hé\r\n  ß\r\n");
        Edit::Upper.apply(&mut d, "rust");
        assert_eq!(d.text(), "  HÉ\r\n  SS\r\n");
        let mut d = Document::from_text("中文");
        Edit::BlockComment.apply(&mut d, "html");
        assert_eq!(d.text(), "<!--中文-->");
        Edit::BlockComment.apply(&mut d, "html");
        assert_eq!(d.text(), "中文");
    }
    #[test]
    fn lexical_braces_and_fold_styles() {
        let mut d = Document::from_text("fn a<'a>() {\n  let x = \"}\"; // }\n}\n");
        let p = d.text().find('{').unwrap();
        d.set_selection(p, p).unwrap();
        assert_eq!(brace_pair(&d), Some((p, d.line_start(2))));
        assert_eq!(folded_regions(&d).get(&0), Some(&2));
        Edit::MatchBrace.apply(&mut d, "rust");
        assert_eq!(d.cursor(), d.line_start(2));
        let py = Document::from_text("def test():\n  if True:\n    pass\n  pass\nprint()\n");
        assert_eq!(folded_regions(&py), BTreeMap::from([(0, 3), (1, 2)]));
        let md = Document::from_text("# Main\nbody\n## Child\nchild\n# Next\nbody");
        assert_eq!(
            folded_regions(&md),
            BTreeMap::from([(0, 3), (2, 3), (4, 5)])
        );
    }
    #[test]
    fn serialization_and_stamp() {
        let edit = Edit::Insert("你好".into());
        assert_eq!(
            edit,
            serde_json::from_str(&serde_json::to_string(&edit).unwrap()).unwrap()
        );
        assert_eq!(stamp(UNIX_EPOCH), "1970-01-01 00:00:00 UTC");
        assert_eq!(
            stamp(UNIX_EPOCH + std::time::Duration::from_secs(1_709_164_800)),
            "2024-02-29 00:00:00 UTC"
        );
        assert!(!Edit::SelectLeft.mutates());
        assert!(Edit::Unindent.mutates());
    }
}
