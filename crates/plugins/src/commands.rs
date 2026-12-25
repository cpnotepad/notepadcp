use super::{error, PluginError};
use serde::Deserialize;
use std::{collections::BTreeSet, fmt::Write};

pub const MAX_COMMAND_INPUT: usize = 256 * 1024;
pub const MAX_COMMAND_OUTPUT: usize = 1024 * 1024;
pub(super) const MAX_TOOLBAR_BUTTONS_PER_PLUGIN: usize = 4;
const MAX_AFFIX: usize = 16 * 1024;
const MAX_LINES: usize = 32_768;
const MAX_JSON_DEPTH: usize = 128;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct CommandInfo<'a> {
    pub plugin_id: &'a str,
    pub plugin_name: &'a str,
    pub output: CommandOutput,
    pub input: CommandInput,
    /// A built-in, pure JSON operation, not arbitrary Wasm or a plugin-ID allowlist.
    pub json_transform: bool,
    pub context_menu: ContextMenu,
    pub default_shortcut: Option<&'a str>,
    pub host_tool: bool,
    pub builtin_transform: bool,
    pub id: &'a str,
    pub name: &'a str,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CommandOutput {
    #[default]
    ReplaceSelection,
    NewDocument,
    Status,
    SaveTextFile,
    CopyText,
    SelectMatches,
    PreviewReplace,
    PreviewEdit,
}

impl CommandOutput {
    pub fn nonmutating(self) -> bool {
        !matches!(
            self,
            Self::ReplaceSelection | Self::PreviewReplace | Self::PreviewEdit
        )
    }
}
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CommandInput {
    #[default]
    Selection,
    CurrentLine,
    SelectionOrDocument,
    DocumentMetadata,
    PluginSettings,
    PickedText,
    PanelState,
}
impl CommandInput {
    pub fn is_document_context(self) -> bool {
        matches!(
            self,
            Self::CurrentLine | Self::SelectionOrDocument | Self::DocumentMetadata
        )
    }
}

/// Optional contribution in the editor surface's menu. It never changes input
/// scope, gives the plugin new privileges, or claims a host command.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ContextMenu {
    #[default]
    None,
    Editor,
    Selection,
}
impl ContextMenu {
    pub fn visible(self, selected: bool) -> bool {
        self == Self::Editor || (self == Self::Selection && selected)
    }
}

/// One declared plugin action represented by two inert 16x16 masks.
/// Rows run top-to-bottom, and bit 15 is the leftmost pixel.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PluginToolbarButton {
    pub command_id: String,
    pub label: String,
    pub light: [u16; 16],
    pub dark: [u16; 16],
}
#[derive(Debug, Clone, Copy)]
struct ToolbarMask([u16; 16]);
impl<'de> Deserialize<'de> for ToolbarMask {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        use serde::de::Error;
        let rows = <[String; 16]>::deserialize(d)?;
        let mut mask = [0u16; 16];
        for (row, bits) in rows.iter().zip(mask.iter_mut()) {
            if row.is_empty() || row.len() > 4 || !row.bytes().all(|b| b.is_ascii_hexdigit()) {
                return Err(D::Error::custom(
                    "toolbar rows must be 1–4 hexadecimal digits",
                ));
            }
            *bits = u16::from_str_radix(row, 16).map_err(D::Error::custom)?;
        }
        if mask.iter().all(|&row| row == 0) {
            return Err(D::Error::custom("toolbar bitmap may not be blank"));
        }
        Ok(Self(mask))
    }
}
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct ToolbarSpec {
    #[serde(default, deserialize_with = "present")]
    label: Option<String>,
    #[serde(default, deserialize_with = "present")]
    light: Option<ToolbarMask>,
    #[serde(default, deserialize_with = "present")]
    dark: Option<ToolbarMask>,
}
// Reject explicit null, unknown fields and duplicate fields, as with other capabilities.
fn present<'de, T: Deserialize<'de>, D: serde::Deserializer<'de>>(
    d: D,
) -> Result<Option<T>, D::Error> {
    T::deserialize(d).map(Some)
}
pub(super) fn toolbar_label_valid(label: &str) -> bool {
    !label.trim().is_empty()
        && label.len() <= 100
        && label.chars().count() <= 64
        && !label.chars().any(|c| {
            c.is_control()
                || matches!(c,
                    '\u{00ad}'|'\u{034f}'|'\u{061c}'|'\u{180e}'|
                    '\u{200b}'..='\u{200f}'|'\u{2028}'..='\u{202e}'|
                    '\u{2060}'..='\u{206f}'|'\u{feff}'|'\u{fff9}'..='\u{fffb}'|
                    '\u{e0000}'..='\u{e007f}'
                )
        })
}
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct TextCommand {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub context_menu: ContextMenu,
    #[serde(default)]
    pub default_shortcut: Option<String>,
    #[serde(default)]
    pub output: CommandOutput,
    #[serde(default)]
    pub input: CommandInput,
    #[serde(default, deserialize_with = "present")]
    toolbar: Option<ToolbarSpec>,
    action: Action,
}

