// SPDX-License-Identifier: MIT
//! Platform-independent plain-text document, editing history and file I/O.
//! Coordinates are zero-based. Text offsets are UTF-8 bytes, not characters.
mod disk;
pub use disk::{local_watch_volume, DiskMarker};
mod line_index;
mod search;
use line_index::{starts, LineIndex};

pub use disk::{decode, encode, same_file, CopyOverwrite, Encoding, ProtectedExportFile};
pub use search::SearchOptions;

use std::{
    collections::BTreeSet,
    fmt, io,
    ops::Range,
    path::{Path, PathBuf},
};
use unicode_segmentation::UnicodeSegmentation;
use unicode_width::UnicodeWidthStr;

#[derive(Debug)]
pub enum CoreError {
    InvalidRange,
    Encoding(Encoding),
    Regex(regex::Error),
    Io(io::Error),
    NoPath,
    FileConflict(PathBuf),
}
impl fmt::Display for CoreError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidRange => write!(f, "invalid UTF-8 byte range"),
            Self::Encoding(e) => write!(f, "text cannot be decoded or encoded losslessly as {e:?}"),
            Self::Regex(e) => write!(f, "{e}"),
            Self::Io(e) => write!(f, "{e}"),
            Self::NoPath => write!(f, "document has no file path"),
            Self::FileConflict(p) => {
                write!(f, "file changed on disk or already exists: {}", p.display())
            }
        }
    }
}
impl std::error::Error for CoreError {}
impl From<io::Error> for CoreError {
    fn from(e: io::Error) -> Self {
        Self::Io(e)
    }
}
impl From<regex::Error> for CoreError {
    fn from(e: regex::Error) -> Self {
        Self::Regex(e)
    }
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub enum Eol {
    #[default]
    Lf,
    CrLf,
    Cr,
}
impl Eol {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Lf => "\n",
            Self::CrLf => "\r\n",
            Self::Cr => "\r",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Movement {
    Left,
    Right,
    WordLeft,
    WordRight,
    Up,
    Down,
    LineStart,
    LineEnd,
    DocumentStart,
    DocumentEnd,
}
#[derive(Debug, Default, Clone, Copy)]
struct Caret {
    anchor: usize,
    cursor: usize,
}
#[derive(Debug, Clone)]
struct Meta {
    caret: Caret,
    encoding: Encoding,
    eol: Eol,
    bookmarks: BTreeSet<usize>,
    revision: u64,
}
#[derive(Debug)]
struct Patch {
    at: usize,
    removed: String,
    inserted: String,
}
#[derive(Debug)]
struct Edit {
    patch: Option<Patch>,
    before: Meta,
    after: Meta,
}
struct PreparedMany {
    positions: Vec<usize>,
    cursor: usize,
    patch: Option<Patch>,
    marks: Vec<usize>,
}

#[derive(Debug)]
pub struct Document {
    text: String,
    lines: LineIndex,
    meta: Meta,
    past: Vec<Edit>,
    future: Vec<Edit>,
    next_revision: u64,
    content_epoch: u64,
    saved_revision: u64,
    path: Option<PathBuf>,
    recovery_source: Option<PathBuf>,
    disk_hash: Option<blake3::Hash>,
    disk_identity: Option<disk::FileId>,
    disk_marker: Option<disk::DiskMarker>,
    overwrite: bool,
    tab_width: usize,
    insert_spaces: bool,
    auto_indent: bool,
    vertical_col: Option<usize>,
    last_empty_find: std::cell::RefCell<Option<(String, SearchOptions, bool, usize)>>,
    selected_count: std::cell::Cell<Option<(u64, usize, usize, usize)>>,
}
impl Default for Document {
    fn default() -> Self {
        Self::new()
    }
}

impl Document {
    pub fn new() -> Self {
        Self::from_text("")
    }
    /// A new file inherits its line ending preference without recording an edit.
    pub fn new_with_eol(eol: Eol) -> Self {
        let mut doc = Self::new();
        doc.meta.eol = eol;
        doc
    }
    pub fn new_with_format(eol: Eol, encoding: Encoding) -> Self {
        let mut doc = Self::new_with_eol(eol);
        doc.meta.encoding = encoding;
        doc
    }
    pub fn from_text(text: impl Into<String>) -> Self {
        let text = text.into();
        let lines = LineIndex::new(&text);
        let eol = lines.get(1).map_or(Eol::Lf, |end| {
            let prefix = &text[..end];
            if prefix.ends_with("\r\n") {
                Eol::CrLf
            } else if prefix.ends_with('\r') {
                Eol::Cr
            } else {
                Eol::Lf
            }
        });
        Self {
            text,
            lines,
            meta: Meta {
                caret: Caret::default(),
                encoding: Encoding::default(),
                eol,
                bookmarks: BTreeSet::new(),
                revision: 0,
            },
            past: Vec::new(),
            future: Vec::new(),
            next_revision: 1,
            content_epoch: 0,
            saved_revision: 0,
            path: None,
            recovery_source: None,
            disk_hash: None,
            disk_identity: None,
            disk_marker: None,
            overwrite: false,
            tab_width: 4,
            insert_spaces: false,
            auto_indent: true,
            vertical_col: None,
            last_empty_find: Default::default(),
            selected_count: Default::default(),
        }
    }

