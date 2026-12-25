// SPDX-License-Identifier: MIT
//! Host-rendered, declarative plugin toolbar buttons. The contribution is
//! only a bitmap and command reference, never an executable widget or a path.
use crate::{app::Editor, chrome::Skin, chrome_preferences::readable_tab_text, menu::Cmd};
use cpui::{Bitmap, Ui};
use notepadcp_plugins::PluginToolbarButton;
use std::collections::{BTreeMap, BTreeSet};

/// Fixed host commands have priority over every plugin action. When host
/// commands already need overflow, all plugin commands go there. Otherwise
/// fill only the genuinely spare slots; if needed, reserve one overflow
/// trigger and move only the minimum host suffix required to make room.
pub(crate) fn layout(
    h: f32,
    width: f32,
    mut host: Vec<(bool, Cmd)>,
    mut overflow: Vec<Cmd>,
    plugin_count: usize,
) -> (Vec<(bool, Cmd)>, Vec<Cmd>, usize) {
    if plugin_count == 0 || !overflow.is_empty() {
        return (host, overflow, 0);
    }
    let item_width = |divider| h + 1. + if divider { 8. } else { 0. };
    let available = (width - 8.).max(0.);
    let mut used = host.iter().map(|&(d, _)| item_width(d)).sum::<f32>();
    let all_plugins = 8. + plugin_count as f32 * item_width(false);
    if used + all_plugins <= available {
        return (host, overflow, plugin_count);
    }

    // The original built-in-only layout may fit with no room for the
    // chevron. One existing chevron is necessary to expose plugins.
    while used + item_width(false) > available {
        let Some((d, cmd)) = host.pop() else { break };
        used -= item_width(d);
        overflow.push(cmd);
    }
    if !overflow.is_empty() {
        overflow.reverse();
        return (host, overflow, 0);
    }
    let remaining = available - used - item_width(false) - 8.;
    let visible = (remaining / item_width(false)).floor().max(0.) as usize;
    (host, overflow, visible.min(plugin_count))
}

// A stable bitmap identity prevents the CPUI damage tracker from treating
// every toolbar frame as changed. Prune when the active plugin set or
// appearance changes; old themes and uninstalled contributions do not leak.
type IconKey = ([u16; 16], [u8; 3]);

#[derive(Default)]
pub(crate) struct PluginBitmaps(BTreeMap<IconKey, Bitmap>);

fn icon_key(plugin: &PluginToolbarButton, skin: Skin) -> IconKey {
    let mask = if skin.dark { plugin.dark } else { plugin.light };
    let ink = readable_tab_text(skin.ui.foreground, skin.surface);
    let channel = |value: f32| (value.clamp(0., 1.) * 255.).round() as u8;
    (mask, [channel(ink.r), channel(ink.g), channel(ink.b)])
}

fn bitmap(key: IconKey) -> Bitmap {
    let (mask, rgb) = key;
    let mut rgba = Vec::with_capacity(16 * 16 * 4);
    for row in mask {
        for x in 0..16 {
            let alpha = if row & (1 << (15 - x)) != 0 { 255 } else { 0 };
            rgba.extend([rgb[0], rgb[1], rgb[2], alpha]);
        }
    }
    Bitmap::from_rgba(16, 16, rgba).expect("fixed-size declarative toolbar mask")
}

impl PluginBitmaps {
    pub(crate) fn sync(&mut self, active: &[PluginToolbarButton], skin: Skin) {
        let wanted: BTreeSet<_> = active.iter().map(|plugin| icon_key(plugin, skin)).collect();
        self.0.retain(|key, _| wanted.contains(key));
    }

    fn get(&mut self, plugin: &PluginToolbarButton, skin: Skin) -> Bitmap {
        let key = icon_key(plugin, skin);
        self.0.entry(key).or_insert_with(|| bitmap(key)).clone()
    }
}

impl Editor {
    fn plugin_toolbar_enabled(&self, id: &str) -> bool {
        self.plugins.commands().any(|cmd| {
            cmd.id == id && (!self.tab().read_only || cmd.host_tool || cmd.output.nonmutating())
        })
    }

