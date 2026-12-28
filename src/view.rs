//! The editing surface uses CPUI's native custom area and IME, not a browser or a hidden text box.
//! Every text range is a UTF-8 range. The projection below is shared by painting and hit testing.
use crate::{
    app::{Editor, Modal},
    chrome_preferences::{highlight_ink, over_surface},
    editing::{self, Edit},
    menu::Cmd,
    persistence::Preferences,
    preferences::{CaretShape, CurrentLine},
};
use cpui::{Color, CursorIcon, Font, Frame, Key, Rect, Response, Sizing, Ui};
use notepadcp_core::Document;
use notepadcp_plugins::TokenKind;
use std::{
    collections::{BTreeMap, BTreeSet},
    time::{Duration, Instant},
};
use unicode_segmentation::UnicodeSegmentation;
use unicode_width::UnicodeWidthStr;

const BAR: f32 = 13.;
const PAD: f32 = 5.;
const FOLD: f32 = 16.;
const MARK: f32 = 16.;
fn bookmark_width(p: &Preferences) -> f32 {
    if p.bookmark_margin { MARK } else { 0. }
}
fn fold_width(p: &Preferences) -> f32 {
    if p.fold_margin { FOLD } else { 0. }
}
fn edge_position(column: usize, text_start: f32, cell: f32, body: Rect) -> Option<f32> {
    let x = text_start + column as f32 * cell;
    (column != 0 && x >= body.x && x < body.x + body.w).then_some(x)
}

fn editor_caret_position(doc: &Document, shape: CaretShape) -> usize {
    let cursor = doc.cursor();
    if shape == CaretShape::Block
        && !doc.overwrite()
        && doc.anchor() < cursor
        && let Some((previous, _)) = doc.text()[..cursor].grapheme_indices(true).next_back()
    {
        return previous;
    }
    cursor
}
fn editor_caret_rect(
    shape: CaretShape,
    x: f32,
    y: f32,
    height: f32,
    span: f32,
    overwrite: bool,
) -> Option<Rect> {
    if shape == CaretShape::Hidden {
        return None;
    }
    if overwrite {
        return Some(Rect::new(x, y + height - 3., span, 2.));
    }
    let width = match shape {
        CaretShape::Hidden => return None,
        CaretShape::Thin => 1.,
        CaretShape::Medium => 2.,
        CaretShape::Thick => 3.,
        CaretShape::Block | CaretShape::BlockAfter => span,
    };
    Some(Rect::new(x, y + 1., width, height - 2.))
}
fn line_frame(f: &mut Frame<'_>, area: Rect, width: f32, first: bool, last: bool, color: Color) {
    let width = width.min(area.w / 2.).min(area.h / 2.);
    f.rect(Rect::new(area.x, area.y, width, area.h), color);
    f.rect(
        Rect::new(area.x + area.w - width, area.y, width, area.h),
        color,
    );
    if first {
        f.rect(Rect::new(area.x, area.y, area.w, width), color);
    }
    if last {
        f.rect(
            Rect::new(area.x, area.y + area.h - width, area.w, width),
            color,
        );
    }
}

#[derive(Clone, Copy, Debug, Default)]
struct Row {
    line: usize,
    start: usize,
    end: usize,
    continuation: usize,
}
#[derive(Clone, Copy, Debug)]
enum Drag {
    Select(usize),
    Lines(usize),
    Vertical(f32),
    Horizontal(f32),
}
pub struct View {
    pub focused: bool,
    pub reveal: bool,
    pub last_input: Instant,
    pub rect: Rect,
    pub x: f32,
    pub y: f32,
    key: Option<(u64, usize, usize, crate::preferences::WrapIndent)>,
    regions: BTreeMap<usize, usize>,
    rows: Vec<Row>,
    virtual_rows: bool,
    scroll_beyond_end: bool,
    longest: usize,
    brace: Option<(usize, usize)>,
    brace_at: Option<(usize, u64)>,
    cell: f32,
    height: f32,
    gutter: f32,
    baseline: f32,
    drag: Option<Drag>,
    preedit: String,
    preedit_cursor: usize,
    caret_on: bool,
}
impl Default for View {
    fn default() -> Self {
        Self {
            focused: false,
            reveal: true,
            last_input: Instant::now(),
            rect: Rect::new(0., 0., 0., 0.),
            x: 0.,
            y: 0.,
            key: None,
            rows: vec![],
            regions: BTreeMap::new(),
            virtual_rows: false,
            scroll_beyond_end: false,
            longest: 0,
            brace: None,
            brace_at: None,
            cell: 9.,
            height: 21.,
            gutter: 64.,
            baseline: 16.,
            drag: None,
            preedit: String::new(),
            preedit_cursor: 0,
            caret_on: true,
        }
    }
}
fn width(s: &str, col: usize, tab: usize) -> usize {
    if s == "\t" {
        tab - col % tab
    } else {
        UnicodeWidthStr::width(s).max(1)
    }
}
pub fn columns(text: &str, tab: usize) -> usize {
    columns_at(text, tab, 0)
}

fn columns_at(text: &str, tab: usize, start: usize) -> usize {
    if text.is_ascii() && !text.as_bytes().contains(&b'\t') {
        return start + text.len();
    }
    text.graphemes(true)
        .fold(start, |col, s| col + width(s, col, tab))
}

pub(crate) fn hit(text: &str, column: f32, tab: usize) -> usize {
    hit_at(text, column, tab, 0)
}

fn hit_at(text: &str, column: f32, tab: usize, start: usize) -> usize {
    if column <= start as f32 {
        return 0;
    }
    if text.is_ascii() && !text.contains('\t') {
        return ((column - start as f32).round() as usize).min(text.len());
    }
    let mut col = start;
    for (offset, s) in text.grapheme_indices(true) {
        let w = width(s, col, tab);
        if column < col as f32 + w as f32 / 2. {
            return offset;
        }
        col += w;
    }
    text.len()
}

fn project(
    text: &str,
    tab: usize,
    line: usize,
    base: usize,
    limit: usize,
    wrap: crate::preferences::WrapIndent,
    rows: &mut Vec<Row>,
) -> usize {
    use crate::preferences::WrapIndent;
    let mut start = base;
    let mut col = 0;
    let mut longest = 0;
    if limit == 0 || text.len() <= limit / 4 && !text.contains('\t') {
        rows.push(Row {
            line,
            start,
            end: base + text.len(),
            continuation: 0,
        });
        return columns(text, tab);
    }
    let leading = text
        .bytes()
        .take_while(|b| matches!(b, b' ' | b'\t'))
        .count();
    let extra = match wrap {
        WrapIndent::Default => 0,
        WrapIndent::Align => columns(&text[..leading], tab),
        WrapIndent::Indent => columns(&text[..leading], tab) + tab,
    }
    // Always leave room in a narrow split or a heavily indented source line.
    // The added width belongs only to the view; it is never added to the text.
    .min(limit / 2);
    let mut continuation = 0;
    for (i, unit) in text.grapheme_indices(true) {
        let w = width(unit, col, tab);
        if col > continuation && col + w > limit {
            rows.push(Row {
                line,
                start,
                end: base + i,
                continuation,
            });
            start = base + i;
            longest = longest.max(col);
            continuation = extra;
            col = continuation;
        }
        col += width(unit, col, tab);
    }
    rows.push(Row {
        line,
        start,
        end: base + text.len(),
        continuation,
    });
    longest.max(col)
}
impl View {
    pub fn invalidate(&mut self) {
        self.key = None;
        self.reveal = true;
    }
    /// Discard measured rows without requesting a caret reveal or changing scroll position.
    pub fn trim_display_cache(&mut self) {
        self.key = None;
        self.rows = Vec::new();
        self.regions = BTreeMap::new();
        self.virtual_rows = false;
        self.longest = 0;
        self.brace = None;
        self.brace_at = None;
    }