    pub fn content_fingerprint(&self) -> [u8; 32] {
        *blake3::hash(self.text.as_bytes()).as_bytes()
    }
    pub fn text(&self) -> &str {
        &self.text
    }
    pub fn path(&self) -> Option<&Path> {
        self.path.as_deref()
    }
    pub fn cursor(&self) -> usize {
        self.meta.caret.cursor
    }
    pub fn anchor(&self) -> usize {
        self.meta.caret.anchor
    }
    pub fn view_position(&self, at: usize) -> usize {
        let mut at = at.min(self.text.len());
        while !self.text.is_char_boundary(at) {
            at -= 1;
        }
        at
    }
    /// Exchange transient editor-view coordinates without touching the undo history.
    /// An inactive view may have positions from an older revision.
    pub fn exchange_view_caret(&mut self, state: &mut (usize, usize, Option<usize>)) {
        let previous = (self.anchor(), self.cursor(), self.vertical_col);
        let fit = |at| self.view_position(at);
        self.meta.caret = Caret {
            anchor: fit(state.0),
            cursor: fit(state.1),
        };
        self.vertical_col = state.2;
        *state = previous;
    }
    pub fn selection(&self) -> Range<usize> {
        self.anchor().min(self.cursor())..self.anchor().max(self.cursor())
    }
    pub fn selected_text(&self) -> &str {
        &self.text[self.selection()]
    }
    /// Cached exact Unicode scalar count for the status bar. Dragging a
    /// selection only counts entering/leaving bytes when its revision is unchanged.
    pub fn selected_char_count(&self) -> usize {
        let r = self.selection();
        let count = if let Some((epoch, a, b, n)) = self.selected_count.get() {
            if epoch == self.content_epoch && a <= r.end && r.start <= b {
                let start = a.max(r.start);
                let end = b.min(r.end);
                n - self.text[a..start].chars().count() - self.text[end..b].chars().count()
                    + self.text[r.start..start].chars().count()
                    + self.text[end..r.end].chars().count()
            } else {
                self.text[r.clone()].chars().count()
            }
        } else {
            self.text[r.clone()].chars().count()
        };
        self.selected_count
            .set(Some((self.content_epoch, r.start, r.end, count)));
        count
    }
    pub fn set_selection(&mut self, anchor: usize, cursor: usize) -> Result<(), CoreError> {
        if !self.text.is_char_boundary(anchor) || !self.text.is_char_boundary(cursor) {
            return Err(CoreError::InvalidRange);
        }
        self.meta.caret = Caret { anchor, cursor };
        self.vertical_col = None;
        Ok(())
    }
    pub fn line_count(&self) -> usize {
        self.lines.len()
    }
    /// Maximum byte span of a logical line including its line ending.
    pub fn longest_line_span(&self) -> usize {
        self.lines.longest_span(self.text.len())
    }
    pub fn line_index(&self, byte: usize) -> usize {
        self.lines.line_at(byte)
    }
    pub fn line_start(&self, line: usize) -> usize {
        self.lines.get(line).unwrap_or(self.text.len())
    }
    pub fn line(&self, line: usize) -> &str {
        self.text[self.line_start(line)..self.line_start(line.saturating_add(1))]
            .trim_end_matches(['\r', '\n'])
    }
    pub fn line_end(&self, line: usize) -> usize {
        self.line_start(line) + self.line(line).len()
    }
    pub fn encoding(&self) -> Encoding {
        self.meta.encoding
    }
    pub fn eol(&self) -> Eol {
        self.meta.eol
    }
    pub fn set_encoding(&mut self, encoding: Encoding) {
        if self.encoding() != encoding {
            let before = self.meta.clone();
            self.meta.encoding = encoding;
            self.record(before, None);
        }
    }
    pub fn set_eol(&mut self, eol: Eol) {
        let mut out = String::with_capacity(self.text.len());
        let mut caret = self.meta.caret;
        let project = |p| (self.line_index(p), p - self.line_start(self.line_index(p)));
        let (a, x) = project(caret.anchor);
        let (c, y) = project(caret.cursor);
        for l in 0..self.line_count() {
            let s = self.line(l);
            if l == a {
                caret.anchor = out.len() + x.min(s.len());
            }
            if l == c {
                caret.cursor = out.len() + y.min(s.len());
            }
            out.push_str(s);
            if l + 1 < self.line_count() {
                out.push_str(eol.as_str());
            }
        }
        let before = self.meta.clone();
        let patch = self.diff_apply(&out);
        self.meta.eol = eol;
        self.meta.caret = caret;
        if patch.is_some() || eol != before.eol {
            self.record(before, patch);
        }
    }

