//! Markdown detection and independent light/dark editor presets.
use crate::{
    app::{Editor, Tab},
    chrome::Skin,
};
use cpui::Color;
use notepadcp_plugins::{Palette, PluginManager};

pub(crate) const LANGUAGE: &str = "markdown";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Preset {
    Light,
    Dark,
}

impl Preset {
    pub(crate) const ALL: [Self; 2] = [Self::Light, Self::Dark];

    pub(crate) const fn from_system(dark: bool) -> Self {
        if dark { Self::Dark } else { Self::Light }
    }

    // Editor-only colors, independent of the active application family. The
    // view additionally checks contrast on selected and current-line surfaces.
    pub(crate) fn inks(self) -> [Color; 9] {
        let colors = match self {
            // Heading, link label, URL, strong, emphasis, strong-emphasis,
            // strike, block markers and fence.
            Self::Light => [
                0xa84506, 0x6b27af, 0x0456a0, 0x18438c, 0x793d71, 0x58368b, 0x6f5464, 0x905014,
                0x8b3e22,
            ],
            Self::Dark => [
                0xffb45c, 0xd4a6ff, 0x80c5ff, 0xa9beff, 0xf5aadc, 0xdec1ff, 0xd3a8b9, 0xffbf78,
                0xffaa88,
            ],
        };
        colors.map(Color::hex)
    }

    // A colon is reserved for presentation choices; plugin language IDs cannot
    // contain it. The existing session/draft language field can round-trip it.
    pub(crate) const fn choice(self) -> &'static str {
        match self {
            Self::Light => "markdown:light",
            Self::Dark => "markdown:dark",
        }
    }

    pub(crate) fn from_choice(choice: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|p| p.choice() == choice)
    }

    pub(crate) fn label(self, english: bool) -> &'static str {
        match (self, english) {
            (Self::Light, true) => "Markdown · Light",
            (Self::Dark, true) => "Markdown · Dark",
            (Self::Light, false) => "Markdown · 浅色",
            (Self::Dark, false) => "Markdown · 深色",
        }
    }

    pub(crate) fn menu_label(self, english: bool) -> String {
        format!(
            "{}{}",
            self.label(english),
            if english {
                " (Built-in)"
            } else {
                "（内置）"
            }
        )
    }
}

pub(crate) fn available(plugins: &PluginManager) -> bool {
    plugins.languages().any(|l| l.id == LANGUAGE)
}

impl Tab {
    pub(crate) fn markdown_preset(&self, plugins: &PluginManager) -> Option<Preset> {
        Preset::from_choice(self.language.as_deref()?).filter(|_| available(plugins))
    }
}

impl Editor {
    pub(crate) fn markdown_system_label(&self) -> &'static str {
        self.tr("Markdown · 系统浅深色", "Markdown · System Light/Dark")
    }

    pub(crate) fn resolved_markdown_preset(&self, tab: &Tab) -> Option<Preset> {
        (tab.lang(&self.plugins) == LANGUAGE).then(|| {
            tab.markdown_preset(&self.plugins)
                .unwrap_or_else(|| Preset::from_system(self.system_dark_now))
        })
    }

    pub(crate) fn tab_language_label(&self, tab: &Tab) -> String {
        self.resolved_markdown_preset(tab).map_or_else(
            || self.syntax_name(tab.lang(&self.plugins)),
            |p| p.label(self.prefs.english).into(),
        )
    }

    pub(crate) fn markdown_document_palette(&self, tab: &Tab) -> Option<(Skin, &Palette)> {
        let dark = self.resolved_markdown_preset(tab)? == Preset::Dark;
        let family = self
            .plugins
            .theme("modern")
            .expect("built-in Modern palette");
        Some((self.skin_with_family(dark, family), family.palette(dark)))
    }
}
