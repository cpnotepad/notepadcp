// SPDX-License-Identifier: MIT
//! Write-only native Wayland clipboard via compositor-advertised ext-data-control
//! or the older wlroots protocol. No clipboard content is read; incoming
//! offers are simply destroyed. One data source retains all requested formats
//! until cancellation or process exit.
use std::{
    fs::File,
    io::{self, Write},
    os::{
        fd::{AsRawFd, OwnedFd},
        unix::net::UnixStream,
    },
    path::PathBuf,
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc, Arc,
    },
    time::{Duration, Instant},
};
use wayland_client::{
    delegate_noop, event_created_child,
    globals::{registry_queue_init, GlobalListContents},
    protocol::{wl_registry, wl_seat},
    Connection, Dispatch, QueueHandle,
};
use wayland_protocols::ext::data_control::v1::client::{
    ext_data_control_device_v1 as ext_device, ext_data_control_manager_v1 as ext_manager,
    ext_data_control_offer_v1 as ext_offer, ext_data_control_source_v1 as ext_source,
};
use wayland_protocols_wlr::data_control::v1::client::{
    zwlr_data_control_device_v1 as wlr_device, zwlr_data_control_manager_v1 as wlr_manager,
    zwlr_data_control_offer_v1 as wlr_offer, zwlr_data_control_source_v1 as wlr_source,
};

