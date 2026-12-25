// SPDX-License-Identifier: MIT
//! Host-owned preview of explicitly requested replacements of source JSON nodes.
use super::{Editor, Interaction, j};
use cpui::Ui;
use std::ops::Range;

const MAX_MATCHES: usize = 256;
const PREVIEW_PAGE_SIZE: usize = 5;
const MAX_BATCH_BYTES: usize = 256 * 1024;
// Bound total evaluator work as well as each independent AST's own budget.
const MAX_EXPR_MATCHES: usize = 16;
const MAX_EXPR_SOURCE: usize = 64 * 1024;

#[derive(Default)]
pub(super) struct BatchEditor {
    pub(super) open: bool,
    path: String,
    replacement: String,
    expression: bool,
    pub(super) preview: Option<Preview>,
}
struct Change {
    absolute: Range<usize>,
    path: String,
    old: String,
    new: String,
}
pub(super) struct Preview {
    tab: u64,
    revision: u64,
    epoch: u64,
    approval: u64,
    parser: u8,
    anchor: usize,
    caret: usize,
    eol: String,
    scope: Range<usize>,
    source: String,
    matched: usize,
    page: usize,
    changes: Vec<Change>,
}
fn snippet(s: &str) -> String {
    let mut chars = s.chars();
    let mut escaped = String::new();
    for c in chars.by_ref().take(80) {
        // Escape controls, delimiters and bidi/invisible characters as plain text.
        escaped.extend(c.escape_default());
    }
    if chars.next().is_some() {
        escaped.push_str("…");
    }
    escaped
}

impl Preview {
    pub(super) fn metadata_current(&self, editor: &Editor) -> bool {
        let doc = editor.doc();
        !editor.tab().read_only
            && editor.tab().id == self.tab
            && doc.revision() == self.revision
            && doc.content_epoch() == self.epoch
            && doc.anchor() == self.anchor
            && doc.cursor() == self.caret
            && doc.eol().as_str() == self.eol
            && editor.json_read_mode() == self.parser
            && editor.plugins.approval_epoch() == self.approval
    }
}
impl BatchEditor {
    pub(super) fn begin(&mut self, query: &str) {
        *self = Self {
            open: true,
            path: query.to_owned(),
            replacement: String::from("null"),
            expression: false,
            preview: None,
        };
    }
    pub(super) fn render(
        &mut self,
        ui: &mut Ui<'_>,
        english: bool,
        editable: bool,
        focused: &mut bool,
    ) -> Option<Interaction> {
        let tr = |zh: &'static str, en: &'static str| if english { en } else { zh };
        ui.text(tr("按路径批量替换", "Batch replace by path"))
            .font_semibold()
            .w_fill();
        let mut action = None;
        if let Some(preview) = &mut self.preview {
            ui.text(format!(
                "{}: {}",
                tr("待替换节点", "Nodes to replace"),
                preview.changes.len()
            ))
            .font_semibold()
            .w_fill();
            ui.text(format!(
                "{}: {}",
                tr("总匹配", "Total matches"),
                preview.matched
            ))
            .muted()
            .text_sm()
            .w_fill();
            ui.text(tr(
                "仅替换所列原文节点，不保存文件。点击应用后可一次撤销。",
                "Only matched source nodes change; no file is saved. Apply creates one undo step.",
            ))
            .text_sm()
            .muted()
            .w_fill();
            // Place confirmation controls above the bounded, scrolling change list.
            // Every changed node is reachable via pagination; unchanged matches
            // are counted but cannot cause an edit.
            if ui
                .button(tr("应用批量替换", "Apply batch replacement"))
                .primary()
                .w_fill()
                .disabled(!editable)
                .clicked()
            {
                action = Some(Interaction::ApplyBatch);
            }
            if ui
                .button(tr("取消批量替换", "Cancel batch replacement"))
                .outline()
                .w_fill()
                .clicked()
            {
                action = Some(Interaction::CancelBatch);
            }
            let pages = preview.changes.len().max(1).div_ceil(PREVIEW_PAGE_SIZE);
            preview.page = preview.page.min(pages - 1);
            ui.row().w_fill().gap(3).children(|ui| {
                if ui
                    .button("‹")
                    .small()
                    .outline()
                    .disabled(preview.page == 0)
                    .aria_label(tr("上一页替换预览", "Previous replacement preview page"))
                    .clicked()
                {
                    preview.page -= 1;
                }
                ui.spacer();
                ui.text(format!("{}/{}", preview.page + 1, pages)).text_sm();
                ui.spacer();
                if ui
                    .button("›")
                    .small()
                    .outline()
                    .disabled(preview.page + 1 >= pages)
                    .aria_label(tr("下一页替换预览", "Next replacement preview page"))
                    .clicked()
                {
                    preview.page += 1;
                }
            });
            ui.text(tr("显示全部有变化的节点；未变化的匹配不列出。路径和文本仅显示前 80 字符（… 表示截断）。", "All changed nodes are available; unchanged matches are not listed. Paths and values show the first 80 characters (… means truncated).")).muted().text_sm().w_fill();
            let start = preview.page * PREVIEW_PAGE_SIZE;
            let height = (ui.window_size().1 * 0.32).clamp(90., 280.);
            ui.key(preview.page, |ui| {
                ui.scroll()
                    .w_fill()
                    .h(height)
                    .scrollbar_gutter()
                    .children(|ui| {
                        for (index, change) in preview
                            .changes
                            .iter()
                            .enumerate()
                            .skip(start)
                            .take(PREVIEW_PAGE_SIZE)
                        {
                            ui.text(format!(
                                "{}. {} @ {}..{}",
                                index + 1,
                                snippet(&change.path),
                                change.absolute.start,
                                change.absolute.end
                            ))
                            .mono()
                            .text_sm()
                            .w_fill();
                            ui.text(format!("- {}", snippet(&change.old)))
                                .mono()
                                .text_sm()
                                .w_fill();
                            ui.text(format!("+ {}", snippet(&change.new)))
                                .mono()
                                .text_sm()
                                .w_fill();
                        }
                    });
            });
        } else {
            ui.text(tr("输入有限的源节点路径和一个严格 JSON 值，或针对每个原始节点计算表达式。预览不会修改文档。", "Enter one source path and a strict JSON value, or evaluate a bounded expression separately against each original node. Preview never edits the document.")).text_sm().muted().w_fill();
            ui.row().w_fill().gap(3).children(|ui| {
                if ui
                    .button(tr("JSON 值", "Literal JSON"))
                    .small()
                    .w_fill()
                    .variant(if self.expression {
                        cpui::ButtonVariant::Outline
                    } else {
                        cpui::ButtonVariant::Primary
                    })
                    .clicked()
                    && self.expression
                {
                    self.expression = false;
                    self.replacement = "null".into();
                }
                if ui
                    .button(tr("逐节点表达式", "Per-node expression"))
                    .small()
                    .w_fill()
                    .variant(if self.expression {
                        cpui::ButtonVariant::Primary
                    } else {
                        cpui::ButtonVariant::Outline
                    })
                    .clicked()
                    && !self.expression
                {
                    self.expression = true;
                    self.replacement = "@".into();
                }
            });
            let r = ui
                .text_input(&mut self.path)
                .max_length(4096)
                .aria_label(tr("源节点路径", "Source node path"))
                .w_fill()
                .response();
            *focused |= r.focused();
            let r = ui
                .textarea(&mut self.replacement)
                .max_length(if self.expression {
                    4096
                } else {
                    MAX_BATCH_BYTES
                })
                .multiline(4)
                .mono()
                .aria_label(if self.expression {
                    tr("逐节点替换表达式", "Per-node replacement expression")
                } else {
                    tr("批量替换 JSON", "Batch replacement JSON")
                })
                .w_fill()
                .response();
            *focused |= r.focused();
            if ui
                .button(tr("预览批量替换", "Preview batch replacement"))
                .outline()
                .w_fill()
                .disabled(!editable)
                .clicked()
            {
                action = Some(Interaction::PreviewBatch);
            }
        }
        if self.preview.is_none()
            && ui
                .button(tr("取消批量替换", "Cancel batch replacement"))
                .outline()
                .w_fill()
                .clicked()
        {
            action = Some(Interaction::CancelBatch);
        }
        action
    }
}