    pub fn overwrite(&self) -> bool {
        self.overwrite
    }
    pub fn set_overwrite(&mut self, enabled: bool) {
        self.overwrite = enabled;
    }
    pub fn tab_width(&self) -> usize {
        self.tab_width
    }
    pub fn set_tab_width(&mut self, width: usize) {
        self.tab_width = width.clamp(1, 32);
    }
    pub fn set_insert_spaces(&mut self, enabled: bool) {
        self.insert_spaces = enabled;
    }
    pub fn set_auto_indent(&mut self, enabled: bool) {
        self.auto_indent = enabled;
    }
    /// Identifies the current content/history state within this document.
    /// Monotonic content-change marker; does not expose bytes or change on encoding-only edits.
    pub fn content_epoch(&self) -> u64 {
        self.content_epoch
    }
    pub fn revision(&self) -> u64 {
        self.meta.revision
    }
    /// Install a clean disk read in the revision stream of its existing buffer.
    /// Search results, undo/redo branches and other revision-bound consumers
    /// must never confuse a newly read file with the former revision zero.
    pub fn continue_reloaded_revision(&mut self, previous: &Self) -> Result<(), CoreError> {
        if self.is_dirty()
            || self.path.is_none()
            || self.path != previous.path
            || self.disk_hash.is_none()
            || !self.past.is_empty()
            || !self.future.is_empty()
        {
            return Err(CoreError::InvalidRange);
        }
        let revision = previous.next_revision.max(self.next_revision);
        self.next_revision = revision
            .checked_add(1)
            .ok_or_else(|| std::io::Error::other("document revision space exhausted"))?;
        self.meta.revision = revision;
        self.content_epoch = previous
            .content_epoch
            .saturating_add(u64::from(self.text != previous.text));
        self.saved_revision = revision;
        self.last_empty_find.get_mut().take();
        Ok(())
    }

    /// Restores a draft as a new, dirty document. The original path is a display hint only.
    pub fn restore(
        path: Option<PathBuf>,
        text: String,
        encoding: Encoding,
        eol: Eol,
    ) -> Result<Self, CoreError> {
        let mut doc = Self::from_text(text);
        doc.meta.encoding = encoding;
        doc.meta.eol = eol;
        doc.meta.revision = 1;
        doc.next_revision = 2;
        doc.recovery_source = path;
        Ok(doc)
    }
    /// Bind an unsaved recovered copy to a clean, verified original. Future saves still use
    /// the ordinary conflict check against the last known original bytes.
    pub fn reattach_recovered(&mut self, original: &Self, expected: [u8; 32]) -> bool {
        if !self.is_dirty()
            || self.path.is_some()
            || original.is_dirty()
            || original.path.is_none()
            || original.path != self.recovery_source
            || original.disk_fingerprint() != Some(expected)
            || original.disk_identity.is_none()
            || original.disk_marker.is_none()
        {
            return false;
        }
        self.path.clone_from(&original.path);
        self.disk_hash = original.disk_hash;
        self.disk_identity = original.disk_identity;
        self.disk_marker.clone_from(&original.disk_marker);
        self.recovery_source = None;
        true
    }

