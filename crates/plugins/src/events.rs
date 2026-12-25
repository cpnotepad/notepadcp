// SPDX-License-Identifier: MIT
//! Session-only metadata event subscriptions. Bounded counts and an optional
//! category-only history are available only via a foreground report command.
use super::{error, PluginError, PluginManager};
use serde::Deserialize;
use std::{
    collections::{BTreeMap, BTreeSet, VecDeque},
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
    DocumentSelectionChanged,
    DocumentLanguageChanged,
    DocumentDirtyChanged,
    DocumentReadOnlyChanged,
}
impl DocumentEvent {
    const ALL: [Self; 10] = [
        Self::DocumentNew,
        Self::DocumentOpened,
        Self::DocumentActivated,
        Self::DocumentSaved,
        Self::DocumentChanged,
        Self::DocumentClosed,
        Self::DocumentSelectionChanged,
        Self::DocumentLanguageChanged,
        Self::DocumentDirtyChanged,
        Self::DocumentReadOnlyChanged,
    ];
    fn key(self) -> &'static str {
        match self {
            Self::DocumentNew => "document_new",
            Self::DocumentOpened => "document_opened",
            Self::DocumentActivated => "document_activated",
            Self::DocumentSaved => "document_saved",
            Self::DocumentChanged => "document_changed",
            Self::DocumentClosed => "document_closed",
            Self::DocumentSelectionChanged => "document_selection_changed",
            Self::DocumentLanguageChanged => "document_language_changed",
            Self::DocumentDirtyChanged => "document_dirty_changed",
            Self::DocumentReadOnlyChanged => "document_read_only_changed",
        }
    }
}