impl Editor {
    pub(super) fn prepare_json_batch(&mut self) -> Result<(), String> {
        self.json_tree_dock.batch.preview = None;
        if !self.dock_current() || self.tab().read_only || !self.json_tree_dock.batch.open {
            return Err("Source changed or is read-only".into());
        }
        let dock = &self.json_tree_dock;
        let session = &dock.session;
        let (_, _, base) = session.source.ok_or("No tree source")?;
        let end = session.nodes.first().ok_or("Empty tree")?.range.end;
        let scope = base..base.checked_add(end).ok_or("Invalid source range")?;
        let source = self
            .doc()
            .text()
            .get(scope.clone())
            .ok_or("Invalid source range")?;
        if source.len() > j::MAX_INPUT {
            return Err("Source exceeds 1 MiB".into());
        }
        let path = dock.batch.path.trim();
        if !path.starts_with('@') || path.len() > 4096 {
            return Err("Enter one source-node path beginning with @".into());
        }
        let indices = self.json_query_source(source, &session.nodes, path)?;
        if indices.is_empty() || indices.len() > MAX_MATCHES {
            return Err("No matches or more than 256 matching source nodes".into());
        }
        let matched = indices.len();
        let expression = dock.batch.expression;
        let raw = &dock.batch.replacement;
        if expression && (matched > MAX_EXPR_MATCHES || raw.len() > 4096) {
            return Err(
                "Expression replacement supports at most 16 matches and a 4 KiB expression".into(),
            );
        }
        if raw.len().saturating_mul(indices.len()) > MAX_BATCH_BYTES {
            return Err("Combined replacement input exceeds 256 KiB".into());
        }
        let mut selected = indices
            .into_iter()
            .map(|i| session.nodes.get(i).ok_or("Invalid node index"))
            .collect::<Result<Vec<_>, _>>()?;
        selected.sort_unstable_by_key(|n| (n.range.start, n.range.end));
        if selected
            .windows(2)
            .any(|w| w[0].range.end > w[1].range.start)
            || selected.iter().map(|n| n.range.len()).sum::<usize>() > MAX_BATCH_BYTES
        {
            return Err("Overlapping/parent-child nodes or selected source exceeds 256 KiB".into());
        }
        if expression && selected.iter().map(|n| n.range.len()).sum::<usize>() > MAX_EXPR_SOURCE {
            return Err("Combined expression source exceeds 64 KiB".into());
        }
        let mut changes = Vec::with_capacity(selected.len());
        let mut output_bytes = 0usize;
        let mut proposed_len = source.len();
        let eol = self.doc().eol().as_str();
        for n in selected {
            let old = source
                .get(n.range.clone())
                .ok_or("Invalid node source range")?;
            let new = if expression {
                // Each @ binds to exactly this original strict value. The
                // evaluator has no document/host capability or offset output.
                let original_nodes = j::tree(old)?;
                let calculated = j::expression_result_json(old, &original_nodes, raw)?;
                j::node_replacement(old, &calculated, eol)?
            } else {
                j::node_replacement(old, raw, eol)?
            };
            output_bytes += new.len();
            proposed_len = proposed_len
                .checked_sub(old.len())
                .and_then(|x| x.checked_add(new.len()))
                .ok_or("Invalid replacement size")?;
            if output_bytes > MAX_BATCH_BYTES || proposed_len > j::MAX_INPUT {
                return Err("Proposed result exceeds batch limits".into());
            }
            if old != new {
                changes.push(Change {
                    absolute: base + n.range.start..base + n.range.end,
                    path: n.path.clone(),
                    old: old.to_owned(),
                    new,
                });
            }
        }
        if changes.is_empty() {
            return Err("All matched nodes are unchanged".into());
        }
        let mut proposed = String::with_capacity(proposed_len);
        let mut last = 0;
        for c in &changes {
            let start = c.absolute.start - base;
            proposed.push_str(&source[last..start]);
            proposed.push_str(&c.new);
            last = c.absolute.end - base;
        }
        proposed.push_str(&source[last..]);
        // Validate the complete proposed scope using the same parser; each old
        // and replacement node has separately passed strict JSON validation.
        let nodes = self.json_tree_nodes(&proposed)?;
        let mut delta = 0isize;
        for c in &changes {
            let start = (c.absolute.start - base)
                .checked_add_signed(delta)
                .ok_or("Invalid proposed range")?;
            if !nodes
                .iter()
                .any(|n| n.path == c.path && n.range == (start..start + c.new.len()))
            {
                return Err("Replacement does not form the expected source node".into());
            }
            delta += c.new.len() as isize - c.old.len() as isize;
        }
        let preview = Preview {
            tab: self.tab().id,
            revision: self.doc().revision(),
            epoch: self.doc().content_epoch(),
            approval: self.plugins.approval_epoch(),
            parser: self.json_read_mode(),
            anchor: self.doc().anchor(),
            caret: self.doc().cursor(),
            eol: eol.to_owned(),
            scope,
            source: source.to_owned(),
            matched,
            page: 0,
            changes,
        };
        self.json_tree_dock.batch.preview = Some(preview);
        self.json_tree_dock.session.status.clear();
        Ok(())
    }
    pub(super) fn apply_json_batch(&mut self) -> Result<(), String> {
        let preview = self
            .json_tree_dock
            .batch
            .preview
            .take()
            .ok_or("No pending batch preview")?;
        let doc = self.doc();
        if !self.dock_current()
            || !self.json_tree_dock_available()
            || self.tab().read_only
            || self.tab().id != preview.tab
            || doc.revision() != preview.revision
            || doc.content_epoch() != preview.epoch
            || doc.anchor() != preview.anchor
            || doc.cursor() != preview.caret
            || doc.eol().as_str() != preview.eol
            || self.json_read_mode() != preview.parser
            || self.plugins.approval_epoch() != preview.approval
            || doc.text().get(preview.scope.clone()) != Some(preview.source.as_str())
            || preview
                .changes
                .iter()
                .any(|c| doc.text().get(c.absolute.clone()) != Some(c.old.as_str()))
        {
            return Err("Preview expired; refresh and preview again".into());
        }
        let edits = preview
            .changes
            .into_iter()
            .map(|c| (c.absolute, c.new))
            .collect::<Vec<_>>();
        self.doc_mut()
            .replace_many(&edits, edits.len() - 1, j::MAX_INPUT)
            .map_err(|e| e.to_string())?;
        self.tab_mut().reveal();
        self.dock_invalidate();
        self.json_tree_dock.session.status = format!(
            "{} nodes replaced. One undo step. Refresh tree to continue.",
            edits.len()
        );
        self.editor_focus();
        Ok(())
    }
}
