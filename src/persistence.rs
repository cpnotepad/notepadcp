//! Per-user preferences. Recovery snapshots are separate from the session's saved-file list.
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    fs,
    io::{self, Write},
    path::{Path, PathBuf},
};

use crate::editing::Edit;

pub fn config_dir() -> PathBuf {
    if let Some(v) = std::env::var_os("NOTEPADCP_CONFIG_DIR").filter(|p| Path::new(p).is_absolute())
    {
        return PathBuf::from(v);
    }
    #[cfg(target_os = "windows")]
    let path = std::env::var_os("APPDATA").map(PathBuf::from);
    #[cfg(target_os = "macos")]
    let path =
        std::env::var_os("HOME").map(|p| PathBuf::from(p).join("Library/Application Support"));
    #[cfg(all(not(target_os = "macos"), not(target_os = "windows")))]
    let path = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(|| std::env::var_os("HOME").map(|p| PathBuf::from(p).join(".config")));
    path.filter(|p| p.is_absolute())
        .map(|p| p.join("NotepadCP"))
        .unwrap_or_default()
}

#[derive(Serialize, Deserialize, Default, Clone)]
#[serde(default, deny_unknown_fields)]
pub struct OpenFile {
    pub path: PathBuf,
    pub cursor: usize,
    pub line: usize,
    pub marks: Vec<usize>,
    pub language: Option<String>,
    pub encoding: String,
    pub pinned: bool,
    #[serde(skip)] // Transient metadata from a user-confirmed legacy import.
    pub read_only: bool,
}

