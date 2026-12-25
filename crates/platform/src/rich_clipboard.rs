// SPDX-License-Identifier: MIT
//! Explicit multi-format clipboard writes, never clipboard reads or monitoring.
//! Windows and macOS transfer owned bytes to the native clipboard. X11 serves
//! the owned selection while this process lives, until another client replaces it.
//! Native Wayland prefers compositor data-control and falls back to XWayland
//! only when the protocol is not available.

/// Encodes UTF-8 CF_HTML, whose offsets are byte offsets from the very first
/// byte of its header (not character counts or UTF-16 offsets).
pub fn cf_html(fragment: &str) -> String {
    let prefix = "<html><head><meta charset=\"utf-8\"></head><body><!--StartFragment-->";
    let suffix = "<!--EndFragment--></body></html>";
    let header = |start_html: usize,
                  end_html: usize,
                  start_fragment: usize,
                  end_fragment: usize| {
        format!("Version:1.0\r\nStartHTML:{start_html:010}\r\nEndHTML:{end_html:010}\r\nStartFragment:{start_fragment:010}\r\nEndFragment:{end_fragment:010}\r\n")
    };
    let start_html = header(0, 0, 0, 0).len();
    let start_fragment = start_html + prefix.len();
    let end_fragment = start_fragment + fragment.len();
    let end_html = end_fragment + suffix.len();
    format!(
        "{}{prefix}{fragment}{suffix}",
        header(start_html, end_html, start_fragment, end_fragment)
    )
}

pub fn copy(plain: &str, html: Option<&str>, rtf: Option<&str>) -> Result<(), String> {
    if html.is_none() && rtf.is_none() {
        return Err("No rich clipboard format requested".into());
    }
    if plain.len() > 64 * 1024 * 1024
        || html.is_some_and(|s| s.len() > 64 * 1024 * 1024)
        || rtf.is_some_and(|s| s.len() > 64 * 1024 * 1024)
    {
        return Err("Clipboard data exceeds safety limit".into());
    }
    native_copy(plain, html, rtf)
}

#[cfg(windows)]
fn native_copy(plain: &str, html: Option<&str>, rtf: Option<&str>) -> Result<(), String> {
    use std::{ptr, time::Duration};
    use windows_sys::Win32::{
        Foundation::{GlobalFree, HGLOBAL},
        System::{
            DataExchange::{
                CloseClipboard, EmptyClipboard, OpenClipboard, RegisterClipboardFormatW,
                SetClipboardData,
            },
            Memory::{GlobalAlloc, GlobalLock, GlobalUnlock, GMEM_MOVEABLE},
        },
        UI::Input::KeyboardAndMouse::GetActiveWindow,
    };
    // Eagerly allocate all formats before replacing existing clipboard data.
    struct Allocation(HGLOBAL);
    impl Drop for Allocation {
        fn drop(&mut self) {
            if !self.0.is_null() {
                unsafe {
                    GlobalFree(self.0);
                }
            }
        }
    }
    impl Allocation {
        fn new(bytes: &[u8]) -> Result<Self, String> {
            unsafe {
                let item = Self(GlobalAlloc(GMEM_MOVEABLE, bytes.len()));
                if item.0.is_null() {
                    return Err("Clipboard allocation failed".into());
                }
                let p = GlobalLock(item.0);
                if p.is_null() {
                    return Err("Clipboard memory lock failed".into());
                }
                ptr::copy_nonoverlapping(bytes.as_ptr(), p.cast(), bytes.len());
                GlobalUnlock(item.0);
                Ok(item)
            }
        }
    }
    let register = |name: &str| -> Result<u32, String> {
        let name: Vec<u16> = name.encode_utf16().chain([0]).collect();
        let id = unsafe { RegisterClipboardFormatW(name.as_ptr()) };
        if id == 0 {
            Err("Clipboard format registration failed".into())
        } else {
            Ok(id)
        }
    };
    // Windows plain text convention: CRLF, UTF-16LE, terminal NUL.
    let normalized = plain
        .replace("\r\n", "\n")
        .replace('\r', "\n")
        .replace('\n', "\r\n")
        .replace('\0', "\u{fffd}");
    let plain: Vec<u8> = normalized
        .encode_utf16()
        .chain([0])
        .flat_map(u16::to_le_bytes)
        .collect();
    let mut items = Vec::new();
    if let Some(html) = html {
        let mut bytes = cf_html(html).into_bytes();
        bytes.push(0);
        items.push((register("HTML Format")?, Allocation::new(&bytes)?));
    }
    if let Some(rtf) = rtf {
        let mut bytes = rtf.as_bytes().to_vec();
        bytes.push(0);
        items.push((register("Rich Text Format")?, Allocation::new(&bytes)?));
    }
    // CF_UNICODETEXT = 13. Prefer rich formats before the fallback.
    items.push((13, Allocation::new(&plain)?));
    let owner = unsafe { GetActiveWindow() };
    if owner.is_null() {
        return Err("No active editor window for clipboard ownership".into());
    }
    for i in 0..6 {
        if unsafe { OpenClipboard(owner) } != 0 {
            struct Close;
            impl Drop for Close {
                fn drop(&mut self) {
                    unsafe {
                        CloseClipboard();
                    }
                }
            }
            let _close = Close;
            if unsafe { EmptyClipboard() } == 0 {
                return Err("Cannot replace clipboard contents".into());
            }
            let mut failed = false;
            for (format, allocation) in &mut items {
                if unsafe { SetClipboardData(*format, allocation.0) }.is_null() {
                    failed = true;
                } else {
                    allocation.0 = ptr::null_mut();
                } // OS owns it now.
            }
            return if failed {
                Err("Some clipboard formats could not be written".into())
            } else {
                Ok(())
            };
        }
        if i < 5 {
            std::thread::sleep(Duration::from_millis(10));
        }
    }
    Err("Clipboard is busy".into())
}

