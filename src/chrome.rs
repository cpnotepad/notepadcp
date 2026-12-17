//! Native desktop chrome: two complete icon sets, command strip, document tabs,
//! workspace, split editor panes and a live, interactive status bar.
use crate::{
    app::{Editor, Modal, Side},
    files::Picker,
    menu::{Cmd, TOOLBAR, language_label},
    workspace,
};
use cpui::{Bitmap, Color, CursorIcon, Font, Frame, Rect, Sizing, Theme, Ui};
use notepadcp_core::Eol;
use std::collections::BTreeMap;
use unicode_segmentation::UnicodeSegmentation;

include!(concat!(env!("OUT_DIR"), "/icons.rs"));
pub struct Icons(BTreeMap<&'static str, [Bitmap; 4]>);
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
        let family = self.current_family(dark);
        let t = family.palette(dark).unwrap();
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
            ui.muted = p.list_hover;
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
        let h = match self.prefs.toolbar_size {
            1 => 22.,
            2 => 36.,
            _ => {
                if skin.classic {
                    24.
                } else {
                    29.
                }
            }
        };
        let mut t = skin.ui;
        t.control_height_sm = h;
        let w = ui.window_size().0;
        let mut x = 7.;
        ui.with_theme(t, |ui| {
            ui.row()
                .w_fill()
                .h(h + 6.)
                .px(4)
                .gap(1)
                .bg(skin.surface)
                .children(|ui| {
                    let mut overflow = vec![];
                    for (i, group) in TOOLBAR.iter().enumerate() {
                        if i > 0 && x + h + 46. < w {
                            ui.canvas(7., h)
                                .paint(|p| p.rect(Rect::new(3., 3., 1., h - 6.), skin.line));
                            x += 8.;
                        }
                        for &cmd in *group {
                            if x + h + 34. > w {
                                overflow.push(cmd);
                                continue;
                            }
                            let Some(icon) = self.icons.get(cmd.icon(), skin.set) else {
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
                            x += h + 1.;
                        }
                    }
                    if !overflow.is_empty() {
                        let r = ui
                            .button("»")
                            .small()
                            .ghost()
                            .tooltip(self.tr("更多命令", "More commands"))
                            .response();
                        ui.dropdown_menu(&r)
                            .children(|ui| self.items(ui, &overflow));
                    }
                });
        });
    }
    fn tab_layout(&mut self, ui: &Ui<'_>, width: f32) {
        let max = (width - 78.).max(100.);
        let text = Font::ui(13.);
        let widths: Vec<_> = self
            .tabs
            .iter()
            .map(|t| (ui.font_system().measure(text, &t.name).ceil() + 53.).clamp(94., 218.))
            .collect();
        self.first_tab = self.first_tab.min(widths.len() - 1);
        if self.tab().id as usize != self.current_scroll {
            self.current_scroll = self.tab().id as usize;
            self.first_tab = self.first_tab.min(self.current);
            let mut total = widths[self.first_tab..=self.current].iter().sum::<f32>();
            while total > max && self.first_tab < self.current {
                total -= widths[self.first_tab];
                self.first_tab += 1;
            }
        }
        self.tab_hits.clear();
        let mut x = if self.skin().classic { 0. } else { 5. };
        for (i, &w) in widths.iter().enumerate().skip(self.first_tab) {
            if x + w > max && i > self.first_tab {
                break;
            }
            self.tab_hits.push((i, x, w));
            x += w;
        }
    }
    fn group_tab_layout(&mut self, ui: &Ui<'_>, pane: usize, width: f32) {
        let max = (width - 78.).max(30.);
        let entries: Vec<_> = self
            .pane_members(pane)
            .into_iter()
            .map(|idx| {
                let w = (ui
                    .font_system()
                    .measure(Font::ui(13.), &self.tabs[idx].name)
                    .ceil()
                    + 53.)
                    .clamp(94., 218.)
                    .min(max);
                (idx, self.tabs[idx].id, w)
            })
            .collect();
        let classic = self.skin().classic;
        let group = &mut self.pane_groups.as_mut().expect("pane groups")[pane];
        group.first = group.first.min(entries.len().saturating_sub(1));
        if group.active != group.last_shown_active {
            group.last_shown_active = group.active;
            if let Some(active) = entries.iter().position(|e| Some(e.1) == group.active) {
                group.first = group.first.min(active);
                let mut width = entries[group.first..=active]
                    .iter()
                    .map(|entry| entry.2)
                    .sum::<f32>();
                while width > max && group.first < active {
                    width -= entries[group.first].2;
                    group.first += 1;
                }
            }
        }
        group.hits.clear();
        let mut x = if classic { 0. } else { 5. };
        for (idx, _, w) in entries.into_iter().skip(group.first) {
            if x + w > max + 5. && !group.hits.is_empty() {
                break;
            }
            group.hits.push((idx, x, w));
            x += w;
        }
    }

    pub fn tabs_bar(&mut self, ui: &mut Ui<'_>) {
        let pane = self
            .pane_groups
            .is_some()
            .then_some(usize::from(self.right));
        self.render_tabs(ui, pane);
    }

    fn render_tabs(&mut self, ui: &mut Ui<'_>, pane: Option<usize>) {
        let skin = self.skin();
        let height = if self.prefs.compact_tabs {
            26.
        } else if skin.classic {
            29.
        } else {
            35.
        };
        let resp = ui
            .custom_area(pane.map_or(2, |side| 4 + side as u32), Sizing::FILL, height)
            .opaque()
            .aria_label(match pane {
                Some(0) => self.tr("左侧文档标签", "Left document tabs"),
                Some(_) => self.tr("右侧文档标签", "Right document tabs"),
                None => self.tr("文档标签", "Documents"),
            })
            .response();
        let area = resp.rect();
        let width = if area.w > 0. {
            area.w
        } else {
            ui.window_size().0
        };
        if let Some(side) = pane {
            self.group_tab_layout(ui, side, width);
        } else {
            self.tab_layout(ui, width);
        }
        let at = ui.pointer().map(|(x, _)| x - area.x).unwrap_or(-1.);
        let hits = pane
            .and_then(|side| self.pane_groups.as_ref().map(|g| &g[side].hits))
            .unwrap_or(&self.tab_hits);
        let hit = hits
            .iter()
            .copied()
            .find(|&(_, x, w)| at >= x && at < x + w);
        let hover = hit.filter(|_| resp.hovered()).map(|(i, x, w)| {
            (
                i,
                self.prefs.tab_close_button && self.can_close_tab(i) && at >= x + w - 23.,
            )
        });
        if let Some(group) = pane.and_then(|side| self.pane_groups.as_mut().map(|g| &mut g[side])) {
            group.hover = hover;
        } else {
            self.tab_hover = hover;
        }
        if resp.hovered() {
            if let Some((idx, close)) = hover {
                let pin = hit.is_some_and(|(_, x, _)| Self::over_tab_pin(at, x));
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
                    ui.tooltip(&resp, self.tabs[idx].caption());
                }
            }
            if ui.input().scroll != 0. {
                if let Some(group) =
                    pane.and_then(|side| self.pane_groups.as_mut().map(|g| &mut g[side]))
                {
                    group.first = if ui.input().scroll > 0. {
                        (group.first + 1).min(group.ids.len().saturating_sub(1))
                    } else {
                        group.first.saturating_sub(1)
                    };
                } else {
                    self.first_tab = if ui.input().scroll > 0. {
                        (self.first_tab + 1).min(self.tabs.len() - 1)
                    } else {
                        self.first_tab.saturating_sub(1)
                    };
                }
                ui.request_repaint();
            }
            if ui.input().pressed {
                self.drag_tab_pane = pane;
                self.pin_press = hit
                    .filter(|&(_, x, _)| Self::over_tab_pin(at, x))
                    .map(|(i, _, _)| self.tabs[i].id);
                self.drag_tab = hit
                    .filter(|&(i, x, w)| {
                        !Self::over_tab_pin(at, x)
                            && (!self.prefs.tab_close_button
                                || !self.can_close_tab(i)
                                || at < x + w - 23.)
                    })
                    .map(|(idx, _, _)| self.tabs[idx].id);
            }
            if resp.secondary_clicked()
                && let Some((i, _, _)) = hit
            {
                self.activate_tab_hit(i, pane);
                self.context_tab = i;
            }
            if ui.input().released
                && let (Some(side), Some(source), Some(id)) =
                    (pane, self.drag_tab_pane, self.drag_tab)
                && side != source
                && at < width - 75.
            {
                let before = hit.and_then(|(i, x, w)| {
                    if at < x + w / 2. {
                        Some(self.tabs[i].id)
                    } else {
                        self.pane_groups
                            .as_ref()?
                            .get(side)?
                            .hits
                            .iter()
                            .find(|(_, left, _)| *left > x)
                            .and_then(|(next, _, _)| self.tabs.get(*next).map(|tab| tab.id))
                    }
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
                if let Some((i, x, w)) = hit {
                    let origin = self
                        .drag_tab
                        .and_then(|id| self.tabs.iter().position(|t| t.id == id));
                    if let Some(from) = origin.filter(|&from| from != i) {
                        if self.tabs[from].pinned == self.tabs[i].pinned {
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
                        if resp.clicked()
                            && pressed_id == self.tabs[i].id
                            && Self::over_tab_pin(at, x)
                        {
                            self.toggle_tab_pin(i);
                        }
                    } else if self.can_close_tab(i)
                        && ((self.prefs.tab_middle_close && resp.middle_clicked())
                            || (self.prefs.tab_double_close && resp.double_clicked())
                            || (self.prefs.tab_close_button && at >= x + w - 23.))
                    {
                        self.activate_tab_hit(i, pane);
                        self.command(ui, Cmd::Close);
                    } else {
                        self.activate_tab_hit(i, pane);
                    }
                } else if at >= width - 75. {
                    if let Some(side) = pane {
                        self.focus_pane(side);
                    }
                    if at >= width - 25. {
                        self.command(ui, Cmd::New);
                    } else if at >= width - 50. {
                        self.command(ui, Cmd::Next);
                    } else {
                        self.command(ui, Cmd::Previous);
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
            self.items(ui, &[Cmd::Pin, Cmd::Close, Cmd::CloseAll]);
            self.close_multiple_menu(ui);
            ui.menu_separator();
            self.items(ui, &[Cmd::Save, Cmd::SaveAs, Cmd::Reload, Cmd::ReadOnly]);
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
        self.paint_tab_strip(f, area, &self.tab_hits, self.tab_hover, Some(self.current));
    }

    pub fn paint_group_tabs(&self, f: &mut Frame<'_>, area: Rect, pane: usize) {
        if let Some(groups) = &self.pane_groups {
            let group = &groups[pane];
            self.paint_tab_strip(
                f,
                area,
                &group.hits,
                group.hover,
                self.displayed_in_pane(pane),
            );
        }
    }

    fn paint_tab_strip(
        &self,
        f: &mut Frame<'_>,
        area: Rect,
        hits: &[(usize, f32, f32)],
        hover: Option<(usize, bool)>,
        active: Option<usize>,
    ) {
        let sk = self.skin();
        f.rect(area, sk.track);
        f.rect(
            Rect::new(area.x, area.y + area.h - 1., area.w, 1.),
            sk.modern.map_or(sk.line, |p| p.tab_bar_edge),
        );
        let font = Font::ui(13.);
        for &(i, offset, width) in hits {
            let Some(tab) = self.tabs.get(i) else {
                continue;
            };
            let selected = Some(i) == active;
            let hovered = hover.is_some_and(|(n, _)| n == i);
            let x = area.x + offset;
            let y = area.y;
            let ty = if sk.classic { y + 1. } else { y + 4. };
            let r = Rect::new(x, ty, width, area.y + area.h - ty);
            if selected || hovered {
                f.rounded(
                    r,
                    if sk.classic { 0. } else { 5. },
                    sk.modern
                        .map_or(if selected { sk.paper } else { sk.surface }, |p| {
                            if selected { p.tab_on } else { p.tab_hover }
                        }),
                );
                if !sk.classic {
                    f.rect(
                        Rect::new(x, ty + r.h - 6., width, 6.),
                        sk.modern
                            .map_or(if selected { sk.paper } else { sk.surface }, |p| {
                                if selected { p.tab_on } else { p.tab_hover }
                            }),
                    );
                }
            }
            if !selected
                && !hovered
                && let Some(p) = sk.modern
            {
                f.rect(r, p.tab_off);
            }
            if selected {
                let col = if let Some(p) = sk.modern {
                    p.tab_break
                } else if sk.classic {
                    Color::hex(0xf59b31)
                } else {
                    sk.accent
                };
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
            if tab.pinned {
                self.icons
                    .draw(f, "pin", sk.set, Rect::new(x + 7., mid - 7.5, 15., 15.), r);
            } else if selected || hovered {
                self.icons.draw(
                    f,
                    "pin-outline",
                    sk.set,
                    Rect::new(x + 7., mid - 7.5, 15., 15.),
                    r,
                );
            } else {
                self.icons
                    .draw(f, id, sk.set, Rect::new(x + 7., mid - 7.5, 15., 15.), r);
            }
            let dirty_label;
            let name = if tab.dirty() && (tab.pinned || selected || hovered) {
                dirty_label = format!("*{}", tab.name);
                &dirty_label
            } else {
                &tab.name
            };
            let label = ellipsize(
                f,
                font,
                name,
                width
                    - if self.prefs.tab_close_button {
                        49.
                    } else {
                        30.
                    },
            );
            f.text(
                font,
                (x + 26., mid + 4.),
                &label,
                sk.modern
                    .map_or(if selected { sk.ink } else { sk.muted }, |p| {
                        if tab.dirty() {
                            p.changed
                        } else if selected {
                            p.tab_text_on
                        } else if hovered {
                            p.tab_text_hover
                        } else {
                            p.tab_text_off
                        }
                    }),
                r,
            );
            if self.prefs.tab_close_button && self.can_close_tab(i) {
                if hover == Some((i, true)) {
                    f.rounded(Rect::new(x + width - 21., mid - 8., 16., 16.), 3., sk.line);
                }
                self.icons.draw(
                    f,
                    "tab-close",
                    sk.set,
                    Rect::new(x + width - 19., mid - 6., 12., 12.),
                    r,
                );
            }
        }
        for (n, id) in ["previous", "next", "new"].iter().enumerate() {
            let x = area.x + area.w - 75. + n as f32 * 25.;
            if n == 2 {
                let y = area.y + area.h * 0.5;
                f.rect(Rect::new(x + 6., y, 12., 1.5), sk.muted);
                f.rect(Rect::new(x + 11., y - 5., 1.5, 12.), sk.muted);
            } else {
                self.icons.draw(
                    f,
                    id,
                    sk.set,
                    Rect::new(x + 5., area.y + area.h / 2. - 7., 14., 14.),
                    area,
                );
            }
        }
    }
    pub fn panes(&mut self, ui: &mut Ui<'_>) {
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
                self.group_document_area(ui, 0, left.into());
                if let Some((x, _)) = self.divider(ui, false) {
                    self.ratio = ((x - (w - usable)) / (usable - gap)).clamp(0.25, 0.75);
                }
                self.group_document_area(ui, 1, Sizing::FILL);
            } else {
                self.document_area(ui, 0, Sizing::FILL);
            }
        });
    }
    fn group_document_area(&mut self, ui: &mut Ui<'_>, pane: usize, width: Sizing) {
        if !self.group_bars_visible() || !self.prefs.show_tabs {
            self.document_area(ui, pane, width);
            return;
        }
        ui.column().w(width).h(Sizing::FILL).children(|ui| {
            if !self.prefs.tabs_bottom {
                self.render_tabs(ui, Some(pane));
            }
            self.document_area(ui, pane, Sizing::FILL);
            if self.prefs.tabs_bottom {
                self.render_tabs(ui, Some(pane));
            }
        });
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
                        .tooltip(self.tr("关闭", "Close"))
                        .clicked()
                    {
                        self.side = Side::None;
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
                                let name =
                                    format!("{}{}", if t.dirty() { "●  " } else { "" }, t.name);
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
                    Side::None => {}
                }
            });
    }
    pub fn status_bar(&mut self, ui: &mut Ui<'_>) {
        let resp = ui
            .custom_area(3, Sizing::FILL, if self.skin().classic { 23. } else { 26. })
            .opaque()
            .aria_label(self.tr("状态栏", "Status bar"))
            .response();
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
        let lang = self.tab().lang(&self.plugins);
        let name = if lang == "text" {
            self.tr("普通文本文件", "Normal text file").to_owned()
        } else {
            language_label(lang)
        };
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
