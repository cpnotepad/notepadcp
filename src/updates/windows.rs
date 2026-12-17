//! Windows UI state machine. Network work never runs on the CPUI frame thread.
use super::{
    Action,
    transaction::{Approved, Download, Storage, check_in, read_small, stage_in},
};
use cpui::Ui;
use notepadcp_updater::{ArtifactKind, Check, Error, HttpsTransport, UpdateChannel, Version};
use std::{
    fs::OpenOptions,
    os::windows::fs::OpenOptionsExt,
    path::{Path, PathBuf},
    process::Command,
    sync::{Arc, mpsc},
    time::{Duration, Instant},
};

const STARTUP: Duration = Duration::from_secs(8);
const INTERVAL: Duration = Duration::from_secs(24 * 60 * 60);
const RETRY: Duration = Duration::from_secs(10 * 60);
const PENDING: Duration = Duration::from_millis(140);
const INSTALLER_MARKER: &str = "NotepadCP-Installer-v1";
// FILE_SHARE_READ from winbase.h; no raw handles or unsafe code.
const FILE_SHARE_READ: u32 = 0x01;

fn installer_marker(path: &Path, version: &str) -> bool {
    let Ok(bytes) = read_small(&path.join(".notepadcp-package"), 96) else {
        return false;
    };
    let marker = std::str::from_utf8(&bytes)
        .unwrap_or_default()
        .trim_end_matches(['\n', '\r']);
    marker == INSTALLER_MARKER || marker.strip_prefix("NotepadCP ") == Some(version)
}

fn package_kind() -> ArtifactKind {
    // A copied marker outside per-user setup location does not turn a portable
    // app into an installer. The installer additionally validates its HKCU receipt.
    let Some(home) = std::env::var_os("LOCALAPPDATA") else {
        return ArtifactKind::Portable;
    };
    let expected = PathBuf::from(home).join(r"Programs\NotepadCP\NotepadCP.exe");
    if !expected.is_absolute() {
        return ArtifactKind::Portable;
    }
    let canonical = std::env::current_exe().and_then(|p| p.canonicalize()).ok();
    match (canonical, expected.canonicalize()) {
        (Some(active), Ok(installed))
            if active == installed
                && installed
                    .parent()
                    .is_some_and(|parent| installer_marker(parent, env!("CARGO_PKG_VERSION"))) =>
        {
            ArtifactKind::Installer
        }
        _ => ArtifactKind::Portable,
    }
}

enum Outcome {
    Checked(Result<Box<Check>, Error>),
    Staged(Result<Download, Error>),
}

struct Job {
    receiver: mpsc::Receiver<Outcome>,
    download: bool,
}

#[derive(Clone, Copy)]
enum Problem {
    Check,
    Download,
    Open,
    Install,
}

pub(super) struct Client {
    config: Result<Option<Arc<UpdateChannel>>, Error>,
    dir: PathBuf,
    kind: ArtifactKind,
    due: Instant,
    job: Option<Job>,
    approved: Option<Approved>,
    prepared: Option<Download>,
    latest: bool,
    problem: Option<Problem>,
    install: bool,
}
impl Client {
    #[cfg(test)]
    pub(super) fn use_fixture(&mut self) {
        let (channel, approved, prepared) = super::transaction::tests::installer_fixture(&self.dir);
        self.config = Ok(Some(channel));
        self.approved = Some(approved);
        self.prepared = Some(prepared);
        self.kind = ArtifactKind::Installer;
        self.problem = None;
    }

    pub fn new(dir: &Path) -> Self {
        let config = UpdateChannel::from_config(
            option_env!("NOTEPADCP_UPDATE_FEED_URL").unwrap_or(""),
            option_env!("NOTEPADCP_UPDATE_ARTIFACT_ORIGIN").unwrap_or(""),
            option_env!("NOTEPADCP_UPDATE_PUBLIC_KEY").unwrap_or(""),
        )
        .map(|channel| channel.map(Arc::new));
        Self {
            config,
            dir: dir.to_owned(),
            kind: package_kind(),
            due: Instant::now() + STARTUP,
            job: None,
            approved: None,
            prepared: None,
            latest: false,
            problem: None,
            install: false,
        }
    }

    fn spawn(&mut self, download: bool, run: impl FnOnce() -> Outcome + Send + 'static) {
        let (sender, receiver) = mpsc::channel();
        match std::thread::Builder::new()
            .name("notepadcp-update".into())
            .spawn(move || {
                let _ = sender.send(run());
            }) {
            Ok(_) => self.job = Some(Job { receiver, download }),
            Err(_) => {
                self.problem = Some(if download {
                    Problem::Download
                } else {
                    Problem::Check
                });
                self.due = Instant::now() + RETRY;
            }
        }
    }

