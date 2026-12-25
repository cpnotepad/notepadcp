// SPDX-License-Identifier: MIT
//! Explicit native-picked text only. Never exposes a path or file metadata to
//! an import-free guest; file reading and authorization are separate host steps.
use super::{error, CommandInput, CommandOutput, PluginError, PluginManager, MAX_COMMAND_INPUT};
use std::{
    io::Read,
    path::{Component, Path},
};

pub(super) const INCOMPATIBLE_IMPORT_PERMISSIONS: [&str; 8] = [
    "file_export",
    "clipboard_write",
    "document_context",
    "plugin_settings",
    "document_search",
    "document_replace",
    "document_edit",
    "panel_state",
];

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PickedTextAuthorization {
    pub plugin: String,
    pub name: String,
    pub command: String,
    pub output: CommandOutput,
    fingerprint: String,
    epoch: u64,
}
impl PluginManager {
    pub fn picked_text_authorization(&self, id: &str) -> Option<PickedTextAuthorization> {
        self.plugins
            .values()
            .filter(|e| {
                e.enabled
                    && e.approved
                    && e.manifest.permissions.iter().any(|p| p == "file_import")
                    && !e
                        .manifest
                        .permissions
                        .iter()
                        .any(|p| INCOMPATIBLE_IMPORT_PERMISSIONS.contains(&p.as_str()))
            })
            .find_map(|e| {
                let cmd = e.manifest.commands.iter().find(|c| {
                    c.id == id
                        && c.input == CommandInput::PickedText
                        && matches!(c.output, CommandOutput::Status | CommandOutput::NewDocument)
                        && !c.host_tool()
                        && !c.builtin_transform()
                        && !c.event_report()
                        && c.search_spec().is_none()
                        && c.replace_spec().is_none()
                })?;
                Some(PickedTextAuthorization {
                    plugin: e.manifest.id.clone(),
                    name: e.manifest.name.clone(),
                    command: id.to_owned(),
                    output: cmd.output,
                    fingerprint: e.fingerprint.clone(),
                    epoch: self.approval_epoch(),
                })
            })
    }
    /// Explicit host invocation with its captured exact authorization; does not
    /// accept a path, invoke a picker, or read any file itself.
    pub fn run_picked_text(
        &self,
        auth: &PickedTextAuthorization,
        text: &str,
    ) -> Result<String, PluginError> {
        if self.picked_text_authorization(&auth.command).as_ref() != Some(auth) {
            return Err(error("picked-text command authorization changed"));
        }
        if text.len() > MAX_COMMAND_INPUT || text.contains('\0') {
            return Err(error("invalid or oversized UTF-8 text input"));
        }
        let entry = &self.plugins[&auth.plugin];
        let command = entry
            .manifest
            .commands
            .iter()
            .find(|c| c.id == auth.command)
            .ok_or_else(|| error("unknown picked-text command"))?;
        match (&entry.manifest.portable, command.wasm_export()) {
            (Some(module), Some(export)) => module.run(export, text),
            _ => command.run(text),
        }
    }
}
fn components(path: &Path) -> Option<Vec<String>> {
    if !path.is_absolute()
        || path.components().any(|c| c == Component::ParentDir)
        || path.components().count() > 128
    {
        return None;
    }
    path.components()
        .filter_map(|c| match c {
            Component::Normal(s) => Some(s.to_str().map(str::to_ascii_lowercase)),
            _ => None,
        })
        .collect()
}
/// Conservative protected path policy, evaluated before file probing. The
/// selected user file must not be hidden, a common credential file/location,
/// a protected system directory, or part of the editor's profile directory.
fn permitted(path: &Path, profile: &Path) -> bool {
    if !path
        .extension()
        .and_then(|s| s.to_str())
        .is_some_and(|s| s.eq_ignore_ascii_case("txt"))
    {
        return false;
    }
    let Some(parts) = components(path) else {
        return false;
    };
    if parts.is_empty()
        || parts.iter().any(|p| {
            p.starts_with('.')
                || matches!(
                    p.as_str(),
                    "system volume information"
                        | "recovery"
                        | "keychains"
                        | "credentials"
                        | "secrets"
                        | "passwords"
                        | "password manager"
                        | "1password"
                )
        })
    {
        return false;
    }
    let filename = parts.last().unwrap();
    if [
        "password",
        "passwd",
        "secret",
        "credential",
        "token",
        "apikey",
        "api-key",
        "private-key",
        "private_key",
        "id_rsa",
        "id_ed25519",
        "recovery-code",
        "recovery_code",
    ]
    .iter()
    .any(|word| filename.contains(word))
    {
        return false;
    }
    // Compare profile components conservatively (case-insensitive even on
    // case-sensitive volumes) rather than resolving links.
    if let Some(protected) = components(profile) {
        if !protected.is_empty() && parts.starts_with(&protected) {
            return false;
        }
    }
    #[cfg(unix)]
    if matches!(
        parts[0].as_str(),
        "etc" | "proc" | "sys" | "dev" | "boot" | "run" | "root" | "system" | "library"
    ) || parts.starts_with(&["private".into(), "etc".into()])
        || parts.starts_with(&["private".into(), "var".into(), "db".into()])
        || parts.starts_with(&["var".into(), "lib".into()])
        || parts.starts_with(&["var".into(), "run".into()])
        || parts.iter().any(|p| p == "library")
    {
        return false;
    }
    #[cfg(windows)]
    {
        if matches!(
            parts[0].as_str(),
            "windows" | "programdata" | "program files" | "program files (x86)"
        ) {
            return false;
        }
        if let Some(i) = parts.iter().position(|p| p == "appdata") {
            // Standard local temporary file location is permitted, not other
            // application data or credential stores.
            if parts.get(i + 1).map(String::as_str) != Some("local")
                || parts.get(i + 2).map(String::as_str) != Some("temp")
            {
                return false;
            }
        }
    }
    true
}
/// Called ONLY after a successful explicit native single-file selection and
/// current authorization check. No path or file identity leaves this host API.
pub fn read_picked_text(path: &Path, profile: &Path) -> Result<String, PluginError> {
    if !permitted(path, profile) {
        return Err(error(
            "Only an explicitly selected local .txt outside protected locations is allowed",
        ));
    }
    let file = super::json_import::regular_file(path).map_err(error)?;
    if !notepadcp_platform::safe_opened_plugin_file(path, &file) {
        return Err(error("Opened file is not a verified local regular file"));
    }
    let meta = file
        .metadata()
        .map_err(|_| error("Could not inspect chosen text file"))?;
    if meta.len() > MAX_COMMAND_INPUT as u64 {
        return Err(error("Chosen text exceeds 256 KiB"));
    }
    let mut bytes = Vec::new();
    file.take(MAX_COMMAND_INPUT as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| error("Could not read chosen text file"))?;
    if bytes.len() > MAX_COMMAND_INPUT {
        return Err(error("Chosen text exceeds 256 KiB"));
    }
    let text = String::from_utf8(bytes).map_err(|_| error("Chosen text is not valid UTF-8"))?;
    let text = text.strip_prefix('\u{feff}').unwrap_or(&text);
    if text.contains('\0') {
        return Err(error("Chosen text contains NUL"));
    }
    Ok(text.to_owned())
}
