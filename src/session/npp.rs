// SPDX-License-Identifier: MIT
//! A data-only reader for saved-file entries in the Notepad++ session format.
use super::{MAX_FILES, MAX_SESSION, PANE_FORMAT, Session, local_path};
use crate::{
    persistence::OpenFile,
    session_panes::{PaneLayout, StoredPane, StoredViewport},
};
use notepadcp_core::Encoding;
use quick_xml::{
    Reader, XmlVersion,
    encoding::Decoder,
    events::{BytesStart, Event},
};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::{Component, PathBuf},
};

const INVALID: &str = "Unsupported or malformed Notepad++ session XML";
const MAX_TAGS: usize = 100_000;
const MAX_DEPTH: usize = 16;
const MAX_MARKS: usize = 50_000;

#[derive(Copy, Clone)]
enum Tag {
    Root,
    Session,
    Pane(usize),
    File(usize, usize),
    Other,
}
struct Entry {
    file: OpenFile,
    anchor: usize,
    first_line: usize,
    horizontal: usize,
}
#[derive(Default)]
struct Data {
    opened: bool,
    session: bool,
    pane_opened: [bool; 2],
    focused: usize,
    active: [usize; 2],
    entries: [Vec<Option<Entry>>; 2],
    marks: usize,
}

pub(super) fn read(bytes: &[u8], line_height: f32) -> Result<Session, String> {
    let text = decode(bytes)?;
    let mut reader = Reader::from_str(&text);
    reader.config_mut().expand_empty_elements = true;
    reader.config_mut().check_comments = true;
    let mut stack = Vec::new();
    let mut data = Data::default();
    let mut tags = 0;
    let mut declaration = false;
    loop {
        match reader.read_event().map_err(|_| INVALID)? {
            Event::Start(start) => {
                tags += 1;
                if stack.len() >= MAX_DEPTH || tags > MAX_TAGS {
                    return Err(INVALID.into());
                }
                let attrs = attributes(&start, reader.decoder())?;
                let name = start.name();
                let tag = data.start(stack.last().copied(), name.as_ref(), attrs)?;
                stack.push(tag);
            }
            Event::End(_) if stack.pop().is_some() => {}
            Event::Decl(decl) if !declaration && !data.opened => {
                if decl.version().map_err(|_| INVALID)?.as_ref() != b"1.0" {
                    return Err(INVALID.into());
                }
                declaration = true;
            }
            Event::Comment(_) => {}
            Event::Text(text) if text.iter().all(u8::is_ascii_whitespace) => {}
            Event::Eof if stack.is_empty() && data.session => return data.session(line_height),
            // In particular, no DTD, processing instruction, or expandable content.
            _ => return Err(INVALID.into()),
        }
    }
}

fn decode(bytes: &[u8]) -> Result<String, &'static str> {
    if bytes.len() as u64 > MAX_SESSION {
        return Err(INVALID);
    }
    match bytes {
        [0xff, 0xfe, rest @ ..] | [0xfe, 0xff, rest @ ..] if rest.len() % 2 == 0 => {
            let little = bytes[0] == 0xff;
            let units = rest
                .as_chunks::<2>()
                .0
                .iter()
                .map(|p| {
                    let pair = *p;
                    if little {
                        u16::from_le_bytes(pair)
                    } else {
                        u16::from_be_bytes(pair)
                    }
                })
                .collect::<Vec<_>>();
            String::from_utf16(&units).map_err(|_| INVALID)
        }
        _ => std::str::from_utf8(bytes.strip_prefix(&[0xef, 0xbb, 0xbf]).unwrap_or(bytes))
            .map(str::to_owned)
            .map_err(|_| INVALID),
    }
}