    pub fn recovery_source(&self) -> Option<&Path> {
        self.recovery_source.as_deref()
    }
    pub fn is_dirty(&self) -> bool {
        self.meta.revision != self.saved_revision
    }
    pub fn can_undo(&self) -> bool {
        !self.past.is_empty()
    }
    pub fn can_redo(&self) -> bool {
        !self.future.is_empty()
    }
    pub fn bookmarks(&self) -> &BTreeSet<usize> {
        &self.meta.bookmarks
    }
    pub fn toggle_bookmark(&mut self, line: usize) {
        if line < self.line_count() && !self.meta.bookmarks.remove(&line) {
            self.meta.bookmarks.insert(line);
        }
    }
    pub fn next_bookmark(&self, backwards: bool) -> Option<usize> {
        let line = self.line_index(self.cursor());
        if backwards {
            self.bookmarks()
                .range(..line)
                .next_back()
                .or_else(|| self.bookmarks().last())
                .copied()
        } else {
            self.bookmarks()
                .range(line + 1..)
                .next()
                .or_else(|| self.bookmarks().first())
                .copied()
        }
    }
    pub fn clear_bookmarks(&mut self) {
        self.meta.bookmarks.clear();
    }
    fn record(&mut self, before: Meta, patch: Option<Patch>) {
        self.meta.revision = self.next_revision;
        self.next_revision += 1;
        self.past.push(Edit {
            patch,
            before,
            after: self.meta.clone(),
        });
        self.future.clear();
        self.vertical_col = None;
        self.last_empty_find.get_mut().take();
    }
    fn apply_patch(&mut self, patch: &Patch, undo: bool) {
        let (old, new) = if undo {
            (&patch.inserted, &patch.removed)
        } else {
            (&patch.removed, &patch.inserted)
        };
        let old_end = patch.at + old.len();
        // Include whole neighbouring lines: an edit at a seam can join or split CRLF.
        let scan_index = self.line_index(patch.at).saturating_sub(1);
        let scan_start = self.line_start(scan_index);
        let suffix_index = (self.line_index(old_end) + 2).min(self.lines.len());
        let suffix_exists = suffix_index < self.lines.len();
        let scan_end = self.line_start(suffix_index) - old.len() + new.len();
        self.text.replace_range(patch.at..old_end, new);
        self.content_epoch = self.content_epoch.saturating_add(1);
        let rescanned = starts(&self.text[scan_start..scan_end])
            .map(|i| i + scan_start)
            .filter(|&i| !suffix_exists || i < scan_end);
        self.lines
            .replace(scan_index..suffix_index, rescanned, old.len(), new.len());
    }
    pub fn undo(&mut self) -> bool {
        let Some(edit) = self.past.pop() else {
            return false;
        };
        if let Some(patch) = &edit.patch {
            self.apply_patch(patch, true);
        }
        self.meta = edit.before.clone();
        self.future.push(edit);
        self.vertical_col = None;
        self.last_empty_find.get_mut().take();
        true
    }
    pub fn redo(&mut self) -> bool {
        let Some(edit) = self.future.pop() else {
            return false;
        };
        if let Some(patch) = &edit.patch {
            self.apply_patch(patch, false);
        }
        self.meta = edit.after.clone();
        self.past.push(edit);
        self.vertical_col = None;
        self.last_empty_find.get_mut().take();
        true
    }
    fn diff_apply(&mut self, new: &str) -> Option<Patch> {
        if self.text == new {
            return None;
        }
        let old = &self.text;
        let mut start = old
            .bytes()
            .zip(new.bytes())
            .take_while(|(a, b)| a == b)
            .count();
        while !old.is_char_boundary(start) || !new.is_char_boundary(start) {
            start -= 1;
        }
        let mut tail = old[start..]
            .bytes()
            .rev()
            .zip(new[start..].bytes().rev())
            .take_while(|(a, b)| a == b)
            .count();
        while !old.is_char_boundary(old.len() - tail) || !new.is_char_boundary(new.len() - tail) {
            tail -= 1;
        }
        let patch = Patch {
            at: start,
            removed: old[start..old.len() - tail].to_owned(),
            inserted: new[start..new.len() - tail].to_owned(),
        };
        self.apply_patch(&patch, false);
        Some(patch)
    }
    pub fn replace_range(&mut self, range: Range<usize>, content: &str) -> Result<(), CoreError> {
        self.replace_range_with_caret(range, content, content.len())
    }

