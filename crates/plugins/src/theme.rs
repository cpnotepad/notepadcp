//! Theme families preserve the original flat v1 palette format. New themes may
//! define a matched light and dark palette without duplicating identity or permissions.
use serde::Deserialize;
use std::ops::Deref;

macro_rules! theme_colors {
    ($($key:ident),+ $(,)?) => {
        #[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
        #[serde(deny_unknown_fields)]
        pub struct Palette {$(pub $key: u32,)+}

        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Legacy {
            id: String,
            name: String,
            $($key: u32,)+
        }
        impl Legacy {
            fn into_parts(self) -> (String, String, Palette) {
                (self.id, self.name, Palette {$($key: self.$key,)+})
            }
        }
        impl Palette {
            fn valid(&self) -> bool {
                true $(&& self.$key <= 0xff_ff_ff)+
            }
        }
    };
}
theme_colors! {
    background, foreground, selection, gutter_background, gutter_foreground,
    caret, keyword, comment, string, number, markup, accent
}

impl Palette {
    /// The same threshold as CPUI's appearance-sensitive theme controls.
    pub fn is_dark(&self) -> bool {
        let c = self.background;
        ((c >> 16) & 255) * 2126 + ((c >> 8) & 255) * 7152 + (c & 255) * 722 < 1_275_000
    }
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Paired {
    id: String,
    name: String,
    light: Palette,
    dark: Palette,
}
#[derive(Deserialize)]
#[serde(untagged)]
enum Input {
    Pair(Paired),
    Single(Legacy),
}

#[derive(Clone, Debug, Deserialize)]
#[serde(from = "Input")]
pub struct Theme {
    pub id: String,
    pub name: String,
    light: Option<Palette>,
    dark: Option<Palette>,
}
impl From<Input> for Theme {
    fn from(value: Input) -> Self {
        match value {
            Input::Pair(p) => Self {
                id: p.id,
                name: p.name,
                light: Some(p.light),
                dark: Some(p.dark),
            },
            Input::Single(s) => {
                let (id, name, palette) = s.into_parts();
                let dark = palette.is_dark();
                Self {
                    id,
                    name,
                    light: (!dark).then_some(palette),
                    dark: dark.then_some(palette),
                }
            }
        }
    }
}
impl Theme {
    pub(super) fn colors_valid(&self) -> bool {
        self.light.is_none_or(|p| p.valid() && !p.is_dark())
            && self.dark.is_none_or(|p| p.valid() && p.is_dark())
    }
    pub fn palette(&self, dark: bool) -> Option<&Palette> {
        if dark {
            self.dark.as_ref()
        } else {
            self.light.as_ref()
        }
    }
}
/// Single-palette v1 clients keep field access such as `theme.foreground`.
/// Applications that render a specific appearance should use `palette`.
impl Deref for Theme {
    type Target = Palette;
    fn deref(&self) -> &Self::Target {
        // Preserve the historical defaults of protected built-in themes.
        if self.id == "modern" {
            self.dark.as_ref().or(self.light.as_ref()).unwrap()
        } else {
            self.light.as_ref().or(self.dark.as_ref()).unwrap()
        }
    }
}
