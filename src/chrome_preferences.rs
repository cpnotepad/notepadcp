// SPDX-License-Identifier: MIT
//! Independent light/dark toolbar and tab style settings; behavior is shared.
use crate::{app::Editor, chrome::Skin};
use cpui::{Color, Ui};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "kebab-case")]
pub(crate) enum ToolbarSize {
    #[default]
    Theme,
    Compact,
    Large,
}

impl ToolbarSize {
    pub(crate) fn height(self, classic: bool) -> f32 {
        match self {
            Self::Theme if classic => 24.,
            Self::Theme => 29.,
            Self::Compact => 22.,
            Self::Large => 36.,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "kebab-case")]
pub(crate) enum ToolbarIcons {
    #[default]
    Theme,
    Classic,
    Outline,
}

impl ToolbarIcons {
    pub(crate) fn set(self, skin: Skin) -> usize {
        match (self, skin.dark) {
            (Self::Theme, _) => skin.set,
            (Self::Classic, false) => 0,
            (Self::Classic, true) => 3,
            (Self::Outline, false) => 2,
            (Self::Outline, true) => 1,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(default, rename_all = "kebab-case")]
pub(crate) struct ChromeAppearance {
    pub(crate) toolbar_size: ToolbarSize,
    pub(crate) toolbar_icons: ToolbarIcons,
    pub(crate) toolbar_extra_actions: bool,
    pub(crate) compact_tabs: bool,
    pub(crate) alternate_tab_icons: bool,
    pub(crate) tint_inactive_tabs: bool,
    pub(crate) active_tab_indicator: bool,
    pub(crate) inactive_tab_color: Option<u32>,
    pub(crate) active_indicator_color: Option<u32>,
}

impl Default for ChromeAppearance {
    fn default() -> Self {
        Self {
            toolbar_size: ToolbarSize::Theme,
            toolbar_icons: ToolbarIcons::Theme,
            toolbar_extra_actions: true,
            compact_tabs: false,
            alternate_tab_icons: false,
            tint_inactive_tabs: true,
            active_tab_indicator: true,
            inactive_tab_color: None,
            active_indicator_color: None,
        }
    }
}

impl ChromeAppearance {
    pub(crate) fn validate(&mut self) {
        self.inactive_tab_color = self.inactive_tab_color.filter(|&rgb| rgb <= 0xffffff);
        self.active_indicator_color = self.active_indicator_color.filter(|&rgb| rgb <= 0xffffff);
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(default)]
pub(crate) struct ChromeProfiles {
    pub(crate) light: ChromeAppearance,
    pub(crate) dark: ChromeAppearance,
}

impl ChromeProfiles {
    pub(crate) fn for_mode(self, dark: bool) -> ChromeAppearance {
        if dark { self.dark } else { self.light }
    }

    pub(crate) fn edit(&mut self, dark: bool) -> &mut ChromeAppearance {
        if dark {
            &mut self.dark
        } else {
            &mut self.light
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum EditProfile {
    #[default]
    Current,
    Light,
    Dark,
}

impl EditProfile {
    pub(crate) fn dark(self, current: bool) -> bool {
        match self {
            Self::Current => current,
            Self::Light => false,
            Self::Dark => true,
        }
    }
}

pub(crate) fn active_indicator(skin: Skin) -> Color {
    if let Some(p) = skin.modern {
        p.tab_break
    } else if skin.classic {
        Color::hex(0xf59b31)
    } else {
        skin.accent
    }
}

pub(crate) fn inactive_bg(skin: Skin) -> Color {
    skin.modern.map_or(skin.track, |p| p.tab_off)
}

/// Resolve a color token that is translucent on a known opaque surface.
pub(crate) fn over_surface(surface: Color, layer: Color) -> Color {
    surface.mix(layer, layer.a).alpha(1.)
}

fn luminance(c: Color) -> f32 {
    fn linear(x: f32) -> f32 {
        if x <= 0.04045 {
            x / 12.92
        } else {
            ((x + 0.055) / 1.055).powf(2.4)
        }
    }
    linear(c.r) * 0.2126 + linear(c.g) * 0.7152 + linear(c.b) * 0.0722
}

pub(crate) fn contrast_ratio(a: Color, b: Color) -> f32 {
    let left = luminance(a);
    let right = luminance(b);
    (left.max(right) + 0.05) / (left.min(right) + 0.05)
}

/// Leave stock palettes alone. For a custom tab background, keep an
/// already-readable foreground or fall back to higher-contrast black/white.
pub(crate) fn readable_tab_text(normal: Color, custom_background: Color) -> Color {
    let surface = luminance(custom_background);
    if contrast_ratio(normal, custom_background) >= 4.5 {
        normal
    } else if (surface + 0.05) / 0.05 >= 1.05 / (surface + 0.05) {
        Color::hex(0x000000)
    } else {
        Color::hex(0xffffff)
    }
}

/// Unsaved-document marker is the only red text on a normal tab. Choose
/// a red that is legible in its appearance, including custom tab fills.
pub(crate) fn dirty_tab_ink(dark: bool, background: Color) -> Color {
    let red = Color::hex(if dark { 0xff626b } else { 0xc62828 });
    highlight_ink(red, background)
}

/// Only on highlighted editor cells, retain the token hue as far as
/// possible while making the text legible over the current highlight.
pub(crate) fn highlight_ink(normal: Color, background: Color) -> Color {
    let target = readable_tab_text(normal, background);
    if target == normal {
        return normal;
    }
    let mut low = 0.;
    let mut high = 1.;
    for _ in 0..9 {
        let middle = (low + high) / 2.;
        if contrast_ratio(normal.mix(target, middle), background) >= 4.52 {
            high = middle;
        } else {
            low = middle;
        }
    }
    normal.mix(target, high)
}

fn rgb(c: Color) -> u32 {
    let u = |v: f32| (v.clamp(0., 1.) * 255.).round() as u32;
    (u(c.r) << 16) | (u(c.g) << 8) | u(c.b)
}

impl Editor {
    pub(crate) fn chrome_appearance(&self) -> ChromeAppearance {
        self.prefs.chrome.for_mode(self.dark_now)
    }

    pub(crate) fn chrome_preferences(&mut self, ui: &mut Ui<'_>) -> bool {
        let english = self.prefs.english;
        let t = |zh: &'static str, en: &'static str| if english { en } else { zh };
        ui.text(t("外观按模式设置", "Appearance per mode"))
            .font_semibold();
        let _ = ui
            .select(
                &mut self.chrome_profile_editor,
                &[
                    (EditProfile::Current, t("当前模式", "Current mode")),
                    (EditProfile::Light, t("浅色", "Light mode")),
                    (EditProfile::Dark, t("深色", "Dark mode")),
                ],
            )
            .changed();
        let dark = self.chrome_profile_editor.dark(self.dark_now);
        let editing = if dark {
            t("正在编辑深色外观", "Editing dark appearance")
        } else {
            t("正在编辑浅色外观", "Editing light appearance")
        };
        ui.text(editing).text_sm().muted();
        let skin = self.skin_for(dark);
        let profile = self.prefs.chrome.edit(dark);
        let mut changed = false;
        ui.key(u64::from(dark), |ui| {
            ui.text(t("工具栏图标", "Toolbar icons")).muted();
            changed |= ui
                .select(
                    &mut profile.toolbar_icons,
                    &[
                        (ToolbarIcons::Theme, t("跟随主题", "Follow theme")),
                        (ToolbarIcons::Classic, t("经典彩色", "Classic color")),
                        (ToolbarIcons::Outline, t("现代线性", "Modern outline")),
                    ],
                )
                .changed();
            ui.text(t("工具栏大小", "Toolbar size")).muted();
            changed |= ui
                .select(
                    &mut profile.toolbar_size,
                    &[
                        (ToolbarSize::Theme, t("主题默认", "Theme default")),
                        (ToolbarSize::Compact, t("紧凑", "Compact")),
                        (ToolbarSize::Large, t("大", "Large")),
                    ],
                )
                .changed();
            changed |= ui
                .checkbox(
                    &mut profile.toolbar_extra_actions,
                    t("显示扩展工具栏命令", "Show extra toolbar commands"),
                )
                .changed();
            ui.separator();
            changed |= ui
                .checkbox(
                    &mut profile.compact_tabs,
                    t("紧凑标签栏", "Compact tab bar"),
                )
                .changed();
            changed |= ui
                .checkbox(
                    &mut profile.alternate_tab_icons,
                    t("使用勾号、铅笔和锁图标", "Use check, pencil and lock icons"),
                )
                .changed();
            changed |= ui
                .checkbox(
                    &mut profile.tint_inactive_tabs,
                    t("区分未选中标签的底色", "Tint inactive tabs"),
                )
                .changed();
            if profile.tint_inactive_tabs {
                changed |= color_control(
                    ui,
                    t("未选中标签底色", "Inactive tab color"),
                    t("跟随主题", "Follow theme"),
                    &mut profile.inactive_tab_color,
                    inactive_bg(skin),
                );
            }
            changed |= ui
                .checkbox(
                    &mut profile.active_tab_indicator,
                    t("为选中标签绘制彩色条", "Draw an active tab indicator"),
                )
                .changed();
            if profile.active_tab_indicator {
                changed |= color_control(
                    ui,
                    t("选中标签指示条颜色", "Active tab indicator color"),
                    t("跟随主题", "Follow theme"),
                    &mut profile.active_indicator_color,
                    active_indicator(skin),
                );
            }
            if *profile != ChromeAppearance::default()
                && ui
                    .button(t("恢复该模式默认外观", "Reset this mode's appearance"))
                    .small()
                    .outline()
                    .clicked()
            {
                *profile = ChromeAppearance::default();
                changed = true;
            }
        });
        changed
    }
}

fn color_control(
    ui: &mut Ui<'_>,
    label: &'static str,
    reset: &'static str,
    saved: &mut Option<u32>,
    fallback: Color,
) -> bool {
    let mut changed = false;
    ui.row().gap(5).items_center().children(|ui| {
        ui.text(label).muted().w_fill();
        let mut display = saved.map_or(fallback, Color::hex);
        if ui.color_picker(&mut display).aria_label(label).changed() {
            *saved = Some(rgb(display));
            changed = true;
        }
        if ui
            .button(reset)
            .small()
            .ghost()
            .disabled(saved.is_none())
            .clicked()
        {
            *saved = None;
            changed = true;
        }
    });
    changed
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn custom_surfaces_keep_text_readable_and_invalid_colors_fall_back() {
        assert_eq!(
            readable_tab_text(Color::hex(0x1b1720), Color::hex(0x121212)),
            Color::hex(0xffffff)
        );
        assert_eq!(
            readable_tab_text(Color::hex(0xefefef), Color::hex(0xf7f7f7)),
            Color::hex(0x000000)
        );
        assert_eq!(
            readable_tab_text(Color::hex(0xefffdd), Color::hex(0x122036)),
            Color::hex(0xefffdd)
        );
        let mut appearance = ChromeAppearance {
            inactive_tab_color: Some(0x1ffffff),
            active_indicator_color: Some(0x000000),
            ..Default::default()
        };
        appearance.validate();
        assert_eq!(appearance.inactive_tab_color, None);
        assert_eq!(appearance.active_indicator_color, Some(0x000000));
    }
}
