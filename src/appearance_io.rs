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
    #[cfg(target_os = "linux")]
    {
        // Honor the configured sans-serif first. Some fontconfig setups pick a
        // webfont CPUI cannot rasterize; try installed proportional faces
        // before its generic fallback reaches the editor's monospace family.
        fonts.ui.extend(
            ["sans-serif", "Noto Sans", "Liberation Sans", "DejaVu Sans"]
                .map(|family| FontSpec::Name(family.into())),
        );
    }
    #[cfg(windows)]
    fonts.mono.push(FontSpec::Name("Consolas".into()));
    #[cfg(all(windows, feature = "winpe-fonts"))]
    add_winpe_fonts(&mut fonts);
    for &family in EDITOR_FAMILIES {
        fonts.add(FontStack::monospaced(vec![FontSpec::Name(family.into())]));
    }
    fonts
}

// CPUI's Windows candidate list is based on %SystemRoot%\Fonts. WinPE images
// can have none of those files. Opt in for the self-contained PE test binary,
// preserving the ordinary installer and the font priority of a full Windows.
#[cfg(all(windows, feature = "winpe-fonts"))]
fn add_winpe_fonts(fonts: &mut FontSet) {
    use std::path::PathBuf;

    const UI: &[u8] = include_bytes!("../assets/pe-fonts/NotepadCP-PE-Sans.ttf");
    const MONO: &[u8] = include_bytes!("../assets/pe-fonts/NotepadCP-PE-Mono.ttf");
    let dir = std::env::var_os("SystemRoot")
        .or_else(|| std::env::var_os("windir"))
        .map_or_else(|| PathBuf::from(r"C:\Windows"), PathBuf::from)
        .join("Fonts");
    let file = |name: &str| FontSpec::Path(dir.join(name));
    let segoe = file("segoeui.ttf");
    let cjk = ["msyh.ttc", "simsun.ttc", "msjh.ttc", "mingliu.ttc"];
    // If Windows has usable UI and Chinese fonts, leave its normal chain alone.
    // Otherwise, keep usable system choices before the embedded fallback.
    if segoe.check().is_err() || !cjk.iter().any(|name| file(name).check().is_ok()) {
        fonts.ui.push(segoe);
        fonts.ui.push(FontSpec::Name("Segoe UI".into()));
        fonts.ui.push(FontSpec::Name("Arial".into()));
        fonts.ui.extend(cjk.iter().map(|name| file(name)));
        fonts.ui.push(FontSpec::Bytes(UI));
    }

    let mono = [file("CascadiaMono.ttf"), file("consola.ttf")];
    if !fonts
        .mono
        .iter()
        .chain(mono.iter())
        .any(|spec| spec.check().is_ok())
    {
        fonts.mono.extend(mono);
        fonts.mono.push(FontSpec::Bytes(MONO));
    }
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
    #[cfg(target_os = "linux")]
    #[test]
    fn usable_linux_sans_fallback_keeps_preferences_proportional_and_editor_mono() {
        let set = editor_fonts();
        if !set.ui.iter().skip(1).any(|font| font.check().is_ok()) {
            // A minimal system may install a monospace face only.
            return;
        }
        let fonts = cpui::FontSystem::new(&set).unwrap();
        let ui = Font::ui(15.);
        let editor = editor_font("", 15.);
        assert!(fonts.measure(ui, "WWW") > fonts.measure(ui, "iii") * 1.5);
        assert_eq!(fonts.measure(editor, "WWW"), fonts.measure(editor, "iii"));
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