#[derive(Serialize, Deserialize, Clone)]
#[serde(default)]
pub struct Preferences {
    pub window_pinned: bool,
    pub auto_updates: bool,
    pub reduce_memory_when_minimized: bool,
    pub ignored_update: String,
    pub theme_choices: crate::theme::ThemeChoices,
    pub english: bool,
    pub font_size: f32,
    pub editor_family: String,
    pub line_gap: usize,
    pub tab: usize,
    pub spaces: bool,
    pub autoindent: bool,
    pub language_indentation: BTreeMap<String, crate::preferences::Indentation>,
    pub autocomplete: bool,
    pub auto_pairs: crate::auto_pairs::AutoPairs,
    pub wrap: bool,
    pub wrap_indent: crate::preferences::WrapIndent,
    pub whitespace: bool,
    pub eol_markers: bool,
    pub eol_marker_style: crate::preferences::EolMarkerStyle,
    pub indent_guides: bool,
    pub numbers: bool,
    pub menu_bar: bool,
    pub menu_quick_actions: bool,
    pub toolbar: bool,
    pub chrome: crate::chrome_preferences::ChromeProfiles,
    pub status: bool,
    pub disabled: Vec<String>,
    pub plugin_approvals: BTreeMap<String, String>,
    pub plugin_settings: notepadcp_plugins::PluginSettingsStore,
    pub(crate) background: crate::background::Settings,
    pub plugin_shortcuts: BTreeMap<String, String>,
    pub recent: Vec<PathBuf>,
    pub session: Vec<OpenFile>,
    pub session_panes: Option<crate::session_panes::PaneLayout>,
    pub active: Option<PathBuf>,
    pub remember: bool,
    pub file_watch_mode: crate::file_watch::Mode,
    pub file_watch_silent: bool,
    pub file_watch_tail: bool,
    pub recover: bool,
    pub restore_drafts_on_exit: bool,
    pub current_line: Option<crate::preferences::CurrentLine>,
    pub line_frame_width: usize,
    pub keep_right_click_selection: bool,
    pub copy_cut_line: bool,
    pub document_switcher_enabled: bool,
    pub document_switcher_mru: bool,
    pub highlight_word: bool,
    pub shortcuts: std::collections::BTreeMap<String, String>,
    pub macros: Vec<(String, Vec<Edit>)>,
    pub file_filter: String,
    pub tab_close_button: bool,
    pub tab_bar_locked: bool,
    pub tab_max_label: usize,
    pub tab_pin_controls: bool,
    pub tab_pinned_icon_only: bool,
    pub tab_buttons_on_inactive: bool,
    pub exit_on_last_tab: bool,
    pub tab_middle_close: bool,
    pub tab_double_close: bool,
    pub bookmark_margin: bool,
    pub fold_margin: bool,
    pub edge_column: usize,
    pub show_tabs: bool,
    pub tabs_bottom: bool,
    pub tab_vertical: bool,
    pub tab_multiline: bool,
    pub show_full_title: bool,
    pub recent_limit: usize,
    pub recent_full_path: bool,
    pub recent_in_submenu: bool,
    pub recent_label_max: usize,
    pub folder_mode: u8,
    pub custom_directory: String,
    pub last_directory: Option<PathBuf>,
    pub new_eol: Option<u8>,
    pub new_encoding: usize,
    pub new_language: Option<String>,
    pub blank_tab_at_startup: bool,
    pub untitled_first_line: bool,
    pub backup_secs: usize,
    pub completion_chars: usize,
    pub caret_blink: usize,
    pub caret_shape: crate::preferences::CaretShape,
    pub scroll_beyond_end: bool,
    pub search_word: bool,
    pub search_dialect: crate::search_dialect::Dialect,
    pub search_dot_all: bool,
    pub search_case: bool,
    pub search_wrap: bool,
    pub search_recursive: bool,
    pub print_selection_default: bool,
}
impl Default for Preferences {
    fn default() -> Self {
        Self {
            window_pinned: false,
            auto_updates: true,
            reduce_memory_when_minimized: true,
            ignored_update: String::new(),
            theme_choices: Default::default(),
            english: false,
            font_size: crate::appearance_io::DEFAULT_EDITOR_PX,
            editor_family: String::new(),
            line_gap: 2,
            tab: 4,
            spaces: false,
            autoindent: true,
            language_indentation: BTreeMap::new(),
            autocomplete: true,
            auto_pairs: Default::default(),
            wrap: false,
            wrap_indent: Default::default(),
            whitespace: false,
            eol_markers: false,
            eol_marker_style: Default::default(),
            indent_guides: true,
            numbers: true,
            menu_bar: true,
            menu_quick_actions: true,
            toolbar: true,
            chrome: Default::default(),
            status: true,
            disabled: vec![],
            plugin_approvals: BTreeMap::new(),
            plugin_settings: Default::default(),
            background: Default::default(),
            plugin_shortcuts: BTreeMap::new(),
            recent: vec![],
            session: vec![],
            session_panes: None,
            active: None,
            remember: true,
            file_watch_mode: Default::default(),
            file_watch_silent: false,
            file_watch_tail: false,
            recover: true,
            restore_drafts_on_exit: true,
            current_line: None,
            line_frame_width: 1,
            keep_right_click_selection: false,
            copy_cut_line: true,
            document_switcher_enabled: true,
            document_switcher_mru: true,
            highlight_word: true,
            shortcuts: Default::default(),
            macros: vec![],
            file_filter: "*.*".into(),
            tab_close_button: true,
            tab_bar_locked: false,
            tab_max_label: 0,
            tab_pin_controls: true,
            tab_pinned_icon_only: false,
            tab_buttons_on_inactive: false,
            exit_on_last_tab: false,
            tab_middle_close: true,
            tab_double_close: false,
            bookmark_margin: true,
            fold_margin: true,
            edge_column: 0,
            show_tabs: true,
            tabs_bottom: false,
            tab_vertical: false,
            tab_multiline: false,
            show_full_title: true,
            recent_limit: 20,
            recent_full_path: true,
            recent_in_submenu: true,
            recent_label_max: 0,
            folder_mode: 0,
            custom_directory: String::new(),
            last_directory: None,
            new_eol: None,
            new_encoding: 0,
            new_language: None,
            blank_tab_at_startup: false,
            untitled_first_line: false,
            backup_secs: 5,
            completion_chars: 3,
            caret_blink: 530,
            caret_shape: Default::default(),
            scroll_beyond_end: false,
            search_word: false,
            search_dialect: Default::default(),
            search_dot_all: false,
            search_case: false,
            search_wrap: true,
            search_recursive: true,
            print_selection_default: true,
        }
    }
}
impl Preferences {
    pub fn read(dir: &Path) -> Self {
        if !dir.is_absolute() {
            return Self::default();
        }
        let path = dir.join("preferences.json");
        let mut prefs: Self = bounded_read(&path, 4 * 1024 * 1024)
            .and_then(|v| serde_json::from_slice(&v).ok())
            .unwrap_or_default();
        prefs.tab = prefs.tab.clamp(1, 16);
        prefs.font_size = prefs.font_size.clamp(8., 48.);
        prefs.theme_choices.normalize();
        prefs.line_gap = prefs.line_gap.min(12);
        if !crate::appearance_io::EDITOR_FAMILIES.contains(&prefs.editor_family.as_str()) {
            prefs.editor_family.clear();
        }
        prefs.validate_extra();
        prefs.session.truncate(100);
        prefs.macros.truncate(100);
        prefs.shortcuts = crate::keymap::validated(prefs.shortcuts);
        prefs.plugin_approvals = prefs
            .plugin_approvals
            .into_iter()
            .filter(|(k, v)| {
                crate::extensions::valid_identifier(k)
                    && v.len() == 64
                    && v.bytes().all(|c| c.is_ascii_hexdigit())
            })
            .take(64)
            .collect();
        prefs.plugin_shortcuts = prefs
            .plugin_shortcuts
            .into_iter()
            .filter(|(k, v)| {
                crate::extensions::valid_identifier(k)
                    && (v.is_empty() || crate::keymap::safe_shortcut(v).is_some())
            })
            .take(128)
            .collect();
        prefs
            .disabled
            .retain(|id| crate::extensions::valid_identifier(id));
        prefs.disabled.truncate(64);
        prefs
    }
    pub fn save(&self, dir: &Path) -> io::Result<()> {
        if !dir.is_absolute() {
            return Err(io::Error::other("Cannot locate configuration directory"));
        }
        write(
            &dir.join("preferences.json"),
            &serde_json::to_vec_pretty(self)?,
        )
    }
    pub fn touch(&mut self, path: &Path) {
        self.recent.retain(|v| v != path);
        self.recent.insert(0, path.to_path_buf());
        self.recent.truncate(self.recent_limit.min(50));
    }
}
pub fn bounded_read(path: &Path, limit: u64) -> Option<Vec<u8>> {
    let meta = fs::symlink_metadata(path).ok()?;
    (meta.is_file() && meta.len() <= limit)
        .then(|| fs::read(path).ok())
        .flatten()
}
pub fn write(path: &Path, bytes: &[u8]) -> io::Result<()> {
    atomic_write(path, |output| output.write_all(bytes))
}
fn atomic_write(
    path: &Path,
    write: impl FnOnce(&mut fs::File) -> io::Result<()>,
) -> io::Result<()> {
    let parent = path
        .parent()
        .ok_or_else(|| io::Error::other("no parent directory"))?;
    if !parent.is_absolute() {
        return Err(io::Error::other("Not an absolute configuration path"));
    }
    fs::create_dir_all(parent)?;
    let mut tmp = tempfile::NamedTempFile::new_in(parent)?;
    write(tmp.as_file_mut())?;
    tmp.as_file().sync_all()?;
    tmp.persist(path).map_err(|e| e.error)?;
    Ok(())
}
pub const MAX_RECOVERY_DRAFTS: usize = 100;
pub const MAX_BACKUP: usize = 64 * 1024 * 1024;

