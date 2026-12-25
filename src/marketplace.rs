//! User-initiated plugin market requests; network work is off the UI thread.
use crate::app::{Editor, Modal};
use cpui::Ui;
use notepadcp_plugins::{
    PluginInfo, PluginManager,
    market::{self, Catalog, Entry, Incompatibility},
};
use std::{
    sync::mpsc::{self, Receiver, TryRecvError},
    time::Duration,
};

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum Tab {
    #[default]
    Available,
    Installed,
    Incompatible,
}

#[derive(Clone)]
pub struct Row {
    pub entry: Option<Entry>,
    pub installed: Option<PluginInfo>,
}
impl Row {
    pub fn id(&self) -> &str {
        self.installed
            .as_ref()
            .map(|x| x.id.as_str())
            .or_else(|| self.entry.as_ref().map(|x| x.id.as_str()))
            .unwrap_or("")
    }
    pub fn name(&self) -> &str {
        self.installed
            .as_ref()
            .map(|x| x.name.as_str())
            .or_else(|| self.entry.as_ref().map(|x| x.name.as_str()))
            .unwrap_or("")
    }
    pub fn version(&self) -> &str {
        self.installed
            .as_ref()
            .map(|x| x.version.as_str())
            .or_else(|| self.entry.as_ref().map(|x| x.version.as_str()))
            .unwrap_or("")
    }
    pub fn compatibility(&self) -> Result<(), Incompatibility> {
        self.entry.as_ref().map_or(Ok(()), |e| {
            e.compatibility(env!("CARGO_PKG_VERSION"), &market::platform())
        })
    }
    pub fn update(&self) -> bool {
        self.installed
            .as_ref()
            .zip(self.entry.as_ref())
            .is_some_and(|(p, e)| {
                !p.builtin && self.compatibility().is_ok() && e.newer_than(&p.version)
            })
    }
    /// A bundled plugin is trusted by its embedded bytes. An installed local
    /// manifest may claim the same ID/name, but receives the badge only if
    /// its exact bytes match the reviewed first-party artifact pinned in this build
    /// or the reviewed owner-controlled registry artifact.
    pub fn verified_publisher(&self) -> bool {
        if self
            .installed
            .as_ref()
            .is_some_and(|p| p.reviewed_first_party)
        {
            return true;
        }
        self.entry.as_ref().is_some_and(|e| {
            e.official
                && e.status == market::Status::Active
                && self
                    .installed
                    .as_ref()
                    .is_none_or(|p| p.version == e.version && p.sha256 == e.sha256)
        })
    }
    pub fn matches(&self, needle: &str) -> bool {
        [
            self.id(),
            self.name(),
            self.version(),
            self.entry.as_ref().map_or("", |e| e.owner.as_str()),
            self.entry.as_ref().map_or("", |e| e.description.as_str()),
        ]
        .iter()
        .any(|s| s.to_lowercase().contains(needle))
    }
}

#[cfg(not(test))]
use std::time::Instant;

