// SPDX-License-Identifier: MIT
//! Every family contains one light and one dark palette under the same identity.
use serde::Deserialize;

macro_rules! theme_colors {
    ($($key:ident),+ $(,)?) => {
        #[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
        #[serde(deny_unknown_fields)]
        pub struct Palette {$(pub $key: u32,)+}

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

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Theme {
    pub id: String,
    pub name: String,
    light: Palette,
    dark: Palette,
}
impl Theme {
    pub(super) fn colors_valid(&self) -> bool {
        self.light.valid() && !self.light.is_dark() && self.dark.valid() && self.dark.is_dark()
    }
    pub fn palette(&self, dark: bool) -> &Palette {
        if dark {
            &self.dark
        } else {
            &self.light
        }
    }
}