#[derive(Debug, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
enum Action {
    Wrap {
        before: String,
        after: String,
    },
    InsertSnippet {
        text: String,
    },
    Uppercase,
    Lowercase,
    TitleCase,
    NumberLines {
        #[serde(default = "one")]
        start: u32,
    },
    SortLines {
        #[serde(default)]
        descending: bool,
    },
    DedupeLines,
    JsonPretty,
    JsonCompact,
    JsonSortKeys,
    FindMatches {
        pattern: String,
        mode: super::document_search::SearchMode,
        scope: super::document_search::SearchScope,
        select: super::document_search::SearchSelection,
        #[serde(default = "true_value")]
        case_sensitive: bool,
    },
    EditRanges {
        scope: super::document_search::SearchScope,
        #[serde(deserialize_with = "super::document_edit::bounded_edits")]
        edits: Vec<super::document_edit::LiteralEdit>,
    },
    WasmEditRanges {
        scope: super::document_search::SearchScope,
        export: String,
    },
    ReplaceMatches {
        pattern: String,
        replacement: String,
        mode: super::document_search::SearchMode,
        scope: super::document_search::SearchScope,
        #[serde(default = "true_value")]
        case_sensitive: bool,
    },
    ReportEventSummary,
    ReportEventHistory,
    HostTool,
    BuiltinTransform,
    Wasm {
        export: String,
    },
}
const fn true_value() -> bool {
    true
}
const fn one() -> u32 {
    1
}

