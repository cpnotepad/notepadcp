//! Native desktop chrome: two complete icon sets, command strip, document tabs,
//! workspace, split editor panes and a live, interactive status bar.
use crate::{
    app::{Editor, Modal, Side},
    chrome_preferences::{
        active_indicator, dirty_tab_ink, inactive_bg, over_surface, readable_tab_text,
    },
    files::Picker,
    menu::{Cmd, EXTRA_TOOLBAR_ACTIONS, TOOLBAR},
    tab_bar::{NAV_WIDTH, TabGeometry, TabGlyph, TabHit},
    workspace,
};
use cpui::{Bitmap, Color, CursorIcon, Font, Frame, IconName, Rect, Sizing, Stroke, Theme, Ui};
use notepadcp_core::Eol;
use std::collections::BTreeMap;
use unicode_segmentation::UnicodeSegmentation;

include!(concat!(env!("OUT_DIR"), "/icons.rs"));
pub struct Icons(
    BTreeMap<&'static str, [Bitmap; 4]>,
    pub(crate) crate::plugin_toolbar::PluginBitmaps,
);

/// A stable ordered prefix fits in the toolbar; the rest stays reachable in
/// the overflow menu. Do not leave a dangling group divider at the edge.
fn toolbar_layout(button: f32, width: f32, extended: bool) -> (Vec<(bool, Cmd)>, Vec<Cmd>) {
    let available = (width - 8.).max(0.);
    let commands = TOOLBAR
        .iter()
        .filter_map(|group| {
            let mut items = group
                .iter()
                .copied()
                .filter(|cmd| extended || !EXTRA_TOOLBAR_ACTIONS.contains(cmd));
            let first = items.next()?;
            Some(std::iter::once((true, first)).chain(items.map(|cmd| (false, cmd))))
        })
        .flatten()
        .enumerate()
        .map(|(index, (divider, cmd))| (index != 0 && divider, cmd))
        .collect::<Vec<_>>();
    let item = |divider| button + 1. + if divider { 8. } else { 0. };
    let total: f32 = commands.iter().map(|&(divider, _)| item(divider)).sum();
    if total <= available {
        return (commands, Vec::new());
    }
    let mut used = button + 1.;
    let split = commands
        .iter()
        .take_while(|&&(divider, _)| {
            used += item(divider);
            used <= available
        })
        .count();
    (
        commands[..split].to_vec(),
        commands[split..].iter().map(|&(_, cmd)| cmd).collect(),
    )
}
impl Icons {
    pub fn new() -> Self {
        Self(
            ICONS
                .iter()
                .map(|(name, raw)| {
                    (
                        *name,
                        raw.map(|b| Bitmap::from_png(b).expect("invalid bundled icon")),
                    )
                })
                .collect(),
            Default::default(),
        )
    }
    pub fn get(&self, id: &str, set: usize) -> Option<&Bitmap> {
        self.0.get(id).map(|images| &images[set])
    }
    fn draw(&self, f: &mut Frame<'_>, id: &str, set: usize, area: Rect, clip: Rect) {
        if let Some(icon) = self.get(id, set) {
            let (w, h) = icon.size();
            f.pixels_scaled(area, w, h, icon.rgba(), clip);
        }
    }
}

#[derive(Clone, Copy)]
pub struct Skin {
    pub ui: Theme,
    pub set: usize,
    pub classic: bool,
    pub dark: bool,
    pub(crate) modern: Option<crate::vscode_palette::ModernPalette>,
    pub surface: Color,
    pub paper: Color,
    pub ink: Color,
    pub muted: Color,
    pub line: Color,
    pub accent: Color,
    pub track: Color,
    pub selected: Color,
    pub gutter: Color,
    pub margin: Color,
    pub status: Color,
}
impl Editor {
    pub fn skin(&self) -> Skin {
        self.skin_for(self.dark_now)
    }
    pub fn skin_for(&self, dark: bool) -> Skin {
        self.skin_with_family(dark, self.current_family(dark))
    }

