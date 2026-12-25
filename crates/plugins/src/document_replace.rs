// SPDX-License-Identifier: MIT
//! Reviewed host-owned literal replacements of bounded active-buffer matches.
//! This module computes a plan but provides no mutation, file, or guest API.
use super::{
    document_search::{SearchSelection, SearchSpec},
    error, CommandInput, CommandOutput, PluginError, PluginManager, SearchScope,
    MAX_COMMAND_OUTPUT,
};
use std::ops::Range;

const MAX_REPLACEMENT: usize = 16 * 1024;
#[derive(Clone, Copy)]
pub(super) struct ReplaceSpec<'a> {
    pub search: SearchSpec<'a>,
    pub replacement: &'a str,
}
impl ReplaceSpec<'_> {
    pub(super) fn validate(self) -> Result<(), PluginError> {
        if self.replacement.len() > MAX_REPLACEMENT || self.replacement.contains('\0') {
            return Err(error(
                "replacement must be literal UTF-8, at most 16 KiB and without NUL",
            ));
        }
        if self.search.select != SearchSelection::All {
            return Err(error("replace_matches always previews all matches"));
        }
        self.search.validate()
    }
}
#[derive(Debug, Clone, Eq, PartialEq)]
pub struct ReplaceAuthorization {
    pub plugin: String,
    pub command: String,
    pub fingerprint: String,
    pub scope: SearchScope,
    authority_epoch: u64,
}
pub struct ReplacePlan {
    pub authorization: ReplaceAuthorization,
    pub matches: usize,
    pub ranges: Vec<Range<usize>>,
    pub replacement: String,
}
impl PluginManager {
    fn reviewed_replace(&self, id: &str) -> Option<(ReplaceAuthorization, ReplaceSpec<'_>)> {
        self.plugins
            .values()
            .filter(|entry| {
                entry.enabled
                    && entry.approved
                    && entry
                        .manifest
                        .permissions
                        .iter()
                        .any(|p| p == "document_replace")
            })
            .find_map(|entry| {
                let cmd = entry.manifest.commands.iter().find(|c| {
                    c.id == id
                        && c.output == CommandOutput::PreviewReplace
                        && c.input == CommandInput::Selection
                })?;
                let spec = cmd.replace_spec()?;
                Some((
                    ReplaceAuthorization {
                        plugin: entry.manifest.id.clone(),
                        command: id.to_owned(),
                        fingerprint: entry.fingerprint.clone(),
                        scope: spec.search.scope,
                        authority_epoch: self.approval_epoch(),
                    },
                    spec,
                ))
            })
    }
    pub fn replacement_authorization(&self, id: &str) -> Option<ReplaceAuthorization> {
        self.reviewed_replace(id).map(|(auth, _)| auth)
    }
    /// Foreground host-only plan. No code is called with the document or positions.
    pub fn plan_document_replace(
        &self,
        id: &str,
        scope: SearchScope,
        text: &str,
    ) -> Result<ReplacePlan, PluginError> {
        let (authorization, spec) = self
            .reviewed_replace(id)
            .ok_or_else(|| error("unknown, disabled or unapproved replacement command"))?;
        if scope != authorization.scope {
            return Err(error(
                "replacement scope does not match reviewed declaration",
            ));
        }
        let matches = spec.search.run(text, 0)?;
        let count = matches.len();
        let ranges: Vec<_> = matches
            .into_iter()
            .filter(|r| &text[r.clone()] != spec.replacement)
            .collect();
        if ranges.is_empty() {
            return Err(error(
                "matches already have the replacement text; document unchanged",
            ));
        }
        let mut bytes = text.len();
        for r in &ranges {
            bytes = bytes
                .checked_sub(r.len())
                .and_then(|n| n.checked_add(spec.replacement.len()))
                .ok_or_else(|| error("replacement output exceeds limit"))?;
        }
        if bytes > MAX_COMMAND_OUTPUT {
            return Err(error(
                "replacement output exceeds 1 MiB; document unchanged",
            ));
        }
        Ok(ReplacePlan {
            authorization,
            matches: count,
            ranges,
            replacement: spec.replacement.to_owned(),
        })
    }
}