    /// Replaces text and records an insertion-relative caret in the same undo transaction.
    pub fn replace_range_with_caret(
        &mut self,
        range: Range<usize>,
        content: &str,
        caret_offset: usize,
    ) -> Result<(), CoreError> {
        if !content.is_char_boundary(caret_offset) {
            return Err(CoreError::InvalidRange);
        }
        let Some(old) = self.text.get(range.clone()) else {
            return Err(CoreError::InvalidRange);
        };
        let end = range.start + content.len();
        if old == content {
            let caret = self.view_position(range.start + caret_offset);
            return self.set_selection(caret, caret);
        }
        let before = self.meta.clone();
        let previous_marks: Vec<_> = self
            .bookmarks()
            .iter()
            .map(|&l| self.line_start(l))
            .collect();
        let patch = Patch {
            at: range.start,
            removed: old.to_owned(),
            inserted: content.to_owned(),
        };
        self.apply_patch(&patch, false);
        self.meta.bookmarks = previous_marks
            .into_iter()
            .filter_map(|p| {
                let p = if p < range.start {
                    p
                } else if p >= range.end {
                    p - range.end + end
                } else if p == range.start && !content.is_empty() {
                    p
                } else {
                    return None;
                };
                Some(self.line_index(p))
            })
            .collect();
        let caret = self.view_position(range.start + caret_offset);
        self.meta.caret = Caret {
            anchor: caret,
            cursor: caret,
        };
        self.record(before, Some(patch));
        Ok(())
    }
    /// Apply disjoint, sorted UTF-8 ranges in one undo entry. Resulting positions
    /// correspond one-to-one to input ranges, including empty replacements.
    pub fn replace_many(
        &mut self,
        edits: &[(Range<usize>, String)],
        primary: usize,
        max_bytes: usize,
    ) -> Result<Vec<usize>, CoreError> {
        let prepared = self.prepare_many(edits, primary, max_bytes)?;
        Ok(self.apply_prepared_many(prepared))
    }

    /// Prepare every distinct document before applying any changes.
    pub fn replace_document_group<'a>(
        documents: impl IntoIterator<Item = (&'a mut Self, &'a [(Range<usize>, String)])>,
        max_bytes: usize,
    ) -> Result<(), CoreError> {
        let mut prepared = Vec::new();
        for (doc, edits) in documents {
            let item = doc.prepare_many(edits, edits.len().saturating_sub(1), max_bytes)?;
            prepared.push((doc, item));
        }
        for (doc, item) in prepared {
            doc.apply_prepared_many(item);
        }
        Ok(())
    }

    fn prepare_many(
        &self,
        edits: &[(Range<usize>, String)],
        primary: usize,
        max_bytes: usize,
    ) -> Result<PreparedMany, CoreError> {
        if primary >= edits.len() || edits.len() > 2048 {
            return Err(CoreError::InvalidRange);
        }
        let first = edits[0].0.start;
        let last = edits.last().unwrap().0.end;
        if last < first || last - first > max_bytes {
            return Err(CoreError::InvalidRange);
        }
        let mut previous = first;
        let mut inserted = String::new();
        let mut positions = Vec::with_capacity(edits.len());
        for (range, value) in edits {
            if previous > range.start || self.text.get(range.clone()).is_none() {
                return Err(CoreError::InvalidRange);
            }
            if inserted
                .len()
                .saturating_add(range.start - previous)
                .saturating_add(value.len())
                > max_bytes
            {
                return Err(CoreError::InvalidRange);
            }
            inserted.push_str(&self.text[previous..range.start]);
            inserted.push_str(value);
            positions.push(first + inserted.len());
            previous = range.end;
        }
        let cursor = positions[primary];
        let old = &self.text[first..last];
        if old == inserted {
            return Ok(PreparedMany {
                positions,
                cursor,
                patch: None,
                marks: vec![],
            });
        }
        let marks = self
            .meta
            .bookmarks
            .iter()
            .map(|&n| {
                let p = self.line_start(n);
                let i = edits.partition_point(|(r, _)| r.end <= p);
                if i == 0 {
                    p.min(first)
                } else {
                    let shifted = positions[i - 1] + (p - edits[i - 1].0.end);
                    match edits.get(i) {
                        Some((next, value)) if next.contains(&p) => positions[i] - value.len(),
                        _ => shifted,
                    }
                }
            })
            .collect::<Vec<_>>();
        let patch = Patch {
            at: first,
            removed: old.into(),
            inserted,
        };
        Ok(PreparedMany {
            positions,
            cursor,
            patch: Some(patch),
            marks,
        })
    }

