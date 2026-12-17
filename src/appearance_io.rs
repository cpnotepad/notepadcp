//! Friendly captions and predictable editor typography. Windows I/O retains its
//! extended paths; only strings displayed to a person remove that namespace.
use cpui::{Font, FontKind, FontSet, FontSpec, FontStack};
use std::path::Path;

pub const DEFAULT_EDITOR_PX: f32 = 13.0;
pub const EDITOR_FAMILIES: &[&str] = &[
    "Consolas",
    "Cascadia Mono",
    "Courier New",
    "Menlo",
    "Monaco",
    "DejaVu Sans Mono",
    "Liberation Mono",
    "JetBrains Mono",
];

pub fn display_path(path: &Path) -> String {
    let text = path.to_string_lossy();
    #[cfg(windows)]
    return windows_friendly(&text);
    #[cfg(not(windows))]
    text.into_owned()
}

#[cfg(any(windows, test))]
fn windows_friendly(text: &str) -> String {
    if let Some(s) = text.strip_prefix(r"\\?\UNC\") {
        return format!(r"\\{s}");
    }
    if let Some(s) = text.strip_prefix(r"\\?\")
        && s.as_bytes()
            .get(..3)
            .is_some_and(|x| x[0].is_ascii_alphabetic() && x[1] == b':' && x[2] == b'\\')
    {
        return s.to_owned();
    }
    text.into()
}

pub fn editor_fonts() -> FontSet {
    let mut fonts = FontSet::default();
    #[cfg(windows)]
    fonts.mono.push(FontSpec::Name("Consolas".into()));
    for &family in EDITOR_FAMILIES {
        fonts.add(FontStack::monospaced(vec![FontSpec::Name(family.into())]));
    }
    fonts
}
pub fn editor_font(family: &str, size: f32) -> Font {
    let kind = EDITOR_FAMILIES
        .iter()
        .position(|&value| value == family)
        .map_or(FontKind::Mono, |i| FontKind::Custom(i as u8));
    Font::new(kind, size)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn normalize_normal_and_unc_titles_only() {
        assert_eq!(
            windows_friendly(r"\\?\C:\test file\示例.rs"),
            r"C:\test file\示例.rs"
        );
        assert_eq!(
            windows_friendly(r"\\?\UNC\server\share\memo.txt"),
            r"\\server\share\memo.txt"
        );
        assert_eq!(windows_friendly(r"\\?\Volume{1}\x"), r"\\?\Volume{1}\x");
        assert_eq!(windows_friendly(r"C:\fixture.txt"), r"C:\fixture.txt");
    }
    #[test]
    fn installed_font_choices_match_editor_stack() {
        let f = editor_fonts();
        assert!(EDITOR_FAMILIES.len() <= FontSet::MAX_STACKS);
        assert_eq!(f.stacks.len(), EDITOR_FAMILIES.len());
        assert!(f.stacks.iter().all(|spec| spec.monospaced));
        assert_eq!(editor_font("Consolas", 13.).kind, FontKind::Custom(0));
        assert_eq!(editor_font("", 13.).kind, FontKind::Mono);
    }
}
