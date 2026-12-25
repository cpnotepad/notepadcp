// SPDX-License-Identifier: MIT
//! Internal, transient observation of tab lifecycle metadata. The plugin
//! manager sees only enum variants, never identifiers, text or revisions.
use crate::app::Editor;
use notepadcp_plugins::DocumentEvent as Event;
use std::{
    collections::BTreeMap,
    hash::{Hash, Hasher},
};

#[derive(PartialEq, Eq)]
struct TabObservation {
    epoch: u64,
    language: Option<String>,
    dirty: Option<bool>,
    read_only: Option<bool>,
    selection: Option<u64>,
}
fn changed<T: PartialEq>(a: &Option<T>, b: &Option<T>) -> bool {
    matches!((a,b),(Some(a),Some(b)) if a != b)
}
fn selection_marker(t: &crate::app::Tab) -> u64 {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    t.doc.anchor().hash(&mut h);
    t.doc.cursor().hash(&mut h);
    if t.multi.active(&t.doc) {
        for span in &t.multi.spans {
            span.range.hash(&mut h);
            span.pad.hash(&mut h);
        }
    }
    h.finish()
}

#[derive(Default)]
pub struct PluginEvents {
    previous: Option<(BTreeMap<u64, TabObservation>, Option<u64>)>,
}
impl Editor {
    pub fn observe_plugin_events(&mut self) {
        if !self.plugins.has_event_grants() {
            self.plugin_events.previous = None;
            return;
        }
        let track_lang = self.plugins.observes_event(Event::DocumentLanguageChanged);
        let track_dirty = self.plugins.observes_event(Event::DocumentDirtyChanged);
        let track_read_only = self.plugins.observes_event(Event::DocumentReadOnlyChanged);
        let track_selection = self.plugins.observes_event(Event::DocumentSelectionChanged);
        let active = (!self.tab().event_report).then(|| self.tab().id);
        let current = self
            .tabs
            .iter()
            .filter(|t| !t.event_report)
            .map(|t| {
                (
                    t.id,
                    TabObservation {
                        epoch: t.doc.content_epoch(),
                        language: track_lang.then(|| t.lang(&self.plugins).to_owned()),
                        dirty: track_dirty.then(|| t.dirty()),
                        read_only: track_read_only.then_some(t.read_only),
                        selection: (track_selection && Some(t.id) == active)
                            .then(|| selection_marker(t)),
                    },
                )
            })
            .collect::<BTreeMap<_, _>>();
        if let Some((before, old_active)) = self.plugin_events.previous.take() {
            for tab in self.tabs.iter().filter(|t| !t.event_report) {
                match before.get(&tab.id) {
                    None => self.plugins.record_event(if tab.doc.path().is_some() {
                        Event::DocumentOpened
                    } else {
                        Event::DocumentNew
                    }),
                    Some(previous) => {
                        let now = &current[&tab.id];
                        if previous.epoch != now.epoch {
                            self.plugins.record_event(Event::DocumentChanged);
                        }
                        if changed(&previous.language, &now.language) {
                            self.plugins.record_event(Event::DocumentLanguageChanged);
                        }
                        if changed(&previous.dirty, &now.dirty) {
                            self.plugins.record_event(Event::DocumentDirtyChanged);
                        }
                        if changed(&previous.read_only, &now.read_only) {
                            self.plugins.record_event(Event::DocumentReadOnlyChanged);
                        }
                        if changed(&previous.selection, &now.selection) {
                            self.plugins.record_event(Event::DocumentSelectionChanged);
                        }
                    }
                }
            }
            for id in before.keys().filter(|id| !current.contains_key(id)) {
                // An exempt report is never counted even if it already existed
                // before the marker was applied.
                if !self.tabs.iter().any(|t| t.id == *id && t.event_report) {
                    self.plugins.record_event(Event::DocumentClosed);
                }
            }
            if active.is_some() && active != old_active {
                self.plugins.record_event(Event::DocumentActivated);
            }
        }
        self.plugin_events.previous = Some((current, active));
    }
    pub fn record_plugin_save(&mut self) {
        if self.plugins.has_event_grants() && !self.tab().event_report {
            self.observe_plugin_events();
            self.plugins.record_event(Event::DocumentSaved);
        }
    }
    pub fn try_event_report(&mut self, id: &str) -> bool {
        if !self.plugins.is_event_report_command(id) {
            return false;
        }
        self.observe_plugin_events();
        // Deliberately never pass any selection or document content.
        match self.plugins.run_command(id, "") {
            Ok(report) => {
                self.new_tab();
                self.tab_mut().event_report = true;
                if let Err(e) = self.doc_mut().replace_range(0..0, &report) {
                    self.notify(e.to_string());
                }
                self.tab_mut().reveal();
            }
            Err(e) => self.notify(e.to_string()),
        }
        true
    }
    pub fn plugin_event_permissions_menu(&mut self, ui: &mut cpui::Ui<'_>) {
        let candidates = self.plugins.event_candidates();
        if candidates.is_empty() {
            return;
        }
        ui.submenu(self.tr(
            "生命周期事件权限（仅本次运行）",
            "Lifecycle metadata permission (session only)",
        ))
        .children(|ui| {
            for (id, name, fingerprint, granted) in candidates {
                ui.key(&id, |ui| {
                    let captures_history = self.plugins.records_event_history(&id);
                    let label = if granted {
                        format!(
                            "{}: {name}",
                            self.tr("撤销事件权限", "Revoke event metadata")
                        )
                    } else {
                        let scope = if captures_history {
                            self.tr(
                                "允许计数和最近 64 项事件类别（不含正文或路径）",
                                "Allow counts and last 64 event categories (no contents or paths)",
                            )
                        } else {
                            self.tr(
                                "允许事件计数（不含正文或路径）",
                                "Allow event counts (no contents or paths)",
                            )
                        };
                        format!("{scope}: {name}")
                    };
                    if ui.menu_item(label).clicked() {
                        if granted {
                            self.plugins.revoke_events(&id);
                            self.observe_plugin_events();
                        } else {
                            // Reconcile prior grants before creating a fresh
                            // grant, never deliver pre-consent changes.
                            self.observe_plugin_events();
                            if self.plugins.grant_events(&id, &fingerprint) {
                                self.observe_plugin_events();
                            }
                        }
                    }
                });
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn actual_editor_events_require_consent_and_report_is_not_observed() {
        let root = tempfile::tempdir().unwrap();
        let mut app = Editor::open(root.path().join("config"), true, vec![]);
        let manifest = root.path().join("counter.json");
        std::fs::write(&manifest, r#"{"format":"notepadcp-plugin","id":"lifecycle-counter","name":"Lifecycle counter","version":"1","permissions":["commands","events"],"events":["document_new","document_opened","document_activated","document_saved","document_changed","document_closed"],"commands":[{"id":"lifecycle-counter.report","name":"Show report","output":"new_document","action":{"op":"report_event_summary"}}]}"#).unwrap();
        app.plugins
            .install(&manifest, &root.path().join("installed"))
            .unwrap();
        let fingerprint = app
            .plugins
            .plugins()
            .find(|p| p.id == "lifecycle-counter")
            .unwrap()
            .fingerprint;
        app.observe_plugin_events();
        assert!(
            app.plugins
                .run_command("lifecycle-counter.report", "")
                .is_err()
        );
        assert!(app.plugins.grant_events("lifecycle-counter", &fingerprint));
        app.observe_plugin_events();
        app.new_tab();
        app.observe_plugin_events();
        app.doc_mut().replace_range(0..0, "private").unwrap();
        app.doc_mut().replace_range(7..7, " text").unwrap();
        app.observe_plugin_events();
        let path = root.path().join("secret.txt");
        std::fs::write(&path, "private").unwrap();
        assert!(app.open_path(&path));
        app.observe_plugin_events();
        app.record_plugin_save();
        let report = app
            .plugins
            .run_command("lifecycle-counter.report", "SECRET")
            .unwrap();
        assert!(report.contains("document_new: 1"));
        assert!(report.contains("document_opened: 1"));
        assert!(report.contains("document_changed: 1"));
        assert!(report.contains("document_saved: 1"));
        assert!(
            !report.contains("SECRET")
                && !report.contains("secret.txt")
                && !report.contains("private")
        );
        let text = app.doc().text().to_owned();
        let id = app.tab().id;
        app.plugin_command("lifecycle-counter.report");
        app.observe_plugin_events();
        assert!(app.tab().event_report);
        assert!(app.doc().text().contains("document_opened: 1"));
        assert_eq!(
            app.tabs.iter().find(|t| t.id == id).unwrap().doc.text(),
            text
        );
        assert_eq!(
            app.plugins
                .run_command("lifecycle-counter.report", "")
                .unwrap(),
            report
        );
    }
    #[test]
    fn actual_editor_explicit_history_reports_changes_without_state_or_recursion() {
        let root = tempfile::tempdir().unwrap();
        let mut app = Editor::open(root.path().join("config"), true, vec![]);
        let manifest = root.path().join("history.json");
        std::fs::write(&manifest,r#"{"format":"notepadcp-plugin","id":"history-demo","name":"History","version":"1.0","permissions":["commands","events"],"events":["document_selection_changed","document_language_changed","document_dirty_changed","document_read_only_changed","document_new","document_changed"],"commands":[{"id":"history-demo.report","name":"Report","output":"new_document","action":{"op":"report_event_history"}}]}"#).unwrap();
        app.plugins
            .install(&manifest, &root.path().join("installed"))
            .unwrap();
        let fp = app
            .plugins
            .plugins()
            .find(|p| p.id == "history-demo")
            .unwrap()
            .fingerprint;
        app.doc_mut()
            .replace_range(0..0, "pre-consent text")
            .unwrap();
        app.observe_plugin_events();
        assert!(app.plugins.grant_events("history-demo", &fp));
        app.observe_plugin_events();
        let src = app.tab().id;
        app.doc_mut().set_selection(0, 3).unwrap();
        app.observe_plugin_events();
        app.set_tab_language(Some("json".into()));
        app.observe_plugin_events();
        app.tab_mut().read_only = true;
        app.observe_plugin_events();
        app.tab_mut().read_only = false;
        app.observe_plugin_events();
        app.doc_mut().undo();
        app.observe_plugin_events(); // dirty→clean, content & selection
        let text = app.doc().text().to_owned();
        let v: serde_json::Value = serde_json::from_str(
            &app.plugins
                .run_command("history-demo.report", "forbidden path")
                .unwrap(),
        )
        .unwrap();
        assert_eq!(v["counts"]["document_language_changed"], 1);
        assert_eq!(v["counts"]["document_read_only_changed"], 2);
        assert_eq!(v["counts"]["document_dirty_changed"], 1);
        assert_eq!(v["counts"]["document_changed"], 1);
        assert_eq!(v["counts"]["document_new"], 0);
        assert!(v["counts"]["document_selection_changed"].as_u64().unwrap() >= 1);
        let raw = v.to_string();
        assert!(!raw.contains("pre-consent"));
        assert!(!raw.contains("forbidden path"));
        app.plugin_command("history-demo.report");
        app.observe_plugin_events();
        assert!(app.tab().event_report);
        assert_eq!(
            serde_json::from_str::<serde_json::Value>(app.doc().text()).unwrap(),
            v
        );
        assert_eq!(
            app.tabs.iter().find(|t| t.id == src).unwrap().doc.text(),
            text
        );
        assert_eq!(
            serde_json::from_str::<serde_json::Value>(
                &app.plugins.run_command("history-demo.report", "").unwrap()
            )
            .unwrap(),
            v
        );
    }
}
