//! Built-in Markdown color choices. Both use the original Markdown lexer.
use crate::{
    app::{Editor, Tab},
    chrome::Skin,
};
use notepadcp_plugins::{Palette, PluginManager};

pub(crate) const LANGUAGE: &str = "markdown";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Preset {
    Light,
    Dark,
}

impl Preset {
    pub(crate) const ALL: [Self; 2] = [Self::Light, Self::Dark];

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
    pub(crate) fn markdown_follow_theme_label(&self) -> &'static str {
        self.tr("Markdown · 跟随主题", "Markdown · Follow Theme")
    }

    pub(crate) fn tab_language_label(&self, tab: &Tab) -> String {
        tab.markdown_preset(&self.plugins).map_or_else(
            || self.syntax_name(tab.lang(&self.plugins)),
            |p| p.label(self.prefs.english).into(),
        )
    }

    pub(crate) fn markdown_document_palette(&self, tab: &Tab) -> Option<(Skin, &Palette)> {
        let dark = tab.markdown_preset(&self.plugins)? == Preset::Dark;
        let family = self
            .plugins
            .theme("modern")
            .expect("built-in Modern palette");
        Some((self.skin_with_family(dark, family), family.palette(dark)))
    }
}
