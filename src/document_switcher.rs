// SPDX-License-Identifier: MIT
//! Focus-only document navigation, using stable document/view identities.
use crate::{app::Editor, files::Flow, menu::Cmd};
use cpui::{Color, Key, Place, Shortcut, Ui};
use std::collections::{BTreeMap, BTreeSet, VecDeque};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Target {
    pub(crate) id: u64,
    pane: Option<usize>,
}

struct Cycle {
    entries: Vec<Target>,
    selected: usize,
    first_visible: usize,
}
impl Cycle {
    fn step(&mut self, forward: bool) {
        self.selected = if forward {
            (self.selected + 1) % self.entries.len()
        } else {
            (self.selected + self.entries.len() - 1) % self.entries.len()
        };
    }
    fn visible(&mut self, limit: usize) -> std::ops::Range<usize> {
        let count = self.entries.len();
        let rows = count.min(limit);
        let first = self.first_visible.min(count.saturating_sub(rows));
        self.first_visible = if self.selected < first {
            self.selected
        } else if self.selected >= first + rows {
            self.selected + 1 - rows
        } else {
            first
        };
        self.first_visible..self.first_visible + rows
    }
}

#[derive(Default)]
pub(crate) struct Switcher {
    recent: VecDeque<Target>,
    cycle: Option<Cycle>,
    handled_this_frame: bool,
}
impl Switcher {
    pub(crate) fn blocks_editor(&self) -> bool {
        self.cycle.is_some() || self.handled_this_frame
    }
    #[cfg(test)]
    pub(crate) fn preview_id(&self) -> Option<u64> {
        self.cycle.as_ref().map(|c| c.entries[c.selected].id)
    }
    fn observe(&mut self, target: Target) {
        if self.recent.front() == Some(&target) {
            return;
        }
        self.recent.retain(|t| *t != target);
        self.recent.push_front(target);
        self.recent.truncate(256);
    }
}

impl Editor {
    fn selected_switcher_target(&self) -> Target {
        Target {
            id: self.tab().id,
            pane: self
                .pane_groups
                .is_some()
                .then_some(usize::from(self.right)),
        }
    }

    fn documents_in_switcher_order(&self) -> Vec<Target> {
        match &self.pane_groups {
            Some(groups) => {
                let active = usize::from(self.right);
                [active, 1 - active]
                    .into_iter()
                    .flat_map(|pane| {
                        groups[pane].ids.iter().map(move |&id| Target {
                            id,
                            pane: Some(pane),
                        })
                    })
                    .collect()
            }
            None => self
                .tabs
                .iter()
                .map(|tab| Target {
                    id: tab.id,
                    pane: None,
                })
                .collect(),
        }
    }

    pub(crate) fn has_switchable_documents(&self) -> bool {
        self.tabs.len() > 1 || self.clone_visible()
    }

    pub(crate) fn reset_document_switcher(&mut self) {
        self.document_switcher.cycle = None;
        self.document_switcher.handled_this_frame = false;
    }

    fn mru_switching(&self) -> bool {
        self.prefs.document_switcher_enabled && self.prefs.document_switcher_mru
    }

    fn switcher_entries(&self) -> Vec<Target> {
        let mut candidates = self.documents_in_switcher_order();
        if self.mru_switching() {
            let history = &self.document_switcher.recent;
            let mut views = BTreeMap::<u64, usize>::new();
            for row in &candidates {
                *views.entry(row.id).or_default() += 1;
            }
            // A single document keeps its history when moved between panes.
            // Separate clones are distinct targets, not equivalent to their sibling.
            candidates.sort_by_key(|candidate| {
                history
                    .iter()
                    .position(|old| {
                        old == candidate || (old.id == candidate.id && views[&candidate.id] == 1)
                    })
                    .unwrap_or(history.len())
            });
        }
        candidates
    }

    fn begin_document_switch(&mut self, forward: bool) -> Option<Cycle> {
        let active = self.selected_switcher_target();
        self.document_switcher.observe(active);
        let entries = self.switcher_entries();
        if entries.len() < 2 {
            return None;
        }
        let selected = entries.iter().position(|row| row == &active).unwrap_or(0);
        let mut cycle = Cycle {
            entries,
            selected,
            first_visible: 0,
        };
        cycle.step(forward);
        Some(cycle)
    }

