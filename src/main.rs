// SPDX-License-Identifier: MIT
#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]
#![forbid(unsafe_code)]

mod actions;
mod app;
mod appearance_io;
mod auto_pairs;
mod chrome;
mod chrome_preferences;
mod column;
mod completion;
mod dialogs;
mod document_switcher;
mod dual_view;
mod editing;
mod extensions;
mod file_watch;
mod files;
mod keymap;
mod markdown;
mod menu;
mod multi;
mod open_documents;
mod pane_membership;
mod persistence;
mod pin_and_close;
mod preferences;
mod replace_open;
mod search;
mod search_dialect;
mod session;
mod session_panes;
mod tab_bar;
mod theme;
mod untitled;
mod updates;
mod user_languages;
mod view;
mod vscode_palette;
mod workspace;

use app::Editor;
use cpui::{Bitmap, Options};
use std::sync::LazyLock;

const MIN_WINDOW: (f32, f32) = (640., 390.);
static APP_ICON: LazyLock<Bitmap> =
    LazyLock::new(|| Bitmap::from_png(include_bytes!("../assets/app.png")).expect("bundled icon"));

fn main() -> Result<(), cpui::Error> {
    let mut args = std::env::args_os().skip(1).peekable();
    let mut options = Options::new("NotepadCP")
        .app_id("org.notepadcp.editor")
        .size(1140, 760)
        .min_size(MIN_WINDOW.0, MIN_WINDOW.1)
        .centered()
        .fonts(appearance_io::editor_fonts())
        .icon(APP_ICON.clone());
    let mut clean = false;
    let mut line = None;
    let mut paths = vec![];
    let mut flags = true;
    for arg in args.by_ref() {
        match arg.to_str().unwrap_or_default() {
            "--" if flags => flags = false,
            "--no-session" | "-nosession" if flags => clean = true,
            #[cfg(all(windows, feature = "winpe-fonts"))]
            "--font-licenses" if flags => {
                print!(
                    "{}\n\n{}\n",
                    include_str!("../assets/pe-fonts/OFL-Noto-Sans-SC.txt"),
                    include_str!("../assets/pe-fonts/OFL-Noto-Sans-Mono.txt")
                );
                return Ok(());
            }
            "--version" | "-V" if flags => {
                println!("NotepadCP {}", env!("CARGO_PKG_VERSION"));
                return Ok(());
            }
            s if flags && s.starts_with("-n") && s[2..].parse::<usize>().is_ok() => {
                line = s[2..].parse::<usize>().ok()
            }
            _ => paths.push(std::path::PathBuf::from(arg)),
        }
    }
    let mut editor = Editor::open(persistence::config_dir(), clean, paths);
    if let Some(n) = line {
        editor.doc_mut().jump(n.saturating_sub(1), 0, false);
        editor.tab_mut().view.reveal = true;
    }
    let (light, dark) = editor.native_themes();
    options = options
        .always_on_top(editor.always_top)
        .themes(light, dark)
        .appearance(editor.native_appearance());
    cpui::run(options, editor)
}

#[cfg(test)]
mod tests;
