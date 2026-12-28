//! Bounded, user-confirmed replacement of unique, already-open buffers.
use crate::{
    app::{Editor, Modal},
    search::{
        OPEN_BYTES, OPEN_DOCS, QUERY_MAX, REPLACE_DOC_MAX, REPLACE_MAX, SCOPED_EDITS, allowed,
    },
    search_dialect::Dialect,
};
use notepadcp_core::{Document, SearchOptions};
use std::{collections::BTreeMap, ops::Range};
type Edits = Vec<(Range<usize>, String)>;

const TOTAL_EDITS: usize = 32_768;
const TOTAL_OUTPUT: usize = 64 * 1024 * 1024;

#[derive(PartialEq, Eq)]
struct Request {
    query: String,
    replacement: String,
    options: SearchOptions,
    dialect: Dialect,
    dot_all: bool,
}

#[derive(PartialEq, Eq)]
struct Stamp {
    revision: u64,
    fingerprint: [u8; 32],
    read_only: bool,
}
impl Stamp {
    fn of(tab: &crate::app::Tab) -> Self {
        Self {
            revision: tab.doc.revision(),
            fingerprint: tab.doc.content_fingerprint(),
            read_only: tab.read_only,
        }
    }
}

pub struct Plan {
    request: Request,
    stamps: BTreeMap<u64, Stamp>,
    documents: BTreeMap<u64, Edits>,
    pub matches: usize,
    pub skipped_read_only: usize,
}
impl Plan {
    pub fn document_count(&self) -> usize {
        self.documents.len()
    }
}

impl Editor {
    fn replace_open_request(&self) -> Request {
        Request {
            query: self.search.value.clone(),
            replacement: self.search.replacement.clone(),
            options: self.search.options,
            dialect: self.search_dialect(),
            dot_all: self.search.dot_all,
        }
    }

    pub fn plan_replace_open(&mut self) {
        self.pending_replace_open = None;
        self.search.feedback.clear();
        if self.search.selection_scope.is_some() {
            self.notify(self.tr("请先关闭「在选区中」", "Turn off In Selection first"));
            return;
        }
        let Some((_, options, re)) = self.checked_query() else {
            return;
        };
        let request = self.replace_open_request();
        if request.replacement.len() > QUERY_MAX {
            self.notify(self.tr("替换内容过长", "Replacement is too long"));
            return;
        }
        let replacement = if request.dialect == Dialect::Extended {
            let Some(value) = self.extended_operand(&request.replacement, true) else {
                return;
            };
            value
        } else {
            request.replacement.clone()
        };

        let too_large = self.tr(
            "批量替换超过缓冲区、匹配或输出上限，未进行修改",
            "Replacement exceeds buffer, match, or output limits. No documents changed.",
        );
        let input = self
            .tabs
            .iter()
            .fold(0usize, |sum, t| sum.saturating_add(t.doc.text().len()));
        if self.tabs.len() > OPEN_DOCS
            || input > OPEN_BYTES
            || self
                .tabs
                .iter()
                .any(|t| !t.read_only && t.doc.text().len() > REPLACE_DOC_MAX)
        {
            self.notify(too_large);
            return;
        }
        let mut stamps = BTreeMap::new();
        let mut documents = BTreeMap::new();
        let mut matches = 0;
        let mut output = 0usize;
        let mut skipped_read_only = 0;
        let dollars = replacement.bytes().filter(|&b| b == b'$').count();
        for tab in &self.tabs {
            if stamps.insert(tab.id, Stamp::of(tab)).is_some() {
                self.notify(too_large);
                return;
            }
            if tab.read_only {
                skipped_read_only += 1;
                continue;
            }
            let text = tab.doc.text();
            let mut size = text.len();
            let mut edits = Vec::new();
            for capture in re.captures_iter(text) {
                let range = capture.get(0).expect("capture zero").range();
                if !allowed(text, &range, options) {
                    continue;
                }
                if range.is_empty() {
                    self.notify(self.tr(
                        "所有文档替换不接受零长度匹配，未进行修改",
                        "Replace in all open documents doesn't accept zero-length matches. No documents changed.",
                    ));
                    return;
                }
                if edits.len() == SCOPED_EDITS
                    || matches == TOTAL_EDITS
                    || (options.regex
                        && replacement
                            .len()
                            .saturating_add(range.len().saturating_mul(dollars))
                            > REPLACE_MAX)
                {
                    self.notify(too_large);
                    return;
                }
                let mut value = String::new();
                if options.regex {
                    capture.expand(&replacement, &mut value);
                } else {
                    value.push_str(&replacement);
                }
                size = size.saturating_sub(range.len()).saturating_add(value.len());
                if size > REPLACE_MAX || output.saturating_add(size) > TOTAL_OUTPUT {
                    self.notify(too_large);
                    return;
                }
                matches += 1;
                edits.push((range, value));
            }
            if !edits.is_empty() {
                output += size;
                documents.insert(tab.id, edits);
            }
        }
        if matches == 0 {
            self.notify(self.tr(
                "已打开的可写文档中没有匹配项",
                "No matches in writable open documents",
            ));
            return;
        }
        self.pending_replace_open = Some(Plan {
            request,
            stamps,
            documents,
            matches,
            skipped_read_only,
        });
        self.prompt(Modal::ConfirmReplaceOpen);
    }

    pub fn commit_replace_open(&mut self) {
        let Some(plan) = self.pending_replace_open.take() else {
            return;
        };
        if self.search.selection_scope.is_some()
            || plan.request != self.replace_open_request()
            || self.tabs.len() != plan.stamps.len()
            || self
                .tabs
                .iter()
                .any(|tab| plan.stamps.get(&tab.id) != Some(&Stamp::of(tab)))
            || self
                .tabs
                .iter()
                .map(|tab| tab.id)
                .collect::<std::collections::BTreeSet<_>>()
                .len()
                != plan.stamps.len()
        {
            self.notify(self.tr(
                "文档或替换条件已变化，请重新预览，未进行修改",
                "Documents or replacement options changed. Review again; no documents changed.",
            ));
            return;
        }
        let docs = self
            .tabs
            .iter_mut()
            .filter_map(|tab| Some((&mut tab.doc, plan.documents.get(&tab.id)?.as_slice())));
        if let Err(error) = Document::replace_document_group(docs, REPLACE_MAX) {
            self.notify(error.to_string());
            return;
        }
        for tab in &mut self.tabs {
            if plan.documents.contains_key(&tab.id) {
                tab.multi.clear();
                tab.reveal();
            }
        }
        self.search.selection_scope = None;
        self.search.marked.clear();
        self.search.marked_tab = None;
        self.notify(if self.prefs.english {
            format!(
                "{} replacements in {} open documents",
                plan.matches,
                plan.document_count()
            )
        } else {
            format!(
                "已在 {} 个打开的文档中替换 {} 处",
                plan.document_count(),
                plan.matches
            )
        });
    }
}