#[cfg(target_os = "macos")]
fn native_copy(plain: &str, html: Option<&str>, rtf: Option<&str>) -> Result<(), String> {
    use objc2::{
        class, msg_send,
        rc::{autoreleasepool, Retained},
        runtime::{AnyObject, Bool},
    };
    use std::ffi::c_void;
    #[link(name = "AppKit", kind = "framework")]
    unsafe extern "C" {
        static NSPasteboardTypeString: &'static AnyObject;
        static NSPasteboardTypeHTML: &'static AnyObject;
        static NSPasteboardTypeRTF: &'static AnyObject;
    }
    autoreleasepool(|_| unsafe {
        let board: *mut AnyObject = msg_send![class!(NSPasteboard), generalPasteboard];
        let item: Option<Retained<AnyObject>> = msg_send![class!(NSPasteboardItem), new];
        let item = item.ok_or("Pasteboard unavailable")?;
        if board.is_null() {
            return Err("Pasteboard unavailable".into());
        }
        // Prepare one item with all types before replacing the previous contents.
        let types = [
            (html, NSPasteboardTypeHTML),
            (rtf, NSPasteboardTypeRTF),
            (Some(plain), NSPasteboardTypeString),
        ];
        let result = (|| {
            for (text, kind) in types {
                if let Some(text) = text {
                    let data: *mut AnyObject = msg_send![class!(NSData), dataWithBytes: text.as_ptr().cast::<c_void>(), length: text.len()];
                    if data.is_null() {
                        return Err("Cannot allocate pasteboard data".into());
                    }
                    let ok: Bool = msg_send![&*item, setData: data, forType: kind];
                    if !ok.as_bool() {
                        return Err("Cannot prepare pasteboard data".into());
                    }
                }
            }
            let array: *mut AnyObject = msg_send![class!(NSArray), arrayWithObject: &*item];
            if array.is_null() {
                return Err("Cannot allocate pasteboard item".into());
            }
            let _: isize = msg_send![board, clearContents];
            let ok: Bool = msg_send![board, writeObjects: array];
            if ok.as_bool() {
                Ok(())
            } else {
                Err("Cannot set pasteboard contents".into())
            }
        })();
        result
    })
}

#[cfg(target_os = "linux")]
mod wayland;

#[cfg(target_os = "linux")]
fn native_copy(plain: &str, html: Option<&str>, rtf: Option<&str>) -> Result<(), String> {
    if std::env::var_os("WAYLAND_DISPLAY").is_some() || std::env::var_os("WAYLAND_SOCKET").is_some()
    {
        match wayland::copy(plain, html, rtf) {
            Ok(()) => return Ok(()),
            Err(wayland::Failure::Unsupported(reason)) => {
                return x11_copy(plain, html, rtf).map_err(|e| format!("{reason}; {e}"));
            }
            Err(wayland::Failure::Failed(reason)) => return Err(reason),
        }
    }
    x11_copy(plain, html, rtf)
}

