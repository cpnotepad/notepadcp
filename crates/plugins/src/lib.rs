// SPDX-License-Identifier: MIT
//! Local plugins: paired themes, lexical rules, and explicitly invoked text commands.
mod clipboard_write;
mod commands;
pub use clipboard_write::ClipboardAuthorization;
mod document_edit;
pub use document_edit::{EditAuthorization, EditPlan, MAX_DOCUMENT_EDITS};
mod document_replace;
mod document_search;
pub use document_replace::{ReplaceAuthorization, ReplacePlan};
pub use document_search::{SearchScope, MAX_DOCUMENT_MATCHES};
mod events;
mod file_import;
pub use events::DocumentEvent;
pub use file_import::{read_picked_text, PickedTextAuthorization};
pub mod json_https;
pub mod json_import;
pub mod json_schema_tools;
pub mod json_suite;
mod markdown;
pub mod market;
pub mod mime_converter;
mod theme;
pub use theme::{Palette, Theme};
mod panels;
mod portable;
mod settings;
/// Read only a bounded regular local file. The host calls this only for a
/// native-picked image or its own fixed cache path; no guest receives data.
pub fn read_background_image(path: &Path) -> Result<Vec<u8>, PluginError> {
    const MAX: u64 = 16 * 1024 * 1024;
    let file = json_import::regular_file(path).map_err(error)?;
    if !notepadcp_platform::safe_opened_background_file(path, &file) {
        return Err(error("Could not verify the selected local image path"));
    }
    if file.metadata()?.len() > MAX {
        return Err(error("Expected a local image of at most 16 MiB"));
    }
    let mut bytes = Vec::new();
    file.take(MAX + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > MAX {
        return Err(error("Image exceeds 16 MiB"));
    }
    Ok(bytes)
}

use commands::TextCommand;
pub use commands::{
    CommandInfo, CommandInput, CommandOutput, ContextMenu, PluginToolbarButton, MAX_COMMAND_INPUT,
    MAX_COMMAND_OUTPUT,
};
pub use panels::{
    PanelControlOption, PanelControlSpec, PanelControlValue, PanelSession, PanelSpec, PluginPanel,
    MAX_PANEL_CONTROLS,
};
use serde::{Deserialize, Serialize};
pub use settings::{
    PluginSettingOption, PluginSettingSpec, PluginSettingValue, PluginSettingsStore,
    PluginSettingsView, MAX_SETTINGS,
};
use std::{
    collections::{BTreeMap, BTreeSet},
    fmt,
    fs::{self, OpenOptions},
    io::{Read, Write},
    ops::Range,
    path::{Path, PathBuf},
};

// Delayed foreground UI actions carry this generation in addition to their
// command ID and exact reviewed bytes. Recreating a manager or reapproving
// identical bytes cannot resurrect an old picker, preview, or dock action.
fn next_approval_epoch() -> u64 {
    use std::sync::atomic::{AtomicU64, Ordering};
    static NEXT: AtomicU64 = AtomicU64::new(1);
    NEXT.fetch_add(1, Ordering::Relaxed)
}

pub const MAX_MANIFEST_BYTES: usize = 256 * 1024;
pub const MAX_HIGHLIGHT_BYTES: usize = 2 * 1024 * 1024;
const MAX_PLUGINS: usize = 64;
const MAX_RANGES: usize = 100_000;
const CORE: &str = include_str!("../../../plugins/notepadcp-core-themes.json");
const THEMES: &str = include_str!("../../../plugins/notepadcp-themes.json");
const SYNTAX: &str = include_str!("../../../plugins/notepadcp-syntax.json");
const REVIEWED_JSON_TOOLS: &[u8] =
    include_bytes!("../../../official-plugins/packages/cpnotepad-json-tools.json");
const TEXT_TOOLS: &str = include_str!("../../../plugins/notepadcp-text-tools.json");
// All targets, including portable/PE, carry these manifests inside the executable.
const OFFICIAL: [&str; 7] = [
    CORE,
    THEMES,
    SYNTAX,
    TEXT_TOOLS,
    include_str!("../bundled/cpnotepad-mime-tools.json"),
    include_str!("../bundled/cpnotepad-converter.json"),
    include_str!("../bundled/cpnotepad-export-tools.json"),
];

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TokenKind {
    Keyword,
    Comment,
    String,
    Number,
    Markup,
    Operator,
    MarkdownHeading,
    MarkdownLink,
    MarkdownDestination,
    MarkdownStrong,
    MarkdownEmphasis,
    MarkdownStrongEmphasis,
    MarkdownStrike,
    MarkdownMarker,
    MarkdownFence,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Highlight {
    pub range: Range<usize>,
    pub kind: TokenKind,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PluginError(pub String);
impl fmt::Display for PluginError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}
impl std::error::Error for PluginError {}
fn error(s: impl Into<String>) -> PluginError {
    PluginError(s.into())
}
impl From<std::io::Error> for PluginError {
    fn from(e: std::io::Error) -> Self {
        error(e.to_string())
    }
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Language {
    id: String,
    extensions: Vec<String>,
    #[serde(default)]
    keywords: BTreeSet<String>,
    #[serde(default)]
    case_insensitive: bool,
    #[serde(default)]
    line_comments: Vec<String>,
    #[serde(default)]
    block_comments: Vec<[String; 2]>,
    #[serde(default)]
    quotes: Vec<String>,
    #[serde(default)]
    markup: bool,
    #[serde(default)]
    markdown: bool,
    #[serde(skip)]
    operators: Vec<String>,
    #[serde(skip)]
    delimiters: Vec<[String; 2]>,
    #[serde(skip)]
    disable_numbers: bool,
}

/// A local, data-only syntax definition. The host persists these separately
/// from plugins; a user language cannot carry executable contributions.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct UserLanguage {
    pub id: String,
    pub name: String,
    pub extensions: Vec<String>,
    #[serde(default)]
    pub keywords: BTreeSet<String>,
    #[serde(default)]
    pub case_insensitive: bool,
    #[serde(default)]
    pub line_comments: Vec<String>,
    #[serde(default)]
    pub block_comments: Vec<[String; 2]>,
    #[serde(default)]
    pub quotes: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub operators: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub delimiters: Vec<[String; 2]>,
    #[serde(default, skip_serializing_if = "is_false")]
    pub disable_numbers: bool,
}

fn is_false(value: &bool) -> bool {
    !*value
}

pub const USER_LANGUAGE_PREFIX: &str = "user-language-";

struct UserLanguageEntry {
    name: String,
    rules: Language,
}

/// A checked set of inert rules; applying it cannot read or execute anything.
pub struct PreparedUserLanguages(Vec<UserLanguageEntry>);

#[derive(Debug, Deserialize)]
enum ManifestFormat {
    #[serde(rename = "notepadcp-plugin")]
    NotepadCpPlugin,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Manifest {
    #[serde(default = "legacy_sdk")]
    sdk: u16,
    #[serde(default)]
    editor_background: bool,
    #[serde(rename = "format")]
    _format: ManifestFormat,
    id: String,
    name: String,
    version: String,
    permissions: Vec<String>,
    #[serde(default)]
    events: Vec<DocumentEvent>,
    #[serde(default)]
    themes: Vec<Theme>,
    #[serde(default)]
    languages: Vec<Language>,
    #[serde(default)]
    commands: Vec<TextCommand>,
    #[serde(default)]
    panels: Vec<PanelSpec>,
    #[serde(default)]
    settings: Vec<PluginSettingSpec>,
    #[serde(default, deserialize_with = "string_when_present")]
    wasm_hex: Option<String>,
    #[serde(skip)]
    portable: Option<portable::Portable>,
}

fn legacy_sdk() -> u16 {
    1
}

fn string_when_present<'de, D>(value: D) -> Result<Option<String>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    String::deserialize(value).map(Some)
}

fn id(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 64
        && s.starts_with(|c: char| c.is_ascii_lowercase())
        && s.bytes().all(|c| {
            c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, b'-' | b'_' | b'.')
        })
}
fn label(s: &str) -> bool {
    !s.trim().is_empty() && s.len() <= 100 && !s.chars().any(char::is_control)
}
fn marker(s: &str) -> bool {
    !s.is_empty() && s.len() <= 16 && !s.chars().any(char::is_whitespace)
}

fn validate_languages(definitions: &mut [Language]) -> Result<(), PluginError> {
    let mut languages = BTreeSet::new();
    let mut extensions = BTreeSet::new();
    for l in definitions {
        if !id(&l.id)
            || !languages.insert(l.id.clone())
            || l.extensions.is_empty()
            || l.extensions.len() > 64
            || l.extensions
                .iter()
                .any(|e| !id(e) || e.contains('.') || !extensions.insert(e.clone()))
            || l.keywords.len() > 4096
            || l.keywords
                .iter()
                .any(|k| k.is_empty() || k.len() > 64 || !k.chars().all(word))
            || l.line_comments.len() > 8
            || !l.line_comments.iter().all(|s| marker(s))
            || l.block_comments.len() > 8
            || !l.block_comments.iter().flatten().all(|s| marker(s))
            || l.quotes.len() > 8
            || !l.quotes.iter().all(|s| marker(s))
            || l.operators.len() > 64
            || !l
                .operators
                .iter()
                .all(|s| marker(s) && s.chars().all(|c| !word(c) && !c.is_control()))
            || l.delimiters.len() > 8
            || !l.delimiters.iter().flatten().all(|s| marker(s))
        {
            return Err(error("invalid language, extension, keyword or delimiter"));
        }
        if l.case_insensitive {
            l.keywords = l.keywords.iter().map(|k| k.to_ascii_lowercase()).collect();
        }
        l.line_comments.sort_by_key(|s| std::cmp::Reverse(s.len()));
        l.block_comments
            .sort_by_key(|s| std::cmp::Reverse(s[0].len()));
        l.quotes.sort_by_key(|s| std::cmp::Reverse(s.len()));
        l.operators.sort_by_key(|s| std::cmp::Reverse(s.len()));
        l.delimiters.sort_by_key(|s| std::cmp::Reverse(s[0].len()));
    }
    Ok(())
}

impl Manifest {
    fn parse(bytes: &[u8]) -> Result<Self, PluginError> {
        if bytes.len() > MAX_MANIFEST_BYTES {
            return Err(error("manifest exceeds 256 KiB"));
        }
        let mut m: Self = serde_json::from_slice(bytes).map_err(|e| {
            let detail = e.to_string();
            if detail.starts_with("unknown field `api_version`")
                || detail.starts_with("missing field `format`")
            {
                error("unsupported plugin manifest format; rebuild with the current NotepadCP plugin template")
            } else {
                error(format!("invalid NotepadCP plugin manifest: {e}"))
            }
        })?;
        if !id(&m.id) || !label(&m.name) || !label(&m.version) {
            return Err(error("expected valid plugin id, name and version"));
        }
        if !market::supports_sdk(m.sdk) {
            return Err(error("unsupported plugin SDK version"));
        }
        if m.editor_background && (m.sdk < 2 || m.permissions.as_slice() != ["editor_background"]) {
            return Err(error(
                "background images require SDK 2 and the standalone editor_background permission",
            ));
        }
        let required: BTreeSet<String> = [
            m.editor_background.then_some("editor_background"),
            (!m.themes.is_empty()).then_some("themes"),
            (!m.languages.is_empty()).then_some("syntax"),
            (!m.commands.is_empty()).then_some("commands"),
            (!m.events.is_empty()).then_some("events"),
            m.commands
                .iter()
                .any(|c| c.input.is_document_context())
                .then_some("document_context"),
            (m.commands.iter().any(|c| c.search_spec().is_some())).then_some("document_search"),
            (m.commands.iter().any(|c| c.replace_spec().is_some())).then_some("document_replace"),
            (m.commands.iter().any(|c| c.edit_spec().is_some())).then_some("document_edit"),
            (!m.panels.is_empty()).then_some("panels"),
            m.commands
                .iter()
                .any(|c| c.input == CommandInput::PanelState)
                .then_some("panel_state"),
            (!m.settings.is_empty()).then_some("plugin_settings"),
            m.commands
                .iter()
                .any(|c| c.input == CommandInput::PickedText)
                .then_some("file_import"),
            m.commands
                .iter()
                .any(|c| c.output == CommandOutput::SaveTextFile)
                .then_some("file_export"),
            m.commands
                .iter()
                .any(|c| c.output == CommandOutput::CopyText)
                .then_some("clipboard_write"),
        ]
        .into_iter()
        .flatten()
        .map(str::to_owned)
        .collect();
        let declared: BTreeSet<_> = m.permissions.iter().cloned().collect();
        if required.is_empty() || required != declared || declared.len() != m.permissions.len() {
            return Err(error(
                "permissions must exactly match contributions, without duplicates: themes, syntax, commands, events, panels, panel_state, document_context, file_export, document_search, document_replace, plugin_settings, file_import, clipboard_write, document_edit",
            ));
        }
        if required.contains("panel_state")
            && required.iter().any(|p| {
                matches!(
                    p.as_str(),
                    "file_import" | "file_export" | "clipboard_write" | "document_edit"
                )
            })
        {
            return Err(error(
                "panel_state cannot be combined with file or clipboard I/O or document_edit",
            ));
        }
        if required.contains("file_export") && required.contains("document_context") {
            return Err(error(
                "file_export cannot be combined with document_context",
            ));
        }

        if required.contains("file_export") && required.contains("plugin_settings") {
            return Err(error("file_export cannot be combined with plugin_settings"));
        }
        if required.contains("file_import")
            && file_import::INCOMPATIBLE_IMPORT_PERMISSIONS
                .iter()
                .any(|p| required.contains(*p))
        {
            return Err(error("file_import cannot be combined with file_export, clipboard_write, panel_state, document context, settings, search, replacement or batch edit"));
        }
        // Clipboard output must never be combined with an input or capability
        // able to obtain other documents, files, settings or background events.
        // Only inert palettes/lexers alongside explicit selection commands remain.
        if required.contains("clipboard_write")
            && required.iter().any(|p| {
                !matches!(
                    p.as_str(),
                    "clipboard_write" | "commands" | "themes" | "syntax"
                )
            })
        {
            return Err(error("clipboard_write cannot be combined with file/context/settings/events/panel/search/replace permissions"));
        }
        if required.contains("clipboard_write")
            && m.commands
                .iter()
                .any(|c| c.output != CommandOutput::CopyText || c.input != CommandInput::Selection)
        {
            return Err(error(
                "clipboard_write packages require selection-only copy_text commands",
            ));
        }
        if required.contains("document_edit")
            && (required.iter().any(|p| {
                !matches!(
                    p.as_str(),
                    "document_edit" | "commands" | "themes" | "syntax"
                )
            }) || m.commands.iter().any(|c| {
                c.output != CommandOutput::PreviewEdit
                    || c.input != CommandInput::Selection
                    || !c.id.starts_with(&format!("{}.", m.id))
                    || c.id.len() == m.id.len() + 1
                    || !commands::toolbar_label_valid(&c.name)
                    || !commands::toolbar_label_valid(&m.name)
            }))
        {
            return Err(error("document_edit packages require reviewed, namespaced preview-only commands and no other active capabilities"));
        }
        settings::validate(&m.settings)?;
        if m.settings.is_empty()
            && m.commands
                .iter()
                .any(|c| c.input == CommandInput::PluginSettings)
        {
            return Err(error("settings command requires declared plugin settings"));
        }
        // The optional first-party JSON package may only gain capabilities
        // through its own exact reviewed bytes, not a local lookalike with
        // the same ID. Bundled plugin IDs are already protected by check_add.
        if !m.settings.is_empty() && m.id == "cpnotepad-json-tools" && bytes != REVIEWED_JSON_TOOLS
        {
            return Err(error(
                "the reviewed JSON Tools package owns its settings namespace",
            ));
        }
        if m.themes.len() > 32 || m.languages.len() > 64 || m.commands.len() > 32 {
            return Err(error("too many contributions"));
        }
        let mut themes = BTreeSet::new();
        for t in &m.themes {
            if !id(&t.id) || !label(&t.name) || !themes.insert(&t.id) || !t.colors_valid() {
                return Err(error(
                    "invalid or duplicate theme, reversed appearance, or color outside 0x000000..0xFFFFFF",
                ));
            }
        }
        validate_languages(&mut m.languages)?;
        if m.commands.iter().filter(|cmd| cmd.has_toolbar()).count()
            > commands::MAX_TOOLBAR_BUTTONS_PER_PLUGIN
        {
            return Err(error("too many plugin toolbar buttons (maximum 4)"));
        }
        if m.commands
            .iter()
            .filter(|cmd| cmd.context_menu != ContextMenu::None)
            .count()
            > 4
        {
            return Err(error("too many plugin context menu items (maximum 4)"));
        }
        let namespace = format!("{}.", m.id);
        events::validate(&m.events)?;
        let mut command_ids = BTreeSet::new();
        for command in &m.commands {
            if !id(&command.id) || !label(&command.name) || !command_ids.insert(&command.id) {
                return Err(error("invalid or duplicate command ID or display name"));
            }
            if (command.has_toolbar() || command.context_menu != ContextMenu::None)
                && (!command.id.starts_with(&namespace) || command.id.len() == namespace.len())
            {
                return Err(error(
                    "toolbar and context commands require an ID inside the plugin's own namespace",
                ));
            }
            // A lookalike optional package cannot register its toolbar namespace.
            if command.has_toolbar()
                && m.id == "cpnotepad-json-tools"
                && bytes != REVIEWED_JSON_TOOLS
            {
                return Err(error(
                    "the reviewed JSON Tools package owns its toolbar namespace",
                ));
            }
            if command.context_menu != ContextMenu::None
                && (m.id == "cpnotepad-json-tools" && bytes != REVIEWED_JSON_TOOLS
                    || !commands::toolbar_label_valid(&command.name)
                    || !commands::toolbar_label_valid(&m.name))
            {
                return Err(error("invalid or impersonated plugin context command"));
            }
            if command.host_tool() || command.builtin_transform() {
                // IDs/owner claims cannot grant filesystem, clipboard, picker or transport access.
                // Recognize the exact bundled bytes or the reviewed, pinned first-party JSON package.
                let official =
                    OFFICIAL.iter().any(|s| s.as_bytes() == bytes) || bytes == REVIEWED_JSON_TOOLS;
                if !official || !command.id.starts_with(&format!("{}.", m.id)) {
                    return Err(error(
                        "native tool operations require the exact reviewed first-party package",
                    ));
                }
            }
            if command.event_report()
                && (m.events.is_empty() || command.output != CommandOutput::NewDocument)
            {
                return Err(error(
                    "event reports need declared events and new_document output",
                ));
            }
            command.validate()?;
        }
        panels::validate(&m.id, &m.name, &m.panels, &m.commands)?;
        let exports = || m.commands.iter().filter_map(TextCommand::wasm_export);
        match (m.wasm_hex.take(), exports().next().is_some()) {
            (Some(hex), true) => m.portable = Some(portable::Portable::new(&hex, exports())?),
            (None, true) => return Err(error("Wasm commands require wasm_hex")),
            (Some(_), false) => return Err(error("wasm_hex requires at least one Wasm command")),
            (None, false) => {}
        }
        Ok(m)
    }

    fn requires_approval(&self) -> bool {
        self.editor_background
            || self.executes_wasm()
            || !self.panels.is_empty()
            || !self.settings.is_empty()
            || self.permissions.iter().any(|p| {
                matches!(
                    p.as_str(),
                    "document_context"
                        | "file_export"
                        | "document_search"
                        | "document_replace"
                        | "document_edit"
                        | "file_import"
                        | "clipboard_write"
                )
            })
    }
    fn executes_wasm(&self) -> bool {
        self.portable.is_some()
    }
}

struct Entry {
    manifest: Manifest,
    enabled: bool,
    approved: bool,
    fingerprint: String,
    sha256: String,
    file: Option<PathBuf>,
}
#[derive(Clone, Debug)]
pub struct PluginInfo {
    pub id: String,
    pub name: String,
    pub version: String,
    pub permissions: BTreeSet<String>,
    pub enabled: bool,
    pub builtin: bool,
    pub reviewed_first_party: bool,
    pub executes_wasm: bool,
    pub fingerprint: String,
    pub sha256: String,
    pub command_count: usize,
    pub exports_document: bool,
    pub needs_approval: bool,
}
/// Opaque snapshot of a validated manifest and the exact bytes shown for review.
pub struct PluginInstall {
    manifest: Manifest,
    bytes: Vec<u8>,
    info: PluginInfo,
    replacement: Option<ReplacementSnapshot>,
}
impl PluginInstall {
    pub fn info(&self) -> &PluginInfo {
        &self.info
    }
    pub fn updating(&self) -> bool {
        self.replacement.is_some()
    }
    pub fn previous_info(&self) -> Option<&PluginInfo> {
        self.replacement.as_ref().map(|r| &r.info)
    }
    pub fn replacement_kind(&self) -> Option<ReplacementKind> {
        self.replacement.as_ref().map(|r| r.kind)
    }
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ReplacementKind {
    Upgrade,
    Downgrade,
    SameVersion,
    Unknown,
}
#[derive(Debug, Eq, PartialEq)]
struct ManagedStamp {
    length: u64,
    modified: Option<std::time::SystemTime>,
    created: Option<std::time::SystemTime>,
    #[cfg(unix)]
    identity: (u64, u64),
}
fn managed_stamp(path: &Path) -> Result<ManagedStamp, PluginError> {
    let m = fs::symlink_metadata(path)?;
    if !m.is_file() {
        return Err(error("not a regular managed plugin file"));
    }
    #[cfg(unix)]
    use std::os::unix::fs::MetadataExt;
    Ok(ManagedStamp {
        length: m.len(),
        modified: m.modified().ok(),
        created: m.created().ok(),
        #[cfg(unix)]
        identity: (m.dev(), m.ino()),
    })
}
struct ReplacementSnapshot {
    info: PluginInfo,
    kind: ReplacementKind,
    path: PathBuf,
    stamp: ManagedStamp,
    epoch: u64,
}
impl PluginInfo {
    pub fn requires_approval(&self) -> bool {
        self.permissions.contains("editor_background")
            || self.executes_wasm
            || self.permissions.contains("document_context")
            || self.permissions.contains("panels")
            || self.permissions.contains("file_export")
            || self.permissions.contains("file_import")
            || self.permissions.contains("clipboard_write")
            || self.permissions.contains("plugin_settings")
            || self.permissions.contains("document_search")
            || self.permissions.contains("document_replace")
            || self.permissions.contains("document_edit")
    }
    fn from_manifest(
        manifest: &Manifest,
        fingerprint: String,
        sha256: String,
        enabled: bool,
        builtin: bool,
        approved: bool,
    ) -> Self {
        Self {
            id: manifest.id.clone(),
            name: manifest.name.clone(),
            version: manifest.version.clone(),
            permissions: manifest.permissions.iter().cloned().collect(),
            enabled,
            builtin,
            reviewed_first_party: builtin || {
                static DIGEST: std::sync::OnceLock<String> = std::sync::OnceLock::new();
                DIGEST.get_or_init(|| artifact_sha256(REVIEWED_JSON_TOOLS)) == &sha256
            },
            executes_wasm: manifest.executes_wasm(),
            fingerprint,
            sha256,
            command_count: manifest.commands.len(),
            exports_document: manifest
                .commands
                .iter()
                .any(|c| c.output == CommandOutput::NewDocument),
            needs_approval: manifest.requires_approval() && !approved,
        }
    }
}
fn fingerprint(bytes: &[u8]) -> String {
    blake3::hash(bytes).to_hex().to_string()
}
fn artifact_sha256(bytes: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    format!("{:x}", Sha256::digest(bytes))
}
pub struct LanguageInfo<'a> {
    pub id: &'a str,
    pub extensions: &'a [String],
}
pub struct PluginManager {
    event_grants: events::EventGrants,
    approval_epoch: u64,
    plugins: BTreeMap<String, Entry>,
    user_languages: Vec<UserLanguageEntry>,
}
impl Default for PluginManager {
    fn default() -> Self {
        Self::new()
    }
}

impl PluginManager {
    /// Foreground authorization identity; invalidated by any package losing
    /// authority, including replacement or removal. It is not persisted.
    pub fn approval_epoch(&self) -> u64 {
        self.approval_epoch
    }

    pub fn new() -> Self {
        let mut plugins = BTreeMap::new();
        for text in OFFICIAL {
            let manifest =
                Manifest::parse(text.as_bytes()).expect("official manifest must validate");
            plugins.insert(
                manifest.id.clone(),
                Entry {
                    manifest,
                    enabled: true,
                    approved: true,
                    fingerprint: fingerprint(text.as_bytes()),
                    sha256: artifact_sha256(text.as_bytes()),
                    file: None,
                },
            );
        }
        Self {
            plugins,
            event_grants: Default::default(),
            approval_epoch: next_approval_epoch(),
            user_languages: Vec::new(),
        }
    }
    /// Version of the locally loaded package, never an available catalog update.
    pub fn installed_version(&self, id: &str) -> Option<&str> {
        self.plugins
            .get(id)
            .map(|entry| entry.manifest.version.as_str())
    }
    pub fn plugins(&self) -> impl Iterator<Item = PluginInfo> + '_ {
        self.plugins.values().map(|e| {
            PluginInfo::from_manifest(
                &e.manifest,
                e.fingerprint.clone(),
                e.sha256.clone(),
                e.enabled,
                e.file.is_none(),
                e.approved,
            )
        })
    }
    /// Mark an existing review-required plugin approved only if its loaded bytes match the
    /// caller's trusted stored review record. This does not enable the plugin.
    pub fn approve_existing(&mut self, id: &str, fingerprint: &str) -> bool {
        let Some(e) = self.plugins.get_mut(id) else {
            return false;
        };
        if !e.manifest.requires_approval() || e.fingerprint != fingerprint {
            return false;
        }
        e.approved = true;
        true
    }
    /// Revoke the exact, external package reviewed by the user. Do not allow a
    /// stale details dialog to revoke a replacement, or disable a protected built-in.
    pub fn revoke_approval(&mut self, id: &str, fingerprint: &str) -> bool {
        let Some(entry) = self.plugins.get_mut(id) else {
            return false;
        };
        if entry.file.is_none()
            || !entry.approved
            || !entry.manifest.requires_approval()
            || entry.fingerprint != fingerprint
        {
            return false;
        }
        entry.enabled = false;
        entry.approved = false;
        self.approval_epoch = next_approval_epoch();
        self.revoke_events(id);
        true
    }
    /// No guest code, paths, image bytes or document context cross this capability.
    pub fn background_providers(&self) -> impl Iterator<Item = (&str, &str)> {
        self.plugins
            .values()
            .filter(|e| e.enabled && e.approved && e.manifest.editor_background)
            .map(|e| (e.manifest.id.as_str(), e.manifest.name.as_str()))
    }
    pub fn background_fingerprint(&self, id: &str) -> Option<&str> {
        let e = self.plugins.get(id)?;
        (e.enabled && e.approved && e.manifest.editor_background).then_some(&e.fingerprint)
    }
    pub fn themes(&self) -> impl Iterator<Item = &Theme> {
        self.plugins
            .values()
            .filter(|p| p.enabled)
            .flat_map(|e| e.manifest.themes.iter())
    }
    /// Enumerates enabled, explicitly declared pure text transformations.
    pub fn commands(&self) -> impl Iterator<Item = CommandInfo<'_>> {
        self.plugins
            .values()
            .filter(|e| e.enabled && e.approved)
            .flat_map(|e| {
                e.manifest.commands.iter().map(|cmd| CommandInfo {
                    id: &cmd.id,
                    name: &cmd.name,
                    plugin_id: &e.manifest.id,
                    plugin_name: &e.manifest.name,
                    output: cmd.output,
                    input: cmd.input,
                    json_transform: cmd.json_transform(),
                    context_menu: cmd.context_menu,
                    host_tool: cmd.host_tool(),
                    builtin_transform: cmd.builtin_transform(),
                    default_shortcut: cmd.default_shortcut.as_deref(),
                })
            })
    }

    /// Enabled, approved command-owned toolbar contributions in plugin-ID and
    /// manifest order. The UI renders these separately from fixed host actions;
    /// bitmaps never invoke a command or grant capabilities by themselves.
    pub fn toolbar_buttons(&self) -> Vec<PluginToolbarButton> {
        self.plugins
            .values()
            .filter(|entry| entry.enabled && entry.approved)
            .flat_map(|entry| {
                entry
                    .manifest
                    .commands
                    .iter()
                    .filter_map(TextCommand::toolbar_button)
            })
            .collect()
    }
    /// No panel is exposed unless the exact manifest is approved and enabled.
    pub fn panels(&self) -> impl Iterator<Item = PluginPanel> + '_ {
        self.plugins
            .values()
            .filter(|entry| entry.enabled && entry.approved)
            .flat_map(|entry| {
                entry.manifest.panels.iter().map(|spec| PluginPanel {
                    plugin_id: entry.manifest.id.clone(),
                    plugin_name: entry.manifest.name.clone(),
                    spec: spec.clone(),
                })
            })
    }
    pub fn command_ids_for(&self, id: &str) -> Vec<String> {
        self.plugins.get(id).map_or_else(Vec::new, |e| {
            e.manifest
                .commands
                .iter()
                .map(|cmd| cmd.id.clone())
                .collect()
        })
    }
    /// Applies a command to the caller-supplied selection only and returns one replacement.
    /// No installation, file/network access, or subprocess is performed.
    pub fn run_command(&self, id: &str, selection: &str) -> Result<String, PluginError> {
        let (manifest, command) = self
            .plugins
            .values()
            .filter(|p| p.enabled && p.approved)
            .find_map(|p| {
                p.manifest
                    .commands
                    .iter()
                    .find(|c| c.id == id)
                    .map(|c| (&p.manifest, c))
            })
            .ok_or_else(|| error("unknown or disabled plugin command"))?;
        if command.input != CommandInput::Selection {
            return Err(error(
                "command requires explicitly declared document context",
            ));
        }
        if command.output == CommandOutput::PreviewEdit {
            return Err(error(
                "document edit requires reviewed host preview and explicit apply",
            ));
        }
        if command.output == CommandOutput::CopyText {
            return Err(error(
                "clipboard output requires its reviewed preview command API",
            ));
        }

        if command.event_history() {
            return self.event_history_report(&manifest.id);
        }
        if command.event_report() {
            return self.event_report(&manifest.id);
        }
        match (&manifest.portable, command.wasm_export()) {
            (Some(module), Some(export)) => module.run(export, selection),
            _ => command.run(selection),
        }
    }
    /// Called only by the foreground editor command dispatcher. The manager has
    /// no access to editor buffers or files; the host supplies one bounded input.
    pub fn run_context_command(
        &self,
        id: &str,
        kind: CommandInput,
        input: &str,
    ) -> Result<String, PluginError> {
        if !kind.is_document_context() {
            return Err(error(
                "use the explicitly matching selection or plugin settings command API",
            ));
        }
        if input.len() > MAX_COMMAND_INPUT {
            return Err(error("command context exceeds 256 KiB"));
        }
        let (manifest, command) = self
            .plugins
            .values()
            .filter(|p| p.enabled && p.approved)
            .find_map(|p| {
                p.manifest
                    .commands
                    .iter()
                    .find(|c| c.id == id)
                    .map(|c| (&p.manifest, c))
            })
            .ok_or_else(|| error("unknown or disabled plugin command"))?;
        if command.input != kind
            || !manifest.permissions.iter().any(|p| p == "document_context")
            || !matches!(
                command.output,
                CommandOutput::Status | CommandOutput::NewDocument
            )
            || command.host_tool()
            || command.builtin_transform()
            || command.event_report()
        {
            return Err(error("command context does not match reviewed declaration"));
        }
        match (&manifest.portable, command.wasm_export()) {
            (Some(module), Some(export)) => module.run(export, input),
            _ => command.run(input),
        }
    }
    pub fn theme(&self, id: &str) -> Option<&Theme> {
        self.themes().find(|t| t.id == id)
    }
    pub fn set_enabled(&mut self, id: &str, enabled: bool) -> bool {
        if id == "notepadcp-core-themes" && !enabled {
            return false;
        }
        if let Some(e) = self.plugins.get_mut(id) {
            if enabled && !e.approved {
                return false;
            }
            e.enabled = enabled;
            if !enabled {
                self.approval_epoch = next_approval_epoch();
                self.revoke_events(id);
            }
            true
        } else {
            false
        }
    }
    pub fn language_for_path(&self, path: &Path) -> Option<&str> {
        self.language(path).map(|l| l.id.as_str())
    }
    pub fn detect_language(&self, path: &Path) -> Option<&str> {
        self.language_for_path(path)
    }
    fn enabled_languages(&self) -> impl Iterator<Item = &Language> {
        self.plugins
            .values()
            .filter(|e| e.enabled)
            .flat_map(|e| &e.manifest.languages)
            .chain(self.user_languages.iter().map(|e| &e.rules))
    }
    pub fn languages(&self) -> impl Iterator<Item = LanguageInfo<'_>> {
        self.enabled_languages().map(|l| LanguageInfo {
            id: &l.id,
            extensions: &l.extensions,
        })
    }
    pub fn user_language_name(&self, id: &str) -> Option<&str> {
        self.user_languages
            .iter()
            .find(|e| e.rules.id == id)
            .map(|e| e.name.as_str())
    }
    pub fn prepare_user_languages(
        &self,
        definitions: &[UserLanguage],
    ) -> Result<PreparedUserLanguages, PluginError> {
        if definitions.len() > 64 {
            return Err(error("too many user languages (maximum 64)"));
        }
        let mut names = BTreeSet::new();
        let mut rules = Vec::with_capacity(definitions.len());
        for definition in definitions {
            if !definition.id.starts_with(USER_LANGUAGE_PREFIX)
                || definition.id.len() == USER_LANGUAGE_PREFIX.len()
                || !label(&definition.name)
                || !names.insert(definition.name.to_lowercase())
                || self.plugins.values().any(|entry| {
                    entry
                        .manifest
                        .languages
                        .iter()
                        .any(|language| language.id == definition.id)
                })
            {
                return Err(error("invalid or duplicate user language name or ID"));
            }
            rules.push(Language {
                id: definition.id.clone(),
                extensions: definition.extensions.clone(),
                keywords: definition.keywords.clone(),
                case_insensitive: definition.case_insensitive,
                line_comments: definition.line_comments.clone(),
                block_comments: definition.block_comments.clone(),
                quotes: definition.quotes.clone(),
                markup: false,
                markdown: false,
                operators: definition.operators.clone(),
                delimiters: definition.delimiters.clone(),
                disable_numbers: definition.disable_numbers,
            });
        }
        validate_languages(&mut rules)?;
        Ok(PreparedUserLanguages(
            definitions
                .iter()
                .zip(rules)
                .map(|(definition, rules)| UserLanguageEntry {
                    name: definition.name.clone(),
                    rules,
                })
                .collect(),
        ))
    }
    pub fn apply_user_languages(&mut self, prepared: PreparedUserLanguages) {
        self.user_languages = prepared.0;
    }
    /// Enabled plugins and local definitions can contribute offline words.
    pub fn keywords(&self, id: &str) -> impl Iterator<Item = &str> {
        self.enabled_languages()
            .find(|l| l.id == id)
            .into_iter()
            .flat_map(|l| l.keywords.iter().map(String::as_str))
    }
    pub fn highlight_language(&self, id: &str, text: &str) -> Vec<Highlight> {
        self.enabled_languages()
            .find(|l| l.id == id)
            .map(|l| scan(l, text))
            .unwrap_or_default()
    }
    fn language(&self, path: &Path) -> Option<&Language> {
        let extension = path.extension()?.to_str()?.to_ascii_lowercase();
        // For Markdown, the shipped rule wins over any overlapping custom or
        // plugin extension, including plugin IDs sorting before the built-ins.
        let markdown = self
            .plugins
            .get("notepadcp-syntax")
            .filter(|entry| entry.enabled)
            .and_then(|entry| {
                entry
                    .manifest
                    .languages
                    .iter()
                    .find(|l| l.markdown && l.extensions.contains(&extension))
            });
        markdown.or_else(|| {
            self.enabled_languages()
                .find(|l| l.extensions.contains(&extension))
        })
    }
    pub fn highlight(&self, path: &Path, text: &str) -> Vec<Highlight> {
        self.language(path)
            .map(|l| scan(l, text))
            .unwrap_or_default()
    }
    fn check_add(&self, m: &Manifest) -> Result<(), PluginError> {
        self.check_add_except(m, false)
    }
    fn check_add_except(&self, m: &Manifest, replacing: bool) -> Result<(), PluginError> {
        if !replacing && self.plugins.len() >= MAX_PLUGINS {
            return Err(error("plugin count limit reached"));
        }
        if !replacing && self.plugins.contains_key(&m.id) {
            return Err(error(format!("duplicate plugin id: {}", m.id)));
        }
        if self
            .plugins
            .values()
            .filter(|e| !replacing || e.manifest.id != m.id)
            .any(|e| {
                e.manifest
                    .themes
                    .iter()
                    .any(|t| m.themes.iter().any(|x| x.id == t.id))
            })
        {
            return Err(error("theme id already registered"));
        }
        if self
            .user_languages
            .iter()
            .any(|e| m.languages.iter().any(|l| l.id == e.rules.id))
            || self
                .plugins
                .values()
                .filter(|e| !replacing || e.manifest.id != m.id)
                .any(|e| {
                    e.manifest
                        .languages
                        .iter()
                        .any(|l| m.languages.iter().any(|x| x.id == l.id))
                })
        {
            return Err(error("language id already registered"));
        }
        if self
            .plugins
            .values()
            .filter(|e| !replacing || e.manifest.id != m.id)
            .any(|e| {
                e.manifest
                    .commands
                    .iter()
                    .any(|c| m.commands.iter().any(|other| other.id == c.id))
            })
        {
            return Err(error("command id already registered"));
        }
        Ok(())
    }
    /// Load *.json in deterministic path order. Missing directory is not an error.
    /// The existing registry is not cleared. Identical packaged official copies are skipped.
    pub fn load_dir(&mut self, dir: &Path) -> Vec<PluginError> {
        let entries = match fs::read_dir(dir) {
            Ok(entries) => entries,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return vec![],
            Err(e) => return vec![e.into()],
        };
        let mut errors = vec![];
        let mut paths = vec![];
        for entry in entries.take(256) {
            match entry {
                Ok(e) if e.path().extension().is_some_and(|s| s == "json") => paths.push(e.path()),
                Ok(_) => {}
                Err(e) => errors.push(e.into()),
            }
        }
        paths.sort();
        for path in paths {
            let result = (|| {
                let bytes = read_manifest(&path)?;
                if OFFICIAL.iter().any(|&s| s.as_bytes() == bytes) {
                    return Ok(());
                }
                let manifest = Manifest::parse(&bytes)?;
                self.check_add(&manifest)?;
                let approved = !manifest.requires_approval();
                self.plugins.insert(
                    manifest.id.clone(),
                    Entry {
                        manifest,
                        enabled: approved,
                        approved,
                        fingerprint: fingerprint(&bytes),
                        sha256: artifact_sha256(&bytes),
                        file: Some(path.clone()),
                    },
                );
                Ok::<_, PluginError>(())
            })();
            if let Err(e) = result {
                errors.push(error(format!("{}: {e}", path.display())));
            }
        }
        errors
    }
    /// Validate a manifest for the caller's review without writing or activating it.
    pub fn prepare_install(&self, source: &Path) -> Result<PluginInstall, PluginError> {
        let bytes = read_manifest(source)?;
        let manifest = Manifest::parse(&bytes)?;
        self.check_add(&manifest)?;
        let approved = !manifest.requires_approval();
        let info = PluginInfo::from_manifest(
            &manifest,
            fingerprint(&bytes),
            artifact_sha256(&bytes),
            false,
            false,
            approved,
        );
        Ok(PluginInstall {
            manifest,
            bytes,
            info,
            replacement: None,
        })
    }

    fn replacement_snapshot(
        &self,
        old: &Entry,
        manifest: &Manifest,
    ) -> Result<ReplacementSnapshot, PluginError> {
        let path = old
            .file
            .as_ref()
            .ok_or_else(|| error("built-in plugin cannot be replaced"))?;
        let stamp = managed_stamp(path)?;
        let bytes = read_manifest(path)?;
        if managed_stamp(path)? != stamp
            || fingerprint(&bytes) != old.fingerprint
            || artifact_sha256(&bytes) != old.sha256
        {
            return Err(error(
                "installed plugin changed; refresh and review it again",
            ));
        }
        let kind = match (
            semver::Version::parse(&manifest.version),
            semver::Version::parse(&old.manifest.version),
        ) {
            (Ok(new), Ok(old)) => match new.cmp_precedence(&old) {
                std::cmp::Ordering::Greater => ReplacementKind::Upgrade,
                std::cmp::Ordering::Less => ReplacementKind::Downgrade,
                std::cmp::Ordering::Equal => ReplacementKind::SameVersion,
            },
            _ if manifest.version == old.manifest.version => ReplacementKind::SameVersion,
            _ => ReplacementKind::Unknown,
        };
        Ok(ReplacementSnapshot {
            info: PluginInfo::from_manifest(
                &old.manifest,
                old.fingerprint.clone(),
                old.sha256.clone(),
                old.enabled,
                false,
                old.approved,
            ),
            kind,
            path: path.clone(),
            stamp,
            epoch: self.approval_epoch,
        })
    }

    /// UI-only local file review. Unlike prepare_install, this explicitly
    /// supports replacement of a managed non-built-in plugin; never writes.
    pub fn prepare_local_install_or_replace(
        &self,
        source: &Path,
    ) -> Result<PluginInstall, PluginError> {
        let bytes = read_manifest(source)?;
        let manifest = Manifest::parse(&bytes)?;
        let fp = fingerprint(&bytes);
        let sha = artifact_sha256(&bytes);
        let replacement = if let Some(old) = self.plugins.get(&manifest.id) {
            let snapshot = self.replacement_snapshot(old, &manifest)?;
            if fp == old.fingerprint && sha == old.sha256 && bytes == read_manifest(&snapshot.path)?
            {
                return Err(error(format!("Already installed: {}", manifest.name)));
            }
            Some(snapshot)
        } else {
            None
        };
        self.check_add_except(&manifest, replacement.is_some())?;
        let info = PluginInfo::from_manifest(
            &manifest,
            fp,
            sha,
            false,
            false,
            !manifest.requires_approval(),
        );
        Ok(PluginInstall {
            manifest,
            bytes,
            info,
            replacement,
        })
    }

    /// Validate registry metadata and the actual reviewed bytes. Local plugins
    /// with the same ID can be replaced only by an explicitly reviewed newer
    /// compatible version, not by copying files or by a background task.
    pub fn prepare_market(
        &self,
        entry: &market::Entry,
        bytes: Vec<u8>,
        app: &str,
        platform: &str,
    ) -> Result<PluginInstall, PluginError> {
        entry.verify_bytes(&bytes)?;
        entry
            .compatibility(app, platform)
            .map_err(|_| error("incompatible or revoked marketplace version"))?;
        let manifest = Manifest::parse(&bytes)?;
        if manifest.sdk != entry.sdk
            || manifest.id != entry.id
            || manifest.name != entry.name
            || manifest.version != entry.version
        {
            return Err(error(
                "manifest identity does not match approved registry metadata",
            ));
        }
        let previous = self.plugins.get(&manifest.id);
        let replacement = match previous {
            Some(old) if old.file.is_some() && entry.newer_than(&old.manifest.version) => {
                Some(self.replacement_snapshot(old, &manifest)?)
            }
            Some(_) => {
                return Err(error(
                    "built-in, newer or same-version plugin cannot be replaced",
                ));
            }
            None => None,
        };
        self.check_add_except(&manifest, replacement.is_some())?;
        let fp = fingerprint(&bytes);
        let info = PluginInfo::from_manifest(
            &manifest,
            fp,
            artifact_sha256(&bytes),
            false,
            false,
            !manifest.requires_approval(),
        );
        Ok(PluginInstall {
            manifest,
            bytes,
            info,
            replacement,
        })
    }

    /// Commit exactly the previously reviewed bytes. Call only after the user's
    /// explicit approval for this review. A reviewed registry update or local
    /// replacement atomically replaces only the exact previous managed file.
    pub fn install_prepared(
        &mut self,
        reviewed: PluginInstall,
        dir: &Path,
    ) -> Result<String, PluginError> {
        let PluginInstall {
            manifest,
            bytes,
            info,
            replacement,
        } = reviewed;
        fs::create_dir_all(dir)?;
        let _lock = profile_lock(dir)?;
        let name = manifest.id.clone();
        if let Some(previous) = replacement {
            let old = self
                .plugins
                .get(&name)
                .ok_or_else(|| error("installed plugin changed; review it again"))?;
            let path = old
                .file
                .as_ref()
                .filter(|p| p.parent() == Some(dir))
                .ok_or_else(|| error("not a managed plugin file"))?
                .clone();
            let current_stamp = managed_stamp(&path)?;
            let current = read_manifest(&path)?;
            if self.approval_epoch != previous.epoch
                || path != previous.path
                || current_stamp != previous.stamp
                || managed_stamp(&path)? != current_stamp
                || old.enabled != previous.info.enabled
                || (old.manifest.requires_approval() && !old.approved)
                    != previous.info.needs_approval
                || old.fingerprint != previous.info.fingerprint
                || old.sha256 != previous.info.sha256
                || fingerprint(&current) != previous.info.fingerprint
                || artifact_sha256(&current) != previous.info.sha256
            {
                return Err(error("installed plugin changed; review it again"));
            }
            let enabled = old.enabled;
            self.check_add_except(&manifest, true)?;
            let mut staged = tempfile::NamedTempFile::new_in(dir)?;
            staged.write_all(&bytes)?;
            staged.as_file().sync_all()?;
            if managed_stamp(&path)? != previous.stamp || read_manifest(&path)? != current {
                return Err(error("installed plugin changed; review it again"));
            }
            // Atomic replacement, same directory and checked old content. A
            // failed write or persist leaves the installed manifest unchanged.
            staged
                .persist(&path)
                .map_err(|e| PluginError(e.error.to_string()))?;
            self.approval_epoch = next_approval_epoch();
            self.revoke_events(&name);
            self.plugins.insert(
                name.clone(),
                Entry {
                    manifest,
                    enabled,
                    approved: true,
                    fingerprint: info.fingerprint,
                    sha256: info.sha256,
                    file: Some(path),
                },
            );
            return Ok(name);
        }
        self.check_add(&manifest)?;
        let path = dir.join(format!("plugin-{name}.json"));
        let mut file = OpenOptions::new()
            .create_new(true)
            .write(true)
            .open(&path)?;
        let result = file.write_all(&bytes).and_then(|_| file.sync_all());
        drop(file);
        if let Err(e) = result {
            let _ = fs::remove_file(&path);
            return Err(e.into());
        }
        self.plugins.insert(
            name.clone(),
            Entry {
                manifest,
                enabled: true,
                approved: true,
                fingerprint: info.fingerprint,
                sha256: info.sha256,
                file: Some(path),
            },
        );
        Ok(name)
    }
    /// Convenience for trusted callers only; GUI callers must prepare and review.
    pub fn install(&mut self, source: &Path, dir: &Path) -> Result<String, PluginError> {
        let reviewed = self.prepare_install(source)?;
        self.install_prepared(reviewed, dir)
    }

    /// Remove an installed manifest; built-ins are protected from removal.
    pub fn uninstall(&mut self, id: &str) -> Result<(), PluginError> {
        let path = self
            .plugins
            .get(id)
            .ok_or_else(|| error("unknown plugin"))?
            .file
            .as_ref()
            .ok_or_else(|| error("built-in plugin cannot be uninstalled"))?;
        let _lock = profile_lock(
            path.parent()
                .ok_or_else(|| error("invalid plugin directory"))?,
        )?;
        match fs::remove_file(path) {
            Ok(()) => {}
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(e.into()),
        }
        self.approval_epoch = next_approval_epoch();
        self.revoke_events(id);
        self.plugins.remove(id);
        Ok(())
    }
}

