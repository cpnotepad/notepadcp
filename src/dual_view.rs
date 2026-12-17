//! A clone is another presentation of a single document; never a second file.
use crate::{
    app::{Editor, Tab},
    multi::Multi,
    view::View,
};
use std::collections::BTreeSet;

pub struct CloneView {
    pub view: View,
    pub caret: (usize, usize, Option<usize>),
    pub folded: BTreeSet<usize>,
    pub multi: Multi,
}

impl Tab {
    pub fn present_on(&mut self, side: usize) {
        if self.view_owner != side
            && let Some(sibling) = self.clone_view.as_mut()
        {
            self.doc.exchange_view_caret(&mut sibling.caret);
            std::mem::swap(&mut self.view, &mut sibling.view);
            std::mem::swap(&mut self.folded, &mut sibling.folded);
            std::mem::swap(&mut self.multi, &mut sibling.multi);
        }
        self.view_owner = side;
    }
}

impl Editor {
    pub fn group_bars_visible(&self) -> bool {
        self.pane_groups.is_some() && self.secondary.is_some()
    }

    pub fn clone_visible(&self) -> bool {
        self.secondary == Some(self.current)
            && self
                .tabs
                .get(self.current)
                .is_some_and(|t| t.clone_view.is_some())
    }

    pub fn clone_to_other_view(&mut self) {
        self.init_pane_groups();
        let source = usize::from(self.right);
        let target = 1 - source;
        let id = self.tab().id;
        let tab = self.tab_mut();
        if tab.clone_view.is_none() {
            let mut view = View::default();
            view.x = tab.view.x;
            view.y = tab.view.y;
            tab.view_owner = source;
            tab.clone_view = Some(CloneView {
                view,
                caret: (tab.doc.anchor(), tab.doc.cursor(), None),
                folded: tab.folded.clone(),
                multi: Multi::default(),
            });
        }
        let groups = self.pane_groups.as_mut().expect("initialized groups");
        if !groups[target].ids.contains(&id) {
            groups[target].ids.push(id);
        }
        groups[target].active = Some(id);
        self.group_tab_pins();
        self.sync_pane_projection(target);
    }

    pub fn switch_editing_view(&mut self) {
        if self.pane_groups.is_some() {
            self.focus_pane(1 - usize::from(self.right));
        } else if let Some(index) = self.secondary {
            self.activate(index);
        }
    }

    pub fn close_clone_view(&mut self) -> bool {
        let id = self.tab().id;
        let side = usize::from(self.right);
        if !self.detach_clone_presentation(side, id) {
            return false;
        }
        self.sync_pane_projection(side);
        true
    }

    pub(crate) fn detach_clone_presentation(&mut self, side: usize, id: u64) -> bool {
        let other_has_document = self.pane_groups.as_ref().is_some_and(|groups| {
            groups[side].ids.contains(&id) && groups[1 - side].ids.contains(&id)
        });
        let Some(index) = self.document_index(id).filter(|_| other_has_document) else {
            return false;
        };
        self.remove_pane_member(side, id);
        self.tabs[index].present_on(1 - side);
        self.tabs[index].clone_view = None;
        self.changed_settings = true;
        true
    }

    pub fn move_to_other_view(&mut self) {
        self.init_pane_groups();
        let source = usize::from(self.right);
        let target = 1 - source;
        let id = self.tab().id;
        if self.tabs.len() == 1 && !self.clone_visible() {
            self.new_tab();
        }
        self.transfer_pane_member(id, source, target, None);
    }

    /// Move the presentation, not the underlying buffer. A destination
    /// presentation of the same document wins if a clone already exists.
    pub fn transfer_pane_member(
        &mut self,
        id: u64,
        source: usize,
        target: usize,
        before: Option<u64>,
    ) {
        let Some(groups) = &self.pane_groups else {
            return;
        };
        let Some(index) = self.document_index(id) else {
            return;
        };
        if source == target || !groups[source].ids.contains(&id) {
            return;
        }
        let pinned = self.tabs[index].pinned;
        let pinned_slot = groups[target]
            .ids
            .iter()
            .take_while(|&&id| {
                self.document_index(id)
                    .is_some_and(|index| self.tabs[index].pinned)
            })
            .count();
        let preferred = before
            .and_then(|id| groups[target].ids.iter().position(|&i| i == id))
            .unwrap_or_else(|| {
                if pinned {
                    pinned_slot
                } else {
                    groups[target].ids.len()
                }
            });
        let slot = if pinned {
            preferred.min(pinned_slot)
        } else {
            preferred.max(pinned_slot)
        };
        self.remove_pane_member(source, id);
        let groups = self.pane_groups.as_mut().expect("initialized groups");
        let already_in_target = groups[target].ids.contains(&id);
        if !already_in_target {
            groups[target].ids.insert(slot, id);
        }
        groups[target].active = Some(id);
        groups[target].strip.revealed = None;
        if already_in_target {
            self.tabs[index].present_on(target);
            self.tabs[index].clone_view = None;
        }
        self.changed_settings = true;
        self.sync_pane_projection(target);
    }
}