type Attributes<'a> = BTreeMap<&'a [u8], String>;
fn attributes<'a>(
    start: &'a BytesStart<'_>,
    decoder: Decoder,
) -> Result<Attributes<'a>, &'static str> {
    let mut attrs = BTreeMap::new();
    for attr in start.attributes() {
        let attr = attr.map_err(|_| INVALID)?;
        if attrs.len() == 64 {
            return Err(INVALID);
        }
        let text = attr
            .decoded_and_normalized_value(XmlVersion::Explicit1_0, decoder)
            .map_err(|_| INVALID)?;
        if text.len() > 32_768 {
            return Err(INVALID);
        }
        attrs.insert(attr.key.into_inner(), text.into_owned());
    }
    Ok(attrs)
}

impl Data {
    fn start(
        &mut self,
        parent: Option<Tag>,
        name: &[u8],
        attrs: Attributes<'_>,
    ) -> Result<Tag, &'static str> {
        let attr = |key: &[u8]| attrs.get(key).map(String::as_str).unwrap_or_default();
        let number = |name: &[u8]| attr(name).parse::<usize>().unwrap_or_default();
        Ok(match (parent, name) {
            (None, b"NotepadPlus") if !self.opened => {
                self.opened = true;
                Tag::Root
            }
            (None, _) => return Err(INVALID),
            (Some(Tag::Root), b"Session") => {
                if self.session {
                    return Err(INVALID);
                }
                self.session = true;
                self.focused = number(b"activeView").min(1);
                Tag::Session
            }
            (Some(Tag::Session), b"mainView" | b"subView") => {
                let side = usize::from(name == b"subView");
                if self.pane_opened[side] {
                    return Err(INVALID);
                }
                self.pane_opened[side] = true;
                self.active[side] = number(b"activeIndex");
                Tag::Pane(side)
            }
            (Some(Tag::Pane(side)), b"File") => {
                if self.entries[side].len() == MAX_FILES {
                    return Err(INVALID);
                }
                let path = PathBuf::from(attr(b"filename"));
                let cursor = number(b"endPos");
                let first_line = number(b"firstVisibleLine").min(10_000_000);
                let entry = (local_path(&path)
                    && path.file_name().is_some()
                    && !path.components().any(|c| c == Component::ParentDir))
                .then(|| Entry {
                    file: OpenFile {
                        path,
                        cursor,
                        line: first_line,
                        encoding: encoding(attr(b"encoding")),
                        language: language(attr(b"lang")),
                        pinned: attr(b"tabPinned") == "yes",
                        read_only: attr(b"userReadOnly") == "yes",
                        marks: vec![],
                    },
                    anchor: number(b"startPos"),
                    first_line,
                    horizontal: number(b"xOffset").min(1_000_000),
                });
                let index = self.entries[side].len();
                self.entries[side].push(entry);
                Tag::File(side, index)
            }
            (Some(Tag::File(side, index)), b"Mark") => {
                if let Some(record) = &mut self.entries[side][index]
                    && let Ok(line) = attr(b"line").parse::<usize>()
                {
                    if self.marks == MAX_MARKS {
                        return Err(INVALID);
                    }
                    self.marks += 1;
                    record.file.marks.push(line);
                }
                Tag::Other
            }
            // Unknown metadata, including folding or workspace information, is
            // ignored as a subtree. Files are read only from the exact view path.
            _ => Tag::Other,
        })
    }

    fn session(self, line_height: f32) -> Result<Session, String> {
        let line_height = if line_height.is_finite() {
            line_height.clamp(8., 64.)
        } else {
            16.
        };
        let mut files: Vec<OpenFile> = vec![];
        let mut index = BTreeMap::<PathBuf, usize>::new();
        let mut skipped = 0;
        let mut groups = [StoredPane::default(), StoredPane::default()];
        for (side, entries) in self.entries.into_iter().enumerate() {
            let mut seen = BTreeSet::new();
            for (position, entry) in entries.into_iter().enumerate() {
                let Some(mut entry) = entry else {
                    skipped += 1;
                    continue;
                };
                let p = entry.file.path.clone();
                if !seen.insert(p.clone()) {
                    skipped += 1;
                    continue;
                }
                if let Some(existing) = index.get(&p).map(|&i| &mut files[i]) {
                    existing.read_only |= entry.file.read_only;
                    existing.pinned |= entry.file.pinned;
                    existing.marks.append(&mut entry.file.marks);
                } else {
                    if files.len() == MAX_FILES {
                        return Err(INVALID.into());
                    }
                    index.insert(p.clone(), files.len());
                    files.push(entry.file.clone());
                }
                if position == self.active[side] {
                    groups[side].active = Some(p.clone());
                }
                groups[side].tabs.push(StoredViewport {
                    path: p,
                    anchor: entry.anchor,
                    caret: entry.file.cursor,
                    scroll_x: entry.horizontal as f32,
                    scroll_y: entry.first_line as f32 * line_height,
                });
            }
            if groups[side].active.is_none() {
                groups[side].active = groups[side].tabs.first().map(|v| v.path.clone());
            }
        }
        if files.is_empty() {
            return Err("No saved local files in this Notepad++ session".into());
        }
        let side = if groups[self.focused].tabs.is_empty() {
            1 - self.focused
        } else {
            self.focused
        };
        for file in &mut files {
            file.marks.sort_unstable();
            file.marks.dedup();
        }
        Ok(Session {
            format: PANE_FORMAT.into(),
            files,
            active: groups[side].active.clone(),
            panes: Some(PaneLayout {
                focused: side,
                groups,
            }),
            legacy_skipped: Some(skipped),
        })
    }
}