    pub(crate) fn activate_switcher_target(&mut self, target: Target) {
        if let Some(index) = self.document_index(target.id) {
            if let Some(pane) = target.pane {
                self.activate_in_pane(index, pane);
            } else {
                self.activate(index);
            }
            let active = self.selected_switcher_target();
            self.document_switcher.observe(active);
            self.editor_focus();
        }
    }

    pub(crate) fn switch_document_immediately(&mut self, forward: bool) {
        if let Some(cycle) = self.begin_document_switch(forward) {
            self.activate_switcher_target(cycle.entries[cycle.selected]);
        }
    }

    /// Compute the fallback before IDs are removed; never use an old tab index.
    pub(crate) fn document_after_close(&self, closed: &BTreeSet<u64>) -> Option<Target> {
        if self.mru_switching() {
            self.switcher_entries()
                .into_iter()
                .find(|t| !closed.contains(&t.id))
        } else {
            let active = self.selected_switcher_target();
            let rows = self.documents_in_switcher_order();
            let at = rows.iter().position(|r| *r == active)?;
            rows[at + 1..]
                .iter()
                .chain(rows[..at].iter().rev())
                .filter(|t| t.pane == active.pane)
                .chain(&rows)
                .copied()
                .find(|t| !closed.contains(&t.id))
        }
    }

    pub(crate) fn document_switcher_input(&mut self, ui: &mut Ui<'_>) -> bool {
        self.document_switcher.handled_this_frame = false;
        if !ui.window_focused() || self.flow != Flow::Idle {
            let was_open = self.document_switcher.cycle.take().is_some();
            self.document_switcher.handled_this_frame = was_open;
            if was_open {
                self.editor_focus();
            }
            return true;
        }
        let active = self.selected_switcher_target();
        self.document_switcher.observe(active);
        let next = self.binding(Cmd::Next);
        let previous = self.binding(Cmd::Previous);
        let direction = ui.input().shortcuts.iter().rev().find_map(|&s| {
            if Some(s) == next {
                Some(true)
            } else if Some(s) == previous {
                Some(false)
            } else {
                None
            }
        });
        let control_w =
            Shortcut::parse("ctrl-w").is_some_and(|s| ui.input().shortcuts.contains(&s));
        if let Some(mut pending) = self.document_switcher.cycle.take() {
            self.document_switcher.handled_this_frame = true;
            if ui.take_key(Key::Escape) || control_w || !self.prefs.document_switcher_enabled {
                self.editor_focus();
                return true;
            }
            if let Some(forward) = direction {
                ui.take_key(Key::Tab);
                pending.step(forward);
            } else if ui.take_key(Key::Down) {
                pending.step(true);
            } else if ui.take_key(Key::Up) {
                pending.step(false);
            }
            if ui.take_key(Key::Enter) || !control_held(ui) {
                self.activate_switcher_target(pending.entries[pending.selected]);
            } else {
                self.document_switcher.cycle = Some(pending);
                refresh_control_state(ui);
            }
            return true;
        }

        let Some(forward) = direction else {
            return false;
        };
        // Winit can report both a named key and its shortcut. Do not let a
        // second interpretation indent a document or advance another tab.
        ui.take_key(Key::Tab);
        self.document_switcher.handled_this_frame = true;
        if let Some(cycle) = self.begin_document_switch(forward) {
            if self.prefs.document_switcher_enabled && control_held(ui) {
                self.completion = None;
                ui.clear_focus();
                self.document_switcher.cycle = Some(cycle);
                refresh_control_state(ui);
            } else {
                self.activate_switcher_target(cycle.entries[cycle.selected]);
            }
        }
        true
    }

