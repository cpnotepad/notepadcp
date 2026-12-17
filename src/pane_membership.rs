//! Two independent tab orders referring to one stable document store.
use crate::app::Editor;

#[derive(Default)]
pub struct PaneGroup {
    pub ids: Vec<u64>,
    pub active: Option<u64>,
    pub first: usize,
    pub last_shown_active: Option<u64>,
    pub hits: Vec<(usize, f32, f32)>,
    pub hover: Option<(usize, bool)>,
}

impl PaneGroup {
    fn remove(&mut self, id: u64) {
        if let Some(index) = self.ids.iter().position(|&item| item == id) {
            self.ids.remove(index);
            if self.active == Some(id) {
                self.active = self
                    .ids
                    .get(index.min(self.ids.len().saturating_sub(1)))
                    .copied();
            }
        }
    }
}

impl Editor {
    pub fn init_pane_groups(&mut self) {
        if self.pane_groups.is_none() {
            self.pane_groups = Some([
                PaneGroup {
                    ids: self.tabs.iter().map(|tab| tab.id).collect(),
                    active: Some(self.tab().id),
                    ..Default::default()
                },
                PaneGroup::default(),
            ]);
            self.right = false;
        }
    }

    pub fn pane_members(&self, pane: usize) -> Vec<usize> {
        let Some(groups) = &self.pane_groups else {
            return (0..self.tabs.len()).collect();
        };
        groups[pane]
            .ids
            .iter()
            .filter_map(|&id| self.document_index(id))
            .collect()
    }

    pub fn displayed_in_pane(&self, pane: usize) -> Option<usize> {
        self.pane_groups.as_ref()?[pane]
            .active
            .and_then(|id| self.document_index(id))
    }

    pub fn document_index(&self, id: u64) -> Option<usize> {
        self.tabs.iter().position(|tab| tab.id == id)
    }

    pub fn activate_in_pane(&mut self, index: usize, pane: usize) {
        let Some(tab) = self.tabs.get(index) else {
            return;
        };
        let id = tab.id;
        if let Some(groups) = &mut self.pane_groups {
            if !groups[pane].ids.contains(&id) {
                return;
            }
            groups[pane].active = Some(id);
            self.sync_pane_projection(pane);
        } else {
            self.activate(index);
        }
    }

    pub fn focus_pane(&mut self, pane: usize) {
        if let Some(index) = self.displayed_in_pane(pane) {
            self.activate_in_pane(index, pane);
        }
    }

    pub fn sync_pane_projection(&mut self, preferred: usize) {
        let Some(groups) = &self.pane_groups else {
            return;
        };
        let active = groups[preferred]
            .active
            .and_then(|id| self.document_index(id));
        let passive = groups[1 - preferred]
            .active
            .and_then(|id| self.document_index(id));
        let Some(index) = active.or(passive) else {
            self.pane_groups = None;
            self.secondary = None;
            self.right = false;
            return;
        };
        let focused_side = if active.is_some() {
            preferred
        } else {
            1 - preferred
        };
        let peer = if active.is_some() { passive } else { None };
        self.tabs[index].present_on(focused_side);
        if let Some(other) = peer.filter(|&other| other != index) {
            self.tabs[other].present_on(1 - focused_side);
        }
        if self.current != index || usize::from(self.right) != focused_side {
            self.completion = None;
        }
        self.current = index;
        self.secondary = peer;
        self.right = focused_side == 1;
        self.focus_editor = true;
    }

    pub fn register_in_pane(&mut self, id: u64) {
        let pane = usize::from(self.right);
        if let Some(groups) = &mut self.pane_groups {
            groups[pane].ids.push(id);
            groups[pane].active = Some(id);
            self.sync_pane_projection(pane);
        }
    }

    pub fn prune_pane_groups(&mut self) {
        if let Some(groups) = &mut self.pane_groups {
            for group in groups {
                group
                    .ids
                    .retain(|id| self.tabs.iter().any(|tab| tab.id == *id));
                if group.active.is_none_or(|id| !group.ids.contains(&id)) {
                    group.active = group.ids.first().copied();
                }
            }
        }
        self.sync_pane_projection(usize::from(self.right));
    }

    pub fn remove_pane_member(&mut self, pane: usize, id: u64) {
        if let Some(groups) = &mut self.pane_groups {
            groups[pane].remove(id);
        }
    }

    pub fn reorder_pane_member(&mut self, pane: usize, from: u64, to: u64) {
        if let Some(groups) = &mut self.pane_groups
            && let (Some(src), Some(dst)) = (
                groups[pane].ids.iter().position(|&id| id == from),
                groups[pane].ids.iter().position(|&id| id == to),
            )
        {
            let id = groups[pane].ids.remove(src);
            groups[pane].ids.insert(dst, id);
            self.changed_settings = true;
        }
    }

    pub fn cycle_pane_tab(&mut self, forward: bool) {
        let ids = self.pane_members(usize::from(self.right));
        let Some(at) = ids.iter().position(|&index| index == self.current) else {
            return;
        };
        let index = if forward {
            (at + 1) % ids.len()
        } else {
            (at + ids.len() - 1) % ids.len()
        };
        self.activate(ids[index]);
    }

    pub fn group_tab_pins(&mut self) {
        if let Some(groups) = &mut self.pane_groups {
            for group in groups {
                group
                    .ids
                    .sort_by_key(|id| !self.tabs.iter().any(|tab| tab.id == *id && tab.pinned));
                group.last_shown_active = None;
            }
        }
    }
}