fn language(name: &str) -> Option<String> {
    let normalized = name.to_ascii_lowercase();
    Some(
        match normalized.as_str() {
            "none (normal text)" | "normal text" | "text" => "text",
            "c++" => "cpp",
            "c#" => "csharp",
            "c" | "css" | "html" | "javascript" | "json" | "xml" | "php" | "sql" | "yaml"
            | "toml" | "rust" | "python" | "typescript" | "lua" | "java" | "go" | "markdown" => {
                normalized.as_str()
            }
            _ => return None,
        }
        .to_owned(),
    )
}

fn encoding(code_page: &str) -> String {
    match code_page {
        "1252" => Some(Encoding::Windows1252),
        "936" => Some(Encoding::Gbk),
        "950" => Some(Encoding::Big5),
        "932" => Some(Encoding::ShiftJis),
        // Otherwise let the same UTF/BOM detection used for normal Open decide.
        _ => None,
    }
    .map_or("", Encoding::label)
    .into()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    fn name(path: &Path) -> String {
        quick_xml::escape::escape(path.to_string_lossy()).into_owned()
    }
    #[test]
    fn reads_only_named_files_in_the_two_explicit_panes() {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().canonicalize().unwrap().join("新 & 临时.txt");
        let file = name(&path);
        let fixture = format!(
            r#"<?xml version="1.0" encoding="UTF-8"?>
<NotepadPlus>
  <Session activeView="1">
    <mainView activeIndex="1">
       <File filename="new 5" backupFilePath="{file}" />
       <File filename="{file}" userReadOnly="yes" tabPinned="yes" lang="Python" encoding="1252" firstVisibleLine="42" xOffset="19" startPos="40" endPos="32">
         <Mark line="17" />
         <Fold line="8" />
       </File>
    </mainView>
    <subView activeIndex="0">
       <File filename="{file}" firstVisibleLine="3" xOffset="4" startPos="9" endPos="7">
         <Mark line="17" />
         <Mark line="18" />
       </File>
       <Other><File filename="{file}" /></Other>
    </subView>
  </Session>
  <Workspace><File filename="{file}" /></Workspace>
</NotepadPlus>"#
        );
        let session = read(fixture.as_bytes(), 18.).unwrap();
        assert_eq!(session.legacy_skipped, Some(1));
        assert_eq!(session.active.as_deref(), Some(path.as_path()));
        assert_eq!(session.files.len(), 1);
        let known = &session.files[0];
        assert!(known.pinned && known.read_only);
        assert_eq!(known.path, path);
        assert_eq!(known.language.as_deref(), Some("python"));
        assert_eq!(known.encoding, "Windows-1252");
        assert_eq!(known.marks, [17, 18]);
        assert!(
            !known.path.exists(),
            "the parser must not resolve or open a listed file"
        );
        let panes = session.panes.unwrap();
        assert_eq!(panes.focused, 1);
        assert_eq!(panes.groups[0].tabs[0].scroll_y, 42. * 18.);
        let from_right = &panes.groups[1].tabs[0];
        assert_eq!((from_right.anchor, from_right.caret), (9, 7));
        assert_eq!((from_right.scroll_x, from_right.scroll_y), (4., 54.));

        let mut utf16 = vec![0xff, 0xfe];
        utf16.extend(fixture.encode_utf16().flat_map(u16::to_le_bytes));
        let unicode = read(&utf16, 18.).unwrap();
        assert_eq!(unicode.files[0].path, path);
        let mut utf8_bom = vec![0xef, 0xbb, 0xbf];
        utf8_bom.extend_from_slice(fixture.as_bytes());
        assert_eq!(read(&utf8_bom, 18.).unwrap().files[0].path, path);
    }

    #[cfg(unix)]
    #[test]
    fn confirmed_session_skips_linked_legacy_entries_without_reading_the_target() {
        let temporary = tempfile::tempdir().unwrap();
        let root = temporary.path().canonicalize().unwrap();
        let link = root.join("misleading.txt");
        let target = root.join("linked-target.txt");
        std::fs::write(&target, "Link target fixture").unwrap();
        std::os::unix::fs::symlink(&target, &link).unwrap();
        let body = format!(
            "<NotepadPlus><Session><mainView><File filename='{}'/></mainView></Session></NotepadPlus>",
            name(&link)
        );
        let session = read(body.as_bytes(), 18.).unwrap();
        assert_eq!(session.files.len(), 1);
        let mut editor = super::super::Editor::open(root.join("isolated-config"), true, vec![]);
        assert_eq!(editor.import_session(session), 1);
        assert_eq!(editor.tabs.len(), 1);
        assert!(editor.doc().text().is_empty());
        assert_eq!(
            std::fs::read_to_string(&target).unwrap(),
            "Link target fixture"
        );
    }

    #[test]
    fn rejects_non_session_markup_and_maximums() {
        let values: &[&[u8]] = &[
            b"<NotepadPlus><UserLang /></NotepadPlus>",
            b"<NotepadPlus><Session><mainView /></Wrong></NotepadPlus>",
            b"<NotepadPlus><Session /><Session /></NotepadPlus>",
            b"<NotepadPlus><Session><mainView/><mainView/></Session></NotepadPlus>",
            b"<NotepadPlus><Session><mainView><File filename='x' filename='y'/></mainView></Session></NotepadPlus>",
            b"<!DOCTYPE NotepadPlus []><NotepadPlus><Session /></NotepadPlus>",
            b"<?notepadcp preview?><NotepadPlus><Session /></NotepadPlus>",
            b"<NotepadPlus><Session><mainView><File filename='new' /></mainView></Session></NotepadPlus>",
            b"<NotepadPlus><Session /></NotepadPlus><Other />",
            b"<NotepadPlus><Session>&not_declared;</Session></NotepadPlus>",
            &[0xff, 0xfe, 0x41],
        ];
        for invalid in values {
            assert!(read(invalid, 18.).is_err(), "{invalid:?}");
        }
        assert!(read(&vec![b' '; super::MAX_SESSION as usize + 1], 18.).is_err());
        let deep = format!(
            "<NotepadPlus><Session>{}{}</Session></NotepadPlus>",
            "<X>".repeat(32),
            "</X>".repeat(32)
        );
        assert!(read(deep.as_bytes(), 18.).is_err());
        let many_files = format!(
            "<NotepadPlus><Session><mainView>{}</mainView></Session></NotepadPlus>",
            "<File filename='unavailable' />".repeat(super::MAX_FILES + 1)
        );
        assert!(read(many_files.as_bytes(), 18.).is_err());
    }
}
