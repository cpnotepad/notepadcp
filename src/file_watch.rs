// SPDX-License-Identifier: MIT
//! Best-effort background observation of already-open local files.
use crate::app::{Editor, Modal, Tab};
use crate::files::Flow;
use notepadcp_core::{DiskMarker, Document, Encoding, local_watch_volume};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
    sync::mpsc,
    time::{Duration, Instant},
};

const INTERVAL: Duration = Duration::from_secs(2);
const BUSY: Duration = Duration::from_millis(100);
const MAX_READ: u64 = 8 * 1024 * 1024;
const BATCH: usize = 8;

#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize, Eq, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum Mode {
    Off,
    #[default]
    Active,
    All,
}

#[derive(Clone)]
struct Token {
    mode: Mode,
    id: u64,
    path: PathBuf,
    revision: u64,
    saved: Option<[u8; 32]>,
    disk: DiskMarker,
    dirty: bool,
    encoding: Encoding,
    ignored: Option<DiskMarker>,
}
impl Token {
    fn from_tab(tab: &Tab, mode: Mode, ignored: Option<DiskMarker>) -> Option<Self> {
        Some(Self {
            mode,
            id: tab.id,
            path: tab.doc.path()?.to_owned(),
            revision: tab.doc.revision(),
            saved: tab.doc.disk_fingerprint(),
            disk: tab.doc.disk_marker()?.clone(),
            dirty: tab.dirty(),
            encoding: tab.doc.encoding(),
            ignored,
        })
    }

    fn matches(&self, editor: &Editor) -> Option<usize> {
        let index = editor.document_index(self.id)?;
        let tab = &editor.tabs[index];
        (self.mode == editor.prefs.file_watch_mode
            && self.mode != Mode::Off
            && (self.mode == Mode::All || index == editor.current)
            && tab.doc.path() == Some(self.path.as_path())
            && tab.doc.revision() == self.revision
            && tab.doc.encoding() == self.encoding
            && tab.dirty() == self.dirty
            && tab.doc.disk_fingerprint() == self.saved
            && tab.doc.disk_marker() == Some(&self.disk))
        .then_some(index)
    }
}

pub struct Notice {
    token: Token,
    mark: DiskMarker,
    fingerprint: [u8; 32],
}
impl Notice {
    pub fn path(&self) -> &Path {
        &self.token.path
    }
    pub fn dirty(&self) -> bool {
        self.token.dirty
    }
}

struct Readout {
    notice: Notice,
    doc: Option<Document>,
}
enum Outcome {
    Observed(Option<Readout>),
    Accepted(Option<Readout>),
}

pub struct Watch {
    due: Instant,
    offset: usize,
    mode: Mode,
    ignored: BTreeMap<u64, (PathBuf, DiskMarker)>,
    worker: Option<mpsc::Receiver<Outcome>>,
    pub notice: Option<Notice>,
}
impl Watch {
    pub fn new(now: Instant) -> Self {
        Self {
            due: now + INTERVAL,
            offset: 0,
            mode: Mode::Active,
            ignored: BTreeMap::new(),
            worker: None,
            notice: None,
        }
    }

    fn run(&mut self, task: impl FnOnce() -> Outcome + Send + 'static) {
        let (tx, rx) = mpsc::channel();
        if std::thread::Builder::new()
            .name("notepadcp-file-status".into())
            .spawn(move || {
                let _ = tx.send(task());
            })
            .is_ok()
        {
            self.worker = Some(rx);
        }
    }
}

fn examine(token: Token, confirmed: Option<&Notice>) -> Option<Readout> {
    if !notepadcp_platform::safe_watch_file(&token.path) || !local_watch_volume(&token.path) {
        return None;
    }
    let mark = DiskMarker::probe(&token.path)?;
    if let Some(expected) = confirmed {
        if mark != expected.mark {
            return None;
        }
    } else if mark == token.disk || token.ignored.as_ref() == Some(&mark) {
        return None;
    }
    let doc = Document::read_watch_file(&token.path, token.encoding, &mark, MAX_READ).ok()?;
    if !notepadcp_platform::safe_watch_file(&token.path)
        || DiskMarker::probe(&token.path) != Some(mark.clone())
    {
        return None;
    }
    let fingerprint = doc.disk_fingerprint()?;
    if confirmed.is_some_and(|p| p.fingerprint != fingerprint) {
        return None;
    }
    let same = token.saved == Some(fingerprint);
    Some(Readout {
        notice: Notice {
            token,
            mark,
            fingerprint,
        },
        doc: (!same).then_some(doc),
    })
}