    fn count(&self, doc: &Document) -> usize {
        if self.virtual_rows {
            doc.line_count()
        } else {
            self.rows.len()
        }
    }
    fn row(&self, doc: &Document, index: usize) -> Row {
        if self.virtual_rows {
            Row {
                line: index,
                start: doc.line_start(index),
                end: doc.line_end(index),
                continuation: 0,
            }
        } else {
            self.rows.get(index).copied().unwrap_or_default()
        }
    }
    fn row_at(&self, doc: &Document, p: usize) -> usize {
        if self.virtual_rows {
            doc.line_index(p)
        } else {
            self.rows
                .partition_point(|r| r.start <= p)
                .saturating_sub(1)
        }
    }
    fn visible(&self) -> usize {
        ((self.rect.h - BAR).max(self.height) / self.height)
            .floor()
            .max(1.) as usize
    }
    fn max_y(&self, doc: &Document) -> f32 {
        let count = self.count(doc);
        let end = (count as f32 * self.height - (self.rect.h - BAR)).max(0.);
        if self.scroll_beyond_end {
            // The final visual row can reach the top without scrolling it away.
            end.max(count.saturating_sub(1) as f32 * self.height)
        } else {
            end
        }
    }
    fn max_x(&self) -> f32 {
        ((self.longest as f32 + 2.) * self.cell - (self.rect.w - self.gutter - BAR - 2. * PAD))
            .max(0.)
    }
    fn measure(
        &mut self,
        doc: &Document,
        prefs: &Preferences,
        folded: &mut BTreeSet<usize>,
        rect: Rect,
        ui: &Ui<'_>,
    ) {
        let metrics = ui
            .font_system()
            .metrics(crate::appearance_io::editor_font(
                &prefs.editor_family,
                prefs.font_size,
            ))
            .on_pixel_grid(ui.scale_factor());
        self.cell = metrics.cell.max(2.);
        let gap = prefs.line_gap as f32;
        self.height = (metrics.ascent + metrics.descent + gap)
            .ceil()
            .max(prefs.font_size + gap);
        self.baseline = ((self.height + metrics.ascent - metrics.descent) / 2.).round();
        self.gutter = if prefs.numbers {
            (doc.line_count().to_string().len().max(3) as f32 * self.cell + 9.).ceil()
        } else {
            0.
        } + bookmark_width(prefs)
            + fold_width(prefs);
        self.rect = rect;
        self.scroll_beyond_end = prefs.scroll_beyond_end;
        let cols = if prefs.wrap {
            ((rect.w - self.gutter - PAD * 2. - BAR) / self.cell)
                .floor()
                .max(1.) as usize
        } else {
            0
        };
        let key = (doc.revision(), cols, doc.tab_width(), prefs.wrap_indent);
        let current = doc.line_index(doc.cursor());
        if self.key.map(|k| k.0) != Some(doc.revision()) {
            self.regions = if doc.text().len() <= 2 * 1024 * 1024 {
                editing::folded_regions(doc)
            } else {
                BTreeMap::new()
            };
            folded.retain(|l| self.regions.contains_key(l));
        }
        if self.reveal && !folded.is_empty() {
            let count = folded.len();
            folded.retain(|&line| {
                current <= line || self.regions.get(&line).is_none_or(|end| current > *end)
            });
            if folded.len() != count {
                self.key = None;
            }
        }
        if self.key != Some(key) {
            self.key = Some(key);
            self.rows.clear();
            self.longest = 0;
            self.virtual_rows = cols == 0 && folded.is_empty();
            if self.virtual_rows {
                self.longest = (0..doc.line_count())
                    .map(|i| {
                        let s = doc.line(i);
                        if doc.text().len() > 2 * 1024 * 1024 {
                            s.len()
                        } else {
                            columns(s, doc.tab_width())
                        }
                    })
                    .max()
                    .unwrap_or_default();
            } else {
                let mut line = 0;
                while line < doc.line_count() {
                    self.longest = self.longest.max(project(
                        doc.line(line),
                        doc.tab_width(),
                        line,
                        doc.line_start(line),
                        cols,
                        prefs.wrap_indent,
                        &mut self.rows,
                    ));
                    line = if folded.contains(&line) {
                        self.regions.get(&line).copied().unwrap_or(line) + 1
                    } else {
                        line + 1
                    };
                }
            }
        }
        let pos = doc.cursor();
        let at = (pos, doc.revision());
        if self.brace_at != Some(at) {
            self.brace_at = Some(at);
            self.brace = if doc.text().len() <= 2 * 1024 * 1024
                && [pos, pos.saturating_sub(1)].iter().any(|&p| {
                    doc.text()
                        .as_bytes()
                        .get(p)
                        .is_some_and(|c| b"{}[]()".contains(c))
                }) {
                editing::brace_pair(doc)
            } else {
                None
            };
        }
        if self.reveal {
            let (x, y) = self.caret_xy(doc);
            let right = rect.w - BAR - PAD - self.cell;
            if x < self.gutter + PAD {
                self.x -= (self.gutter + PAD - x) + self.cell * 2.;
            } else if x > right {
                self.x += x - right + self.cell * 2.;
            }
            if y < 0. {
                self.y += y;
            } else if y + self.height > rect.h - BAR {
                self.y += y + self.height - rect.h + BAR;
            }
            if rect.w > self.gutter + 20. && rect.h > self.height {
                self.reveal = false;
            }
        }
        if prefs.wrap {
            self.x = 0.;
        }
        self.clamp(doc);
    }
    fn clamp(&mut self, doc: &Document) {
        self.x = self.x.clamp(0., self.max_x());
        self.y = self.y.clamp(0., self.max_y(doc));
    }
    pub fn line_height(&self) -> f32 {
        self.height
    }
    pub fn caret_xy(&self, doc: &Document) -> (f32, f32) {
        let (n, _, _, column) = self.caret_grid(doc, doc.cursor());
        (
            self.gutter + PAD + column as f32 * self.cell - self.x,
            n as f32 * self.height - self.y,
        )
    }
    fn caret_grid(&self, doc: &Document, position: usize) -> (usize, Row, usize, usize) {
        let n = self.row_at(doc, position);
        let row = self.row(doc, n);
        let at = position.clamp(row.start, row.end);
        let column = columns_at(
            &doc.text()[row.start..at],
            doc.tab_width(),
            row.continuation,
        );
        (n, row, at, column)
    }
    fn row_for_y(&self, doc: &Document, y: f32) -> Row {
        let n = ((y + self.y).max(0.) / self.height).floor() as usize;
        self.row(doc, n.min(self.count(doc).saturating_sub(1)))
    }
    fn at(&self, doc: &Document, row: Row, x: f32) -> usize {
        row.start
            + hit_at(
                &doc.text()[row.start..row.end],
                (x + self.x - self.gutter - PAD) / self.cell,
                doc.tab_width(),
                row.continuation,
            )
    }
    fn thumb(&self, doc: &Document, vert: bool) -> (f32, f32, f32) {
        let (span, offset, max) = if vert {
            (self.rect.h - BAR, self.y, self.max_y(doc))
        } else {
            (self.rect.w - BAR - self.gutter, self.x, self.max_x())
        };
        let span = span.max(1.);
        let length = (span * span / (span + max)).max(24.).min(span);
        let distance = span - length;
        (
            if max > 0. {
                offset * distance / max
            } else {
                0.
            },
            length,
            distance,
        )
    }
}

