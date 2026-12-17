//! A clone is another presentation of a single document; never a second file.
use crate::{app::Editor, multi::Multi, view::View};
use std::collections::BTreeSet;

pub struct CloneView {
    pub view: View,
    pub caret: (usize, usize, Option<usize>),
    pub folded: BTreeSet<usize>,
    pub multi: Multi,
}

impl Editor {
    pub fn clone_visible(&self) -> bool {
        self.secondary == Some(self.current)
            && self
                .tabs
                .get(self.current)
                .is_some_and(|t| t.clone_view.is_some())
    }

    pub fn clone_to_other_view(&mut self) {
        if self.clone_visible() {
            return;
        }
        let tab = self.tab_mut();
        tab.clone_view = Some(CloneView {
            view: View::default(),
            caret: (tab.doc.anchor(), tab.doc.cursor(), None),
            folded: tab.folded.clone(),
            multi: Multi::default(),
        });
        if let Some(side) = &mut tab.clone_view {
            side.view.x = tab.view.x;
            side.view.y = tab.view.y;
        }
        self.secondary = Some(self.current);
        self.switch_editing_view();
    }

    pub fn switch_editing_view(&mut self) {
        if self.clone_visible() {
            let tab = self.tab_mut();
            let side = tab.clone_view.as_mut().expect("visible clone");
            tab.doc.exchange_view_caret(&mut side.caret);
            std::mem::swap(&mut tab.view, &mut side.view);
            std::mem::swap(&mut tab.folded, &mut side.folded);
            std::mem::swap(&mut tab.multi, &mut side.multi);
            self.right = !self.right;
            self.completion = None;
            self.focus_editor = true;
        } else if let Some(index) = self.secondary {
            self.activate(index);
        }
    }

    pub fn close_clone_view(&mut self) -> bool {
        if !self.clone_visible() {
            return false;
        }
        self.switch_editing_view();
        self.tab_mut().clone_view = None;
        self.secondary = None;
        self.right = false;
        true
    }

    pub fn move_to_other_view(&mut self) {
        if self.clone_visible() {
            self.close_clone_view();
            return;
        }
        if self.secondary.is_none() {
            if self.tabs.len() == 1 {
                let moved = self.current;
                self.new_tab();
                self.current = moved;
            }
            self.secondary = (0..self.tabs.len()).rev().find(|&i| i != self.current);
            self.right = self.secondary.is_some();
        } else {
            self.right = !self.right;
        }
        self.focus_editor = true;
    }
}
