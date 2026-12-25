// SPDX-License-Identifier: MIT
//! Persistent, host-owned JSON tree sidebar. A session swaps only the existing
//! tree-specific fields, so settings, validation history and import dialogs stay independent.
use super::{JsonToolsState, TreeEdit, j};
use crate::app::{Editor, Modal, Side};
use cpui::Ui;
use std::{collections::BTreeSet, ops::Range};
#[path = "json_tree_dock/batch_edit.rs"]
mod batch_edit;
use batch_edit::BatchEditor;

#[derive(Default)]
struct TreeSession {
    mode: String,
    status: String,
    nodes: Vec<j::Node>,
    expanded: BTreeSet<usize>,
    page: usize,
    tree_selected: usize,
    tree_edit: Option<TreeEdit>,
    tree_query: String,
    tree_matches: Option<BTreeSet<usize>>,
    csv_separator: usize,
    source: Option<(u64, u64, usize)>,
    tree_source_epoch: Option<u64>,
    tree_source_mode: Option<u8>,
}
impl TreeSession {
    fn swap(&mut self, state: &mut JsonToolsState) {
        macro_rules! fields { ($($name:ident),* $(,)?) => {$(std::mem::swap(&mut self.$name, &mut state.$name);)*} }
        fields!(
            mode,
            status,
            nodes,
            expanded,
            page,
            tree_selected,
            tree_edit,
            tree_query,
            tree_matches,
            csv_separator,
            source,
            tree_source_epoch,
            tree_source_mode
        );
    }
}

#[derive(Default)]
pub(crate) struct JsonTreeDock {
    session: TreeSession,
    /// A nonempty editor selection which the session expects at this instant.
    /// Explicit dock navigation can update it without changing the tree scope.
    selection: Option<Range<usize>>,
    read_mode: u8,
    approval_epoch: u64,
    computed: Option<(String, String)>,
    input_focused: bool,
    stale: bool,
    batch: BatchEditor,
}
#[derive(Clone, Copy)]
enum Interaction {
    Refresh,
    Query,
    OpenResult,
    Go,
    Children,
    CopyPath,
    CopyKey,
    CopyValue,
    Csv,
    BeginEdit,
    ApplyEdit,
    CancelEdit,
    BeginBatch,
    PreviewBatch,
    ApplyBatch,
    CancelBatch,
}

