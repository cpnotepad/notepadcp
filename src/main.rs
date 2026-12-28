// SPDX-License-Identifier: MIT
#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]
#![forbid(unsafe_code)]

mod actions;
mod app;
mod appearance_io;
mod auto_pairs;
mod background;
mod chrome;
mod chrome_preferences;
mod column;
mod completion;
mod converter_tools_ui;
mod dialogs;
mod document_switcher;
mod dual_view;
mod editing;
mod export_tools_ui;
mod extensions;
mod file_watch;
mod files;
mod json_tools_ui;
mod keymap;
mod markdown;
mod marketplace;
mod menu;
mod multi;
mod open_documents;
mod pane_membership;
mod persistence;
mod pin_and_close;
mod plugin_clipboard;
mod plugin_context_input;
mod plugin_document_edit;
mod plugin_document_replace;
mod plugin_document_search;
mod plugin_events;
mod plugin_panels;
mod plugin_settings_ui;
mod plugin_text_export;
mod plugin_text_import;
mod plugin_toolbar;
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

#[derive(Debug, Default)]
struct Launch {
    no_session: bool,
    new_instance: bool,
    line: Option<usize>,
    paths: Vec<std::path::PathBuf>,
    print: Option<LaunchInfo>,
}

#[derive(Debug, PartialEq, Eq)]
enum LaunchInfo {
    Version,
    #[cfg(all(windows, feature = "winpe-fonts"))]
    FontLicenses,
}

fn parse_launch(args: impl IntoIterator<Item = std::ffi::OsString>) -> Launch {
    let mut launch = Launch::default();
    let mut flags = true;
    for arg in args {
        match arg.to_str().unwrap_or_default() {
            "--" if flags => flags = false,
            "--new-instance" | "-multiInst" if flags => launch.new_instance = true,
            "--no-session" | "-nosession" if flags => launch.no_session = true,
            #[cfg(all(windows, feature = "winpe-fonts"))]
            "--font-licenses" if flags => {
                launch.print = Some(LaunchInfo::FontLicenses);
                break;
            }
            "--version" | "-V" if flags => {
                launch.print = Some(LaunchInfo::Version);
                break;
            }
            s if flags && s.starts_with("-n") && s[2..].parse::<usize>().is_ok() => {
                launch.line = s[2..].parse::<usize>().ok();
            }
            _ => launch.paths.push(arg.into()),
        }
    }
    launch
}

fn main() -> Result<(), cpui::Error> {
    let launch = parse_launch(std::env::args_os().skip(1));
    match launch.print {
        Some(LaunchInfo::Version) => {
            println!("NotepadCP {}", env!("CARGO_PKG_VERSION"));
            return Ok(());
        }
        #[cfg(all(windows, feature = "winpe-fonts"))]
        Some(LaunchInfo::FontLicenses) => {
            print!(
                "{}\n\n{}\n",
                include_str!("../assets/pe-fonts/OFL-Noto-Sans-SC.txt"),
                include_str!("../assets/pe-fonts/OFL-Noto-Sans-Mono.txt")
            );
            return Ok(());
        }
        None => {}
    }
    let profile = persistence::config_dir();
    #[cfg(windows)]
    let _shell = if !launch.no_session && !launch.new_instance && profile.is_absolute() {
        use notepadcp_platform::shell_instance::{Claim, claim};
        match claim(&profile, &launch.paths, launch.line) {
            Ok(Claim::Forwarded) => return Ok(()),
            Ok(Claim::Primary(guard)) => Some(guard),
            Err(e) => {
                notepadcp_platform::shell_instance::show_error(&e.to_string());
                return Ok(());
            }
        }
    } else {
        None
    };
    let mut options = Options::new("NotepadCP")
        .app_id("org.notepadcp.editor")
        .size(1140, 760)
        .min_size(MIN_WINDOW.0, MIN_WINDOW.1)
        .centered()
        .fonts(appearance_io::editor_fonts())
        .icon(APP_ICON.clone());
    let mut editor = Editor::open(profile, launch.no_session, launch.paths);
    if let Some(n) = launch.line {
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

#[cfg(test)]
mod shell_launch_tests {
    use super::*;
    use std::{ffi::OsString, fs, path::PathBuf};

    #[test]
    fn desktop_shell_filenames_are_neither_split_nor_parsed_as_options() {
        let paths = [
            r"C:\a folder\中文笔记.md",
            r"C:\b folder\second.txt",
            "--version",
            "-n45",
        ];
        let launch = parse_launch(std::iter::once("--").chain(paths).map(OsString::from));
        assert_eq!(launch.paths, paths.map(PathBuf::from));
        assert_eq!(launch.line, None);
        assert_eq!(launch.print, None);
        assert!(!launch.no_session);
        let normal = parse_launch(["--no-session", "-n13", "abc"].map(OsString::from));
        assert!(normal.no_session);
        assert_eq!(normal.line, Some(13));
        assert_eq!(
            parse_launch(["--version"].map(OsString::from)).print,
            Some(LaunchInfo::Version)
        );
    }

    #[test]
    fn shell_arguments_open_multiple_documents_with_or_without_another_window_running() {
        let dir = tempfile::tempdir().unwrap();
        let one = dir.path().join("中文 笔记.md");
        let two = dir.path().join("second file.txt");
        fs::write(&one, "first document").unwrap();
        fs::write(&two, "second document").unwrap();
        let args = [
            OsString::from("--"),
            one.clone().into_os_string(),
            two.clone().into_os_string(),
        ];
        let launch = parse_launch(args.clone());
        let mut primary = Editor::open(dir.path().join("profile-a"), true, launch.paths);
        assert_eq!(primary.tabs.len(), 2);
        assert_eq!(primary.tabs[0].doc.text(), "first document");
        assert_eq!(primary.doc().text(), "second document");
        primary.doc_mut().insert("unsaved ");
        let launch = parse_launch(args);
        let another = Editor::open(dir.path().join("profile-a"), true, launch.paths);
        assert_eq!(another.tabs.len(), 2);
        assert_eq!(another.doc().text(), "second document");
        assert_eq!(primary.doc().text(), "unsaved second document");
        assert_eq!(fs::read_to_string(two).unwrap(), "second document");
    }
}
