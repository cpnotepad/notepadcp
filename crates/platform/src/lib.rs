// SPDX-License-Identifier: MIT
//! Host actions that are invoked solely from explicit, user-confirmed UI commands.
pub mod rich_clipboard;
#[cfg(windows)]
pub mod shell_instance;
use std::{
    ffi::{OsStr, OsString},
    path::Path,
    process::{Command, Stdio},
};

/// Read only the Control modifier for an already-open, focused document
/// switcher. CPUI exposes Command as the held shortcut modifier on macOS.
#[cfg(target_os = "macos")]
pub fn document_switcher_control_is_down() -> bool {
    #[link(name = "CoreGraphics", kind = "framework")]
    unsafe extern "C" {
        fn CGEventSourceFlagsState(state: i32) -> u64;
    }

    const COMBINED_SESSION: i32 = 0;
    const CONTROL: u64 = 1 << 18;
    // A typed CoreGraphics query: no input hook or keyboard events are collected.
    unsafe { CGEventSourceFlagsState(COMBINED_SESSION) & CONTROL != 0 }
}

/// Exact REG_SZ path recorded by the per-user installer, read without spawning
/// a shell. This is a hint, never authority to modify or remove a directory.
#[cfg(windows)]
pub fn installed_editor_directory() -> Option<std::path::PathBuf> {
    use std::{os::windows::ffi::OsStringExt, ptr};
    use windows_sys::Win32::System::Registry::{
        RegGetValueW, HKEY_CURRENT_USER, RRF_RT_REG_SZ, RRF_SUBKEY_WOW6464KEY,
    };
    let key: Vec<_> = r"Software\Microsoft\Windows\CurrentVersion\Uninstall\NotepadCP"
        .encode_utf16()
        .chain([0])
        .collect();
    let value: Vec<_> = "InstallLocation".encode_utf16().chain([0]).collect();
    // Setup uses NSIS's 1024 WCHAR Unicode strings; reject oversized receipts.
    let mut buf = [0u16; 1024];
    let mut bytes = std::mem::size_of_val(&buf) as u32;
    // Both input names are NUL-terminated and the byte count bounds the output.
    let result = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            key.as_ptr(),
            value.as_ptr(),
            RRF_RT_REG_SZ | RRF_SUBKEY_WOW6464KEY,
            ptr::null_mut(),
            buf.as_mut_ptr().cast(),
            &mut bytes,
        )
    };
    if result != 0 || bytes % 2 != 0 {
        return None;
    }
    let units = buf.get(..(bytes / 2) as usize)?.strip_suffix(&[0])?;
    if units.is_empty() || units.contains(&0) {
        return None;
    }
    Some(std::path::PathBuf::from(OsString::from_wide(units)))
}

/// Fixed project links for an explicit About or Preferences action.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ProjectLink {
    Source,
    PluginTemplate,
    SubmitPlugin,
    Releases,
}

impl ProjectLink {
    pub const fn url(self) -> &'static str {
        match self {
            Self::Source => "https://github.com/cpnotepad/notepadcp",
            Self::PluginTemplate => "https://github.com/cpnotepad/plugin-template",
            Self::SubmitPlugin => "https://github.com/cpnotepad/plugin-registry/issues/new/choose",
            Self::Releases => "https://github.com/cpnotepad/notepadcp/releases",
        }
    }
}

#[cfg(windows)]
pub fn open_project_repository(link: ProjectLink) -> Result<(), String> {
    use windows_sys::Win32::UI::Shell::ShellExecuteW;
    use windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
    let open = [111u16, 112, 101, 110, 0];
    let url: Vec<u16> = link.url().encode_utf16().chain([0]).collect();
    // The URL is one of the fixed HTTPS constants, never document or user input.
    let result = unsafe {
        ShellExecuteW(
            std::ptr::null_mut(),
            open.as_ptr(),
            url.as_ptr(),
            std::ptr::null(),
            std::ptr::null(),
            SW_SHOWNORMAL,
        )
    };
    if (result as isize) > 32 {
        Ok(())
    } else {
        Err(format!(
            "Could not open the default browser (shell code {}).",
            result as isize
        ))
    }
}

#[cfg(not(windows))]
pub fn open_project_repository(link: ProjectLink) -> Result<(), String> {
    let executable = if cfg!(target_os = "macos") {
        "/usr/bin/open"
    } else {
        "xdg-open"
    };
    let mut child = Command::new(executable)
        .arg(link.url())
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| format!("Could not open the default browser: {e}"))?;
    std::thread::spawn(move || {
        let _ = child.wait();
    });
    Ok(())
}