    pub(crate) fn skin_with_family(&self, dark: bool, family: &notepadcp_plugins::Theme) -> Skin {
        let t = family.palette(dark);
        let classic = family.id == "classic";
        let modern = (family.id == "modern")
            .then(|| crate::vscode_palette::ModernPalette::from_system(dark));
        let paper = Color::hex(t.background);
        let ink = Color::hex(t.foreground);
        let set = match (classic, dark) {
            (true, false) => 0,
            (false, true) => 1,
            (false, false) => 2,
            (true, true) => 3,
        };
        let accent = modern.map_or(Color::hex(t.accent), |p| p.button);
        let mut surface = if let Some(p) = modern {
            p.title
        } else if classic {
            Color::hex(if dark { 0x2a2b2d } else { 0xf5f5f5 })
        } else {
            paper.mix(ink, 0.035)
        };
        // A surface tint may cross the appearance boundary for a neutral plugin
        // palette. Keep CPUI's observed mode consistent with the palette itself.
        if (0.2126 * surface.r + 0.7152 * surface.g + 0.0722 * surface.b < 0.5) != dark {
            surface = paper;
        }
        let line = if let Some(p) = modern {
            p.status_edge
        } else if classic {
            Color::hex(if dark { 0x494b4d } else { 0xc7c7c7 })
        } else {
            paper.mix(ink, 0.13)
        };
        let muted = modern.map_or(paper.mix(ink, 0.70), |p| p.muted);
        let track = if let Some(p) = modern {
            p.tab_base
        } else if classic {
            Color::hex(if dark { 0x383a3c } else { 0xe3e3e3 })
        } else {
            paper.mix(ink, 0.065)
        };
        let selected = modern.map_or(Color::hex(t.selection), |p| p.selection);
        let gutter = Color::hex(t.gutter_background);
        let margin = Color::hex(t.gutter_foreground);
        let status = if let Some(p) = modern {
            p.status
        } else if classic {
            Color::hex(if dark { 0x262729 } else { 0xf2f2f2 })
        } else {
            surface
        };
        let mut ui = if dark { Theme::dark() } else { Theme::light() }.with_accent(accent);
        ui.background = surface;
        ui.foreground = ink;
        ui.surface = paper;
        ui.muted = track;
        ui.muted_foreground = muted;
        ui.border = line;
        ui.border_strong = paper.mix(ink, 0.30);
        ui.selection = Color::hex(t.selection);
        if let Some(p) = modern {
            ui.foreground = p.body;
            ui.surface = p.widget;
            // CPUI animates stock widget fills by *replacing* their alpha.
            // Pass the opaque equivalent of VS Code's list hover token,
            // otherwise the Modern light menu turns its intended 8% black
            // overlay into a solid black tab with a dark label.
            ui.muted = over_surface(surface, p.list_hover);
            ui.muted_foreground = p.muted;
            ui.border = p.widget_border;
            ui.border_strong = p.strong_edge;
            ui.accent = p.button;
            ui.accent_hover = p.button_hover;
            ui.accent_active = p.button_hover;
            ui.accent_foreground = p.button_text;
            ui.ring = p.focus;
            ui.secondary = p.button_alt;
            ui.secondary_foreground = p.button_alt_text;
            ui.danger = p.failure;
            ui.danger_hover = p.removed;
            ui.danger_active = p.removed;
            ui.danger_foreground = if dark { paper } else { Color::hex(0xffffff) };
            ui.success = p.success;
            ui.success_foreground = if dark { paper } else { Color::hex(0xffffff) };
            ui.warning = p.warning;
            ui.warning_foreground = if dark { paper } else { Color::hex(0xffffff) };
            ui.tooltip = p.tooltip;
            ui.tooltip_foreground = p.tooltip_text;
        }
        ui.font_size = 13.;
        ui.font_size_sm = 12.;
        ui.font_size_heading = 16.;
        ui.font_size_title = 18.;
        ui.radius_sm = if classic { 2. } else { 5. };
        ui.radius = if classic { 3. } else { 7. };
        ui.radius_lg = if classic { 5. } else { 10. };
        ui.control_height_sm = if classic { 22. } else { 25. };
        ui.control_height = 30.;
        ui.control_height_lg = 36.;
        Skin {
            ui,
            set,
            classic,
            dark,
            modern,
            surface,
            paper,
            ink,
            muted,
            line,
            accent,
            track,
            selected,
            gutter,
            margin,
            status,
        }
    }
    pub fn toolbar(&mut self, ui: &mut Ui<'_>) {
        let skin = self.skin();
        let appearance = self.chrome_appearance();
        let h = appearance.toolbar_size.height(skin.classic);
        let icons = appearance.toolbar_icons.set(skin);
        let mut t = skin.ui;
        t.control_height_sm = h;
        let width = ui.window_size().0;
        let (visible, overflow) = toolbar_layout(h, width, appearance.toolbar_extra_actions);
        let plugins = self.plugins.toolbar_buttons();
        let (visible, overflow, plugin_count) =
            crate::plugin_toolbar::layout(h, width, visible, overflow, plugins.len());
        self.icons.1.sync(&plugins, skin);
        ui.with_theme(t, |ui| {
            ui.row()
                .w_fill()
                .h(h + 6.)
                .px(4)
                .gap(1)
                .bg(skin.surface)
                .children(|ui| {
                    for (divider, cmd) in visible {
                        if divider {
                            ui.canvas(7., h)
                                .paint(|p| p.rect(Rect::new(3., 3., 1., h - 6.), skin.line));
                        }
                        let Some(icon) = self.icons.get(cmd.icon(), icons) else {
                            continue;
                        };
                        let label = cmd.label(self.prefs.english);
                        let tip = match self.binding(cmd) {
                            Some(key) => format!("{label}  {key}"),
                            None => label.to_string(),
                        };
                        let button = ui
                            .button("")
                            .small()
                            .icon(icon)
                            .icon_only()
                            .w(h)
                            .aria_label(label)
                            .tab_stop(false)
                            .tooltip(&tip)
                            .disabled(!self.enabled(cmd));
                        let button = if self.checked(cmd) {
                            button.outline()
                        } else {
                            button.ghost()
                        };
                        if button.clicked() {
                            self.command(ui, cmd);
                        }
                    }
                    if plugin_count != 0 {
                        ui.canvas(7., h)
                            .paint(|p| p.rect(Rect::new(3., 3., 1., h - 6.), skin.line));
                        for plugin in &plugins[..plugin_count] {
                            self.plugin_toolbar_button(ui, plugin, skin, h);
                        }
                    }
                    let remaining = &plugins[plugin_count..];
                    if !overflow.is_empty() || !remaining.is_empty() {
                        ui.key("toolbar-overflow", |ui| {
                            let label = self.tr("更多命令", "More commands");
                            let r = ui
                                .button(label)
                                .icon(IconName::ChevronsRight)
                                .icon_only()
                                .small()
                                .w(h)
                                .ghost()
                                .aria_label(label)
                                .tooltip(label)
                                .response();
                            ui.dropdown_menu(&r).children(|ui| {
                                self.items(ui, &overflow);
                                if !overflow.is_empty() && !remaining.is_empty() {
                                    ui.menu_separator();
                                }
                                for plugin in remaining {
                                    self.plugin_toolbar_menu_item(ui, plugin, skin);
                                }
                            });
                        });
                    }
                });
        });
    }
    fn tab_font(&self) -> Font {
        Font::ui(if self.chrome_appearance().compact_tabs {
            12.
        } else {
            13.
        })
    }

    fn tab_label_offset(&self) -> f32 {
        if self.chrome_appearance().alternate_tab_icons && self.prefs.tab_pin_controls {
            43.
        } else {
            26.
        }
    }

    fn tab_width(&self, ui: &Ui<'_>, index: usize) -> f32 {
        let name = self.visible_tab_name(index);
        let display = self.display_tab_label(&name);
        let pad = self.tab_label_offset()
            + if self.prefs.tab_close_button {
                27.
            } else {
                12.
            };
        (ui.font_system().measure(self.tab_font(), &display).ceil() + pad).clamp(94., 218.)
    }

    pub fn tabs_bar(&mut self, ui: &mut Ui<'_>) {
        self.render_tabs(ui, self.active_tab_bar_pane(), ui.window_size().0);
    }