impl Editor {
    fn pane_index(&self, pane: usize) -> usize {
        if let Some(other) = self.secondary
            && (pane == 1) != self.right
        {
            other
        } else {
            self.current
        }
    }
    /// Transfer the actual displacement once, preserving the other pane's
    /// relative offset and never feeding its boundary clamp back to the source.
    fn sync_view_displacement(&mut self, source: usize, dx: f32, dy: f32) {
        let dx = if self.sync_horizontal_scroll { dx } else { 0. };
        let dy = if self.sync_vertical_scroll { dy } else { 0. };
        if self.secondary.is_none() || (dx == 0. && dy == 0.) {
            return;
        }
        let peer = 1 - source;
        let index = self.pane_index(peer);
        let clone = self.clone_visible() && (peer == 1) != self.right;
        let tab = &mut self.tabs[index];
        let view = if clone {
            &mut tab.clone_view.as_mut().expect("visible clone").view
        } else {
            &mut tab.view
        };
        view.x += dx;
        view.y += dy;
        view.clamp(&tab.doc);
    }

    pub fn document_area(&mut self, ui: &mut Ui<'_>, pane: usize, w: Sizing) {
        let index = self.pane_index(pane);
        let name = self.visible_tab_name(index);
        let resp = ui
            .custom_area(pane as u32, w, Sizing::FILL)
            .opaque()
            .ime()
            .keys(&[Key::Tab, Key::Insert, Key::PageUp, Key::PageDown])
            .aria_role(cpui::accesskit::Role::MultilineTextInput)
            .aria_label(name)
            .response();
        let available = self.modal == Modal::None
            && self.picker.is_none()
            && !self.closing
            && !self.document_switcher.blocks_editor();
        if self.clone_visible() && (pane == 1) != self.right {
            if available && ((ui.input().pressed && resp.hovered()) || resp.secondary_clicked()) {
                self.switch_editing_view();
            } else {
                let prefs = &self.prefs;
                let tab = &mut self.tabs[index];
                let side = tab.clone_view.as_mut().expect("visible clone");
                side.view.focused = false;
                tab.doc.exchange_view_caret(&mut side.caret);
                side.view
                    .measure(&tab.doc, prefs, &mut side.folded, resp.rect(), ui);
                tab.doc.exchange_view_caret(&mut side.caret);
                if available && resp.hovered() && !ui.input().command {
                    let before = (side.view.x, side.view.y);
                    if ui.input().shift {
                        side.view.x += ui.input().scroll;
                    } else {
                        side.view.y += ui.input().scroll;
                    }
                    side.view.x += ui.input().scroll_x;
                    side.view.clamp(&tab.doc);
                    let delta = (side.view.x - before.0, side.view.y - before.1);
                    self.sync_view_displacement(pane, delta.0, delta.1);
                }
                return;
            }
        }
        let current = index == self.current;
        if available && current && self.focus_editor {
            ui.focus(&resp);
            self.focus_editor = false;
        }
        let rect = resp.rect();
        {
            let tab = &mut self.tabs[index];
            tab.view
                .measure(&tab.doc, &self.prefs, &mut tab.folded, rect, ui);
            tab.view.focused = resp.focused() && available;
            if current && !tab.view.focused {
                self.completion = None;
            }
        }
        if available {
            if (ui.input().pressed && resp.hovered()) || resp.secondary_clicked() {
                self.activate_in_pane(
                    index,
                    if self.secondary.is_none() {
                        usize::from(self.right)
                    } else {
                        pane
                    },
                );
            }
            if let Some(pinch) = ui.pinch_on(&resp) {
                self.prefs.font_size = (self.prefs.font_size * pinch.factor).clamp(8., 48.);
                self.apply_settings();
            }
            if resp.hovered() || self.tabs[index].view.drag.is_some() {
                let before = (self.tabs[index].view.x, self.tabs[index].view.y);
                self.pointer(ui, index, &resp);
                let after = &self.tabs[index].view;
                let delta = (after.x - before.0, after.y - before.1);
                self.sync_view_displacement(pane, delta.0, delta.1);
            }
            if index == self.current && resp.focused() {
                self.input(ui, &resp);
            }
        }
        if self.tabs.get(index).is_none() {
            return;
        }
        let tab = &mut self.tabs[index];
        tab.update(&self.plugins);
        tab.view
            .measure(&tab.doc, &self.prefs, &mut tab.folded, rect, ui);
        let v = &mut tab.view;
        v.preedit.clear();
        if v.focused
            && let Some(ime) = ui.ime_on(&resp)
        {
            v.preedit.push_str(ime.preedit());
            v.preedit_cursor = ime
                .preedit_cursor()
                .map(|r| r.start)
                .unwrap_or(v.preedit.len());
            let (x, y) = v.caret_xy(&tab.doc);
            let offset =
                columns(&v.preedit[..v.preedit_cursor], tab.doc.tab_width()) as f32 * v.cell;
            ui.set_ime_caret(&resp, Rect::new(x + offset, y, 1., v.height));
            let blink = self.prefs.caret_blink as u64;
            let elapsed = v.last_input.elapsed().as_millis();
            v.caret_on = blink == 0
                || (elapsed / u128::from(blink)).is_multiple_of(2)
                || !v.preedit.is_empty();
            if blink != 0 && (self.prefs.caret_shape != CaretShape::Hidden || !v.preedit.is_empty())
            {
                ui.request_repaint_after(Duration::from_millis(
                    blink - (elapsed % u128::from(blink)) as u64,
                ));
            }
        }
        ui.context_menu(&resp).children(|ui| {
            self.items(
                ui,
                &[Cmd::Cut, Cmd::Copy, Cmd::Paste, Cmd::Delete, Cmd::SelectAll],
            );
            ui.menu_separator();
            self.items(
                ui,
                &[
                    Cmd::Duplicate,
                    Cmd::DeleteLine,
                    Cmd::ToggleComment,
                    Cmd::Bookmark,
                ],
            );
            ui.menu_separator();
            self.items(ui, &[Cmd::Find, Cmd::Replace, Cmd::ReadOnly]);
            if index == self.current && available {
                self.plugin_context_menu(ui);
            }
        });
    }
    fn typed_pair(&self, text: &str, composing: bool) -> Option<Edit> {
        let tab = self.tab();
        let doc = &tab.doc;
        if composing
            || !tab.view.preedit.is_empty()
            || tab.read_only
            || doc.overwrite()
            || !doc.selection().is_empty()
            || tab.multi.active(doc)
        {
            return None;
        }
        let mut chars = text.chars();
        let typed = chars.next()?;
        if chars.next().is_some() {
            return None;
        }
        let (before, after) = doc.text().split_at(doc.cursor());
        let close = self
            .prefs
            .auto_pairs
            .closing(typed, before, after, tab.lang(&self.plugins))?;
        Some(Edit::InsertPair { typed, close })
    }

