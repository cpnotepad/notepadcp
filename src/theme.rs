//! One family preference per appearance, driven by CPUI's native OS theme signal.
use crate::app::Editor;
use cpui::{Appearance, Color, Rect, Theme, Ui};
use notepadcp_plugins::{Palette, PluginManager, Theme as Family};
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
    pub fn migrate(legacy: &str, plugins: &PluginManager) -> Self {
        let mut next = Self::default();
        if !legacy.is_empty() {
            let dark = legacy == "modern"
                || (legacy != "classic"
                    && plugins
                        .theme(legacy)
                        .is_some_and(|t| t.palette(false).is_none()));
            next.mode = Mode::manual(dark);
            *next.id_mut(dark) = legacy.into();
        }
        next
    }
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
        self.prefs
            .theme_choices
            .as_ref()
            .expect("theme migrated at startup")
    }
    pub fn current_family(&self, dark: bool) -> &Family {
        self.plugins
            .theme(self.theme_choices().id(dark))
            .filter(|t| t.palette(dark).is_some())
            .unwrap_or_else(|| {
                self.plugins
                    .theme(if dark { "modern" } else { "classic" })
                    .expect("built-in themes cannot be disabled")
            })
    }
    pub fn current_palette(&self) -> &Palette {
        self.current_family(self.dark_now)
            .palette(self.dark_now)
            .unwrap()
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
        self.prefs.theme = next.id(self.dark_now).into();
        self.prefs.theme_choices = Some(next);
        self.changed_settings = true;
    }
    pub fn select_mode(&mut self, mode: Mode) {
        let mut next = self.theme_choices().clone();
        next.mode = mode;
        self.set_theme_choices(next);
    }
    pub fn select_family(&mut self, id: &str, dark: bool) {
        if !self
            .plugins
            .theme(id)
            .is_some_and(|t| t.palette(dark).is_some())
        {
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
    pub fn theme_preferences(&mut self, ui: &mut Ui<'_>) {
        let english = self.prefs.english;
        let tr = |zh, en| if english { en } else { zh };
        let choices = self.theme_choices();
        let mut next = choices.clone();
        let changed = ui.row().gap(8).items_center().children(|ui| {
            ui.text(tr("外观模式", "Appearance")).w(98);
            ui.select(
                &mut next.mode,
                &[
                    (Mode::System, tr("跟随系统", "Follow system")),
                    (Mode::Light, tr("固定浅色", "Always light")),
                    (Mode::Dark, tr("固定深色", "Always dark")),
                ],
            )
            .w(175)
            .changed()
        });
        let mut changed = changed;
        for (dark, caption) in [
            (false, tr("浅色主题", "Light theme")),
            (true, tr("深色主题", "Dark theme")),
        ] {
            if (next.mode == Mode::Dark && !dark) || (next.mode == Mode::Light && dark) {
                continue;
            }
            let themes = self
                .plugins
                .themes()
                .filter(|t| t.palette(dark).is_some())
                .map(|t| (t.id.clone(), self.theme_label(&t.id, &t.name)))
                .collect::<Vec<_>>();
            let fallback = self.current_family(dark);
            let mut id = if themes.iter().any(|(id, _)| id == next.id(dark)) {
                next.id(dark).to_owned()
            } else {
                fallback.id.clone()
            };
            let palette = self.plugins.theme(&id).unwrap().palette(dark).unwrap();
            if ui.row().items_center().gap(8).children(|ui| {
                ui.text(caption).w(98);
                let picked = ui.select(&mut id, &themes).w(175).changed();
                ui.canvas(68., 19.).paint(|p| {
                    for (i, c) in [
                        palette.background,
                        palette.foreground,
                        palette.keyword,
                        palette.accent,
                    ]
                    .into_iter()
                    .enumerate()
                    {
                        p.rounded(Rect::new(i as f32 * 17., 3., 13., 13.), 2., Color::hex(c));
                    }
                });
                picked
            }) {
                *next.id_mut(dark) = id;
                changed = true;
            }
            if !themes.iter().any(|(id, _)| id == next.id(dark)) {
                ui.text(tr(
                    "所选主题不可用，暂用内置配色。",
                    "Selected theme is unavailable; using the built-in fallback.",
                ))
                .text_sm()
                .muted();
            }
        }
        let active = self.current_family(self.dark_now);
        let state = self.theme_label(&active.id, &active.name);
        let mode = if self.dark_now {
            tr("深色", "Dark")
        } else {
            tr("浅色", "Light")
        };
        ui.row().items_center().gap(8).children(|ui| {
            ui.text(format!("{} {state} · {mode}", tr("当前：", "Active:")))
                .text_sm()
                .muted();
            if ui
                .button(tr("恢复默认配色", "Reset appearance"))
                .ghost()
                .small()
                .clicked()
            {
                next = ThemeChoices::default();
                changed = true;
            }
        });
        if changed {
            self.set_theme_choices(next);
            self.update_appearance(ui);
        }
    }
}
