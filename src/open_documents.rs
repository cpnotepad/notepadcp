// SPDX-License-Identifier: MIT
//! Stable IDs for active-pane document sorting, navigation and the Window list.
use crate::{app::Editor, menu::language_label};
use cpui::{Date, Sort, SortDirection};
use std::{cmp::Ordering, collections::BTreeMap, time::SystemTime};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Field {
    Name,
    Path,
    Kind,
    Bytes,
    Modified,
}

impl Field {
    pub(crate) const ALL: [Self; 5] = [
        Self::Name,
        Self::Path,
        Self::Kind,
        Self::Bytes,
        Self::Modified,
    ];
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Order {
    pub(crate) field: Field,
    pub(crate) descending: bool,
}

impl Order {
    pub(crate) const fn new(field: Field, descending: bool) -> Self {
        Self { field, descending }
    }
    pub(crate) fn from_widget(sort: Sort) -> Self {
        Self::new(
            Field::ALL.get(sort.column).copied().unwrap_or(Field::Name),
            sort.direction == SortDirection::Descending,
        )
    }
}

pub(crate) struct Row {
    pub(crate) id: u64,
    pub(crate) name: String,
    pub(crate) folder: String,
    pub(crate) language: String,
    pub(crate) bytes: usize,
    pub(crate) modified: Option<SystemTime>,
    pub(crate) pinned: bool,
    pub(crate) dirty: bool,
    sort_name: String,
    sort_path: Option<String>,
}

impl Row {
    pub(crate) fn label(&self) -> String {
        if self.dirty {
            format!("*{}", self.name)
        } else {
            self.name.clone()
        }
    }

    pub(crate) fn modified_utc(&self) -> String {
        let Some(stamp) = self.modified else {
            return "—".into();
        };
        let seconds = match stamp.duration_since(SystemTime::UNIX_EPOCH) {
            Ok(age) => i64::try_from(age.as_secs()).unwrap_or(i64::MAX),
            Err(age) => {
                -(i64::try_from(age.duration().as_secs()).unwrap_or(i64::MAX))
                    - i64::from(age.duration().subsec_nanos() != 0)
            }
        };
        let days = seconds.div_euclid(86400).clamp(-3_652_425, 3_652_425);
        let day_seconds = seconds.rem_euclid(86400);
        let date = Date::new(1970, 1, 1).unwrap().add_days(days);
        format!(
            "{:04}-{:02}-{:02} {:02}:{:02}",
            date.year(),
            date.month(),
            date.day(),
            day_seconds / 3600,
            day_seconds / 60 % 60,
        )
    }

    pub(crate) fn cmp_for(&self, other: &Self, order: Order) -> Ordering {
        // Missing paths or modification timestamps always come last, even
        // when descending; no synchronous I/O is performed to fill them.
        let known = match order.field {
            Field::Path => self.sort_path.is_none().cmp(&other.sort_path.is_none()),
            Field::Modified => self.modified.is_none().cmp(&other.modified.is_none()),
            _ => Ordering::Equal,
        };
        if known != Ordering::Equal {
            return known;
        }
        let primary = match order.field {
            Field::Name => self.sort_name.cmp(&other.sort_name),
            Field::Path => self.sort_path.cmp(&other.sort_path),
            Field::Kind => self.language.cmp(&other.language),
            Field::Bytes => self.bytes.cmp(&other.bytes),
            Field::Modified => self.modified.cmp(&other.modified),
        };
        let primary = if order.descending {
            primary.reverse()
        } else {
            primary
        };
        primary.then_with(|| self.sort_name.cmp(&other.sort_name))
    }
}

impl Editor {
    pub(crate) fn visible_document_indices(&self, pane: Option<usize>) -> Vec<usize> {
        pane.map_or_else(
            || (0..self.tabs.len()).collect(),
            |side| self.pane_members(side),
        )
    }

    pub(crate) fn document_rows(&self, pane: Option<usize>) -> Vec<Row> {
        self.visible_document_indices(pane)
            .into_iter()
            .map(|index| {
                let t = &self.tabs[index];
                let path = t.doc.path();
                let name = self.visible_tab_name(index);
                Row {
                    id: t.id,
                    name: name.to_string(),
                    folder: path
                        .and_then(std::path::Path::parent)
                        .map(crate::appearance_io::display_path)
                        .unwrap_or_default(),
                    language: language_label(t.lang(&self.plugins)).to_owned(),
                    bytes: t.doc.text().len(),
                    modified: t.doc.disk_marker().and_then(|m| m.modified_time()),
                    pinned: t.pinned,
                    dirty: t.dirty(),
                    sort_name: name.to_lowercase(),
                    sort_path: path
                        .map(crate::appearance_io::display_path)
                        .map(|p| p.to_lowercase()),
                }
            })
            .collect()
    }