impl Editor {
    pub(crate) fn json_tree_dock_available(&self) -> bool {
        self.plugins.commands().any(|c| {
            c.plugin_id == "cpnotepad-json-tools"
                && c.id == "cpnotepad-json-tools.tree"
                && c.host_tool
        })
    }
    fn dock_selection(&self) -> Option<Range<usize>> {
        let r = self.doc().selection();
        (!r.is_empty()).then_some(r)
    }
    fn dock_parser_stamp(&self) -> u8 {
        self.json_read_mode()
    }
    fn dock_current(&self) -> bool {
        let d = &self.json_tree_dock;
        !d.stale
            && d.session
                .source
                .is_some_and(|(tab, rev, _)| tab == self.tab().id && rev == self.doc().revision())
            && d.session.tree_source_epoch == Some(self.doc().content_epoch())
            && d.read_mode == self.dock_parser_stamp()
            && d.approval_epoch == self.plugins.approval_epoch()
            && d.selection == self.dock_selection()
            && !self.tab().multi.active(self.doc())
    }
    fn dock_invalidate(&mut self) {
        self.json_tree_dock.session = TreeSession::default();
        self.json_tree_dock.selection = None;
        self.json_tree_dock.computed = None;
        self.json_tree_dock.input_focused = false;
        self.json_tree_dock.stale = true;
        self.json_tree_dock.batch = BatchEditor::default();
    }
    pub(crate) fn sync_json_tree_dock(&mut self) {
        if self.side != Side::JsonTree {
            self.json_tree_dock = JsonTreeDock::default();
            return;
        }
        if !self.json_tree_dock_available() {
            self.json_tree_dock = JsonTreeDock::default();
            self.side = Side::None;
            self.editor_focus();
            return;
        }
        if self
            .json_tree_dock
            .batch
            .preview
            .as_ref()
            .is_some_and(|p| !p.metadata_current(self))
        {
            self.json_tree_dock.batch = BatchEditor::default();
        }
        if self.json_tree_dock.session.source.is_some() && !self.dock_current() {
            self.dock_invalidate();
        }
    }
    pub(crate) fn json_tree_dock_input_focused(&self) -> bool {
        self.side == Side::JsonTree && self.json_tree_dock.input_focused && !self.tab().view.focused
    }
    /// User entry point. Only the exact enabled reviewed host command can open it.
    pub(crate) fn toggle_json_tree_dock(&mut self) -> bool {
        if !self.json_tree_dock_available() {
            return false;
        }
        if self.side == Side::JsonTree {
            self.side = Side::None;
            self.json_tree_dock = Default::default();
        } else {
            self.side = Side::JsonTree;
            self.refresh_json_tree_dock();
        }
        self.editor_focus();
        true
    }
    fn dock_session<R>(&mut self, f: impl FnOnce(&mut Editor) -> R) -> R {
        self.json_tree_dock.session.swap(&mut self.json_tools);
        let result = f(self);
        self.json_tree_dock.session.swap(&mut self.json_tools);
        result
    }
    fn refresh_json_tree_dock(&mut self) {
        self.json_tools.load(&self.dir);
        self.json_tree_dock = JsonTreeDock::default();
        self.json_tree_dock.read_mode = self.dock_parser_stamp();
        self.json_tree_dock.approval_epoch = self.plugins.approval_epoch();
        self.json_tree_dock.selection = self.dock_selection();
        let len = self
            .json_tree_dock
            .selection
            .as_ref()
            .map_or(self.doc().text().len(), Range::len);
        self.json_tree_dock.session.mode = "tree".into();
        if len > j::MAX_INPUT || self.tab().multi.active(self.doc()) {
            self.json_tree_dock.session.status = self
                .tr(
                    "请选择一段不超过 1 MiB 的 JSON 文本。",
                    "Select one JSON range of at most 1 MiB.",
                )
                .into();
            return;
        }
        if let Err(e) = self.dock_session(|e| e.json_tree(false)) {
            self.json_tree_dock.session.status = e;
        }
    }
    pub(crate) fn render_json_tree_dock(&mut self, ui: &mut Ui<'_>) {
        let english = self.prefs.english;
        let tr = |zh: &'static str, en: &'static str| if english { en } else { zh };
        if self.modal != Modal::None {
            // Existing modal tools retain their own state and input, without
            // executing background actions from a sidebar behind the dialog.
            self.json_tree_dock.input_focused = false;
            ui.text(tr(
                "关闭当前对话框后继续使用树。",
                "Dismiss the current dialog to use the tree.",
            ))
            .muted()
            .text_sm()
            .w_fill();
            return;
        }
        let current = self.dock_current();
        let can_edit = current && !self.tab().read_only;
        let name = self.visible_tab_name(self.current).into_owned();
        let edit_current = can_edit
            && self.dock_session(|e| {
                e.json_tools
                    .tree_edit
                    .as_ref()
                    .is_some_and(|edit| e.tree_edit_current(edit))
            });
        let show_paths = self.json_tools.show_paths;
        let width = self.side_width;
        let d = &mut self.json_tree_dock;
        d.input_focused = false;
        let s = &mut d.session;
        let mut action = None;
        ui.scroll().w_fill().h_fill().scrollbar_gutter().children(|ui| {
            ui.column().w_fill().p(8).gap(6).children(|ui| {
                ui.text(&name).font_semibold().truncate().w_fill().tooltip(&name);
                if ui.button(tr("刷新当前文档 / 选区", "Refresh tree"))
                    .outline().small().w_fill().clicked() { action = Some(Interaction::Refresh); }
                if d.stale {
                    ui.text(tr("文档、选区或读取模式已变化。重新刷新以获取最新节点。", "Document, selection or parser mode changed. Refresh before using nodes."))
                        .muted().text_sm().w_fill();
                }
                if !s.status.is_empty() { ui.text(&s.status).text_sm().muted().w_fill(); }
                if !current { return; }
                if d.batch.open {
                    action = d.batch.render(ui, english, can_edit, &mut d.input_focused);
                    return;
                }
                if let Some(edit) = &mut s.tree_edit {
                    ui.text(format!("{} {}", tr("编辑节点", "Edit node"), edit.path)).font_semibold().truncate().w_fill();
                    ui.text(tr("仅替换此值；严格 JSON，明确应用后才修改文档。", "Replace only this value; strict JSON. Nothing changes until Apply.")).muted().text_sm().w_fill();
                    let response = ui.textarea(&mut edit.draft).max_length(j::MAX_INPUT).multiline(5)
                        .w_fill().mono().aria_label(tr("替换 JSON 值", "Replacement JSON value")).response();
                    d.input_focused |= response.focused();
                    if ui.button(tr("替换节点", "Replace node")).primary().w_fill().disabled(!edit_current).clicked() { action = Some(Interaction::ApplyEdit); }
                    if ui.button(tr("取消编辑", "Cancel edit")).outline().w_fill().clicked() { action = Some(Interaction::CancelEdit); }
                    return;
                }
                let response = ui.text_input(&mut s.tree_query).max_length(4096).w_fill()
                    .aria_label(tr("树查询", "Tree query")).response();
                d.input_focused |= response.focused();
                if response.submitted() { action = Some(Interaction::Query); }
                ui.row().w_fill().gap(3).children(|ui| {
                    if ui.button(tr("查询", "Query")).small().outline().w_fill().clicked() { action = Some(Interaction::Query); }
                    if ui.button(tr("重置", "Reset")).small().outline().w_fill().clicked() {
                        d.computed=None;
                        s.tree_query = "@".into();
                        s.tree_matches = None;
                        s.expanded = BTreeSet::from([0]);
                        s.page = 0;
                        s.tree_selected = 0;
                        s.status.clear();
                    }
                });
                if let Some((query,result))=&d.computed {
                    if query == &s.tree_query {
                        ui.text(tr("计算结果（不是原文节点）", "Computed result (not a source node)")).font_semibold().text_sm().w_fill();
                        let snippet=result.chars().take(150).collect::<String>();
                        ui.text(snippet).text_sm().w_fill().truncate();
                        if ui.button(tr("在新标签打开结果", "Open result in new tab")).outline().small().w_fill().clicked() { action = Some(Interaction::OpenResult); }
                    }
                    // A computed result must never expose source-node edit/copy controls.
                    return;
                }
                if ui.button(tr("按路径批量替换", "Batch replace by path")).small().outline().w_fill().disabled(!can_edit).clicked() {
                    action = Some(Interaction::BeginBatch);
                }
                ui.row().w_fill().gap(3).children(|ui| {
                    if ui.button(tr("折叠", "Collapse")).small().outline().w_fill().clicked() {
                        s.expanded = BTreeSet::from([0]); s.page = 0;
                    }
                    if ui.button(tr("展开", "Expand")).small().outline().w_fill().clicked() {
                        s.expanded = s.nodes.iter().enumerate().filter(|(_, n)| n.expandable).map(|(i,_)| i).collect();
                        s.page = 0;
                    }
                });
                let visible: Vec<usize> = s.nodes.iter().enumerate().filter_map(|(i, n)| {
                    if s.tree_matches.as_ref().is_some_and(|m| !m.contains(&i)) { return None; }
                    let mut parent = n.parent;
                    while let Some(p) = parent {
                        if !s.expanded.contains(&p) { return None; }
                        parent = s.nodes[p].parent;
                    }
                    Some(i)
                }).collect();
                let pages = visible.len().max(1).div_ceil(150);
                s.page = s.page.min(pages - 1);
                ui.row().w_fill().gap(3).children(|ui| {
                    if ui.button("‹").small().disabled(s.page == 0).aria_label(tr("上一页", "Previous tree page")).clicked() { s.page -= 1; }
                    ui.spacer();
                    ui.text(format!("{}/{} · {}", s.page + 1, pages, visible.len())).text_sm().muted();
                    ui.spacer();
                    if ui.button("›").small().disabled(s.page + 1 >= pages).aria_label(tr("下一页", "Next tree page")).clicked() { s.page += 1; }
                });
                let height = (ui.window_size().1 * 0.33).clamp(85., 330.);
                ui.scroll().w_fill().h(height).scrollbar_gutter().children(|ui| {
                    for i in visible.into_iter().skip(s.page * 150).take(150) {
                        let n = &s.nodes[i];
                        ui.key(i, |ui| {
                            ui.row().w_fill().gap(2).children(|ui| {
                                let indent = (n.depth as f32 * 7.).min((width * 0.16).max(0.));
                                ui.text("").w(indent);
                                if n.expandable {
                                    let open = s.expanded.contains(&i);
                                    if ui.button(if open { "▾" } else { "▸" }).small().ghost()
                                        .aria_label(format!("{} {}", if open { tr("折叠节点", "Collapse node") } else { tr("展开节点", "Expand node") }, n.path)).clicked() {
                                        if open { s.expanded.remove(&i); } else { s.expanded.insert(i); }
                                    }
                                }
                                let label = if show_paths { format!("{} {}", n.label, n.path) } else { n.label.clone() };
                                if ui.button(&label).small().w_fill()
                                    .aria_label(format!("{} {} @ {}", tr("选中节点", "Select node"), if n.path.is_empty() { "$" } else { &n.path }, n.range.start))
                                    .tooltip(&label).variant(if i == s.tree_selected { cpui::ButtonVariant::Primary } else { cpui::ButtonVariant::Ghost }).start_aligned().clicked() {
                                    s.tree_selected = i;
                                }
                            });
                        });
                    }
                });
                let Some(node) = s.nodes.get(s.tree_selected).filter(|_| s.tree_matches.as_ref().is_none_or(|m| m.contains(&s.tree_selected))) else { return; };
                ui.text(if node.path.is_empty() { "$" } else { &node.path }).mono().text_sm().truncate().w_fill().tooltip(&node.path);
                for (label, behavior, enabled) in [
                    (tr("定位节点", "Go to selected node"), Interaction::Go, true),
                    (tr("选中子项", "Select children"), Interaction::Children, node.expandable),
                    (tr("复制路径", "Copy node path"), Interaction::CopyPath, true),
                    (tr("复制键", "Copy key"), Interaction::CopyKey, node.parent.is_some()),
                    (tr("复制值", "Copy value"), Interaction::CopyValue, true),
                    (tr("编辑节点", "Edit node"), Interaction::BeginEdit, can_edit),
                ] {
                    if ui.button(label).small().outline().w_fill().disabled(!enabled).clicked() { action = Some(behavior); }
                }
                ui.select(&mut s.csv_separator, &[(0, tr("逗号", "Comma")), (1,tr("制表符", "Tab")), (2,tr("分号", "Semicolon"))]).w_fill();
                if ui.button(tr("导出子树 CSV", "Export selected subtree to CSV")).small().outline().w_fill().clicked() { action = Some(Interaction::Csv); }
            });
        });
        if let Some(action) = action {
            if let Err(e) = self.json_dock_interact(ui, action) {
                self.json_tree_dock.session.status = e;
            }
        }
    }
    fn json_dock_interact(&mut self, ui: &mut Ui<'_>, action: Interaction) -> Result<(), String> {
        if self.side != Side::JsonTree
            || !self.json_tree_dock_available()
            || self.modal != Modal::None
        {
            return Err("Tree is not active".into());
        }
        if matches!(action, Interaction::Refresh) {
            self.refresh_json_tree_dock();
            return Ok(());
        }
        if !self.dock_current() {
            self.dock_invalidate();
            return Err("Source changed; refresh the tree".into());
        }
        match action {
            Interaction::BeginBatch => {
                if self.tab().read_only {
                    return Err("Document is read-only".into());
                }
                let query = self.json_tree_dock.session.tree_query.clone();
                self.json_tree_dock.batch.begin(&query);
                self.json_tree_dock.session.status.clear();
                return Ok(());
            }
            Interaction::PreviewBatch => return self.prepare_json_batch(),
            Interaction::ApplyBatch => return self.apply_json_batch(),
            Interaction::CancelBatch => {
                self.json_tree_dock.batch = BatchEditor::default();
                self.json_tree_dock.session.status.clear();
                return Ok(());
            }
            _ => {}
        }
        let result = self.dock_session(|e| -> Result<(), String> {
            let (_, _, base) = e.json_tools.source.ok_or("Tree is empty")?;
            match action {
                Interaction::Query => e.run_dock_query(base),
                Interaction::OpenResult => {
                    let (q, text) = e
                        .json_tree_dock
                        .computed
                        .as_ref()
                        .ok_or("No computed result")?;
                    if q != &e.json_tools.tree_query {
                        return Err("Query changed; run it again".into());
                    }
                    e.json_output(text.clone(), true)
                }
                _ if e.json_tree_dock.computed.is_some() => {
                    Err("Computed results have no source position".into())
                }
                Interaction::BeginEdit => e.begin_tree_edit(),
                Interaction::ApplyEdit => e.finish_tree_edit(),
                Interaction::CancelEdit => {
                    e.json_tools.tree_edit = None;
                    e.json_tools.status.clear();
                    Ok(())
                }
                Interaction::Refresh => unreachable!(),
                _ => {
                    let n = e
                        .json_tools
                        .nodes
                        .get(e.json_tools.tree_selected)
                        .ok_or("Select a node")?;
                    if e.json_tools
                        .tree_matches
                        .as_ref()
                        .is_some_and(|m| !m.contains(&e.json_tools.tree_selected))
                    {
                        return Err("Select a matching node".into());
                    }
                    let range = base + n.range.start..base + n.range.end;
                    let raw = e
                        .doc()
                        .text()
                        .get(range.clone())
                        .ok_or("Invalid node source range")?;
                    match action {
                        Interaction::Go => {
                            e.doc_mut()
                                .set_selection(range.start, range.end)
                                .map_err(|e| e.to_string())?;
                            e.tab_mut().reveal();
                            e.editor_focus();
                        }
                        Interaction::Children => {
                            let ranges: Vec<_> = e
                                .json_tools
                                .nodes
                                .iter()
                                .filter(|n| n.parent == Some(e.json_tools.tree_selected))
                                .map(|n| base + n.range.start..base + n.range.end)
                                .collect();
                            if ranges.is_empty() || ranges.len() > j::MAX_FRAGMENTS {
                                return Err("No children or too many children".into());
                            }
                            let t = e.tab_mut();
                            t.multi
                                .select_ranges(&mut t.doc, ranges)
                                .map_err(|_| "Cannot select child nodes")?;
                            t.reveal();
                            e.editor_focus();
                        }
                        Interaction::CopyPath => ui.copy_text(&n.path),
                        Interaction::CopyKey => {
                            let k = n
                                .path
                                .rsplit('/')
                                .next()
                                .filter(|_| n.parent.is_some())
                                .ok_or("Root has no key")?;
                            ui.copy_text(k.replace("~1", "/").replace("~0", "~"));
                        }
                        Interaction::CopyValue => ui.copy_text(raw),
                        Interaction::Csv => {
                            let view = e.json_read_view(raw)?;
                            let csv = j::csv_source(
                                &view,
                                [',', '\t', ';'][e.json_tools.csv_separator.min(2)],
                            )?;
                            e.json_output(csv, true)?;
                        }
                        _ => unreachable!(),
                    }
                    Ok(())
                }
            }
        });
        if result.is_ok() {
            self.json_tree_dock.selection = self.dock_selection();
            if matches!(
                action,
                Interaction::Csv | Interaction::Children | Interaction::OpenResult
            ) {
                self.sync_json_tree_dock();
            }
        }
        result
    }
    // Adapter for the current read parser. The JSON5 integration substitutes
    // Editor::json_query_source() to map normalized values to original positions.
    fn dock_query_source(&self, source: &str) -> Result<Vec<usize>, String> {
        self.json_query_source(source, &self.json_tools.nodes, &self.json_tools.tree_query)
    }
    fn dock_computed_result(&self, source: &str) -> Result<Option<String>, String> {
        let (view, normalized) = self.json_query_view(source, &self.json_tools.nodes)?;
        j::query_result_json(&view, &normalized, &self.json_tools.tree_query)
    }
    /// Reuse the same bounded query parser and source-node results as the modal.
    fn run_dock_query(&mut self, base: usize) -> Result<(), String> {
        let end = self
            .json_tools
            .nodes
            .first()
            .ok_or("Tree is empty")?
            .range
            .end;
        self.json_tree_dock.computed = None;
        let result = self
            .doc()
            .text()
            .get(base..base + end)
            .ok_or("Invalid tree source range".into())
            .and_then(|source| self.dock_query_source(source));
        match result {
            Ok(indices) => {
                let matched: BTreeSet<_> = indices.iter().copied().collect();
                let mut visible = matched.clone();
                let mut expanded = BTreeSet::new();
                for &i in &indices {
                    let mut p = self.json_tools.nodes[i].parent;
                    while let Some(parent) = p {
                        visible.insert(parent);
                        expanded.insert(parent);
                        p = self.json_tools.nodes[parent].parent;
                    }
                }
                for i in 0..self.json_tools.nodes.len() {
                    let mut p = self.json_tools.nodes[i].parent;
                    while let Some(parent) = p {
                        if matched.contains(&parent) {
                            visible.insert(i);
                            break;
                        }
                        p = self.json_tools.nodes[parent].parent;
                    }
                }
                self.json_tools.tree_selected = indices.first().copied().unwrap_or(0);
                self.json_tools.expanded = expanded;
                self.json_tools.tree_matches = Some(visible);
                self.json_tools.reveal_selected_tree_page();
                self.json_tools.status = format!("{} matching source node(s)", indices.len());
                Ok(())
            }
            Err(source_error) => {
                self.json_tools.tree_matches = Some(BTreeSet::new());
                self.json_tools.tree_edit = None;
                self.json_tools.tree_selected = 0;
                self.json_tools.page = 0;
                // Source-node resolution takes priority, including valid @ paths.
                // A failed source query may be a read-only expression, never an
                // implicit mutation or permission to use previous source nodes.
                let source = self
                    .doc()
                    .text()
                    .get(base..base + end)
                    .ok_or("Invalid tree source range")?;
                match self.dock_computed_result(source)? {
                    Some(result) => {
                        self.json_tree_dock.computed =
                            Some((self.json_tools.tree_query.clone(), result));
                        self.json_tools.status.clear();
                        Ok(())
                    }
                    None => Err(source_error),
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use cpui::accesskit::{Action, ActionData, ActionRequest, Role, TreeId};

    struct Desktop {
        _root: tempfile::TempDir,
        app: Editor,
        ctx: cpui::Context,
        surface: cpui::Offscreen,
    }
    impl Desktop {
        fn new(width: f32, height: f32, en: bool) -> Self {
            let root = tempfile::tempdir().unwrap();
            let mut app = Editor::open(root.path().join("profile"), true, vec![]);
            app.prefs.english = en;
            app.select_family("modern", false);
            app.select_family("modern", true);
            app.select_mode(crate::theme::Mode::System);
            let path = root.path().join("json-tools.json");
            std::fs::write(
                &path,
                include_bytes!("../official-plugins/packages/cpnotepad-json-tools.json"),
            )
            .unwrap();
            let reviewed = app.plugins.prepare_install(&path).unwrap();
            app.plugins
                .install_prepared(reviewed, &app.dir.join("plugins"))
                .unwrap();
            let mut ctx = cpui::Context::new(app.skin().ui);
            ctx.set_window_focused(true);
            ctx.set_system_dark(!en);
            let surface = cpui::Offscreen::with_fonts(
                width,
                height,
                1.,
                &crate::appearance_io::editor_fonts(),
            )
            .unwrap();
            let mut d = Self {
                _root: root,
                app,
                ctx,
                surface,
            };
            d.settle();
            d
        }
        fn settle(&mut self) {
            for _ in 0..4 {
                self.ctx.frame(&mut self.surface, &mut self.app);
            }
        }
        fn action(
            &mut self,
            label: &str,
            role: Role,
            action: Action,
            data: Option<ActionData>,
        ) -> cpui::FrameOutput {
            let (id, _) = self
                .ctx
                .accessibility()
                .nodes
                .into_iter()
                .find(|(_, n)| n.role() == role && n.label() == Some(label))
                .unwrap_or_else(|| panic!("missing {label} {role:?}"));
            assert!(self.ctx.accessibility_action(ActionRequest {
                target_tree: TreeId::ROOT,
                target_node: id,
                action,
                data
            }));
            let out = self.ctx.frame(&mut self.surface, &mut self.app);
            self.settle();
            out
        }
        fn click(&mut self, label: &str, role: Role) -> cpui::FrameOutput {
            self.action(label, role, Action::Click, None)
        }
        fn set(&mut self, label: &str, role: Role, value: &str) {
            self.action(
                label,
                role,
                Action::SetValue,
                Some(ActionData::Value(value.into())),
            );
        }
        fn shortcut(&mut self, chord: &str) {
            let key = cpui::Shortcut::parse(chord).unwrap();
            self.ctx.input.command = key.mods.ctrl || key.mods.cmd;
            self.ctx.input.shift = key.mods.shift;
            self.ctx.input.push_shortcut(key);
            self.ctx.frame(&mut self.surface, &mut self.app);
            self.ctx.input.command = false;
            self.ctx.input.shift = false;
            self.settle();
        }
        fn input(&mut self, text: &str) {
            self.app.editor_focus();
            self.settle();
            self.ctx.input.text.push_str(text);
            self.settle();
        }
        fn open_tree(&mut self) {
            let menu = if self.app.prefs.english {
                "Plugins"
            } else {
                "插件"
            };
            self.click(menu, Role::MenuItem);
            self.click("JSON Tools", Role::MenuItem);
            self.click("JSON tree viewer", Role::MenuItemCheckBox);
        }
        fn query(&mut self, q: &str) {
            let (field, button) = if self.app.prefs.english {
                ("Tree query", "Query")
            } else {
                ("树查询", "查询")
            };
            self.set(field, Role::TextInput, q);
            self.click(button, Role::Button);
        }
        fn refresh(&mut self) {
            let label = if self.app.prefs.english {
                "Refresh tree"
            } else {
                "刷新当前文档 / 选区"
            };
            self.click(label, Role::Button);
        }
    }
    fn batch_preview(d: &mut Desktop, path: &str, replacement: &str) {
        d.click("Batch replace by path", Role::Button);
        d.set("Source node path", Role::TextInput, path);
        d.set(
            "Batch replacement JSON",
            Role::MultilineTextInput,
            replacement,
        );
        d.click("Preview batch replacement", Role::Button);
    }
    #[test]
    fn batch_edit_cpui_preview_cancel_apply_one_undo_redo() {
        let mut d = Desktop::new(1050., 785., true);
        let source = "prefix\r\n/*keep*/ [{\"金额\":1e999},{\"金额\":2},{\"金额\":0},]\r\nsuffix";
        let start = source.find("/*keep*/").unwrap();
        let end = source.find("\r\nsuffix").unwrap();
        d.app.json_tools.load(&d.app.dir);
        d.app.json_tools.jsonc_read = true;
        d.app.doc_mut().replace_range(0..0, source).unwrap();
        d.app.doc_mut().set_selection(start, end).unwrap();
        d.settle();
        d.open_tree();
        let rev = d.app.doc().revision();
        batch_preview(&mut d, "@[@.`金额` > 0].`金额`", r#""甲\r\n😀""#);
        assert!(d.app.json_tree_dock.batch.preview.is_some());
        assert_eq!(d.app.doc().text(), source);
        assert_eq!(d.app.doc().revision(), rev);
        d.click("Cancel batch replacement", Role::Button);
        assert!(d.app.json_tree_dock.batch.preview.is_none());
        assert_eq!(d.app.doc().selection(), start..end);
        batch_preview(&mut d, "@[@.`金额` > 0].`金额`", r#""甲\r\n😀""#);
        d.click("Apply batch replacement", Role::Button);
        let expected = source
            .replace("1e999", r#""甲\r\n😀""#)
            .replace(":2}", r#":"甲\r\n😀"}"#);
        assert_eq!(d.app.doc().text(), expected);
        assert!(d.app.json_tree_dock.stale);
        d.app.editor_focus();
        d.settle();
        d.shortcut("mod-z");
        assert_eq!(d.app.doc().text(), source);
        d.shortcut("mod-y");
        assert_eq!(d.app.doc().text(), expected);
    }
    #[test]
    fn batch_edit_cpui_rejects_bad_and_stale_previews() {
        let mut d = Desktop::new(1050., 785., true);
        let source = "[{\"x\":1,},{\"x\":2}]";
        d.app.json_tools.load(&d.app.dir);
        d.app.json_tools.jsonc_read = true;
        d.app.doc_mut().replace_range(0..0, source).unwrap();
        d.app.doc_mut().set_selection(0, 0).unwrap();
        d.settle();
        d.open_tree();
        let rev = d.app.doc().revision();
        for (path, replacement) in [
            ("@[:]", "0"),
            ("@[:].x", "01"),
            ("@[:].missing", "0"),
            ("@[:].x = 0", "0"),
        ] {
            batch_preview(&mut d, path, replacement);
            assert!(d.app.json_tree_dock.batch.preview.is_none(), "{path}");
            d.click("Cancel batch replacement", Role::Button);
            assert_eq!(d.app.doc().revision(), rev);
        }
        batch_preview(&mut d, "@[:].x", "3");
        assert!(d.app.json_tree_dock.batch.preview.is_some());
        d.app.doc_mut().set_selection(1, 1).unwrap();
        d.settle();
        assert!(d.app.json_tree_dock.batch.preview.is_none());
        assert_eq!(d.app.doc().text(), source);
        batch_preview(&mut d, "@[:].x", "3");
        assert!(d.app.json_tree_dock.batch.preview.is_some());
        d.app.tab_mut().read_only = true;
        d.settle();
        assert!(d.app.json_tree_dock.batch.preview.is_none());
        d.app.tab_mut().read_only = false;
        d.settle();
        batch_preview(&mut d, "@[:].x", "3");
        assert!(d.app.json_tree_dock.batch.preview.is_some());
        assert!(d.app.plugins.set_enabled("cpnotepad-json-tools", false));
        assert!(d.app.plugins.set_enabled("cpnotepad-json-tools", true));
        d.settle();
        assert!(d.app.json_tree_dock.batch.preview.is_none());
        assert!(d.app.json_tree_dock.stale);
        assert_eq!(d.app.doc().revision(), rev);
        assert_eq!(d.app.doc().text(), source);
    }
    #[test]
    fn batch_edit_cpui_expression_and_source_first_route() {
        let mut d = Desktop::new(1050., 785., true);
        let source = r#"[{"x":1},{"x":2},{"x":3}]"#;
        d.app.doc_mut().replace_range(0..0, source).unwrap();
        d.app.doc_mut().set_selection(0, 0).unwrap();
        d.settle();
        d.open_tree();
        d.query("@[0].x");
        assert!(d.app.json_tree_dock.computed.is_none());
        d.query("@[0].x + 1");
        assert_eq!(d.app.json_tree_dock.computed.as_ref().unwrap().1, "2");
        assert_eq!(d.app.doc().text(), source);
        assert!(
            d.ctx
                .accessibility()
                .nodes
                .into_iter()
                .all(|(_, n)| n.label() != Some("Edit node"))
        );
        d.click("Reset", Role::Button);
        d.click("Batch replace by path", Role::Button);
        d.set("Source node path", Role::TextInput, "@[:].x");
        d.click("Per-node expression", Role::Button);
        d.set(
            "Per-node replacement expression",
            Role::MultilineTextInput,
            "@ + 10",
        );
        d.click("Preview batch replacement", Role::Button);
        assert!(d.app.json_tree_dock.batch.preview.is_some());
        assert_eq!(d.app.doc().text(), source);
        d.click("Apply batch replacement", Role::Button);
        assert_eq!(d.app.doc().text(), r#"[{"x":11},{"x":12},{"x":13}]"#);
        d.app.editor_focus();
        d.settle();
        d.shortcut("mod-z");
        assert_eq!(d.app.doc().text(), source);
        d.refresh();
        d.click("Batch replace by path", Role::Button);
        d.set("Source node path", Role::TextInput, "@[:].x");
        d.click("Per-node expression", Role::Button);
        d.set(
            "Per-node replacement expression",
            Role::MultilineTextInput,
            "@ = 10",
        );
        d.click("Preview batch replacement", Role::Button);
        assert!(d.app.json_tree_dock.batch.preview.is_none());
        assert_eq!(d.app.doc().text(), source);
    }
    #[test]
    fn batch_edit_cpui_overlap_and_match_budget() {
        let mut d = Desktop::new(1050., 785., true);
        let source = format!(
            "{{\"x\":{{\"x\":1}},\"list\":[{}]}}",
            vec!["0"; 257].join(",")
        );
        d.app.doc_mut().replace_range(0..0, &source).unwrap();
        d.app.doc_mut().set_selection(0, 0).unwrap();
        d.settle();
        d.open_tree();
        for path in ["@..x", "@.list[:]"] {
            batch_preview(&mut d, path, "1");
            assert!(d.app.json_tree_dock.batch.preview.is_none(), "{path}");
            d.click("Cancel batch replacement", Role::Button);
            assert_eq!(d.app.doc().text(), source);
        }
        d.click("Batch replace by path", Role::Button);
        d.set("Source node path", Role::TextInput, "@.list[:17]");
        d.click("Per-node expression", Role::Button);
        d.set(
            "Per-node replacement expression",
            Role::MultilineTextInput,
            "@ + 1",
        );
        d.click("Preview batch replacement", Role::Button);
        assert!(d.app.json_tree_dock.batch.preview.is_none());
        assert_eq!(d.app.doc().text(), source);
    }
    #[test]
    fn batch_edit_cpui_rejects_undo_epoch_and_switched_tab_before_next_frame() {
        let mut d = Desktop::new(1050., 785., true);
        let source = "[1,2]";
        d.app.doc_mut().replace_range(0..0, source).unwrap();
        d.app.doc_mut().set_selection(0, 0).unwrap();
        d.settle();
        d.open_tree();
        batch_preview(&mut d, "@[:]", "3");
        assert!(d.app.json_tree_dock.batch.preview.is_some());
        d.app.doc_mut().replace_range(1..2, "9").unwrap();
        assert!(d.app.doc_mut().undo());
        assert_eq!(d.app.doc().text(), source);
        assert!(d.app.apply_json_batch().is_err());
        assert_eq!(d.app.doc().text(), source);
        d.settle();
        d.refresh();
        batch_preview(&mut d, "@[:]", "3");
        assert!(d.app.json_tree_dock.batch.preview.is_some());
        d.app.new_tab();
        assert!(d.app.apply_json_batch().is_err());
        assert_eq!(d.app.doc().text(), "");
        d.app.activate(0);
        assert_eq!(d.app.doc().text(), source);
    }
    #[test]
    fn batch_edit_cpui_preview_pages_include_final_change_before_apply() {
        let mut d = Desktop::new(880., 710., true);
        let source = "[0,1,2,3,4,5,6,7,8,9,10]";
        d.app.doc_mut().replace_range(0..0, source).unwrap();
        d.app.doc_mut().set_selection(0, 0).unwrap();
        d.settle();
        d.open_tree();
        let rev = d.app.doc().revision();
        batch_preview(&mut d, "@[:]", "99");
        let has_label = |d: &Desktop, label: &str| {
            d.ctx
                .accessibility()
                .nodes
                .into_iter()
                .any(|(_, n)| n.label() == Some(label) || n.value() == Some(label))
        };
        assert!(has_label(&d, "1/3"));
        assert!(has_label(&d, "1. /0 @ 1..2"));
        assert!(!has_label(&d, "11. /10 @ 21..23"));
        d.click("Next replacement preview page", Role::Button);
        assert!(has_label(&d, "2/3"));
        assert!(has_label(&d, "6. /5 @ 11..12"));
        d.click("Next replacement preview page", Role::Button);
        assert!(has_label(&d, "3/3"));
        assert!(has_label(&d, "11. /10 @ 21..23"));
        assert!(has_label(&d, "- 10"));
        assert!(has_label(&d, "+ 99"));
        assert!(has_label(&d, "Apply batch replacement"));
        assert_eq!(d.app.doc().text(), source);
        assert_eq!(d.app.doc().revision(), rev);
        d.click("Previous replacement preview page", Role::Button);
        assert!(has_label(&d, "2/3"));
        d.click("Cancel batch replacement", Role::Button);
        assert_eq!(d.app.doc().text(), source);
        assert_eq!(d.app.doc().revision(), rev);
        assert!(d.app.json_tree_dock.batch.preview.is_none());
    }
    #[test]
    fn real_dock_layout_snapshot_in_both_appearances() {
        let doc = "{\n  \"items\": [\n    {\"name\": \"Tea\", \"price\": 8.50},\n    {\"name\": \"咖啡\", \"price\": 12.00}\n  ],\n  \"currency\": \"CNY\"\n}";
        for (en, width, side) in [(true, 1100., 340.), (false, 650., 230.)] {
            let mut d = Desktop::new(width, 730., en);
            d.app.doc_mut().replace_range(0..0, doc).unwrap();
            d.app.side_width = side;
            d.open_tree();
            d.query("@.items[:].name");
            d.settle();
            assert!(d.app.dock_current() && d.app.modal == Modal::None);
            let shot = d.surface.snapshot();
            assert!(shot.pixels.iter().filter(|c| **c != shot.pixels[0]).count() > 4000);
            if let Some(dir) = std::env::var_os("NCP_TEST_OUTPUT") {
                let folder = std::path::PathBuf::from(dir);
                std::fs::create_dir_all(&folder).unwrap();
                let name = if en {
                    "json-tree-dock-en-light.png"
                } else {
                    "json-tree-dock-zh-compact.png"
                };
                let file = std::fs::File::create(folder.join(name)).unwrap();
                let mut encoder = png::Encoder::new(file, shot.width, shot.height);
                encoder.set_color(png::ColorType::Rgb);
                encoder.set_depth(png::BitDepth::Eight);
                let rgb = shot
                    .pixels
                    .iter()
                    .flat_map(|pixel| [(*pixel >> 16) as u8, (*pixel >> 8) as u8, *pixel as u8])
                    .collect::<Vec<_>>();
                encoder
                    .write_header()
                    .unwrap()
                    .write_image_data(&rgb)
                    .unwrap();
            }
        }
    }

    #[test]
    fn json5_dock_preserves_noncanonical_source_positions_and_rejects_nonfinite_computation() {
        let mut d = Desktop::new(1040., 780., true);
        d.app.json_tools.load(&d.app.dir);
        d.app.json_tools.json5_read = true;
        let doc = "{ 名称:'原始值', 数组:[+0x10,.5,], }";
        d.app.doc_mut().replace_range(0..0, doc).unwrap();
        d.open_tree();
        d.query("@.`名称`");
        d.click("Go to selected node", Role::Button);
        assert_eq!(d.app.doc().selected_text(), "'原始值'");
        d.query("sum(@.`数组`)");
        assert_eq!(d.app.json_tree_dock.computed.as_ref().unwrap().1, "16.5");
        d.app
            .doc_mut()
            .replace_range(0..doc.len(), "{a:[Infinity, 1]}")
            .unwrap();
        d.app.doc_mut().set_selection(0, 0).unwrap();
        d.settle();
        d.refresh();
        d.query("sum(@.a)");
        assert!(d.app.json_tree_dock.computed.is_none());
        assert_eq!(d.app.doc().text(), "{a:[Infinity, 1]}");
        assert!(!d.app.json_tree_dock.session.status.is_empty());
    }
    #[test]
    fn computed_queries_have_no_source_location_and_open_only_on_request() {
        let mut d = Desktop::new(1040., 780., true);
        let doc = r#"{"a":[9007199254740993,1.5,-0.5]}"#;
        d.app.doc_mut().replace_range(0..0, doc).unwrap();
        let src = d.app.tab().id;
        let rev = d.app.doc().revision();
        d.open_tree();
        d.query("sum(@.a)");
        assert_eq!(
            d.app.json_tree_dock.computed.as_ref().unwrap().1,
            "9007199254740994"
        );
        assert_eq!(d.app.tab().id, src);
        assert_eq!(d.app.doc().revision(), rev);
        assert!(
            d.app
                .json_tree_dock
                .session
                .tree_matches
                .as_ref()
                .unwrap()
                .is_empty()
        );
        d.click("Open result in new tab", Role::Button);
        assert_ne!(d.app.tab().id, src);
        assert_eq!(d.app.doc().text(), "9007199254740994");
        let i = d.app.tabs.iter().position(|t| t.id == src).unwrap();
        d.app.activate(i);
        assert_eq!(d.app.doc().text(), doc);
        assert_eq!(d.app.doc().revision(), rev);
    }
    #[test]
    fn source_comparison_and_grouping_do_not_round_large_decimals_or_edit_buffer() {
        let mut d = Desktop::new(1050., 785., true);
        let source = r#"[{"group":"甲","amount":1e999},{"group":"甲","amount":1},{"group":"乙","amount":-1e1000}]"#;
        d.app.doc_mut().replace_range(0..0, source).unwrap();
        let original = d.app.tab().id;
        let revision = d.app.doc().revision();
        d.open_tree();
        d.query("@[@.amount >= 10e998].amount");
        d.click("Go to selected node", Role::Button);
        assert_eq!(d.app.doc().selected_text(), "1e999");
        d.query("group_by(@,group)");
        let groups = d.app.json_tree_dock.computed.as_ref().unwrap().1.clone();
        assert!(
            groups.contains(r#""甲":[{"group":"甲","amount":1e999},{"group":"甲","amount":1}]"#)
        );
        assert!(groups.contains(r#""乙":[{"group":"乙","amount":-1e1000}]"#));
        d.click("Open result in new tab", Role::Button);
        assert_ne!(d.app.tab().id, original);
        assert_eq!(d.app.doc().text(), groups);
        let i = d.app.tabs.iter().position(|t| t.id == original).unwrap();
        d.app.activate(i);
        assert_eq!(d.app.doc().text(), source);
        assert_eq!(d.app.doc().revision(), revision);
    }
    #[test]
    fn actual_menu_json_tree_dock_preserves_jsonc_and_one_undo_then_revalidates() {
        let mut d = Desktop::new(1000., 710., true);
        let source = "/*keep*/ {\"items\":[{\"name\":\"old\"},{\"name\":\"two\"}],\"x\":1,}";
        d.app.json_tools.load(&d.app.dir);
        d.app.json_tools.jsonc_read = true;
        d.app.doc_mut().replace_range(0..0, source).unwrap();
        d.app.doc_mut().set_selection(0, 0).unwrap();
        d.settle();
        d.open_tree();
        assert_eq!(d.app.side, Side::JsonTree);
        assert_eq!(d.app.modal, Modal::None);
        assert!(d.app.tab().view.rect.x >= 150.);
        d.query("@.items[0].name");
        let session = &d.app.json_tree_dock.session;
        assert_eq!(session.nodes[session.tree_selected].path, "/items/0/name");
        assert_eq!(
            d.click("Copy value", Role::Button).clipboard.as_deref(),
            Some("\"old\"")
        );
        assert_eq!(
            d.click("Copy node path", Role::Button).clipboard.as_deref(),
            Some("/items/0/name")
        );
        d.click("Go to selected node", Role::Button);
        assert_eq!(d.app.doc().selected_text(), "\"old\"");
        assert!(d.app.dock_current());
        d.click("Edit node", Role::Button);
        d.set(
            "Replacement JSON value",
            Role::MultilineTextInput,
            "\"changed\"",
        );
        d.click("Replace node", Role::Button);
        assert_eq!(d.app.doc().text(), source.replace("old", "changed"));
        assert!(d.app.dock_current());
        d.app.editor_focus();
        d.settle();
        d.shortcut("mod-z");
        assert_eq!(d.app.doc().text(), source);
        assert!(d.app.json_tree_dock.stale);
        assert!(d.app.json_tree_dock.session.nodes.is_empty());
        assert_eq!(d.app.side, Side::JsonTree);
        // Editor input and tab navigation continue with the sidebar open.
        d.app
            .doc_mut()
            .set_selection(source.len(), source.len())
            .unwrap();
        d.input(" ");
        assert_eq!(d.app.doc().text(), format!("{source} "));
        d.shortcut("mod-n");
        assert_eq!(d.app.side, Side::JsonTree);
        assert!(d.app.json_tree_dock.stale);
        d.input("[{\"v\":1},{\"v\":2}]");
        d.app.doc_mut().set_selection(0, 0).unwrap();
        d.settle();
        d.refresh();
        assert!(d.app.dock_current());
        // A parser setting change invalidates even unchanged source bytes.
        d.app.json_tools.jsonc_read = false;
        d.settle();
        assert!(d.app.json_tree_dock.stale);
        assert!(d.app.json_tree_dock.session.nodes.is_empty());
        d.refresh();
        assert!(d.app.dock_current());
        d.query("@[0].v");
        d.click("Edit node", Role::Button);
        d.set("Replacement JSON value", Role::MultilineTextInput, "999");
        // Selection changed without revision change; old draft must disappear.
        let rev = d.app.doc().revision();
        d.app.doc_mut().set_selection(0, 1).unwrap();
        d.settle();
        assert_eq!(d.app.doc().revision(), rev);
        assert!(d.app.json_tree_dock.stale);
        assert!(d.app.json_tree_dock.session.tree_edit.is_none());
        assert_eq!(d.app.doc().text(), "[{\"v\":1},{\"v\":2}]");
        d.app.doc_mut().set_selection(0, 0).unwrap();
        d.settle();
        d.refresh();
        d.query("@");
        d.click("Export selected subtree to CSV", Role::Button);
        assert_eq!(d.app.side, Side::JsonTree);
        assert!(d.app.json_tree_dock.stale);
        assert!(d.app.doc().text().contains("v"));
        assert!(d.app.tabs[1].doc.text().contains("\"v\":1"));
        assert!(d.app.tabs[0].doc.text().contains("/*keep*/"));
        // Disable closes; reenabling is not an automatic opening or stale replay.
        assert!(d.app.plugins.set_enabled("cpnotepad-json-tools", false));
        d.app.apply_settings();
        d.settle();
        assert_eq!(d.app.side, Side::None);
        assert!(d.app.json_tree_dock.session.nodes.is_empty());
        assert!(d.app.plugins.set_enabled("cpnotepad-json-tools", true));
        d.app.plugin_command("cpnotepad-json-tools.tree");
        d.settle();
        assert_eq!(d.app.side, Side::JsonTree);
        d.app.remove_plugin("cpnotepad-json-tools").unwrap();
        d.settle();
        assert_eq!(d.app.side, Side::None);
    }
    #[test]
    fn actual_narrow_chinese_dark_dock_query_focus_switch_refresh_and_close() {
        let mut d = Desktop::new(640., 390., false);
        d.input("{\"x\":[1,2],\"y\":true}");
        d.app.doc_mut().set_selection(0, 0).unwrap();
        d.settle();
        d.open_tree();
        assert_eq!(d.app.modal, Modal::None);
        assert!(d.app.dark_now);
        assert!(d.app.tab().view.rect.w > 240.);
        d.query("@.x[:]");
        assert_eq!(
            d.app.json_tree_dock.session.nodes[d.app.json_tree_dock.session.tree_selected].path,
            "/x/0"
        );
        d.action("树查询", Role::TextInput, Action::Focus, None);
        assert!(d.app.json_tree_dock_input_focused());
        d.set("树查询", Role::TextInput, "@.y");
        d.ctx.input.push_key(cpui::Key::Enter);
        d.settle();
        assert_eq!(
            d.app.json_tree_dock.session.nodes[d.app.json_tree_dock.session.tree_selected].path,
            "/y"
        );
        let before = d.app.doc().text().to_owned();
        d.shortcut("mod-d");
        assert_eq!(d.app.doc().text(), before);
        d.shortcut("mod-n");
        assert_eq!(d.app.side, Side::JsonTree);
        assert!(d.app.json_tree_dock.stale);
        d.input("[1,2,3]");
        d.refresh();
        assert!(d.app.dock_current());
        d.shortcut("ctrl-pagedown");
        assert_eq!(d.app.doc().text(), before);
        assert_eq!(d.app.side, Side::JsonTree);
        assert!(d.app.json_tree_dock.stale);
        d.app.doc_mut().set_selection(0, 0).unwrap();
        d.settle();
        d.refresh();
        assert!(d.app.dock_current());
        d.click("关闭 JSON 树", Role::Button);
        assert_eq!(d.app.side, Side::None);
        assert_eq!(d.app.modal, Modal::None);
    }
    #[test]
    fn dock_pagination_children_selection_and_converter_are_independent() {
        let mut d = Desktop::new(940., 650., true);
        let source = serde_json::to_string(&(0..180).collect::<Vec<_>>()).unwrap();
        d.input(&source);
        d.app.doc_mut().set_selection(0, 0).unwrap();
        d.settle();
        d.open_tree();
        d.click("Next tree page", Role::Button);
        assert_eq!(d.app.json_tree_dock.session.page, 1);
        let node = d
            .app
            .json_tree_dock
            .session
            .nodes
            .iter()
            .find(|n| n.path == "/150")
            .unwrap();
        let label = format!("Select node /150 @ {}", node.range.start);
        d.click(&label, Role::Button);
        assert_eq!(
            d.click("Copy value", Role::Button).clipboard.as_deref(),
            Some("150")
        );
        d.query("@");
        d.click("Select children", Role::Button);
        assert_eq!(d.app.doc().text(), source);
        assert!(d.app.tab().multi.active(d.app.doc()));
        assert!(d.app.json_tree_dock.stale);
        d.app.side = Side::Converter;
        d.settle();
        assert!(d.app.json_tree_dock.session.nodes.is_empty());
        assert_eq!(d.app.side, Side::Converter);
    }
}