impl TextCommand {
    pub(super) fn edit_spec(&self) -> Option<super::document_edit::EditSpec<'_>> {
        match &self.action {
            Action::EditRanges { scope, edits } => Some(super::document_edit::EditSpec {
                scope: *scope,
                source: super::document_edit::EditSource::Fixed(edits),
            }),
            Action::WasmEditRanges { scope, export } => Some(super::document_edit::EditSpec {
                scope: *scope,
                source: super::document_edit::EditSource::Wasm(export),
            }),
            _ => None,
        }
    }
    pub(super) fn replace_spec(&self) -> Option<super::document_replace::ReplaceSpec<'_>> {
        match &self.action {
            Action::ReplaceMatches {
                pattern,
                replacement,
                mode,
                scope,
                case_sensitive,
            } => Some(super::document_replace::ReplaceSpec {
                search: super::document_search::SearchSpec {
                    pattern,
                    mode: *mode,
                    scope: *scope,
                    select: super::document_search::SearchSelection::All,
                    case_sensitive: *case_sensitive,
                },
                replacement,
            }),
            _ => None,
        }
    }
    pub(super) fn search_spec(&self) -> Option<super::document_search::SearchSpec<'_>> {
        match &self.action {
            Action::FindMatches {
                pattern,
                mode,
                scope,
                select,
                case_sensitive,
            } => Some(super::document_search::SearchSpec {
                pattern,
                mode: *mode,
                scope: *scope,
                select: *select,
                case_sensitive: *case_sensitive,
            }),
            _ => None,
        }
    }
    pub(super) fn has_toolbar(&self) -> bool {
        self.toolbar.is_some()
    }
    pub(super) fn toolbar_button(&self) -> Option<PluginToolbarButton> {
        let spec = self.toolbar.as_ref()?;
        let light = spec.light.or(spec.dark)?.0;
        let dark = spec.dark.or(spec.light)?.0;
        Some(PluginToolbarButton {
            command_id: self.id.clone(),
            label: spec.label.as_ref().unwrap_or(&self.name).clone(),
            light,
            dark,
        })
    }
    pub(super) fn event_report(&self) -> bool {
        matches!(
            self.action,
            Action::ReportEventSummary | Action::ReportEventHistory
        )
    }
    pub(super) fn event_history(&self) -> bool {
        matches!(self.action, Action::ReportEventHistory)
    }
    pub(super) fn host_tool(&self) -> bool {
        matches!(self.action, Action::HostTool)
    }
    pub(super) fn builtin_transform(&self) -> bool {
        matches!(self.action, Action::BuiltinTransform)
    }
    pub(super) fn json_transform(&self) -> bool {
        matches!(
            self.action,
            Action::JsonPretty | Action::JsonCompact | Action::JsonSortKeys
        )
    }
    pub(super) fn wasm_export(&self) -> Option<&str> {
        match &self.action {
            Action::Wasm { export } | Action::WasmEditRanges { export, .. } => Some(export),
            _ => None,
        }
    }
    pub(super) fn validate(&self) -> Result<(), PluginError> {
        if let Some(edit) = self.edit_spec() {
            if self.output != CommandOutput::PreviewEdit || self.input != CommandInput::Selection {
                return Err(error("edit_ranges and wasm_edit_ranges require preview_edit output and default selection input"));
            }
            edit.validate()?;
        } else if self.output == CommandOutput::PreviewEdit {
            return Err(error(
                "preview_edit is reserved for edit_ranges or wasm_edit_ranges",
            ));
        }
        if let Some(replace) = self.replace_spec() {
            if self.output != CommandOutput::PreviewReplace || self.input != CommandInput::Selection
            {
                return Err(error(
                    "replace_matches requires preview_replace output and default selection input",
                ));
            }
            replace.validate()?;
        } else if self.output == CommandOutput::PreviewReplace {
            return Err(error(
                "preview_replace output is reserved for replace_matches",
            ));
        }
        if let Some(search) = self.search_spec() {
            if self.output != CommandOutput::SelectMatches || self.input != CommandInput::Selection
            {
                return Err(error(
                    "find_matches requires select_matches output and default selection input",
                ));
            }
            search.validate()?;
        } else if self.output == CommandOutput::SelectMatches {
            return Err(error("select_matches output is reserved for find_matches"));
        }
        if self.input == CommandInput::PanelState
            && (self.has_toolbar()
                || self.default_shortcut.is_some()
                || self.context_menu != ContextMenu::None)
        {
            return Err(error(
                "panel_state commands are invoked only by their own panel button",
            ));
        }
        if self.input != CommandInput::Selection
            && !matches!(
                self.output,
                CommandOutput::Status | CommandOutput::NewDocument
            )
        {
            return Err(error(
                "document context, picked text, plugin settings and panel state require status or new_document output",
            ));
        }
        if (self.input != CommandInput::Selection
            || matches!(
                self.output,
                CommandOutput::Status | CommandOutput::SaveTextFile | CommandOutput::CopyText
            ))
            && (self.host_tool() || self.builtin_transform() || self.event_report())
        {
            return Err(error(
                "context, status, clipboard and text file output require pure command actions",
            ));
        }
        if let Some(spec) = &self.toolbar {
            if spec.light.is_none() && spec.dark.is_none() {
                return Err(error("toolbar declaration requires a light or dark bitmap"));
            }
            if !toolbar_label_valid(spec.label.as_deref().unwrap_or(&self.name)) {
                return Err(error(
                    "invalid toolbar label (blank, too long or invisible control characters)",
                ));
            }
        }
        if self.default_shortcut.as_ref().is_some_and(|key| {
            key.is_empty()
                || key.len() > 52
                || !key.is_ascii()
                || key.bytes().any(|b| b.is_ascii_control())
        }) {
            return Err(error("invalid default shortcut declaration"));
        }
        match &self.action {
            Action::Wrap { before, after } if before.len() + after.len() > MAX_AFFIX => {
                Err(error("command prefix and suffix exceed 16 KiB together"))
            }
            Action::InsertSnippet { text } if text.len() > MAX_AFFIX => {
                Err(error("command snippet exceeds 16 KiB"))
            }
            Action::NumberLines { start } if *start > 999_999 => {
                Err(error("first line number must be between 0 and 999999"))
            }
            _ => Ok(()),
        }
    }

    pub(super) fn run(&self, input: &str) -> Result<String, PluginError> {
        if input.len() > MAX_COMMAND_INPUT {
            return Err(error("command selection exceeds 256 KiB"));
        }
        let result = match &self.action {
            Action::Wrap { before, after } => format!("{before}{input}{after}"),
            Action::InsertSnippet { text } => text.clone(),
            Action::Uppercase => input.to_uppercase(),
            Action::Lowercase => input.to_lowercase(),
            Action::TitleCase => title_case(input),
            Action::NumberLines { start } => line_action(input, LineAction::Number(*start))?,
            Action::SortLines { descending } => line_action(input, LineAction::Sort(*descending))?,
            Action::DedupeLines => line_action(input, LineAction::Dedupe)?,
            Action::JsonPretty => json(input, true)?,
            Action::JsonCompact => json(input, false)?,
            Action::JsonSortKeys => sort_json(input)?,
            Action::EditRanges { .. } | Action::WasmEditRanges { .. } => {
                return Err(error(
                    "document edit requires reviewed host preview and explicit apply",
                ))
            }
            Action::ReplaceMatches { .. } => {
                return Err(error(
                    "replacement requires host preview and explicit apply",
                ))
            }
            Action::FindMatches { .. } => {
                return Err(error("search requires host selection dispatch"))
            }
            Action::ReportEventSummary | Action::ReportEventHistory => {
                return Err(error("Event report needs granted host metadata"))
            }
            Action::HostTool => return Err(error("This command requires the editor UI")),
            Action::BuiltinTransform => {
                crate::mime_converter::transform(&self.id, input).map_err(error)?
            }
            Action::Wasm { .. } => return Err(error("missing Wasm runtime")),
        };
        if result.len() > MAX_COMMAND_OUTPUT {
            return Err(error("command result exceeds 1 MiB"));
        }
        Ok(result)
    }
}