    pub fn check(&mut self) {
        if self.job.is_some() || self.install {
            return;
        }
        let Ok(Some(channel)) = &self.config else {
            return;
        };
        let channel = Arc::clone(channel);
        let dir = self.dir.clone();
        self.latest = false;
        self.problem = None;
        self.approved = None;
        self.prepared = None;
        self.spawn(false, move || {
            let current = Version::parse(env!("CARGO_PKG_VERSION")).expect("Cargo package version");
            Outcome::Checked(
                check_in(&dir, &channel, &HttpsTransport::default(), &current).map(Box::new),
            )
        });
    }

    pub fn download(&mut self) {
        if self.job.is_some() || self.install || self.prepared.is_some() {
            return;
        }
        let (Ok(Some(channel)), Some(approved)) = (&self.config, &self.approved) else {
            return;
        };
        self.problem = None;
        let channel = Arc::clone(channel);
        let approved = approved.clone();
        let dir = self.dir.clone();
        let kind = self.kind;
        self.spawn(true, move || {
            Outcome::Staged(stage_in(
                &dir,
                &channel,
                &HttpsTransport::default(),
                &approved,
                kind,
            ))
        });
    }

    pub fn tick(&mut self, automatic: bool) -> Option<Duration> {
        if let Some(job) = &self.job {
            let download = job.download;
            let result = match job.receiver.try_recv() {
                Ok(outcome) => outcome,
                Err(mpsc::TryRecvError::Empty) => return Some(PENDING),
                Err(mpsc::TryRecvError::Disconnected) if download => {
                    Outcome::Staged(Err(Error::Invalid("update worker stopped")))
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    Outcome::Checked(Err(Error::Invalid("update worker stopped")))
                }
            };
            self.job = None;
            match result {
                Outcome::Checked(Ok(checked)) => {
                    let Check { checkpoint, offer } = *checked;
                    self.approved = offer.map(|offer| Approved {
                        offer: Arc::new(offer),
                        checkpoint,
                    });
                    self.latest = self.approved.is_none();
                    self.due = Instant::now() + INTERVAL;
                }
                Outcome::Checked(Err(_)) => {
                    self.problem = Some(Problem::Check);
                    self.due = Instant::now() + RETRY;
                }
                Outcome::Staged(Ok(download)) => self.prepared = Some(download),
                Outcome::Staged(Err(_)) => self.problem = Some(Problem::Download),
            }
        }
        if !automatic || self.install || !matches!(self.config, Ok(Some(_))) {
            return None;
        }
        let now = Instant::now();
        if self.due <= now {
            self.check();
            return Some(PENDING);
        }
        Some(self.due.saturating_duration_since(now))
    }

    pub fn available_version(&self) -> Option<String> {
        self.approved
            .as_ref()
            .map(|a| a.offer.version().to_string())
    }

    pub fn show_download(&mut self) {
        if self.kind != ArtifactKind::Portable {
            return;
        }
        if self.open_or_install(false).is_err() {
            self.problem = Some(Problem::Open);
        }
    }

    pub fn install_confirmable(&self) -> bool {
        self.kind == ArtifactKind::Installer
            && self.prepared.is_some()
            && self.job.is_none()
            && !self.install
    }

    pub fn arm_install(&mut self) -> bool {
        self.install = self.install_confirmable();
        self.install
    }

    pub fn cancel_install(&mut self) {
        self.install = false;
    }

    pub fn finish_install(&mut self, settings_saved: bool) -> bool {
        if !std::mem::take(&mut self.install) {
            return true;
        }
        if !settings_saved {
            self.problem = Some(Problem::Install);
            return false;
        }
        match self.open_or_install(true) {
            Ok(()) => true,
            Err(_) => {
                self.problem = Some(Problem::Install);
                false
            }
        }
    }

