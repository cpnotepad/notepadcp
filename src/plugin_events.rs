// SPDX-License-Identifier: MIT
//! Internal, transient observation of tab lifecycle metadata. The plugin
//! manager sees only the six enum variants, never identifiers or revisions.
use crate::app::Editor;
use notepadcp_plugins::DocumentEvent as Event;
use std::collections::BTreeMap;

#[derive(Default)]
pub struct PluginEvents {
    previous: Option<(BTreeMap<u64, u64>, Option<u64>)>,
}
impl Editor {
    pub fn observe_plugin_events(&mut self) {
        if !self.plugins.has_event_grants() {
            self.plugin_events.previous = None;
            return;
        }
        let current = self
            .tabs
            .iter()
            .filter(|t| !t.event_report)
            .map(|t| (t.id, t.doc.content_epoch()))
            .collect::<BTreeMap<_, _>>();
        let active = (!self.tab().event_report).then(|| self.tab().id);
        if let Some((before, old_active)) = self.plugin_events.previous.take() {
            for tab in self.tabs.iter().filter(|t| !t.event_report) {
                match before.get(&tab.id) {
                    None => self.plugins.record_event(if tab.doc.path().is_some() {
                        Event::DocumentOpened
                    } else {
                        Event::DocumentNew
                    }),
                    Some(&revision) if revision != tab.doc.content_epoch() => {
                        self.plugins.record_event(Event::DocumentChanged)
                    }
                    _ => {}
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
                    let label = if granted {
                        format!("{}: {name}", self.tr("撤销事件计数", "Revoke event counts"))
                    } else {
                        format!(
                            "{}: {name}",
                            self.tr(
                                "允许事件计数（不含正文或路径）",
                                "Allow event counts (no contents or paths)"
                            )
                        )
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
}