    fn render_tabs(&mut self, ui: &mut Ui<'_>, pane: Option<usize>, available_width: f32) {
        let skin = self.skin();
        let height = if self.chrome_appearance().compact_tabs {
            26.
        } else if skin.classic {
            29.
        } else {
            35.
        };
        let vertical = self.prefs.tab_vertical;
        let previous = self.tab_strip(pane).geometry;
        let expected_length = if vertical {
            if previous.vertical && previous.length > 0. {
                previous.length
            } else {
                ui.window_size().1 - 112.
            }
        } else {
            available_width
        };
        let geometry = TabGeometry {
            length: expected_length.max(NAV_WIDTH + 8.),
            row_height: height,
            max_rows: if !self.prefs.tab_multiline {
                1
            } else if vertical {
                ((available_width - 100.) / height).floor().clamp(1., 3.) as usize
            } else {
                4
            },
            vertical,
            pad: if skin.classic { 0. } else { 5. },
        };
        let active = pane.map_or(Some(self.current), |side| self.displayed_in_pane(side));
        let entries: Vec<_> = pane
            .map_or_else(
                || (0..self.tabs.len()).collect(),
                |side| self.pane_members(side),
            )
            .into_iter()
            .map(|index| (index, self.tab_width(ui, index)))
            .collect();
        let active_entry = active.and_then(|index| {
            entries
                .iter()
                .position(|(i, _)| *i == index)
                .map(|position| (position, self.tabs[index].id))
        });
        let strip = self.tab_strip_mut(pane);
        strip.reflow(geometry, &entries, active_entry);
        let thickness = strip.thickness();
        let (w, h) = if vertical {
            (thickness.into(), Sizing::FILL)
        } else {
            (Sizing::FILL, thickness.into())
        };
        let resp = ui
            .custom_area(pane.map_or(2, |side| 4 + side as u32), w, h)
            .opaque()
            .aria_label(match pane {
                Some(0) => self.tr("左侧文档标签", "Left document tabs"),
                Some(_) => self.tr("右侧文档标签", "Right document tabs"),
                None => self.tr("文档标签", "Documents"),
            })
            .response();
        let area = resp.rect();
        let length = if vertical { area.h } else { area.w };
        if length >= NAV_WIDTH + 8. && (geometry.length - length).abs() > 0.5 {
            let strip = self.tab_strip_mut(pane);
            strip.reflow(TabGeometry { length, ..geometry }, &entries, active_entry);
            ui.request_repaint();
        }
        let strip = self.tab_strip(pane);
        let (at, cross) = ui
            .pointer()
            .map(|point| strip.geometry.pointer(area, point))
            .unwrap_or((-1., -1.));
        let hit = strip.hit(at, cross);
        let nav = strip.nav_hit(at, cross);
        let hovered_tab = hit.filter(|_| resp.hovered());
        let hit_targets = hovered_tab.map(
            |TabHit {
                 index: i,
                 x,
                 width: w,
                 ..
             }| {
                let controls = self.tab_buttons(i, Some(i) == active, true);
                let pin = controls.pin && Self::over_tab_pin(at, x);
                let close = controls.close && w >= 48. && at >= x + w - 23.;
                (i, pin, close)
            },
        );
        let hover = hit_targets.map(|(index, _, close)| (index, close));
        let strip = self.tab_strip_mut(pane);
        strip.hover = hover;
        strip.hover_nav = nav.filter(|_| resp.hovered());
        if resp.hovered() {
            if let Some((idx, pin, close)) = hit_targets {
                if pin {
                    ui.tooltip(
                        &resp,
                        if self.tabs[idx].pinned {
                            self.tr("取消固定标签页", "Unpin Tab")
                        } else {
                            self.tr("固定标签页", "Pin Tab")
                        },
                    );
                } else if close {
                    ui.tooltip(&resp, self.tr("关闭", "Close"))
                } else {
                    ui.tooltip(&resp, self.visible_tab_caption(idx));
                }
            } else if let Some(action) = nav {
                ui.tooltip(
                    &resp,
                    match action {
                        0 => self.tr("滚动到前面的标签", "Scroll to earlier tabs"),
                        1 => self.tr("滚动到后面的标签", "Scroll to later tabs"),
                        _ => self.tr("新建标签", "New Tab"),
                    },
                );
            }
            if ui.input().scroll != 0. {
                let forward = ui.input().scroll > 0.;
                match (ui.input().command, ui.input().shift) {
                    (true, true) => {
                        let rows = pane.map_or_else(
                            || (0..self.tabs.len()).collect(),
                            |side| self.pane_members(side),
                        );
                        if let Some(index) = if forward { rows.last() } else { rows.first() } {
                            self.activate_tab_hit(*index, pane);
                        }
                    }
                    (true, false) | (false, true)
                        if ui.input().command || self.prefs.tab_bar_locked =>
                    {
                        if let Some((_, next)) =
                            self.tab_member_neighbor(pane, forward, ui.input().command)
                        {
                            self.activate_tab_hit(next, pane);
                        }
                    }
                    (false, true) => self.move_tab_neighbor(pane, forward, true),
                    _ => self.tab_strip_mut(pane).scroll(forward),
                }
                ui.request_repaint();
            }
            if ui.input().pressed {
                self.drag_tab_pane = pane;
                self.pin_press = hit_targets
                    .filter(|&(_, pin, _)| pin)
                    .map(|(i, _, _)| self.tabs[i].id);
                self.drag_tab = hit_targets
                    .filter(|&(_, pin, close)| !pin && !close)
                    .map(|(i, _, _)| self.tabs[i].id);
            }
            if resp.secondary_clicked()
                && let Some(span) = hit
            {
                self.activate_tab_hit(span.index, pane);
                self.context_tab = span.index;
            }
            if ui.input().released
                && !self.prefs.tab_bar_locked
                && let (Some(side), Some(source), Some(id)) =
                    (pane, self.drag_tab_pane, self.drag_tab)
                && side != source
                && nav.is_none()
            {
                let before = hit.and_then(|span| {
                    let index = if at < span.x + span.width / 2. {
                        Some(span.index)
                    } else {
                        entries
                            .windows(2)
                            .find_map(|pair| (pair[0].0 == span.index).then_some(pair[1].0))
                    }?;
                    self.tabs.get(index).map(|tab| tab.id)
                });
                self.transfer_pane_member(id, source, side, before);
                self.drag_tab = None;
                self.pin_press = None;
                ui.request_repaint();
                return;
            }
            if resp.clicked() || (self.prefs.tab_middle_close && resp.middle_clicked()) {
                if (self.drag_tab.is_some() || self.pin_press.is_some())
                    && self.drag_tab_pane != pane
                {
                    self.drag_tab = None;
                    self.pin_press = None;
                    return;
                }
                if let Some((i, pin, close)) = hit_targets {
                    let origin = self
                        .drag_tab
                        .and_then(|id| self.tabs.iter().position(|t| t.id == id));
                    if let Some(from) = origin.filter(|&from| from != i) {
                        if self.prefs.tab_bar_locked {
                            self.activate_tab_hit(from, pane);
                        } else if self.tabs[from].pinned == self.tabs[i].pinned {
                            if let Some(side) = pane {
                                let src = self.tabs[from].id;
                                let dst = self.tabs[i].id;
                                self.reorder_pane_member(side, src, dst);
                                self.activate_tab_hit(from, pane);
                            } else {
                                self.activate(from);
                                self.move_tab(from, i);
                            }
                        }
                    } else if let Some(pressed_id) = self.pin_press {
                        if resp.clicked() && pressed_id == self.tabs[i].id && pin {
                            self.toggle_tab_pin(i);
                        }
                    } else if self.can_close_tab(i)
                        && ((self.prefs.tab_middle_close && resp.middle_clicked())
                            || (self.prefs.tab_double_close && resp.double_clicked())
                            || close)
                    {
                        self.activate_tab_hit(i, pane);
                        self.command(ui, Cmd::Close);
                    } else {
                        self.activate_tab_hit(i, pane);
                    }
                } else if let Some(action) = nav.filter(|_| resp.clicked()) {
                    if action == 2 {
                        if let Some(side) = pane {
                            self.focus_pane(side);
                        }
                        self.command(ui, Cmd::New);
                    } else {
                        self.tab_strip_mut(pane).scroll(action == 1);
                    }
                } else if resp.double_clicked() {
                    if let Some(side) = pane {
                        self.focus_pane(side);
                    }
                    self.command(ui, Cmd::New);
                }
                self.drag_tab = None;
                ui.request_repaint();
            }
        }
        if (pane.is_none() || pane == Some(1) || self.secondary.is_none())
            && (ui.input().released || !ui.input().down)
        {
            self.drag_tab = None;
            self.pin_press = None;
        }
        ui.context_menu(&resp).children(|ui| {
            if self.prefs.tab_pin_controls {
                self.items(ui, &[Cmd::Pin]);
            }
            self.items(
                ui,
                &[
                    Cmd::Close,
                    Cmd::CloseAll,
                    Cmd::MoveTabLeft,
                    Cmd::MoveTabRight,
                ],
            );
            self.close_multiple_menu(ui);
            ui.menu_separator();
            self.items(
                ui,
                &[
                    Cmd::Save,
                    Cmd::SaveAs,
                    Cmd::Rename,
                    Cmd::Reload,
                    Cmd::ReadOnly,
                ],
            );
            ui.menu_separator();
            self.items(ui, &[Cmd::CopyPath, Cmd::CopyName]);
            ui.submenu(self.tr("移动文档", "Move Document"))
                .children(|ui| self.items(ui, &[Cmd::Split, Cmd::CloneView]));
        });
    }
    fn activate_tab_hit(&mut self, index: usize, pane: Option<usize>) {
        if let Some(side) = pane {
            self.activate_in_pane(index, side);
        } else {
            self.activate(index);
        }
    }
    pub fn paint_tabs(&mut self, f: &mut Frame<'_>, area: Rect) {
        self.paint_tab_bar(f, area, None);
    }