    fn apply_prepared_many(&mut self, edit: PreparedMany) -> Vec<usize> {
        let PreparedMany {
            positions,
            cursor,
            patch,
            marks,
        } = edit;
        let before = self.meta.clone();
        if let Some(patch) = patch {
            self.apply_patch(&patch, false);
            self.meta.bookmarks = marks.into_iter().map(|p| self.line_index(p)).collect();
            self.meta.caret = Caret {
                anchor: cursor,
                cursor,
            };
            self.record(before, Some(patch));
        } else {
            self.meta.caret = Caret {
                anchor: cursor,
                cursor,
            };
            self.vertical_col = None;
        }
        positions
    }
    /// Atomically replace whole text lines without changing their line endings or
    /// relocating bookmarks. The new cursor offset is absolute, in UTF-8 bytes.
    pub fn replace_line_block(
        &mut self,
        range: Range<usize>,
        text: &str,
        cursor: usize,
    ) -> Result<(), CoreError> {
        let old = self
            .text
            .get(range.clone())
            .ok_or(CoreError::InvalidRange)?;
        let newline = |c: &u8| matches!(c, b'\r' | b'\n');
        if range.start != self.line_start(self.line_index(range.start))
            || range.end != self.line_end(self.line_index(range.end))
            || !old.bytes().filter(newline).eq(text.bytes().filter(newline))
            || starts(old).count() != starts(text).count()
            || cursor < range.start
            || !text.is_char_boundary(cursor - range.start)
        {
            return Err(CoreError::InvalidRange);
        }
        if old == text {
            return self.set_selection(cursor, cursor);
        }
        let before = self.meta.clone();
        let patch = Patch {
            at: range.start,
            removed: old.into(),
            inserted: text.into(),
        };
        self.apply_patch(&patch, false);
        self.meta.caret = Caret {
            anchor: cursor,
            cursor,
        };
        self.record(before, Some(patch));
        Ok(())
    }

    pub fn insert(&mut self, s: &str) {
        let mut r = self.selection();
        if self.overwrite && r.is_empty() && !s.contains(['\r', '\n']) {
            let rest = &self.text[r.end..];
            for g in rest.graphemes(true).take(s.graphemes(true).count()) {
                if g.contains(['\r', '\n']) {
                    break;
                }
                r.end += g.len();
            }
        }
        let _ = self.replace_range(r, s);
    }
    pub fn backspace(&mut self) {
        let mut r = self.selection();
        if r.is_empty() {
            r.start = self.step_left(r.start);
        }
        let _ = self.replace_range(r, "");
    }
    pub fn delete_forward(&mut self) {
        let mut r = self.selection();
        if r.is_empty() {
            r.end = self.step_right(r.end);
        }
        let _ = self.replace_range(r, "");
    }
    pub fn newline(&mut self) {
        let r = self.selection();
        let l = self.line_index(r.start);
        let mut s = self.eol().as_str().to_owned();
        if self.auto_indent {
            s.extend(
                self.text[self.line_start(l)..r.start]
                    .chars()
                    .take_while(|&c| c == ' ' || c == '\t'),
            );
        }
        let _ = self.replace_range(r, &s);
    }

