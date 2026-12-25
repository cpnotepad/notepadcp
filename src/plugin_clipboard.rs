// SPDX-License-Identifier: MIT
//! Host-owned, foreground clipboard confirmation for reviewed pure commands.
//! No clipboard read, guest clipboard API, filesystem/network side channel,
//! or macro execution is provided. Preview data lives only until dismissal.
use crate::{
    app::{Editor, Modal},
    files::Flow,
};
use cpui::Ui;
use notepadcp_plugins::{
    ClipboardAuthorization, CommandOutput, MAX_COMMAND_INPUT, MAX_COMMAND_OUTPUT,
};

const PREVIEW_SCALARS: usize = 48;
pub(crate) struct PendingClipboard {
    authorization: ClipboardAuthorization,
    tab_id: u64,
    revision: u64,
    epoch: u64,
    anchor: usize,
    cursor: usize,
    input: String,
    output: String,
    chars: usize,
    head: String,
    tail: Option<String>,
}
fn escaped(chars: impl IntoIterator<Item = char>) -> String {
    let mut out = String::new();
    for c in chars {
        if c.is_control()
            || matches!(c,
            '\u{00ad}'|'\u{034f}'|'\u{061c}'|'\u{180e}'|
            '\u{200b}'..='\u{200f}'|'\u{2028}'..='\u{202e}'|
            '\u{2060}'..='\u{206f}'|'\u{feff}'|'\u{fff9}'..='\u{fffb}'|
            '\u{e0000}'..='\u{e007f}')
        {
            match c {
                '\n' => out.push_str("\\n"),
                '\r' => out.push_str("\\r"),
                '\t' => out.push_str("\\t"),
                _ => {
                    use std::fmt::Write;
                    let _ = write!(out, "\\u{{{:x}}}", c as u32);
                }
            }
        } else if matches!(c, '\\' | '"') {
            out.push('\\');
            out.push(c);
        } else {
            out.extend(c.escape_debug());
        }
    }
    out
}
impl Editor {
    pub(crate) fn try_plugin_clipboard(&mut self, id: &str) -> bool {
        // Intercept every approved clipboard output before generic replacement
        // handlers. A disabled command is absent from the registry and cannot
        // fall through to a different action with that ID.
        if !self
            .plugins
            .commands()
            .any(|c| c.id == id && c.output == CommandOutput::CopyText)
        {
            return false;
        }
        if self.recording {
            self.notify(self.tr(
                "录制宏时不能使用插件剪贴板命令",
                "Plugin clipboard commands are disabled while recording a macro",
            ));
            return true;
        }
        if self.closing
            || self.modal != Modal::None
            || self.picker.is_some()
            || self.flow != Flow::Idle
        {
            return true;
        }
        self.plugin_clipboard = None;
        let doc = self.doc();
        let range = doc.selection();
        if range.is_empty() || self.tab().multi.active(doc) {
            self.notify(self.tr(
                "请选择一个非空连续文本范围",
                "Select one nonempty contiguous text range",
            ));
            return true;
        }
        let input = doc.selected_text();
        if input.len() > MAX_COMMAND_INPUT || input.contains('\0') {
            self.notify(self.tr(
                "选区含 NUL 或超过 256 KiB",
                "Selection contains NUL or exceeds 256 KiB",
            ));
            return true;
        }
        let (authorization, output) = match self.plugins.prepare_clipboard_text(id, input) {
            Ok(v) => v,
            Err(e) => {
                self.notify(e.to_string());
                return true;
            }
        };
        let chars = output.chars().count();
        let head = escaped(output.chars().take(if chars <= PREVIEW_SCALARS * 2 {
            PREVIEW_SCALARS * 2
        } else {
            PREVIEW_SCALARS
        }));
        let tail = if chars > PREVIEW_SCALARS * 2 {
            Some(escaped(
                output
                    .chars()
                    .rev()
                    .take(PREVIEW_SCALARS)
                    .collect::<Vec<_>>()
                    .into_iter()
                    .rev(),
            ))
        } else {
            None
        };
        self.plugin_clipboard = Some(PendingClipboard {
            authorization,
            tab_id: self.tab().id,
            revision: doc.revision(),
            epoch: doc.content_epoch(),
            anchor: doc.anchor(),
            cursor: doc.cursor(),
            input: input.to_owned(),
            output,
            chars,
            head,
            tail,
        });
        self.prompt(Modal::PluginClipboardPreview);
        true
    }
    pub(crate) fn plugin_clipboard_valid(&self) -> bool {
        let Some(p) = &self.plugin_clipboard else {
            return false;
        };
        self.modal == Modal::PluginClipboardPreview
            && !self.closing
            && !self.recording
            && self.picker.is_none()
            && self.flow == Flow::Idle
            && self.tab().id == p.tab_id
            && !self.tab().multi.active(self.doc())
            && self.doc().revision() == p.revision
            && self.doc().content_epoch() == p.epoch
            && self.doc().anchor() == p.anchor
            && self.doc().cursor() == p.cursor
            && !self.doc().selection().is_empty()
            && self.doc().selected_text() == p.input
            && !p.output.is_empty()
            && p.output.len() <= MAX_COMMAND_OUTPUT
            && !p.output.contains('\0')
            && self
                .plugins
                .clipboard_authorization(&p.authorization.command)
                .as_ref()
                == Some(&p.authorization)
    }
    pub(crate) fn clear_plugin_clipboard_preview(&mut self) {
        self.plugin_clipboard = None;
    }
    pub(crate) fn plugin_clipboard_preview(&self, ui: &mut Ui<'_>) {
        let Some(p) = &self.plugin_clipboard else {
            return;
        };
        ui.text(format!(
            "{}: {} ({})",
            self.tr("插件", "Plugin"),
            escaped(p.authorization.plugin_name.chars()),
            p.authorization.plugin
        ))
        .font_semibold()
        .w_fill();
        ui.text(if self.prefs.english {
            format!("{} characters · {} UTF-8 bytes", p.chars, p.output.len())
        } else {
            format!("{} 个字符 · {} UTF-8 字节", p.chars, p.output.len())
        })
        .muted()
        .text_sm();
        ui.text(self.tr("只有再次确认才会将结果写入系统剪贴板。系统剪贴板（包括历史记录）可能跨设备同步。","Only explicit confirmation requests the system clipboard write. The system clipboard, including its history, may sync across devices.")).w_fill().text_sm();
        ui.text(if p.tail.is_some() {
            self.tr("开头（已转义）", "Beginning (escaped)")
        } else {
            self.tr("内容（已转义）", "Content (escaped)")
        })
        .font_medium()
        .text_sm();
        ui.text(format!(r#""{}""#, p.head))
            .mono()
            .text_sm()
            .w_fill()
            .line_clamp(3);
        if let Some(tail) = &p.tail {
            ui.text(self.tr(
                "结尾（已转义，中间省略）",
                "Ending (escaped; middle omitted)",
            ))
            .font_medium()
            .text_sm();
            ui.text(format!(r#""{}""#, tail))
                .mono()
                .text_sm()
                .w_fill()
                .line_clamp(3);
        }
    }
    pub(crate) fn confirm_plugin_clipboard(&mut self, ui: &mut Ui<'_>) {
        if !self.plugin_clipboard_valid() || !ui.window_focused() {
            self.clear_plugin_clipboard_preview();
            self.notify(self.tr(
                "选区、文档或授权已变化，未请求写入剪贴板",
                "Selection, document or approval changed. No clipboard write requested.",
            ));
            return;
        }
        let pending = self
            .plugin_clipboard
            .take()
            .expect("validated pending clipboard");
        ui.copy_text(pending.output);
        // CPUI queues the OS clipboard write after this frame; it has no
        // synchronous success response for system-level delivery.
        self.notify(self.tr(
            "已请求复制到系统剪贴板",
            "Copy to system clipboard requested",
        ));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use cpui::accesskit::{Action, ActionRequest, Role, TreeId};
    use cpui::{Context, Key, Offscreen, Shortcut};
    use serde_json::json;
    use std::{
        fs,
        time::{Duration, Instant},
    };
    const ID: &str = "copy-demo.copy";
    const SRC: &str = "before ab中文😀 after";
    struct Harness {
        e: Editor,
        ctx: Context,
        surface: Offscreen,
        root: tempfile::TempDir,
        time: Instant,
    }
    impl Harness {
        fn new() -> Self {
            let root = tempfile::tempdir().unwrap();
            let path = root.path().join("source.txt");
            fs::write(&path, SRC).unwrap();
            let mut e = Editor::open(root.path().join("profile"), true, vec![path]);
            e.prefs.english = true;
            let package = root.path().join("plugin.json");
            fs::write(&package,json!({"format":"notepadcp-plugin","id":"copy-demo","name":"Copy Demo","version":"1",
                "permissions":["commands","clipboard_write"],"commands":[
                    {"id":ID,"name":"Copy result","output":"copy_text","action":{"op":"uppercase"}},
                    {"id":"copy-demo.nul","name":"NUL","output":"copy_text","action":{"op":"insert_snippet","text":"bad\u{0}"}},
                    {"id":"copy-demo.empty","name":"Empty","output":"copy_text","action":{"op":"insert_snippet","text":""}},
                    {"id":"copy-demo.preview","name":"Preview","output":"copy_text","action":{"op":"wrap","before":"\n\u{202e}\\","after":"\r\t\u{2067}"}},
                    {"id":"copy-demo.long","name":"Long preview","output":"copy_text","action":{"op":"insert_snippet","text":format!("START{}END\n","x".repeat(200))}}
                ]}).to_string()).unwrap();
            e.inspect_plugin(&package).unwrap();
            assert!(e.plugin_review.as_ref().unwrap().info().needs_approval);
            e.plugin_command(ID);
            assert!(e.plugin_clipboard.is_none());
            e.finish_plugin_review().unwrap();
            assert!(e.prefs.plugin_approvals.contains_key("copy-demo"));
            e.modal = Modal::None;
            e.show_modal = false;
            e.set_plugin_binding(ID, "F9").unwrap();
            e.tab_mut().read_only = true;
            let mut ctx = Context::new(e.skin().ui);
            ctx.set_window_focused(true);
            let surface =
                Offscreen::with_fonts(900., 560., 1., &crate::appearance_io::editor_fonts())
                    .unwrap();
            let mut h = Self {
                e,
                ctx,
                surface,
                root,
                time: Instant::now(),
            };
            h.selection();
            h.settle_none();
            h
        }
        fn frame(&mut self) -> cpui::FrameOutput {
            self.time += Duration::from_millis(64);
            self.ctx.input.time = Some(self.time);
            self.ctx.frame(&mut self.surface, &mut self.e)
        }
        fn settle_none(&mut self) {
            for _ in 0..4 {
                assert!(self.frame().clipboard.is_none());
            }
        }
        fn selection(&mut self) {
            let a = SRC.find("ab").unwrap();
            self.e
                .doc_mut()
                .set_selection(a, a + "ab中文😀".len())
                .unwrap();
        }
        fn start(&mut self, shortcut: bool) {
            if shortcut {
                self.e.tab_mut().view.focused = true;
                self.ctx.input.push_shortcut(Shortcut::parse("f9").unwrap());
                assert!(self.frame().clipboard.is_none());
            } else {
                self.e.plugin_command(ID);
            }
            self.settle_none();
            assert_eq!(self.e.modal, Modal::PluginClipboardPreview);
            assert!(self.e.plugin_clipboard_valid());
        }
        fn click(&mut self, label: &str) -> bool {
            let (node, _) = self
                .ctx
                .accessibility()
                .nodes
                .into_iter()
                .find(|(_, n)| n.role() == Role::Button && n.label() == Some(label))
                .unwrap_or_else(|| panic!("missing {label}"));
            self.ctx.accessibility_action(ActionRequest {
                action: Action::Click,
                target_tree: TreeId::ROOT,
                target_node: node,
                data: None,
            })
        }
        fn unchanged(&self) {
            assert_eq!(self.e.doc().text(), SRC);
            assert!(!self.e.doc().is_dirty());
            assert!(!self.e.doc().can_undo());
            assert_eq!(
                fs::read_to_string(self.root.path().join("source.txt")).unwrap(),
                SRC
            );
        }
        fn cancel(&mut self) {
            assert!(self.click("Cancel"));
            self.settle_none();
            assert_eq!(self.e.modal, Modal::None);
            assert!(self.e.plugin_clipboard.is_none());
        }
    }
    #[test]
    fn foreground_preview_cancel_and_explicit_copy_writes_one_frame_only_readonly() {
        let mut h = Harness::new();
        let rev = h.e.doc().revision();
        let selection = h.e.doc().selection();
        let tabs = h.e.tabs.len();
        h.start(true);
        h.cancel();
        h.unchanged();
        h.start(false);
        h.ctx.input.push_key(Key::Escape);
        h.settle_none();
        assert_eq!(h.e.modal, Modal::None);
        h.start(true);
        assert!(h.click("Copy to system clipboard"));
        let mut writes = vec![];
        for _ in 0..4 {
            if let Some(text) = h.frame().clipboard {
                writes.push(text)
            }
        }
        assert_eq!(writes, vec!["AB中文😀"]);
        assert!(h.e.message.contains("Copy to system clipboard requested"));
        assert_eq!(h.e.modal, Modal::None);
        assert!(h.e.plugin_clipboard.is_none());
        assert_eq!(h.e.doc().revision(), rev);
        assert_eq!(h.e.doc().selection(), selection);
        assert_eq!(h.e.tabs.len(), tabs);
        h.unchanged();
    }
    #[test]
    fn long_preview_shows_bounded_escaped_ends_and_unfocused_confirmation_is_inert() {
        let mut h = Harness::new();
        h.e.plugin_command("copy-demo.long");
        h.settle_none();
        let pending = h.e.plugin_clipboard.as_ref().unwrap();
        assert_eq!(pending.chars, 209);
        assert!(pending.head.starts_with("START"));
        assert_eq!(pending.head.chars().count(), PREVIEW_SCALARS);
        let tail = pending.tail.as_ref().unwrap();
        assert!(tail.ends_with("END\\n"));
        assert!(!tail.contains('\n'));
        h.cancel();
        h.start(false);
        // Even a direct accessibility action cannot cause an OS clipboard
        // request when the editor no longer owns foreground focus.
        h.ctx.set_window_focused(false);
        let _ = h.click("Copy to system clipboard");
        h.settle_none();
        assert_eq!(h.e.doc().text(), SRC);
    }
    #[test]
    fn stale_selection_tab_revision_approval_and_macro_never_copy() {
        let mut h = Harness::new();
        h.start(false);
        h.e.doc_mut().set_selection(0, 0).unwrap();
        h.settle_none();
        assert!(h.e.plugin_clipboard.is_none());
        h.cancel();
        h.selection();

        h.start(false);
        let old = h.e.tab().id;
        h.e.new_tab();
        h.e.activate(h.e.document_index(old).unwrap());
        h.settle_none();
        assert!(h.e.plugin_clipboard.is_none());
        h.cancel();
        h.selection();

        h.start(false);
        h.e.doc_mut().replace_range(0..0, "x").unwrap();
        assert!(h.e.doc_mut().undo());
        assert_eq!(h.e.doc().text(), SRC);
        h.settle_none();
        assert!(h.e.plugin_clipboard.is_none());
        h.cancel();
        h.selection();

        h.start(false);
        assert!(h.e.plugins.set_enabled("copy-demo", false));
        assert!(h.e.plugins.set_enabled("copy-demo", true));
        h.settle_none();
        assert!(h.e.plugin_clipboard.is_none());
        h.cancel();

        h.start(false);
        let fp =
            h.e.plugins
                .plugins()
                .find(|p| p.id == "copy-demo")
                .unwrap()
                .fingerprint;
        assert!(h.e.plugins.revoke_approval("copy-demo", &fp));
        assert!(h.e.plugins.approve_existing("copy-demo", &fp));
        assert!(h.e.plugins.set_enabled("copy-demo", true));
        h.settle_none();
        assert!(h.e.plugin_clipboard.is_none());
        h.cancel();

        h.e.recording = true;
        h.e.plugin_command(ID);
        h.settle_none();
        assert_eq!(h.e.modal, Modal::None);
        h.e.recording = false;
        h.start(false);
        h.e.remove_plugin("copy-demo").unwrap();
        h.settle_none();
        assert!(h.e.plugin_clipboard.is_none());
        h.cancel();
        h.unchanged();
    }
    #[test]
    fn no_empty_multiple_or_oversize_selection_nul_empty_output_and_control_preview() {
        let mut h = Harness::new();
        h.e.doc_mut().set_selection(0, 0).unwrap();
        h.e.plugin_command(ID);
        h.settle_none();
        assert_eq!(h.e.modal, Modal::None);
        h.selection();
        for id in ["copy-demo.nul", "copy-demo.empty"] {
            h.e.plugin_command(id);
            h.settle_none();
            assert_eq!(h.e.modal, Modal::None);
        }
        h.e.plugin_command("copy-demo.preview");
        h.settle_none();
        let p = h.e.plugin_clipboard.as_ref().unwrap();
        assert!(p.head.contains("\\n\\u{202e}\\\\"));
        assert!(p.head.contains("\\r\\t\\u{2067}"));
        assert!(!p.head.contains('\u{202e}'));
        h.cancel();
        h.unchanged();
        let tab = h.e.tab_mut();
        tab.multi
            .select_ranges(&mut tab.doc, vec![0..1, 2..3])
            .unwrap();
        h.e.plugin_command(ID);
        h.settle_none();
        assert_eq!(h.e.modal, Modal::None);
        h.e.new_tab();
        let big = "a".repeat(MAX_COMMAND_INPUT + 1);
        h.e.doc_mut().replace_range(0..0, &big).unwrap();
        h.e.doc_mut().set_selection(0, big.len()).unwrap();
        h.e.plugin_command(ID);
        h.settle_none();
        assert_eq!(h.e.doc().text(), big);
        assert_eq!(h.e.modal, Modal::None);
    }
}
