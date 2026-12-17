//! Explicit, data-only file sessions. Opening one never closes or reloads an existing tab.
use crate::{
    app::Editor,
    persistence::{self, OpenFile},
};
use notepadcp_core::{Document, Encoding};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeSet,
    fs,
    path::{Path, PathBuf},
};

const FORMAT: &str = "NotepadCP/session/1";
const MAX_SESSION: u64 = 2 * 1024 * 1024;
const MAX_TOTAL: u64 = 128 * 1024 * 1024;
const MAX_FILES: usize = 100;
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Session {
    format: String,
    pub files: Vec<OpenFile>,
    pub active: Option<PathBuf>,
}
fn local_path(p: &Path) -> bool {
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
impl Session {
    pub fn read(p: &Path) -> Result<Self, String> {
        if !local_path(p) {
            return Err("Choose an absolute local path".into());
        }
        let bytes =
            persistence::bounded_read(p, MAX_SESSION).ok_or("Invalid or oversized session file")?;
        let data: Self = serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
        if data.format != FORMAT
            || data.files.is_empty()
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
        Self {
            format: FORMAT.into(),
            files,
            active,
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
            if current.format != FORMAT {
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
            if tab.doc.set_selection(file.cursor, file.cursor).is_err() {
                tab.doc
                    .jump(file.line.min(tab.doc.line_count() - 1), 0, false);
            }
            tab.reveal();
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
            r#"{"format":"NotepadCP/session/1","files":[{"path":"somewhere/file"}],"active":null}"#,
        )
        .unwrap();
        assert!(Session::read(&file).is_err());
    }
}