#[derive(Debug)]
pub(super) enum Failure {
    Unsupported(String),
    Failed(String),
}
#[derive(Clone)]
struct Formats(Vec<(&'static str, Arc<[u8]>)>);
impl Formats {
    fn new(plain: &str, html: Option<&str>, rtf: Option<&str>) -> Self {
        let plain: Arc<[u8]> = Arc::from(plain.as_bytes());
        let mut formats = vec![
            ("text/plain;charset=utf-8", plain.clone()),
            ("text/plain", plain.clone()),
            ("UTF8_STRING", plain),
        ];
        if let Some(html) = html {
            formats.push(("text/html", Arc::from(html.as_bytes())));
        }
        if let Some(rtf) = rtf {
            let rtf: Arc<[u8]> = Arc::from(rtf.as_bytes());
            formats.push(("text/rtf", rtf.clone()));
            formats.push(("application/rtf", rtf));
        }
        Self(formats)
    }
    fn names(&self) -> impl Iterator<Item = &'static str> + '_ {
        self.0.iter().map(|(name, _)| *name)
    }
    fn get(&self, mime: &str) -> Option<&[u8]> {
        self.0
            .iter()
            .find(|(name, _)| *name == mime)
            .map(|(_, bytes)| bytes.as_ref())
    }
}
struct State {
    formats: Option<Formats>,
}
impl State {
    fn cancelled(&mut self) {
        self.formats = None;
    }
    fn send(&self, mime: &str, fd: OwnedFd) {
        if let Some(bytes) = self.formats.as_ref().and_then(|f| f.get(mime)) {
            // No unconstrained worker creation; a stalled consumer holds up the
            // clipboard event loop for at most this bounded transfer timeout.
            let _ = write_fd(fd, bytes, Duration::from_secs(2));
        }
    }
}
fn write_fd(fd: OwnedFd, mut bytes: &[u8], timeout: Duration) -> io::Result<()> {
    let mut file = File::from(fd);
    let raw = file.as_raw_fd();
    // The compositor supplies this write-only descriptor to deliver exactly
    // one requested MIME type. Never read from or retain it.
    let flags = unsafe { libc::fcntl(raw, libc::F_GETFL) };
    if flags < 0 || unsafe { libc::fcntl(raw, libc::F_SETFL, flags | libc::O_NONBLOCK) } < 0 {
        return Err(io::Error::last_os_error());
    }
    let until = Instant::now() + timeout;
    while !bytes.is_empty() {
        if Instant::now() >= until {
            return Err(io::ErrorKind::TimedOut.into());
        }
        match file.write(bytes) {
            Ok(0) => return Err(io::ErrorKind::WriteZero.into()),
            Ok(n) => bytes = &bytes[n..],
            Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
            Err(e) if e.kind() == io::ErrorKind::WouldBlock => {
                let remaining = until.saturating_duration_since(Instant::now());
                let mut pollfd = libc::pollfd {
                    fd: raw,
                    events: libc::POLLOUT,
                    revents: 0,
                };
                let n = unsafe {
                    libc::poll(
                        &mut pollfd,
                        1,
                        remaining.as_millis().min(i32::MAX as u128) as i32,
                    )
                };
                if n == 0 {
                    return Err(io::ErrorKind::TimedOut.into());
                }
                if n < 0 && io::Error::last_os_error().kind() != io::ErrorKind::Interrupted {
                    return Err(io::Error::last_os_error());
                }
            }
            Err(e) => return Err(e),
        }
    }
    Ok(())
}

impl Dispatch<wl_registry::WlRegistry, GlobalListContents> for State {
    fn event(
        _: &mut Self,
        _: &wl_registry::WlRegistry,
        _: wl_registry::Event,
        _: &GlobalListContents,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}
delegate_noop!(State: ignore wl_seat::WlSeat);
delegate_noop!(State: ignore ext_manager::ExtDataControlManagerV1);
delegate_noop!(State: ignore wlr_manager::ZwlrDataControlManagerV1);
delegate_noop!(State: ignore ext_offer::ExtDataControlOfferV1);
delegate_noop!(State: ignore wlr_offer::ZwlrDataControlOfferV1);

macro_rules! dispatch_control {
    ($device:ident, $device_type:ident, $source:ident, $source_type:ident, $offer:ident, $offer_type:ident) => {
        impl Dispatch<$device::$device_type, ()> for State {
            fn event(state: &mut Self, proxy: &$device::$device_type, event: $device::Event,
                _: &(), _: &Connection, _: &QueueHandle<Self>) {
                match event {
                    $device::Event::Selection { id } | $device::Event::PrimarySelection { id } => {
                        if let Some(offer) = id { offer.destroy(); }
                    }
                    $device::Event::Finished => { proxy.destroy(); state.cancelled(); }
                    _ => {}
                }
            }
            event_created_child!(State, $device::$device_type, [
                $device::EVT_DATA_OFFER_OPCODE => ($offer::$offer_type, ())
            ]);
        }
        impl Dispatch<$source::$source_type, ()> for State {
            fn event(state: &mut Self, source: &$source::$source_type, event: $source::Event,
                _: &(), _: &Connection, _: &QueueHandle<Self>) {
                match event {
                    $source::Event::Send { mime_type, fd } => state.send(&mime_type, fd),
                    $source::Event::Cancelled => { source.destroy(); state.cancelled(); }
                    _ => {}
                }
            }
        }
    };
}
dispatch_control!(
    ext_device,
    ExtDataControlDeviceV1,
    ext_source,
    ExtDataControlSourceV1,
    ext_offer,
    ExtDataControlOfferV1
);
dispatch_control!(
    wlr_device,
    ZwlrDataControlDeviceV1,
    wlr_source,
    ZwlrDataControlSourceV1,
    wlr_offer,
    ZwlrDataControlOfferV1
);

/// A compositor may restrict even advertised protocols. Report rejection, do
/// not claim success or silently overwrite a second clipboard after rejection.
pub(super) fn copy(plain: &str, html: Option<&str>, rtf: Option<&str>) -> Result<(), Failure> {
    static STARTING: AtomicBool = AtomicBool::new(false);
    if STARTING.swap(true, Ordering::AcqRel) {
        return Err(Failure::Failed(
            "Wayland clipboard startup is still pending".into(),
        ));
    }
    let formats = Formats::new(plain, html, rtf);
    let (tx, rx) = mpsc::sync_channel(1);
    let cancelled = Arc::new(AtomicBool::new(false));
    let abort = cancelled.clone();
    // The connection is created in the owner thread and never shared with UI.
    if let Err(e) = std::thread::Builder::new()
        .name("rich-wayland-clipboard".into())
        .spawn(move || {
            run(formats, &tx, &abort, StartupGuard(Some(&STARTING)));
        })
    {
        STARTING.store(false, Ordering::Release);
        return Err(Failure::Failed(e.to_string()));
    }
    match rx.recv_timeout(Duration::from_secs(3)) {
        Ok(result) => result,
        Err(_) => {
            cancelled.store(true, Ordering::Release);
            Err(Failure::Failed("Wayland clipboard setup timed out".into()))
        }
    }
}

struct StartupGuard(Option<&'static AtomicBool>);
impl StartupGuard {
    fn release(&mut self) {
        if let Some(flag) = self.0.take() {
            flag.store(false, Ordering::Release);
        }
    }
}
impl Drop for StartupGuard {
    fn drop(&mut self) {
        self.release();
    }
}

// Never take ownership of a WAYLAND_SOCKET descriptor inherited by the
// application's existing CPUI connection. Open independent named socket.
fn connect_named() -> Result<Connection, String> {
    let display = std::env::var_os("WAYLAND_DISPLAY").ok_or("No named Wayland socket")?;
    let display = PathBuf::from(display);
    let path = if display.is_absolute() {
        display
    } else {
        let runtime = PathBuf::from(
            std::env::var_os("XDG_RUNTIME_DIR").ok_or("No Wayland runtime directory")?,
        );
        if !runtime.is_absolute() {
            return Err("Invalid Wayland runtime directory".into());
        }
        runtime.join(display)
    };
    let stream = UnixStream::connect(path).map_err(|e| e.to_string())?;
    Connection::from_socket(stream).map_err(|e| e.to_string())
}

fn run(
    formats: Formats,
    ready: &mpsc::SyncSender<Result<(), Failure>>,
    abort: &AtomicBool,
    mut starting: StartupGuard,
) {
    let unsupported = |message: String| {
        let _ = ready.send(Err(Failure::Unsupported(message)));
    };
    let failed = |message: String| {
        let _ = ready.send(Err(Failure::Failed(message)));
    };
    let conn = match connect_named() {
        Ok(c) => c,
        Err(e) => {
            unsupported(format!("Wayland connection unavailable: {e}"));
            return;
        }
    };
    let (globals, mut queue) = match registry_queue_init::<State>(&conn) {
        Ok(r) => r,
        Err(e) => {
            failed(format!("Cannot initialize Wayland clipboard: {e}"));
            return;
        }
    };
    let handle = queue.handle();
    // A headless or multi-seat setup cannot establish the active editor seat
    // from this independent, write-only protocol connection.
    let seats = globals
        .contents()
        .clone_list()
        .iter()
        .filter(|g| g.interface == "wl_seat")
        .count();
    if seats != 1 {
        unsupported("Native rich clipboard needs one Wayland seat".into());
        return;
    }
    let seat: wl_seat::WlSeat = match globals.bind(&handle, 1..=1, ()) {
        Ok(s) => s,
        Err(e) => {
            unsupported(format!("Wayland seat unavailable: {e}"));
            return;
        }
    };
    if abort.load(Ordering::Acquire) {
        return;
    }
    let mut state = State {
        formats: Some(formats),
    };
    // Keep the manager/device/source proxies and connection living on this
    // thread through all clipboard sends.
    // Explicitly retain the owning proxies until the event loop ends.
    enum Owner {
        Ext(
            ext_manager::ExtDataControlManagerV1,
            ext_device::ExtDataControlDeviceV1,
            ext_source::ExtDataControlSourceV1,
        ),
        Wlr(
            wlr_manager::ZwlrDataControlManagerV1,
            wlr_device::ZwlrDataControlDeviceV1,
            wlr_source::ZwlrDataControlSourceV1,
        ),
    }
    let owner = if let Ok(manager) =
        globals.bind::<ext_manager::ExtDataControlManagerV1, _, _>(&handle, 1..=1, ())
    {
        let device = manager.get_data_device(&seat, &handle, ());
        let source = manager.create_data_source(&handle, ());
        for mime in state.formats.as_ref().unwrap().names() {
            source.offer(mime.into());
        }
        if abort.load(Ordering::Acquire) {
            return;
        }
        device.set_selection(Some(&source));
        Owner::Ext(manager, device, source)
    } else if let Ok(manager) =
        globals.bind::<wlr_manager::ZwlrDataControlManagerV1, _, _>(&handle, 1..=2, ())
    {
        let device = manager.get_data_device(&seat, &handle, ());
        let source = manager.create_data_source(&handle, ());
        for mime in state.formats.as_ref().unwrap().names() {
            source.offer(mime.into());
        }
        if abort.load(Ordering::Acquire) {
            return;
        }
        device.set_selection(Some(&source));
        Owner::Wlr(manager, device, source)
    } else {
        unsupported("Compositor does not advertise ext-data-control or wlr-data-control".into());
        return;
    };
    if let Err(e) = queue.roundtrip(&mut state) {
        failed(format!("Wayland clipboard rejected: {e}"));
        return;
    }
    if state.formats.is_none() {
        failed("Wayland clipboard ownership was cancelled".into());
        return;
    }
    if abort.load(Ordering::Acquire) {
        return;
    }
    starting.release();
    if ready.send(Ok(())).is_err() {
        return;
    }
    while state.formats.is_some() {
        if queue.blocking_dispatch(&mut state).is_err() {
            break;
        }
    }
    // Dropping the independent connection releases any still-live proxies.
    match owner {
        Owner::Ext(manager, device, source) => drop((manager, device, source)),
        Owner::Wlr(manager, device, source) => drop((manager, device, source)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{io::Read, os::unix::net::UnixStream};
    #[test]
    fn mime_offer_is_distinct_and_owns_payloads_until_cancelled() {
        let mut state = {
            let plain = String::from("中文😀");
            let html = String::from("<pre>中文😀</pre>");
            let rtf = String::from("{\\rtf1 text}");
            State {
                formats: Some(Formats::new(&plain, Some(&html), Some(&rtf))),
            }
        };
        let formats = state.formats.as_ref().unwrap();
        assert_eq!(formats.names().count(), 6);
        assert_eq!(formats.get("text/plain"), Some("中文😀".as_bytes()));
        assert_eq!(
            formats.get("text/html"),
            Some("<pre>中文😀</pre>".as_bytes())
        );
        assert_eq!(
            formats.get("application/rtf"),
            Some(b"{\\rtf1 text}".as_slice())
        );
        assert_eq!(formats.get("text/rtf"), formats.get("application/rtf"));
        assert!(formats.get("text/uri-list").is_none());
        let (a, mut b) = UnixStream::pair().unwrap();
        state.send("text/html", a.into());
        let mut content = String::new();
        b.read_to_string(&mut content).unwrap();
        assert_eq!(content, "<pre>中文😀</pre>");
        state.cancelled();
        let (a, mut b) = UnixStream::pair().unwrap();
        state.send("text/html", a.into());
        content.clear();
        b.read_to_string(&mut content).unwrap();
        assert!(content.is_empty());
    }
    #[test]
    fn format_subset_has_plain_fallback_and_never_fabricates_rtf() {
        let formats = Formats::new("source", Some("<pre>source</pre>"), None);
        assert_eq!(formats.get("UTF8_STRING"), Some(b"source".as_slice()));
        assert!(formats.get("text/rtf").is_none());
    }
    #[test]
    fn stalled_consumer_does_not_hold_clipboard_worker_forever() {
        let (a, _b) = UnixStream::pair().unwrap();
        let error = write_fd(
            a.into(),
            &vec![1; 2 * 1024 * 1024],
            Duration::from_millis(30),
        )
        .unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::TimedOut);
    }
}
