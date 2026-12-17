//! Explicit, data-only file sessions. Opening one never closes or reloads an existing tab.
use crate::{app::Editor, persistence::OpenFile};
use notepadcp_core::{Document, Encoding};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeSet,
    fs,
    path::{Path, PathBuf},
};

const FORMAT: &str = "NotepadCP/session/2";
const MAX_SESSION: u64 = 2 * 1024 * 1024;
const MAX_TOTAL: u64 = 128 * 1024 * 1024;
const MAX_FILES: usize = 100;
mod npp;
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Session {
    format: String,
    pub files: Vec<OpenFile>,
    pub active: Option<PathBuf>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub panes: Option<crate::session_panes::PaneLayout>,
    #[serde(skip)]
    pub legacy_skipped: Option<usize>,
}
pub(crate) fn local_path(p: &Path) -> bool {
    if !p.is_absolute()
        || p.as_os_str().len() > 32_768
        || p.to_string_lossy().chars().any(char::is_control)
    {
        return false;
    }
    #[cfg(windows)]
    {
        use std::path::{Component, Prefix};
        if !matches!(p.components().next(),Some(Component::Prefix(s)) if matches!(s.kind(),Prefix::Disk(_)|Prefix::VerbatimDisk(_)))
        {
            return false;
        }
        if p.components()
            .any(|c| matches!(c,Component::Normal(part) if part.to_string_lossy().contains(':')))
        {
            return false;
        }
    }
    !p.as_os_str().to_string_lossy().starts_with("//")
}
fn read_session_bytes(p: &Path) -> Result<Vec<u8>, String> {
    if !local_path(p) {
        return Err("Choose an absolute local path".into());
    }
    use std::io::Read;
    let meta = fs::symlink_metadata(p).map_err(|_| "Invalid session file")?;
    if !meta.is_file() || meta.len() > MAX_SESSION {
        return Err("Invalid or oversized session file".into());
    }
    let mut bytes = Vec::new();
    fs::File::open(p)
        .map_err(|_| "Invalid session file")?
        .take(MAX_SESSION + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| "Cannot read session file")?;
    if bytes.len() as u64 > MAX_SESSION {
        return Err("Session exceeds 2 MiB".into());
    }
    Ok(bytes)
}
impl Session {
    pub fn read(p: &Path) -> Result<Self, String> {
        Self::read_json(&read_session_bytes(p)?)
    }
    pub fn read_import(p: &Path, line_height: f32) -> Result<Self, String> {
        let bytes = read_session_bytes(p)?;
        if bytes.starts_with(&[0xff, 0xfe])
            || bytes.starts_with(&[0xfe, 0xff])
            || bytes
                .strip_prefix(&[0xef, 0xbb, 0xbf])
                .unwrap_or(&bytes)
                .iter()
                .copied()
                .find(|b| !b.is_ascii_whitespace())
                == Some(b'<')
        {
            npp::read(&bytes, line_height)
        } else {
            Self::read_json(&bytes)
        }
    }
    fn read_json(bytes: &[u8]) -> Result<Self, String> {
        let data: Self = serde_json::from_slice(bytes).map_err(|e| e.to_string())?;
        if data.format != FORMAT {
            return Err("Unsupported NotepadCP session format; open the original files and save a new session".into());
        }
        if !data.valid_format()
            || data.files.is_empty()
            || data
                .files
                .iter()
                .map(|f| &f.path)
                .collect::<BTreeSet<_>>()
                .len()
                != data.files.len()
            || data.files.len() > MAX_FILES
            || data
                .active
                .as_ref()
                .is_some_and(|p| !data.files.iter().any(|f| f.path == *p))
            || data.files.iter().any(|f| {
                !local_path(&f.path)
                    || f.marks.len() > 50_000
                    || f.language.as_ref().is_some_and(|s| s.len() > 64)
            })
        {
            return Err("Invalid NotepadCP session".into());
        }
        Ok(data)
    }
    fn valid_format(&self) -> bool {
        self.format == FORMAT
            && self
                .panes
                .as_ref()
                .is_none_or(|layout| layout.valid_for(&self.files))
    }
    pub fn capture(editor: &Editor) -> Self {
        let mut seen = BTreeSet::new();
        let files: Vec<_> = editor
            .tabs
            .iter()
            .filter_map(|t| {
                let path = t.doc.path()?.to_path_buf();
                if !local_path(&path) || !seen.insert(path.clone()) {
                    return None;
                }
                Some(OpenFile {
                    path,
                    cursor: t.doc.cursor(),
                    line: t.doc.line_index(t.doc.cursor()),
                    marks: t.doc.bookmarks().iter().take(50_000).copied().collect(),
                    language: t.language.clone(),
                    encoding: t.doc.encoding().label().into(),
                    pinned: t.pinned,
                    read_only: false,
                })
            })
            .take(MAX_FILES)
            .collect();
        let active = editor
            .tabs
            .get(editor.current)
            .and_then(|t| t.doc.path())
            .filter(|p| files.iter().any(|f| f.path == *p))
            .map(Path::to_path_buf);
        let panes = crate::session_panes::PaneLayout::capture(editor, &files);
        Self {
            format: FORMAT.into(),
            files,
            active,
            panes,
            legacy_skipped: None,
        }
    }
    pub fn save(&self, p: &Path) -> Result<(), String> {
        if self.files.is_empty()
            || !local_path(p)
            || !p
                .extension()
                .is_some_and(|s| s.eq_ignore_ascii_case("json"))
        {
            return Err("Choose a local .json file and save a document first".into());
        }
        let bytes = serde_json::to_string_pretty(self).map_err(|e| e.to_string())?;
        if bytes.len() as u64 > MAX_SESSION {
            return Err("Session exceeds 2 MiB".into());
        }
        if p.try_exists().map_err(|e| e.to_string())? {
            // Only replace an existing NotepadCP session. Keep the disk conflict
            // protection used by document saves even after the user's confirmation.
            Self::read(p)?;
            let target = fs::canonicalize(p).map_err(|e| e.to_string())?;
            if self.files.iter().any(|f| f.path == target) {
                return Err("Cannot replace an open document".into());
            }
            let mut doc = Document::open(p).map_err(|e| e.to_string())?;
            let current = serde_json::from_str::<Self>(doc.text()).map_err(|e| e.to_string())?;
            if !current.valid_format() {
                return Err("Not a NotepadCP session".into());
            }
            doc.replace_range(0..doc.text().len(), &bytes)
                .map_err(|e| e.to_string())?;
            doc.save().map_err(|e| e.to_string())
        } else {
            Document::from_text(bytes)
                .save_as(p)
                .map_err(|e| e.to_string())
        }
    }
}
impl Editor {
    pub fn import_session(&mut self, mut session: Session) -> usize {
        let mut skipped = session.legacy_skipped.unwrap_or_default();
        if session.legacy_skipped.is_some() {
            let old_count = session.files.len();
            session
                .files
                .retain(|file| notepadcp_platform::safe_import_file(&file.path));
            skipped += old_count - session.files.len();
            session.active = session
                .active
                .filter(|path| session.files.iter().any(|f| &f.path == path));
            if let Some(panes) = &mut session.panes {
                panes.retain_files(&session.files);
            }
        }
        skipped + self.import_with_panes(session.files, session.active, session.panes)
    }
    pub fn import_with_panes(
        &mut self,
        files: Vec<OpenFile>,
        active: Option<PathBuf>,
        panes: Option<crate::session_panes::PaneLayout>,
    ) -> usize {
        let Some(panes) = panes.filter(|layout| layout.valid_for(&files)) else {
            return self.import_tabs(files, active);
        };
        let previous = self.tabs.iter().map(|tab| tab.id).collect::<BTreeSet<_>>();
        let old_focus = self
            .tabs
            .get(self.current)
            .map(|tab| (tab.id, usize::from(self.right)));
        let old_active = self
            .pane_groups
            .as_ref()
            .map(|group| [group[0].active, group[1].active]);
        let skipped = self.import_tabs(files, None);
        panes.restore_new(self, &previous, old_focus, old_active);
        skipped
    }
    pub fn import_tabs(&mut self, files: Vec<OpenFile>, active: Option<PathBuf>) -> usize {
        let mut remaining = MAX_TOTAL;
        let mut skipped = 0;
        for file in files.into_iter().take(MAX_FILES) {
            if !local_path(&file.path) {
                skipped += 1;
                continue;
            }
            let Ok(path) = fs::canonicalize(&file.path) else {
                skipped += 1;
                continue;
            };
            if !local_path(&path) {
                skipped += 1;
                continue;
            }
            if self.tabs.iter().any(|t| t.doc.path() == Some(&path)) {
                continue;
            }
            let Ok(meta) = fs::metadata(&path) else {
                skipped += 1;
                continue;
            };
            if !meta.is_file() || meta.len() > remaining {
                skipped += 1;
                continue;
            }
            remaining -= meta.len();
            let encoding = Encoding::ALL
                .into_iter()
                .find(|e| e.label() == file.encoding);
            let doc = match encoding {
                Some(enc) => Document::open_with_encoding(&path, enc),
                None => Document::open(&path),
            };
            let Ok(doc) = doc else {
                skipped += 1;
                continue;
            };
            self.add_doc(doc, &path);
            let tab = self.tab_mut();
            for line in file.marks.into_iter().take(50_000) {
                if line < tab.doc.line_count() && !tab.doc.bookmarks().contains(&line) {
                    tab.doc.toggle_bookmark(line);
                }
            }
            tab.language = file.language;
            tab.pinned = file.pinned;
            tab.read_only = file.read_only;
            if tab.doc.set_selection(file.cursor, file.cursor).is_err() {
                tab.doc
                    .jump(file.line.min(tab.doc.line_count() - 1), 0, false);
            }
            tab.reveal();
            self.refresh_indentation(self.current);
        }
        self.group_pinned_tabs();
        if let Some(active) = active
            && let Some(idx) = self.tabs.iter().position(|t| t.doc.path() == Some(&active))
        {
            self.activate(idx);
        }
        skipped
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn session_roundtrip_does_not_overwrite_modified_tabs_or_export_buffers() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("file.txt");
        fs::write(&path, "Hello\nworld").unwrap();
        let mut editor = Editor::open(temp.path().join("config"), true, vec![path.clone()]);
        editor.doc_mut().toggle_bookmark(1);
        editor.doc_mut().insert("sensitive-not-on-disk");
        let destination = temp.path().join("project.session.json");
        Session::capture(&editor).save(&destination).unwrap();
        assert!(
            !fs::read_to_string(&destination)
                .unwrap()
                .contains("sensitive-not-on-disk")
        );
        let session = Session::read(&destination).unwrap();
        assert_eq!(
            editor.import_tabs(session.files.clone(), session.active.clone()),
            0
        );
        assert!(editor.doc().text().starts_with("sensitive"));
        let mut other = Editor::open(temp.path().join("other"), true, vec![]);
        assert_eq!(other.import_tabs(session.files, session.active), 0);
        assert_eq!(other.doc().text(), "Hello\nworld");
        assert!(other.doc().bookmarks().contains(&1));
        Session::capture(&other).save(&destination).unwrap();
        assert_eq!(Session::read(&destination).unwrap().files.len(), 1);
    }
    #[test]
    fn no_unknown_documents_or_relative_paths() {
        let temp = tempfile::tempdir().unwrap();
        let file = temp.path().join("sample.json");
        fs::write(&file, "{\"type\":\"not a session\"}").unwrap();
        let editor = Editor::open(temp.path().join("config"), true, vec![file.clone()]);
        assert!(Session::capture(&editor).save(&file).is_err());
        assert_eq!(
            fs::read_to_string(&file).unwrap(),
            "{\"type\":\"not a session\"}"
        );
        fs::write(
            &file,
            r#"{"format":"NotepadCP/session/2","files":[{"path":"somewhere/file"}],"active":null}"#,
        )
        .unwrap();
        assert!(Session::read(&file).is_err());
    }

