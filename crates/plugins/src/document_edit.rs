// SPDX-License-Identifier: MIT
//! Explicit foreground edit plans. All coordinates are relative UTF-8 bytes
//! within the single reviewed scope. Never reads or mutates a document itself.
use super::{
    error, CommandInput, CommandOutput, Manifest, PluginError, PluginManager, SearchScope,
    MAX_COMMAND_INPUT, MAX_COMMAND_OUTPUT,
};
use serde::{
    de::{self, SeqAccess, Visitor},
    Deserialize, Deserializer,
};
use std::ops::Range;

pub const MAX_DOCUMENT_EDITS: usize = 128;
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct LiteralEdit {
    start: usize,
    end: usize,
    replacement: String,
}

// A bounded deserializer rejects excess items while parsing rather than
// allocating a potentially huge vector from a guest-controlled JSON result.
pub(super) fn bounded_edits<'de, D: Deserializer<'de>>(d: D) -> Result<Vec<LiteralEdit>, D::Error> {
    struct Edits;
    impl<'de> Visitor<'de> for Edits {
        type Value = Vec<LiteralEdit>;
        fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            f.write_str("an array of 1–128 edits")
        }
        fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Self::Value, A::Error> {
            let mut edits = Vec::new();
            while let Some(edit) = seq.next_element()? {
                if edits.len() == MAX_DOCUMENT_EDITS {
                    return Err(de::Error::custom("too many edits"));
                }
                edits.push(edit);
            }
            if edits.is_empty() {
                return Err(de::Error::custom("empty edit array"));
            }
            Ok(edits)
        }
    }
    d.deserialize_seq(Edits)
}
#[derive(Deserialize)]
struct GuestEdits(#[serde(deserialize_with = "bounded_edits")] Vec<LiteralEdit>);
#[derive(Clone, Copy)]
pub(super) enum EditSource<'a> {
    Fixed(&'a [LiteralEdit]),
    Wasm(&'a str),
}
#[derive(Clone, Copy)]
pub(super) struct EditSpec<'a> {
    pub scope: SearchScope,
    pub source: EditSource<'a>,
}
impl EditSpec<'_> {
    pub(super) fn validate(self) -> Result<(), PluginError> {
        match self.source {
            EditSource::Fixed(edits) => validate_edits(edits),
            EditSource::Wasm(_) => Ok(()),
        }
    }
}

fn validate_edits(edits: &[LiteralEdit]) -> Result<(), PluginError> {
    if edits.is_empty() || edits.len() > MAX_DOCUMENT_EDITS {
        return Err(error("edit plan requires 1–128 ranges"));
    }
    let mut sum = 0usize;
    for (i, e) in edits.iter().enumerate() {
        if e.start > e.end || e.end > MAX_COMMAND_INPUT || e.replacement.contains('\0') {
            return Err(error("invalid edit range or replacement"));
        }
        sum = sum
            .checked_add(e.replacement.len())
            .ok_or_else(|| error("edit replacement budget exceeded"))?;
        if sum > MAX_COMMAND_OUTPUT {
            return Err(error("edit replacement budget exceeds 1 MiB"));
        }
        if let Some(p) = i.checked_sub(1).and_then(|j| edits.get(j)) {
            // Explicit ascending order prevents ambiguous insertions or a
            // replacement and insertion sharing a start. Empty ranges also
            // cannot touch either neighboring range's endpoint.
            if p.end > e.start || (p.end == e.start && (p.start == p.end || e.start == e.end)) {
                return Err(error("edit ranges must be ordered, nonoverlapping and have unambiguous insertion positions"));
            }
        }
    }
    Ok(())
}

#[derive(Debug, Clone, Eq, PartialEq)]
pub struct EditAuthorization {
    pub plugin: String,
    pub plugin_name: String,
    pub command: String,
    pub fingerprint: String,
    pub scope: SearchScope,
    authority_epoch: u64,
}
pub struct EditPlan {
    pub authorization: EditAuthorization,
    pub edits: Vec<(Range<usize>, String)>,
}

impl PluginManager {
    fn reviewed_edit(&self, id: &str) -> Option<(EditAuthorization, EditSpec<'_>, &Manifest)> {
        self.plugins
            .values()
            .filter(|entry| {
                entry.enabled
                    && entry.approved
                    && entry
                        .manifest
                        .permissions
                        .iter()
                        .any(|p| p == "document_edit")
                    && entry.manifest.permissions.iter().all(|p| {
                        matches!(
                            p.as_str(),
                            "document_edit" | "commands" | "themes" | "syntax"
                        )
                    })
            })
            .find_map(|entry| {
                let cmd = entry.manifest.commands.iter().find(|c| {
                    c.id == id
                        && c.input == CommandInput::Selection
                        && c.output == CommandOutput::PreviewEdit
                })?;
                let spec = cmd.edit_spec()?;
                Some((
                    EditAuthorization {
                        plugin: entry.manifest.id.clone(),
                        plugin_name: entry.manifest.name.clone(),
                        command: id.to_owned(),
                        fingerprint: entry.fingerprint.clone(),
                        scope: spec.scope,
                        authority_epoch: self.approval_epoch(),
                    },
                    spec,
                    &entry.manifest,
                ))
            })
    }
    pub fn edit_authorization(&self, id: &str) -> Option<EditAuthorization> {
        self.reviewed_edit(id).map(|(auth, _, _)| auth)
    }
    pub fn plan_document_edit(
        &self,
        id: &str,
        scope: SearchScope,
        text: &str,
    ) -> Result<EditPlan, PluginError> {
        let (authorization, spec, manifest) = self
            .reviewed_edit(id)
            .ok_or_else(|| error("unknown, disabled or unapproved edit command"))?;
        if scope != authorization.scope
            || text.len() > MAX_COMMAND_INPUT
            || (scope == SearchScope::Selection && text.is_empty())
        {
            return Err(error(
                "edit scope must match reviewed declaration and be at most 256 KiB",
            ));
        }
        let generated;
        let edits = match spec.source {
            EditSource::Fixed(edits) => edits,
            EditSource::Wasm(export) => {
                let module = manifest
                    .portable
                    .as_ref()
                    .ok_or_else(|| error("missing edit Wasm module"))?;
                let output = module.run(export, text)?;
                generated = serde_json::from_str::<GuestEdits>(&output)
                    .map_err(|_| {
                        error("Wasm edit result must be a bounded JSON array of exact edit records")
                    })?
                    .0;
                &generated
            }
        };
        validate_edits(edits)?;
        let mut changed = Vec::new();
        let mut bytes = text.len();
        for e in edits {
            let range = e.start..e.end;
            let before = text.get(range.clone()).ok_or_else(|| {
                error("edit range is outside scope or not on UTF-8 character boundaries")
            })?;
            if before == e.replacement {
                continue;
            }
            bytes = bytes
                .checked_sub(range.len())
                .and_then(|n| n.checked_add(e.replacement.len()))
                .ok_or_else(|| error("edit result exceeds limit"))?;
            changed.push((range, e.replacement.clone()));
        }
        if bytes > MAX_COMMAND_OUTPUT {
            return Err(error("edit result exceeds 1 MiB"));
        }
        // Refuse net no-op plans (even if individual replacements changed).
        let mut result = String::with_capacity(bytes);
        let mut previous = 0;
        for (r, value) in &changed {
            result.push_str(&text[previous..r.start]);
            result.push_str(value);
            previous = r.end;
        }
        result.push_str(&text[previous..]);
        if result == text {
            return Err(error("edit would not change the document"));
        }
        Ok(EditPlan {
            authorization,
            edits: changed,
        })
    }
}
