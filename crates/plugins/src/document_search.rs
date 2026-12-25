// SPDX-License-Identifier: MIT
//! Bounded, host-executed search declarations. No guest receives a buffer,
//! paths, offsets or callbacks; only the editor calls this result API.
use super::{error, CommandInput, CommandOutput, PluginError, PluginManager, MAX_COMMAND_INPUT};
use regex::{Regex, RegexBuilder};
use serde::Deserialize;
use std::{
    ops::Range,
    time::{Duration, Instant},
};

pub const MAX_DOCUMENT_MATCHES: usize = 2048;
const MAX_PATTERN_BYTES: usize = 1024;

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum SearchMode {
    Literal,
    Regex,
}
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum SearchScope {
    Document,
    Selection,
    FromCaret,
}
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum SearchSelection {
    Next,
    All,
}
#[derive(Clone, Copy)]
pub(super) struct SearchSpec<'a> {
    pub pattern: &'a str,
    pub mode: SearchMode,
    pub scope: SearchScope,
    pub select: SearchSelection,
    pub case_sensitive: bool,
}
impl SearchSpec<'_> {
    fn regex(self) -> Result<Regex, PluginError> {
        if self.pattern.is_empty() || self.pattern.len() > MAX_PATTERN_BYTES {
            return Err(error("search pattern must contain 1–1024 UTF-8 bytes"));
        }
        let pattern = match self.mode {
            SearchMode::Literal => regex::escape(self.pattern),
            SearchMode::Regex => self.pattern.to_owned(),
        };
        let regex = RegexBuilder::new(&pattern)
            .case_insensitive(!self.case_sensitive)
            .size_limit(256 * 1024)
            .dfa_size_limit(256 * 1024)
            .nest_limit(32)
            .build()
            .map_err(|e| error(format!("invalid bounded search pattern: {e}")))?;
        if regex.is_match("") {
            return Err(error("zero-width matches are not supported"));
        }
        Ok(regex)
    }
    pub(super) fn validate(self) -> Result<(), PluginError> {
        self.regex().map(|_| ())
    }
    pub(super) fn run(self, text: &str, next: usize) -> Result<Vec<Range<usize>>, PluginError> {
        if text.len() > MAX_COMMAND_INPUT {
            return Err(error("search scope exceeds 256 KiB"));
        }
        if !text.is_char_boundary(next) {
            return Err(error("invalid search caret boundary"));
        }
        let re = self.regex()?;
        let mut ranges = Vec::new();
        let start = Instant::now();
        // Always check the full bounded scope before choosing a next match or
        // selecting all; truncated matches can never be reported as complete.
        for m in re.find_iter(text) {
            if start.elapsed() > Duration::from_secs(1) {
                return Err(error("search time budget exceeded; selection unchanged"));
            }
            if m.is_empty() {
                return Err(error("zero-width matches are not supported"));
            }
            if ranges.len() >= MAX_DOCUMENT_MATCHES {
                return Err(error("more than 2048 matches; selection unchanged"));
            }
            ranges.push(m.start()..m.end());
        }
        if start.elapsed() > Duration::from_secs(1) {
            return Err(error("search time budget exceeded; selection unchanged"));
        }
        if ranges.is_empty() {
            return Err(error("no matches; selection unchanged"));
        }
        if self.select == SearchSelection::All {
            return Ok(ranges);
        }
        let range = ranges
            .iter()
            .find(|r| r.start >= next)
            .or_else(|| {
                if self.scope == SearchScope::Document {
                    ranges.first()
                } else {
                    None
                }
            })
            .ok_or_else(|| error("no next match in scope; selection unchanged"))?;
        Ok(vec![range.clone()])
    }
}
impl PluginManager {
    fn reviewed_search(&self, id: &str) -> Option<SearchSpec<'_>> {
        self.plugins
            .values()
            .filter(|e| {
                e.enabled
                    && e.approved
                    && e.manifest
                        .permissions
                        .iter()
                        .any(|p| p == "document_search")
            })
            .find_map(|e| {
                e.manifest
                    .commands
                    .iter()
                    .find(|c| {
                        c.id == id
                            && c.output == CommandOutput::SelectMatches
                            && c.input == CommandInput::Selection
                    })
                    .and_then(|c| c.search_spec())
            })
    }
    /// Only the foreground editor dispatcher calls this to identify the
    /// declared scope before borrowing its active buffer.
    pub fn document_search_scope(&self, id: &str) -> Option<SearchScope> {
        self.reviewed_search(id).map(|s| s.scope)
    }
    /// Host-only search result API; not part of the import-free Wasm ABI.
    /// Ranges are relative to the provided scope, checked by the caller before
    /// installing selections into the same editor revision.
    pub fn run_document_search(
        &self,
        id: &str,
        scope: SearchScope,
        text: &str,
        next: usize,
    ) -> Result<Vec<Range<usize>>, PluginError> {
        let spec = self
            .reviewed_search(id)
            .ok_or_else(|| error("unknown, disabled or unapproved search command"))?;
        if spec.scope != scope {
            return Err(error("search scope does not match reviewed declaration"));
        }
        if scope != SearchScope::Document && next != 0 {
            return Err(error(
                "selection and suffix searches begin at the declared scope start",
            ));
        }
        spec.run(text, next)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn spec(pattern: &str) -> SearchSpec<'_> {
        SearchSpec {
            pattern,
            mode: SearchMode::Literal,
            scope: SearchScope::Document,
            select: SearchSelection::All,
            case_sensitive: true,
        }
    }
    #[test]
    fn bounded_unicode_literal_and_regex_ranges() {
        let text = "😀中文\r\n中文.x";
        assert_eq!(spec("中文").run(text, 0).unwrap(), vec![4..10, 12..18]);
        assert_eq!(spec(".x").run(text, 0).unwrap(), vec![18..20]);
        let regex = SearchSpec {
            pattern: "中文.",
            mode: SearchMode::Regex,
            ..spec("")
        };
        assert_eq!(regex.run(text, 0).unwrap(), vec![4..11, 12..19]);
        assert!(SearchSpec {
            pattern: r"\b",
            mode: SearchMode::Regex,
            ..spec("")
        }
        .run("word", 0)
        .is_err());
        assert!(spec("").validate().is_err());
        assert!(spec("x").run("", 0).is_err());
        assert!(spec("x")
            .run(&"x".repeat(MAX_DOCUMENT_MATCHES + 1), 0)
            .is_err());
        assert!(spec("x")
            .run(&"x".repeat(MAX_COMMAND_INPUT + 1), 0)
            .is_err());
        let next = SearchSpec {
            select: SearchSelection::Next,
            ..spec("中文")
        };
        assert_eq!(next.run(text, 10).unwrap(), vec![12..18]);
        assert_eq!(next.run(text, 18).unwrap(), vec![4..10]);
    }
}
