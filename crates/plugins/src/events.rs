// SPDX-License-Identifier: MIT
//! Session-only metadata event subscriptions. No plugin code is invoked by a
//! notification: a bounded counter snapshot can only be read by its own
//! explicitly selected report command.
use super::{error, PluginError, PluginManager};
use serde::Deserialize;
use std::{
    collections::{BTreeMap, BTreeSet},
    fmt::Write,
};

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Ord, PartialOrd)]
#[serde(rename_all = "snake_case")]
pub enum DocumentEvent {
    DocumentNew,
    DocumentOpened,
    DocumentActivated,
    DocumentSaved,
    DocumentChanged,
    DocumentClosed,
}
impl DocumentEvent {
    const ALL: [Self; 6] = [
        Self::DocumentNew,
        Self::DocumentOpened,
        Self::DocumentActivated,
        Self::DocumentSaved,
        Self::DocumentChanged,
        Self::DocumentClosed,
    ];
    fn key(self) -> &'static str {
        match self {
            Self::DocumentNew => "document_new",
            Self::DocumentOpened => "document_opened",
            Self::DocumentActivated => "document_activated",
            Self::DocumentSaved => "document_saved",
            Self::DocumentChanged => "document_changed",
            Self::DocumentClosed => "document_closed",
        }
    }
}

pub(super) fn validate(events: &[DocumentEvent]) -> Result<(), PluginError> {
    if events.len() > 6 || events.iter().collect::<BTreeSet<_>>().len() != events.len() {
        return Err(error("event subscriptions must be unique"));
    }
    Ok(())
}
#[derive(Default)]
pub(super) struct EventGrants(BTreeMap<String, Grant>);
struct Grant {
    fingerprint: String,
    counts: BTreeMap<DocumentEvent, u32>,
    latest: Option<DocumentEvent>,
}
impl PluginManager {
    /// Only the explicit UI permission control calls this. Never infer consent
    /// from manifest, install, enable, settings import, or prior process data.
    pub fn grant_events(&mut self, plugin: &str, fingerprint: &str) -> bool {
        let Some(entry) = self.plugins.get(plugin) else {
            return false;
        };
        if entry.file.is_none()
            || !entry.enabled
            || !entry.approved
            || entry.fingerprint != fingerprint
            || entry.manifest.events.is_empty()
        {
            return false;
        }
        self.event_grants
            .0
            .entry(plugin.into())
            .or_insert_with(|| Grant {
                fingerprint: fingerprint.into(),
                counts: entry.manifest.events.iter().map(|&e| (e, 0)).collect(),
                latest: None,
            });
        true
    }
    pub fn revoke_events(&mut self, plugin: &str) {
        self.event_grants.0.remove(plugin);
    }
    pub fn events_granted(&self, plugin: &str) -> bool {
        self.event_grants.0.get(plugin).is_some_and(|grant| {
            self.plugins.get(plugin).is_some_and(|entry| {
                entry.enabled
                    && entry.approved
                    && entry.fingerprint == grant.fingerprint
                    && entry.file.is_some()
            })
        })
    }
    pub fn has_event_grants(&self) -> bool {
        self.event_grants.0.keys().any(|id| self.events_granted(id))
    }
    pub fn is_event_report_command(&self, id: &str) -> bool {
        self.plugins.values().any(|entry| {
            entry.enabled
                && entry.approved
                && entry
                    .manifest
                    .commands
                    .iter()
                    .any(|cmd| cmd.id == id && cmd.event_report())
        })
    }
    pub fn event_candidates(&self) -> Vec<(String, String, String, bool)> {
        self.plugins
            .values()
            .filter(|e| {
                e.file.is_some() && e.enabled && e.approved && !e.manifest.events.is_empty()
            })
            .map(|e| {
                (
                    e.manifest.id.clone(),
                    e.manifest.name.clone(),
                    e.fingerprint.clone(),
                    self.events_granted(&e.manifest.id),
                )
            })
            .collect()
    }
    /// No content, paths, document identifiers or timestamps are accepted.
    pub fn record_event(&mut self, event: DocumentEvent) {
        let plugins = &self.plugins;
        self.event_grants.0.retain(|id, g| {
            plugins.get(id).is_some_and(|e| {
                e.enabled && e.approved && e.fingerprint == g.fingerprint && e.file.is_some()
            })
        });
        for grant in self.event_grants.0.values_mut() {
            if let Some(count) = grant.counts.get_mut(&event) {
                *count = count.saturating_add(1);
                grant.latest = Some(event);
            }
        }
    }
    pub(super) fn event_report(&self, plugin: &str) -> Result<String, PluginError> {
        if !self.events_granted(plugin) {
            return Err(error(
                "Lifecycle metadata permission is off; explicitly allow it for this session",
            ));
        }
        let grant = &self.event_grants.0[plugin];
        let mut report = String::from("Lifecycle metadata (this session only)\n");
        for event in DocumentEvent::ALL {
            if let Some(count) = grant.counts.get(&event) {
                let _ = writeln!(report, "{}: {count}", event.key());
            }
        }
        let _ = writeln!(
            report,
            "latest: {}",
            grant.latest.map_or("none", DocumentEvent::key)
        );
        Ok(report)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn install(manager: &mut PluginManager, dir: &std::path::Path, name: &str) -> String {
        let path = dir.join(format!("{name}.json"));
        let bytes = format!(
            r#"{{"format":"notepadcp-plugin","id":"{name}","name":"Event counter","version":"1.0.0","permissions":["commands","events"],"events":["document_opened","document_changed"],"commands":[{{"id":"{name}.report","name":"Report","output":"new_document","action":{{"op":"report_event_summary"}}}}]}}"#
        );
        std::fs::write(&path, bytes).unwrap();
        manager.install(&path, &dir.join("installed")).unwrap()
    }
    #[test]
    fn grant_is_explicit_isolated_and_revoked_on_disable_or_restart() {
        let dir = tempfile::tempdir().unwrap();
        let mut mgr = PluginManager::new();
        let a = install(&mut mgr, dir.path(), "counter-a");
        let b = install(&mut mgr, dir.path(), "counter-b");
        let fp = mgr.plugins().find(|p| p.id == a).unwrap().fingerprint;
        mgr.record_event(DocumentEvent::DocumentOpened);
        assert!(mgr.run_command("counter-a.report", "private text").is_err());
        assert!(!mgr.grant_events(&a, "incorrect"));
        assert!(mgr.grant_events(&a, &fp));
        mgr.record_event(DocumentEvent::DocumentOpened);
        mgr.record_event(DocumentEvent::DocumentSaved);
        let r = mgr.run_command("counter-a.report", "private text").unwrap();
        assert!(r.contains("document_opened: 1"));
        assert!(r.contains("document_changed: 0"));
        assert!(!r.contains("private text") && !r.contains("document_saved"));
        assert!(mgr.run_command("counter-b.report", "").is_err());
        assert!(!mgr.events_granted(&b));
        mgr.set_enabled(&a, false);
        mgr.set_enabled(&a, true);
        assert!(!mgr.events_granted(&a));
        assert!(mgr.grant_events(&a, &fp));
        assert!(mgr
            .run_command("counter-a.report", "")
            .unwrap()
            .contains("document_opened: 0"));
        let mut restarted = PluginManager::new();
        assert!(restarted.load_dir(&dir.path().join("installed")).is_empty());
        assert!(restarted.run_command("counter-a.report", "").is_err());
        mgr.revoke_events(&a);
        assert!(!mgr.events_granted(&a));
    }
}
