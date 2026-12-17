//! Color roles adapted from VS Code 1.151.0 Light 2026 and Dark 2026.
//! Source commit b0a88f1ae0e77a6c2f8c67a67ff4f514ab307a97.
//! Copyright (c) 2015 - present Microsoft Corporation (MIT).
//! See licenses/THIRD-PARTY-NOTICES.txt and docs/vscode-palettes.md.

use cpui::Color;

#[derive(Clone, Copy)]
pub(crate) struct ModernPalette {
    pub(crate) title: Color,
    pub(crate) body: Color,
    pub(crate) tab_base: Color,
    pub(crate) tab_bar_edge: Color,
    pub(crate) tab_on: Color,
    pub(crate) tab_off: Color,
    pub(crate) tab_hover: Color,
    pub(crate) tab_text_on: Color,
    pub(crate) tab_text_off: Color,
    pub(crate) tab_text_hover: Color,
    pub(crate) tab_edge: Color,
    pub(crate) tab_break: Color,
    pub(crate) status: Color,
    pub(crate) status_text: Color,
    pub(crate) status_edge: Color,
    pub(crate) sidebar: Color,
    pub(crate) sidebar_text: Color,
    pub(crate) list_active: Color,
    pub(crate) list_active_text: Color,
    pub(crate) list_hover: Color,
    pub(crate) panel: Color,
    pub(crate) widget: Color,
    pub(crate) widget_border: Color,
    pub(crate) muted: Color,
    pub(crate) strong_edge: Color,
    pub(crate) button: Color,
    pub(crate) button_hover: Color,
    pub(crate) button_text: Color,
    pub(crate) button_alt: Color,
    pub(crate) button_alt_text: Color,
    pub(crate) focus: Color,
    pub(crate) failure: Color,
    pub(crate) warning: Color,
    pub(crate) success: Color,
    pub(crate) selection: Color,
    pub(crate) inactive_selection: Color,
    pub(crate) line_highlight: Color,
    pub(crate) marked: Color,
    pub(crate) marked_border: Color,
    pub(crate) word: Color,
    pub(crate) brace: Color,
    pub(crate) brace_edge: Color,
    pub(crate) line_number_active: Color,
    pub(crate) ruler: Color,
    pub(crate) indent: Color,
    pub(crate) space: Color,
    pub(crate) scroll_thumb: Color,
    pub(crate) changed: Color,
    pub(crate) removed: Color,
    pub(crate) suggest: Color,
    pub(crate) suggest_border: Color,
    pub(crate) suggest_text: Color,
    pub(crate) suggest_active: Color,
    pub(crate) suggest_active_text: Color,
    pub(crate) tooltip: Color,
    pub(crate) tooltip_text: Color,
}

