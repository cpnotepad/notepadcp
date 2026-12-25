// SPDX-License-Identifier: MIT
use crate::{
    app::{Editor, Modal},
    files::Picker,
};
use cpui::Ui;
use notepadcp_plugins::{json_schema_tools as schema, json_suite as j};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    collections::BTreeSet,
    ops::Range,
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    time::{Duration, Instant},
};
#[derive(Serialize, Deserialize)]
#[serde(default)]
struct Saved {
    descending: bool,
    recursive: bool,
    show_paths: bool,
    validate_on_open: bool,
    associations: Vec<(String, Value)>,
    hard_tabs: bool,
    indent_width: usize,
    compact_spaces: bool,
    jsonc_read: bool,
    auto_lint: bool,
}
impl Default for Saved {
    fn default() -> Self {
        Self {
            descending: false,
            recursive: false,
            show_paths: false,
            validate_on_open: false,
            associations: vec![],
            hard_tabs: false,
            indent_width: 2,
            compact_spaces: false,
            jsonc_read: false,
            auto_lint: false,
        }
    }
}
#[derive(Clone)]
struct Diagnostic {
    message: String,
    location: Option<(u64, u64, usize, usize, usize)>, // tab,revision,byte,line,column
}
const LINT_BYTES: usize = 128 * 1024;
const LINT_DELAY: Duration = Duration::from_millis(800);
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
struct LintKey {
    tab: u64,
    revision: u64,
    jsonc: bool,
}
#[derive(Debug, Clone)]
enum LintResult {
    Valid,
    Invalid { line: usize, col: usize },
}
#[derive(Default)]
struct JsonLintState {
    pending: Option<(LintKey, Instant)>,
    completed: Option<(LintKey, LintResult)>,
}
impl JsonLintState {
    fn reset(&mut self) {
        self.pending = None;
        self.completed = None;
    }
}
#[derive(Default)]
pub struct JsonToolsState {
    mode: String,
    pub status: String,
    nodes: Vec<j::Node>,
    expanded: BTreeSet<usize>,
    page: usize,
    tree_selected: usize,
    tree_query: String,
    tree_matches: Option<BTreeSet<usize>>,
    csv_separator: usize,
    source: Option<(u64, u64, usize)>,
    text: String,
    pattern: String,
    filename: String,
    descending: bool,
    recursive: bool,
    history: Vec<Diagnostic>,
    hard_tabs: bool,
    indent_width: usize,
    compact_spaces: bool,
    jsonc_read: bool,
    auto_lint: bool,
    associations: Vec<(String, Value)>,
    show_paths: bool,
    validate_on_open: bool,
    lint: JsonLintState,
    loaded: bool,
    fetch_job: Option<mpsc::Receiver<Result<Value, String>>>,
    fetched: Option<String>,
    discard_fetch: bool,
    fetch_cancel: Option<Arc<AtomicBool>>,
    pub(crate) picker_generation: u64,
    picked_files: Vec<PathBuf>,
    folder_input: String,
    folder_recursive: bool,
    import_folder: bool,
}
impl JsonToolsState {
    fn load(&mut self, dir: &Path) {
        if self.loaded {
            return;
        }
        self.loaded = true;
        self.indent_width = 2;
        if !dir.is_absolute() {
            return;
        }
        let path = dir.join("json-tools.json");
        if let Some(bytes) = crate::persistence::bounded_read(&path, j::MAX_INPUT as u64) {
            if let Ok(saved) = serde_json::from_slice::<Saved>(&bytes) {
                self.descending = saved.descending;
                self.recursive = saved.recursive;
                self.show_paths = saved.show_paths;
                self.validate_on_open = saved.validate_on_open;
                self.hard_tabs = saved.hard_tabs;
                self.indent_width = saved.indent_width.clamp(1, 8);
                self.compact_spaces = saved.compact_spaces;
                self.jsonc_read = saved.jsonc_read;
                self.auto_lint = saved.auto_lint;
                self.associations = saved
                    .associations
                    .into_iter()
                    .take(32)
                    .filter(|(p, _)| {
                        !p.is_empty()
                            && p.len() <= 256
                            && schema::filename_matches(p, "test.json").is_ok()
                    })
                    .collect();
            }
        }
    }
    fn save(&mut self, dir: &Path) -> Result<(), String> {
        let saved = Saved {
            descending: self.descending,
            recursive: self.recursive,
            show_paths: self.show_paths,
            validate_on_open: self.validate_on_open,
            associations: self.associations.clone(),
            hard_tabs: self.hard_tabs,
            indent_width: self.indent_width.clamp(1, 8),
            compact_spaces: self.compact_spaces,
            jsonc_read: self.jsonc_read,
            auto_lint: self.auto_lint,
        };
        let data = serde_json::to_vec(&saved).map_err(|e| e.to_string())?;
        if data.len() > j::MAX_INPUT {
            return Err("JSON Tools settings exceed 1 MiB".into());
        }
        if !dir.is_absolute() {
            return Err("No absolute settings directory".into());
        }
        crate::persistence::write(&dir.join("json-tools.json"), &data).map_err(|e| e.to_string())
    }
    fn error(&mut self, e: String) {
        self.status = e.clone();
        if self.history.len() >= 100 {
            self.history.remove(0);
        }
        self.history.push(Diagnostic {
            message: e,
            location: None,
        });
    }
    fn located_error(&mut self, message: String, location: (u64, u64, usize, usize, usize)) {
        self.status = message.clone();
        if self
            .history
            .last()
            .is_some_and(|d| d.message == message && d.location == Some(location))
        {
            return;
        }
        if self.history.len() >= 100 {
            self.history.remove(0);
        }
        self.history.push(Diagnostic {
            message,
            location: Some(location),
        });
    }
    fn set_tree(&mut self, nodes: Vec<j::Node>, source: Option<(u64, u64, usize)>) {
        self.nodes = nodes;
        self.expanded.clear();
        self.expanded.insert(0);
        self.page = 0;
        self.tree_selected = 0;
        self.tree_query = "@".into();
        self.tree_matches = None;
        self.source = source;
    }
}
impl Editor {
    fn lint_key(&self) -> Option<LintKey> {
        if !self.json_tools.auto_lint
            || self.doc().text().len() > LINT_BYTES
            || !matches!(self.tab().lang(&self.plugins), "json" | "jsonc")
        {
            return None;
        }
        Some(LintKey {
            tab: self.tab().id,
            revision: self.doc().revision(),
            jsonc: self.json_tools.jsonc_read,
        })
    }
    /// Load the preference once, then avoid even querying plugin commands
    /// unless an eligible current document has explicitly enabled auto checking.
    pub fn json_lint_needs_gate(&mut self) -> bool {
        self.json_tools.load(&self.dir);
        let enabled = self.lint_key().is_some();
        if !enabled {
            self.json_tools.lint.reset();
        }
        enabled
    }
    /// The caller must supply whether the trusted embedded JSON Tools host
    /// command is enabled. Only the current in-memory JSON/JSONC document is read.
    /// A revision/mode change cancels prior work; no focus, modal, or text changes.
    pub fn poll_json_lint(&mut self, now: Instant, trusted_enabled: bool) -> Option<Duration> {
        if !trusted_enabled {
            self.json_tools.lint.reset();
            return None;
        }
        self.json_tools.load(&self.dir);
        let Some(key) = self.lint_key() else {
            self.json_tools.lint.reset();
            return None;
        };
        if self
            .json_tools
            .lint
            .completed
            .as_ref()
            .is_some_and(|(k, _)| *k == key)
        {
            return None;
        }
        if self
            .json_tools
            .lint
            .completed
            .as_ref()
            .is_some_and(|(k, _)| *k != key)
        {
            self.json_tools.lint.completed = None;
        }
        let due = if let Some((k, due)) = self.json_tools.lint.pending {
            if k == key {
                due
            } else {
                let d = now + LINT_DELAY;
                self.json_tools.lint.pending = Some((key, d));
                d
            }
        } else {
            let d = now + LINT_DELAY;
            self.json_tools.lint.pending = Some((key, d));
            d
        };
        if now < due {
            return Some(due.duration_since(now));
        }
        self.json_tools.lint.pending = None;
        // Modal interaction / user switching stays untouched; this synchronous,
        // bounded parser sees one stable document revision on the UI thread.
        let input = self.doc().text();
        let result = if key.jsonc {
            j::jsonc_view(input).and_then(|s| j::syntax_location(&s))
        } else {
            j::syntax_location(input)
        };
        let outcome = match result {
            Ok(None) => LintResult::Valid,
            Ok(Some((detail, _, _, at))) => {
                let at = self.doc().view_position(at);
                let line = self.doc().line_index(at);
                let col = self.doc().text()[self.doc().line_start(line)..at]
                    .chars()
                    .count()
                    + 1;
                let location = (key.tab, key.revision, at, line + 1, col);
                // Keep the syntax history navigable without replacing modal/status text.
                let status = std::mem::take(&mut self.json_tools.status);
                self.json_tools.located_error(detail, location);
                self.json_tools.status = status;
                LintResult::Invalid {
                    line: line + 1,
                    col,
                }
            }
            Err(e) => {
                // Unterminated block comments carry a byte position; preserve it
                // for exact Go navigation if present, without inventing a location.
                let at = e
                    .rsplit_once(" at byte ")
                    .and_then(|(_, n)| n.parse::<usize>().ok())
                    .filter(|n| *n <= input.len());
                if let Some(at) = at {
                    let at = self.doc().view_position(at);
                    let line = self.doc().line_index(at);
                    let col = self.doc().text()[self.doc().line_start(line)..at]
                        .chars()
                        .count()
                        + 1;
                    let old = std::mem::take(&mut self.json_tools.status);
                    self.json_tools
                        .located_error(e, (key.tab, key.revision, at, line + 1, col));
                    self.json_tools.status = old;
                    LintResult::Invalid {
                        line: line + 1,
                        col,
                    }
                } else {
                    let old = std::mem::take(&mut self.json_tools.status);
                    self.json_tools.error(e);
                    self.json_tools.status = old;
                    LintResult::Invalid { line: 0, col: 0 }
                }
            }
        };
        self.json_tools.lint.completed = Some((key, outcome));
        None
    }
    /// Short state suffix for the language/status-bar label. Only reflects the
    /// exact current tab, revision and parser setting, never stale diagnostics.
    pub fn json_lint_suffix(&self) -> Option<String> {
        let key = self.lint_key()?;
        if let Some((k, result)) = &self.json_tools.lint.completed {
            if *k == key {
                return Some(match result {
                    LintResult::Valid => " · ✓".into(),
                    LintResult::Invalid { line, col } if *line > 0 => {
                        format!(" · {} {}:{}", self.tr("错误", "Error"), line, col)
                    }
                    LintResult::Invalid { .. } => format!(" · {}", self.tr("错误", "Error")),
                });
            }
        }
        None
    }
    fn json_read_view(&self, s: &str) -> Result<String, String> {
        if s.len() > j::MAX_INPUT {
            return Err("JSON read exceeds 1 MiB".into());
        }
        if self.json_tools.jsonc_read {
            j::jsonc_view(s)
        } else {
            Ok(s.to_owned())
        }
    }
    fn json_read_value(&self, s: &str) -> Result<Value, String> {
        if self.json_tools.jsonc_read {
            j::parse(&j::jsonc_view(s)?)
        } else {
            j::parse(s)
        }
    }
    /// Caller must restrict to trusted enabled built-in JsonTools native commands.
    pub fn try_json_format(&mut self, id: &str) -> bool {
        let pretty = match id {
            "cpnotepad-json-tools.format" => true,
            "cpnotepad-json-tools.minify" => false,
            _ => return false,
        };
        if self.tab().read_only {
            return true;
        }
        self.json_tools.load(&self.dir);
        if self.tab().multi.active(self.doc()) {
            if let Err(e) = self.json_format_selections(pretty) {
                self.json_tools.error(e.clone());
                self.notify(e);
            }
            return true;
        }
        let len = self.doc().selection().len();
        if (if len == 0 {
            self.doc().text().len()
        } else {
            len
        }) > j::MAX_INPUT
        {
            self.notify("Input exceeds 1 MiB");
            return true;
        }
        let (r, text) = self.json_input();
        if text.trim_matches([' ', '\t', '\n', '\r']).is_empty() {
            self.notify(self.tr(
                "没有可处理的 JSON，请先输入 JSON 内容。",
                "No JSON to process. Enter a JSON value first.",
            ));
            return true;
        }
        let indent = if self.json_tools.hard_tabs {
            "\t".into()
        } else {
            " ".repeat(self.json_tools.indent_width.clamp(1, 8))
        };
        match j::format_lexemes(
            &text,
            pretty.then_some(indent.as_str()),
            self.json_tools.compact_spaces,
        ) {
            Ok(result) => {
                if let Err(e) = self.json_output(result, false) {
                    self.json_tools.error(e.clone());
                    self.notify(e);
                }
            }
            Err(e) => {
                if let Ok(Some((detail, line, col, offset))) = j::syntax_location(&text) {
                    self.record_json_syntax(detail, r.start + offset, line, col);
                } else {
                    self.json_tools.error(e.clone());
                }
                self.notify(e);
            }
        }
        true
    }
    fn json_format_selections(&mut self, pretty: bool) -> Result<(), String> {
        let d = self.doc();
        let ranges = self
            .tab()
            .multi
            .spans
            .iter()
            .map(|s| s.range.clone())
            .collect::<Vec<_>>();
        if ranges.iter().any(Range::is_empty) {
            return Err("All cursors must select JSON values".into());
        }
        if ranges.iter().map(Range::len).sum::<usize>() > j::MAX_INPUT {
            return Err("Combined selection exceeds 1 MiB".into());
        }
        let indent = if self.json_tools.hard_tabs {
            "\t".into()
        } else {
            " ".repeat(self.json_tools.indent_width.clamp(1, 8))
        };
        let mut edits = vec![];
        let mut output = 0usize;
        for mut r in ranges {
            if d.text()[r.clone()].starts_with('\u{feff}') {
                r.start += 3
            }
            let input = &d.text()[r.clone()];
            let mut text = j::format_lexemes(
                input,
                pretty.then_some(indent.as_str()),
                self.json_tools.compact_spaces,
            )?;
            if d.eol().as_str() != "\n" {
                text = text.replace('\n', d.eol().as_str());
            }
            output = output
                .checked_add(text.len())
                .ok_or("Output exceeds 1 MiB")?;
            if output > j::MAX_INPUT {
                return Err("Combined output exceeds 1 MiB".into());
            }
            edits.push((r, text));
        }
        let positions = self
            .doc_mut()
            .replace_many(&edits, edits.len() - 1, j::MAX_INPUT * 2)
            .map_err(|e| e.to_string())?;
        let selected = positions
            .into_iter()
            .zip(edits)
            .map(|(end, (_, text))| end - text.len()..end)
            .collect();
        let tab = self.tab_mut();
        tab.multi
            .select_ranges(&mut tab.doc, selected)
            .map_err(|_| "Cannot activate selections")?;
        tab.reveal();
        self.editor_focus();
        Ok(())
    }
    fn record_json_syntax(&mut self, message: String, at: usize, _line: usize, _column: usize) {
        let absolute = self.doc().view_position(at);
        let line = self.doc().line_index(absolute);
        let col = self.doc().text()[self.doc().line_start(line)..absolute]
            .chars()
            .count()
            + 1;
        self.json_tools.located_error(
            message,
            (
                self.tab().id,
                self.doc().revision(),
                absolute,
                line + 1,
                col,
            ),
        );
    }
    fn pick_json_input(&mut self, kind: Picker) {
        if self.picker.is_none() {
            self.json_tools.picker_generation = self.json_tools.picker_generation.wrapping_add(1);
            self.pick(kind);
        }
    }
    pub fn finish_json_picker(&mut self, kind: Picker, paths: Vec<PathBuf>) {
        let command = match kind {
            Picker::JsonSchema => match self.json_tools.mode.as_str() {
                "schema-validate" => "cpnotepad-json-tools.schema-validate",
                "schema-associate" => "cpnotepad-json-tools.schema-associate",
                _ => return,
            },
            Picker::JsonFolder | Picker::JsonFiles if self.json_tools.mode == "json-from-files" => {
                "cpnotepad-json-tools.json-from-files"
            }
            _ => return,
        };
        if !self
            .plugins
            .commands()
            .any(|c| c.host_tool && c.id == command)
        {
            return;
        }
        if paths.is_empty() || paths.len() > 32 {
            self.json_tools.error("Choose 1–32 files".into());
        } else {
            match kind {
                Picker::JsonFiles => {
                    self.json_tools.import_folder = false;
                    self.json_tools.picked_files = paths;
                    self.json_tools.text.clear();
                }
                Picker::JsonFolder | Picker::JsonSchema => {
                    if let Some(s) = paths[0].to_str() {
                        if kind == Picker::JsonFolder {
                            self.json_tools.folder_input = s.into();
                            self.json_tools.import_folder = true;
                            self.json_tools.pattern = "*.json".into();
                        } else {
                            self.json_tools.text = s.into();
                        }
                    } else {
                        self.json_tools
                            .error("The folder/schema path cannot be represented here".into());
                    }
                }
                _ => (),
            }
        }
        self.prompt(Modal::JsonTools);
    }
    pub fn cancel_json_tools_dialog(&mut self) {
        if self.json_tools.mode == "json-from-url" {
            // The bounded worker may still be running; keep its receiver to prevent
            // repeatedly dismissing/reopening from creating unlimited requests.
            self.json_tools.discard_fetch = true;
            if let Some(flag) = self.json_tools.fetch_cancel.take() {
                flag.store(true, Ordering::Relaxed);
            }
            self.json_tools.fetched = None;
            self.json_tools.text.clear();
        }
    }
    /// Caller must additionally gate this hook on the trusted enabled host schema-validate command.
    pub fn json_validate_open_document(&mut self) {
        self.json_tools.load(&self.dir);
        if !self.json_tools.validate_on_open || self.doc().text().len() > j::MAX_INPUT {
            return;
        }
        let Some(name) = self
            .doc()
            .path()
            .and_then(|p| p.file_name())
            .and_then(|n| n.to_str())
        else {
            return;
        };
        let Some((_, rule)) = self
            .json_tools
            .associations
            .iter()
            .find(|(p, _)| schema::filename_matches(p, name).unwrap_or(false))
        else {
            return;
        };
        match self
            .json_read_value(self.doc().text())
            .and_then(|v| schema::validate(&v, rule))
        {
            Ok(errors) if errors.is_empty() => {}
            Ok(errors) => {
                let summary = format!(
                    "JSON schema: {} validation error(s); see JSON Tools error history",
                    errors.len()
                );
                self.json_tools.error(errors.join("\n"));
                self.notify(summary);
            }
            Err(e) => {
                self.json_tools.error(e);
                self.notify("JSON schema validation failed; see JSON Tools error history");
            }
        }
    }
    fn json_input(&self) -> (Range<usize>, String) {
        let mut r = self.doc().selection();
        if r.is_empty() {
            r = 0..self.doc().text().len();
        }
        if self.doc().text()[r.clone()].starts_with('\u{feff}') {
            r.start += 3;
        }
        let s = self.doc().text()[r.clone()].to_owned();
        (r, s)
    }
    fn json_output(&mut self, text: String, new_doc: bool) -> Result<(), String> {
        if text.len() > j::MAX_INPUT {
            return Err("Output exceeds 1 MiB".into());
        }
        if new_doc {
            self.new_tab();
            self.doc_mut()
                .replace_range(0..0, &text)
                .map_err(|e| e.to_string())?;
        } else {
            if self.tab().read_only {
                return Err("Document is read-only".into());
            }
            let whole = self.doc().selection().is_empty();
            let caret = self.doc().cursor();
            let (r, s) = self.json_input();
            let eol = self.doc().eol().as_str();
            let mut text = text;
            // Structural conversions normalize only actual line endings.
            if eol != "\n" && !text.contains('\r') {
                text = text.replace('\n', eol)
            }
            if whole && s.ends_with(eol) && !text.ends_with(eol) {
                text.push_str(eol);
            }
            if text.len() > j::MAX_INPUT {
                return Err("Output exceeds 1 MiB".into());
            }
            self.doc_mut()
                .replace_range(r.clone(), &text)
                .map_err(|e| e.to_string())?;
            if whole {
                let at = self.doc().view_position(caret);
                let _ = self.doc_mut().set_selection(at, at);
            } else {
                let _ = self.doc_mut().set_selection(r.start, r.start + text.len());
            }
        }
        self.tab_mut().reveal();
        self.editor_focus();
        Ok(())
    }
    fn json_tree(&mut self, ini: bool) -> Result<(), String> {
        let (r, s) = self.json_input();
        let source = (self.tab().id, self.doc().revision(), r.start);
        if ini {
            self.json_tools.set_tree(j::ini_tree(&s)?, Some(source));
        } else {
            self.json_tools
                .set_tree(j::tree(&self.json_read_view(&s)?)?, Some(source));
        };
        Ok(())
    }
    fn json_action(&mut self, mode: &str) -> Result<(), String> {
        if !matches!(
            mode,
            "json-from-files" | "run-tests" | "schema-associate" | "select-fragments"
        ) {
            let len = self.doc().selection().len();
            if (if len == 0 || mode == "path-at-caret" {
                self.doc().text().len()
            } else {
                len
            }) > j::MAX_INPUT
            {
                return Err("Input exceeds 1 MiB".into());
            }
        }
        let (r, s) = if matches!(
            mode,
            "json-from-files" | "run-tests" | "schema-associate" | "select-fragments"
        ) {
            (0..0, String::new())
        } else {
            self.json_input()
        };
        match mode {
            "tree" => self.json_tree(false),
            "ini-tree" => self.json_tree(true),
            "path-at-caret" => {
                let n = j::tree(&self.json_read_view(self.doc().text())?)?;
                let path = j::path_at(&n, self.doc().cursor())
                    .ok_or("Caret is not inside a JSON value")?;
                self.json_tools.text = path.to_owned();
                self.json_tools.status = if path.is_empty() {
                    "JSON Pointer: (root)".into()
                } else {
                    format!("JSON Pointer: {path}")
                };
                self.json_tools
                    .set_tree(n, Some((self.tab().id, self.doc().revision(), 0)));
                Ok(())
            }
            "select-fragments" => {
                let d = self.doc();
                let scope = if self.tab().multi.active(d) {
                    self.tab()
                        .multi
                        .spans
                        .iter()
                        .filter(|s| !s.range.is_empty())
                        .map(|s| s.range.clone())
                        .collect::<Vec<_>>()
                } else {
                    let r = d.selection();
                    vec![if r.is_empty() { 0..d.text().len() } else { r }]
                };
                let total = scope.iter().map(Range::len).sum::<usize>();
                if total > j::MAX_INPUT {
                    return Err("Input exceeds 1 MiB".into());
                }
                let mut ranges = vec![];
                for source in scope {
                    for found in j::fragments(&d.text()[source.clone()])? {
                        ranges.push((source.start + found.start)..(source.start + found.end));
                        if ranges.len() > j::MAX_FRAGMENTS {
                            return Err("More than 2048 fragments".into());
                        }
                    }
                }
                if ranges.is_empty() {
                    return Err("No valid JSON fragments found".into());
                }
                let count = ranges.len();
                let tab = self.tab_mut();
                tab.multi
                    .select_ranges(&mut tab.doc, ranges)
                    .map_err(|_| "Cannot activate selections")?;
                tab.reveal();
                self.editor_focus();
                self.notify(format!("{count} JSON fragment(s) selected"));
                Ok(())
            }
            "check-syntax" | "error-history" => {
                if let Some((detail, line, col, offset)) =
                    j::syntax_location(&self.json_read_view(&s)?)?
                {
                    self.record_json_syntax(detail.clone(), r.start + offset, line, col);
                    if mode == "check-syntax" {
                        self.notify(detail);
                    }
                } else {
                    let status = self.tr("JSON 语法有效", "JSON syntax is valid");
                    self.json_tools.status = status.into();
                    if mode == "check-syntax" {
                        self.notify(status);
                    }
                }
                Ok(())
            }
            "sort-arrays" => {
                let mut value = j::parse(&s)?;
                j::sort_arrays(
                    &mut value,
                    self.json_tools.descending,
                    self.json_tools.recursive,
                    &self.json_tools.pattern,
                )?;
                self.json_output(j::pretty(&value)?, false)
            }
            "json-to-jsonl" => self.json_output(j::json_to_lines(&s)?, false),
            "jsonl-to-json" => self.json_output(j::lines_to_json(&s)?, false),
            "yaml-export" => self.json_output(j::yaml(&self.json_read_value(&s)?)?, true),
            "quote" | "unquote" => {
                // Exact unescaping; do not rewrite CR/LF within a JSON string.
                let text = if mode == "quote" {
                    j::quote(&s)?
                } else {
                    j::unquote(&s)?
                };
                if self.tab().read_only {
                    return Err("Document is read-only".into());
                }
                let end = r.start + text.len();
                self.doc_mut()
                    .replace_range(r.clone(), &text)
                    .map_err(|e| e.to_string())?;
                let _ = self.doc_mut().set_selection(r.start, end);
                self.tab_mut().reveal();
                Ok(())
            }
            "regex-results" => {
                let v = j::regex_matches(&s, &self.json_tools.pattern)?;
                self.json_output(j::pretty(&v)?, true)
            }
            "json-from-files" => {
                let data = if self.json_tools.import_folder {
                    let glob = self.json_tools.pattern.trim();
                    notepadcp_plugins::json_import::from_folder(
                        Path::new(&self.json_tools.folder_input),
                        if glob.is_empty() { "*.json" } else { glob },
                        self.json_tools.folder_recursive,
                    )?
                } else {
                    let files: Vec<PathBuf> = if self.json_tools.picked_files.is_empty() {
                        self.json_tools
                            .text
                            .lines()
                            .map(str::trim)
                            .filter(|l| !l.is_empty())
                            .map(PathBuf::from)
                            .collect()
                    } else {
                        self.json_tools.picked_files.clone()
                    };
                    notepadcp_plugins::json_import::from_paths(&files)?
                };
                self.json_output(j::pretty(&data)?, true)
            }
            "schema-validate" => {
                let value = self.json_read_value(&s)?;
                let input = self.json_tools.text.trim();
                let rule = if input.is_empty() {
                    let name = self
                        .doc()
                        .path()
                        .and_then(|p| p.file_name())
                        .and_then(|s| s.to_str())
                        .unwrap_or("");
                    let mut found = None;
                    for (pattern, v) in &self.json_tools.associations {
                        if schema::filename_matches(pattern, name)? {
                            found = Some(v.clone());
                            break;
                        }
                    }
                    found.ok_or("Enter a schema file path or associate one with this filename")?
                } else {
                    j::read_json_file(Path::new(input))?
                };
                let errors = schema::validate(&value, &rule)?;
                if errors.is_empty() {
                    self.json_tools.status = "Valid against supported schema keywords".into();
                } else {
                    self.json_tools.status = errors.join("\n");
                    self.json_tools.error(self.json_tools.status.clone());
                }
                Ok(())
            }
            "schema-associate" => {
                let pattern = self.json_tools.filename.trim().to_owned();
                if pattern.is_empty() || pattern.len() > 256 {
                    return Err("Filename glob must contain 1–256 bytes".into());
                }
                schema::filename_matches(&pattern, "test.json")?;
                let v = j::read_json_file(Path::new(self.json_tools.text.trim()))?;
                if self.json_tools.associations.len() >= 32
                    && !self
                        .json_tools
                        .associations
                        .iter()
                        .any(|(p, _)| p == &pattern)
                {
                    return Err("Maximum 32 filename associations".into());
                }
                let old = self.json_tools.associations.clone();
                self.json_tools.associations.retain(|(p, _)| p != &pattern);
                self.json_tools.associations.push((pattern, v));
                if let Err(e) = self.json_tools.save(&self.dir) {
                    self.json_tools.associations = old;
                    return Err(e);
                }
                self.json_tools.status = "Association saved locally".into();
                Ok(())
            }
            "schema-infer" => {
                self.json_output(j::pretty(&schema::infer(&self.json_read_value(&s)?))?, true)
            }
            "schema-sample" => self.json_output(j::pretty(&schema::sample(&j::parse(&s)?)?)?, true),
            "run-tests" => {
                let checks = j::self_test_report()?;
                self.json_tools.status = checks.join("\n");
                Ok(())
            }
            _ => Ok(()),
        }
    }
    /// Host-only command router; caller must check the trusted embedded manifest.
    pub fn try_json_tool(&mut self, id: &str) -> bool {
        let Some(mode) = id.strip_prefix("cpnotepad-json-tools.") else {
            return false;
        };
        if !matches!(
            mode,
            "tree"
                | "path-at-caret"
                | "select-fragments"
                | "error-history"
                | "check-syntax"
                | "sort-arrays"
                | "settings"
                | "schema-validate"
                | "schema-associate"
                | "schema-infer"
                | "schema-sample"
                | "run-tests"
                | "about"
                | "docs"
                | "json-to-jsonl"
                | "jsonl-to-json"
                | "yaml-export"
                | "quote"
                | "unquote"
                | "ini-tree"
                | "regex-results"
                | "json-from-files"
                | "json-from-url"
        ) {
            return false;
        }
        self.cancel_json_tools_dialog();
        self.json_tools.load(&self.dir);
        self.json_tools.mode = mode.into();
        if mode == "json-from-files" {
            self.json_tools.picked_files.clear();
            self.json_tools.folder_input.clear();
            self.json_tools.folder_recursive = false;
            self.json_tools.import_folder = false;
        }
        self.json_tools.status.clear();
        if self.tab().multi.active(self.doc()) && mode != "select-fragments" {
            self.notify("Select a single JSON range first");
            return true;
        }
        if matches!(
            mode,
            "sort-arrays"
                | "settings"
                | "schema-validate"
                | "schema-associate"
                | "regex-results"
                | "json-from-files"
                | "json-from-url"
                | "about"
                | "docs"
        ) {
            self.json_tools.text.clear();
            self.json_tools.pattern.clear();
            self.prompt(Modal::JsonTools);
            return true;
        }
        match self.json_action(mode) {
            Ok(()) => {
                if matches!(
                    mode,
                    "tree" | "path-at-caret" | "ini-tree" | "error-history" | "run-tests"
                ) {
                    self.prompt(Modal::JsonTools);
                }
            }
            Err(e) => {
                self.json_tools.error(e.clone());
                self.notify(e);
            }
        }
        true
    }
    pub fn render_json_tools(&mut self, ui: &mut Ui<'_>) {
        let english = self.prefs.english;
        let tr = |zh: &'static str, en: &'static str| if english { en } else { zh };
        let mode = self.json_tools.mode.clone();
        let mut run = false;
        let mut close = false;
        let mut jump = None;
        let mut error_jump = None;
        let mut children_jump: Option<Vec<Range<usize>>> = None;
        let mut copy_raw: Option<Range<usize>> = None;
        let mut query_run = false;
        let mut csv_request: Option<Range<usize>> = None;
        match mode.as_str() {
            "tree" | "path-at-caret" | "ini-tree" => {
                let state = &mut self.json_tools;
                if mode == "path-at-caret" {
                    ui.row().w_fill().gap(4).children(|ui| {
                        ui.text_input(&mut state.text).w_fill().read_only();
                        if ui
                            .button(tr("复制路径", "Copy path"))
                            .outline()
                            .small()
                            .clicked()
                        {
                            ui.copy_text(&state.text);
                        }
                    });
                }
                ui.row().w_fill().children(|ui| {
                    if ui
                        .button(tr("全部折叠", "Collapse all"))
                        .outline()
                        .small()
                        .clicked()
                    {
                        state.expanded.clear();
                        state.expanded.insert(0);
                        state.page = 0;
                    }
                    if ui
                        .button(tr("全部展开", "Expand all"))
                        .outline()
                        .small()
                        .clicked()
                    {
                        state.expanded = state
                            .nodes
                            .iter()
                            .enumerate()
                            .filter(|(_, n)| n.expandable)
                            .map(|(i, _)| i)
                            .collect();
                        state.page = 0;
                    }
                    ui.text(format!("{} {}", state.nodes.len(), tr("节点", "nodes")))
                        .muted();
                });
                if mode != "ini-tree" {
                    ui.row().w_fill().gap(4).children(|ui| {
                        ui.text_input(&mut state.tree_query)
                            .w_fill()
                            .placeholder("@[:].name");
                        if ui.button(tr("查询", "Query")).outline().small().clicked() {
                            query_run = true;
                        }
                        if ui.button(tr("重置", "Reset")).outline().small().clicked() {
                            state.tree_query = "@".into();
                            state.tree_matches = None;
                            state.expanded.clear();
                            state.expanded.insert(0);
                            state.page = 0;
                        }
                    });
                    ui.text(tr("只读查询子集：@、.字段、[索引]、[:]、[@.字段 < 3]。不执行代码。","Read-only query subset: @, .field, [index], [:], [@.field < 3]. No code execution.")).muted().text_sm();
                }
                if let Some(selected) = state.nodes.get(state.tree_selected) {
                    ui.row().w_fill().gap(4).children(|ui| {
                        if ui
                            .button(tr("复制路径", "Copy node path"))
                            .outline()
                            .small()
                            .clicked()
                        {
                            ui.copy_text(&selected.path);
                        }
                        if ui
                            .button(tr("复制键", "Copy key"))
                            .outline()
                            .small()
                            .disabled(selected.parent.is_none())
                            .clicked()
                        {
                            if let Some(key) = selected.path.rsplit('/').next() {
                                ui.copy_text(key.replace("~1", "/").replace("~0", "~"));
                            }
                        }
                        if ui
                            .button(tr("复制值", "Copy value"))
                            .outline()
                            .small()
                            .disabled(state.source.is_none())
                            .clicked()
                        {
                            copy_raw = Some(selected.range.clone());
                        }
                        if ui
                            .button(tr("选中子项", "Select children"))
                            .outline()
                            .small()
                            .disabled(state.source.is_none() || !selected.expandable)
                            .clicked()
                        {
                            children_jump = Some(
                                state
                                    .nodes
                                    .iter()
                                    .filter(|n| n.parent == Some(state.tree_selected))
                                    .map(|n| n.range.clone())
                                    .collect(),
                            );
                        }
                    });
                }
                if mode != "ini-tree" {
                    if let Some(selected) = state.nodes.get(state.tree_selected) {
                        ui.row().w_fill().gap(4).children(|ui| {
                            ui.text(tr("分隔符", "Delimiter")).muted().text_sm();
                            ui.select(
                                &mut state.csv_separator,
                                &[(0, "Comma"), (1, "Tab"), (2, "Semicolon")],
                            );
                            if ui
                                .button(tr("所选子树导出 CSV", "Export selected subtree to CSV"))
                                .outline()
                                .small()
                                .disabled(state.source.is_none())
                                .clicked()
                            {
                                csv_request = Some(selected.range.clone());
                            }
                        });
                    }
                }
                let mut shown = Vec::new();
                for (i, n) in state.nodes.iter().enumerate() {
                    if state
                        .tree_matches
                        .as_ref()
                        .is_some_and(|matches| !matches.contains(&i))
                    {
                        continue;
                    }
                    if n.parent.is_none() || n.parent.is_some_and(|p| state.expanded.contains(&p)) {
                        // Only show descendants when every ancestor is expanded.
                        let mut ancestor = n.parent;
                        let mut visible = true;
                        while let Some(p) = ancestor {
                            if !state.expanded.contains(&p) {
                                visible = false;
                                break;
                            }
                            ancestor = state.nodes[p].parent;
                        }
                        if visible {
                            shown.push(i);
                        }
                    }
                }
                let pages = shown.len().max(1).div_ceil(150);
                state.page = state.page.min(pages - 1);
                let h = (ui.window_size().1 - if mode == "ini-tree" { 280. } else { 400. })
                    .clamp(60., 280.);
                ui.scroll().w_fill().h(h).scrollbar_gutter().children(|ui| {
                    for i in shown.iter().skip(state.page * 150).take(150).copied() {
                        let n = &state.nodes[i];
                        let active = state.expanded.contains(&i);
                        ui.key(i, |ui| {
                            ui.row().w_fill().gap(3).children(|ui| {
                                ui.text(" ".repeat(n.depth.min(16) * 2)).mono();
                                if n.expandable {
                                    if ui
                                        .button(if active { "▾" } else { "▸" })
                                        .outline()
                                        .small()
                                        .clicked()
                                    {
                                        if active {
                                            state.expanded.remove(&i);
                                        } else {
                                            state.expanded.insert(i);
                                        }
                                    }
                                }
                                ui.text(if state.show_paths {
                                    format!("{}  {}", n.label, n.path)
                                } else {
                                    n.label.clone()
                                })
                                .mono()
                                .truncate()
                                .w_fill();
                                if ui
                                    .button(if i == state.tree_selected {
                                        "●"
                                    } else {
                                        "○"
                                    })
                                    .outline()
                                    .small()
                                    .clicked()
                                {
                                    state.tree_selected = i;
                                }
                                if state.source.is_some()
                                    && ui.button(tr("定位", "Go")).small().outline().clicked()
                                {
                                    jump = Some(n.range.clone());
                                }
                            })
                        });
                    }
                });
                ui.row().w_fill().children(|ui| {
                    if ui.button("‹").small().disabled(state.page == 0).clicked() {
                        state.page -= 1;
                    }
                    ui.text(format!("{}/{}", state.page + 1, pages));
                    if ui
                        .button("›")
                        .small()
                        .disabled(state.page + 1 >= pages)
                        .clicked()
                    {
                        state.page += 1;
                    }
                });
            }
            "error-history" => {
                let h = (ui.window_size().1 - 250.).clamp(80., 310.);
                if ui
                    .button(tr("清空历史", "Clear history"))
                    .outline()
                    .small()
                    .clicked()
                {
                    self.json_tools.history.clear();
                }
                ui.scroll().h(h).w_fill().scrollbar_gutter().children(|ui| {
                    for e in self.json_tools.history.iter().rev() {
                        let current = e.location.filter(|(tab, rev, _, _, _)| {
                            *tab == self.tab().id && *rev == self.doc().revision()
                        });
                        ui.row().w_fill().gap(4).children(|ui| {
                            if let Some((_, _, _, line, col)) = e.location {
                                ui.text(format!("{line}:{col}")).mono().text_sm();
                            }
                            ui.text(&e.message).w_fill().text_sm();
                            if let Some((_, _, at, _, _)) = current {
                                if ui.button(tr("定位", "Go")).outline().small().clicked() {
                                    error_jump = Some(at);
                                }
                            }
                        });
                    }
                });
            }
            "sort-arrays" => {
                ui.checkbox(&mut self.json_tools.descending, tr("降序", "Descending"));
                ui.checkbox(
                    &mut self.json_tools.recursive,
                    tr("递归排序所有数组", "Recursively sort every array"),
                );
                ui.text(tr(
                    "对象排序字段（可选）",
                    "Object field to sort by (optional)",
                ));
                ui.text_input(&mut self.json_tools.pattern).w_fill();
                run = ui.button(tr("排序", "Sort")).primary().clicked();
            }
            "settings" => {
                let before = (
                    self.json_tools.show_paths,
                    self.json_tools.descending,
                    self.json_tools.recursive,
                    self.json_tools.validate_on_open,
                    self.json_tools.hard_tabs,
                    self.json_tools.indent_width,
                    self.json_tools.compact_spaces,
                    self.json_tools.jsonc_read,
                    self.json_tools.auto_lint,
                );
                let height = (ui.window_size().1 - 150.).clamp(120., 500.);
                ui.scroll().w_fill().h(height).scrollbar_gutter().children(|ui|{
                ui.text(tr(
                    "本地保存的 JSON 工具设置",
                    "Locally saved JSON Tools settings",
                ))
                .muted();
                ui.checkbox(
                    &mut self.json_tools.show_paths,
                    tr(
                        "树节点显示 JSON Pointer",
                        "Show JSON Pointer in tree labels",
                    ),
                );
                ui.checkbox(
                    &mut self.json_tools.descending,
                    tr("默认降序", "Default descending"),
                );
                ui.checkbox(
                    &mut self.json_tools.recursive,
                    tr("默认递归排序", "Default recursive sort"),
                );
                ui.checkbox(
                    &mut self.json_tools.validate_on_open,
                    tr(
                        "打开匹配文件时自动验证",
                        "Validate matching documents on open",
                    ),
                );
                ui.checkbox(
                    &mut self.json_tools.jsonc_read,
                    tr(
                        "允许 JSONC 读取（注释、末尾逗号）",
                        "Allow JSONC reads (comments, trailing comma)",
                    ),
                );
                ui.text(tr(
                    "格式化和修改命令仍要求严格 JSON，避免丢失注释。",
                    "Formatting/editing still require strict JSON to avoid losing comments.",
                ))
                .muted()
                .text_sm();
                ui.checkbox(
                    &mut self.json_tools.auto_lint,
                    tr(
                        "自动检查当前 JSON 文档语法",
                        "Automatically check active JSON syntax",
                    ),
                );
                ui.text(tr("停止编辑约 0.8 秒后检查，仅当前 JSON/JSONC 文档（最多 128 KiB）。不弹窗，不改写。","Checks after 0.8 s idle, only active JSON/JSONC docs up to 128 KiB. No popups or edits.")).muted().text_sm();
                ui.separator();
                ui.checkbox(
                    &mut self.json_tools.hard_tabs,
                    tr("使用制表符缩进", "Indent with hard tabs"),
                );
                ui.text(tr("空格缩进宽度", "Space indentation width"));
                ui.select(
                    &mut self.json_tools.indent_width,
                    &[
                        (1, "1"),
                        (2, "2"),
                        (3, "3"),
                        (4, "4"),
                        (5, "5"),
                        (6, "6"),
                        (7, "7"),
                        (8, "8"),
                    ],
                )
                .disabled(self.json_tools.hard_tabs);
                ui.checkbox(
                    &mut self.json_tools.compact_spaces,
                    tr(
                        "压缩时保留逗号和冒号后的空格",
                        "Keep spaces after commas and colons in compact output",
                    ),
                );
                });
                let after = (
                    self.json_tools.show_paths,
                    self.json_tools.descending,
                    self.json_tools.recursive,
                    self.json_tools.validate_on_open,
                    self.json_tools.hard_tabs,
                    self.json_tools.indent_width,
                    self.json_tools.compact_spaces,
                    self.json_tools.jsonc_read,
                    self.json_tools.auto_lint,
                );
                if before != after {
                    if let Err(e) = self.json_tools.save(&self.dir) {
                        (
                            self.json_tools.show_paths,
                            self.json_tools.descending,
                            self.json_tools.recursive,
                            self.json_tools.validate_on_open,
                            self.json_tools.hard_tabs,
                            self.json_tools.indent_width,
                            self.json_tools.compact_spaces,
                            self.json_tools.jsonc_read,
                            self.json_tools.auto_lint,
                        ) = before;
                        self.json_tools.error(e);
                    }
                }
                ui.text(format!(
                    "{} 1 MiB; {} 20,000",
                    tr("输入/输出上限", "Input/output limit"),
                    tr("节点上限", "Node limit")
                ));
            }
            "schema-validate" | "schema-associate" => {
                ui.text(tr(
                    "受支持的 Schema 子集；不进行网络引用解析。",
                    "Supported schema subset; no network reference resolution.",
                ))
                .muted();
                if mode == "schema-associate" {
                    ui.text(tr("文件名模式", "Filename pattern (glob)"));
                    ui.text_input(&mut self.json_tools.filename)
                        .w_fill()
                        .placeholder("*.json");
                }
                ui.text(tr("Schema JSON 文件完整路径", "Full path to schema JSON"));
                ui.row().w_fill().gap(6).children(|ui| {
                    ui.text_input(&mut self.json_tools.text)
                        .w_fill()
                        .max_length(4096);
                    if ui.button(tr("浏览…", "Browse…")).outline().clicked() {
                        self.pick_json_input(Picker::JsonSchema);
                    }
                });
                if mode == "schema-validate" {
                    ui.text(tr(
                        "留空使用已关联的文件名模式。",
                        "Leave blank to use a saved matching filename association.",
                    ))
                    .muted();
                }
                run = ui
                    .button(if mode == "schema-associate" {
                        tr("关联", "Associate")
                    } else {
                        tr("验证", "Validate")
                    })
                    .primary()
                    .clicked();
                for (pattern, _) in &self.json_tools.associations {
                    ui.text(pattern).mono().text_sm();
                }
                if mode == "schema-associate"
                    && ui
                        .button(tr("清除所有关联", "Clear associations"))
                        .outline()
                        .small()
                        .clicked()
                {
                    let old = std::mem::take(&mut self.json_tools.associations);
                    if let Err(e) = self.json_tools.save(&self.dir) {
                        self.json_tools.associations = old;
                        self.json_tools.error(e);
                    }
                }
            }
            "regex-results" => {
                ui.text(tr(
                    "Rust 正则表达式；结果含字节位置及捕获组。",
                    "Rust regular expression; results contain byte offsets and captured groups.",
                ));
                ui.text_input(&mut self.json_tools.pattern).w_fill();
                run = ui
                    .button(tr("生成结果", "Find matches"))
                    .primary()
                    .clicked();
            }
            "json-from-files" => {
                ui.row().w_fill().gap(6).children(|ui| {
                    if ui
                        .button(tr("选择文件…", "Choose files…"))
                        .outline()
                        .clicked()
                    {
                        self.pick_json_input(Picker::JsonFiles);
                    }
                    if ui
                        .button(tr("选择文件夹…", "Choose folder…"))
                        .outline()
                        .clicked()
                    {
                        self.pick_json_input(Picker::JsonFolder);
                    }
                });
                if self.json_tools.import_folder {
                    ui.text(tr(
                        "只读取所选目录内匹配的 JSON 文件。",
                        "Only matching JSON files in the chosen folder will be read.",
                    ))
                    .muted();
                    ui.text_input(&mut self.json_tools.folder_input)
                        .w_fill()
                        .max_length(4096);
                    ui.text_input(&mut self.json_tools.pattern)
                        .w_fill()
                        .placeholder("*.json")
                        .max_length(180);
                    ui.checkbox(
                        &mut self.json_tools.folder_recursive,
                        tr("包括子目录", "Include subfolders"),
                    );
                } else if !self.json_tools.picked_files.is_empty() {
                    ui.text(format!(
                        "{}: {}",
                        tr("已选文件", "Selected files"),
                        self.json_tools.picked_files.len()
                    ))
                    .font_medium();
                    for path in self.json_tools.picked_files.iter().take(4) {
                        ui.text(path.file_name().unwrap_or_default().to_string_lossy())
                            .truncate()
                            .text_sm();
                    }
                    if ui
                        .button(tr("清除选择", "Clear selection"))
                        .outline()
                        .small()
                        .clicked()
                    {
                        self.json_tools.picked_files.clear();
                    }
                } else {
                    ui.text(tr(
                        "也可以手动输入完整文件路径，每行一个。",
                        "Or enter one full file path per line.",
                    ))
                    .muted();
                    ui.textarea(&mut self.json_tools.text)
                        .w_fill()
                        .multiline(3)
                        .max_length(8192);
                }
                run = ui.button(tr("读取 JSON", "Read JSON")).primary().clicked();
            }
            "json-from-url" => {
                ui.text(tr("仅 HTTPS 公共地址，明确点击后才发起请求。不发送编辑内容或凭据。", "Public HTTPS URL only. A request is sent only after clicking Fetch; no editor contents or credentials are sent.")).muted();
                if let Some(job) = &self.json_tools.fetch_job {
                    match job.try_recv() {
                        Ok(Ok(value)) => {
                            self.json_tools.fetch_job = None;
                            if self.json_tools.discard_fetch {
                                self.json_tools.status.clear();
                            } else {
                                match j::pretty(&value) {
                                    Ok(text) => {
                                        self.json_tools.fetched = Some(text);
                                        self.json_tools.status = tr(
                                            "已获取 JSON，请选择是否打开。",
                                            "JSON fetched. Choose whether to open it.",
                                        )
                                        .into();
                                    }
                                    Err(e) => self.json_tools.error(e),
                                }
                            }
                        }
                        Ok(Err(_)) | Err(mpsc::TryRecvError::Disconnected) => {
                            self.json_tools.fetch_job = None;
                            if self.json_tools.discard_fetch {
                                self.json_tools.status.clear();
                            } else {
                                self.json_tools.status = tr(
                                    "请求失败或被安全限制阻止。",
                                    "Request failed or was blocked by safety limits.",
                                )
                                .into();
                            }
                        }
                        Err(mpsc::TryRecvError::Empty) => {
                            ui.request_repaint_after(Duration::from_millis(100))
                        }
                    }
                }
                ui.text(tr(
                    "每行一个 URL，最多 8 个；多个结果按输入顺序放进数组。",
                    "One URL per line, up to 8. Batch results retain input order.",
                ))
                .text_sm();
                ui.textarea(&mut self.json_tools.text)
                    .w_fill()
                    .multiline(3)
                    .max_length(16384)
                    .placeholder("https://example.com/data.json");
                if ui
                    .button(tr("获取 JSON", "Fetch JSON"))
                    .primary()
                    .disabled(
                        self.json_tools.fetch_job.is_some()
                            || self.json_tools.text.trim().is_empty(),
                    )
                    .clicked()
                {
                    let urls: Vec<String> = std::mem::take(&mut self.json_tools.text)
                        .lines()
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                        .map(str::to_owned)
                        .collect();
                    let stop = Arc::new(AtomicBool::new(false));
                    self.json_tools.fetch_cancel = Some(stop.clone());
                    self.json_tools.fetched = None;
                    self.json_tools.discard_fetch = false;
                    let (tx, rx) = mpsc::channel();
                    if urls.is_empty()
                        || urls.len() > 8
                        || urls
                            .iter()
                            .any(|url| url.len() > 2048 || !url.starts_with("https://"))
                    {
                        self.json_tools.status =
                            tr("必须使用 HTTPS URL。", "An HTTPS URL is required.").into();
                    } else {
                        self.json_tools.status = tr("请求中…", "Fetching…").into();
                        match std::thread::Builder::new().name("json-fetch".into()).spawn(
                            move || {
                                let result =
                                    notepadcp_plugins::json_import::from_urls(&urls, &stop)
                                        .and_then(|mut value| {
                                            if urls.len() == 1 {
                                                value
                                                    .as_array_mut()
                                                    .and_then(|a| a.pop())
                                                    .ok_or_else(|| {
                                                        "Missing JSON response".to_string()
                                                    })
                                            } else {
                                                Ok(value)
                                            }
                                        });
                                let _ = tx.send(result);
                            },
                        ) {
                            Ok(_) => {
                                self.json_tools.fetch_job = Some(rx);
                                ui.request_repaint_after(Duration::from_millis(100));
                            }
                            Err(_) => {
                                self.json_tools.status =
                                    tr("无法启动请求。", "Could not start request.").into()
                            }
                        }
                    }
                }
                if self.json_tools.fetched.is_some()
                    && ui
                        .button(tr("打开到新文档", "Open in new document"))
                        .primary()
                        .clicked()
                {
                    if let Some(text) = self.json_tools.fetched.take() {
                        match self.json_output(text, true) {
                            Ok(()) => close = true,
                            Err(e) => self.json_tools.error(e),
                        }
                    }
                }
            }
            "about" => {
                ui.text("Json Tools · NotepadCP").font_medium();
                ui.text(tr(
                    "独立 MIT 实现，严格 JSON 解析。",
                    "Independent MIT implementation; strict JSON parsing.",
                ));
            }
            "docs" => {
                ui.text(tr("选中文本或整个文档。树显示原始字节位置；JSON Pointer 遵循 RFC 6901。JSON Lines 与 YAML 支持导出；Schema 为受限子集；正则输出创建新文档。","Select text or use the whole document. Tree entries use original byte offsets; JSON Pointer follows RFC 6901. JSON Lines and YAML export supported; schema supports a restricted subset; regex results open a new document."));
            }
            _ => {}
        }
        if !self.json_tools.status.is_empty() {
            ui.scroll().w_fill().max_h(100.).children(|ui| {
                ui.text(&self.json_tools.status).w_fill().text_sm();
            });
        }
        ui.separator();
        ui.row().w_fill().justify_end().children(|ui| {
            close |= ui.button(tr("完成", "Done")).outline().clicked();
        });
        if query_run {
            if let Some((id, revision, base)) = self.json_tools.source {
                if self.tab().id == id && self.doc().revision() == revision {
                    let end = self
                        .json_tools
                        .nodes
                        .first()
                        .map(|n| n.range.end)
                        .unwrap_or(0);
                    match self
                        .doc()
                        .text()
                        .get(base..base + end)
                        .ok_or("Invalid tree source range".into())
                        .and_then(|source| {
                            let view = self.json_read_view(source)?;
                            j::query_nodes(
                                &view,
                                &self.json_tools.nodes,
                                &self.json_tools.tree_query,
                            )
                        }) {
                        Ok(indices) => {
                            let mut visible = BTreeSet::new();
                            let mut expanded = BTreeSet::new();
                            for &i in &indices {
                                visible.insert(i);
                                let mut parent = self.json_tools.nodes[i].parent;
                                while let Some(p) = parent {
                                    visible.insert(p);
                                    expanded.insert(p);
                                    parent = self.json_tools.nodes[p].parent;
                                }
                            }
                            // Preserve matched containers' descendants so expanding
                            // the results allows browsing their original subtrees.
                            let matched = indices.iter().copied().collect::<BTreeSet<_>>();
                            for i in 0..self.json_tools.nodes.len() {
                                let mut parent = self.json_tools.nodes[i].parent;
                                while let Some(p) = parent {
                                    if matched.contains(&p) {
                                        visible.insert(i);
                                        break;
                                    }
                                    parent = self.json_tools.nodes[p].parent;
                                }
                            }
                            self.json_tools.tree_selected = indices.first().copied().unwrap_or(0);
                            self.json_tools.expanded = expanded;
                            self.json_tools.tree_matches = Some(visible);
                            self.json_tools.page = 0;
                            self.json_tools.status = format!("{} matching node(s)", indices.len());
                        }
                        Err(e) => self.json_tools.error(e),
                    }
                } else {
                    self.json_tools
                        .error("Source document changed; reopen tree".into());
                }
            }
        }
        if let Some(r) = csv_request {
            if let Some((id, revision, base)) = self.json_tools.source {
                if self.tab().id == id && self.doc().revision() == revision {
                    let sep = [',', '\t', ';'][self.json_tools.csv_separator.min(2)];
                    let result = self
                        .doc()
                        .text()
                        .get(base + r.start..base + r.end)
                        .ok_or("Invalid tree source range".into())
                        .and_then(|s| self.json_read_value(s))
                        .and_then(|v| j::csv(&v, sep));
                    match result.and_then(|csv| self.json_output(csv, true)) {
                        Ok(()) => close = true,
                        Err(e) => self.json_tools.error(e),
                    }
                } else {
                    self.json_tools
                        .error("Source document changed; reopen tree".into());
                }
            }
        }
        if let Some(r) = copy_raw {
            if let Some((id, rev, base)) = self.json_tools.source {
                if self.tab().id == id && self.doc().revision() == rev {
                    if let Some(raw) = self.doc().text().get(base + r.start..base + r.end) {
                        ui.copy_text(raw);
                    }
                } else {
                    self.json_tools
                        .error("Source document changed; reopen tree".into());
                }
            }
        }
        if let Some(mut ranges) = children_jump {
            if let Some((id, rev, base)) = self.json_tools.source {
                if self.tab().id == id && self.doc().revision() == rev {
                    if ranges.is_empty() || ranges.len() > j::MAX_FRAGMENTS {
                        self.json_tools.status =
                            "No children or too many children (maximum 2048)".into();
                    } else {
                        for r in &mut ranges {
                            r.start += base;
                            r.end += base;
                        }
                        let tab = self.tab_mut();
                        if tab.multi.select_ranges(&mut tab.doc, ranges).is_ok() {
                            tab.reveal();
                            self.editor_focus();
                            close = true;
                        }
                    }
                } else {
                    self.json_tools
                        .error("Source document changed; reopen tree".into());
                }
            }
        }
        if let Some(at) = error_jump {
            let _ = self.doc_mut().set_selection(at, at);
            self.tab_mut().reveal();
            self.editor_focus();
            close = true;
        }
        if let Some(r) = jump {
            if let Some((id, revision, base)) = self.json_tools.source {
                if self.tab().id == id && self.doc().revision() == revision {
                    let _ = self.doc_mut().set_selection(base + r.start, base + r.end);
                    self.tab_mut().reveal();
                    self.editor_focus();
                    close = true;
                } else {
                    self.json_tools
                        .error("Source document changed; reopen tree".into());
                }
            }
        }
        if run {
            match self.json_action(&mode) {
                Ok(()) => {
                    if matches!(
                        mode.as_str(),
                        "sort-arrays" | "regex-results" | "json-from-files" | "json-from-url"
                    ) {
                        close = true;
                    }
                }
                Err(e) => self.json_tools.error(e),
            }
        }
        if close {
            self.cancel_json_tools_dialog();
            self.modal = Modal::None;
            self.editor_focus();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn json_tool_settings_round_trip() {
        let dir = tempfile::tempdir().unwrap();
        let mut s = JsonToolsState::default();
        s.descending = true;
        s.recursive = true;
        s.show_paths = true;
        s.validate_on_open = true;
        s.jsonc_read = true;
        s.auto_lint = true;
        s.save(dir.path()).unwrap();
        let mut restored = JsonToolsState::default();
        restored.load(dir.path());
        assert!(
            restored.descending
                && restored.recursive
                && restored.show_paths
                && restored.validate_on_open
                && restored.jsonc_read
                && restored.auto_lint
        );
        assert!(restored.associations.is_empty());
    }
    #[test]
    fn fragment_command_selects_exact_ranges_and_keeps_scope() {
        let dir = tempfile::tempdir().unwrap();
        let mut editor = Editor::open(dir.path().join("config"), true, vec![]);
        let text = r#"α {"x":1} skip [2,3] ω"#;
        editor.doc_mut().replace_range(0..0, text).unwrap();
        editor.doc_mut().set_selection(0, 0).unwrap();
        assert!(editor.try_json_tool("cpnotepad-json-tools.select-fragments"));
        assert!(editor.tab().multi.active(editor.doc()));
        assert_eq!(
            editor.tab().multi.selected(editor.doc()).unwrap(),
            format!(r#"{{"x":1}}{}[2,3]"#, editor.doc().eol().as_str())
        );
        assert!(editor.try_json_tool("cpnotepad-json-tools.select-fragments"));
        assert_eq!(editor.tab().multi.spans.len(), 2);
        editor.tab_mut().multi.clear();
        let start = text.find("[2,3]").unwrap();
        editor.doc_mut().set_selection(start, text.len()).unwrap();
        assert!(editor.try_json_tool("cpnotepad-json-tools.select-fragments"));
        assert_eq!(editor.doc().selected_text(), "[2,3]");
    }
    #[test]
    fn check_syntax_records_error_without_opening_history() {
        let dir = tempfile::tempdir().unwrap();
        let mut editor = Editor::open(dir.path().join("config"), true, vec![]);
        editor.doc_mut().replace_range(0..0, "{").unwrap();
        assert!(editor.try_json_tool("cpnotepad-json-tools.check-syntax"));
        assert_eq!(editor.modal, Modal::None);
        assert_eq!(editor.json_tools.history.len(), 1);
        assert!(editor.try_json_tool("cpnotepad-json-tools.error-history"));
        assert_eq!(editor.modal, Modal::JsonTools);
    }
    #[test]
    fn formatting_keeps_duplicate_keys_and_undo() {
        let dir = tempfile::tempdir().unwrap();
        let mut editor = Editor::open(dir.path().join("config"), true, vec![]);
        let input = "\u{feff}{\"x\":1e+3, \"x\":-0}";
        editor.doc_mut().replace_range(0..0, input).unwrap();
        editor.doc_mut().set_selection(0, 0).unwrap();
        assert!(editor.try_json_format("cpnotepad-json-tools.format"));
        assert!(editor.doc().text().starts_with('\u{feff}'));
        assert_eq!(editor.doc().text().matches("\"x\"").count(), 2);
        assert!(editor.doc().text().contains("1e+3"));
        editor.doc_mut().undo();
        assert_eq!(editor.doc().text(), input);
    }
    #[test]
    fn multi_format_is_atomic_and_preserves_outside_text() {
        let dir = tempfile::tempdir().unwrap();
        let mut editor = Editor::open(dir.path().join("config"), true, vec![]);
        let input = r#"prefix {"z": 1e3} mid [2, 3] suffix"#;
        editor.doc_mut().replace_range(0..0, input).unwrap();
        editor.doc_mut().set_selection(0, 0).unwrap();
        editor.try_json_tool("cpnotepad-json-tools.select-fragments");
        assert!(editor.try_json_format("cpnotepad-json-tools.minify"));
        assert_eq!(editor.doc().text(), r#"prefix {"z":1e3} mid [2,3] suffix"#);
        assert!(editor.tab().multi.active(editor.doc()));
        assert!(editor.doc_mut().undo());
        assert_eq!(editor.doc().text(), input);
        let input = "x [1] y { bad } z";
        let len = editor.doc().text().len();
        editor.doc_mut().replace_range(0..len, input).unwrap();
        let r1 = input.find('[').unwrap()..input.find(']').unwrap() + 1;
        let r2 = input.find('{').unwrap()..input.find('}').unwrap() + 1;
        let tab = editor.tab_mut();
        tab.multi.select_ranges(&mut tab.doc, vec![r1, r2]).unwrap();
        editor.try_json_format("cpnotepad-json-tools.format");
        assert_eq!(editor.doc().text(), input);
    }
    #[test]
    fn offscreen_copy_path_and_error_navigation() {
        use cpui::{Context, Offscreen};
        let dir = tempfile::tempdir().unwrap();
        let mut editor = Editor::open(dir.path().join("config"), true, vec![]);
        editor.prefs.english = true;
        let mut ctx = Context::new(editor.skin().ui);
        ctx.set_window_focused(true);
        let mut surface =
            Offscreen::with_fonts(850., 640., 1., &crate::appearance_io::editor_fonts()).unwrap();
        fn click(ctx: &mut Context, label: &str) {
            let (node, _) = ctx
                .accessibility()
                .nodes
                .into_iter()
                .find(|(_, item)| {
                    item.label() == Some(label) && item.role() == cpui::accesskit::Role::Button
                })
                .unwrap_or_else(|| panic!("missing {label}"));
            assert!(ctx.accessibility_action(cpui::accesskit::ActionRequest {
                action: cpui::accesskit::Action::Click,
                target_tree: cpui::accesskit::TreeId::ROOT,
                target_node: node,
                data: None
            }));
        }
        let text = r#"{"a":[20]}"#;
        editor.doc_mut().replace_range(0..0, text).unwrap();
        let at = text.find("20").unwrap();
        editor.doc_mut().set_selection(at, at).unwrap();
        assert!(editor.try_json_tool("cpnotepad-json-tools.path-at-caret"));
        for _ in 0..5 {
            ctx.frame(&mut surface, &mut editor);
        }
        click(&mut ctx, "Copy path");
        let copied = ctx.frame(&mut surface, &mut editor);
        assert_eq!(copied.clipboard.as_deref(), Some("/a/0"));
        click(&mut ctx, "Select children");
        for _ in 0..3 {
            ctx.frame(&mut surface, &mut editor);
        }
        assert_eq!(editor.doc().selected_text(), "[20]");
        assert_eq!(editor.modal, Modal::None);
        let source = "{\n  \"a\": ]}";
        editor
            .doc_mut()
            .replace_range(0..text.len(), source)
            .unwrap();
        editor.doc_mut().set_selection(0, 0).unwrap();
        editor.try_json_tool("cpnotepad-json-tools.check-syntax");
        editor.try_json_tool("cpnotepad-json-tools.error-history");
        for _ in 0..5 {
            ctx.frame(&mut surface, &mut editor);
        }
        click(&mut ctx, "Go");
        for _ in 0..3 {
            ctx.frame(&mut surface, &mut editor);
        }
        assert_eq!(editor.doc().cursor(), source.find(']').unwrap());
        assert_eq!(editor.modal, Modal::None);
    }
    #[test]
    fn reviewed_file_picker_retains_native_paths_and_requires_read_button() {
        let root = tempfile::tempdir().unwrap();
        let mut e = Editor::open(root.path().join("prefs"), true, vec![]);
        let package = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("official-plugins/packages/cpnotepad-json-tools.json");
        e.plugins.install(&package, &e.dir.join("plugins")).unwrap();
        let p = root.path().join("中文 ; a.json");
        let q = root.path().join("b.json");
        std::fs::write(&p, "[1,2]").unwrap();
        std::fs::write(&q, "true").unwrap();
        e.plugin_command("cpnotepad-json-tools.json-from-files");
        assert_eq!(e.modal, Modal::JsonTools);
        let before = e.tabs.len();
        e.finish_json_picker(Picker::JsonFiles, vec![p.clone(), q.clone()]);
        assert_eq!(before, e.tabs.len());
        assert_eq!(e.json_tools.picked_files, vec![p, q]);
        e.json_action("json-from-files").unwrap();
        assert_eq!(
            serde_json::from_str::<Value>(e.doc().text()).unwrap(),
            serde_json::json!([[1, 2], true])
        );
    }
    #[test]
    fn offscreen_tree_csv_export_uses_selected_subtree() {
        use cpui::{Context, Offscreen};
        let dir = tempfile::tempdir().unwrap();
        let mut editor = Editor::open(dir.path().join("config"), true, vec![]);
        editor.prefs.english = true;
        let mut ctx = Context::new(editor.skin().ui);
        ctx.set_window_focused(true);
        let mut surface =
            Offscreen::with_fonts(850., 720., 1., &crate::appearance_io::editor_fonts()).unwrap();
        let source = r#"{"data":[{"b":2,"a":"x"},{"a":"y"}]}"#;
        editor.doc_mut().replace_range(0..0, source).unwrap();
        editor.doc_mut().set_selection(0, 0).unwrap();
        editor.try_json_tool("cpnotepad-json-tools.tree");
        // Set query field to known expression; execute via actual CPUI button.
        editor.json_tools.tree_query = "@.data".into();
        fn click(ctx: &mut Context, label: &str) {
            let (node, _) = ctx
                .accessibility()
                .nodes
                .into_iter()
                .find(|(_, item)| {
                    item.label() == Some(label) && item.role() == cpui::accesskit::Role::Button
                })
                .unwrap_or_else(|| panic!("missing {label}"));
            assert!(ctx.accessibility_action(cpui::accesskit::ActionRequest {
                action: cpui::accesskit::Action::Click,
                target_tree: cpui::accesskit::TreeId::ROOT,
                target_node: node,
                data: None
            }));
        }
        for _ in 0..5 {
            ctx.frame(&mut surface, &mut editor);
        }
        click(&mut ctx, "Query");
        for _ in 0..3 {
            ctx.frame(&mut surface, &mut editor);
        }
        assert_eq!(
            editor.json_tools.nodes[editor.json_tools.tree_selected].path,
            "/data"
        );
        click(&mut ctx, "Export selected subtree to CSV");
        for _ in 0..3 {
            ctx.frame(&mut surface, &mut editor);
        }
        assert_eq!(editor.doc().text(), "a,b\r\nx,2\r\ny,\r\n");
        assert_eq!(editor.modal, Modal::None);
    }
    #[test]
    fn relaxed_jsonc_view_keeps_comment_source_and_strict_format() {
        let dir = tempfile::tempdir().unwrap();
        let mut editor = Editor::open(dir.path().join("config"), true, vec![]);
        editor.json_tools.load(&editor.dir);
        editor.json_tools.jsonc_read = true;
        let src = "{/*备注*/ \"a\": [1, 2,],}";
        editor.doc_mut().replace_range(0..0, src).unwrap();
        editor.doc_mut().set_selection(0, 0).unwrap();
        editor.try_json_tool("cpnotepad-json-tools.tree");
        let n = editor
            .json_tools
            .nodes
            .iter()
            .find(|n| n.path == "/a/1")
            .unwrap();
        assert_eq!(&src[n.range.clone()], "2");
        editor.modal = Modal::None;
        editor.try_json_format("cpnotepad-json-tools.format");
        assert_eq!(editor.doc().text(), src);
    }
    #[test]
    fn auto_lint_debounces_current_json_and_does_not_touch_editor() {
        let dir = tempfile::tempdir().unwrap();
        let mut editor = Editor::open(dir.path().join("config"), true, vec![]);
        editor.prefs.english = true;
        editor.json_tools.load(&editor.dir);
        let start = Instant::now();
        editor.set_tab_language(Some("json".into()));
        editor.doc_mut().replace_range(0..0, "{").unwrap();
        assert!(editor.poll_json_lint(start, true).is_none()); // default off
        assert!(editor.json_tools.lint.completed.is_none());
        editor.json_tools.auto_lint = true;
        assert_eq!(editor.poll_json_lint(start, true), Some(LINT_DELAY));
        assert!(
            editor
                .poll_json_lint(start + Duration::from_millis(400), true)
                .is_some()
        );
        editor
            .doc_mut()
            .replace_range(0..1, "{\n\"a\": ]}")
            .unwrap();
        let revision = editor.doc().revision();
        let cursor = editor.doc().cursor();
        let message = editor.message.clone();
        assert_eq!(
            editor.poll_json_lint(start + Duration::from_millis(500), true),
            Some(LINT_DELAY)
        );
        assert!(
            editor
                .poll_json_lint(start + Duration::from_millis(900), true)
                .is_some()
        );
        assert!(
            editor
                .poll_json_lint(start + Duration::from_millis(1400), true)
                .is_none()
        );
        assert!(editor.json_lint_suffix().unwrap().contains("Error 2:"));
        let hist = editor.json_tools.history.len();
        let pos = editor.json_tools.history.last().unwrap().location.unwrap();
        assert_eq!(pos.2, editor.doc().text().find(']').unwrap());
        assert_eq!(editor.doc().revision(), revision);
        assert_eq!(editor.doc().cursor(), cursor);
        assert_eq!(editor.message, message);
        assert_eq!(editor.modal, Modal::None);
        assert!(
            editor
                .poll_json_lint(start + Duration::from_secs(3), true)
                .is_none()
        );
        assert_eq!(editor.json_tools.history.len(), hist);
        let len = editor.doc().text().len();
        editor.doc_mut().replace_range(0..len, "{}").unwrap();
        assert!(editor.json_lint_suffix().is_none());
        editor.poll_json_lint(start + Duration::from_secs(4), true);
        editor.poll_json_lint(start + Duration::from_secs(5), true);
        assert_eq!(editor.json_lint_suffix().as_deref(), Some(" · ✓"));
        let first = editor.tab().id;
        editor.new_tab();
        editor.set_tab_language(Some("json".into()));
        assert_ne!(editor.tab().id, first);
        assert!(editor.json_lint_suffix().is_none());
        assert!(
            editor
                .poll_json_lint(start + Duration::from_secs(6), true)
                .is_some()
        );
        editor.json_tools.auto_lint = false;
        assert!(!editor.json_lint_needs_gate());
        assert!(editor.json_lint_suffix().is_none());
        editor.json_tools.auto_lint = true;
        editor.set_tab_language(Some("text".into()));
        assert!(
            editor
                .poll_json_lint(start + Duration::from_secs(6), true)
                .is_none()
        );
        assert!(editor.json_lint_suffix().is_none());
        // No stale result after language switch or disabling plugin.
        editor.set_tab_language(Some("json".into()));
        assert!(
            editor
                .poll_json_lint(start + Duration::from_secs(7), false)
                .is_none()
        );
        assert!(editor.json_lint_suffix().is_none());
    }
    #[test]
    fn auto_lint_jsonc_mode_and_size_bound() {
        let dir = tempfile::tempdir().unwrap();
        let mut editor = Editor::open(dir.path().join("config"), true, vec![]);
        editor.json_tools.load(&editor.dir);
        editor.json_tools.auto_lint = true;
        editor.json_tools.jsonc_read = true;
        editor.set_tab_language(Some("jsonc".into()));
        let start = Instant::now();
        editor
            .doc_mut()
            .replace_range(0..0, "{/*β*/ \"a\":1,}")
            .unwrap();
        editor.poll_json_lint(start, true);
        editor.poll_json_lint(start + LINT_DELAY, true);
        assert_eq!(editor.json_lint_suffix().as_deref(), Some(" · ✓"));
        editor.json_tools.jsonc_read = false;
        assert!(editor.json_lint_suffix().is_none());
        editor.poll_json_lint(start + Duration::from_secs(1), true);
        editor.poll_json_lint(start + Duration::from_secs(2), true);
        assert!(matches!(
            editor.json_tools.lint.completed,
            Some((_, LintResult::Invalid { .. }))
        ));
        let len = editor.doc().text().len();
        editor
            .doc_mut()
            .replace_range(0..len, &" ".repeat(LINT_BYTES + 1))
            .unwrap();
        assert!(
            editor
                .poll_json_lint(start + Duration::from_secs(3), true)
                .is_none()
        );
        assert!(editor.json_lint_suffix().is_none());
    }
    #[test]
    fn persisted_settings_reject_oversized() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(
            dir.path().join("json-tools.json"),
            vec![b' '; j::MAX_INPUT + 1],
        )
        .unwrap();
        let mut restored = JsonToolsState::default();
        restored.load(dir.path());
        assert!(!restored.validate_on_open && restored.associations.is_empty());
    }
}