    pub fn paint_group_tabs(&mut self, f: &mut Frame<'_>, area: Rect, pane: usize) {
        self.paint_tab_bar(f, area, Some(pane));
    }

    fn paint_tab_bar(&mut self, f: &mut Frame<'_>, area: Rect, pane: Option<usize>) {
        if !self.tab_strip(pane).geometry.vertical {
            self.paint_tab_strip(f, area, pane);
            return;
        }
        let mut rotated = std::mem::take(&mut self.tab_paint);
        let horizontal = Rect::new(0., 0., area.h, area.w);
        rotated.draw(f, area, self.skin().track, |layer| {
            self.paint_tab_strip(layer, horizontal, pane);
        });
        self.tab_paint = rotated;
    }

    fn paint_tab_strip(&self, f: &mut Frame<'_>, area: Rect, pane: Option<usize>) {
        let sk = self.skin();
        let strip = self.tab_strip(pane);
        let appearance = self.chrome_appearance();
        let active = pane.map_or(Some(self.current), |side| self.displayed_in_pane(side));
        let row_height = strip.geometry.row_height;
        f.rect(area, sk.track);
        f.rect(
            Rect::new(area.x, area.y + area.h - 1., area.w, 1.),
            sk.modern.map_or(sk.line, |p| p.tab_bar_edge),
        );
        let font = self.tab_font();
        for &TabHit {
            index: i,
            x: offset,
            width,
            row,
        } in &strip.hits
        {
            let Some(tab) = self.tabs.get(i) else {
                continue;
            };
            let selected = Some(i) == active;
            let hovered = strip.hover.is_some_and(|(n, _)| n == i);
            let x = area.x + offset;
            let y = area.y + row as f32 * row_height;
            let ty = if sk.classic { y + 1. } else { y + 4. };
            let r = Rect::new(x, ty, width, y + row_height - ty);
            let active_bg = sk.modern.map_or(sk.paper, |p| p.tab_on);
            let hover_bg = sk.modern.map_or(sk.surface, |p| p.tab_hover);
            let custom_inactive = if !selected && !hovered && appearance.tint_inactive_tabs {
                appearance.inactive_tab_color.map(Color::hex)
            } else {
                None
            };
            let inactive_bg = if appearance.tint_inactive_tabs {
                custom_inactive.unwrap_or_else(|| inactive_bg(sk))
            } else {
                active_bg
            };
            let background = if selected {
                active_bg
            } else if hovered {
                hover_bg
            } else {
                inactive_bg
            };
            f.rounded(
                r,
                if !sk.classic && (selected || hovered) {
                    5.
                } else {
                    0.
                },
                background,
            );
            if !sk.classic && (selected || hovered) {
                f.rect(Rect::new(x, ty + r.h - 6., width, 6.), background);
            }
            if selected && appearance.active_tab_indicator {
                let col = appearance
                    .active_indicator_color
                    .map_or_else(|| active_indicator(sk), Color::hex);
                f.rect(
                    Rect::new(x + 1., ty, width - 2., if sk.classic { 3. } else { 2. }),
                    col,
                );
            }
            f.rect(
                Rect::new(x + width - 1., ty + 3., 1., r.h - 6.),
                sk.modern.map_or(sk.line, |p| p.tab_edge),
            );
            let mid = ty + r.h / 2. + 1.;
            let id = if tab.read_only {
                "readonly"
            } else if tab.dirty() {
                "tab-dirty"
            } else if tab.doc.path().is_some() {
                "tab-saved"
            } else {
                "tab-new"
            };
            let controls = self.tab_buttons(i, selected, hovered);
            let pinned = controls.pin && tab.pinned;
            if controls.pin {
                let ink = if pinned { sk.accent } else { sk.muted };
                let ink = custom_inactive.map_or(ink, |bg| readable_tab_text(ink, bg));
                let glyph = if pinned {
                    TabGlyph::Pinned
                } else {
                    TabGlyph::Pin
                };
                glyph.paint(f, Rect::new(x + 6., mid - 8., 16., 16.), ink, r);
            }
            if appearance.alternate_tab_icons {
                let glyph_x = if self.prefs.tab_pin_controls {
                    x + 25.
                } else {
                    x + 7.
                };
                self.paint_alternate_tab_status(
                    f,
                    (glyph_x, mid - 7.5),
                    r,
                    id,
                    sk,
                    custom_inactive,
                );
            } else if !controls.pin && (id != "tab-saved" || !sk.dark) {
                self.icons
                    .draw(f, id, sk.set, Rect::new(x + 7., mid - 7.5, 15., 15.), r);
            }
            let name = self.visible_tab_name(i);
            let shortened = self.display_tab_label(&name);
            let dirty = tab.dirty();
            let name = if dirty {
                format!("*{shortened}").into()
            } else {
                shortened
            };
            let start = self.tab_label_offset();
            let label = ellipsize(
                f,
                font,
                &name,
                width - start - if self.prefs.tab_close_button { 23. } else { 4. },
            );
            let foreground = sk
                .modern
                .map_or(if selected { sk.ink } else { sk.muted }, |p| {
                    if selected {
                        p.tab_text_on
                    } else if hovered {
                        p.tab_text_hover
                    } else {
                        p.tab_text_off
                    }
                });
            let foreground = custom_inactive.map_or(foreground, |background| {
                readable_tab_text(foreground, background)
            });
            let baseline = mid + 4.;
            if dirty && label.starts_with('*') {
                // Draw consecutive ranges of the same shaped label. CPUI
                // retains punctuation, kerning, clipping and text placement.
                let next = f.text_in(
                    font,
                    (x + start, baseline),
                    &label,
                    0..1,
                    dirty_tab_ink(sk.dark, background),
                    r,
                );
                f.text_in(
                    font,
                    (next, baseline),
                    &label,
                    1..label.len(),
                    foreground,
                    r,
                );
            } else {
                f.text(font, (x + start, baseline), &label, foreground, r);
            }
            if controls.close && width >= 48. {
                if strip.hover == Some((i, true)) {
                    f.rounded(Rect::new(x + width - 21., mid - 8., 16., 16.), 3., sk.line);
                }
                let ink = custom_inactive.map_or(sk.muted, |bg| readable_tab_text(sk.muted, bg));
                TabGlyph::Close.paint(f, Rect::new(x + width - 20., mid - 7., 14., 14.), ink, r);
            }
        }
        for (n, glyph) in [TabGlyph::Previous, TabGlyph::Next, TabGlyph::Add]
            .into_iter()
            .enumerate()
        {
            let x = area.x + area.w - NAV_WIDTH + n as f32 * 25.;
            let y = area.y + row_height / 2.;
            let enabled = n == 2 || strip.can_scroll(n == 1);
            if enabled && strip.hover_nav == Some(n) {
                f.rounded(
                    Rect::new(x + 2., y - 10., 21., 20.),
                    if sk.classic { 3. } else { 5. },
                    over_surface(sk.track, sk.ink.alpha(if sk.dark { 0.12 } else { 0.075 })),
                );
            }
            glyph.paint(
                f,
                Rect::new(x + 4.5, y - 8., 16., 16.),
                if enabled {
                    sk.muted
                } else {
                    sk.muted.alpha(0.46)
                },
                area,
            );
        }
    }
    fn paint_alternate_tab_status(
        &self,
        frame: &mut Frame<'_>,
        at: (f32, f32),
        clip: Rect,
        status: &str,
        skin: Skin,
        custom_inactive: Option<Color>,
    ) {
        let (x, y) = at;
        let line = |a, b, c, d| Stroke::Line(x + a, y + b, x + c, y + d);
        let standard = if skin.classic { skin.ink } else { skin.muted };
        let color = custom_inactive.map_or(standard, |bg| readable_tab_text(standard, bg));
        match status {
            "tab-saved" => {
                if !skin.dark {
                    frame.stroke(
                        &[line(2., 8., 6., 12.), line(6., 12., 13., 4.)],
                        1.6,
                        color,
                        clip,
                    );
                }
            }
            "tab-dirty" => {
                frame.stroke(
                    &[
                        line(3., 10., 11., 2.),
                        line(11., 2., 13., 4.),
                        line(13., 4., 5., 12.),
                        line(5., 12., 2., 13.),
                        line(2., 13., 3., 10.),
                        line(9., 4., 11., 6.),
                    ],
                    1.35,
                    color,
                    clip,
                );
            }
            "readonly" => {
                frame.stroke(
                    &[
                        line(4., 7., 11., 7.),
                        line(11., 7., 11., 13.),
                        line(11., 13., 4., 13.),
                        line(4., 13., 4., 7.),
                        line(5., 7., 5., 4.),
                        line(10., 7., 10., 4.),
                        Stroke::Arc(x + 7.5, y + 4., 2.5, std::f32::consts::PI, 0.),
                    ],
                    1.35,
                    color,
                    clip,
                );
            }
            _ => self
                .icons
                .draw(frame, status, skin.set, Rect::new(x, y, 15., 15.), clip),
        }
    }