impl Editor {
    fn file_watch_idle(&self) -> bool {
        self.modal == Modal::None
            && self.picker.is_none()
            && self.flow == Flow::Idle
            && !self.closing
            && !self.close_request
    }

    pub fn poll_file_status(&mut self, now: Instant) -> Option<Duration> {
        let mode = self.prefs.file_watch_mode;
        if self.file_watch.mode != mode {
            self.file_watch.mode = mode;
            self.file_watch.due = now + INTERVAL;
            self.file_watch.ignored.clear();
        }
        if !self.file_watch_idle() {
            // User input or a picker outcome will produce a fresh frame when
            // the transaction ends. Do not wake repeatedly behind the modal.
            return None;
        }
        if let Some(receiver) = &self.file_watch.worker {
            match receiver.try_recv() {
                Ok(outcome) => {
                    self.file_watch.worker = None;
                    if mode != Mode::Off {
                        self.file_watch_outcome(outcome);
                    }
                    if !self.file_watch_idle() {
                        return None;
                    }
                }
                Err(mpsc::TryRecvError::Disconnected) => self.file_watch.worker = None,
                Err(mpsc::TryRecvError::Empty) => return (mode != Mode::Off).then_some(BUSY),
            }
        }
        if mode == Mode::Off {
            return None;
        }
        if now < self.file_watch.due {
            return Some(self.file_watch.due.saturating_duration_since(now));
        }
        self.file_watch.due = now + INTERVAL;
        self.file_watch
            .ignored
            .retain(|id, _| self.tabs.iter().any(|tab| tab.id == *id));
        let scope = match mode {
            Mode::Active => vec![self.current],
            Mode::All => {
                let start = self.file_watch.offset % self.tabs.len();
                let n = self.tabs.len().min(BATCH);
                self.file_watch.offset = (start + n) % self.tabs.len();
                (0..n).map(|i| (start + i) % self.tabs.len()).collect()
            }
            Mode::Off => unreachable!(),
        };
        let tokens: Vec<_> = scope
            .into_iter()
            .filter_map(|index| {
                let tab = &self.tabs[index];
                let ignored = self
                    .file_watch
                    .ignored
                    .get(&tab.id)
                    .filter(|(path, _)| tab.doc.path() == Some(path.as_path()))
                    .map(|(_, mark)| mark.clone());
                Token::from_tab(tab, mode, ignored)
            })
            .collect();
        if !tokens.is_empty() {
            self.file_watch
                .run(move || Outcome::Observed(tokens.into_iter().find_map(|t| examine(t, None))));
            return Some(BUSY);
        }
        Some(INTERVAL)
    }

    fn file_watch_outcome(&mut self, outcome: Outcome) {
        let readout = match outcome {
            Outcome::Observed(None) => return,
            Outcome::Accepted(None) => {
                self.notify(self.tr(
                    "磁盘文件已再次变化或不可读，未重新载入",
                    "File changed again or is no longer readable. Not reloaded.",
                ));
                return;
            }
            Outcome::Observed(Some(readout)) => (false, readout),
            Outcome::Accepted(Some(readout)) => (true, readout),
        };
        let (accepted, Readout { notice, doc }) = readout;
        let Some(index) = notice.token.matches(self) else {
            if accepted {
                self.notify(self.tr(
                    "文档已变化，未重新载入",
                    "The document changed. Not reloaded.",
                ));
            }
            return;
        };
        let Some(doc) = doc else {
            self.tabs[index]
                .doc
                .acknowledge_disk_marker(notice.mark, notice.token.saved);
            return;
        };
        if accepted || (!notice.dirty() && self.prefs.file_watch_silent) {
            self.reload_observed(index, doc, self.prefs.file_watch_tail);
        } else {
            self.file_watch.notice = Some(notice);
            self.prompt(Modal::ConfirmExternalReload);
        }
    }

    pub fn keep_file_status(&mut self) {
        if let Some(notice) = self.file_watch.notice.take() {
            self.file_watch
                .ignored
                .insert(notice.token.id, (notice.token.path, notice.mark));
        }
    }

    pub fn accept_file_status(&mut self) {
        let Some(notice) = self.file_watch.notice.take() else {
            return;
        };
        if !self.file_watch_idle() || notice.token.matches(self).is_none() {
            self.notify(self.tr(
                "文档已变化，未重新载入",
                "The document changed. Not reloaded.",
            ));
            return;
        }
        self.file_watch
            .run(move || Outcome::Accepted(examine(notice.token.clone(), Some(&notice))));
    }
}