/// Launches a directly selected executable, never through a shell or PATH lookup.
/// Call only after the user confirms the executable and argument string in the Run UI.
pub fn run(program: &str, args: &str, file: Option<&Path>) -> Result<(), String> {
    let program = Path::new(program);
    if !program.is_absolute() {
        return Err("Choose an executable using its absolute path.".into());
    }
    let executable = program
        .canonicalize()
        .map_err(|e| format!("Cannot locate executable: {e}"))?;
    if !executable.is_file() {
        return Err("The selected executable is not a file.".into());
    }
    // Rust/Windows may invoke cmd.exe implicitly for .cmd and .bat paths.
    #[cfg(windows)]
    if !executable
        .extension()
        .and_then(OsStr::to_str)
        .is_some_and(|ext| ext.eq_ignore_ascii_case("exe"))
    {
        return Err("Select a native .exe. Batch and command scripts are not supported.".into());
    }
    let arguments = parse_arguments(args)?
        .iter()
        .map(|arg| expand(arg, file))
        .collect::<Result<Vec<_>, _>>()?;
    let mut child = Command::new(executable)
        .args(arguments)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| format!("Could not launch the selected executable: {e}"))?;
    // The Run dialog is non-blocking; reap terminated children without keeping it open.
    std::thread::spawn(move || {
        let _ = child.wait();
    });
    Ok(())
}

fn parse_arguments(input: &str) -> Result<Vec<String>, String> {
    let mut args = Vec::new();
    let mut current = String::new();
    let mut quote = None;
    let mut token = false;
    let mut it = input.chars().peekable();
    while let Some(c) = it.next() {
        match (quote, c) {
            (Some(q), c) if q == c => quote = None,
            (None, '"' | '\'') => {
                quote = Some(c);
                token = true;
            }
            (Some('"'), '\\') if it.peek() == Some(&'"') => {
                current.push(it.next().unwrap());
            }
            (None, c) if c.is_whitespace() => {
                if token {
                    args.push(std::mem::take(&mut current));
                    token = false;
                }
            }
            (_, c) => {
                current.push(c);
                token = true;
            }
        }
    }
    if quote.is_some() {
        return Err("Unclosed quote in arguments.".into());
    }
    if token {
        args.push(current);
    }
    Ok(args)
}

fn expand(input: &str, file: Option<&Path>) -> Result<OsString, String> {
    const FULL: &str = "$(FULL_CURRENT_PATH)";
    const DIR: &str = "$(CURRENT_DIRECTORY)";
    let mut output = OsString::new();
    let mut rest = input;
    loop {
        let found = [FULL, DIR]
            .into_iter()
            .filter_map(|k| rest.find(k).map(|at| (at, k)))
            .min_by_key(|x| x.0);
        let Some((at, key)) = found else {
            output.push(rest);
            return Ok(output);
        };
        let path = file
            .filter(|path| path.is_absolute())
            .ok_or("Save the current file before using path placeholders.")?;
        let value: &OsStr = if key == FULL {
            path.as_os_str()
        } else {
            path.parent()
                .ok_or("The current file does not have a parent directory.")?
                .as_os_str()
        };
        output.push(&rest[..at]);
        output.push(value);
        rest = &rest[at + key.len()..];
    }
}