    pub fn panes(&mut self, ui: &mut Ui<'_>) {
        self.sync_plugin_panel();
        self.sync_converter_panel();
        self.sync_json_tree_dock();
        let w = ui.window_size().0;
        let has_side = self.side != Side::None && w >= 620.;
        self.side_width = self.side_width.clamp(152., (w * 0.48).max(155.));
        let gap = 5.;
        let usable = w - if has_side { self.side_width + gap } else { 0. };
        ui.row().fill().children(|ui| {
            if has_side {
                self.sidebar(ui);
                if let Some((x, _)) = self.divider(ui, true) {
                    self.side_width = x.clamp(150., w * 0.48);
                }
            }
            if self.secondary.is_some() {
                let left = (usable - gap) * self.ratio;
                self.group_document_area(ui, 0, left.into(), left);
                if let Some((x, _)) = self.divider(ui, false) {
                    self.ratio = ((x - (w - usable)) / (usable - gap)).clamp(0.25, 0.75);
                }
                self.group_document_area(ui, 1, Sizing::FILL, usable - gap - left);
            } else {
                if self.prefs.show_tabs && self.prefs.tab_vertical {
                    self.render_tabs(ui, self.active_tab_bar_pane(), usable);
                }
                self.document_area(ui, 0, Sizing::FILL);
            }
        });
    }
    fn group_document_area(&mut self, ui: &mut Ui<'_>, pane: usize, width: Sizing, available: f32) {
        if !self.group_bars_visible() || !self.prefs.show_tabs {
            self.document_area(ui, pane, width);
            return;
        }
        if self.prefs.tab_vertical {
            ui.row().w(width).h_fill().children(|ui| {
                self.render_tabs(ui, Some(pane), available);
                self.document_area(ui, pane, Sizing::FILL);
            });
        } else {
            ui.column().w(width).h_fill().children(|ui| {
                if !self.prefs.tabs_bottom {
                    self.render_tabs(ui, Some(pane), available);
                }
                self.document_area(ui, pane, Sizing::FILL);
                if self.prefs.tabs_bottom {
                    self.render_tabs(ui, Some(pane), available);
                }
            });
        }
    }
    fn divider(&mut self, ui: &mut Ui<'_>, side: bool) -> Option<(f32, f32)> {
        let s = self.skin();
        let resp = ui.canvas(5, Sizing::FILL).paint(|p| {
            let (_, h) = p.size();
            p.rect(Rect::new(0., 0., 5., h), s.paper);
            p.rect(
                Rect::new(2., 0., 1., h),
                if p.response().hovered() {
                    s.accent
                } else {
                    s.line
                },
            );
        });
        let drag = if side {
            &mut self.drag_side
        } else {
            &mut self.drag_split
        };
        if resp.hovered() && ui.input().pressed {
            *drag = true;
            ui.grab(&resp);
        }
        if !ui.input().down {
            *drag = false;
        }
        if resp.hovered() || *drag {
            ui.set_cursor(CursorIcon::ResizeColumn);
        }
        if *drag { ui.pointer() } else { None }
    }
    fn sidebar(&mut self, ui: &mut Ui<'_>) {
        let sk = self.skin();
        let title = match self.side {
            Side::Folder => self.tr("文件夹工作区", "Workspace"),
            Side::Documents => self.tr("文档列表", "Documents"),
            Side::Symbols => self.tr("函数列表", "Functions"),
            Side::Plugin => self.tr("插件面板", "Plugin panel"),
            Side::Converter => self.tr("转换面板", "Converter"),
            Side::JsonTree => self.tr("JSON 树", "JSON tree"),
            Side::None => "",
        };
        ui.column()
            .w(self.side_width)
            .h_fill()
            .bg(sk.modern.map_or(sk.surface, |p| p.sidebar))
            .children(|ui| {
                ui.row().w_fill().h(34).px(8).gap(4).children(|ui| {
                    ui.text(title)
                        .font_semibold()
                        .text_color(sk.modern.map_or(sk.ui.foreground, |p| p.sidebar_text));
                    ui.spacer();
                    if self.side == Side::Folder {
                        if ui
                            .button("+")
                            .small()
                            .ghost()
                            .tooltip(self.tr("打开文件夹", "Open Folder"))
                            .clicked()
                        {
                            self.pick(Picker::Folder);
                        }
                        if ui
                            .button("↻")
                            .small()
                            .ghost()
                            .tooltip(self.tr("刷新", "Refresh"))
                            .clicked()
                            && let Err(e) = self.workspace.refresh()
                        {
                            self.notify(e);
                        }
                    }
                    if ui
                        .button("×")
                        .small()
                        .ghost()
                        .aria_label(match self.side {
                            Side::Plugin => self.tr("关闭插件面板", "Close plugin panel"),
                            Side::Converter => self.tr("关闭转换面板", "Close converter panel"),
                            Side::JsonTree => self.tr("关闭 JSON 树", "Close JSON tree"),
                            _ => self.tr("关闭侧栏", "Close sidebar"),
                        })
                        .tooltip(self.tr("关闭", "Close"))
                        .clicked()
                    {
                        self.side = Side::None;
                        self.editor_focus();
                    }
                });
                ui.separator();
                match self.side {
                    Side::Folder => {
                        if let Some(root) = self.workspace.root.as_ref() {
                            ui.row().w_fill().px(10).h(28).children(|ui| {
                                ui.text(root.file_name().unwrap_or_default().to_string_lossy())
                                    .font_semibold()
                                    .truncate()
                                    .w_fill()
                                    .tooltip(root.display());
                            });
                            let mut clicked = None;
                            ui.list(self.workspace.rows.len())
                                .row_height(25.)
                                .fill()
                                .show(|ui, i| {
                                    let e = &self.workspace.rows[i];
                                    let name =
                                        e.path.file_name().unwrap_or_default().to_string_lossy();
                                    let prefix = if !e.directory {
                                        "  "
                                    } else if e.expanded {
                                        "▾"
                                    } else {
                                        "▸"
                                    };
                                    let selected = self.doc().path() == Some(e.path.as_path());
                                    if sidebar_row(
                                        ui,
                                        &format!("{prefix}  {name}"),
                                        selected,
                                        e.depth,
                                        sk.modern,
                                    ) {
                                        clicked = Some(i);
                                    }
                                });
                            if let Some(i) = clicked {
                                if self.workspace.rows[i].directory {
                                    if let Err(e) = self.workspace.toggle(i) {
                                        self.notify(e);
                                    }
                                } else {
                                    let path = self.workspace.rows[i].path.clone();
                                    self.open_path(&path);
                                }
                            }
                        } else {
                            ui.column().w_fill().p(12).children(|ui| {
                                if ui
                                    .button(self.tr("打开文件夹…", "Open Folder…"))
                                    .outline()
                                    .w_fill()
                                    .clicked()
                                {
                                    self.pick(Picker::Folder);
                                }
                            });
                        }
                    }
                    Side::Documents => {
                        ui.list(self.tabs.len())
                            .row_height(25.)
                            .fill()
                            .show(|ui, i| {
                                let t = &self.tabs[i];
                                let name = format!(
                                    "{}{}",
                                    if t.dirty() { "●  " } else { "" },
                                    self.visible_tab_name(i)
                                );
                                if sidebar_row(ui, &name, i == self.current, 0, sk.modern) {
                                    self.activate(i);
                                }
                            });
                    }
                    Side::Symbols => {
                        let symbols = workspace::symbols(self.doc());
                        if symbols.is_empty() {
                            ui.column().p(12).children(|ui| {
                                ui.text(self.tr("没有找到函数或标题", "No functions or headings"))
                                    .muted();
                            });
                        }
                        ui.list(symbols.len()).row_height(25.).fill().show(|ui, i| {
                            let (line, name) = &symbols[i];
                            if sidebar_row(
                                ui,
                                &format!("{}  {name}", line + 1),
                                self.doc().line_index(self.doc().cursor()) == *line,
                                0,
                                sk.modern,
                            ) {
                                self.doc_mut().jump(*line, 0, false);
                                self.tab_mut().reveal();
                                self.editor_focus();
                            }
                        });
                    }
                    Side::Plugin => self.plugin_panel_content(ui),
                    Side::Converter => self.render_converter_panel(ui),
                    Side::JsonTree => self.render_json_tree_dock(ui),
                    Side::None => {}
                }
            });
    }
    pub fn status_bar(&mut self, ui: &mut Ui<'_>) {
        let skin = self.skin();
        let height = if skin.classic { 23. } else { 26. };
        let label = format!(
            "{}: {}",
            self.tr("状态栏", "Status bar"),
            self.status_language_label()
        );
        // A separate hit target keeps INS/OVR and transient messages out of the grip.
        let resp = ui.row().w_fill().h(height).gap(0).children(|ui| {
            let status = ui
                .custom_area(3, Sizing::FILL, height)
                .opaque()
                .aria_label(&label)
                .response();
            if !self.fullscreen && !ui.window_maximized() {
                self.resize_grip(ui, skin, height);
            }
            status
        });
        if resp.hovered()
            && let Some((x, _)) = ui.pointer()
        {
            let offset = x - resp.rect().x;
            if let Some((_, _, modal)) = self
                .status_hit
                .iter()
                .find(|(start, end, _)| offset >= *start && offset < *end)
            {
                let popup = *modal;
                ui.set_cursor(CursorIcon::Pointer);
                if resp.clicked() {
                    if popup == Modal::GoTo {
                        self.command(ui, Cmd::Goto);
                    } else if popup == Modal::None {
                        let overwrite = self.doc().overwrite();
                        self.doc_mut().set_overwrite(!overwrite);
                        self.editor_focus();
                    } else {
                        self.prompt(popup);
                    }
                }
            }
        }
    }
    fn resize_grip(&self, ui: &mut Ui<'_>, skin: Skin, height: f32) {
        let enabled = self.modal == Modal::None && self.picker.is_none();
        let grip = ui
            .canvas(20, height)
            .aria_label(self.tr("调整窗口大小", "Resize window"))
            .aria_role(cpui::accesskit::Role::Splitter)
            .paint(|p| {
                let (w, h) = p.size();
                p.rect(Rect::new(0., 0., w, h), skin.status);
                p.rect(Rect::new(0., 0., w, 1.), skin.line);
                let hot = p.response().hovered() || p.response().pressed();
                let color = if hot && enabled {
                    skin.modern.map_or(skin.accent, |p| p.focus)
                } else {
                    skin.status
                        .mix(skin.modern.map_or(skin.ink, |p| p.status_text), 0.55)
                };
                for row in 0..3 {
                    for col in 0..(3 - row) {
                        let x = w - 6. - col as f32 * 4.;
                        let y = h - 6. - row as f32 * 4.;
                        p.rounded(Rect::new(x, y, 2., 2.), 0.75, color);
                    }
                }
            });
        if !enabled {
            return;
        }
        ui.grab(&grip);
        if grip.hovered() || grip.pressed() {
            ui.set_cursor(CursorIcon::ResizeNwse);
        }

        // Preserve the press offset in logical pixels, not a delta from each
        // resized frame. This also avoids drift when the OS clamps a resize.
        let (w, h) = ui.window_size();
        let pointer = ui.pointer();
        let held = grip.pressed() && ui.input().down && ui.window_focused();
        let start = ui.input().pressed;
        let inset = ui.local_mut(
            "window-grip",
            || None,
            |inset| {
                if !held {
                    *inset = None;
                } else if start {
                    *inset = pointer.map(|(x, y)| (w - x, h - y));
                }
                *inset
            },
        );
        if let (Some((dx, dy)), Some((x, y))) = (inset, pointer) {
            let width = (x + dx).max(crate::MIN_WINDOW.0);
            let height = (y + dy).max(crate::MIN_WINDOW.1);
            if (width - w).abs() >= 0.5 || (height - h).abs() >= 0.5 {
                ui.set_window_size(width, height);
            }
        }
    }
    fn status_language_label(&self) -> String {
        let mut label = if self.tab().lang(&self.plugins) == "text" {
            self.tr("普通文本文件", "Normal text file").to_owned()
        } else {
            self.tab_language_label(self.tab())
        };
        if let Some(suffix) = self.json_lint_suffix() {
            if self
                .plugins
                .commands()
                .any(|c| c.host_tool && c.id == "cpnotepad-json-tools.settings")
            {
                label.push_str(&suffix);
            }
        }
        label
    }

