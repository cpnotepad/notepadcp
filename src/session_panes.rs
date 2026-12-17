//! Bounded, data-only pane session metadata. Documents remain unique.
use crate::{app::Editor, dual_view::CloneView, persistence::OpenFile, view::View};
use serde::{Deserialize, Serialize};
use std::{collections::BTreeSet, path::PathBuf};

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PaneLayout {
    pub(super) focused: usize,
    pub(super) groups: [StoredPane; 2],
}

#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct StoredPane {
    pub(super) tabs: Vec<StoredViewport>,
    pub(super) active: Option<PathBuf>,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct StoredViewport {
    pub(super) path: PathBuf,
    pub(super) anchor: usize,
    pub(super) caret: usize,
    pub(super) scroll_x: f32,
    pub(super) scroll_y: f32,
}

const MAX_SCROLL: f32 = 1_000_000_000.;

impl PaneLayout {
    pub(crate) fn retain_files(&mut self, files: &[OpenFile]) {
        let paths = files.iter().map(|file| &file.path).collect::<BTreeSet<_>>();
        for group in &mut self.groups {
            group.tabs.retain(|view| paths.contains(&view.path));
            if group.active.as_ref().is_some_and(|p| !paths.contains(p)) {
                group.active = group.tabs.first().map(|view| view.path.clone());
            }
        }
        if self.groups[self.focused].tabs.is_empty() {
            self.focused = 1 - self.focused;
        }
    }

    pub fn valid_for(&self, files: &[OpenFile]) -> bool {
        if files
            .iter()
            .any(|file| !crate::session::local_path(&file.path))
            || self.focused > 1
            || self.groups.iter().all(|p| p.tabs.is_empty())
        {
            return false;
        }
        let paths: BTreeSet<_> = files.iter().map(|f| &f.path).collect();
        self.groups.iter().all(|group| {
            let mut seen = BTreeSet::new();
            group.tabs.len() <= paths.len()
                && group.tabs.iter().all(|tab| {
                    paths.contains(&tab.path)
                        && seen.insert(&tab.path)
                        && (0. ..=MAX_SCROLL).contains(&tab.scroll_x)
                        && (0. ..=MAX_SCROLL).contains(&tab.scroll_y)
                })
                && group
                    .active
                    .as_ref()
                    .is_none_or(|path| seen.contains(&path))
        })
    }

    pub fn capture(editor: &Editor, files: &[OpenFile]) -> Option<Self> {
        let groups = editor.pane_groups.as_ref()?;
        let groups = std::array::from_fn(|side| {
            let group = &groups[side];
            let tabs = group
                .ids
                .iter()
                .filter_map(|&id| {
                    let tab = &editor.tabs[editor.document_index(id)?];
                    let path = tab.doc.path()?;
                    if !files.iter().any(|f| f.path == path) {
                        return None;
                    }
                    let (anchor, caret, view) = match (&tab.clone_view, tab.view_owner == side) {
                        (Some(other), false) => (other.caret.0, other.caret.1, &other.view),
                        _ => (tab.doc.anchor(), tab.doc.cursor(), &tab.view),
                    };
                    Some(StoredViewport {
                        path: path.to_owned(),
                        anchor,
                        caret,
                        scroll_x: view.x.clamp(0., MAX_SCROLL),
                        scroll_y: view.y.clamp(0., MAX_SCROLL),
                    })
                })
                .collect::<Vec<_>>();
            let active = group
                .active
                .and_then(|id| editor.document_index(id))
                .and_then(|index| editor.tabs[index].doc.path())
                .filter(|path| tabs.iter().any(|t| t.path == *path))
                .map(|path| path.to_owned());
            StoredPane { tabs, active }
        });
        let data = Self {
            groups,
            focused: usize::from(editor.right),
        };
        data.valid_for(files).then_some(data)
    }