    fn input(&mut self, ui: &mut Ui<'_>, resp: &Response) {
        let shift = ui.input().shift;
        let command = ui.input().command;
        // Key-down shortcuts carry Alt even on hosts that do not expose it for pointer events.
        for (binding, dx, dy) in [
            ("alt-shift-up", 0, -1),
            ("alt-shift-down", 0, 1),
            ("alt-shift-left", -1, 0),
            ("alt-shift-right", 1, 0),
        ] {
            if cpui::Shortcut::parse(binding).is_some_and(|s| ui.input().shortcuts.contains(&s)) {
                self.completion = None;
                let tab = self.tab_mut();
                tab.multi.step(&mut tab.doc, dx, dy);
                tab.reveal();
                return;
            }
        }
        if self.tab().multi.active(self.doc()) && ui.take_key(Key::Escape) {
            self.tab_mut().multi.clear();
            return;
        }
        #[cfg(target_os = "macos")]
        if ui.input().shortcuts.contains(&cpui::Shortcut::command('y')) {
            self.command(ui, Cmd::Redo);
            return;
        }
        if let Some(ime) = ui.ime_on(resp) {
            let text = ime.text();
            if !text.is_empty() {
                if ime.pasted() {
                    self.insert_paste(text);
                } else {
                    let suggest = self.completion.is_some();
                    let paired = self.typed_pair(text, !ime.preedit().is_empty());
                    self.apply_edit(paired.unwrap_or_else(|| Edit::Insert(text.to_string())));
                    if (suggest || self.prefs.autocomplete)
                        && text.chars().count() == 1
                        && text
                            .chars()
                            .next()
                            .is_some_and(|c| c.is_alphanumeric() || c == '_')
                    {
                        self.complete(false);
                    }
                }
            }
            if !ime.preedit().is_empty() {
                self.completion = None;
                return;
            }
        }
        if let Some(text) = ui.dropped_text() {
            self.insert_paste(text);
        }
        let keys = ui.input().keys.clone();
        for key in keys {
            if !ui.key_pressed_on(resp, key) {
                continue;
            }
            // CPUI runs its default focus traversal after layout. This is an editor:
            // Tab and Shift+Tab belong to indentation/completion, never the next toolbar button.
            if key == Key::Tab {
                let modified = ui.input().shortcuts.iter().any(|shortcut| {
                    shortcut.key == cpui::KeyCode::Named(Key::Tab)
                        && (shortcut.mods.ctrl || shortcut.mods.cmd || shortcut.mods.alt)
                });
                ui.take_key(Key::Tab);
                if command || modified {
                    // Control+Tab belongs to the document switcher. If CPUI
                    // also delivers an OS-oriented Command/Alt+Tab, it must
                    // not be mistaken for editor indentation.
                    continue;
                }
            }
            if !command && !shift && self.completion_key(key) {
                continue;
            }
            if command && matches!(key, Key::Up | Key::Down) {
                if shift {
                    self.command(
                        ui,
                        if key == Key::Up {
                            Cmd::MoveUp
                        } else {
                            Cmd::MoveDown
                        },
                    );
                } else {
                    let v = &mut self.tab_mut().view;
                    v.y += if key == Key::Up { -v.height } else { v.height };
                }
                continue;
            }
            let choose = |a, b| if shift { b } else { a };
            let op = match key {
                Key::Cut | Key::Copy | Key::Undo | Key::Redo => {
                    let c = match key {
                        Key::Cut => Cmd::Cut,
                        Key::Copy => Cmd::Copy,
                        Key::Undo => Cmd::Undo,
                        _ => Cmd::Redo,
                    };
                    self.command(ui, c);
                    continue;
                }
                Key::SelectAll => Edit::SelectAll,
                Key::Backspace => {
                    if command {
                        Edit::WordBack
                    } else {
                        Edit::Backspace
                    }
                }
                Key::Delete => {
                    if command {
                        Edit::WordDelete
                    } else {
                        Edit::Delete
                    }
                }
                Key::Enter => Edit::Newline,
                Key::Tab => choose(Edit::Tab, Edit::Unindent),
                Key::Insert => {
                    if !shift && !command {
                        let overwrite = self.doc().overwrite();
                        self.doc_mut().set_overwrite(!overwrite);
                    }
                    continue;
                }
                Key::Left => choose(Edit::GoLeft, Edit::SelectLeft),
                Key::Right => choose(Edit::GoRight, Edit::SelectRight),
                Key::WordLeft => choose(Edit::GoWordLeft, Edit::SelectWordLeft),
                Key::WordRight => choose(Edit::GoWordRight, Edit::SelectWordRight),
                Key::Up | Key::Down if self.prefs.wrap || !self.tab().folded.is_empty() => {
                    self.vertical(key == Key::Up, 1, shift);
                    continue;
                }
                Key::Up => choose(Edit::GoUp, Edit::SelectUp),
                Key::Down => choose(Edit::GoDown, Edit::SelectDown),
                Key::Home if command => choose(Edit::GoStart, Edit::SelectStart),
                Key::End if command => choose(Edit::GoEndDoc, Edit::SelectEndDoc),
                Key::Home => choose(Edit::GoHome, Edit::SelectHome),
                Key::End => choose(Edit::GoEnd, Edit::SelectEnd),
                Key::PageUp | Key::PageDown => {
                    self.vertical(
                        key == Key::PageUp,
                        self.tab().view.visible().saturating_sub(1).max(1),
                        shift,
                    );
                    continue;
                }
                _ => continue,
            };
            self.apply_edit(op);
        }
    }
    fn vertical(&mut self, up: bool, count: usize, shift: bool) {
        let tab = self.tab_mut();
        let d = &mut tab.doc;
        let v = &tab.view;
        let row = v.row_at(d, d.cursor());
        let (x, _) = v.caret_xy(d);
        let index = if up {
            row.saturating_sub(count)
        } else {
            (row + count).min(v.count(d).saturating_sub(1))
        };
        let target = v.at(d, v.row(d, index), x);
        let _ = d.set_selection(if shift { d.anchor() } else { target }, target);
        tab.reveal();
    }
    fn pointer(&mut self, ui: &mut Ui<'_>, index: usize, resp: &Response) {
        let Some((px, py)) = ui.pointer() else {
            if !ui.input().down {
                self.tabs[index].view.drag = None;
            }
            return;
        };
        let area = resp.rect();
        if index == self.current
            && let Some(c) = &self.completion
        {
            if let Some(opt) = c.hit(&self.tabs[index], area, px, py) {
                ui.set_cursor(CursorIcon::Pointer);
                if ui.input().pressed {
                    self.accept_completion(opt);
                }
                return;
            }
            if ui.input().pressed || ui.input().scroll != 0. || ui.input().scroll_x != 0. {
                self.completion = None;
            }
        }
        let (x, y) = (px - area.x, py - area.y);
        let tab = &mut self.tabs[index];
        let d = &mut tab.doc;
        let v = &mut tab.view;
        if resp.hovered() {
            ui.set_cursor(if x >= area.w - BAR || y >= area.h - BAR {
                CursorIcon::Default
            } else if x < v.gutter {
                CursorIcon::Pointer
            } else {
                CursorIcon::Text
            });
            if !ui.input().command {
                if ui.input().shift {
                    v.x += ui.input().scroll;
                } else {
                    v.y += ui.input().scroll;
                }
                v.x += ui.input().scroll_x;
            }
        }
        v.clamp(d);
        let row = v.row_for_y(d, y);
        if (ui.input().pressed && resp.hovered()) || resp.secondary_clicked() {
            self.completion = None;
            if ui.input().command
                && !resp.secondary_clicked()
                && x >= v.gutter
                && x < area.w - BAR
                && y < area.h - BAR
            {
                let pos = v.at(d, row, x);
                if ui.input().shift {
                    tab.multi.to(d, pos);
                } else {
                    tab.multi.add(d, pos);
                }
                v.last_input = Instant::now();
                v.drag = None;
                ui.grab(resp);
                return;
            }
            if resp.secondary_clicked()
                && self.prefs.keep_right_click_selection
                && x >= v.gutter
                && x < area.w - BAR
                && y < area.h - BAR
                && (!d.selection().is_empty() || tab.multi.active(d))
            {
                v.last_input = Instant::now();
                return; // Let the normal context-menu handler consume the click.
            }
            if x < area.w - BAR && y < area.h - BAR {
                tab.multi.clear();
            }
            if x >= area.w - BAR || y >= area.h - BAR {
                let vert = x >= area.w - BAR;
                let (start, len, distance) = v.thumb(d, vert);
                let at = if vert { y } else { x - v.gutter };
                let grab = if (start..start + len).contains(&at) {
                    at - start
                } else {
                    len / 2.
                };
                if distance > 0. {
                    v.drag = Some(if vert {
                        Drag::Vertical(grab)
                    } else {
                        Drag::Horizontal(grab)
                    });
                }
            } else if x < v.gutter - fold_width(&self.prefs) - bookmark_width(&self.prefs) {
                let _ = d.set_selection(d.line_start(row.line), d.line_start(row.line + 1));
                v.drag = Some(Drag::Lines(row.line));
            } else if x < v.gutter - fold_width(&self.prefs) {
                d.toggle_bookmark(row.line);
            } else if x < v.gutter {
                if v.regions.contains_key(&row.line) {
                    if !tab.folded.remove(&row.line) {
                        tab.folded.insert(row.line);
                    }
                    let cursor = d.line_index(d.cursor());
                    if tab.folded.contains(&row.line)
                        && cursor > row.line
                        && cursor <= v.regions[&row.line]
                    {
                        d.jump(row.line, 0, false);
                    }
                    v.key = None;
                }
            } else {
                let pos = v.at(d, row, x);
                if !resp.secondary_clicked() || !d.selection().contains(&pos) {
                    let anchor = if ui.input().shift { d.anchor() } else { pos };
                    let _ = d.set_selection(anchor, pos);
                    if !resp.secondary_clicked() {
                        v.drag = Some(Drag::Select(anchor));
                    }
                }
            }
            v.last_input = Instant::now();
            ui.grab(resp);
        }
        if ui.input().down
            && let Some(drag) = v.drag
        {
            match drag {
                Drag::Select(anchor) => {
                    if y < 0. {
                        v.y -= v.height;
                    } else if y > area.h - BAR {
                        v.y += v.height;
                    }
                    if x < v.gutter {
                        v.x -= v.cell;
                    } else if x > area.w - BAR {
                        v.x += v.cell;
                    }
                    v.clamp(d);
                    let _ = d.set_selection(anchor, v.at(d, v.row_for_y(d, y), x));
                    if y < 0. || y > area.h - BAR || x < v.gutter || x > area.w - BAR {
                        ui.request_repaint_after(Duration::from_millis(30));
                    }
                }
                Drag::Lines(origin) => {
                    let start = origin.min(row.line);
                    let end = origin.max(row.line);
                    let _ = d.set_selection(d.line_start(start), d.line_start(end + 1));
                }
                Drag::Vertical(grab) => {
                    let (_, _, distance) = v.thumb(d, true);
                    v.y = (y - grab) / distance.max(1.) * v.max_y(d);
                }
                Drag::Horizontal(grab) => {
                    let (_, _, distance) = v.thumb(d, false);
                    v.x = (x - v.gutter - grab) / distance.max(1.) * v.max_x();
                }
            }
        }
        if !ui.input().down || ui.input().released {
            v.drag = None;
        }
        if !ui.input().command && x >= v.gutter && x < area.w - BAR && y < area.h - BAR {
            match resp.clicks() {
                2 => {
                    let r = d.word_range(v.at(d, row, x));
                    let _ = d.set_selection(r.start, r.end);
                }
                3.. => {
                    let _ = d.set_selection(d.line_start(row.line), d.line_start(row.line + 1));
                }
                _ => {}
            }
        }
        v.clamp(d);
    }
}
impl Editor {
    pub fn paint_document(&self, pane: usize, f: &mut Frame<'_>, area: Rect) {
        let Some(tab) = self.tabs.get(self.pane_index(pane)) else {
            return;
        };
        let sibling = if self.clone_visible() && (pane == 1) != self.right {
            tab.clone_view.as_ref()
        } else {
            None
        };
        let active = tab.id == self.tab().id && sibling.is_none();
        let markdown = self.markdown_document_palette(tab);
        let (sk, theme) = markdown.unwrap_or_else(|| (self.skin(), self.current_palette()));
        let v = sibling.map_or(&tab.view, |side| &side.view);
        let folded = sibling.map_or(&tab.folded, |side| &side.folded);
        let d = &tab.doc;
        let font =
            crate::appearance_io::editor_font(&self.prefs.editor_family, self.prefs.font_size);
        let line_font = crate::appearance_io::editor_font(
            &self.prefs.editor_family,
            (self.prefs.font_size - 1.).max(8.),
        );
        let left = area.x + v.gutter;
        let text_start = left + PAD - v.x;
        let body = Rect::new(
            left,
            area.y,
            (area.w - v.gutter - BAR).max(0.),
            (area.h - BAR).max(0.),
        );
        let gutter = Rect::new(area.x, area.y, v.gutter, body.h);
        let (anchor, cursor) = sibling.map_or((d.anchor(), d.cursor()), |side| {
            (d.view_position(side.caret.0), d.view_position(side.caret.1))
        });
        let cursor_line = d.line_index(cursor);
        let selected = anchor.min(cursor)..anchor.max(cursor);
        let multi = sibling.is_none() && tab.multi.active(d);
        let marked = if self.search.marked_tab == Some((tab.id, d.revision())) {
            self.search.marked.as_slice()
        } else {
            &[]
        };
        let word = if self.prefs.highlight_word
            && !selected.is_empty()
            && selected.len() <= 96
            && !d.selected_text().contains(char::is_whitespace)
        {
            d.selected_text()
        } else {
            ""
        };
        let line_indicator = self.prefs.current_line_indicator();
        let line_fill = if let Some(modern) = sk.modern {
            modern.line_highlight
        } else if sk.classic && !sk.dark {
            Color::hex(0xe8e8ff)
        } else {
            sk.paper.mix(sk.accent, 0.10)
        };
        let highlight_colors = [
            sk.modern
                .filter(|_| !active || !v.focused)
                .map_or(sk.selected, |p| p.inactive_selection),
            sk.modern
                .map_or(sk.paper.mix(Color::hex(0xffad18), 0.42), |p| p.marked),
            sk.modern
                .map_or(sk.paper.mix(Color::hex(0x39cf7b), 0.35), |p| p.word),
            sk.modern.map_or(sk.paper.mix(sk.accent, 0.25), |p| p.brace),
        ];
        let base_colors = [
            sk.ink,
            Color::hex(theme.keyword),
            Color::hex(theme.string),
            Color::hex(theme.comment),
            Color::hex(theme.number),
            Color::hex(theme.markup),
        ];
        let markdown_inks = self
            .resolved_markdown_preset(tab)
            .unwrap_or_else(|| crate::markdown::Preset::from_system(sk.dark))
            .inks();
        let token_colors: [Color; 16] = std::array::from_fn(|index| {
            if index == 15 {
                Color::hex(theme.accent)
            } else {
                base_colors
                    .get(index)
                    .copied()
                    .unwrap_or_else(|| markdown_inks[index - 6])
            }
        });
        let surfaces = [sk.paper, over_surface(sk.paper, line_fill)];
        let normal_inks = if markdown.is_some() {
            surfaces.map(|surface| token_colors.map(|ink| highlight_ink(ink, surface)))
        } else {
            [token_colors; 2]
        };
        let highlight_inks = (markdown.is_some() || (sk.modern.is_some() && !sk.dark)).then(|| {
            surfaces.map(|under| {
                highlight_colors.map(|layer| {
                    let background = over_surface(under, layer);
                    token_colors.map(|ink| highlight_ink(ink, background))
                })
            })
        });
        let edge = sk.line;
        let first = (v.y / v.height).floor().max(0.) as usize;
        let last = (first + v.visible() + 2).min(v.count(d));
        f.rect(area, sk.paper);
        self.paint_background(f, body);
        f.rect(gutter, sk.gutter);
        if v.gutter > 0. {
            f.rect(Rect::new(left - 1., area.y, 1., body.h), sk.line);
        }
        if let Some(x) = edge_position(self.prefs.edge_column, text_start, v.cell, body) {
            f.rect(
                Rect::new(x, area.y, 1., body.h),
                sk.modern.map_or(sk.paper.mix(sk.accent, 0.23), |p| p.ruler),
            );
        }
        f.within(Rect::new(area.x, area.y, area.w, body.h), |f| {
            for n in first..last {
                let r = v.row(d, n);
                if r.end > d.text().len()
                    || !d.text().is_char_boundary(r.start)
                    || !d.text().is_char_boundary(r.end)
                {
                    continue;
                }
                let y = area.y + n as f32 * v.height - v.y;
                let baseline = y + v.baseline;
                let current = r.line == cursor_line && active;
                let first_segment = r.start == d.line_start(r.line);
                let current_fill = line_indicator == CurrentLine::Background && current;
                if current_fill {
                    f.rect(Rect::new(left, y, body.w, v.height), line_fill);
                }
                if line_indicator != CurrentLine::None
                    && current
                    && let Some(x) = edge_position(self.prefs.edge_column, text_start, v.cell, body)
                {
                    f.rect(
                        Rect::new(x, y, 1., v.height),
                        sk.modern.map_or(sk.paper.mix(sk.accent, 0.28), |p| p.ruler),
                    );
                }
                if first_segment {
                    if self.prefs.numbers {
                        let num = (r.line + 1).to_string();
                        let num_x = left
                            - fold_width(&self.prefs)
                            - bookmark_width(&self.prefs)
                            - 5.
                            - f.measure(line_font, &num);
                        f.text(
                            line_font,
                            (num_x, baseline),
                            &num,
                            if current {
                                sk.modern.map_or(sk.ink, |p| p.line_number_active)
                            } else {
                                sk.margin
                            },
                            gutter,
                        );
                    }
                    if self.prefs.bookmark_margin && d.bookmarks().contains(&r.line) {
                        f.rounded(
                            Rect::new(
                                left - fold_width(&self.prefs) - MARK + 2.,
                                y + (v.height - 11.) / 2.,
                                11.,
                                11.,
                            ),
                            6.,
                            if sk.classic && !sk.dark {
                                Color::hex(0x1974dd)
                            } else {
                                sk.accent
                            },
                        );
                    }
                    if self.prefs.fold_margin && v.regions.contains_key(&r.line) {
                        let x = left - FOLD + 2.;
                        let top = (y + (v.height - 11.) / 2.).round();
                        f.rounded(Rect::new(x, top, 11., 11.), 1., sk.margin);
                        f.rounded(Rect::new(x + 1., top + 1., 9., 9.), 1., sk.gutter);
                        f.rect(Rect::new(x + 2., top + 5., 7., 1.), sk.margin);
                        if folded.contains(&r.line) {
                            f.rect(Rect::new(x + 5., top + 2., 1., 7.), sk.margin);
                        }
                    }
                } else {
                    f.text(
                        Font::ui(10.),
                        (left - 13., baseline),
                        "↳",
                        sk.margin,
                        gutter,
                    );
                }
                f.within(body, |f| {
                    let raw = &d.text()[r.start..r.end];
                    let mut col = r.continuation;
                    // Skip long ASCII prefixes without shaping thousands of off-screen glyphs.
                    let ascii_start = if raw.len() > 1024 && raw.is_ascii() && !raw.contains('\t') {
                        ((v.x / v.cell).floor() as usize)
                            .saturating_sub(1)
                            .min(raw.len())
                    } else {
                        0
                    };
                    col += ascii_start;
                    let mut leading = first_segment && ascii_start == 0;
                    let mut token = tab
                        .syntax
                        .partition_point(|t| t.range.end <= r.start + ascii_start);
                    let mut mark = marked.partition_point(|m| m.end <= r.start + ascii_start);
                    let mut occurrence_end = 0;
                    for (offset, unit) in raw[ascii_start..].grapheme_indices(true) {
                        let byte = r.start + ascii_start + offset;
                        let cells = width(unit, col, d.tab_width());
                        let x = text_start + v.cell * col as f32;
                        if x >= body.x + body.w {
                            break;
                        }
                        if !unit.chars().all(char::is_whitespace) {
                            leading = false;
                        }
                        if x + cells as f32 * v.cell <= left {
                            col += cells;
                            continue;
                        }
                        if leading
                            && self.prefs.indent_guides
                            && col > 0
                            && col % d.tab_width() == 0
                        {
                            let mut yy = 0.;
                            while yy < v.height {
                                f.rect(
                                    Rect::new(x, y + yy, 1., 1.),
                                    sk.modern.map_or(sk.margin.alpha(0.45), |p| p.indent),
                                );
                                yy += 3.;
                            }
                        }
                        while token < tab.syntax.len() && tab.syntax[token].range.end <= byte {
                            token += 1;
                        }
                        while mark < marked.len() && marked[mark].end <= byte {
                            mark += 1;
                        }
                        let kind = tab
                            .syntax
                            .get(token)
                            .filter(|h| h.range.contains(&byte))
                            .map(|h| h.kind);
                        let cell = Rect::new(x, y, v.cell * cells as f32, v.height);
                        if !word.is_empty()
                            && occurrence_end <= byte
                            && d.text()[byte..].starts_with(word)
                        {
                            occurrence_end = byte + word.len();
                        }
                        let bracket = v.brace.is_some_and(|(a, b)| a == byte || b == byte);
                        let highlight =
                            if selected.contains(&byte) || (multi && tab.multi.contains(byte)) {
                                Some(0)
                            } else if marked.get(mark).is_some_and(|m| m.contains(&byte)) {
                                Some(1)
                            } else if occurrence_end > byte {
                                Some(2)
                            } else if bracket {
                                Some(3)
                            } else {
                                None
                            };
                        if let Some(index) = highlight {
                            f.rect(cell, highlight_colors[index]);
                            if index == 3 {
                                f.rect(
                                    Rect::new(x, y + v.height - 2., cell.w, 1.),
                                    sk.modern.map_or(sk.accent, |p| p.brace_edge),
                                );
                            }
                        }
                        let style_index = match kind {
                            None => 0,
                            Some(TokenKind::Keyword) => 1,
                            Some(TokenKind::String) => 2,
                            Some(TokenKind::Comment) => 3,
                            Some(TokenKind::Number) => 4,
                            Some(TokenKind::Markup) => 5,
                            Some(TokenKind::MarkdownHeading) => 6,
                            Some(TokenKind::MarkdownLink) => 7,
                            Some(TokenKind::MarkdownDestination) => 8,
                            Some(TokenKind::MarkdownStrong) => 9,
                            Some(TokenKind::MarkdownEmphasis) => 10,
                            Some(TokenKind::MarkdownStrongEmphasis) => 11,
                            Some(TokenKind::MarkdownStrike) => 12,
                            Some(TokenKind::MarkdownMarker) => 13,
                            Some(TokenKind::MarkdownFence) => 14,
                            Some(TokenKind::Operator) => 15,
                        };
                        let row = usize::from(current_fill);
                        let ink = highlight_inks
                            .as_ref()
                            .zip(highlight)
                            .map_or(normal_inks[row][style_index], |(map, kind)| {
                                map[row][kind][style_index]
                            });
                        match unit {
                            "\t" => {
                                if self.prefs.whitespace {
                                    f.text(
                                        font,
                                        (x, baseline),
                                        "→",
                                        sk.modern.map_or(sk.margin, |p| p.space),
                                        body,
                                    );
                                }
                            }
                            " " => {
                                if self.prefs.whitespace {
                                    f.cell_char(
                                        font,
                                        (x, baseline),
                                        v.cell,
                                        1,
                                        '·',
                                        sk.margin,
                                        body,
                                    );
                                }
                            }
                            _ => {
                                let glyph = match kind {
                                    Some(TokenKind::MarkdownStrongEmphasis) => font.bold().italic(),
                                    Some(TokenKind::MarkdownEmphasis) => font.italic(),
                                    Some(
                                        TokenKind::MarkdownHeading | TokenKind::MarkdownStrong,
                                    ) => font.bold(),
                                    Some(TokenKind::Keyword) if sk.classic => font.bold(),
                                    _ => font,
                                };
                                let c = unit.chars().next().unwrap();
                                if c.len_utf8() == unit.len() {
                                    f.cell_char(
                                        glyph,
                                        (x, baseline),
                                        v.cell,
                                        cells,
                                        if c.is_control() { '□' } else { c },
                                        ink,
                                        body,
                                    );
                                } else {
                                    f.cell_text(
                                        glyph,
                                        (x, baseline),
                                        v.cell,
                                        cells,
                                        unit,
                                        ink,
                                        body,
                                    );
                                }
                            }
                        }
                        if kind == Some(TokenKind::MarkdownDestination) {
                            f.rect(Rect::new(x, baseline + 2., cell.w, 1.), ink);
                        } else if kind == Some(TokenKind::MarkdownStrike) {
                            f.rect(
                                Rect::new(x, baseline - self.prefs.font_size * 0.27, cell.w, 1.),
                                ink,
                            );
                        }
                        col += cells;
                    }
                    if multi && active && v.focused && v.caret_on {
                        let begin = tab.multi.spans.partition_point(|s| s.range.end < r.start);
                        for s in tab.multi.spans[begin..]
                            .iter()
                            .take_while(|s| s.range.end <= r.end)
                        {
                            let pos = s.range.end;
                            if (pos == cursor && s.pad == 0) || v.row_at(d, pos) != n {
                                continue;
                            }
                            let column =
                                columns_at(&d.text()[r.start..pos], d.tab_width(), r.continuation)
                                    + s.pad;
                            let unit = d.text()[pos..r.end]
                                .graphemes(true)
                                .next()
                                .unwrap_or_default();
                            let span = width(unit, column, d.tab_width()) as f32 * v.cell;
                            if let Some(rect) = editor_caret_rect(
                                self.prefs.caret_shape,
                                text_start + v.cell * column as f32,
                                y,
                                v.height,
                                span,
                                d.overwrite(),
                            ) {
                                let color = Color::hex(theme.caret);
                                f.rect(
                                    rect,
                                    if matches!(
                                        self.prefs.caret_shape,
                                        CaretShape::Block | CaretShape::BlockAfter
                                    ) && !d.overwrite()
                                    {
                                        color.alpha(0.58)
                                    } else {
                                        color
                                    },
                                );
                            }
                        }
                    }
                    let end = text_start + v.cell * col as f32;
                    if r.end == d.line_end(r.line) && r.line + 1 < d.line_count() {
                        if selected.start <= r.end && selected.end > r.end {
                            f.rect(
                                Rect::new(end, y, v.cell, v.height),
                                sk.modern
                                    .filter(|_| !active || !v.focused)
                                    .map_or(sk.selected, |p| p.inactive_selection),
                            );
                        }
                        if self.prefs.eol_markers {
                            let br = &d.text()[r.end..d.line_start(r.line + 1)];
                            let viz = match br {
                                "\r\n" => "CR LF",
                                "\r" => "CR",
                                _ => "LF",
                            };
                            let small = Font::ui(9.);
                            let badge = self.prefs.eol_marker_style
                                == crate::preferences::EolMarkerStyle::Badge;
                            if badge {
                                let w = f.measure(small, viz) + 5.;
                                f.rounded(
                                    Rect::new(end + 2., y + (v.height - 13.) / 2., w, 13.),
                                    2.,
                                    sk.margin,
                                );
                            }
                            f.text(
                                small,
                                (end + 4., y + v.height / 2. + 3.),
                                viz,
                                if badge { sk.paper } else { sk.margin },
                                body,
                            );
                        }
                    }
                    if folded.contains(&r.line) && r.end == d.line_end(r.line) {
                        let tag = format!(
                            "  ···  {}",
                            v.regions.get(&r.line).copied().unwrap_or(r.line) - r.line
                        );
                        let muted = Font::ui(11.);
                        f.text(muted, (end + 4., baseline), &tag, sk.accent, body);
                        f.rect(Rect::new(body.x, y + v.height - 1., body.w, 1.), sk.line);
                    }
                });
                if current && line_indicator == CurrentLine::Frame {
                    f.within(body, |f| {
                        line_frame(
                            f,
                            Rect::new(left, y, body.w, v.height),
                            self.prefs.line_frame_width as f32,
                            first_segment,
                            r.end == d.line_end(r.line),
                            sk.paper.mix(sk.accent, 0.68),
                        )
                    });
                }
            }
            if active && v.focused {
                let composing = !v.preedit.is_empty();
                let shape = if composing {
                    CaretShape::Thin
                } else {
                    self.prefs.caret_shape
                };
                let position = editor_caret_position(d, shape);
                let (n, row, cell_position, column) = v.caret_grid(d, position);
                let x = text_start + column as f32 * v.cell;
                let y = area.y + n as f32 * v.height - v.y;
                let unit = d.text()[cell_position..row.end]
                    .graphemes(true)
                    .next()
                    .unwrap_or_default();
                let cells = width(unit, column, d.tab_width());
                let overwrite = d.overwrite() && !composing;
                f.within(body, |f| {
                    let mut caret = x;
                    if composing {
                        let needed = f.measure(font, &v.preedit);
                        f.rect(Rect::new(x, y, needed + 3., v.height), sk.paper);
                        f.text(font, (x, y + v.baseline), &v.preedit, sk.ink, body);
                        f.rect(Rect::new(x, y + v.height - 1., needed, 1.), sk.accent);
                        caret += f.measure(font, &v.preedit[..v.preedit_cursor]);
                    }
                    if v.caret_on
                        && let Some(rect) = editor_caret_rect(
                            shape,
                            caret,
                            y,
                            v.height,
                            cells as f32 * v.cell,
                            overwrite,
                        )
                    {
                        f.rect(rect, Color::hex(theme.caret));
                        if !overwrite
                            && matches!(shape, CaretShape::Block | CaretShape::BlockAfter)
                            && !unit.is_empty()
                            && unit != "\t"
                        {
                            let text = if unit.starts_with(char::is_control) {
                                "□"
                            } else {
                                unit
                            };
                            f.cell_text(
                                font,
                                (caret, y + v.baseline),
                                v.cell,
                                cells,
                                text,
                                sk.paper,
                                body,
                            );
                        }
                    }
                });
            }
        });
        f.rect(Rect::new(body.x + body.w, area.y, BAR, area.h), sk.surface);
        f.rect(Rect::new(area.x, area.y + body.h, area.w, BAR), sk.surface);
        let thumb = sk
            .modern
            .map_or(sk.paper.mix(sk.ink, 0.29), |p| p.scroll_thumb);
        if v.max_y(d) > 0. {
            let (top, len, _) = v.thumb(d, true);
            f.rounded(
                Rect::new(area.x + area.w - BAR + 2., area.y + top, BAR - 4., len),
                if sk.classic { 1. } else { 5. },
                thumb,
            );
            for &line in d.bookmarks().iter().take(500) {
                let y = area.y + body.h * line as f32 / d.line_count() as f32;
                f.rect(
                    Rect::new(area.x + area.w - 4., y, 4., 2.),
                    sk.modern.map_or(sk.accent, |p| p.marked_border),
                );
            }
        }
        if !self.prefs.wrap && v.max_x() > 0. {
            let (start, len, _) = v.thumb(d, false);
            f.rounded(
                Rect::new(left + start, area.y + area.h - BAR + 2., len, BAR - 4.),
                if sk.classic { 1. } else { 5. },
                thumb,
            );
        }
        f.rect(
            Rect::new(area.x, area.y + body.h, area.w, 1.),
            edge.alpha(0.5),
        );
        if active && let Some(c) = &self.completion {
            c.draw(tab, sk, f, area);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn block_and_block_after_respect_the_selection_direction() {
        let mut doc = Document::from_text("ab界c");
        doc.set_selection(0, 5).unwrap();
        assert_eq!(editor_caret_position(&doc, CaretShape::Block), 2);
        assert_eq!(editor_caret_position(&doc, CaretShape::BlockAfter), 5);
        doc.set_selection(5, 2).unwrap();
        assert_eq!(editor_caret_position(&doc, CaretShape::Block), 2);
        assert_eq!(editor_caret_position(&doc, CaretShape::BlockAfter), 2);
        let r = editor_caret_rect(CaretShape::Thick, 10., 20., 18., 16., false).unwrap();
        assert_eq!((r.x, r.y, r.w, r.h), (10., 21., 3., 16.));
        let r = editor_caret_rect(CaretShape::Thick, 10., 20., 18., 16., true).unwrap();
        assert_eq!((r.x, r.y, r.w, r.h), (10., 35., 16., 2.));
        assert!(editor_caret_rect(CaretShape::Hidden, 10., 20., 18., 16., false).is_none());
    }

    #[test]
    fn grapheme_projection() {
        let s = "A\t中e\u{301}🥽";
        assert_eq!(columns(s, 4), 9);
        assert_eq!(hit(s, 3.9, 4), 2);
        assert_eq!(hit(s, 5.8, 4), 5);
        let mut rows = vec![];
        project(
            s,
            4,
            1,
            0,
            4,
            crate::preferences::WrapIndent::Default,
            &mut rows,
        );
        assert_eq!(rows.len(), 3);
        assert_eq!(&s[rows[1].start..rows[1].end], "中e\u{301}");
        for r in rows {
            assert!(s.is_char_boundary(r.start) && s.is_char_boundary(r.end));
        }
    }
    #[test]
    fn wrapped_empty_line_is_addressable() {
        let mut rows = vec![];
        project(
            "",
            4,
            1,
            12,
            3,
            crate::preferences::WrapIndent::Default,
            &mut rows,
        );
        assert_eq!((rows[0].line, rows[0].start, rows[0].end), (1, 12, 12));
    }
}

#[cfg(test)]
mod preference_geometry_tests {
    use super::*;

    #[test]
    fn edge_column_uses_scrolled_visual_columns_and_clips_outside_pane() {
        let area = Rect::new(100., 10., 400., 200.);
        assert_eq!(edge_position(0, 110., 8., area), None);
        assert_eq!(edge_position(40, 110., 8., area), Some(430.));
        assert_eq!(edge_position(80, 110., 8., area), None);
        assert_eq!(edge_position(40, 20., 8., area), Some(340.));
        assert_eq!(edge_position(2, 20., 8., area), None);
    }
}

#[cfg(test)]
mod continuation_projection_tests {
    use super::*;
    use crate::preferences::WrapIndent;

    #[test]
    fn aligned_and_extra_indent_rows_keep_every_unicode_grapheme_and_hit_start() {
        let raw = "\t计划 alpha e\u{301}🙂 beta\t· more text 名称";
        for (mode, pad) in [
            (WrapIndent::Default, 0),
            (WrapIndent::Align, 4),
            (WrapIndent::Indent, 8),
        ] {
            let mut rows = Vec::new();
            project(raw, 4, 0, 0, 20, mode, &mut rows);
            assert!(rows.len() > 1);
            assert_eq!(rows[0].continuation, 0);
            let mut reconstructed = String::new();
            for row in rows.iter().skip(1) {
                assert_eq!(row.continuation, pad);
                let part = &raw[row.start..row.end];
                assert!(!part.is_empty());
                assert_eq!(hit_at(part, pad as f32 - 1., 4, pad), 0);
                assert_eq!(hit_at(part, pad as f32, 4, pad), 0);
            }
            for row in rows {
                reconstructed.push_str(&raw[row.start..row.end]);
            }
            assert_eq!(reconstructed, raw);
        }
        assert_eq!(columns_at("\t中e\u{301}", 4, 5), 11);
        assert_eq!(hit_at("\t中e\u{301}", 10.9, 4, 5), "\t中e\u{301}".len());
    }

    #[test]
    fn heavily_indented_lines_in_a_tiny_split_keep_progress_and_valid_indices() {
        let raw = format!("{}含🙂", " ".repeat(24));
        let mut rows = Vec::new();
        project(&raw, 4, 0, 0, 1, WrapIndent::Indent, &mut rows);
        assert!(rows.iter().all(|r| r.start < r.end && r.continuation == 0));
        assert_eq!(rows.first().unwrap().start, 0);
        assert_eq!(rows.last().unwrap().end, raw.len());
        assert!(rows.windows(2).all(|r| r[0].end == r[1].start));
    }
}

#[cfg(test)]
mod memory_tests {
    use super::*;

    #[test]
    fn trimming_layout_does_not_move_view_or_reveal_caret() {
        let mut view = View::default();
        view.x = 47.;
        view.y = 521.;
        view.reveal = false;
        view.rows.reserve(128);
        view.regions.insert(1, 3);
        view.brace = Some((2, 3));
        view.trim_display_cache();
        assert_eq!((view.x, view.y, view.reveal), (47., 521., false));
        assert_eq!(view.rows.capacity(), 0);
        assert!(view.regions.is_empty());
        assert!(view.brace.is_none());
    }
}