fn profile_lock(dir: &Path) -> Result<fs::File, PluginError> {
    let path = dir.join(".plugin-write.lock");
    if fs::symlink_metadata(&path).is_ok_and(|m| !m.is_file()) {
        return Err(error("invalid plugin lock"));
    }
    let file = OpenOptions::new()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(path)?;
    file.try_lock()
        .map_err(|_| error("another editor is modifying plugins; retry"))?;
    Ok(file)
}

fn read_manifest(path: &Path) -> Result<Vec<u8>, PluginError> {
    let meta = fs::symlink_metadata(path)?;
    if !meta.is_file() || meta.len() > MAX_MANIFEST_BYTES as u64 {
        return Err(error(
            "plugin must be a regular file no larger than 256 KiB",
        ));
    }
    let mut bytes = Vec::new();
    fs::File::open(path)?
        .take((MAX_MANIFEST_BYTES + 1) as u64)
        .read_to_end(&mut bytes)?;
    if bytes.len() > MAX_MANIFEST_BYTES {
        return Err(error("manifest exceeds 256 KiB"));
    }
    Ok(bytes)
}
fn word(c: char) -> bool {
    c.is_alphanumeric() || c == '_' || c == '$'
}

fn scan(l: &Language, text: &str) -> Vec<Highlight> {
    let mut out = Vec::new();
    if text.len() > MAX_HIGHLIGHT_BYTES {
        return out;
    }
    if l.markdown {
        return markdown::scan(text);
    }
    let mut i = 0;
    let mut inside_tag = false;
    while i < text.len() && out.len() < MAX_RANGES {
        let rest = &text[i..];
        let ch = rest.chars().next().unwrap();
        let line_end = || rest.find('\n').unwrap_or(rest.len());
        let token = if let Some(pair) = l.block_comments.iter().find(|p| rest.starts_with(&p[0])) {
            let n = pair[0].len();
            Some((
                rest[n..]
                    .find(&pair[1])
                    .map_or(rest.len(), |end| n + end + pair[1].len()),
                TokenKind::Comment,
            ))
        } else if l.line_comments.iter().any(|s| rest.starts_with(s)) {
            Some((line_end(), TokenKind::Comment))
        } else if l.markup && ch == '<' {
            inside_tag = true;
            let mut end = 1;
            if rest[1..].starts_with(['/', '!', '?']) {
                end += 1;
            }
            end += rest[end..]
                .chars()
                .take_while(|&c| word(c) || matches!(c, '-' | ':'))
                .map(char::len_utf8)
                .sum::<usize>();
            Some((end, TokenKind::Markup))
        } else if l.markup && ch == '>' && inside_tag {
            inside_tag = false;
            Some((1, TokenKind::Markup))
        } else if let Some(q) = l
            .quotes
            .iter()
            .find(|q| (!l.markup || inside_tag) && rest.starts_with(q.as_str()))
        {
            let mut n = q.len();
            while n < rest.len() {
                let tail = &rest[n..];
                if tail.starts_with(q.as_str()) {
                    n += q.len();
                    break;
                }
                let c = tail.chars().next().unwrap();
                if c == '\n' && q.len() == 1 && q != "`" {
                    break;
                }
                n += c.len_utf8();
                if c == '\\' {
                    n += rest[n..].chars().next().map_or(0, char::len_utf8);
                }
            }
            Some((n, TokenKind::String))
        } else if let Some(pair) = l.delimiters.iter().find(|p| rest.starts_with(&p[0])) {
            let start = pair[0].len();
            let line = line_end();
            let end = if start <= line {
                rest[start..line]
                    .find(&pair[1])
                    .map_or(line, |end| start + end + pair[1].len())
            } else {
                start
            };
            Some((end, TokenKind::String))
        } else if let Some(op) = l.operators.iter().find(|op| rest.starts_with(op.as_str())) {
            Some((op.len(), TokenKind::Operator))
        } else if !l.disable_numbers && ch.is_ascii_digit() && (!l.markup || inside_tag) {
            let mut end = rest
                .bytes()
                .take_while(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_'))
                .count();
            if rest[..end].ends_with(['e', 'E'])
                && rest[end..].starts_with(['-', '+'])
                && rest.as_bytes().get(end + 1).is_some_and(u8::is_ascii_digit)
            {
                end += 1 + rest[end + 1..]
                    .bytes()
                    .take_while(u8::is_ascii_digit)
                    .count();
            }
            Some((end, TokenKind::Number))
        } else if word(ch) {
            let end = rest
                .chars()
                .take_while(|&c| word(c))
                .map(char::len_utf8)
                .sum::<usize>();
            let name = &rest[..end];
            let matches = if l.case_insensitive {
                l.keywords.contains(&name.to_ascii_lowercase())
            } else {
                l.keywords.contains(name)
            };
            if matches {
                Some((end, TokenKind::Keyword))
            } else {
                i += end;
                continue;
            }
        } else {
            None
        };
        if let Some((len, kind)) = token {
            out.push(Highlight {
                range: i..i + len,
                kind,
            });
            i += len;
        } else {
            i += ch.len_utf8();
        }
    }
    out
}