fn title_case(s: &str) -> String {
    let mut initial = true;
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        if c.is_alphanumeric() {
            if initial {
                out.extend(c.to_uppercase());
            } else {
                out.extend(c.to_lowercase());
            }
            initial = false;
        } else {
            out.push(c);
            // A combining mark should not start a new word after a composed base.
            if c.is_whitespace() || (c.is_ascii_punctuation() && !matches!(c, '\'' | '_')) {
                initial = true;
            }
        }
    }
    out
}

enum LineAction {
    Number(u32),
    Sort(bool),
    Dedupe,
}
fn line_action(s: &str, action: LineAction) -> Result<String, PluginError> {
    let mut rows = Vec::new();
    let mut endings = Vec::new();
    let mut pending = s;
    while !pending.is_empty() {
        if rows.len() >= MAX_LINES {
            return Err(error("command selection exceeds 32768 lines"));
        }
        if let Some(i) = pending.find(['\r', '\n']) {
            let width = if pending[i..].starts_with("\r\n") {
                2
            } else {
                1
            };
            rows.push(&pending[..i]);
            endings.push(&pending[i..i + width]);
            pending = &pending[i + width..];
        } else {
            rows.push(pending);
            endings.push("");
            break;
        }
    }
    let mut out = String::with_capacity(s.len());
    match action {
        LineAction::Number(start) => {
            for (i, (row, end)) in rows.into_iter().zip(endings).enumerate() {
                write!(&mut out, "{}. {row}{end}", start as usize + i)
                    .expect("writing to String cannot fail");
                check_growth(&out)?;
            }
        }
        LineAction::Sort(desc) => {
            if desc {
                rows.sort_by(|a, b| b.cmp(a));
            } else {
                rows.sort();
            }
            for (row, end) in rows.into_iter().zip(endings) {
                append_line(&mut out, row, end);
            }
        }
        LineAction::Dedupe => {
            let mut seen = BTreeSet::new();
            let last_ending = endings.last().copied().unwrap_or("");
            let mut unique = rows
                .into_iter()
                .zip(endings)
                .filter(|(r, _)| seen.insert(*r))
                .peekable();
            while let Some((r, end)) = unique.next() {
                append_line(
                    &mut out,
                    r,
                    if unique.peek().is_none() {
                        last_ending
                    } else {
                        end
                    },
                );
            }
        }
    }
    Ok(out)
}
fn append_line(out: &mut String, row: &str, end: &str) {
    if row.is_empty() && out.ends_with('\r') && end == "\n" {
        out.push('\r');
    }
    out.push_str(row);
    out.push_str(end);
}
fn check_growth(s: &str) -> Result<(), PluginError> {
    if s.len() > MAX_COMMAND_OUTPUT {
        Err(error("command result exceeds 1 MiB"))
    } else {
        Ok(())
    }
}