    fn step_left(&self, pos: usize) -> usize {
        if pos == 0 {
            return 0;
        }
        unicode_segmentation::GraphemeCursor::new(pos, self.text.len(), true)
            .prev_boundary(&self.text, 0)
            .ok()
            .flatten()
            .unwrap_or(pos)
    }
    fn step_right(&self, pos: usize) -> usize {
        unicode_segmentation::GraphemeCursor::new(pos, self.text.len(), true)
            .next_boundary(&self.text, 0)
            .ok()
            .flatten()
            .unwrap_or(pos)
    }
    pub fn word_range(&self, byte: usize) -> Range<usize> {
        let line = self.line_index(byte);
        let base = self.line_start(line);
        let end = self.line_end(line);
        let byte = byte.min(end);
        self.line(line)
            .split_word_bound_indices()
            .map(|(i, s)| base + i..base + i + s.len())
            .find(|r| r.contains(&byte))
            .unwrap_or(byte..byte)
    }
    fn word_movement(&self, pos: usize, backwards: bool) -> usize {
        let line = self.line_index(pos);
        let word = |s: &str| s.chars().any(|c| c.is_alphanumeric() || c == '_');
        // Unicode word boundaries do not cross a logical CR/LF newline.
        // Restrict the first scan to the caret's line, and proceed outward only
        // when no adjacent word exists.
        if backwards {
            for i in (0..=line).rev() {
                let base = self.line_start(i);
                if let Some((offset, _)) = self
                    .line(i)
                    .split_word_bound_indices()
                    .rev()
                    .find(|(offset, s)| base + offset < pos && word(s))
                {
                    return base + offset;
                }
            }
            0
        } else {
            for i in line..self.line_count() {
                let base = self.line_start(i);
                if let Some((offset, _)) = self
                    .line(i)
                    .split_word_bound_indices()
                    .find(|(offset, s)| base + offset > pos && word(s))
                {
                    return base + offset;
                }
            }
            self.text.len()
        }
    }
    fn position_at_col(&self, line: usize, col: usize) -> usize {
        self.line(line)
            .grapheme_indices(true)
            .nth(col)
            .map(|(off, _)| self.line_start(line) + off)
            .unwrap_or(self.line_end(line))
    }
    pub fn jump(&mut self, line: usize, col: usize, extend: bool) {
        let p = self.position_at_col(line.min(self.line_count() - 1), col);
        let _ = self.set_selection(if extend { self.anchor() } else { p }, p);
    }
    pub fn move_cursor(&mut self, movement: Movement, extend: bool) {
        let p = self.cursor();
        let line = self.line_index(p);
        let r = self.selection();
        let mut saved_col = None;
        let next = match movement {
            Movement::Left if !extend && !r.is_empty() => r.start,
            Movement::Right if !extend && !r.is_empty() => r.end,
            Movement::Left => self.step_left(p),
            Movement::Right => self.step_right(p),
            Movement::WordLeft => self.word_movement(p, true),
            Movement::WordRight => self.word_movement(p, false),
            Movement::LineStart => self.line_start(line),
            Movement::LineEnd => self.line_end(line),
            Movement::DocumentStart => 0,
            Movement::DocumentEnd => self.text.len(),
            Movement::Up | Movement::Down => {
                let col = self.vertical_col.unwrap_or_else(|| {
                    self.text[self.line_start(line)..p.min(self.line_end(line))]
                        .graphemes(true)
                        .count()
                });
                saved_col = Some(col);
                let target = if movement == Movement::Up {
                    line.saturating_sub(1)
                } else {
                    (line + 1).min(self.line_count() - 1)
                };
                if target == line {
                    p
                } else {
                    self.position_at_col(target, col)
                }
            }
        };
        let _ = self.set_selection(if extend { self.anchor() } else { next }, next);
        self.vertical_col = saved_col;
    }

    fn selected_lines(&self) -> Range<usize> {
        let selection = self.selection();
        let start = self.line_index(selection.start);
        let mut end = self.line_index(selection.end) + 1;
        if end > start + 1 && selection.end == self.line_start(end - 1) {
            end -= 1;
        }
        start..end
    }

    pub fn indent(&mut self) {
        let selected = self.selected_lines();
        let range = self.selection();
        if range.is_empty() {
            let line = self.line_index(range.start);
            let col = self.text[self.line_start(line)..range.start]
                .graphemes(true)
                .fold(0, |col, c| {
                    if c == "\t" {
                        col + self.tab_width - col % self.tab_width
                    } else {
                        col + c.width().max(1)
                    }
                });
            let s = if self.insert_spaces {
                " ".repeat(self.tab_width - col % self.tab_width)
            } else {
                "\t".into()
            };
            let _ = self.replace_range(range, &s);
        } else {
            self.adjust_indent(selected, false);
        }
    }
    pub fn unindent(&mut self) {
        self.adjust_indent(self.selected_lines(), true);
    }
    fn adjust_indent(&mut self, lines: Range<usize>, remove: bool) {
        let prefix = if self.insert_spaces {
            " ".repeat(self.tab_width)
        } else {
            "\t".into()
        };
        let mut out = String::with_capacity(self.text.len());
        let mut shifts = Vec::with_capacity(self.line_count());
        for line in 0..self.line_count() {
            let row = &self.text[self.line_start(line)..self.line_start(line + 1)];
            let start = out.len();
            let cut = if lines.contains(&line) && remove {
                if row.starts_with('\t') {
                    1
                } else {
                    row.bytes()
                        .take(self.tab_width)
                        .take_while(|&b| b == b' ')
                        .count()
                }
            } else {
                0
            };
            let inserted = if lines.contains(&line) && !remove {
                out.push_str(&prefix);
                prefix.len()
            } else {
                0
            };
            out.push_str(&row[cut..]);
            shifts.push((start, cut, inserted));
        }
        let map = |p| {
            let i = self.line_index(p);
            let (start, cut, inserted) = shifts[i];
            start + inserted + (p - self.line_start(i)).saturating_sub(cut)
        };
        let caret = Caret {
            anchor: map(self.anchor()),
            cursor: map(self.cursor()),
        };
        let before = self.meta.clone();
        if let Some(patch) = self.diff_apply(&out) {
            self.meta.caret = caret;
            self.record(before, Some(patch));
        }
    }

