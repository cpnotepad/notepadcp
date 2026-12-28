//! Windows Explorer "Open with": one message-only window per interactive
//! desktop/profile, hosted on the CPUI event loop. No socket, temporary command
//! file, subprocess, document contents, or reconstruction of command lines.
use std::{
    cell::RefCell,
    collections::VecDeque,
    ffi::{OsStr, OsString},
    hash::{DefaultHasher, Hash, Hasher},
    io,
    os::windows::ffi::{OsStrExt, OsStringExt},
    path::{Path, PathBuf},
    ptr::{null, null_mut},
    thread,
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    Foundation::*,
    System::{DataExchange::COPYDATASTRUCT, LibraryLoader::GetModuleHandleW, Threading::*},
    UI::WindowsAndMessaging::*,
};
const MAGIC: usize = 0x4e435031;
const MAX_BYTES: usize = 128 * 1024;
#[derive(Debug, PartialEq)]
pub struct Request {
    pub paths: Vec<PathBuf>,
    pub line: Option<usize>,
}
#[derive(Default)]
struct Inbox {
    active: bool,
    queue: VecDeque<Request>,
    wake: Option<Box<dyn Fn()>>,
}
thread_local! {static INBOX:RefCell<Inbox>=RefCell::new(Inbox::default());}
pub fn set_waker(w: impl Fn() + 'static) {
    INBOX.with(|q| {
        let mut q = q.borrow_mut();
        if q.active && q.wake.is_none() {
            q.wake = Some(Box::new(w));
        }
    });
}
pub fn stop_accepting() {
    INBOX.with(|q| q.borrow_mut().active = false);
}
pub fn drain(n: usize) -> Vec<Request> {
    INBOX.with(|q| {
        let mut q = q.borrow_mut();
        let n = q.queue.len().min(n);
        q.queue.drain(..n).collect()
    })
}
fn wide(s: &OsStr) -> Vec<u16> {
    s.encode_wide().chain(Some(0)).collect()
}
fn ordinary(p: &Path) -> bool {
    use std::path::{Component, Prefix};
    matches!(p.components().next(),Some(Component::Prefix(prefix)) if matches!(prefix.kind(),Prefix::Disk(_)|Prefix::UNC(_,_)|Prefix::VerbatimDisk(_)|Prefix::VerbatimUNC(_,_)))
        && p.is_absolute()
}
fn encode(paths: &[PathBuf], line: Option<usize>) -> io::Result<Vec<u16>> {
    if paths.len() > 64 {
        return Err(io::Error::other("Too many shell paths"));
    }
    let line = u32::try_from(line.unwrap_or(0)).map_err(|_| io::Error::other("Invalid line"))?;
    let mut v = vec![1, paths.len() as u16, line as u16, (line >> 16) as u16];
    for p in paths {
        let abs = std::path::absolute(p)?;
        let units: Vec<_> = abs.as_os_str().encode_wide().collect();
        if !ordinary(&abs)
            || units.is_empty()
            || units.len() > 32767
            || units.contains(&0)
            || v.len() + 1 + units.len() > MAX_BYTES / 2
        {
            return Err(io::Error::other("Unsupported shell path"));
        }
        v.push(units.len() as u16);
        v.extend(units);
    }
    Ok(v)
}
fn decode(v: &[u16]) -> Option<Request> {
    if v.len() < 4 || v[0] != 1 || v[1] > 64 || v.len() > MAX_BYTES / 2 {
        return None;
    }
    let line = (v[2] as usize) | ((v[3] as usize) << 16);
    let mut at = 4;
    let mut paths = Vec::new();
    for _ in 0..v[1] {
        let n = usize::from(*v.get(at)?);
        at += 1;
        let s = v.get(at..at + n)?;
        at += n;
        if n == 0 || n > 32767 || s.contains(&0) {
            return None;
        }
        let p = PathBuf::from(OsString::from_wide(s));
        if !ordinary(&p) {
            return None;
        }
        paths.push(p);
    }
    (at == v.len()).then_some(Request {
        paths,
        line: (line != 0).then_some(line),
    })
}
unsafe extern "system" fn proc(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    if msg == WM_COPYDATA && l != 0 {
        // WM_COPYDATA marshals a synchronous sender buffer into this process;
        // copy before returning. It isn't valid after dispatch.
        // The sender also supplies a live window belonging to a separate copy
        // of our executable; never treat an arbitrary desktop app as a launcher.
        if w == 0 || target_pid(w as HWND).is_none_or(|pid| pid == std::process::id()) {
            return 0;
        }
        let data = unsafe { &*(l as *const COPYDATASTRUCT) };
        if data.dwData != MAGIC
            || data.lpData.is_null()
            || data.cbData < 8
            || data.cbData as usize > MAX_BYTES
            || data.cbData % 2 != 0
        {
            return 0;
        }
        let bytes =
            unsafe { std::slice::from_raw_parts(data.lpData.cast::<u8>(), data.cbData as usize) };
        let units: Vec<_> = bytes
            .chunks_exact(2)
            .map(|s| u16::from_le_bytes([s[0], s[1]]))
            .collect();
        let Some(req) = decode(&units) else {
            return 0;
        };
        return INBOX.with(|q| {
            let Ok(mut q) = q.try_borrow_mut() else {
                return 0;
            };
            if !q.active || q.queue.len() >= 64 {
                return 0;
            }
            q.queue.push_back(req);
            if let Some(w) = &q.wake {
                w();
            }
            1
        });
    }
    unsafe { DefWindowProcW(hwnd, msg, w, l) }
}
struct Handle(HANDLE);
impl Drop for Handle {
    fn drop(&mut self) {
        unsafe {
            CloseHandle(self.0);
        }
    }
}
pub struct Guard {
    window: HWND,
    _mutex: Handle,
}
impl Drop for Guard {
    fn drop(&mut self) {
        stop_accepting();
        unsafe {
            DestroyWindow(self.window);
        }
    }
}
pub enum Claim {
    Primary(Guard),
    Forwarded,
}
fn target_pid(window: HWND) -> Option<u32> {
    let mut pid = 0;
    unsafe { GetWindowThreadProcessId(window, &mut pid) };
    let p = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) };
    if p.is_null() {
        return None;
    }
    let p = Handle(p);
    let mut buf = vec![0u16; 32768];
    let mut len = buf.len() as u32;
    if unsafe { QueryFullProcessImageNameW(p.0, 0, buf.as_mut_ptr(), &mut len) } == 0 {
        return None;
    }
    let owner = PathBuf::from(OsString::from_wide(&buf[..len as usize]));
    let me = std::env::current_exe().ok()?;
    (std::fs::canonicalize(owner).ok()? == std::fs::canonicalize(me).ok()?).then_some(pid)
}
pub fn claim(profile: &Path, paths: &[PathBuf], line: Option<usize>) -> io::Result<Claim> {
    // Use a stable, case-insensitive profile name even on the first launch
    // (when the profile folder has not been created yet).
    let mut hash = DefaultHasher::new();
    profile
        .as_os_str()
        .encode_wide()
        .map(|u| if (65..=90).contains(&u) { u + 32 } else { u })
        .for_each(|u| u.hash(&mut hash));
    let exe = std::env::current_exe()?;
    exe.as_os_str()
        .encode_wide()
        .map(|u| if (65..=90).contains(&u) { u + 32 } else { u })
        .for_each(|u| u.hash(&mut hash));
    let name = format!("NotepadCP.Shell.v1.{:016x}", hash.finish());
    let class = wide(OsStr::new(&name));
    let mutex = wide(OsStr::new(&format!("Local\\{name}")));
    let raw = unsafe { CreateMutexW(null(), 0, mutex.as_ptr()) };
    if raw.is_null() {
        return Err(io::Error::last_os_error());
    }
    let existed = unsafe { GetLastError() } == ERROR_ALREADY_EXISTS;
    let handle = Handle(raw);
    if existed {
        // Do not keep the old instance's mutex alive during shutdown.
        drop(handle);
        let payload = encode(paths, line)?;
        let until = Instant::now() + Duration::from_secs(8);
        loop {
            let hwnd = unsafe { FindWindowExW(HWND_MESSAGE, null_mut(), class.as_ptr(), null()) };
            if !hwnd.is_null() {
                let pid = target_pid(hwnd)
                    .ok_or_else(|| io::Error::other("Could not verify the running editor"))?;
                let data = COPYDATASTRUCT {
                    dwData: MAGIC,
                    cbData: (payload.len() * 2) as u32,
                    lpData: payload.as_ptr() as *mut _,
                };
                let class = wide(OsStr::new("STATIC"));
                let sender = unsafe {
                    CreateWindowExW(
                        0,
                        class.as_ptr(),
                        null(),
                        0,
                        0,
                        0,
                        0,
                        0,
                        HWND_MESSAGE,
                        null_mut(),
                        GetModuleHandleW(null()),
                        null(),
                    )
                };
                if sender.is_null() {
                    return Err(io::Error::last_os_error());
                }
                struct Sender(HWND);
                impl Drop for Sender {
                    fn drop(&mut self) {
                        unsafe {
                            DestroyWindow(self.0);
                        }
                    }
                }
                let sender = Sender(sender);
                let mut result = 0;
                unsafe {
                    AllowSetForegroundWindow(pid);
                }
                if unsafe {
                    SendMessageTimeoutW(
                        hwnd,
                        WM_COPYDATA,
                        sender.0 as usize,
                        &data as *const _ as isize,
                        SMTO_ABORTIFHUNG | SMTO_BLOCK,
                        5500,
                        &mut result,
                    )
                } != 0
                    && result == 1
                {
                    return Ok(Claim::Forwarded);
                }
                return Err(io::Error::other(
                    "The running editor did not accept the file request. Please retry.",
                ));
            }
            if Instant::now() >= until {
                return Err(io::Error::other(
                    "The running editor could not be reached. Please retry.",
                ));
            }
            thread::sleep(Duration::from_millis(40));
        }
    }
    let instance = unsafe { GetModuleHandleW(null()) };
    let wc = WNDCLASSW {
        lpfnWndProc: Some(proc),
        hInstance: instance,
        lpszClassName: class.as_ptr(),
        ..Default::default()
    };
    if unsafe { RegisterClassW(&wc) } == 0
        && unsafe { GetLastError() } != ERROR_CLASS_ALREADY_EXISTS
    {
        return Err(io::Error::last_os_error());
    }
    let window = unsafe {
        CreateWindowExW(
            0,
            class.as_ptr(),
            null(),
            0,
            0,
            0,
            0,
            0,
            HWND_MESSAGE,
            null_mut(),
            instance,
            null(),
        )
    };
    if window.is_null() {
        return Err(io::Error::last_os_error());
    }
    INBOX.with(|q| {
        *q.borrow_mut() = Inbox {
            active: true,
            ..Inbox::default()
        };
    });
    Ok(Claim::Primary(Guard {
        window,
        _mutex: handle,
    }))
}
pub fn show_error(text: &str) {
    let msg = wide(OsStr::new(text));
    let title = wide(OsStr::new("NotepadCP"));
    unsafe {
        MessageBoxW(null_mut(), msg.as_ptr(), title.as_ptr(), MB_ICONWARNING);
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn packet_preserves_literal_utf16_and_rejects_trailing_or_relative_data() {
        let paths = vec![
            PathBuf::from(r"C:\笔记\line 1.txt"),
            PathBuf::from(OsString::from_wide(&[67, 58, 92, 0xd805, 97])),
        ];
        let data = encode(&paths, Some(42)).unwrap();
        assert_eq!(
            decode(&data),
            Some(Request {
                paths,
                line: Some(42)
            })
        );
        let mut extra = data;
        extra.push(0);
        assert!(decode(&extra).is_none());
        assert!(decode(&[1, 1, 0, 0, 1, 97]).is_none());
    }
}

#[cfg(test)]
#[test]
fn win32_second_process_delivers_once_to_original_owner() {
    const KEY: &str = "NCP_TEST_SHELL_TARGET";
    if let Some(dir) = std::env::var_os(KEY) {
        let profile = PathBuf::from(dir);
        assert!(matches!(
            claim(&profile, &[profile.join("existing file.txt")], Some(3)).unwrap(),
            Claim::Forwarded
        ));
        return;
    }
    let profile = std::env::temp_dir()
        .canonicalize()
        .unwrap()
        .join(format!("ncp-ipc-{}", std::process::id()));
    let Claim::Primary(_guard) = claim(&profile, &[], None).unwrap() else {
        panic!("expected primary")
    };
    let mut child = std::process::Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "shell_instance::win32_second_process_delivers_once_to_original_owner",
        ])
        .env(KEY, &profile)
        .spawn()
        .unwrap();
    let until = Instant::now() + Duration::from_secs(15);
    loop {
        let mut msg = MSG::default();
        unsafe {
            while PeekMessageW(&mut msg, null_mut(), 0, 0, PM_REMOVE) != 0 {
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
        if let Some(exit) = child.try_wait().unwrap() {
            assert!(exit.success());
            break;
        }
        assert!(Instant::now() < until);
        thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(
        drain(64),
        vec![Request {
            paths: vec![profile.join("existing file.txt")],
            line: Some(3)
        }]
    );
}