impl ModernPalette {
    pub(crate) fn from_system(dark: bool) -> Self {
        let hex = Color::hex;
        if dark {
            Self {
                title: hex(0x191a1b),                                // titleBar.activeBackground
                body: hex(0xbfbfbf),                                 // foreground
                tab_base: hex(0x191a1b), // editorGroupHeader.tabsBackground
                tab_bar_edge: hex(0x242526), // editorGroupHeader.tabsBorder
                tab_on: hex(0x121314),   // tab.activeBackground
                tab_off: hex(0x191a1b),  // tab.inactiveBackground
                tab_hover: hex(0x121314), // tab.hoverBackground
                tab_text_on: hex(0xbfbfbf), // tab.activeForeground
                tab_text_off: hex(0x8c8c8c), // tab.inactiveForeground
                tab_text_hover: hex(0xbfbfbf), // tab.hoverForeground
                tab_edge: hex(0x2a2b2c), // tab.border
                tab_break: hex(0x3994bc), // tab.activeBorderTop
                status: hex(0x191a1b),   // statusBar.background
                status_text: hex(0x8c8c8c), // statusBar.foreground
                status_edge: hex(0x2a2b2c), // statusBar.border
                sidebar: hex(0x191a1b),  // sideBar.background
                sidebar_text: hex(0xbfbfbf), // sideBar.foreground
                list_active: hex(0xffffff).alpha(34. / 255.), // list.activeSelectionBackground
                list_active_text: hex(0xededed), // list.activeSelectionForeground
                list_hover: hex(0xffffff).alpha(20. / 255.), // list.hoverBackground
                panel: hex(0x191a1b),    // panel.background
                widget: hex(0x202122),   // editorWidget.background
                widget_border: hex(0x2a2b2c), // editorWidget.border
                muted: hex(0x8c8c8c),    // descriptionForeground
                strong_edge: hex(0x333536), // dropdown.border
                button: hex(0x297aa0),   // button.background
                button_hover: hex(0x2b7da3), // button.hoverBackground
                button_text: hex(0xffffff), // button.foreground
                button_alt: hex(0x000000).alpha(0. / 255.), // button.secondaryBackground
                button_alt_text: hex(0xcccccc), // button.secondaryForeground
                focus: hex(0x3994bc).alpha(179. / 255.), // focusBorder
                failure: hex(0xf48771),  // errorForeground
                warning: hex(0xe5ba7d),  // list.warningForeground
                success: hex(0x73c991),  // gitDecoration.addedResourceForeground
                selection: hex(0x276782).alpha(221. / 255.), // editor.selectionBackground
                inactive_selection: hex(0x276782).alpha(96. / 255.), // editor.inactiveSelectionBackground
                line_highlight: hex(0x242526), // editor.lineHighlightBackground
                marked: hex(0x276782).alpha(128. / 255.), // editor.findMatchHighlightBackground
                marked_border: hex(0x3994bc),  // editor.findMatchBorder
                word: hex(0x276782).alpha(80. / 255.), // editor.wordHighlightBackground
                brace: hex(0x3994bc).alpha(85. / 255.), // editorBracketMatch.background
                brace_edge: hex(0x2a2b2c),     // editorBracketMatch.border
                line_number_active: hex(0xbbbebf), // editorLineNumber.activeForeground
                ruler: hex(0x848484),          // editorRuler.foreground
                indent: hex(0x838485).alpha(77. / 255.), // editorIndentGuide.background1
                space: hex(0x8c8c8c).alpha(77. / 255.), // editorWhitespace.foreground
                scroll_thumb: hex(0xa8a9aa).alpha(133. / 255.), // scrollbarSlider.background
                changed: hex(0xe5ba7d),        // gitDecoration.modifiedResourceForeground
                removed: hex(0xf28772),        // editorGutter.deletedBackground
                suggest: hex(0x202122),        // editorSuggestWidget.background
                suggest_border: hex(0x2a2b2c), // editorSuggestWidget.border
                suggest_text: hex(0xbfbfbf),   // editorSuggestWidget.foreground
                suggest_active: hex(0xffffff).alpha(38. / 255.), // editorSuggestWidget.selectedBackground
                suggest_active_text: hex(0xbfbfbf),              // editorSuggestWidget.foreground
                tooltip: hex(0x202122),                          // editorHoverWidget.background
                tooltip_text: hex(0xbbbebf),                     // editor.foreground
            }
        } else {
            Self {
                title: hex(0xfafafd),                                // titleBar.activeBackground
                body: hex(0x202020),                                 // foreground
                tab_base: hex(0xfafafd), // editorGroupHeader.tabsBackground
                tab_bar_edge: hex(0xf0f1f2), // editorGroupHeader.tabsBorder
                tab_on: hex(0xffffff),   // tab.activeBackground
                tab_off: hex(0xfafafd),  // tab.inactiveBackground
                tab_hover: hex(0xffffff), // tab.hoverBackground
                tab_text_on: hex(0x202020), // tab.activeForeground
                tab_text_off: hex(0x606060), // tab.inactiveForeground
                tab_text_hover: hex(0x202020), // tab.hoverForeground
                tab_edge: hex(0xf0f1f2), // tab.border
                tab_break: hex(0x000000), // tab.activeBorderTop
                status: hex(0xfafafd),   // statusBar.background
                status_text: hex(0x606060), // statusBar.foreground
                status_edge: hex(0xf0f1f2), // statusBar.border
                sidebar: hex(0xfafafd),  // sideBar.background
                sidebar_text: hex(0x202020), // sideBar.foreground
                list_active: hex(0x000000).alpha(37. / 255.), // list.activeSelectionBackground
                list_active_text: hex(0x202020), // list.activeSelectionForeground
                list_hover: hex(0x000000).alpha(20. / 255.), // list.hoverBackground
                panel: hex(0xfafafd),    // panel.background
                widget: hex(0xfafafd),   // editorWidget.background
                widget_border: hex(0xe4e5e6), // editorWidget.border
                muted: hex(0x606060),    // descriptionForeground
                strong_edge: hex(0xd8d8d8), // dropdown.border
                button: hex(0x0069cc),   // button.background
                button_hover: hex(0x0063c1), // button.hoverBackground
                button_text: hex(0xffffff), // button.foreground
                button_alt: hex(0xeaeaea), // button.secondaryBackground
                button_alt_text: hex(0x202020), // button.secondaryForeground
                focus: hex(0x0069cc),    // focusBorder
                failure: hex(0xad0707),  // errorForeground
                warning: hex(0x667309),  // list.warningForeground
                success: hex(0x587c0c),  // gitDecoration.addedResourceForeground
                selection: hex(0x0069cc).alpha(64. / 255.), // editor.selectionBackground
                inactive_selection: hex(0x0069cc).alpha(26. / 255.), // editor.inactiveSelectionBackground
                line_highlight: hex(0xeaeaea).alpha(64. / 255.), // editor.lineHighlightBackground
                marked: hex(0x0069cc).alpha(26. / 255.), // editor.findMatchHighlightBackground
                marked_border: hex(0x0069cc),            // focusBorder
                word: hex(0x0069cc).alpha(38. / 255.),   // editor.wordHighlightBackground
                brace: hex(0x0069cc).alpha(64. / 255.),  // editorBracketMatch.background
                brace_edge: hex(0xf0f1f2),               // editorBracketMatch.border
                line_number_active: hex(0x202020),       // editorLineNumber.activeForeground
                ruler: hex(0xeeeeee),                    // editorIndentGuide.activeBackground1
                indent: hex(0xf7f7f7).alpha(64. / 255.), // editorIndentGuide.background1
                space: hex(0x606060).alpha(64. / 255.),  // editorWhitespace.foreground
                scroll_thumb: hex(0x646464).alpha(192. / 255.), // scrollbarSlider.background
                changed: hex(0x667309),                  // gitDecoration.modifiedResourceForeground
                removed: hex(0xad0707),                  // editorGutter.deletedBackground
                suggest: hex(0xfafafd),                  // editorSuggestWidget.background
                suggest_border: hex(0xe4e5e6),           // editorSuggestWidget.border
                suggest_text: hex(0x202020),             // editorSuggestWidget.foreground
                suggest_active: hex(0x000000).alpha(37. / 255.), // editorSuggestWidget.selectedBackground
                suggest_active_text: hex(0x202020), // editorSuggestWidget.selectedForeground
                tooltip: hex(0xfafafd),             // editorHoverWidget.background
                tooltip_text: hex(0x202020),        // editor.foreground
            }
        }
    }
}