    fn open_or_install(&mut self, installing: bool) -> Result<(), Error> {
        if (self.kind == ArtifactKind::Installer) != installing
            || (installing && package_kind() != ArtifactKind::Installer)
        {
            return Err(Error::Invalid("wrong update package action"));
        }
        let (Ok(Some(channel)), Some(approved), Some(download)) =
            (&self.config, &self.approved, &mut self.prepared)
        else {
            return Err(Error::Invalid("no verified update download"));
        };
        let store = Storage::lock(&self.dir, channel)?;
        let path = &download.file;
        let stage = path
            .parent()
            .ok_or(Error::Invalid("missing update folder"))?;
        // Deny write/delete sharing for the exact file until launch succeeds.
        // The user-owned staging directory and signed content are both checked.
        let _file = OpenOptions::new()
            .read(true)
            .share_mode(FILE_SHARE_READ)
            .open(path)?;
        download.verify(&store, channel, approved, self.kind)?;
        if installing {
            Command::new(path)
                .current_dir(stage)
                .arg(format!("/WAITPID={}", std::process::id()))
                .spawn()?;
        } else {
            let root =
                std::env::var_os("SystemRoot").ok_or(Error::Invalid("missing Windows folder"))?;
            let explorer = PathBuf::from(root).join("explorer.exe");
            if !explorer.is_absolute() {
                return Err(Error::Invalid("invalid Windows folder"));
            }
            Command::new(explorer).arg(stage).spawn()?;
        }
        download.keep();
        self.problem = None;
        Ok(())
    }

    pub fn panel(&self, ui: &mut Ui<'_>, english: bool) -> Option<Action> {
        let t = |zh: &'static str, en: &'static str| if english { en } else { zh };
        ui.separator();
        ui.text(t("软件更新", "Software update")).font_semibold();
        match &self.config {
            Ok(None) => {
                ui.text(t(
                    "这个版本尚未配置可信更新源，不会联网检查。",
                    "This build has no trusted update source. It does not check over the network.",
                ))
                .muted()
                .text_sm();
                return None;
            }
            Err(_) => {
                ui.text(t(
                    "更新源配置无效，未连接。",
                    "Invalid update configuration. No connection was made.",
                ))
                .muted()
                .text_sm();
                return None;
            }
            Ok(Some(_)) => {}
        }
        if let Some(job) = &self.job {
            ui.text(if job.download {
                t("正在下载并验证…", "Downloading and verifying…")
            } else {
                t("正在检查并验证更新…", "Checking and verifying updates…")
            })
            .muted()
            .text_sm();
            return None;
        }
        if let Some(problem) = self.problem {
            let message = match problem {
                Problem::Check => t(
                    "无法验证更新。请检查网络、系统时间和更新源后重试。编辑不受影响。",
                    "Couldn't verify updates. Check the connection, system clock, or update source and retry. Editing is unaffected.",
                ),
                Problem::Download => t(
                    "下载或验证失败，未替换任何文件。可重新检查后重试。",
                    "Download or verification failed. No installed files changed. Check again to retry.",
                ),
                Problem::Open => t(
                    "无法打开已验证的下载目录。请重新检查。",
                    "Couldn't open the verified download folder. Check again.",
                ),
                Problem::Install => t(
                    "无法验证或启动安装程序。编辑器未退出，现有程序未被替换。",
                    "Couldn't verify or start setup. The editor is still open and no installed files were replaced.",
                ),
            };
            ui.text(message).text_sm();
        }
        if let Some(approved) = &self.approved {
            let hint = match self.kind {
                ArtifactKind::Installer => t("Windows x64 安装版", "Windows x64 installer"),
                ArtifactKind::Portable => t("Windows x64 便携版", "Windows x64 portable"),
            };
            ui.text(format!(
                "{} {} · {hint} · {:.1} MiB",
                t("新版本", "Version"),
                approved.offer.version(),
                approved.offer.artifact(self.kind).size() as f64 / 1_048_576.0
            ))
            .text_sm()
            .muted();
            let (action, label) = if self.prepared.is_some() {
                ui.text(t(
                    "已验证签名和文件完整性。",
                    "Signature and download verified.",
                ))
                .text_sm()
                .muted();
                if self.kind == ArtifactKind::Installer {
                    (
                        Action::ConfirmInstall,
                        t("安装并退出…", "Install and Quit…"),
                    )
                } else {
                    ui.text(t(
                        "可解压到新文件夹，旧版本不会被覆盖。",
                        "Extract into a new folder. The existing version isn't overwritten.",
                    ))
                    .text_sm()
                    .muted();
                    (
                        Action::ShowDownload,
                        t("打开下载目录", "Open Download Folder"),
                    )
                }
            } else {
                (Action::Download, t("下载更新", "Download Update"))
            };
            return ui.row().w_fill().gap(6).children(|ui| {
                if ui.button(label).primary().small().clicked() {
                    Some(action)
                } else if ui
                    .button(t("重新检查", "Check Again"))
                    .outline()
                    .small()
                    .clicked()
                {
                    Some(Action::Check)
                } else {
                    None
                }
            });
        }
        if self.latest {
            ui.text(t("你已使用最新版本。", "You're up to date."))
                .text_sm()
                .muted();
        }
        ui.button(t("检查更新", "Check for Updates"))
            .outline()
            .small()
            .clicked()
            .then_some(Action::Check)
    }
}