#[derive(Serialize, Deserialize)]
pub struct Backup<T = String> {
    #[serde(default)]
    pub on_exit: bool,
    #[serde(default)]
    pub disk_fingerprint: Option<[u8; 32]>,
    #[serde(default)]
    pub language: Option<String>,
    #[serde(default)]
    pub path: Option<PathBuf>,
    #[serde(default)]
    pub marks: Vec<usize>,
    pub name: String,
    #[serde(default)]
    pub custom_name: Option<String>,
    pub text: T,
    pub cursor: usize,
    pub encoding: String,
    pub eol: String,
}
/// Keep the existing atomic, bounded JSON format but serialize the borrowed
/// document through a small buffer rather than retaining two whole-size copies.
pub fn write_backup(path: &Path, backup: &Backup<&str>) -> io::Result<()> {
    struct Limited<W> {
        inner: W,
        bytes: usize,
    }
    impl<W: Write> Write for Limited<W> {
        fn write(&mut self, b: &[u8]) -> io::Result<usize> {
            if b.len() > MAX_BACKUP - self.bytes {
                return Err(io::Error::other("Serialized draft exceeds 64 MiB"));
            }
            let n = self.inner.write(b)?;
            self.bytes += n;
            Ok(n)
        }
        fn flush(&mut self) -> io::Result<()> {
            self.inner.flush()
        }
    }
    atomic_write(path, |out| {
        let mut w = Limited {
            inner: io::BufWriter::with_capacity(64 * 1024, out),
            bytes: 0,
        };
        serde_json::to_writer(&mut w, backup)?;
        w.flush()
    })
}
/// Keep the lock separate from the atomically replaced JSON inode.
/// A second editor must not claim, overwrite or delete a live editor's draft.
pub fn lease(snapshot: &Path) -> io::Result<fs::File> {
    let lock = snapshot.with_extension("lock");
    if let Ok(meta) = fs::symlink_metadata(&lock)
        && !meta.is_file()
    {
        return Err(io::Error::other("Invalid recovery lock"));
    }
    let file = fs::OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(lock)?;
    file.try_lock().map_err(io::Error::from)?;
    Ok(file)
}

pub fn is_draft_snapshot(path: &Path) -> bool {
    path.file_name()
        .and_then(|s| s.to_str())
        .is_some_and(|name| name.starts_with("recovery-") && name.ends_with(".json"))
}