    #[test]
    fn legacy_preview_session_is_refused_without_changes() {
        let tmp = tempfile::tempdir().unwrap();
        let doc = tmp.path().join("working.txt");
        fs::write(&doc, "keep my file").unwrap();
        let mut editor = Editor::open(tmp.path().join("config"), true, vec![doc.clone()]);
        editor.doc_mut().insert("keep my draft ");
        let mut old = serde_json::to_value(Session::capture(&editor)).unwrap();
        old["format"] = "NotepadCP/session/1".into();
        let original = serde_json::to_vec(&old).unwrap();
        let file = tmp.path().join("old.session.json");
        fs::write(&file, &original).unwrap();
        assert!(
            Session::read(&file)
                .err()
                .unwrap()
                .contains("Unsupported NotepadCP session format")
        );
        assert!(Session::capture(&editor).save(&file).is_err());
        assert_eq!(fs::read(&file).unwrap(), original);
        assert_eq!(fs::read_to_string(doc).unwrap(), "keep my file");
        assert_eq!(editor.doc().text(), "keep my draft keep my file");
    }
}

#[cfg(test)]
mod pane_session_tests {
    use super::*;

    #[test]
    fn v2_restores_named_buffers_once_and_independent_pane_state() {
        let temp = tempfile::tempdir().unwrap();
        let a = temp.path().join("alpha.txt");
        let b = temp.path().join("beta.txt");
        fs::write(&a, "hello\nworld\n".repeat(200)).unwrap();
        fs::write(&b, "other").unwrap();
        let config = temp.path().join("config");
        let mut editor = Editor::open(config.clone(), false, vec![b.clone(), a.clone()]);
        let original = editor.tab().id;
        editor.toggle_tab_pin(editor.current);
        assert!(editor.doc_mut().set_selection(0, 4).is_ok());
        editor.tab_mut().view.y = 180.;
        editor.clone_to_other_view();
        assert!(editor.doc_mut().set_selection(8, 10).is_ok());
        editor.tab_mut().view.y = 540.;
        assert!(editor.right);
        let json = temp.path().join("restore.json");
        Session::capture(&editor).save(&json).unwrap();
        assert!(
            fs::read_to_string(&json)
                .unwrap()
                .contains("NotepadCP/session/2")
        );
        editor.save_settings();
        assert_eq!(editor.tab().id, original);

        for automatic in [false, true] {
            let mut restored = Editor::open(config.clone(), !automatic, vec![]);
            if !automatic {
                assert_eq!(restored.import_session(Session::read(&json).unwrap()), 0);
            }
            assert_eq!(restored.tabs.len(), 2);
            assert!(restored.right && restored.clone_visible());
            assert!(restored.tab().pinned);
            assert_eq!(restored.doc().selection(), 8..10);
            assert_eq!(restored.tab().view.y, 540.);
            restored.switch_editing_view();
            assert_eq!(restored.doc().selection(), 0..4);
            assert_eq!(restored.tab().view.y, 180.);
            assert_eq!(restored.pane_members(0).len(), 2);
            assert_eq!(restored.pane_members(1).len(), 1);
        }
    }

