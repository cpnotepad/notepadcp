// SPDX-License-Identifier: MIT
//! Selection-only transformation for a host-owned clipboard confirmation.
//! The plugin manager never sees or changes the system clipboard.
use super::{
    error, CommandInput, CommandOutput, Manifest, PluginError, PluginManager, TextCommand,
    MAX_COMMAND_INPUT, MAX_COMMAND_OUTPUT,
};

#[derive(Debug, Clone, Eq, PartialEq)]
pub struct ClipboardAuthorization {
    pub plugin: String,
    pub plugin_name: String,
    pub command: String,
    pub fingerprint: String,
    authority_epoch: u64,
}
impl PluginManager {
    fn reviewed_clipboard(
        &self,
        id: &str,
    ) -> Option<(ClipboardAuthorization, &Manifest, &TextCommand)> {
        self.plugins
            .values()
            .filter(|entry| {
                entry.enabled
                    && entry.approved
                    && entry
                        .manifest
                        .permissions
                        .iter()
                        .any(|p| p == "clipboard_write")
                    && entry.manifest.permissions.iter().all(|p| {
                        matches!(
                            p.as_str(),
                            "clipboard_write" | "commands" | "themes" | "syntax"
                        )
                    })
            })
            .find_map(|entry| {
                let cmd = entry.manifest.commands.iter().find(|c| {
                    c.id == id
                        && c.output == CommandOutput::CopyText
                        && c.input == CommandInput::Selection
                        && !c.host_tool()
                        && !c.builtin_transform()
                        && !c.event_report()
                })?;
                Some((
                    ClipboardAuthorization {
                        plugin: entry.manifest.id.clone(),
                        plugin_name: entry.manifest.name.clone(),
                        command: cmd.id.clone(),
                        fingerprint: entry.fingerprint.clone(),
                        authority_epoch: self.approval_epoch(),
                    },
                    &entry.manifest,
                    cmd,
                ))
            })
    }
    pub fn clipboard_authorization(&self, id: &str) -> Option<ClipboardAuthorization> {
        self.reviewed_clipboard(id).map(|(auth, _, _)| auth)
    }
    /// Returns inert preview text and its exact approval snapshot. This method
    /// never writes the clipboard: the foreground editor must confirm again.
    pub fn prepare_clipboard_text(
        &self,
        id: &str,
        selection: &str,
    ) -> Result<(ClipboardAuthorization, String), PluginError> {
        let (auth, manifest, command) = self
            .reviewed_clipboard(id)
            .ok_or_else(|| error("unknown, disabled or unapproved clipboard command"))?;
        if selection.is_empty() || selection.len() > MAX_COMMAND_INPUT || selection.contains('\0') {
            return Err(error("clipboard command requires nonempty selected UTF-8 text, up to 256 KiB and without NUL"));
        }
        let text = match (&manifest.portable, command.wasm_export()) {
            (Some(module), Some(export)) => module.run(export, selection),
            _ => command.run(selection),
        }?;
        if text.is_empty() || text.len() > MAX_COMMAND_OUTPUT || text.contains('\0') {
            return Err(error(
                "clipboard result is empty, contains NUL or exceeds 1 MiB",
            ));
        }
        Ok((auth, text))
    }
}