/// Validate with serde, then reflow only whitespace outside quoted strings. This preserves
/// numeric spellings, escaped codepoints, object key order, and duplicate keys.
fn json(s: &str, pretty: bool) -> Result<String, PluginError> {
    let _: serde::de::IgnoredAny =
        serde_json::from_str(s).map_err(|e| error(format!("invalid JSON: {e}")))?;
    let mut out = String::with_capacity(s.len());
    let mut depth = 0usize;
    let mut previous = None;
    let mut quoted = false;
    let mut escaped = false;
    let newline = |out: &mut String, depth: usize| -> Result<(), PluginError> {
        if out.len() + 1 + depth * 2 > MAX_COMMAND_OUTPUT {
            return Err(error("formatted JSON exceeds 1 MiB"));
        }
        out.push('\n');
        out.extend(std::iter::repeat_n(' ', depth * 2));
        Ok(())
    };
    for c in s.chars() {
        if quoted {
            out.push(c);
            if escaped {
                escaped = false;
            } else if c == '\\' {
                escaped = true;
            } else if c == '"' {
                quoted = false;
                previous = Some('"');
            }
        } else if !matches!(c, ' ' | '\t' | '\n' | '\r') {
            if matches!(c, '}' | ']') {
                depth = depth.saturating_sub(1);
            }
            if pretty {
                match (previous, c) {
                    (Some('{'), '}') | (Some('['), ']') => {}
                    (Some('{' | '[' | ','), _) | (_, '}' | ']') => newline(&mut out, depth)?,
                    (Some(':'), _) => out.push(' '),
                    _ => {}
                }
            }
            out.push(c);
            if matches!(c, '{' | '[') {
                depth += 1;
                if depth > MAX_JSON_DEPTH {
                    return Err(error("JSON nesting exceeds 128 levels"));
                }
            }
            if c == '"' {
                quoted = true;
            }
            previous = Some(c);
        }
        check_growth(&out)?;
    }
    Ok(out)
}

