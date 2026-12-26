//! UI coordination for explicit, authenticated Windows updates.
use crate::app::{Editor, Modal};
use cpui::Ui;
use std::path::Path;

#[cfg(any(test, all(windows, target_arch = "x86_64")))]
mod transaction;
#[cfg(all(windows, target_arch = "x86_64"))]
mod windows;

pub const SUPPORTED: bool = cfg!(all(windows, target_arch = "x86_64"));

#[derive(Clone, Copy)]
pub enum Action {
    Check,
    #[cfg(all(windows, target_arch = "x86_64"))]
    Download,
    #[cfg(all(windows, target_arch = "x86_64"))]
    CancelDownload,
    #[cfg(all(windows, target_arch = "x86_64"))]
    ShowDownload,
    #[cfg(all(windows, target_arch = "x86_64"))]
    ConfirmInstall,
}

pub struct Updates {
    #[cfg(all(windows, target_arch = "x86_64"))]
    client: windows::Client,
}
impl Updates {
    pub fn new(_dir: &Path) -> Self {
        Self {
            #[cfg(all(windows, target_arch = "x86_64"))]
            client: windows::Client::new(_dir),
        }
    }

    #[cfg(all(test, windows, target_arch = "x86_64"))]
    pub(crate) fn use_fixture(&mut self) {
        self.client.use_fixture();
    }

    #[cfg(all(test, windows, target_arch = "x86_64"))]
    pub(crate) fn transfer_fixture(&mut self) -> impl FnOnce() + use<> {
        self.client.transfer_fixture()
    }

    #[cfg(all(test, windows, target_arch = "x86_64"))]
    pub(crate) fn report_fixture(&self, progress: notepadcp_updater::StageProgress) {
        self.client.report_fixture(progress);
    }

    pub fn cancel_install(&mut self) {
        #[cfg(all(windows, target_arch = "x86_64"))]
        self.client.cancel_install();
    }
}

impl Editor {
    pub fn tick_updates(&mut self, _ui: &mut Ui<'_>) {
        #[cfg(all(windows, target_arch = "x86_64"))]
        if let Some(delay) = self
            .updates
            .client
            .tick(self.prefs.auto_updates && !self.no_session)
        {
            _ui.request_repaint_after(delay);
        }
    }

    pub fn update_panel(&self, _ui: &mut Ui<'_>) -> Option<Action> {
        #[cfg(all(windows, target_arch = "x86_64"))]
        return self.updates.client.panel(_ui, self.prefs.english);

        #[cfg(not(all(windows, target_arch = "x86_64")))]
        {
            _ui.text(self.tr(
                "应用内更新目前仅支持 Windows x64。",
                "In-app updates currently support Windows x64 only.",
            ))
            .text_sm()
            .muted();
            None
        }
    }

    pub fn update_banner(&mut self, _ui: &mut Ui<'_>) {
        #[cfg(all(windows, target_arch = "x86_64"))]
        {
            if !self.prefs.auto_updates || self.no_session || self.modal != Modal::None {
                return;
            }
            let Some(version) = self.updates.client.available_version() else {
                return;
            };
            if self.prefs.ignored_update == version {
                return;
            }
            let tr = |zh, en| if self.prefs.english { en } else { zh };
            let (view, later) = _ui
                .row()
                .w_fill()
                .items_center()
                .gap(8)
                .p(5)
                .children(|ui| {
                    ui.text(format!("{} {version}", tr("新版本", "Update available:")))
                        .font_medium()
                        .text_sm();
                    let view = ui
                        .button(tr("查看更新", "View update"))
                        .small()
                        .outline()
                        .clicked();
                    let later = ui.button(tr("稍后", "Later")).small().ghost().clicked();
                    (view, later)
                });
            if view {
                self.prompt(Modal::About);
            }
            if later {
                self.prefs.ignored_update = version;
                self.changed_settings = true;
            }
        }
    }

    pub fn update_action(&mut self, ui: &mut Ui<'_>, action: Action) {
        match action {
            Action::Check => {
                #[cfg(all(windows, target_arch = "x86_64"))]
                self.updates.client.check();
                self.prompt(Modal::About);
                ui.request_repaint();
            }
            #[cfg(all(windows, target_arch = "x86_64"))]
            Action::Download => {
                self.updates.client.download();
                ui.request_repaint();
            }
            #[cfg(all(windows, target_arch = "x86_64"))]
            Action::CancelDownload => {
                self.updates.client.cancel_download();
                ui.request_repaint();
            }
            #[cfg(all(windows, target_arch = "x86_64"))]
            Action::ShowDownload => {
                self.updates.client.show_download();
                ui.request_repaint();
            }
            #[cfg(all(windows, target_arch = "x86_64"))]
            Action::ConfirmInstall => self.prompt(Modal::ConfirmUpdate),
        }
    }

    pub fn request_update_exit(&mut self, _ui: &mut Ui<'_>) {
        #[cfg(all(windows, target_arch = "x86_64"))]
        if self.flow == crate::files::Flow::Idle
            && self.picker.is_none()
            && self.updates.client.arm_install()
        {
            self.exit(_ui);
        }
    }

    /// Called only after the normal close transaction has settled every dirty tab.
    /// A failed verification or spawn leaves the editor and document snapshots open.
    pub fn finish_update_exit(&mut self, _settings_saved: bool) -> bool {
        #[cfg(all(windows, target_arch = "x86_64"))]
        if !self.updates.client.finish_install(_settings_saved) {
            self.prompt(Modal::About);
            return false;
        }
        true
    }

    pub fn update_install_confirmable(&self) -> bool {
        #[cfg(all(windows, target_arch = "x86_64"))]
        return self.updates.client.install_confirmable();

        #[cfg(not(all(windows, target_arch = "x86_64")))]
        false
    }
}