enum Work {
    #[cfg(not(test))]
    Catalog(Catalog),
    Download(Entry, Vec<u8>),
}
pub struct Market {
    pub catalog: Option<Catalog>,
    pub tab: Tab,
    pub search: String,
    pub selected: Option<String>,
    pub error: Option<String>,
    pub operation_notice: Option<(bool, String)>,
    download_job: bool,
    job: Option<Receiver<Result<Work, String>>>,
    attempted: bool,
    #[cfg(not(test))]
    last_success: Option<Instant>,
    #[cfg(test)]
    pub fixtures: std::collections::BTreeMap<String, Vec<u8>>,
}
impl Default for Market {
    fn default() -> Self {
        Self {
            catalog: None,
            tab: Tab::Available,
            search: String::new(),
            selected: None,
            error: None,
            operation_notice: None,
            download_job: false,
            job: None,
            attempted: false,
            #[cfg(not(test))]
            last_success: None,
            #[cfg(test)]
            fixtures: Default::default(),
        }
    }
}
impl Market {
    pub fn busy(&self) -> bool {
        self.job.is_some()
    }
    pub fn ready(&self) -> bool {
        self.catalog.is_some() && self.error.is_none() && !self.busy() && self.fresh()
    }
    pub fn fresh(&self) -> bool {
        #[cfg(test)]
        {
            self.catalog.is_some()
        }
        #[cfg(not(test))]
        {
            self.last_success
                .is_some_and(|at| at.elapsed() < Duration::from_secs(300))
        }
    }
    pub fn ensure(&mut self) {
        if !self.busy() && (!self.attempted || (self.error.is_none() && !self.fresh())) {
            self.refresh();
        }
    }
    pub fn refresh(&mut self) {
        if self.busy() {
            return;
        }
        self.attempted = true;
        self.download_job = false;
        self.error = None;
        // Headless UI tests inject a catalogue; they never use the Internet.
        #[cfg(test)]
        {
            if self.catalog.is_none() {
                self.catalog = Some(Catalog::default());
            }
        }
        #[cfg(not(test))]
        self.start(|| {
            market::catalog(&market::Https::default())
                .map(Work::Catalog)
                .map_err(|e| e.to_string())
        });
    }
    pub fn download(&mut self, entry: Entry) {
        if !self.ready() {
            return;
        }
        self.operation_notice = None;
        self.download_job = true;
        #[cfg(test)]
        {
            let (tx, rx) = mpsc::channel();
            let result = self
                .fixtures
                .get(&entry.id)
                .cloned()
                .ok_or_else(|| "No test fixture".to_owned())
                .and_then(|bytes| {
                    entry
                        .verify_bytes(&bytes)
                        .map(|_| Work::Download(entry, bytes))
                        .map_err(|e| e.to_string())
                });
            let _ = tx.send(result);
            self.job = Some(rx);
        }
        #[cfg(not(test))]
        self.start(move || {
            market::download(&market::Https::default(), &entry)
                .map(|b| Work::Download(entry, b))
                .map_err(|e| e.to_string())
        });
    }
    pub fn cancel(&mut self) {
        if self.job.take().is_some() && self.catalog.is_none() {
            self.attempted = false;
        }
    }
    #[cfg(not(test))]
    fn start(&mut self, work: impl FnOnce() -> Result<Work, String> + Send + 'static) {
        let (tx, rx) = mpsc::channel();
        match std::thread::Builder::new()
            .name("plugin-market".into())
            .spawn(move || {
                let _ = tx.send(work());
            }) {
            Ok(_) => self.job = Some(rx),
            Err(_) if self.download_job => {
                self.operation_notice = Some((false, "Could not start the plugin download".into()))
            }
            Err(_) => self.error = Some("Could not start the plugin request".into()),
        }
    }
    pub fn rows(&self, plugins: &PluginManager) -> [Vec<Row>; 3] {
        let installed = plugins.plugins().collect::<Vec<_>>();
        let entries = self
            .catalog
            .as_ref()
            .map_or(&[][..], |c| c.plugins.as_slice());
        let mut groups: [Vec<Row>; 3] = [vec![], vec![], vec![]];
        for info in &installed {
            groups[1].push(Row {
                installed: Some(info.clone()),
                entry: (!info.builtin)
                    .then(|| entries.iter().find(|e| e.id == info.id).cloned())
                    .flatten(),
            });
        }
        for e in entries {
            if installed.iter().any(|p| p.id == e.id) {
                continue;
            }
            let row = Row {
                installed: None,
                entry: Some(e.clone()),
            };
            let index = if row.compatibility().is_ok() { 0 } else { 2 };
            groups[index].push(row);
        }
        for group in &mut groups {
            group.sort_by(|a, b| {
                a.name()
                    .to_lowercase()
                    .cmp(&b.name().to_lowercase())
                    .then(a.id().cmp(b.id()))
            });
        }
        groups
    }
    pub fn select_installed(&mut self, id: String) {
        self.tab = Tab::Installed;
        self.search.clear();
        self.selected = Some(id);
    }
}

impl Editor {
    pub fn tick_market(&mut self, ui: &mut Ui<'_>) {
        if self.modal != Modal::Plugins {
            return;
        }
        let Some(job) = self.market.job.as_ref() else {
            return;
        };
        let result = match job.try_recv() {
            Ok(value) => value,
            Err(TryRecvError::Empty) => {
                ui.request_repaint_after(Duration::from_millis(60));
                return;
            }
            Err(TryRecvError::Disconnected) => Err("Plugin request interrupted".into()),
        };
        self.market.job = None;
        match result {
            #[cfg(not(test))]
            Ok(Work::Catalog(catalog)) => {
                self.market.catalog = Some(catalog);
                self.market.last_success = Some(Instant::now());
                self.market.error = None;
            }
            Ok(Work::Download(entry, bytes)) => {
                if !self.dir.is_absolute() {
                    self.market.operation_notice = Some((
                        false,
                        self.tr(
                            "配置目录不可用",
                            "No absolute configuration directory is available",
                        )
                        .into(),
                    ));
                    return;
                }
                match self.plugins.prepare_market(
                    &entry,
                    bytes,
                    env!("CARGO_PKG_VERSION"),
                    &market::platform(),
                ) {
                    Ok(prepared) => {
                        self.plugin_review = Some(crate::extensions::Review::Market(
                            Box::new(prepared),
                            Box::new(entry),
                        ));
                        ui.close_dialog("notepadcp.active-dialog");
                        self.prompt(Modal::ReviewPlugin);
                    }
                    Err(e) => self.market.operation_notice = Some((false, e.to_string())),
                }
            }
            Err(e) if self.market.download_job => self.market.operation_notice = Some((false, e)),
            Err(e) => self.market.error = Some(e),
        }
        ui.request_repaint();
    }
}