pub(super) fn validate(events: &[DocumentEvent]) -> Result<(), PluginError> {
    if events.len() > DocumentEvent::ALL.len()
        || events.iter().collect::<BTreeSet<_>>().len() != events.len()
    {
        return Err(error("event subscriptions must be unique"));
    }
    Ok(())
}
#[derive(Default)]
pub(super) struct EventGrants(BTreeMap<String, Grant>);
const MAX_HISTORY: usize = 64;
struct Grant {
    fingerprint: String,
    counts: BTreeMap<DocumentEvent, u32>,
    latest: Option<DocumentEvent>,
    // Allocate and record history only when the exact manifest declares a history report.
    history: Option<VecDeque<DocumentEvent>>,
    dropped: u32,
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
                history: entry
                    .manifest
                    .commands
                    .iter()
                    .any(|c| c.event_history())
                    .then(VecDeque::new),
                dropped: 0,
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
    /// Event observers can avoid computing expensive editor state unless a
    /// currently granted package subscribes to that category.
    pub fn observes_event(&self, event: DocumentEvent) -> bool {
        self.event_grants
            .0
            .iter()
            .any(|(id, g)| self.events_granted(id) && g.counts.contains_key(&event))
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
                if let Some(history) = &mut grant.history {
                    if history.len() == MAX_HISTORY {
                        history.pop_front();
                        grant.dropped = grant.dropped.saturating_add(1);
                    }
                    history.push_back(event);
                }
            }
        }
    }
    /// Description used by the foreground grant control. Old packages only
    /// receive counts; the new history capability is an exact declared action.
    pub fn records_event_history(&self, plugin: &str) -> bool {
        self.plugins
            .get(plugin)
            .is_some_and(|entry| entry.manifest.commands.iter().any(|c| c.event_history()))
    }
    pub(super) fn event_history_report(&self, plugin: &str) -> Result<String, PluginError> {
        if !self.events_granted(plugin) {
            return Err(error(
                "Lifecycle metadata permission is off; explicitly allow it for this session",
            ));
        }
        let grant = &self.event_grants.0[plugin];
        let history = grant
            .history
            .as_ref()
            .ok_or_else(|| error("This manifest has no lifecycle history report"))?;
        let counts: BTreeMap<_, _> = grant.counts.iter().map(|(e, n)| (e.key(), *n)).collect();
        let sequence: Vec<_> = history.iter().map(|e| e.key()).collect();
        serde_json::to_string_pretty(&serde_json::json!({
            "format": "notepadcp-lifecycle-history",
            "counts": counts,
            "recent": sequence,
            "discarded": grant.dropped,
        }))
        .map_err(|_| error("Cannot serialize lifecycle metadata"))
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
    #[test]
    fn declared_history_is_bounded_ordered_isolated_and_revocable() {
        let dir = tempfile::tempdir().unwrap();
        let mut mgr = PluginManager::new();
        let old = install(&mut mgr, dir.path(), "counter-old");
        let path = dir.path().join("history.json");
        std::fs::write(&path,r#"{"format":"notepadcp-plugin","id":"counter-history","name":"Event history","version":"1.0.0","permissions":["commands","events"],"events":["document_selection_changed","document_language_changed","document_dirty_changed"],"commands":[{"id":"counter-history.report","name":"History","output":"new_document","action":{"op":"report_event_history"}}]}"#).unwrap();
        let id = mgr.install(&path, &dir.path().join("installed")).unwrap();
        let fp = mgr.plugins().find(|p| p.id == id).unwrap().fingerprint;
        let old_fp = mgr.plugins().find(|p| p.id == old).unwrap().fingerprint;
        assert!(!mgr.observes_event(DocumentEvent::DocumentSelectionChanged));
        mgr.record_event(DocumentEvent::DocumentSelectionChanged);
        assert!(mgr.run_command("counter-history.report", "").is_err());
        assert!(mgr.grant_events(&old, &old_fp));
        assert!(mgr.grant_events(&id, &fp));
        assert!(!mgr.records_event_history(&old));
        assert!(mgr.records_event_history(&id));
        assert!(mgr.observes_event(DocumentEvent::DocumentSelectionChanged));
        for _ in 0..66 {
            mgr.record_event(DocumentEvent::DocumentSelectionChanged);
        }
        mgr.record_event(DocumentEvent::DocumentLanguageChanged);
        mgr.record_event(DocumentEvent::DocumentOpened); // not subscribed
        mgr.record_event(DocumentEvent::DocumentDirtyChanged);
        let raw = mgr
            .run_command("counter-history.report", "private payload")
            .unwrap();
        let v: serde_json::Value = serde_json::from_str(&raw).unwrap();
        assert_eq!(v["discarded"], 4);
        assert_eq!(v["recent"].as_array().unwrap().len(), MAX_HISTORY);
        assert_eq!(v["recent"][62], "document_language_changed");
        assert_eq!(v["recent"][63], "document_dirty_changed");
        assert_eq!(v["counts"]["document_selection_changed"], 66);
        assert!(v["counts"].get("document_opened").is_none());
        assert!(!raw.contains("private payload"));
        assert!(mgr.event_history_report(&old).is_err());
        assert!(mgr
            .run_command("counter-old.report", "")
            .unwrap()
            .contains("document_opened: 1"));
        mgr.revoke_events(&id);
        assert!(mgr.run_command("counter-history.report", "").is_err());
        assert!(!mgr.observes_event(DocumentEvent::DocumentSelectionChanged));
        assert!(mgr.grant_events(&id, &fp));
        let v: serde_json::Value =
            serde_json::from_str(&mgr.run_command("counter-history.report", "").unwrap()).unwrap();
        assert!(v["recent"].as_array().unwrap().is_empty());
        assert_eq!(v["discarded"], 0);
        mgr.set_enabled(&id, false);
        mgr.set_enabled(&id, true);
        assert!(mgr.run_command("counter-history.report", "").is_err());
    }

    #[test]
    fn history_action_requires_subscriptions_and_new_document_output() {
        let template = serde_json::json!({"format":"notepadcp-plugin","id":"bad-history","name":"History","version":"1","permissions":["commands","events"],"events":["document_read_only_changed"],"commands":[{"id":"bad-history.report","name":"Report","output":"new_document","action":{"op":"report_event_history"}}]});
        let mut rejected = template.clone();
        rejected["commands"][0]["output"] = serde_json::json!("status");
        assert!(crate::Manifest::parse(&serde_json::to_vec(&rejected).unwrap()).is_err());
        rejected = template.clone();
        rejected["events"] =
            serde_json::json!(["document_read_only_changed", "document_read_only_changed"]);
        assert!(crate::Manifest::parse(&serde_json::to_vec(&rejected).unwrap()).is_err());
        rejected = template;
        rejected["events"] = serde_json::json!([]);
        rejected["permissions"] = serde_json::json!(["commands"]);
        assert!(crate::Manifest::parse(&serde_json::to_vec(&rejected).unwrap()).is_err());
    }
}
