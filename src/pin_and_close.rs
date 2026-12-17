//! Stable tab pinning and common close scopes, shared by menus and the save-confirmation flow.
use crate::{app::Editor, files::Flow};
use std::collections::VecDeque;

impl Editor {
    pub(crate) fn over_tab_pin(at: f32, left: f32) -> bool {
        (left + 5.0..left + 24.0).contains(&at)
    }
    pub(crate) fn toggle_tab_pin(&mut self, index: usize) {
        if let Some(t) = self.tabs.get_mut(index) {
            t.pinned = !t.pinned;
            self.group_pinned_tabs();
            self.changed_settings = true;
        }
    }
    pub(crate) fn group_pinned_tabs(&mut self) {
        if self.tabs.is_empty() {
            return;
        }
        let active = self.tab().id;
        let secondary = self.secondary.and_then(|i| self.tabs.get(i)).map(|t| t.id);
        self.tabs.sort_by_key(|t| !t.pinned);
        self.current = self.tabs.iter().position(|t| t.id == active).unwrap_or(0);
        self.secondary = secondary.and_then(|id| self.tabs.iter().position(|t| t.id == id));
        self.tab_strip.revealed = None;
        self.group_tab_pins();
    }
    fn in_flow(&self, flow: Flow, index: usize) -> bool {
        let t = &self.tabs[index];
        let active = self.current;
        // A directional close affects only this group. A cloned sibling
        // stays protected until bulk close transactions support view targets.
        if matches!(flow, Flow::CloseLeft | Flow::CloseRight)
            && let Some(groups) = &self.pane_groups
        {
            let side = usize::from(self.right);
            if groups[1 - side].ids.contains(&t.id) {
                return false;
            }
            let pos = groups[side].ids.iter().position(|&id| id == t.id);
            let current = groups[side].ids.iter().position(|&id| id == self.tab().id);
            return pos.zip(current).is_some_and(|(pos, current)| {
                if flow == Flow::CloseLeft {
                    pos < current
                } else {
                    pos > current
                }
            });
        }
        match flow {
            Flow::Idle | Flow::CloseSelection => false,
            Flow::Exit => true,
            Flow::SaveAll => t.dirty(),
            _ if !self.can_close_tab(index) => false,
            Flow::Close => index == active,
            Flow::CloseAll => true,
            Flow::CloseOthers => index != active,
            Flow::CloseButPinned => !t.pinned,
            Flow::CloseLeft => index < active && self.secondary != Some(index),
            Flow::CloseRight => index > active && self.secondary != Some(index),
            Flow::CloseUnchanged => !t.dirty(),
        }
    }
    pub(crate) fn flow_ids(&self, flow: Flow) -> VecDeque<u64> {
        self.tabs
            .iter()
            .enumerate()
            .filter(|(i, _)| self.in_flow(flow, *i))
            .map(|(_, t)| t.id)
            .collect()
    }
    pub(crate) fn has_flow_targets(&self, flow: Flow) -> bool {
        (0..self.tabs.len()).any(|i| self.in_flow(flow, i))
    }
}
