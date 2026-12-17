// SPDX-License-Identifier: MIT
//! Untitled labels are presentation metadata, never a filesystem destination.
use crate::app::{Editor, Modal};
use std::borrow::Cow;
use unicode_segmentation::UnicodeSegmentation;

pub(crate) fn clean_label(input: &str) -> Option<String> {
    let line = input.split(['\n', '\r']).next().unwrap_or_default();
    let text: String = line
        .chars()
        .take(512)
        .filter_map(|c| match c {
            '\t' => Some(' '),
            '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}' => None,
            c if c.is_control() => None,
            c => Some(c),
        })
        .collect();
    let mut chars = text.trim().graphemes(true);
    let mut name: String = chars.by_ref().take(96).collect();
    if chars.next().is_some() {
        name.push('…');
    }
    (!name.is_empty()).then_some(name)
}

impl Editor {
    pub(crate) fn visible_tab_name(&self, index: usize) -> Cow<'_, str> {
        let tab = &self.tabs[index];
        if tab.doc.path().is_none() {
            if let Some(name) = &tab.custom_name {
                return Cow::Borrowed(name);
            }
            if self.prefs.untitled_first_line
                && let Some(name) = clean_label(tab.doc.line(0))
            {
                return Cow::Owned(name);
            }
        }
        Cow::Borrowed(&tab.name)
    }

    pub(crate) fn visible_tab_caption(&self, index: usize) -> String {
        let tab = &self.tabs[index];
        if tab.doc.path().is_some() {
            tab.caption()
        } else {
            self.visible_tab_name(index).into_owned()
        }
    }

    pub(crate) fn prompt_untitled_name(&mut self) {
        if self.doc().path().is_some() {
            return;
        }
        self.untitled_name_input = self.tab().custom_name.clone().unwrap_or_default();
        self.untitled_name_target = Some(self.tab().id);
        self.prompt(Modal::UntitledName);
    }

    pub(crate) fn finish_untitled_name(&mut self) {
        let Some(index) = self
            .untitled_name_target
            .take()
            .and_then(|id| self.document_index(id))
        else {
            return;
        };
        let input = std::mem::take(&mut self.untitled_name_input);
        let tab = &mut self.tabs[index];
        if tab.doc.path().is_none() {
            tab.custom_name = clean_label(&input);
            // Draft content need not change for its recovery label to change.
            tab.backed_up = None;
        }
    }
}