    #[test]
    fn v2_import_keeps_existing_dirty_document_and_skips_missing_file() {
        let temp = tempfile::tempdir().unwrap();
        let a = temp.path().join("present.txt");
        let b = temp.path().join("missing.txt");
        let c = temp.path().join("newly-opened.txt");
        for path in [&a, &b, &c] {
            fs::write(path, "unchanged").unwrap();
        }
        let mut source = Editor::open(
            temp.path().join("source"),
            true,
            vec![a.clone(), b.clone(), c.clone()],
        );
        source.move_to_other_view();
        let path = temp.path().join("merge.json");
        Session::capture(&source).save(&path).unwrap();
        fs::remove_file(&b).unwrap();
        let mut current = Editor::open(temp.path().join("current"), true, vec![a.clone()]);
        current.doc_mut().insert("dirty");
        current.tab_mut().view.y = 16.;
        let id = current.tab().id;
        assert_eq!(current.import_session(Session::read(&path).unwrap()), 1);
        assert_eq!(current.tabs.len(), 2);
        assert_eq!(current.tab().id, id);
        assert_eq!(current.doc().text(), "dirtyunchanged");
        assert_eq!(current.tab().view.y, 16.);
        assert!(!current.right);
        assert_eq!(fs::read_to_string(&a).unwrap(), "unchanged");

        let mut bad: serde_json::Value =
            serde_json::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
        bad["panes"]["groups"][1]["tabs"][0]["external_action"] = serde_json::json!("not accepted");
        fs::write(&path, serde_json::to_vec(&bad).unwrap()).unwrap();
        assert!(Session::read(&path).is_err());
    }
}