/// Sort decoded object keys stably, retaining duplicates, source escapes and
/// numeric spelling. Validate/reflow using the existing bounded JSON formatter.
fn sort_json(s: &str) -> Result<String, PluginError> {
    let compact = json(s, false)?;
    fn quoted(s: &str, p: &mut usize) -> Result<String, PluginError> {
        let start = *p;
        if s.as_bytes().get(*p) != Some(&b'"') {
            return Err(error("expected string"));
        }
        *p += 1;
        while let Some(&b) = s.as_bytes().get(*p) {
            *p += 1;
            if b == b'\\' {
                *p += 1;
            } else if b == b'"' {
                return Ok(s[start..*p].to_owned());
            }
        }
        Err(error("unterminated JSON string"))
    }
    fn value(s: &str, p: &mut usize, depth: usize) -> Result<String, PluginError> {
        if depth > MAX_JSON_DEPTH {
            return Err(error("JSON nesting exceeds 128 levels"));
        }
        match s.as_bytes().get(*p) {
            Some(b'{') => {
                *p += 1;
                let mut members = Vec::new();
                if s.as_bytes().get(*p) != Some(&b'}') {
                    loop {
                        let key = quoted(s, p)?;
                        let decoded: String =
                            serde_json::from_str(&key).map_err(|_| error("invalid JSON key"))?;
                        *p += 1; // validated colon
                        let val = value(s, p, depth + 1)?;
                        members.push((decoded, key, val));
                        if s.as_bytes().get(*p) != Some(&b',') {
                            break;
                        }
                        *p += 1;
                    }
                }
                *p += 1;
                members.sort_by(|a, b| a.0.cmp(&b.0));
                let mut out = String::from("{");
                for (i, (_, key, val)) in members.into_iter().enumerate() {
                    if i > 0 {
                        out.push(',');
                    }
                    out.push_str(&key);
                    out.push(':');
                    out.push_str(&val);
                }
                out.push('}');
                check_growth(&out)?;
                Ok(out)
            }
            Some(b'[') => {
                *p += 1;
                let mut out = String::from("[");
                if s.as_bytes().get(*p) != Some(&b']') {
                    loop {
                        out.push_str(&value(s, p, depth + 1)?);
                        if s.as_bytes().get(*p) != Some(&b',') {
                            break;
                        }
                        out.push(',');
                        *p += 1;
                    }
                }
                *p += 1;
                out.push(']');
                check_growth(&out)?;
                Ok(out)
            }
            Some(b'"') => quoted(s, p),
            Some(_) => {
                let start = *p;
                while s
                    .as_bytes()
                    .get(*p)
                    .is_some_and(|b| !matches!(b, b',' | b']' | b'}'))
                {
                    *p += 1;
                }
                Ok(s[start..*p].into())
            }
            None => Err(error("invalid JSON value")),
        }
    }
    let mut pos = 0;
    let sorted = value(&compact, &mut pos, 0)?;
    if pos != compact.len() {
        return Err(error("invalid JSON value"));
    }
    json(&sorted, true)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn mixed_eol_and_unicode_commands() {
        assert_eq!(
            line_action("乙\r\na\n\r", LineAction::Sort(false)).unwrap(),
            "\r\na\n乙\r"
        );
        assert_eq!(
            line_action("a\r\na\nb\ra\n", LineAction::Dedupe).unwrap(),
            "a\r\nb\n"
        );
        assert_eq!(
            line_action("a\r\nb\nc\r", LineAction::Number(8)).unwrap(),
            "8. a\r\n9. b\n10. c\r"
        );
        assert_eq!(title_case("élAN ZEBRA"), "Élan Zebra");
    }

    #[test]
    fn json_format_preserves_duplicate_keys_and_number_spellings() {
        let text = r#" { "z" : 1e-001, "z": [ null, -0, "x  y", " \u0041 " ] } "#;
        let compact = r#"{"z":1e-001,"z":[null,-0,"x  y"," \u0041 "]}"#;
        assert_eq!(json(text, false).unwrap(), compact);
        assert_eq!(json(&json(text, true).unwrap(), false).unwrap(), compact);
        assert!(json(r#"{"a":,}"#, true).is_err());
    }
}