    pub(crate) fn sort_open_documents(&mut self, order: Order) {
        let pane = self.active_tab_bar_pane();
        let mut rows = self.document_rows(pane);
        rows.sort_by(|left, right| {
            (!left.pinned)
                .cmp(&!right.pinned)
                .then_with(|| left.cmp_for(right, order))
        });
        self.apply_document_order(pane, rows.into_iter().map(|row| row.id));
    }

    pub(crate) fn apply_document_order(
        &mut self,
        pane: Option<usize>,
        ids: impl IntoIterator<Item = u64>,
    ) {
        let active = self.tab().id;
        let context = self.tabs.get(self.context_tab).map(|tab| tab.id);
        let secondary = self
            .secondary
            .and_then(|id| self.tabs.get(id))
            .map(|tab| tab.id);
        let ranks = ids
            .into_iter()
            .enumerate()
            .map(|(i, id)| (id, i))
            .collect::<BTreeMap<_, _>>();
        if let Some(side) = pane
            && let Some(groups) = self.pane_groups.as_mut()
        {
            groups[side].ids.sort_by_key(|id| {
                (
                    !self.tabs.iter().any(|tab| tab.id == *id && tab.pinned),
                    ranks.get(id).copied().unwrap_or(usize::MAX),
                )
            });
            groups[side].strip.revealed = None;
        } else if pane.is_none() {
            self.tabs.sort_by_key(|tab| {
                (
                    !tab.pinned,
                    ranks.get(&tab.id).copied().unwrap_or(usize::MAX),
                )
            });
            self.current = self.document_index(active).unwrap_or_default();
            self.secondary = secondary.and_then(|id| self.document_index(id));
            self.context_tab = context
                .and_then(|id| self.document_index(id))
                .unwrap_or(self.current);
            self.tab_strip.revealed = None;
        } else {
            return;
        }
        self.changed_settings = true;
    }

    pub(crate) fn activate_document_row(&mut self, pane: Option<usize>, id: u64) {
        if let Some(index) = self.document_index(id) {
            if let Some(side) = pane {
                self.activate_in_pane(index, side);
            } else {
                self.activate(index);
            }
            self.editor_focus();
        }
    }

    pub(crate) fn step_document_tab(&mut self, forward: bool) {
        let pane = self.active_tab_bar_pane();
        if let Some((_, next)) = self.tab_member_neighbor(pane, forward, true) {
            self.activate_document_row(pane, self.tabs[next].id);
        }
    }
}

#[derive(Default)]
pub(crate) struct Manager {
    pub(crate) pane: Option<usize>,
    pub(crate) selected: std::collections::BTreeSet<u64>,
    pub(crate) focused: Option<u64>,
    pub(crate) sorting: Option<Sort>,
    widths: Vec<f32>,
}

pub(crate) enum ManagerAction {
    Activate(u64),
    ApplySort(Vec<u64>),
    Save(Vec<u64>),
    Close(Vec<u64>),
    Done,
}

impl Editor {
    pub(crate) fn open_document_manager(&mut self) {
        self.open_documents = Manager {
            pane: self.active_tab_bar_pane(),
            selected: [self.tab().id].into_iter().collect(),
            focused: Some(self.tab().id),
            ..Default::default()
        };
        self.prompt(crate::app::Modal::OpenDocuments);
    }

    pub(crate) fn return_to_document_manager(&mut self) {
        self.open_documents.pane = self.active_tab_bar_pane();
        self.prompt(crate::app::Modal::OpenDocuments);
    }

