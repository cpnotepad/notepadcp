//! User-initiated multi-caret and rectangular selection, scoped to a single document revision.
use crate::{
    editing::Edit,
    view::{columns, hit},
};
use notepadcp_core::Document;
use std::ops::Range;
use unicode_segmentation::UnicodeSegmentation;

const MAX_CARETS: usize = 2048;
const MAX_SPAN: usize = 16 * 1024 * 1024;
#[derive(Clone, Debug)]
pub struct Span {
    pub range: Range<usize>,
    pub pad: usize,
}
impl Span {
    fn caret(n: usize) -> Self {
        Self {
            range: n..n,
            pad: 0,
        }
    }
}
#[derive(Default, Debug)]
pub struct Multi {
    pub spans: Vec<Span>,
    at: usize,
    revision: u64,
    block: Option<((usize, usize), (usize, usize))>,
}
impl Multi {
    pub fn active(&self, d: &Document) -> bool {
        !self.spans.is_empty()
            && self.revision == d.revision()
            && self.at == d.cursor()
            && d.selection().is_empty()
    }
    pub fn clear(&mut self) {
        self.spans.clear();
        self.block = None;
    }
    fn set(&mut self, d: &mut Document, at: usize) {
        self.at = at;
        self.revision = d.revision();
        let _ = d.set_selection(at, at);
    }
    pub fn select_ranges(&mut self, d: &mut Document, ranges: Vec<Range<usize>>) -> Result<(), ()> {
        if ranges.is_empty()
            || ranges.len() > MAX_CARETS
            || ranges
                .iter()
                .any(|r| r.is_empty() || d.text().get(r.clone()).is_none())
            || ranges.windows(2).any(|w| w[0].end > w[1].start)
        {
            return Err(());
        }
        self.clear();
        if ranges.len() == 1 {
            let r = &ranges[0];
            d.set_selection(r.start, r.end).map_err(|_| ())?;
        } else {
            let target = ranges.last().unwrap().end;
            self.spans = ranges
                .into_iter()
                .map(|range| Span { range, pad: 0 })
                .collect();
            self.set(d, target);
        }
        Ok(())
    }
    pub fn add(&mut self, d: &mut Document, at: usize) {
        if !self.active(d) {
            self.clear();
            self.spans.push(Span {
                range: d.selection(),
                pad: 0,
            });
        }
        self.block = None;
        if let Some(i) = self
            .spans
            .iter()
            .position(|s| s.range.contains(&at) || s.range.end == at)
        {
            self.spans.remove(i);
            let target = self.spans.last().map_or(at, |s| s.range.end);
            self.set(d, target);
            if self.spans.len() == 1 && self.spans[0].range.is_empty() {
                self.clear();
            }
            return;
        }
        if self.spans.len() >= MAX_CARETS {
            return;
        }
        self.spans.push(Span::caret(at));
        self.spans.sort_unstable_by_key(|s| s.range.start);
        self.set(d, at);
    }
    fn point(d: &Document, pos: usize) -> (usize, usize) {
        let line = d.line_index(pos);
        (
            line,
            columns(&d.text()[d.line_start(line)..pos], d.tab_width()),
        )
    }
    pub fn to(&mut self, d: &mut Document, at: usize) {
        let origin = if self.active(d) {
            self.block.map(|b| b.0)
        } else {
            None
        };
        self.rectangle(
            d,
            origin.unwrap_or_else(|| Self::point(d, d.anchor())),
            Self::point(d, at),
        );
    }
    pub fn step(&mut self, d: &mut Document, dx: isize, dy: isize) {
        let point = Self::point(d, d.cursor());
        let (origin, (line, col)) = if self.active(d) {
            self.block.unwrap_or((point, point))
        } else {
            (point, point)
        };
        let target = (
            line.saturating_add_signed(dy).min(d.line_count() - 1),
            col.saturating_add_signed(dx).min(1_000_000),
        );
        if target == origin {
            self.clear();
            let n = d.line_start(origin.0) + hit(d.line(origin.0), origin.1 as f32, d.tab_width());
            let _ = d.set_selection(n, n);
        } else {
            self.rectangle(d, origin, target);
        }
    }
    fn rectangle(&mut self, d: &mut Document, origin: (usize, usize), target: (usize, usize)) {
        let first = origin.0.min(target.0);
        let last = origin.0.max(target.0);
        if last - first >= MAX_CARETS {
            return;
        }
        self.block = Some((origin, target));
        let left = origin.1.min(target.1);
        let right = origin.1.max(target.1);
        self.spans.clear();
        let mut cursor = d.cursor();
        for line in first..=last {
            let raw = d.line(line);
            let base = d.line_start(line);
            let start = hit(raw, left as f32, d.tab_width());
            let end = hit(raw, right as f32, d.tab_width());
            if target.0 == line {
                cursor = base + if target.1 == left { start } else { end };
            }
            let pad = if start == raw.len() {
                left.saturating_sub(columns(raw, d.tab_width()))
            } else {
                0
            };
            self.spans.push(Span {
                range: base + start..base + end,
                pad,
            });
        }
        self.set(d, cursor);
    }
    pub fn contains(&self, byte: usize) -> bool {
        self.spans
            .get(self.spans.partition_point(|s| s.range.end <= byte))
            .is_some_and(|s| s.range.contains(&byte))
    }
    pub fn selected(&self, d: &Document) -> Option<String> {
        if !self.active(d) || self.spans.iter().all(|s| s.range.is_empty()) {
            return None;
        }
        Some(
            self.spans
                .iter()
                .map(|s| &d.text()[s.range.clone()])
                .collect::<Vec<_>>()
                .join(d.eol().as_str()),
        )
    }
    /// Returns false for a command that should leave multi mode and use normal editor behavior.
    pub fn apply(&mut self, d: &mut Document, edit: &Edit) -> Result<bool, ()> {
        if !self.active(d) {
            self.clear();
            return Ok(false);
        }
        let text = match edit {
            Edit::Insert(s) => s.as_str(),
            Edit::Tab => "\t",
            Edit::Newline => d.eol().as_str(),
            Edit::Delete | Edit::Backspace => "",
            _ => {
                self.clear();
                return Ok(false);
            }
        };
        let parts = if matches!(edit, Edit::Insert(_)) && text.contains(['\r', '\n']) {
            let rows = text
                .split(d.eol().as_str())
                .take(self.spans.len() + 1)
                .collect::<Vec<_>>();
            (rows.len() == self.spans.len()).then_some(rows)
        } else {
            None
        };
        let selected = self.spans.iter().any(|s| !s.range.is_empty());
        let mut edits = vec![];
        let mut bytes = 0usize;
        let mut primary = 0;
        for (i, s) in self.spans.iter().enumerate() {
            let mut r = s.range.clone();
            let mut pad = s.pad;
            if r.end == self.at || r.start == self.at {
                primary = i;
            }
            let line = d.line_index(r.start);
            let value = parts.as_ref().map_or(text, |p| p[i]);
            if value.is_empty() {
                pad = 0;
            }
            if r.is_empty() && !selected && s.pad == 0 {
                if matches!(edit, Edit::Backspace) {
                    if let Some((off, _)) = d.text()[d.line_start(line)..r.start]
                        .grapheme_indices(true)
                        .next_back()
                    {
                        r.start = d.line_start(line) + off;
                    }
                } else if matches!(edit, Edit::Delete)
                    && let Some(c) = d.text()[r.end..d.line_end(line)].graphemes(true).next()
                {
                    r.end += c.len();
                }
            }
            bytes = bytes.saturating_add(value.len()).saturating_add(pad);
            if bytes > MAX_SPAN {
                return Err(());
            }
            let mut value_padded = " ".repeat(pad);
            value_padded.push_str(value);
            edits.push((r, value_padded));
        }
        let mut positions = d.replace_many(&edits, primary, MAX_SPAN).map_err(|_| ())?;
        positions.dedup();
        self.block = None;
        self.spans = positions.into_iter().map(Span::caret).collect();
        self.revision = d.revision();
        self.at = d.cursor();
        if self.spans.len() < 2 {
            self.clear();
        }
        Ok(true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn different_lengths_paste_together_and_undo_once() {
        let mut d = Document::from_text("a\r\nb\r\nc");
        d.toggle_bookmark(1);
        let mut m = Multi::default();
        m.step(&mut d, 0, 1);
        m.step(&mut d, 0, 1);
        m.step(&mut d, 1, 0);
        assert_eq!(m.selected(&d).unwrap(), "a\r\nb\r\nc");
        m.apply(&mut d, &Edit::Insert("a1\r\n二\r\nthird".into()))
            .unwrap();
        assert_eq!(d.text(), "a1\r\n二\r\nthird");
        assert!(d.bookmarks().contains(&1));
        m.apply(&mut d, &Edit::Backspace).unwrap();
        assert_eq!(d.text(), "a\r\n\r\nthir");
        assert!(d.undo());
        assert_eq!(d.text(), "a1\r\n二\r\nthird");
        assert!(d.undo());
        assert_eq!(d.text(), "a\r\nb\r\nc");
        assert!(!m.active(&d));
    }
    #[test]
    fn mouse_carets_are_disjoint_and_repeated_edits_track_offsets() {
        let mut d = Document::from_text("aa bb cc");
        let mut m = Multi::default();
        m.add(&mut d, 6);
        m.add(&mut d, 3);
        m.apply(&mut d, &Edit::Insert("文".into())).unwrap();
        m.apply(&mut d, &Edit::Insert("!".into())).unwrap();
        assert_eq!(d.text(), "文!aa 文!bb 文!cc");
        m.apply(&mut d, &Edit::Newline).unwrap();
        assert_eq!(d.text(), "文!\naa 文!\nbb 文!\ncc");
    }
    #[test]
    fn rectangle_pads_short_rows_without_breaking_utf8() {
        let mut d = Document::from_text("你好\n\nab");
        d.set_selection(3, 3).unwrap();
        let mut m = Multi::default();
        m.step(&mut d, 0, 1);
        m.step(&mut d, 0, 1);
        m.apply(&mut d, &Edit::Insert("!".into())).unwrap();
        assert_eq!(d.text(), "你!好\n  !\nab!");
    }
}
