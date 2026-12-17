//! Notepad-style column insertion and numbering. All rows commit as one undo step.
use crate::view::columns;
use notepadcp_core::Document;
use serde::{Deserialize, Serialize};
use std::ops::Range;
use unicode_segmentation::UnicodeSegmentation;

const MAX_ROWS: usize = 100_000;
const MAX_BYTES: usize = 16 * 1024 * 1024;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Column {
    pub number: bool,
    pub text: String,
    pub start: String,
    pub step: String,
    pub repeat: String,
    pub base: u8,
    pub pad: bool,
}
impl Default for Column {
    fn default() -> Self {
        Self {
            number: false,
            text: String::new(),
            start: "1".into(),
            step: "1".into(),
            repeat: "1".into(),
            base: 10,
            pad: false,
        }
    }
}

#[derive(Copy, Clone)]
struct Sequence {
    start: i64,
    step: i64,
    repeat: usize,
    base: u8,
    width: usize,
}
impl Sequence {
    fn new(config: &Column, n: usize) -> Option<Self> {
        let mut s = Self {
            start: config.start.trim().parse().ok()?,
            step: config.step.trim().parse().ok()?,
            repeat: config.repeat.trim().parse().ok()?,
            base: config.base,
            width: 0,
        };
        if s.repeat == 0 || !matches!(s.base, 2 | 8 | 10 | 16) {
            return None;
        }
        let last = n.saturating_sub(1);
        let a = s.item(0)?;
        let b = s.item(last)?;
        if config.pad {
            s.width = a
                .trim_start_matches('-')
                .len()
                .max(b.trim_start_matches('-').len());
        }
        Some(s)
    }
    fn item(self, i: usize) -> Option<String> {
        let number = self
            .start
            .checked_add(self.step.checked_mul((i / self.repeat) as i64)?)?;
        let sign = if number < 0 { "-" } else { "" };
        let n = number.unsigned_abs();
        let w = self.width;
        let digits = match self.base {
            2 => format!("{n:0w$b}"),
            8 => format!("{n:0w$o}"),
            16 => format!("{n:0w$X}"),
            _ => format!("{n:0w$}"),
        };
        Some(format!("{sign}{digits}"))
    }
}

impl Column {
    pub fn range(d: &Document) -> Range<usize> {
        let selection = d.selection();
        let first = d.line_index(selection.start);
        let end = if selection.is_empty() {
            // A terminal newline is a file terminator, not a user-selected empty row.
            if d.line_count() > first + 1 && d.line(d.line_count() - 1).is_empty() {
                d.line_count() - 1
            } else {
                d.line_count()
            }
        } else {
            let last = d.line_index(selection.end);
            if d.line_start(last) == selection.end {
                last
            } else {
                last + 1
            }
        };
        first..end.max(first + 1)
    }
    pub fn valid(&self, d: &Document) -> bool {
        let lines = Self::range(d);
        let n = lines.len();
        (1..=MAX_ROWS).contains(&n)
            && d.line_end(lines.end - 1) - d.line_start(lines.start) <= MAX_BYTES
            && if self.number {
                Sequence::new(self, n).is_some()
            } else {
                !self.text.is_empty()
                    && self.text.len() <= 4096
                    && !self.text.contains(['\r', '\n'])
                    && self.text.len().saturating_mul(n) <= MAX_BYTES
            }
    }
    pub fn apply(&self, d: &mut Document) -> bool {
        if !self.valid(d) {
            return false;
        }
        let lines = Self::range(d);
        let from = d.line_start(lines.start);
        let to = d.line_end(lines.end - 1);
        let col = columns(&d.text()[from..d.selection().start], d.tab_width());
        if col > 1_000_000 {
            return false;
        }
        let seq = Sequence::new(self, lines.len());
        let mut out = String::with_capacity(to - from);
        let mut cursor = from;
        for (i, n) in lines.enumerate() {
            let text = d.line(n);
            let value = if self.number {
                seq.unwrap().item(i).unwrap()
            } else {
                self.text.clone()
            };
            if i > 0 {
                out.push_str(&d.text()[d.line_end(n - 1)..d.line_start(n)]);
            }
            if out
                .len()
                .saturating_add(text.len())
                .saturating_add(value.len())
                > MAX_BYTES
            {
                return false;
            }
            let mut offset = text.len();
            let mut pad = 0;
            let mut after = 0;
            let mut x = 0;
            for (j, unit) in text.grapheme_indices(true) {
                if x >= col {
                    offset = j;
                    break;
                }
                let w = if unit == "\t" {
                    d.tab_width() - x % d.tab_width()
                } else {
                    columns(unit, d.tab_width())
                };
                if x + w > col && unit == "\t" {
                    offset = j;
                    pad = col - x;
                    after = x + w - col;
                    x = col;
                    break;
                }
                // Wide glyphs and composed emoji are never split.
                x += w;
            }
            if x < col {
                pad = col - x;
            }
            if out
                .len()
                .saturating_add(text.len())
                .saturating_add(value.len())
                .saturating_add(pad + after)
                > MAX_BYTES
            {
                return false;
            }
            out.push_str(&text[..offset]);
            out.extend(std::iter::repeat_n(' ', pad));
            out.push_str(&value);
            if i == 0 {
                cursor = from + out.len();
            }
            out.extend(std::iter::repeat_n(' ', after));
            out.push_str(&text[offset + usize::from(after > 0)..]);
        }
        d.replace_line_block(from..to, &out, cursor).is_ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn numbers_keep_mixed_eols_and_bookmarks_through_undo() {
        let mut doc = Document::from_text("bee\r\n树\nflower\r\n");
        doc.toggle_bookmark(1);
        let spec = Column {
            number: true,
            start: "14".into(),
            step: "1".into(),
            pad: true,
            base: 16,
            ..Default::default()
        };
        assert!(spec.apply(&mut doc));
        assert_eq!(doc.text(), "0Ebee\r\n0F树\n10flower\r\n");
        assert!(doc.bookmarks().contains(&1));
        assert!(doc.undo());
        assert_eq!(doc.text(), "bee\r\n树\nflower\r\n");
        assert!(doc.redo());
        assert!(doc.bookmarks().contains(&1));
    }
    #[test]
    fn visual_columns_split_only_tabs_and_pad_short_lines() {
        let mut doc = Document::from_text("你好！\n\tHere\nA\nlast");
        doc.set_selection(3, doc.line_start(3)).unwrap();
        assert!(
            Column {
                text: "∷".into(),
                ..Default::default()
            }
            .apply(&mut doc)
        );
        assert_eq!(doc.text(), "你∷好！\n  ∷  Here\nA ∷\nlast");
        doc.undo();
        assert_eq!(doc.selected_text(), "好！\n\tHere\nA\n");
    }
    #[test]
    fn invalid_or_overflow_keeps_source_intact() {
        let mut d = Document::from_text("one\ntwo\nthree");
        let mut c = Column {
            number: true,
            start: i64::MAX.to_string(),
            ..Default::default()
        };
        assert!(!c.apply(&mut d));
        c.start = "7".into();
        c.repeat = "0".into();
        assert!(!c.apply(&mut d));
        assert_eq!(d.text(), "one\ntwo\nthree");
        c.repeat = "2".into();
        c.step = "-2".into();
        assert!(c.apply(&mut d));
        assert_eq!(d.text(), "7one\n7two\n5three");
    }
}