/// Sends the supplied document or selected text to the system's print workflow.
/// On macOS/Linux, the caller must confirm printing before invoking this function.
pub fn print(title: &str, text: &str) -> Result<(), String> {
    #[cfg(windows)]
    {
        windows::print(title, text)
    }
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    {
        unix_print(title, text)
    }
    #[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
    {
        let _ = (title, text);
        Err("Printing is not available on this platform.".into())
    }
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
fn unix_print(title: &str, text: &str) -> Result<(), String> {
    use std::io::Write;
    let lp = ["/usr/bin/lp", "/bin/lp"]
        .into_iter()
        .find(|p| Path::new(p).is_file())
        .ok_or("Printing requires lp and a configured CUPS printer.")?;
    let title = title.replace('\0', "");
    let mut child = Command::new(lp)
        .args(["-t", &title, "-"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("Could not start the print spooler: {e}"))?;
    let written = child
        .stdin
        .take()
        .expect("piped stdin")
        .write_all(text.as_bytes());
    let result = child
        .wait_with_output()
        .map_err(|e| format!("Could not check print submission: {e}"))?;
    if !result.status.success() {
        return Err(format!(
            "Print submission failed: {}",
            String::from_utf8_lossy(&result.stderr).trim()
        ));
    }
    written.map_err(|e| format!("Could not send the complete document: {e}"))
}

#[cfg(windows)]
mod windows {
    use std::{
        mem::{size_of, zeroed},
        ptr::null,
    };
    use unicode_segmentation::UnicodeSegmentation;
    use windows_sys::Win32::{
        Foundation::{GlobalFree, SIZE},
        Graphics::Gdi::{
            DeleteDC, GetDeviceCaps, GetTextExtentPoint32W, TextOutW, HDC, HORZRES, LOGPIXELSX,
            LOGPIXELSY, VERTRES,
        },
        Storage::Xps::{AbortDoc, EndDoc, EndPage, StartDocW, StartPage, DOCINFOW},
        UI::{
            Controls::Dialogs::{
                CommDlgExtendedError, PrintDlgW, PD_DISABLEPRINTTOFILE, PD_NOPAGENUMS,
                PD_NOSELECTION, PD_RETURNDC, PD_USEDEVMODECOPIESANDCOLLATE, PRINTDLGW,
            },
            Input::KeyboardAndMouse::GetActiveWindow,
        },
    };

    pub fn print(title: &str, text: &str) -> Result<(), String> {
        // SAFETY: All Win32 structs match the ABI and null fields represent disabled options.
        // The dialog runs synchronously; referenced UTF-16 buffers outlive each call.
        unsafe {
            let mut dlg: PRINTDLGW = zeroed();
            dlg.lStructSize = size_of::<PRINTDLGW>() as u32;
            dlg.hwndOwner = GetActiveWindow();
            dlg.Flags = PD_RETURNDC
                | PD_NOSELECTION
                | PD_NOPAGENUMS
                | PD_DISABLEPRINTTOFILE
                | PD_USEDEVMODECOPIESANDCOLLATE;
            let confirmed = PrintDlgW(&mut dlg) != 0;
            let error = if confirmed { 0 } else { CommDlgExtendedError() };
            if !dlg.hDevMode.is_null() {
                GlobalFree(dlg.hDevMode);
            }
            if !dlg.hDevNames.is_null() {
                GlobalFree(dlg.hDevNames);
            }
            if !confirmed {
                if !dlg.hDC.is_null() {
                    DeleteDC(dlg.hDC);
                }
                return if error == 0 {
                    Ok(())
                } else {
                    Err(format!("Print dialog error: {error:#x}"))
                };
            }
            let hdc = dlg.hDC;
            if hdc.is_null() {
                return Err("No printer device context was returned.".into());
            }
            let ret = send(hdc, title, text);
            DeleteDC(hdc);
            ret
        }
    }
    unsafe fn send(hdc: HDC, title: &str, text: &str) -> Result<(), String> {
        let margin_x = GetDeviceCaps(hdc, LOGPIXELSX as i32) / 3;
        let margin_y = GetDeviceCaps(hdc, LOGPIXELSY as i32) / 3;
        let width = GetDeviceCaps(hdc, HORZRES as i32) - 2 * margin_x;
        let bottom = GetDeviceCaps(hdc, VERTRES as i32) - margin_y;
        let mut metrics = SIZE { cx: 0, cy: 0 };
        if width <= 0
            || bottom <= margin_y
            || GetTextExtentPoint32W(hdc, [b'M' as u16].as_ptr(), 1, &mut metrics) == 0
        {
            return Err("Could not measure the printer's page or font.".into());
        }
        let line_height = (metrics.cy * 5 / 4).max(1);
        let title: Vec<u16> = title
            .encode_utf16()
            .map(|c| if c == 0 { b' ' as u16 } else { c })
            .chain(std::iter::once(0))
            .collect();
        let info = DOCINFOW {
            cbSize: size_of::<DOCINFOW>() as i32,
            lpszDocName: title.as_ptr(),
            lpszOutput: null(),
            lpszDatatype: null(),
            fwType: 0,
        };
        if StartDocW(hdc, &info) <= 0 {
            return Err("Could not start the print job.".into());
        }
        let result = pages(hdc, text, margin_x, margin_y, bottom, width, line_height);
        if result.is_err() {
            AbortDoc(hdc);
            return result;
        }
        if EndDoc(hdc) <= 0 {
            return Err("Could not complete the print job.".into());
        }
        Ok(())
    }

    unsafe fn pages(
        hdc: HDC,
        text: &str,
        x: i32,
        top: i32,
        bottom: i32,
        width: i32,
        lh: i32,
    ) -> Result<(), String> {
        let normalized = text
            .replace("\r\n", "\n")
            .replace('\r', "\n")
            .replace('\t', "    ");
        for logical_page in normalized.split('\u{000c}') {
            if StartPage(hdc) <= 0 {
                return Err("Could not start a print page.".into());
            }
            let mut y = top;
            let mut render = |buf: &[u16]| -> Result<(), String> {
                if y + lh > bottom && y > top {
                    if EndPage(hdc) <= 0 || StartPage(hdc) <= 0 {
                        return Err("Could not advance to the next print page.".into());
                    }
                    y = top;
                }
                if !buf.is_empty() && TextOutW(hdc, x, y, buf.as_ptr(), buf.len() as i32) == 0 {
                    return Err("Could not render document text.".into());
                }
                y += lh;
                Ok(())
            };
            for line in logical_page.split('\n') {
                let mut buf = Vec::new();
                for g in line.graphemes(true) {
                    let previous = buf.len();
                    buf.extend(g.encode_utf16());
                    let mut measured = SIZE { cx: 0, cy: 0 };
                    if GetTextExtentPoint32W(hdc, buf.as_ptr(), buf.len() as i32, &mut measured)
                        == 0
                    {
                        return Err("Could not measure document text.".into());
                    }
                    if measured.cx > width && previous > 0 {
                        render(&buf[..previous])?;
                        buf.drain(..previous);
                    }
                }
                render(&buf)?;
            }
            if EndPage(hdc) <= 0 {
                return Err("Could not finish a print page.".into());
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn preserves_arguments_without_shell_interpretation() {
        assert_eq!(
            parse_arguments(r#""a b" 'c d' "" a;echo $(not-expanded) C:\work\file"#).unwrap(),
            [
                "a b",
                "c d",
                "",
                "a;echo",
                "$(not-expanded)",
                r"C:\work\file"
            ]
        );
        assert!(parse_arguments("\"not closed").is_err());
    }
    #[test]
    fn substitutes_after_parsing_even_with_spaces_in_path() {
        let input =
            parse_arguments(r#"--file="$(FULL_CURRENT_PATH)" "$(CURRENT_DIRECTORY)" literal"#)
                .unwrap();
        assert_eq!(input.len(), 3);
        let file = if cfg!(windows) {
            Path::new(r"C:\work space\sample.txt")
        } else {
            Path::new("/work space/sample.txt")
        };
        let expanded = input
            .iter()
            .map(|arg| expand(arg, Some(file)).unwrap())
            .collect::<Vec<_>>();
        assert_eq!(expanded[0], format!("--file={}", file.display()).as_str());
        assert_eq!(expanded[1], file.parent().unwrap().as_os_str());
        assert_eq!(expanded[2], "literal");
        assert!(expand("$(FULL_CURRENT_PATH)", None).is_err());
    }
}

/// Checks a named file from a legacy session only after the user approves the
/// list. Never follow symbolic links, Windows reparse points, or mapped drives.
pub fn safe_import_file(path: &Path) -> bool {
    safe_local_file(path, false)
}

/// Automatic detection excludes removable, optical, remote and reparse-point paths.
pub fn safe_watch_file(path: &Path) -> bool {
    #[cfg(target_os = "linux")]
    if !watch_mount_is_local(path) {
        return false;
    }
    safe_local_file(path, true)
}

#[cfg(target_os = "linux")]
fn watch_mount_is_local(path: &Path) -> bool {
    use std::{ffi::OsStr, io::Read, os::unix::ffi::OsStrExt};
    if !path.is_absolute() {
        return false;
    }
    // Consult the locally generated mount table before probing the target,
    // including when a remote mount is embedded within an ordinary path.
    let mut bytes = Vec::new();
    if std::fs::File::open("/proc/self/mountinfo")
        .and_then(|file| file.take(1024 * 1024 + 1).read_to_end(&mut bytes))
        .is_err()
        || bytes.len() > 1024 * 1024
    {
        return false;
    }
    let decode_path = |value: &[u8]| -> Option<Vec<u8>> {
        let mut result = Vec::with_capacity(value.len());
        let mut i = 0;
        while i < value.len() {
            if value[i] == b'\\' {
                let [a, b, c] = value.get(i + 1..i + 4)? else {
                    return None;
                };
                if !(b'0'..=b'3').contains(a)
                    || ![b, c].into_iter().all(|d| (b'0'..=b'7').contains(d))
                {
                    return None;
                }
                result.push((a - b'0') * 64 + (b - b'0') * 8 + (c - b'0'));
                i += 4;
            } else {
                result.push(value[i]);
                i += 1;
            }
        }
        Some(result)
    };
    let mut found = false;
    for row in bytes.split(|&b| b == b'\n').filter(|row| !row.is_empty()) {
        let cols: Vec<_> = row.split(|&b| b == b' ').collect();
        let Some(mount) = cols.get(4).and_then(|s| decode_path(s)) else {
            return false;
        };
        if !path.starts_with(OsStr::from_bytes(&mount)) {
            continue;
        }
        let Some(kind) = cols
            .iter()
            .skip(6)
            .position(|&col| col == b"-")
            .and_then(|separator| cols.get(separator + 7))
        else {
            return false;
        };
        if !matches!(
            *kind,
            b"ext2"
                | b"ext3"
                | b"ext4"
                | b"xfs"
                | b"btrfs"
                | b"tmpfs"
                | b"overlay"
                | b"f2fs"
                | b"ntfs3"
                | b"zfs"
        ) {
            return false;
        }
        found = true;
    }
    found
}

fn safe_local_file(path: &Path, fixed_only: bool) -> bool {
    safe_local_kind(path, fixed_only, false)
}
/// Strict data-import guards for user-selected local folders/files, including each parent.
pub fn safe_import_directory(path: &Path) -> bool {
    plugin_mount(path) && safe_local_kind(path, false, true)
}
pub fn safe_plugin_file(path: &Path) -> bool {
    plugin_mount(path) && safe_local_kind(path, false, false)
}
fn plugin_mount(path: &Path) -> bool {
    if !path.is_absolute()
        || path
            .components()
            .any(|c| c == std::path::Component::ParentDir)
    {
        return false;
    }
    #[cfg(target_os = "linux")]
    {
        return watch_mount_is_local(path);
    }
    #[cfg(target_os = "macos")]
    {
        use std::{ffi::CString, mem::MaybeUninit, os::unix::ffi::OsStrExt};
        let Ok(c) = CString::new(path.as_os_str().as_bytes()) else {
            return false;
        };
        let mut v = MaybeUninit::<libc::statfs>::uninit();
        // SAFETY: NUL-terminated path, struct initialized only on success.
        return unsafe {
            libc::statfs(c.as_ptr(), v.as_mut_ptr()) == 0
                && (v.assume_init().f_flags & libc::MNT_LOCAL as u32) != 0
        };
    }
    #[cfg(windows)]
    {
        true
    } // drive type and every reparse attribute are checked below.
    #[cfg(not(any(windows, target_os = "macos", target_os = "linux")))]
    {
        false
    }
}
fn safe_local_kind(path: &Path, _fixed_only: bool, directory: bool) -> bool {
    use std::path::Component;
    if !path.is_absolute() || path.components().any(|c| c == Component::ParentDir) {
        return false;
    }
    #[cfg(windows)]
    {
        use std::path::Prefix;
        use windows_sys::Win32::{
            Storage::FileSystem::GetDriveTypeW,
            System::WindowsProgramming::{
                DRIVE_CDROM, DRIVE_FIXED, DRIVE_RAMDISK, DRIVE_REMOVABLE,
            },
        };
        let Some(Component::Prefix(prefix)) = path.components().next() else {
            return false;
        };
        let (Prefix::Disk(letter) | Prefix::VerbatimDisk(letter)) = prefix.kind() else {
            return false;
        };
        if path
            .components()
            .any(|c| matches!(c, Component::Normal(name) if legacy_nonfile_windows_name(name)))
        {
            return false;
        }
        let drive = [u16::from(letter), u16::from(b':'), u16::from(b'\\'), 0];
        // SAFETY: the stack buffer is a NUL-terminated drive root such as C:\.
        let drive_type = unsafe { GetDriveTypeW(drive.as_ptr()) };
        if if _fixed_only {
            drive_type != DRIVE_FIXED
        } else {
            !matches!(
                drive_type,
                DRIVE_FIXED | DRIVE_REMOVABLE | DRIVE_CDROM | DRIVE_RAMDISK
            )
        } {
            return false;
        }
    }
    let parents = path
        .ancestors()
        .filter(|p| p.has_root())
        .collect::<Vec<_>>();
    for (index, component) in parents.into_iter().enumerate().rev() {
        let Ok(meta) = std::fs::symlink_metadata(component) else {
            return false;
        };
        if meta.file_type().is_symlink()
            || (index == 0
                && if directory {
                    !meta.is_dir()
                } else {
                    !meta.is_file()
                })
            || (index != 0 && !meta.is_dir())
        {
            return false;
        }
        #[cfg(windows)]
        {
            use std::os::windows::fs::MetadataExt;
            use windows_sys::Win32::Storage::FileSystem::FILE_ATTRIBUTE_REPARSE_POINT;
            if meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
                return false;
            }
        }
    }
    true
}

#[cfg(any(windows, test))]
fn legacy_nonfile_windows_name(name: &std::ffi::OsStr) -> bool {
    // https://learn.microsoft.com/windows/win32/fileio/naming-a-file
    let name = name.to_string_lossy();
    let stem = name
        .split('.')
        .next()
        .unwrap_or_default()
        .trim_end()
        .to_ascii_uppercase();
    name.contains(':')
        || matches!(
            stem.as_str(),
            "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$"
        )
        || ["COM", "LPT"].into_iter().any(|prefix| {
            let Some(index) = stem.strip_prefix(prefix) else {
                return false;
            };
            matches!(
                index,
                "0" | "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" | "¹" | "²" | "³"
            )
        })
}

#[cfg(test)]
mod legacy_import_tests {
    use super::safe_import_file;
    use std::path::Path;
    #[test]
    fn blocks_windows_device_names_without_resolving_them() {
        for name in [
            "NUL",
            "nul.txt",
            "coM².txt",
            "LPT1",
            "AUX .dat",
            "file:stream",
        ] {
            assert!(super::legacy_nonfile_windows_name(std::ffi::OsStr::new(
                name
            )));
        }
        for name in ["new.txt", "auxiliary.txt", "Com10.md", "文档.txt"] {
            assert!(!super::legacy_nonfile_windows_name(std::ffi::OsStr::new(
                name
            )));
        }
    }

    #[test]
    fn validates_local_entire_path_before_legacy_import() {
        let drive_root = std::env::temp_dir().canonicalize().unwrap();
        assert!(!safe_import_file(&drive_root));
        assert!(!safe_import_file(Path::new("relative.txt")));
        assert!(!safe_import_file(
            &drive_root.join("x").join("..").join("fixture")
        ));
        #[cfg(unix)]
        {
            let file = std::env::current_exe().unwrap().canonicalize().unwrap();
            assert!(safe_import_file(&file));
        }
        #[cfg(windows)]
        {
            assert!(!safe_import_file(Path::new(
                r"\\placeholder.invalid\share\file.txt"
            )));
            assert!(!safe_import_file(Path::new(r"\\.\NUL")));
        }
    }
}

/// Validate the opened handle before a plugin text import reads its contents.
/// Unix descriptor-relative opens already reject symlinks. macOS also checks
/// the opened mount; Windows compares the normalized handle path to the exact
/// selected local path, preventing an ancestor reparse substitution.
pub fn safe_opened_plugin_file(path: &Path, file: &std::fs::File) -> bool {
    safe_opened_local_file(path, file, false)
}

/// The editor itself consumes selected background image bytes. No guest
/// receives the path or contents. Unlike the guest-text import policy, a
/// Windows chooser or profile can legitimately use a DOS 8.3 spelling.
/// Preserve the same drive, path components, regular-file and reparse guards.
pub fn safe_opened_background_file(path: &Path, file: &std::fs::File) -> bool {
    safe_opened_local_file(path, file, true)
}

fn safe_opened_local_file(path: &Path, file: &std::fs::File, allow_dos_alias: bool) -> bool {
    #[cfg(not(windows))]
    let _ = allow_dos_alias;
    if !file.metadata().is_ok_and(|m| m.is_file()) {
        return false;
    }
    #[cfg(target_os = "linux")]
    {
        use std::os::unix::fs::MetadataExt;
        let _ = path;
        file.metadata().is_ok_and(|meta| meta.nlink() == 1)
    }
    #[cfg(target_os = "macos")]
    {
        use std::{
            mem::MaybeUninit,
            os::{fd::AsRawFd, unix::fs::MetadataExt},
        };
        if !file.metadata().is_ok_and(|meta| meta.nlink() == 1) {
            return false;
        }
        let _ = path;
        let mut stat = MaybeUninit::<libc::statfs>::uninit();
        // SAFETY: valid open descriptor, struct initialized only on success.
        unsafe {
            libc::fstatfs(file.as_raw_fd(), stat.as_mut_ptr()) == 0
                && (stat.assume_init().f_flags & libc::MNT_LOCAL as u32) != 0
        }
    }
    #[cfg(windows)]
    {
        use std::{
            ffi::OsString,
            os::windows::{
                ffi::{OsStrExt, OsStringExt},
                io::AsRawHandle,
            },
            path::{Component, Prefix},
        };
        use windows_sys::Win32::Storage::FileSystem::{
            GetFileInformationByHandle, GetFileType, GetFinalPathNameByHandleW, GetLongPathNameW,
            BY_HANDLE_FILE_INFORMATION, FILE_TYPE_DISK,
        };
        let handle = file.as_raw_handle();
        if unsafe { GetFileType(handle) } != FILE_TYPE_DISK {
            return false;
        }
        let mut info = std::mem::MaybeUninit::<BY_HANDLE_FILE_INFORMATION>::uninit();
        if unsafe { GetFileInformationByHandle(handle, info.as_mut_ptr()) } == 0 {
            return false;
        }
        let info = unsafe { info.assume_init() };
        if info.nNumberOfLinks != 1 || info.dwFileAttributes & 0x400 != 0 {
            return false;
        }
        let mut buf = vec![0u16; 32768];
        let n = unsafe { GetFinalPathNameByHandleW(handle, buf.as_mut_ptr(), buf.len() as u32, 0) }
            as usize;
        if n == 0 || n >= buf.len() {
            return false;
        }
        let actual = std::path::PathBuf::from(OsString::from_wide(&buf[..n]));
        let normalize = |p: &Path| -> Option<Vec<Vec<u16>>> {
            let mut out = Vec::new();
            for c in p.components() {
                match c {
                    Component::Prefix(prefix) => match prefix.kind() {
                        Prefix::Disk(ch) | Prefix::VerbatimDisk(ch) => {
                            out.push(vec![u16::from(ch.to_ascii_lowercase())])
                        }
                        _ => return None,
                    },
                    Component::RootDir => {}
                    Component::Normal(s) => out.push(
                        s.encode_wide()
                            .map(|u| if (65..=90).contains(&u) { u + 32 } else { u })
                            .collect(),
                    ),
                    _ => return None,
                }
            }
            Some(out)
        };
        let (Some(expected), Some(opened)) = (normalize(path), normalize(&actual)) else {
            return false;
        };
        if expected == opened {
            return true;
        }
        // A temporary directory may be supplied as C:\Users\RUNNER~1 while
        // GetFinalPathNameByHandleW reports its long spelling. Expand name
        // aliases, not links: never canonicalize through a reparse point, and
        // leave the guest text import path policy strictly unchanged.
        if !allow_dos_alias
            || !expected.iter().any(|part| part.contains(&u16::from(b'~')))
            || !safe_plugin_file(path)
            || !safe_plugin_file(&actual)
        {
            return false;
        }
        let wide: Vec<_> = path.as_os_str().encode_wide().chain([0]).collect();
        if wide[..wide.len() - 1].contains(&0) {
            return false;
        }
        let mut long = vec![0u16; 32768];
        // SAFETY: the input path and output buffer remain valid during the call.
        let count = unsafe { GetLongPathNameW(wide.as_ptr(), long.as_mut_ptr(), long.len() as u32) }
            as usize;
        if count == 0 || count >= long.len() {
            return false;
        }
        let expanded = std::path::PathBuf::from(OsString::from_wide(&long[..count]));
        let Some(expanded_parts) = normalize(&expanded) else {
            return false;
        };
        expanded_parts == opened
            && expected.len() == expanded_parts.len()
            && expected
                .iter()
                .zip(&expanded_parts)
                .all(|(short, full)| short == full || short.contains(&u16::from(b'~')))
            && safe_plugin_file(&expanded)
            && safe_plugin_file(path)
    }
    #[cfg(not(any(target_os = "linux", target_os = "macos", windows)))]
    {
        let _ = path;
        false
    }
}