    pub fn restore_new(
        &self,
        editor: &mut Editor,
        previous: &BTreeSet<u64>,
        old_focus: Option<(u64, usize)>,
        old_active: Option<[Option<u64>; 2]>,
    ) {
        let available: std::collections::BTreeMap<_, _> = editor
            .tabs
            .iter()
            .filter(|tab| !previous.contains(&tab.id))
            .filter_map(|tab| Some((tab.doc.path()?.to_path_buf(), tab.id)))
            .collect();
        let matches = |path: &PathBuf| {
            path.canonicalize()
                .ok()
                .and_then(|p| available.get(&p).copied())
        };
        let assigned: [Vec<(u64, &StoredViewport)>; 2] = std::array::from_fn(|side| {
            let mut seen = BTreeSet::new();
            self.groups[side]
                .tabs
                .iter()
                .filter_map(|view| Some((matches(&view.path)?, view)))
                .filter(|(id, _)| seen.insert(*id))
                .collect()
        });
        let desired_active: [Option<u64>; 2] =
            std::array::from_fn(|side| self.groups[side].active.as_ref().and_then(matches));
        if assigned.iter().all(Vec::is_empty) {
            if let (Some(old), Some(groups)) = (old_active, &mut editor.pane_groups) {
                for side in 0..2 {
                    groups[side].active = old[side];
                }
            }
            if let Some((id, side)) = old_focus
                && let Some(index) = editor.document_index(id)
            {
                editor.activate_in_pane(index, side);
            }
            return;
        }
        editor.init_pane_groups();
        let restored: BTreeSet<_> = assigned.iter().flatten().map(|(id, _)| *id).collect();
        let old_focus = old_focus.filter(|(id, _)| editor.document_index(*id).is_some());
        {
            let groups = editor.pane_groups.as_mut().expect("pane groups");
            for (side, group) in groups.iter_mut().enumerate() {
                group.ids.retain(|id| !restored.contains(id));
                group.ids.extend(assigned[side].iter().map(|(id, _)| *id));
                group.active = old_active
                    .and_then(|a| a[side])
                    .filter(|id| group.ids.contains(id))
                    .or(desired_active[side].filter(|id| group.ids.contains(id)))
                    .or(group
                        .active
                        .filter(|id| group.ids.contains(id) && !restored.contains(id)))
                    .or(group.ids.first().copied());
                group.last_shown_active = None;
            }
        }
        for id in restored {
            let Some(index) = editor.document_index(id) else {
                continue;
            };
            let tab = &mut editor.tabs[index];
            let first = assigned[0]
                .iter()
                .find(|(item, _)| *item == id)
                .map(|(_, view)| *view);
            let second = assigned[1]
                .iter()
                .find(|(item, _)| *item == id)
                .map(|(_, view)| *view);
            let (side, main) = if let Some(first) = first {
                (0, first)
            } else if let Some(second) = second {
                (1, second)
            } else {
                continue;
            };
            tab.view_owner = side;
            let fit = |at| tab.doc.view_position(at);
            let (anchor, caret) = (fit(main.anchor), fit(main.caret));
            if side == 0
                && let Some(other) = second
            {
                let mut view = View::default();
                view.x = other.scroll_x;
                view.y = other.scroll_y;
                view.reveal = false;
                tab.clone_view = Some(CloneView {
                    view,
                    caret: (fit(other.anchor), fit(other.caret), None),
                    folded: BTreeSet::new(),
                    multi: Default::default(),
                });
            }
            let _ = tab.doc.set_selection(anchor, caret);
            tab.view.x = main.scroll_x;
            tab.view.y = main.scroll_y;
            tab.view.reveal = false;
        }
        editor.group_tab_pins();
        if let Some((id, side)) = old_focus
            && let Some(index) = editor.document_index(id)
        {
            editor.activate_in_pane(index, side);
        } else {
            editor.prune_pane_groups();
            editor.sync_pane_projection(self.focused);
        }
    }
}