    pub(crate) fn document_switcher_view(&mut self, ui: &mut Ui<'_>) {
        let (width, height) = ui.window_size();
        let max_rows = (((height - 130.) / 26.) as usize).clamp(3, 10);
        let Some(cycle) = &mut self.document_switcher.cycle else {
            return;
        };
        let rows = cycle.visible(max_rows);
        let total = cycle.entries.len();
        let selected = cycle.selected;
        let targets = cycle.entries[rows.clone()].to_vec();
        let english = self.prefs.english;
        let dark = self.dark_now;
        let classic = !dark && self.current_family(dark).id == "classic";
        let background = if classic {
            Color::hex(0xffffdf)
        } else {
            ui.theme().surface
        };
        let shield = ui
            .overlay(Place::Fill)
            .children(|ui| ui.canvas(width, height).paint(|_| {}));
        let clicked_outside = shield.clicked() || shield.secondary_clicked();
        let widest = targets
            .iter()
            .filter_map(|t| self.document_index(t.id))
            .map(|index| self.visible_tab_name(index).chars().count())
            .max()
            .unwrap_or(0);
        let width =
            (310.0_f32.max(widest.min(52) as f32 * 8. + 44.)).min((width - 42.).clamp(280., 500.));
        let mut picked = None;
        ui.overlay(Place::Center)
            .w(width)
            .p(7)
            .gap(1)
            .rounded(if classic { 3. } else { 6. })
            .bordered()
            .shadow_md()
            .bg(background)
            .children(|ui| {
                ui.row().gap(8).items_center().px(5).py(4).children(|ui| {
                    ui.text(if english {
                        "Document Switcher"
                    } else {
                        "文档切换器"
                    })
                    .font_semibold()
                    .w_fill();
                    ui.text(format!("{} / {}", selected + 1, total))
                        .muted()
                        .text_sm();
                });
                for (offset, target) in targets.into_iter().enumerate() {
                    let Some(index) = self.document_index(target.id) else {
                        continue;
                    };
                    let tab = &self.tabs[index];
                    let name = self.visible_tab_name(index);
                    let label = match target.pane {
                        Some(pane) if tab.clone_view.is_some() => format!(
                            "{}{}  [{} {}]",
                            if tab.dirty() { "* " } else { "" },
                            name,
                            if english { "view" } else { "视图" },
                            pane + 1,
                        ),
                        _ => format!("{}{}", if tab.dirty() { "* " } else { "" }, name),
                    };
                    let mut label = label;
                    if self
                        .tabs
                        .iter()
                        .filter(|other| other.name == tab.name)
                        .nth(1)
                        .is_some()
                        && let Some(parent) = tab
                            .doc
                            .path()
                            .and_then(|p| p.parent())
                            .and_then(|p| p.file_name())
                    {
                        label.push_str("   ·   ");
                        label.push_str(&parent.to_string_lossy());
                    }
                    let mut shortened = label.chars();
                    let mut label: String = shortened.by_ref().take(52).collect();
                    if shortened.next().is_some() {
                        label.push('…');
                    }
                    let caption = self.visible_tab_caption(index);
                    ui.key((target.id, target.pane), |ui| {
                        let button = ui.button(&label).small().w_fill().aria_label(&caption);
                        let chosen = rows.start + offset == selected;
                        let button = if chosen {
                            button.primary()
                        } else {
                            button.ghost()
                        };
                        let response = button.response();
                        if chosen {
                            ui.focus(&response);
                        }
                        if response.clicked() {
                            picked = Some(target);
                        }
                    });
                }
            });
        if let Some(target) = picked {
            self.document_switcher.cycle = None;
            self.activate_switcher_target(target);
        } else if clicked_outside {
            self.document_switcher.cycle = None;
            self.editor_focus();
        }
    }
}

#[cfg(all(target_os = "macos", not(test)))]
fn control_held(_: &Ui<'_>) -> bool {
    notepadcp_platform::document_switcher_control_is_down()
}

#[cfg(any(not(target_os = "macos"), test))]
fn control_held(ui: &Ui<'_>) -> bool {
    ui.input().command
}

fn refresh_control_state(_ui: &mut Ui<'_>) {
    // CPUI redraws for Control changes under Windows/X11/Wayland; it only
    // tracks held Command under macOS. Poll Control only inside this popup.
    #[cfg(all(target_os = "macos", not(test)))]
    _ui.request_repaint_after(std::time::Duration::from_millis(32));
}