    pub(crate) fn document_manager_view(&mut self, ui: &mut cpui::Ui<'_>) -> Option<ManagerAction> {
        use cpui::{Align, TableColumn};
        let english = self.prefs.english;
        let t = |zh: &'static str, en: &'static str| if english { en } else { zh };
        let pane = self.open_documents.pane;
        let mut rows = self.document_rows(pane);
        if let Some(sort) = self.open_documents.sorting {
            let order = Order::from_widget(sort);
            rows.sort_by(|a, b| a.cmp_for(b, order));
        }
        ui.text(match pane {
            Some(0) => t("仅显示左侧视图中的文档", "Documents in the left view"),
            Some(_) => t("仅显示右侧视图中的文档", "Documents in the right view"),
            None => t("列出此窗口中打开的文档", "Documents open in this window"),
        })
        .muted()
        .text_sm();

        let mut primary = rows
            .iter()
            .position(|r| Some(r.id) == self.open_documents.focused);
        let mut selection: std::collections::BTreeSet<_> = rows
            .iter()
            .enumerate()
            .filter(|(_, row)| self.open_documents.selected.contains(&row.id))
            .map(|(n, _)| n)
            .collect();
        let columns = [
            TableColumn::new(t("名称", "Name"))
                .w_fill()
                .sortable()
                .resizable(),
            TableColumn::new(t("路径", "Path"))
                .w(73.)
                .sortable()
                .resizable(),
            TableColumn::new(t("类型", "Type"))
                .w(60.)
                .sortable()
                .resizable(),
            TableColumn::new(t("字节数", "Bytes"))
                .w(56.)
                .align(Align::End)
                .sortable(),
            TableColumn::new(t("修改时间（UTC）", "Modified (UTC)"))
                .w(120.)
                .sortable(),
        ];
        let natural = (rows.len().clamp(5, 16) as f32 + 1.) * 25.;
        let height = natural.min((ui.window_size().1 - 221.).clamp(150., 425.));
        let response = ui
            .table(&columns, rows.len())
            .h(height)
            .row_height(25.)
            .scrollbar_gutter()
            .selected(&mut primary)
            .selection(&mut selection)
            .sort(&mut self.open_documents.sorting)
            .column_widths(&mut self.open_documents.widths)
            .show(|table, i| {
                let row = &rows[i];
                table.text(row.label()).text_sm().truncate();
                table.text(&row.folder).text_sm().truncate();
                let kind = if row.language == "Normal Text" {
                    t("文本", "Text")
                } else {
                    &row.language
                };
                table.text(kind).text_sm().truncate();
                table.text(row.bytes).text_sm();
                table.text(row.modified_utc()).text_sm().truncate();
            });
        if response.sort_changed() {
            ui.request_repaint();
        }
        let mut chosen: Vec<_> = selection
            .iter()
            .filter_map(|&i| rows.get(i))
            .map(|r| r.id)
            .collect();
        self.open_documents.selected = chosen.iter().copied().collect();
        self.open_documents.focused = primary.and_then(|i| rows.get(i).map(|r| r.id));
        if let Some(row) = response.activated().and_then(|i| rows.get(i)) {
            return Some(ManagerAction::Activate(row.id));
        }
        let focus = self
            .open_documents
            .focused
            .filter(|id| self.open_documents.selected.contains(id))
            .or_else(|| chosen.first().copied());
        if let Some(path) = focus
            .and_then(|id| self.document_index(id))
            .and_then(|i| self.tabs[i].doc.path())
        {
            let path = crate::appearance_io::display_path(path);
            let detail = ui.text(&path).text_sm().muted().truncate().response();
            ui.tooltip(&detail, path);
        } else {
            ui.text(t(
                "未命名文档没有磁盘路径。",
                "Untitled documents don't have a disk path.",
            ))
            .text_sm()
            .muted();
        }
        let can_save = chosen
            .iter()
            .filter_map(|&id| self.document_index(id))
            .any(|index| self.tabs[index].dirty() && !self.tabs[index].read_only);
        let can_close = chosen
            .iter()
            .filter_map(|&id| self.document_index(id))
            .any(|index| self.can_close_tab(index));
        ui.row().gap(6).w_fill().justify_end().children(|ui| {
            let activate = ui
                .button(t("切换", "Activate"))
                .small()
                .primary()
                .disabled(focus.is_none());
            if activate.clicked()
                && let Some(id) = focus
            {
                return Some(ManagerAction::Activate(id));
            }
            if ui
                .button(t("保存选中项", "Save Selected"))
                .small()
                .outline()
                .disabled(!can_save)
                .clicked()
            {
                return Some(ManagerAction::Save(std::mem::take(&mut chosen)));
            }
            if ui
                .button(t("关闭选中项", "Close Selected"))
                .small()
                .outline()
                .disabled(!can_close)
                .clicked()
            {
                return Some(ManagerAction::Close(std::mem::take(&mut chosen)));
            }
            if ui
                .button(t("应用标签排序", "Sort Tabs"))
                .small()
                .outline()
                .disabled(self.open_documents.sorting.is_none() || rows.len() < 2)
                .clicked()
            {
                return Some(ManagerAction::ApplySort(
                    rows.iter().map(|row| row.id).collect(),
                ));
            }
            ui.button(t("完成", "Done"))
                .small()
                .ghost()
                .clicked()
                .then_some(ManagerAction::Done)
        })
    }
}
