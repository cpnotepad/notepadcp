// SPDX-License-Identifier: MIT
//! Untitled labels are presentation metadata, never a filesystem destination.
use crate::app::{Editor, Modal};
use std::{borrow::Cow, collections::BTreeSet};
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

/// Treat localized labels and recovered untitled labels as the same
/// ordinal. Exact numeric labels only: ordinary file names such as
/// "new 1.txt" never reserve an untitled number.
fn label_number(label: &str) -> Option<u64> {
    let mut name = label.trim();
    while let Some(base) = name
        .strip_suffix(" · Recovered")
        .or_else(|| name.strip_suffix(" · 已恢复"))
    {
        name = base;
    }
    let digits = name.strip_prefix("新文件 ").or_else(|| {
        name.get(..4)
            .filter(|prefix| prefix.eq_ignore_ascii_case("new "))
            .and_then(|_| name.get(4..))
    })?;
    if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    digits.parse().ok().filter(|&number| number > 0)
}

impl Editor {
    /// Use current documents as the authority, not a lifetime counter. A
    /// renamed untitled sheet retains its underlying number until actually
    /// saved/closed. Also reserve visible aliases and open file names which
    /// already look like a generated label, without changing those names.
    /// A cloned view shares its original Tab and thus only reserves it once.
    pub(crate) fn available_untitled_number(&self) -> u64 {
        let mut occupied = BTreeSet::new();
        for (index, tab) in self.tabs.iter().enumerate() {
            for label in [
                Cow::Borrowed(tab.name.as_str()),
                self.visible_tab_name(index),
            ] {
                if let Some(number) = label_number(&label) {
                    occupied.insert(number);
                }
            }
        }
        let mut number = 1;
        for used in occupied {
            if used != number {
                break;
            }
            number += 1;
        }
        number
    }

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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn labels_reserve_exact_positive_ordinals_in_both_languages() {
        for label in [
            "new 2",
            "NEW 2",
            "新文件 2",
            "new 02",
            "new 2 · Recovered",
            "新文件 2 · 已恢复",
        ] {
            assert_eq!(label_number(label), Some(2), "{label}");
        }
        for label in [
            "new 0",
            "new 1.txt",
            "new 1x",
            "new -1",
            "new 2 backup",
            "new 18446744073709551616",
            "文件 1",
        ] {
            assert_eq!(label_number(label), None, "{label}");
        }
    }
}