    pub fn duplicate_lines(&mut self) {
        let lines = self.selected_lines();
        // Duplicate whole line bodies, keeping an unterminated final line unterminated.
        let at = self.line_start(lines.end);
        let start = self.line_start(lines.start);
        let block = &self.text[start..at];
        let final_row = lines.end == self.line_count();
        let eol_len = if final_row {
            self.eol().as_str().len()
        } else {
            0
        };
        let s = if final_row {
            format!("{}{block}", self.eol().as_str())
        } else {
            block.to_owned()
        };
        let advance = at - start + eol_len;
        let _ = self.replace_range(at..at, &s);
        let before = self.past.last().map(|edit| edit.before.caret);
        if let Some(caret) = before {
            let _ = self.set_selection(
                (caret.anchor + advance).min(self.text.len()),
                (caret.cursor + advance).min(self.text.len()),
            );
            if let Some(edit) = self.past.last_mut() {
                edit.after.caret = self.meta.caret;
            }
        }
    }
    pub fn delete_lines(&mut self) {
        let rows = self.selected_lines();
        let start = if rows.end == self.line_count() && rows.start > 0 {
            self.line_end(rows.start - 1)
        } else {
            self.line_start(rows.start)
        };
        let _ = self.replace_range(start..self.line_start(rows.end), "");
    }
    pub fn move_lines(&mut self, up: bool) {
        let r = self.selected_lines();
        let mut order: Vec<_> = (0..self.line_count()).collect();
        if up && r.start > 0 {
            order[r.start - 1..r.end].rotate_left(1);
        } else if !up && r.end < order.len() {
            order[r.start..r.end + 1].rotate_right(1);
        } else {
            return;
        }
        self.reorder_lines(&order);
    }
    pub fn sort_lines(&mut self, descending: bool) {
        let r = if self.selection().is_empty() {
            0..self.line_count()
        } else {
            self.selected_lines()
        };
        let mut order: Vec<_> = (0..self.line_count()).collect();
        // Don't sort the synthetic final row created by the final line terminator.
        let end = if r.end == self.line_count()
            && r.end > r.start + 1
            && self.line(r.end - 1).is_empty()
            && self.text.ends_with(['\r', '\n'])
        {
            r.end - 1
        } else {
            r.end
        };
        order[r.start..end].sort_by(|&a, &b| {
            let ord = self.line(a).cmp(self.line(b));
            if descending {
                ord.reverse()
            } else {
                ord
            }
        });
        self.reorder_lines(&order);
    }
    fn reorder_lines(&mut self, order: &[usize]) {
        let mut new = String::with_capacity(self.text.len());
        let mut positions = vec![(0, 0); order.len()];
        for (dest, &source) in order.iter().enumerate() {
            positions[source] = (dest, new.len());
            new.push_str(self.line(source));
            let separator = &self.text[self.line_end(dest)..self.line_start(dest + 1)];
            // Empty rows can bring a standalone CR immediately before a standalone LF.
            // Preserve the row count by using CRLF for the second separator in that case.
            if self.line(source).is_empty() && separator == "\n" && new.ends_with('\r') {
                new.push('\r');
            }
            new.push_str(separator);
        }
        let map = |p| {
            let row = self.line_index(p);
            positions[row].1 + (p - self.line_start(row)).min(self.line(row).len())
        };
        let caret = Caret {
            anchor: map(self.anchor()),
            cursor: map(self.cursor()),
        };
        let before = self.meta.clone();
        if let Some(patch) = self.diff_apply(&new) {
            self.meta.caret = caret;
            self.meta.bookmarks = before
                .bookmarks
                .iter()
                .map(|&line| positions[line].0)
                .collect();
            self.record(before, Some(patch));
        }
    }
}
