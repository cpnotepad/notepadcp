//! One family preference per appearance, driven by CPUI's native OS theme signal.
use crate::app::Editor;
use cpui::{Appearance, Color, Rect, Theme, Ui};
use notepadcp_plugins::{Palette, Theme as Family};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Mode {
    #[default]
    System,
    Light,
    Dark,
}
impl Mode {
    pub fn appearance(self) -> Appearance {
        match self {
            Self::System => Appearance::System,
            Self::Light => Appearance::Light,
            Self::Dark => Appearance::Dark,
        }
    }
    pub fn manual(dark: bool) -> Self {
        if dark { Self::Dark } else { Self::Light }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(default)]
pub struct ThemeChoices {
    pub mode: Mode,
    pub light: String,
    pub dark: String,
}
impl Default for ThemeChoices {
    fn default() -> Self {
        Self {
            mode: Mode::System,
            light: "classic".into(),
            dark: "modern".into(),
        }
    }
}
impl ThemeChoices {
    pub fn id(&self, dark: bool) -> &str {
        if dark { &self.dark } else { &self.light }
    }
    fn id_mut(&mut self, dark: bool) -> &mut String {
        if dark {
            &mut self.dark
        } else {
            &mut self.light
        }
    }
    pub fn normalize(&mut self) {
        fn valid(id: &str) -> bool {
            (1..=64).contains(&id.len())
                && id.starts_with(|c: char| c.is_ascii_lowercase())
                && id.bytes().all(|b| {
                    b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'-' | b'_' | b'.')
                })
        }
        for (dark, fallback) in [(false, "classic"), (true, "modern")] {
            if !valid(self.id(dark)) {
                *self.id_mut(dark) = fallback.into();
            }
        }
    }
}