pub fn recovered(dir: &Path, include_periodic: bool) -> Vec<(PathBuf, Backup, fs::File)> {
    if !dir.is_absolute() {
        return vec![];
    }
    let paths = dir.join("recovery");
    if !fs::symlink_metadata(&paths).is_ok_and(|meta| meta.is_dir()) {
        return vec![];
    }
    let mut restored = vec![];
    for path in fs::read_dir(paths)
        .into_iter()
        .flatten()
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| is_draft_snapshot(path))
        .take(512)
    {
        if restored.len() >= MAX_RECOVERY_DRAFTS {
            break;
        }
        let Ok(guard) = lease(&path) else {
            continue;
        };
        let Some(data) = bounded_read(&path, MAX_BACKUP as u64) else {
            continue;
        };
        if let Ok(snapshot) = serde_json::from_slice::<Backup>(&data)
            && (include_periodic || snapshot.on_exit)
        {
            restored.push((path, snapshot, guard));
        }
    }
    restored
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::process::Command;

    #[test]
    fn streamed_checkpoint_keeps_previous_draft_if_serialized_budget_is_exceeded() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("draft.json");
        let mut b = Backup {
            on_exit: true,
            disk_fingerprint: None,
            language: None,
            path: None,
            marks: vec![],
            name: "draft".into(),
            custom_name: None,
            text: "hi\r\n你好🙂",
            cursor: 0,
            encoding: "UTF-8".into(),
            eol: "\r\n".into(),
        };
        write_backup(&path, &b).unwrap();
        let expected = serde_json::to_vec(&b).unwrap();
        assert_eq!(fs::read(&path).unwrap(), expected);
        assert_eq!(
            serde_json::from_slice::<Backup>(&expected).unwrap().text,
            b.text
        );
        // Each control byte escapes to six serialized bytes; raw input fits the
        // old precheck but the serialized file exceeds the cap.
        let big = "\0".repeat(MAX_BACKUP / 6 + 3);
        b.text = &big;
        assert!(write_backup(&path, &b).is_err());
        assert_eq!(fs::read(&path).unwrap(), expected);
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
    }
    #[test]
    fn recovery_lease_across_editor_processes() {
        const DIR: &str = "NOTEPADCP_TEST_RECOVERY_LEASE_FIXTURE";
        const EXPECT: &str = "NOTEPADCP_TEST_EXPECT_RECOVERED";
        const CONTENT: &str = "synthetic live draft only";
        if let Some(dir) = std::env::var_os(DIR) {
            let folder = PathBuf::from(dir);
            assert!(folder.is_absolute());
            assert!(
                folder
                    .join("recovery/recovery-lease-fixture.json")
                    .is_file()
            );
            let copies = recovered(&folder, true);
            let want = std::env::var(EXPECT).unwrap();
            if want == "detached" {
                assert_eq!(copies.len(), 1);
                assert_eq!(copies[0].1.text, CONTENT);
            } else {
                assert_eq!(want, "held");
                assert!(
                    copies.is_empty(),
                    "another process must not claim a live draft"
                );
            }
            return;
        }
        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().join("recovery/recovery-lease-fixture.json");
        fs::create_dir(target.parent().unwrap()).unwrap();
        let claim = lease(&target).unwrap();
        write(
            &target,
            &serde_json::to_vec(&Backup::<String> {
                on_exit: false,
                disk_fingerprint: None,
                language: None,
                path: None,
                marks: vec![],
                name: "synthetic".into(),
                custom_name: None,
                text: CONTENT.into(),
                cursor: 0,
                encoding: "UTF-8".into(),
                eol: "\n".into(),
            })
            .unwrap(),
        )
        .unwrap();
        let run = |expected| {
            let wave = Command::new(std::env::current_exe().unwrap())
                .args([
                    "--exact",
                    "persistence::tests::recovery_lease_across_editor_processes",
                    "--test-threads=1",
                ])
                .env(DIR, dir.path())
                .env(EXPECT, expected)
                .output()
                .unwrap();
            assert!(
                wave.status.success(),
                "{}\n{}",
                String::from_utf8_lossy(&wave.stdout),
                String::from_utf8_lossy(&wave.stderr)
            );
            assert!(String::from_utf8_lossy(&wave.stdout).contains("1 passed"));
        };
        run("held");
        drop(claim);
        run("detached");
    }
}

#[cfg(test)]
mod memory_preferences_tests {
    use super::*;

    #[test]
    fn minimized_memory_is_on_for_new_and_existing_settings_and_can_be_disabled() {
        assert!(Preferences::default().reduce_memory_when_minimized);
        let old: Preferences = serde_json::from_str("{}").unwrap();
        assert!(old.reduce_memory_when_minimized);
        let disabled: Preferences =
            serde_json::from_str(r#"{"reduce_memory_when_minimized":false}"#).unwrap();
        let reloaded: Preferences =
            serde_json::from_str(&serde_json::to_string(&disabled).unwrap()).unwrap();
        assert!(!reloaded.reduce_memory_when_minimized);
    }
}