    fn plugin_toolbar_activate(&mut self, command: &str) {
        if self.plugin_toolbar_enabled(command) {
            self.editor_focus();
            self.plugin_command(command);
        }
    }

    pub(crate) fn plugin_toolbar_button(
        &mut self,
        ui: &mut Ui<'_>,
        plugin: &PluginToolbarButton,
        skin: Skin,
        h: f32,
    ) {
        let icon = self.icons.1.get(plugin, skin);
        let binding = self.plugin_binding(&plugin.command_id);
        let tooltip = match binding {
            Some(key) => format!("{}  {key}", plugin.label),
            None => plugin.label.clone(),
        };
        let enabled = self.plugin_toolbar_enabled(&plugin.command_id);
        ui.key(("plugin-toolbar", &plugin.command_id), |ui| {
            if ui
                .button(&plugin.label)
                .small()
                .icon(&icon)
                .icon_only()
                .w(h)
                .ghost()
                .aria_label(&plugin.label)
                .aria_description(&tooltip)
                .tooltip(&tooltip)
                .tab_stop(true)
                .disabled(!enabled)
                .clicked()
            {
                self.plugin_toolbar_activate(&plugin.command_id);
            }
        });
    }

    pub(crate) fn plugin_toolbar_menu_item(
        &mut self,
        ui: &mut Ui<'_>,
        plugin: &PluginToolbarButton,
        skin: Skin,
    ) {
        let icon = self.icons.1.get(plugin, skin);
        let binding = self.plugin_binding(&plugin.command_id);
        let enabled = self.plugin_toolbar_enabled(&plugin.command_id);
        ui.key(("plugin-toolbar-overflow", &plugin.command_id), |ui| {
            let item = ui.menu_item(&plugin.label).icon(&icon).disabled(!enabled);
            let item = if let Some(key) = binding {
                item.shortcut(key)
            } else {
                item
            };
            if item.clicked() {
                self.plugin_toolbar_activate(&plugin.command_id);
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use cpui::{
        Context, Key, Offscreen,
        accesskit::{Action, ActionRequest, Node, NodeId, Role, TreeId},
    };
    use serde_json::{Value, json};
    use std::{
        fs,
        time::{Duration, Instant},
    };
    use tempfile::TempDir;

    const UPPER: &str = "qa-toolbar.upper";
    const LOWER: &str = "qa-toolbar.lower";
    const UPPER_LABEL: &str = "Toolbar QA uppercase";
    const LOWER_LABEL: &str = "Toolbar QA lowercase";

    fn mask(row: &str) -> Vec<String> {
        (0..16)
            .map(|y| if (3..13).contains(&y) { row } else { "0" }.to_string())
            .collect()
    }

    fn manifest() -> Value {
        json!({
            "format":"notepadcp-plugin","id":"qa-toolbar","name":"Toolbar QA","version":"1.0.0",
            "permissions":["commands"],
            "commands":[
                {"id":UPPER,"name":"Uppercase selection","action":{"op":"uppercase"},
                    "toolbar":{"label":UPPER_LABEL,"light":mask("3c00"),"dark":mask("003c")},
                    "default_shortcut":"F9"},
                {"id":LOWER,"name":"Lowercase selection","action":{"op":"lowercase"},
                    "toolbar":{"label":LOWER_LABEL,"light":mask("0ff0")}}
            ]
        })
    }

    struct Harness {
        editor: Editor,
        ctx: Context,
        surface: Offscreen,
        temp: TempDir,
        time: Instant,
    }

    impl Harness {
        fn new(width: f32) -> Self {
            let temp = tempfile::tempdir().unwrap();
            let mut editor = Editor::open(temp.path().join("profile"), true, vec![]);
            editor.prefs.english = true;
            let mut ctx = Context::new(editor.skin().ui);
            ctx.set_window_focused(true);
            let surface =
                Offscreen::with_fonts(width, 420., 1., &crate::appearance_io::editor_fonts())
                    .expect("real CPUI software renderer");
            let mut s = Self {
                editor,
                ctx,
                surface,
                temp,
                time: Instant::now(),
            };
            s.settle();
            s
        }

        fn settle(&mut self) {
            for _ in 0..4 {
                self.time += Duration::from_millis(64);
                self.ctx.input.time = Some(self.time);
                self.ctx.frame(&mut self.surface, &mut self.editor);
            }
        }

        fn key(&mut self, key: Key) {
            self.ctx.input.push_key(key);
            self.settle();
        }

        fn node(&self, label: &str, role: Role) -> Option<(NodeId, Node)> {
            self.ctx
                .accessibility()
                .nodes
                .into_iter()
                .find(|(_, node)| node.role() == role && node.label() == Some(label))
        }

        fn action(&mut self, node: NodeId, action: Action) {
            assert!(self.ctx.accessibility_action(ActionRequest {
                action,
                target_tree: TreeId::ROOT,
                target_node: node,
                data: None,
            }));
            self.settle();
        }

        fn click_button(&mut self, label: &str) {
            let (_, button) = self
                .node(label, Role::Button)
                .expect("native toolbar button");
            let bounds = button.bounds().unwrap();
            self.ctx.input.pointer = Some((
                ((bounds.x0 + bounds.x1) / 2.) as f32,
                ((bounds.y0 + bounds.y1) / 2.) as f32,
            ));
            self.settle();
            self.ctx.input.down = true;
            self.ctx.input.pressed = true;
            self.settle();
            self.ctx.input.down = false;
            self.ctx.input.released = true;
            self.settle();
            self.ctx.input.pointer = None;
            self.settle();
        }

        fn install(&mut self) {
            let file = self.temp.path().join("plugin.json");
            fs::write(&file, serde_json::to_vec(&manifest()).unwrap()).unwrap();
            self.editor
                .plugins
                .install(&file, &self.editor.dir.join("plugins"))
                .unwrap();
            self.settle();
        }

        fn set_selection(&mut self, text: &str) {
            let len = self.editor.doc().text().len();
            self.editor.doc_mut().replace_range(0..len, text).unwrap();
            self.editor.doc_mut().set_selection(0, text.len()).unwrap();
            self.settle();
        }

        fn snapshot(&self, name: &str) {
            let Some(output) = std::env::var_os("NCP_TEST_OUTPUT") else {
                return;
            };
            let out = std::path::PathBuf::from(output);
            fs::create_dir_all(&out).unwrap();
            let shot = self.surface.snapshot();
            let png = fs::File::create(out.join(format!("{name}.png"))).unwrap();
            let mut writer = png::Encoder::new(png, shot.width, shot.height);
            writer.set_color(png::ColorType::Rgb);
            writer.set_depth(png::BitDepth::Eight);
            let rgb = shot
                .pixels
                .iter()
                .flat_map(|&p| [(p >> 16) as u8, (p >> 8) as u8, p as u8])
                .collect::<Vec<_>>();
            writer
                .write_header()
                .unwrap()
                .write_image_data(&rgb)
                .unwrap();
        }
    }

    #[test]
    fn masks_are_declarative_and_bit_15_is_left() {
        let rows = core::array::from_fn(|y| if y == 0 { 0x8001 } else { 0 });
        let pixels = bitmap((rows, [42, 43, 44]));
        assert_eq!(&pixels.rgba()[0..4], &[42, 43, 44, 255]);
        assert_eq!(&pixels.rgba()[4..8], &[42, 43, 44, 0]);
        assert_eq!(&pixels.rgba()[60..64], &[42, 43, 44, 255]);
        assert_eq!(pixels.rgba()[64 + 3], 0);
    }

    #[test]
    fn real_toolbar_themed_pixels_keyboard_click_and_lifecycle() {
        let mut s = Harness::new(1920.);
        assert!(s.node(UPPER_LABEL, Role::Button).is_none());
        s.install();
        let buttons = s.editor.plugins.toolbar_buttons();
        let upper = buttons.iter().find(|p| p.command_id == UPPER).unwrap();
        let lower = buttons.iter().find(|p| p.command_id == LOWER).unwrap();
        assert_eq!(lower.light, lower.dark, "single mask fallback");
        assert_ne!(upper.light, upper.dark);
        for family in ["classic", "modern"] {
            for dark in [false, true] {
                s.editor.select_family(family, dark);
                s.settle();
                let (_, node) = s
                    .node(UPPER_LABEL, Role::Button)
                    .expect("visible plugin action");
                let rect = node.bounds().unwrap();
                let shot = s.surface.snapshot();
                let midpoint = (rect.x0 + rect.x1) / 2.;
                let (_, rgb) = icon_key(upper, s.editor.skin());
                let expected = u32::from_be_bytes([0, rgb[0], rgb[1], rgb[2]]);
                let mut counts = [0; 2];
                // Skip the button's border and inspect only the native icon.
                for y in (rect.y0.ceil() as usize + 3)..(rect.y1.floor() as usize - 3) {
                    for x in (rect.x0.ceil() as usize + 3)..(rect.x1.floor() as usize - 3) {
                        if shot.pixels[y * shot.width as usize + x] & 0xffffff == expected {
                            counts[usize::from((x as f64) >= midpoint)] += 1;
                        }
                    }
                }
                assert!(
                    counts[usize::from(dark)] >= 12,
                    "{family}/{dark}: {counts:?}"
                );
                assert_eq!(
                    counts[usize::from(!dark)],
                    0,
                    "wrong appearance mask: {family}/{dark}"
                );
                s.snapshot(&format!(
                    "plugin-toolbar-{family}-{}",
                    if dark { "dark" } else { "light" }
                ));
            }
        }
        let (button, node) = s.node(UPPER_LABEL, Role::Button).unwrap();
        assert!(node.description().unwrap().contains("F9"));
        s.editor.set_plugin_binding(UPPER, "").unwrap();
        s.settle();
        assert!(
            !s.node(UPPER_LABEL, Role::Button)
                .unwrap()
                .1
                .description()
                .unwrap()
                .contains("F9")
        );
        s.editor.set_plugin_binding(UPPER, "F9").unwrap();
        s.set_selection("hello");
        s.click_button(UPPER_LABEL);
        assert_eq!(s.editor.doc().text(), "HELLO");
        s.set_selection("HELLO");
        // Accessibility focus, Tab navigation and native Space activation.
        s.action(button, Action::Focus);
        assert_eq!(s.ctx.accessibility().focus, button);
        let (next, _) = s.node(LOWER_LABEL, Role::Button).unwrap();
        s.key(Key::Tab);
        assert_eq!(s.ctx.accessibility().focus, next);
        s.key(Key::Space);
        assert_eq!(s.editor.doc().text(), "hello");
        s.editor.tab_mut().read_only = true;
        s.settle();
        assert!(s.node(UPPER_LABEL, Role::Button).unwrap().1.is_disabled());
        s.editor.tab_mut().read_only = false;
        assert!(s.editor.plugins.set_enabled("qa-toolbar", false));
        s.settle();
        assert!(s.node(UPPER_LABEL, Role::Button).is_none());
        assert!(s.node(LOWER_LABEL, Role::Button).is_none());
        assert!(s.editor.plugins.set_enabled("qa-toolbar", true));
        s.settle();
        assert!(s.node(UPPER_LABEL, Role::Button).is_some());
        s.editor.remove_plugin("qa-toolbar").unwrap();
        s.settle();
        assert!(s.node(UPPER_LABEL, Role::Button).is_none());
        assert!(s.node(LOWER_LABEL, Role::Button).is_none());
    }

    #[test]
    fn narrow_toolbar_prioritizes_host_buttons_and_overflow_dispatches() {
        let mut s = Harness::new(480.);
        let host_button = |s: &Harness| s.node("New", Role::Button).unwrap().1.bounds().unwrap();
        let original = host_button(&s);
        s.install();
        assert_eq!(host_button(&s), original);
        assert!(s.node(UPPER_LABEL, Role::Button).is_none());
        assert!(s.node("More commands", Role::Button).is_some());
        s.set_selection("hello");
        s.click_button("More commands");
        let (item, _) = s
            .node(UPPER_LABEL, Role::MenuItem)
            .expect("plugin remains reachable through original native overflow");
        s.action(item, Action::Focus);
        assert_eq!(s.ctx.accessibility().focus, item);
        // The existing overflow is a real scroll area. Reach the hidden
        // tail by wheel, as users can at narrow widths and short heights.
        s.ctx.input.pointer = Some((350., 200.));
        s.ctx.input.scroll = 1_000_000.;
        s.settle();
        s.ctx.input.pointer = None;
        s.settle();
        let bounds = s
            .node(UPPER_LABEL, Role::MenuItem)
            .unwrap()
            .1
            .bounds()
            .unwrap();
        assert!(
            bounds.y0 >= 0. && bounds.y1 <= 420.,
            "overflow plugin row is visible: {bounds:?}"
        );
        s.snapshot("plugin-toolbar-narrow-overflow");
        s.action(item, Action::Click);
        assert_eq!(s.editor.doc().text(), "HELLO");
    }

    #[test]
    fn installed_first_party_json_actions_and_bundled_toolbar_are_live() {
        let mut s = Harness::new(1920.);
        let json_id = "cpnotepad-json-tools.format";
        assert!(
            !s.editor
                .plugins
                .toolbar_buttons()
                .iter()
                .any(|p| p.command_id == json_id)
        );
        let builtins = s.editor.plugins.toolbar_buttons();
        for id in [
            "cpnotepad-converter.panel",
            "cpnotepad-export-tools.save-html",
            "cpnotepad-mime-tools.base64-encode",
        ] {
            let button = builtins
                .iter()
                .find(|p| p.command_id == id)
                .expect("embedded toolbar contribution");
            assert!(s.node(&button.label, Role::Button).is_some());
        }
        let candidate = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("official-plugins/packages/cpnotepad-json-tools.json");
        s.editor
            .plugins
            .install(&candidate, &s.editor.dir.join("plugins"))
            .unwrap();
        s.settle();
        let button = s
            .editor
            .plugins
            .toolbar_buttons()
            .into_iter()
            .find(|p| p.command_id == json_id)
            .unwrap();
        s.set_selection("{\"z\":1}");
        s.click_button(&button.label);
        assert!(s.editor.doc().text().contains("\n  \"z\": 1"));
        s.snapshot("plugin-toolbar-first-party-json");
        s.editor.remove_plugin("cpnotepad-json-tools").unwrap();
        s.settle();
        assert!(s.node(&button.label, Role::Button).is_none());
    }

    #[test]
    fn toolbar_disappears_when_external_wasm_authorization_is_no_longer_valid() {
        let mut s = Harness::new(1920.);
        let label = "Toolbar Wasm QA";
        let mut package: Value = serde_json::from_str(include_str!(
            "../crates/plugin-sdk/examples/sample-wasm.json"
        ))
        .unwrap();
        package["commands"][0]["toolbar"] = json!({"label":label,"light":mask("3c00")});
        let path = s.temp.path().join("wasm.json");
        fs::write(&path, serde_json::to_vec(&package).unwrap()).unwrap();
        s.editor.inspect_plugin(&path).unwrap();
        assert!(
            !s.editor
                .plugins
                .toolbar_buttons()
                .iter()
                .any(|x| x.label == label)
        );
        s.editor.finish_plugin_review().unwrap();
        s.editor.modal = crate::app::Modal::None;
        s.editor.show_modal = false;
        s.settle();
        assert!(s.node(label, Role::Button).is_some());
        s.editor.prefs.plugin_approvals.remove("sample-wasm");
        assert!(s.editor.save_settings());
        s.editor = Editor::open(s.editor.dir.clone(), true, vec![]);
        s.settle();
        assert!(s.node(label, Role::Button).is_none());
        assert!(
            !s.editor
                .plugins
                .toolbar_buttons()
                .iter()
                .any(|x| x.label == label)
        );
    }
}