    pub fn paint_status(&mut self, f: &mut Frame<'_>, area: Rect) {
        let sk = self.skin();
        let small = area.w < 900.;
        let d = self.doc();
        let pos = d.cursor();
        let line = d.line_index(pos);
        let col = crate::view::columns(&d.text()[d.line_start(line)..pos], d.tab_width());
        let selection = d.selected_text();
        let mut cursor = format!("Ln : {}    Col : {}", line + 1, col + 1);
        if self.tab().multi.active(d) {
            cursor += &format!("    × {}", self.tab().multi.spans.len());
        } else if !selection.is_empty() {
            cursor += &format!(
                "    Sel : {} | {}",
                selection.chars().count(),
                d.line_index(d.selection().end) - d.line_index(d.selection().start) + 1
            );
        } else if !small {
            cursor += &format!("    Pos : {}", pos + 1);
        }
        let format = match d.eol() {
            Eol::CrLf => "Windows (CR LF)",
            Eol::Lf => "Unix (LF)",
            Eol::Cr => "Macintosh (CR)",
        };
        let name = self.status_language_label();
        let status = if self.recording {
            format!("●  {}", self.tr("正在录制", "Recording"))
        } else if self.tab().read_only {
            "R/O".to_owned()
        } else if d.overwrite() {
            "OVR".to_owned()
        } else {
            "INS".to_owned()
        };
        let count = if small {
            format!("{} B   {} L", d.text().len(), d.line_count())
        } else {
            format!(
                "length : {}      lines : {}",
                d.text().len(),
                d.line_count()
            )
        };
        let fields = [
            (status, Modal::None),
            (d.encoding().label().to_string(), Modal::ChooseEncoding),
            (format.to_string(), Modal::ChooseEol),
            (cursor, Modal::GoTo),
            (count, Modal::Summary),
        ];
        self.status_hit.clear();
        f.rect(area, sk.status);
        f.rect(
            Rect::new(area.x, area.y, area.w, 1.),
            sk.modern.map_or(sk.line, |p| p.status_edge),
        );
        let font = Font::ui(12.);
        let y = area.y + area.h / 2. + 4.5;
        let mut right = area.w;
        if self.message.is_empty() {
            for (label, modal) in fields {
                let width = f.measure(font, &label).ceil() + if small { 19. } else { 31. };
                if width > right - 68. {
                    continue;
                }
                let x = right - width;
                f.rect(Rect::new(area.x + x, area.y + 3., 1., area.h - 6.), sk.line);
                f.text(
                    font,
                    (area.x + x + if small { 9. } else { 13. }, y),
                    &label,
                    if self.recording && modal == Modal::None {
                        sk.modern.map_or(Color::hex(0xd04742), |p| p.failure)
                    } else {
                        sk.modern.map_or(sk.ink, |p| p.status_text)
                    },
                    area,
                );
                self.status_hit.push((x, right, modal));
                right = x;
            }
        }
        let label = ellipsize(
            f,
            font,
            if self.message.is_empty() {
                &name
            } else {
                &self.message
            },
            right - 16.,
        );
        f.text(
            font,
            (area.x + 9., y),
            &label,
            if self.message.is_empty() {
                sk.modern.map_or(sk.ink, |p| p.status_text)
            } else {
                sk.modern.map_or(sk.accent, |p| p.marked_border)
            },
            area,
        );
        self.status_hit.push((0., right, Modal::ChooseLanguage));
    }
}
fn sidebar_row(
    ui: &mut Ui<'_>,
    label: &str,
    selected: bool,
    depth: usize,
    modern: Option<crate::vscode_palette::ModernPalette>,
) -> bool {
    let t = ui.theme();
    let background = modern.map_or(if selected { t.selection } else { t.background }, |p| {
        if selected { p.list_active } else { p.sidebar }
    });
    let (_, r) = ui
        .row()
        .w_fill()
        .h(25)
        .px(9 + (depth.min(8) * 12) as i32)
        .bg(background)
        .hover(|s| s.bg(modern.map_or(t.muted, |p| p.list_hover)))
        .children_with_response(|ui| {
            ui.text(label)
                .text_color(modern.map_or(t.foreground, |p| {
                    if selected {
                        p.list_active_text
                    } else {
                        p.sidebar_text
                    }
                }))
                .text_size(12.5)
                .truncate()
                .w_fill();
        });
    if r.hovered() {
        ui.set_cursor(CursorIcon::Pointer);
    }
    r.clicked()
}
fn ellipsize(f: &mut Frame<'_>, font: Font, text: &str, max: f32) -> String {
    if f.measure(font, text) <= max {
        return text.to_owned();
    }
    let mut out = String::new();
    let suffix = f.measure(font, "…");
    for chr in text.graphemes(true) {
        if f.measure(font, &out) + f.measure(font, chr) + suffix > max {
            break;
        }
        out += chr;
    }
    out.push('…');
    out
}