#[cfg(target_os = "linux")]
fn x11_copy(plain: &str, html: Option<&str>, rtf: Option<&str>) -> Result<(), String> {
    use x11rb::{
        connection::{Connection, RequestConnection},
        protocol::{xproto::*, Event},
        rust_connection::RustConnection,
        wrapper::ConnectionExt as _,
        COPY_DEPTH_FROM_PARENT, COPY_FROM_PARENT, CURRENT_TIME, NONE,
    };
    let (conn, screen) =
        RustConnection::connect(None).map_err(|_| "X11/XWayland clipboard unavailable")?;
    // Standard ICCCM INCR allows larger payloads without oversized X requests.
    // Use conservative 64 KiB chunks; cap stalled transfers and active requestors.
    let limit = conn
        .maximum_request_bytes()
        .saturating_sub(64)
        .min(64 * 1024);
    if limit == 0 {
        return Err("X11 transfer size unavailable".into());
    }
    use std::{
        sync::Arc,
        time::{Duration, Instant},
    };
    struct Sending {
        requestor: Window,
        property: Atom,
        target: Atom,
        data: Arc<[u8]>,
        offset: usize,
        expires: Instant,
    }
    let atom = |name: &[u8]| -> Result<Atom, String> {
        conn.intern_atom(false, name)
            .map_err(|e| e.to_string())?
            .reply()
            .map(|r| r.atom)
            .map_err(|e| e.to_string())
    };
    let clipboard = atom(b"CLIPBOARD")?;
    let targets = atom(b"TARGETS")?;
    let incr = atom(b"INCR")?;
    let plain: Arc<[u8]> = Arc::from(plain.as_bytes());
    let mut formats = vec![
        (atom(b"UTF8_STRING")?, plain.clone()),
        (atom(b"text/plain;charset=utf-8")?, plain.clone()),
        (atom(b"text/plain")?, plain),
    ];
    if let Some(html) = html {
        formats.push((atom(b"text/html")?, Arc::from(html.as_bytes())));
    }
    if let Some(rtf) = rtf {
        let rtf: Arc<[u8]> = Arc::from(rtf.as_bytes());
        formats.push((atom(b"text/rtf")?, rtf.clone()));
        formats.push((atom(b"application/rtf")?, rtf));
    }
    let advertised: Vec<_> = std::iter::once(targets)
        .chain(formats.iter().map(|(format, _)| *format))
        .collect();
    let window = conn.generate_id().map_err(|e| e.to_string())?;
    conn.create_window(
        COPY_DEPTH_FROM_PARENT,
        window,
        conn.setup().roots[screen].root,
        0,
        0,
        1,
        1,
        0,
        WindowClass::INPUT_OUTPUT,
        COPY_FROM_PARENT,
        &CreateWindowAux::new(),
    )
    .map_err(|e| e.to_string())?
    .check()
    .map_err(|e| e.to_string())?;
    conn.set_selection_owner(window, clipboard, CURRENT_TIME)
        .map_err(|e| e.to_string())?
        .check()
        .map_err(|e| e.to_string())?;
    if conn
        .get_selection_owner(clipboard)
        .map_err(|e| e.to_string())?
        .reply()
        .map_err(|e| e.to_string())?
        .owner
        != window
    {
        return Err("Cannot acquire X11 clipboard".into());
    }
    // Ownership and bytes move together to a background worker. A subsequent
    // copy by any client generates SelectionClear and releases both.
    std::thread::Builder::new()
        .name("rich-x11-clipboard".into())
        .spawn(move || {
            let mut sending: Vec<Sending> = Vec::new();
            loop {
                // Wake periodically only while a transfer is in flight so a
                // requester which stops deleting properties cannot hold slots.
                let event = if sending.is_empty() {
                    conn.wait_for_event().map(Some)
                } else {
                    conn.poll_for_event()
                };
                let event = match event {
                    Ok(event) => event,
                    Err(_) => break,
                };
                let now = Instant::now();
                let expired: Vec<_> = sending
                    .iter()
                    .filter(|s| s.expires <= now)
                    .map(|s| s.requestor)
                    .collect();
                sending.retain(|s| s.expires > now);
                for requestor in expired {
                    if !sending.iter().any(|s| s.requestor == requestor) {
                        let _ = conn.change_window_attributes(
                            requestor,
                            &ChangeWindowAttributesAux::new().event_mask(EventMask::NO_EVENT),
                        );
                    }
                }
                let Some(event) = event else {
                    let _ = conn.flush();
                    std::thread::sleep(Duration::from_millis(10));
                    continue;
                };
                match event {
                    Event::SelectionClear(e) if e.selection == clipboard => break,
                    Event::SelectionRequest(e) if e.selection == clipboard && e.owner == window => {
                        let property = if e.property == NONE {
                            e.target
                        } else {
                            e.property
                        };
                        let ok = if sending
                            .iter()
                            .any(|s| s.requestor == e.requestor && s.property == property)
                        {
                            false
                        } else if e.target == targets {
                            conn.change_property32(
                                PropMode::REPLACE,
                                e.requestor,
                                property,
                                AtomEnum::ATOM,
                                &advertised,
                            )
                            .ok()
                            .is_some_and(|c| c.check().is_ok())
                        } else if let Some((_, data)) =
                            formats.iter().find(|(id, _)| *id == e.target)
                        {
                            if data.len() <= limit {
                                conn.change_property8(
                                    PropMode::REPLACE,
                                    e.requestor,
                                    property,
                                    e.target,
                                    data,
                                )
                                .ok()
                                .is_some_and(|c| c.check().is_ok())
                            } else if sending.len() < 8
                                && !sending
                                    .iter()
                                    .any(|s| s.requestor == e.requestor && s.property == property)
                            {
                                let watched = conn
                                    .change_window_attributes(
                                        e.requestor,
                                        &ChangeWindowAttributesAux::new().event_mask(
                                            EventMask::PROPERTY_CHANGE
                                                | EventMask::STRUCTURE_NOTIFY,
                                        ),
                                    )
                                    .ok()
                                    .is_some_and(|c| c.check().is_ok());
                                let announced = watched
                                    && conn
                                        .change_property32(
                                            PropMode::REPLACE,
                                            e.requestor,
                                            property,
                                            incr,
                                            &[data.len() as u32],
                                        )
                                        .ok()
                                        .is_some_and(|c| c.check().is_ok());
                                if announced {
                                    sending.push(Sending {
                                        requestor: e.requestor,
                                        property,
                                        target: e.target,
                                        data: data.clone(),
                                        offset: 0,
                                        expires: now + Duration::from_secs(15),
                                    });
                                } else if watched
                                    && !sending.iter().any(|s| s.requestor == e.requestor)
                                {
                                    let _ = conn.change_window_attributes(
                                        e.requestor,
                                        &ChangeWindowAttributesAux::new()
                                            .event_mask(EventMask::NO_EVENT),
                                    );
                                }
                                announced
                            } else {
                                false
                            }
                        } else {
                            false
                        };
                        let notify = SelectionNotifyEvent {
                            response_type: SELECTION_NOTIFY_EVENT,
                            sequence: 0,
                            time: e.time,
                            requestor: e.requestor,
                            selection: e.selection,
                            target: e.target,
                            property: if ok { property } else { NONE },
                        };
                        let _ = conn.send_event(false, e.requestor, EventMask::NO_EVENT, notify);
                        let _ = conn.flush();
                    }
                    Event::PropertyNotify(e) if e.state == Property::DELETE => {
                        if let Some(i) = sending
                            .iter()
                            .position(|s| s.requestor == e.window && s.property == e.atom)
                        {
                            let s = &mut sending[i];
                            let start = s.offset;
                            let end = start.saturating_add(limit).min(s.data.len());
                            // A terminal zero-length property signals successful completion.
                            let ok = conn
                                .change_property8(
                                    PropMode::REPLACE,
                                    s.requestor,
                                    s.property,
                                    s.target,
                                    &s.data[start..end],
                                )
                                .ok()
                                .is_some_and(|c| c.check().is_ok());
                            if ok && start != end {
                                s.offset = end;
                                s.expires = now + Duration::from_secs(15);
                            } else {
                                let requestor = s.requestor;
                                sending.swap_remove(i);
                                if !sending.iter().any(|s| s.requestor == requestor) {
                                    let _ = conn.change_window_attributes(
                                        requestor,
                                        &ChangeWindowAttributesAux::new()
                                            .event_mask(EventMask::NO_EVENT),
                                    );
                                }
                            }
                            let _ = conn.flush();
                        }
                    }
                    Event::DestroyNotify(e) => {
                        sending.retain(|s| s.requestor != e.window);
                    }
                    _ => {}
                }
            }
        })
        .map_err(|e| e.to_string())?;
    Ok(())
}

#[cfg(not(any(windows, target_os = "macos", target_os = "linux")))]
fn native_copy(_: &str, _: Option<&str>, _: Option<&str>) -> Result<(), String> {
    Err("Rich clipboard is not available on this platform; use file export instead".into())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn cf_html_offsets_are_bytes_excluding_nul() {
        let fragment = "<pre>中文😀&amp;</pre>";
        let result = cf_html(fragment);
        let offset = |key: &str| {
            result
                .lines()
                .find_map(|l| l.strip_prefix(key))
                .unwrap()
                .parse::<usize>()
                .unwrap()
        };
        assert_eq!(
            &result[offset("StartFragment:")..offset("EndFragment:")],
            fragment
        );
        assert!(result[offset("StartHTML:")..].starts_with("<html>"));
        assert_eq!(offset("EndHTML:"), result.len());
    }
}
