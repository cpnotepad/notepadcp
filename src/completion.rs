//! Bounded, offline code completion. The popup is part of the CPUI editing surface.
//! Suggestions come from enabled keyword providers and the open buffer only.
use crate::{
    app::{Editor, Tab},
    chrome::Skin,
    editing::Edit,
};
use cpui::{Font, Frame, Key, Rect};
use std::collections::BTreeSet;

const LIMIT: usize = 64;
const ROW_HEIGHT: f32 = 23.;
const PAD: f32 = 3.;

pub struct Completion {
    tab: u64,
    revision: u64,
    at: usize,
    pub words: Vec<String>,
    pub selected: usize,
}
struct Layout {
    rect: Rect,
    first: usize,
    shown: usize,
}

fn word(c: char) -> bool {
    c.is_alphanumeric() || c == '_' || c == '$'
}
fn prefix(s: &str) -> &str {
    let start = s
        .char_indices()
        .rev()
        .find(|(_, c)| !word(*c))
        .map_or(0, |(i, c)| i + c.len_utf8());
    &s[start..]
}

impl Completion {
    fn valid(&self, tab: &Tab) -> bool {
        self.tab == tab.id
            && self.revision == tab.doc.revision()
            && self.at == tab.doc.cursor()
            && tab.doc.selection().is_empty()
            && !tab.read_only
    }
    fn layout(&self, tab: &Tab, area: Rect) -> Option<Layout> {
        if !self.valid(tab) || !tab.view.focused || self.words.is_empty() {
            return None;
        }
        let (x, y) = tab.view.caret_xy(&tab.doc);
        let (x, y) = (x + area.x, y + area.y);
        let line = tab.view.line_height();
        let bottom = area.y + area.h - 15.;
        let right = area.x + area.w - 15.;
        if y < area.y || y > bottom || x < area.x || x > right {
            return None;
        }
        let below = bottom - y - line;
        let above = y - area.y;
        let desired = self.words.len().min(8);
        let place_below = below >= above || below >= desired as f32 * ROW_HEIGHT + PAD * 2.;
        let available = if place_below { below } else { above };
        let shown = (((available - 2. * PAD) / ROW_HEIGHT).floor().max(0.) as usize).min(desired);
        if shown == 0 || area.w < 100. {
            return None;
        }
        let h = shown as f32 * ROW_HEIGHT + PAD * 2.;
        let w = 254f32.min(area.w - 20.);
        let first = self.selected.saturating_sub(shown - 1);
        Some(Layout {
            first,
            shown,
            rect: Rect::new(
                x.min(right - w).max(area.x),
                if place_below { y + line } else { y - h },
                w,
                h,
            ),
        })
    }
    pub fn hit(&self, tab: &Tab, area: Rect, x: f32, y: f32) -> Option<usize> {
        let Layout { rect, first, shown } = self.layout(tab, area)?;
        if x < rect.x || x >= rect.x + rect.w || y < rect.y + PAD || y >= rect.y + rect.h - PAD {
            return None;
        }
        let i = ((y - rect.y - PAD) / ROW_HEIGHT).floor() as usize;
        (i < shown).then_some(i + first)
    }
    pub fn draw(&self, tab: &Tab, skin: Skin, frame: &mut Frame<'_>, area: Rect) {
        let Some(Layout { rect, first, shown }) = self.layout(tab, area) else {
            return;
        };
        let radius = if skin.classic { 1. } else { 6. };
        frame.rounded(
            rect,
            radius,
            skin.modern.map_or(skin.margin, |p| p.suggest_border),
        );
        frame.rounded(
            Rect::new(rect.x + 1., rect.y + 1., rect.w - 2., rect.h - 2.),
            radius,
            skin.modern.map_or(skin.paper, |p| p.suggest),
        );
        for (i, word) in self.words.iter().enumerate().skip(first).take(shown) {
            let y = rect.y + PAD + (i - first) as f32 * ROW_HEIGHT;
            let row = Rect::new(rect.x + PAD, y, rect.w - 2. * PAD, ROW_HEIGHT);
            if i == self.selected {
                frame.rounded(
                    row,
                    radius,
                    skin.modern.map_or(skin.selected, |p| p.suggest_active),
                );
            }
            frame.text(Font::ui(11.), (rect.x + 8., y + 16.), "Aa", skin.muted, row);
            frame.text(
                Font::mono(13.),
                (rect.x + 34., y + 16.),
                word,
                skin.modern.map_or(skin.ink, |p| {
                    if i == self.selected {
                        p.suggest_active_text
                    } else {
                        p.suggest_text
                    }
                }),
                row,
            );
        }
        if shown < self.words.len() {
            let scale = (rect.h - 6.) / self.words.len() as f32;
            frame.rect(
                Rect::new(
                    rect.x + rect.w - 4.,
                    rect.y + 3. + scale * first as f32,
                    2.,
                    scale * shown as f32,
                ),
                skin.accent,
            );
        }
    }
}
impl Editor {
    pub fn complete(&mut self, explicit: bool) {
        self.completion = None;
        let tab = self.tab();
        let d = &tab.doc;
        if tab.read_only || tab.multi.active(d) || !d.selection().is_empty() {
            return;
        }
        let at = d.cursor();
        let text = d.text();
        let prefix = prefix(&text[d.line_start(d.line_index(at))..at]);
        if (!explicit
            && (prefix.chars().count() < self.prefs.completion_chars || text.len() > 192 * 1024))
            || prefix.len() > 128
            || text[at..].chars().next().is_some_and(word)
        {
            return;
        }
        let mut words = BTreeSet::new();
        let mut consider = |s: &str| {
            if s.len() > prefix.len()
                && s.len() <= 128
                && s.starts_with(prefix)
                && !s.starts_with(|c: char| c.is_numeric())
            {
                words.insert(s.to_owned());
                if words.len() > LIMIT {
                    words.pop_last();
                }
            }
        };
        for key in self.plugins.keywords(tab.lang(&self.plugins)) {
            consider(key);
        }
        // A big file may still use explicit completion in a bounded neighbourhood.
        let mut left = at.saturating_sub(96 * 1024);
        let mut right = (at + 96 * 1024).min(text.len());
        while !text.is_char_boundary(left) {
            left += 1;
        }
        while !text.is_char_boundary(right) {
            right -= 1;
        }
        for word in text[left..right].split(|c| !word(c)) {
            if word.len() > 1 {
                consider(word);
            }
        }
        if words.is_empty() {
            if explicit {
                self.notify(self.tr("没有可补全的词语", "No completions"));
            }
            return;
        }
        self.completion = Some(Completion {
            tab: tab.id,
            revision: d.revision(),
            at,
            words: words.into_iter().collect(),
            selected: 0,
        });
    }
    pub fn accept_completion(&mut self, index: usize) {
        let Some(c) = self.completion.take() else {
            return;
        };
        if !c.valid(self.tab()) {
            return;
        }
        let Some(choice) = c.words.get(index) else {
            return;
        };
        let current = prefix(&self.doc().text()[..c.at]);
        if let Some(suffix) = choice.strip_prefix(current) {
            self.apply_edit(Edit::Insert(suffix.into()));
        }
    }
    pub fn completion_key(&mut self, key: Key) -> bool {
        let Some(c) = self.completion.as_ref() else {
            return false;
        };
        if !c.valid(self.tab()) {
            self.completion = None;
            return false;
        }
        let len = c.words.len();
        let index = c.selected;
        let next = match key {
            Key::Up => (index + len - 1) % len,
            Key::Down => (index + 1) % len,
            Key::PageUp => index.saturating_sub(7),
            Key::PageDown => (index + 7).min(len - 1),
            Key::Escape => {
                self.completion = None;
                return true;
            }
            Key::Enter | Key::Tab => {
                self.accept_completion(index);
                return true;
            }
            // Ctrl+Space may also be submitted as a named space key.
            Key::Space => return false,
            _ => {
                self.completion = None;
                return false;
            }
        };
        if let Some(c) = &mut self.completion {
            c.selected = next;
        }
        true
    }
}