impl Editor {
    pub fn theme_choices(&self) -> &ThemeChoices {
        &self.prefs.theme_choices
    }
    pub fn current_family(&self, dark: bool) -> &Family {
        self.plugins
            .theme(self.theme_choices().id(dark))
            .unwrap_or_else(|| {
                self.plugins
                    .theme(if dark { "modern" } else { "classic" })
                    .expect("built-in themes cannot be disabled")
            })
    }
    pub fn current_palette(&self) -> &Palette {
        self.current_family(self.dark_now).palette(self.dark_now)
    }
    pub fn native_appearance(&self) -> Appearance {
        self.theme_choices().mode.appearance()
    }
    pub fn native_themes(&self) -> (Theme, Theme) {
        (self.skin_for(false).ui, self.skin_for(true).ui)
    }
    pub fn update_appearance(&mut self, ui: &mut Ui<'_>) {
        let (light, dark) = self.native_themes();
        let settings = (self.native_appearance(), light, dark);
        if self.last_theme.as_ref() != Some(&settings) {
            ui.set_themes(light, dark);
            ui.set_appearance(settings.0);
            self.last_theme = Some(settings);
        }
        self.system_dark_now = ui.system_is_dark();
        self.dark_now = match self.theme_choices().mode {
            Mode::System => ui.theme().is_dark(),
            Mode::Light => false,
            Mode::Dark => true,
        };
    }
    fn set_theme_choices(&mut self, next: ThemeChoices) {
        self.dark_now = match next.mode {
            Mode::Dark => true,
            Mode::Light => false,
            Mode::System => self.dark_now,
        };
        self.prefs.theme_choices = next;
        self.changed_settings = true;
    }
    pub fn select_mode(&mut self, mode: Mode) {
        let mut next = self.theme_choices().clone();
        next.mode = mode;
        self.set_theme_choices(next);
    }
    pub fn select_family(&mut self, id: &str, dark: bool) {
        if self.plugins.theme(id).is_none() {
            return;
        }
        let mut next = self.theme_choices().clone();
        next.mode = Mode::manual(dark);
        *next.id_mut(dark) = id.into();
        self.set_theme_choices(next);
    }
    pub fn theme_label(&self, id: &str, name: &str) -> String {
        match id {
            "classic" => self.tr("经典", "Classic").into(),
            "modern" => self.tr("现代", "Modern").into(),
            _ => name.into(),
        }
    }
    pub fn theme_preferences(&mut self, ui: &mut Ui<'_>, compact: bool, narrow: bool) {
        let english = self.prefs.english;
        let tr = |zh, en| if english { en } else { zh };
        let mut next = self.theme_choices().clone();
        let choices = [
            (Mode::System, tr("跟随系统", "Follow system")),
            (Mode::Light, tr("固定浅色", "Always light")),
            (Mode::Dark, tr("固定深色", "Always dark")),
        ];
        let mode_row = |ui: &mut Ui<'_>, mode: &mut Mode| {
            ui.column().w_fill().gap(3).children(|ui| {
                ui.text(tr("外观模式", "Appearance mode")).font_medium();
                ui.text(tr("随系统或固定模式。", "System or fixed mode."))
                    .muted()
                    .text_sm()
                    .line_clamp(2);
            });
            ui.select(mode, &choices)
                .w(if narrow {
                    cpui::Sizing::FILL
                } else if compact {
                    164.0.into()
                } else {
                    188.0.into()
                })
                .aria_label(tr("外观模式", "Appearance mode"))
                .changed()
        };
        let mut changed = if narrow {
            ui.column()
                .w_fill()
                .gap(7)
                .children(|ui| mode_row(ui, &mut next.mode))
        } else {
            ui.row()
                .w_fill()
                .items_center()
                .gap(10)
                .children(|ui| mode_row(ui, &mut next.mode))
        };
        ui.separator();
        let themes = self
            .plugins
            .themes()
            .map(|t| (t.id.clone(), self.theme_label(&t.id, &t.name)))
            .collect::<Vec<_>>();
        for (dark, caption, hint) in [
            (
                false,
                tr("浅色主题", "Light theme"),
                tr("浅色外观的配色。", "Light mode palette."),
            ),
            (
                true,
                tr("深色主题", "Dark theme"),
                tr("深色外观的配色。", "Dark mode palette."),
            ),
        ] {
            if (next.mode == Mode::Dark && !dark) || (next.mode == Mode::Light && dark) {
                continue;
            }
            let fallback = self.current_family(dark);
            let available = themes.iter().any(|(id, _)| id == next.id(dark));
            let mut id = if available {
                next.id(dark).to_owned()
            } else {
                fallback.id.clone()
            };
            let palette = *self.plugins.theme(&id).unwrap().palette(dark);
            ui.key(dark, |ui| {
                let description = |ui: &mut Ui<'_>| {
                    ui.column().w_fill().gap(4).children(|ui| {
                        ui.text(caption).font_medium();
                        ui.text(hint).muted().text_sm().line_clamp(2);
                    });
                };
                let picker = |ui: &mut Ui<'_>, id: &mut String| {
                    ui.select(id, &themes)
                        .w(if narrow {
                            cpui::Sizing::FILL
                        } else if compact {
                            154.0.into()
                        } else {
                            202.0.into()
                        })
                        .aria_label(caption)
                        .changed()
                };
                let swatches = |ui: &mut Ui<'_>| {
                    ui.canvas(94., 20.)
                        .aria_label(tr("配色预览", "Palette preview"))
                        .paint(|p| {
                            let border = p.theme().border_strong;
                            for (i, c) in [
                                palette.background,
                                palette.foreground,
                                palette.keyword,
                                palette.accent,
                            ]
                            .into_iter()
                            .enumerate()
                            {
                                let x = i as f32 * 24.;
                                p.rounded(Rect::new(x, 1., 20., 18.), 4., border);
                                p.rounded(Rect::new(x + 1., 2., 18., 16.), 3., Color::hex(c));
                            }
                        });
                };
                let picked = if narrow {
                    ui.column().w_fill().gap(6).children(|ui| {
                        description(ui);
                        let picked = picker(ui, &mut id);
                        swatches(ui);
                        picked
                    })
                } else if compact {
                    ui.column().w_fill().gap(8).children(|ui| {
                        let picked = ui.row().w_fill().items_center().gap(9).children(|ui| {
                            description(ui);
                            picker(ui, &mut id)
                        });
                        // The swatches own a separate line in narrow windows.
                        ui.row().w_fill().justify_end().children(swatches);
                        picked
                    })
                } else {
                    ui.row().w_fill().items_center().gap(12).children(|ui| {
                        description(ui);
                        swatches(ui);
                        picker(ui, &mut id)
                    })
                };
                if picked {
                    *next.id_mut(dark) = id;
                    changed = true;
                }
                if !available && !picked {
                    ui.text(tr(
                        "所选主题不可用，暂用内置配色。",
                        "Selected theme is unavailable; using the built-in fallback.",
                    ))
                    .muted()
                    .text_sm()
                    .line_clamp(2);
                }
            });
        }
        ui.separator();
        let state = self.theme_label(
            &self.current_family(self.dark_now).id,
            &self.current_family(self.dark_now).name,
        );
        let mode = if self.dark_now {
            tr("深色", "Dark")
        } else {
            tr("浅色", "Light")
        };
        let footer = |ui: &mut Ui<'_>, next: &mut ThemeChoices, changed: &mut bool| {
            ui.text(format!("{} {state} · {mode}", tr("当前：", "Active:")))
                .w_fill()
                .muted()
                .text_sm()
                .line_clamp(2);
            if ui
                .button(tr("恢复默认配色", "Reset appearance"))
                .ghost()
                .small()
                .clicked()
            {
                *next = ThemeChoices::default();
                *changed = true;
            }
        };
        if narrow {
            ui.column()
                .w_fill()
                .gap(3)
                .children(|ui| footer(ui, &mut next, &mut changed));
        } else {
            ui.row()
                .w_fill()
                .items_center()
                .gap(6)
                .children(|ui| footer(ui, &mut next, &mut changed));
        }
        if changed {
            self.set_theme_choices(next);
            self.update_appearance(ui);
        }
    }
}