#[cfg(test)]
mod toolbar_layout_tests {
    use super::*;

    #[test]
    fn narrow_toolbar_preserves_every_command_before_and_after_overflow() {
        for extended in [false, true] {
            let want = TOOLBAR
                .iter()
                .flat_map(|group| group.iter().copied())
                .filter(|cmd| extended || !EXTRA_TOOLBAR_ACTIONS.contains(cmd))
                .collect::<Vec<_>>();
            for size in [22., 24., 29., 36.] {
                for width in [180., 320., 710., 1000., 1280., 1920.] {
                    let (visible, overflow) = toolbar_layout(size, width, extended);
                    let have = visible
                        .iter()
                        .map(|&(_, cmd)| cmd)
                        .chain(overflow.iter().copied())
                        .collect::<Vec<_>>();
                    assert_eq!(have, want);
                    let used = visible
                        .iter()
                        .map(|&(divider, _)| size + 1. + if divider { 8. } else { 0. })
                        .sum::<f32>()
                        + if overflow.is_empty() { 0. } else { size + 1. };
                    assert!(used <= width - 8.);
                }
            }
        }
    }

    #[test]
    fn plugin_toolbar_never_displaces_host_actions_beyond_the_single_overflow_trigger() {
        for extended in [false, true] {
            for h in [22., 24., 29., 36.] {
                for width in [80., 180., 320., 480., 960., 1100., 1280., 1920., 2600.] {
                    let (visible, overflow) = toolbar_layout(h, width, extended);
                    for count in [0, 1, 4, 128, 512] {
                        let (base, rest, direct) = crate::plugin_toolbar::layout(
                            h,
                            width,
                            visible.clone(),
                            overflow.clone(),
                            count,
                        );
                        let expected = visible
                            .iter()
                            .map(|&(_, c)| c)
                            .chain(overflow.iter().copied())
                            .collect::<Vec<_>>();
                        assert_eq!(
                            base.iter()
                                .map(|&(_, c)| c)
                                .chain(rest.iter().copied())
                                .collect::<Vec<_>>(),
                            expected
                        );
                        assert!(direct <= count);
                        assert!(rest.is_empty() || direct == 0);
                        if !overflow.is_empty() || count == 0 {
                            assert_eq!((&base, &rest), (&visible, &overflow));
                        }
                        let used = base
                            .iter()
                            .map(|&(d, _)| h + 1. + if d { 8. } else { 0. })
                            .sum::<f32>()
                            + if direct > 0 {
                                8. + direct as f32 * (h + 1.)
                            } else {
                                0.
                            }
                            + if rest.is_empty() && direct == count {
                                0.
                            } else {
                                h + 1.
                            };
                        assert!(used <= width - 8., "{extended}/{h}/{width}/{count}: {used}");
                        if base.len() < visible.len() {
                            let next = visible[base.len()].0;
                            let host_used = base
                                .iter()
                                .map(|&(d, _)| h + 1. + if d { 8. } else { 0. })
                                .sum::<f32>();
                            assert!(
                                host_used + h + 1. + h + 1. + if next { 8. } else { 0. }
                                    > width - 8.
                            );
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn every_toolbar_action_has_all_original_icon_variants() {
        let icons = Icons::new();
        for command in TOOLBAR.iter().flat_map(|group| group.iter().copied()) {
            for variant in 0..4 {
                assert!(
                    icons.get(command.icon(), variant).is_some(),
                    "{command:?} missing variant {variant}"
                );
            }
        }
    }
}
