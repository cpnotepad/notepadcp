use crate::{CoreError, Document};
use std::{
    fs::{self},
    io::{Read, Write},
    path::{Path, PathBuf},
};

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub enum Encoding {
    #[default]
    Utf8,
    Utf8Bom,
    Utf16Le,
    Utf16Be,
    Windows1252,
    Gbk,
    Big5,
    ShiftJis,
}
impl Encoding {
    pub const ALL: [Self; 8] = [
        Self::Utf8,
        Self::Utf8Bom,
        Self::Utf16Le,
        Self::Utf16Be,
        Self::Windows1252,
        Self::Gbk,
        Self::Big5,
        Self::ShiftJis,
    ];
    pub fn label(self) -> &'static str {
        match self {
            Self::Utf8 => "UTF-8",
            Self::Utf8Bom => "UTF-8 BOM",
            Self::Utf16Le => "UTF-16 LE",
            Self::Utf16Be => "UTF-16 BE",
            Self::Windows1252 => "Windows-1252",
            Self::Gbk => "GBK",
            Self::Big5 => "Big5",
            Self::ShiftJis => "Shift JIS",
        }
    }
    fn legacy(self) -> Option<&'static encoding_rs::Encoding> {
        Some(match self {
            Self::Windows1252 => encoding_rs::WINDOWS_1252,
            Self::Gbk => encoding_rs::GBK,
            Self::Big5 => encoding_rs::BIG5,
            Self::ShiftJis => encoding_rs::SHIFT_JIS,
            _ => return None,
        })
    }
}
pub fn decode(bytes: &[u8], requested: Option<Encoding>) -> Result<(String, Encoding), CoreError> {
    use Encoding::*;
    let e = requested.unwrap_or_else(|| {
        if bytes.starts_with(&[0xef, 0xbb, 0xbf]) {
            Utf8Bom
        } else if bytes.starts_with(&[0xff, 0xfe]) {
            Utf16Le
        } else if bytes.starts_with(&[0xfe, 0xff]) {
            Utf16Be
        } else if std::str::from_utf8(bytes).is_ok() {
            Utf8
        } else {
            Windows1252
        }
    });
    let s = match e {
        Utf8 | Utf8Bom => {
            let b = if e == Utf8Bom {
                bytes.strip_prefix(&[0xef, 0xbb, 0xbf]).unwrap_or(bytes)
            } else {
                bytes
            };
            std::str::from_utf8(b)
                .map_err(|_| CoreError::Encoding(e))?
                .into()
        }
        Utf16Le | Utf16Be => {
            let bom = if e == Utf16Le {
                [0xff, 0xfe]
            } else {
                [0xfe, 0xff]
            };
            let b = bytes.strip_prefix(&bom).unwrap_or(bytes);
            if b.len() % 2 != 0 {
                return Err(CoreError::Encoding(e));
            }
            let units: Vec<_> = b
                .as_chunks::<2>()
                .0
                .iter()
                .map(|s| {
                    let b = *s;
                    if e == Utf16Le {
                        u16::from_le_bytes(b)
                    } else {
                        u16::from_be_bytes(b)
                    }
                })
                .collect();
            String::from_utf16(&units).map_err(|_| CoreError::Encoding(e))?
        }
        _ => e
            .legacy()
            .unwrap()
            .decode_without_bom_handling_and_without_replacement(bytes)
            .ok_or(CoreError::Encoding(e))?
            .into_owned(),
    };
    Ok((s, e))
}
pub fn encode(text: &str, e: Encoding) -> Result<Vec<u8>, CoreError> {
    use Encoding::*;
    Ok(match e {
        Utf8 => text.as_bytes().to_vec(),
        Utf8Bom => {
            let mut b = vec![0xef, 0xbb, 0xbf];
            b.extend(text.as_bytes());
            b
        }
        Utf16Le | Utf16Be => {
            let mut b = if e == Utf16Le {
                vec![0xff, 0xfe]
            } else {
                vec![0xfe, 0xff]
            };
            for unit in text.encode_utf16() {
                b.extend(if e == Utf16Le {
                    unit.to_le_bytes()
                } else {
                    unit.to_be_bytes()
                });
            }
            b
        }
        _ => {
            let (bytes, _, errors) = e.legacy().unwrap().encode(text);
            let decoded = e
                .legacy()
                .unwrap()
                .decode_without_bom_handling_and_without_replacement(&bytes);
            if errors || decoded.as_deref() != Some(text) {
                return Err(CoreError::Encoding(e));
            }
            bytes.into_owned()
        }
    })
}
fn normalized(path: &Path) -> Result<PathBuf, CoreError> {
    let parent = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let name = path.file_name().ok_or(CoreError::NoPath)?;
    Ok(fs::canonicalize(parent)?.join(name))
}
fn check(path: &Path, expected: Option<blake3::Hash>) -> Result<(), CoreError> {
    match fs::symlink_metadata(path) {
        Ok(m) if m.is_file() && expected.is_some() => {
            if Some(blake3::hash(&fs::read(path)?)) == expected {
                return Ok(());
            }
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound && expected.is_none() => return Ok(()),
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(e.into()),
        _ => {}
    }
    Err(CoreError::FileConflict(path.into()))
}
fn atomic_write(
    path: &Path,
    bytes: &[u8],
    expected: Option<blake3::Hash>,
) -> Result<(), CoreError> {
    atomic_write_with_identity(path, bytes, expected, None)
}
fn atomic_write_with_identity(
    path: &Path,
    bytes: &[u8],
    expected: Option<blake3::Hash>,
    identity: Option<FileId>,
) -> Result<(), CoreError> {
    let check_identity = || {
        if let Some(expected_id) = identity {
            if file_id(path)? != expected_id {
                return Err(CoreError::FileConflict(path.into()));
            }
        }
        Ok(())
    };
    check_identity()?;
    check(path, expected)?;
    let parent = path.parent().ok_or(CoreError::NoPath)?;
    let mut tmp = tempfile::NamedTempFile::new_in(parent)?;
    tmp.write_all(bytes)?;
    if expected.is_some() {
        tmp.as_file()
            .set_permissions(fs::metadata(path)?.permissions())?;
    }
    tmp.as_file().sync_all()?;
    check(path, expected)?;
    // A reviewed overwrite must still refer to the same filesystem
    // identity after the potentially slow temporary write and hash check.
    // No portable OS API atomically combines this check with rename; a
    // concurrently hostile external replacement remains a limitation.
    check_identity()?;
    let result = if expected.is_some() {
        tmp.persist(path)
    } else {
        tmp.persist_noclobber(path)
    };
    result.map_err(|e| {
        if e.error.kind() == std::io::ErrorKind::AlreadyExists {
            CoreError::FileConflict(path.into())
        } else {
            e.error.into()
        }
    })?;
    // Directory fsync is not available portably; on Unix it strengthens rename durability.
    #[cfg(unix)]
    let _ = fs::File::open(parent).and_then(|dir| dir.sync_all());
    Ok(())
}
/// One explicitly reviewed destination and its pre-confirmation disk content.
#[derive(Debug)]
pub struct CopyOverwrite {
    path: PathBuf,
    hash: blake3::Hash,
    identity: FileId,
}
impl CopyOverwrite {
    pub fn inspect(path: &Path) -> Result<Self, CoreError> {
        let path = command_destination(path)?;
        if !fs::symlink_metadata(&path)?.is_file() {
            return Err(CoreError::FileConflict(path));
        }
        let identity = file_id(&path)?;
        let hash = blake3::hash(&fs::read(&path)?);
        Ok(Self {
            path,
            hash,
            identity,
        })
    }
}

/// Host-only identity guard for an export snapshot. A later save dialog
/// must not overwrite the original/open document via a renamed hard link,
/// even when the corresponding editor tab has already been closed.
#[derive(Debug)]
pub struct ProtectedExportFile {
    path: PathBuf,
    original: Option<FileId>,
    observed: Option<FileId>,
}
/// Compare filenames, including the name of an original which has been moved
/// or deleted. On commonly case-insensitive systems, false positives are
/// preferable to letting an export recreate/overwrite the protected name.
fn protected_names_match(a: &Path, b: &Path) -> std::io::Result<bool> {
    if a == b {
        return Ok(true);
    }
    #[cfg(windows)]
    {
        use std::{
            os::windows::ffi::OsStrExt,
            path::{Component, Prefix},
        };
        use windows_sys::Win32::Globalization::{CompareStringOrdinal, CSTR_EQUAL};
        let comparable = |p: &Path| -> Vec<u16> {
            let wide: Vec<_> = p.as_os_str().encode_wide().collect();
            // A recovered document may have recorded a DOS/UNC path before
            // normalization. Recognize the corresponding verbatim form
            // lexically, without opening that recovery source.
            match p.components().next() {
                Some(Component::Prefix(prefix)) => match prefix.kind() {
                    Prefix::VerbatimDisk(_) => wide[4..].to_vec(),
                    Prefix::VerbatimUNC(_, _) => {
                        let mut ordinary = vec![b'\\' as u16, b'\\' as u16];
                        ordinary.extend_from_slice(&wide[8..]);
                        ordinary
                    }
                    _ => wide,
                },
                _ => wide,
            }
        };
        let a = comparable(a);
        let b = comparable(b);
        let len = |s: &[u16]| -> std::io::Result<i32> {
            i32::try_from(s.len()).map_err(|_| std::io::ErrorKind::InvalidInput.into())
        };
        // Native ordinal casing matches Windows filename comparison without
        // lossy UTF-8 conversion. Both UTF-16 buffers live through the call.
        let result = unsafe { CompareStringOrdinal(a.as_ptr(), len(&a)?, b.as_ptr(), len(&b)?, 1) };
        if result == 0 {
            return Err(std::io::Error::last_os_error());
        }
        Ok(result == CSTR_EQUAL)
    }
    #[cfg(target_os = "macos")]
    {
        Ok(a.to_string_lossy().to_lowercase() == b.to_string_lossy().to_lowercase())
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    Ok(false)
}
impl ProtectedExportFile {
    pub fn conflicts(&self, target: &Path) -> Result<bool, CoreError> {
        // The original may have disappeared. Canonicalize only the target
        // parent, as for the actual save: Windows' canonical path has the
        // extended-length prefix while a picker can supply a normal path.
        // Never require the final file to exist just to protect its name,
        // and never probe an unverified detached recovery source.
        if protected_names_match(&self.path, target)? {
            return Ok(true);
        }
        let target = command_destination(target)?;
        if protected_names_match(&self.path, &target)? {
            return Ok(true);
        }
        // A detached draft has no trustworthy parent path or source identity.
        // The user-selected parent can resolve a junction or a short spelling;
        // do not follow the archived parent merely to compare it. Require a new
        // leaf for an export until the original is explicitly verified again.
        if self.original.is_none() && self.observed.is_none() {
            if let (Some(source), Some(chosen)) = (self.path.file_name(), target.file_name()) {
                if protected_names_match(Path::new(source), Path::new(chosen))? {
                    return Ok(true);
                }
            }
        }
        let identity = match file_id(&target) {
            Ok(identity) => identity,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(false),
            Err(e) => return Err(e.into()),
        };
        // A recovered or unsupported file may not have a verified identity.
        // Refuse an existing-target overwrite rather than assuming it is
        // unrelated. This doesn't block creating a new file at a new path.
        Ok(self.original.is_none() && self.observed.is_none()
            || self.original == Some(identity)
            || self.observed == Some(identity))
    }
}

impl Document {
    pub fn export_file_guard(&self) -> Option<ProtectedExportFile> {
        let path = self.path.as_ref().or(self.recovery_source.as_ref())?;
        // Attached document paths are known from an explicit Open/Save.
        // A detached recovery path is unverified: do not probe it, let
        // the conservative unresolved-identity guard reject overwrites.
        let observed = if self.path.is_some() {
            file_id(path).ok()
        } else {
            None
        };
        Some(ProtectedExportFile {
            path: path.clone(),
            original: self.disk_identity,
            observed,
        })
    }
}

#[cfg(unix)]
pub(crate) type FileId = (u64, u64);
#[cfg(windows)]
pub(crate) type FileId = (u64, [u8; 16]);
#[cfg(not(any(unix, windows)))]
pub(crate) type FileId = ();

fn command_destination(path: &Path) -> Result<PathBuf, CoreError> {
    #[cfg(windows)]
    if path
        .file_name()
        .is_some_and(|name| name.to_string_lossy().contains(':'))
    {
        // Do not treat NTFS alternate streams as independent documents.
        return Err(std::io::Error::from(std::io::ErrorKind::InvalidInput).into());
    }
    normalized(path)
}

/// Exact path or filesystem identity, including hard links. If an existing
/// path's identity cannot be determined, fail rather than risk clobbering it.
pub fn same_file(a: &Path, b: &Path) -> std::io::Result<bool> {
    if a == b {
        return Ok(true);
    }
    match (file_id(a), file_id(b)) {
        (Ok(a), Ok(b)) => Ok(a == b),
        (Err(e), _) | (_, Err(e)) if e.kind() == std::io::ErrorKind::NotFound => Ok(false),
        (Err(e), _) | (_, Err(e)) => Err(e),
    }
}

#[cfg(unix)]
fn file_id(path: &Path) -> std::io::Result<FileId> {
    use std::os::unix::fs::MetadataExt;
    let m = fs::metadata(path)?;
    Ok((m.dev(), m.ino()))
}

#[cfg(windows)]
fn file_id(path: &Path) -> std::io::Result<FileId> {
    let file = fs::File::open(path)?;
    windows_file_id(&file)
}

#[cfg(windows)]
fn windows_file_id(file: &fs::File) -> std::io::Result<FileId> {
    use std::{mem::MaybeUninit, os::windows::io::AsRawHandle};
    use windows_sys::Win32::Storage::FileSystem::{
        FileIdInfo, GetFileInformationByHandleEx, FILE_ID_INFO,
    };
    let mut id = MaybeUninit::<FILE_ID_INFO>::uninit();
    // The file handle and output storage remain valid for the duration of the call.
    if unsafe {
        GetFileInformationByHandleEx(
            file.as_raw_handle(),
            FileIdInfo,
            id.as_mut_ptr().cast(),
            std::mem::size_of::<FILE_ID_INFO>() as u32,
        )
    } == 0
    {
        return Err(std::io::Error::last_os_error());
    }
    // A successful call initialized the entire FILE_ID_INFO.
    let id = unsafe { id.assume_init() };
    Ok((id.VolumeSerialNumber, id.FileId.Identifier))
}

#[cfg(not(any(unix, windows)))]
fn file_id(path: &Path) -> std::io::Result<FileId> {
    fs::metadata(path)?;
    Err(std::io::ErrorKind::Unsupported.into())
}

#[cfg(any(target_os = "linux", target_os = "android", target_vendor = "apple"))]
fn rename_exclusive(source: &Path, target: &Path) -> std::io::Result<()> {
    use rustix::fs::{renameat_with, RenameFlags, CWD};
    renameat_with(CWD, source, CWD, target, RenameFlags::NOREPLACE).map_err(Into::into)
}

#[cfg(windows)]
fn rename_exclusive(source: &Path, target: &Path) -> std::io::Result<()> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Storage::FileSystem::MoveFileExW;
    let wide = |path: &Path| -> std::io::Result<Vec<u16>> {
        let mut result: Vec<u16> = path.as_os_str().encode_wide().collect();
        if result.contains(&0) {
            return Err(std::io::ErrorKind::InvalidInput.into());
        }
        result.push(0);
        Ok(result)
    };
    let source = wide(source)?;
    let target = wide(target)?;
    // Terminated UTF-16 buffers remain alive. Zero flags disallow overwrite
    // and cross-volume copy, so no remove-then-rename fallback is possible.
    if unsafe { MoveFileExW(source.as_ptr(), target.as_ptr(), 0) } != 0 {
        Ok(())
    } else {
        Err(std::io::Error::last_os_error())
    }
}

#[cfg(not(any(
    windows,
    target_os = "linux",
    target_os = "android",
    target_vendor = "apple"
)))]
fn rename_exclusive(_: &Path, _: &Path) -> std::io::Result<()> {
    Err(std::io::ErrorKind::Unsupported.into())
}

/// Cheap on-disk identity, sufficient to decide whether a background read
/// is needed. Deliberately not a replacement for the save conflict hash.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DiskMarker {
    len: u64,
    modified: Option<std::time::SystemTime>,
    identity: (u64, u64),
    #[cfg(windows)]
    windows_id: Option<FileId>,
}
impl DiskMarker {
    /// Last known modification time captured while opening, saving or
    /// observing this file. Reading it does not probe the filesystem again.
    pub fn modified_time(&self) -> Option<std::time::SystemTime> {
        self.modified
    }

    fn from_metadata(meta: &fs::Metadata) -> Self {
        #[cfg(unix)]
        let identity = {
            use std::os::unix::fs::MetadataExt;
            // Keep the order identical to FileId in file_id(): a document
            // accepted from the watch worker retains its actual identity.
            (meta.dev(), meta.ino())
        };
        #[cfg(windows)]
        let identity = {
            use std::os::windows::fs::MetadataExt;
            (meta.creation_time(), meta.last_write_time())
        };
        #[cfg(not(any(unix, windows)))]
        let identity = (0, 0);
        Self {
            len: meta.len(),
            modified: meta.modified().ok(),
            identity,
            #[cfg(windows)]
            windows_id: None,
        }
    }

    fn from_open(file: &fs::File) -> std::io::Result<Self> {
        let m = file.metadata()?;
        if !regular_watch_metadata(&m) {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidInput,
                "not a regular file",
            ));
        }
        let marker = Self::from_metadata(&m);
        #[cfg(windows)]
        {
            Ok(Self {
                windows_id: Some(windows_file_id(file)?),
                ..marker
            })
        }
        #[cfg(not(windows))]
        Ok(marker)
    }

    pub fn probe(path: &Path) -> Option<Self> {
        let m = fs::symlink_metadata(path).ok()?;
        if !regular_watch_metadata(&m) {
            return None;
        }
        #[cfg(windows)]
        {
            use std::os::windows::fs::OpenOptionsExt;
            use windows_sys::Win32::Storage::FileSystem::{
                FILE_FLAG_OPEN_REPARSE_POINT, FILE_READ_ATTRIBUTES,
            };
            let file = fs::OpenOptions::new()
                .access_mode(FILE_READ_ATTRIBUTES)
                .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
                .open(path)
                .ok()?;
            Self::from_open(&file).ok()
        }
        #[cfg(not(windows))]
        Some(Self::from_metadata(&m))
    }
}

fn regular_watch_metadata(meta: &fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        use windows_sys::Win32::Storage::FileSystem::FILE_ATTRIBUTE_REPARSE_POINT;
        if meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
            return false;
        }
    }
    meta.is_file() && !meta.file_type().is_symlink()
}

/// Reject unusual/mapped filesystems for automatic content reads. Explicit
/// user-driven Open/Reload retains existing support for such files.
pub fn local_watch_volume(path: &Path) -> bool {
    #[cfg(any(target_os = "linux", target_os = "android"))]
    {
        rustix::fs::statfs(path).is_ok_and(|s| watch_linux_type(s.f_type as u32))
    }
    #[cfg(target_vendor = "apple")]
    {
        // Darwin MNT_LOCAL, including local APFS/HFS volumes.
        rustix::fs::statfs(path).is_ok_and(|s| s.f_flags & 0x1000 != 0)
    }
    #[cfg(windows)]
    {
        // The platform guard checks the drive type and all path components.
        let _ = path;
        true
    }
    #[cfg(not(any(
        windows,
        target_os = "linux",
        target_os = "android",
        target_vendor = "apple"
    )))]
    {
        let _ = path;
        false
    }
}

#[cfg(any(target_os = "linux", target_os = "android"))]
fn watch_linux_type(magic: u32) -> bool {
    matches!(
        magic,
        0xEF53
            | 0x5846_5342
            | 0x9123_683E
            | 0x0102_1994
            | 0x794C_7630
            | 0xF2F5_2010
            | 0x5346_544E
            | 0x2FC1_2FC1
    )
}

#[cfg(windows)]
fn watch_handle_path_matches(file: &fs::File, expected: &Path) -> bool {
    use std::{
        os::windows::{ffi::OsStringExt, io::AsRawHandle},
        path::{Component, Prefix},
    };
    use windows_sys::Win32::Storage::FileSystem::GetFinalPathNameByHandleW;
    let mut path = vec![0_u16; 32_768];
    // SAFETY: the handle is live and the buffer is writable for its advertised length.
    let n = unsafe {
        GetFinalPathNameByHandleW(
            file.as_raw_handle(),
            path.as_mut_ptr(),
            path.len() as u32,
            0,
        )
    } as usize;
    if n == 0 || n >= path.len() {
        return false;
    }
    let actual = PathBuf::from(std::ffi::OsString::from_wide(&path[..n]));
    matches!(actual.components().next(), Some(Component::Prefix(p)) if matches!(p.kind(), Prefix::VerbatimDisk(_)))
        && actual == expected
}

impl Document {
    pub fn disk_marker(&self) -> Option<&DiskMarker> {
        self.disk_marker.as_ref()
    }
    pub fn disk_fingerprint(&self) -> Option<[u8; 32]> {
        self.disk_hash.map(|hash| *hash.as_bytes())
    }
    pub fn acknowledge_disk_marker(&mut self, marker: DiskMarker, expected: Option<[u8; 32]>) {
        if self.disk_fingerprint() == expected {
            self.disk_marker = Some(marker);
        }
    }

    /// Bounded, no-follow read for a worker that has already verified all
    /// path components and the filesystem as eligible for monitoring.
    pub fn read_watch_file(
        path: &Path,
        encoding: Encoding,
        mark: &DiskMarker,
        limit: u64,
    ) -> Result<Self, CoreError> {
        let invalid = || CoreError::FileConflict(path.to_owned());
        if mark.len > limit {
            return Err(invalid());
        }
        #[cfg(any(target_os = "linux", target_os = "android", target_vendor = "apple"))]
        let file: fs::File = {
            use rustix::fs::{open, Mode, OFlags};
            open(
                path,
                OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::CLOEXEC,
                Mode::empty(),
            )
            .map_err(std::io::Error::from)?
            .into()
        };
        #[cfg(windows)]
        let file = {
            use std::os::windows::fs::OpenOptionsExt;
            use windows_sys::Win32::Storage::FileSystem::FILE_FLAG_OPEN_REPARSE_POINT;
            fs::OpenOptions::new()
                .read(true)
                .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
                .open(path)?
        };
        #[cfg(not(any(
            windows,
            target_os = "linux",
            target_os = "android",
            target_vendor = "apple"
        )))]
        let file = fs::File::open(path)?;
        #[cfg(any(target_os = "linux", target_os = "android"))]
        if !rustix::fs::fstatfs(&file).is_ok_and(|s| watch_linux_type(s.f_type as u32)) {
            return Err(invalid());
        }
        #[cfg(target_vendor = "apple")]
        if !rustix::fs::fstatfs(&file).is_ok_and(|s| s.f_flags & 0x1000 != 0) {
            return Err(invalid());
        }
        #[cfg(windows)]
        if !watch_handle_path_matches(&file, path) {
            return Err(invalid());
        }
        if DiskMarker::from_open(&file)? != *mark {
            return Err(invalid());
        }
        let mut bytes = Vec::new();
        (&file).take(limit + 1).read_to_end(&mut bytes)?;
        if bytes.len() as u64 != mark.len
            || DiskMarker::probe(path).as_ref() != Some(mark)
            || DiskMarker::from_open(&file)? != *mark
        {
            return Err(invalid());
        }
        let (text, encoding) = decode(&bytes, Some(encoding))?;
        let mut doc = Self::from_text(text);
        doc.path = Some(path.to_owned());
        doc.meta.encoding = encoding;
        doc.disk_hash = Some(blake3::hash(&bytes));
        doc.disk_marker = Some(mark.clone());
        #[cfg(windows)]
        {
            doc.disk_identity = windows_file_id(&file).ok();
        }
        #[cfg(unix)]
        {
            doc.disk_identity = Some(mark.identity);
        }
        Ok(doc)
    }

    pub fn open(path: impl AsRef<Path>) -> Result<Self, CoreError> {
        Self::open_internal(path.as_ref(), None)
    }
    pub fn open_with_encoding(
        path: impl AsRef<Path>,
        encoding: Encoding,
    ) -> Result<Self, CoreError> {
        Self::open_internal(path.as_ref(), Some(encoding))
    }
    fn open_internal(path: &Path, encoding: Option<Encoding>) -> Result<Self, CoreError> {
        let path = fs::canonicalize(path)?;
        if !fs::metadata(&path)?.is_file() {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidInput,
                "not a regular file",
            )
            .into());
        }
        let mut file = fs::File::open(&path)?;
        if !file.metadata()?.is_file() {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidInput,
                "not a regular file",
            )
            .into());
        }
        // Bind the identity to the handle used to read the document, not a
        // later pathname lookup which could already identify a replacement.
        let disk_marker = DiskMarker::from_open(&file).ok();
        let mut bytes = Vec::new();
        // Reserve a small editing allowance for ordinary-size documents; avoids
        // doubling the initial allocation on the first few typed characters.
        let len = file.metadata()?.len();
        if len >= 2 * 1024 * 1024 && len <= 128 * 1024 * 1024 {
            bytes
                .try_reserve_exact(len as usize + 64 * 1024)
                .map_err(|e| std::io::Error::other(e.to_string()))?;
        }
        file.read_to_end(&mut bytes)?;
        let hash = blake3::hash(&bytes);
        // For the overwhelmingly common UTF-8 case, make the file's buffer
        // the editable text rather than allocating and copying it a second time.
        let (s, e) = match encoding {
            None if !bytes.starts_with(&[0xef, 0xbb, 0xbf])
                && !bytes.starts_with(&[0xff, 0xfe])
                && !bytes.starts_with(&[0xfe, 0xff]) =>
            {
                match String::from_utf8(bytes) {
                    Ok(text) => (text, Encoding::Utf8),
                    Err(error) => decode(error.as_bytes(), None)?,
                }
            }
            Some(Encoding::Utf8) => (
                String::from_utf8(bytes).map_err(|_| CoreError::Encoding(Encoding::Utf8))?,
                Encoding::Utf8,
            ),
            Some(Encoding::Utf8Bom) | None if bytes.starts_with(&[0xef, 0xbb, 0xbf]) => {
                let mut text =
                    String::from_utf8(bytes).map_err(|_| CoreError::Encoding(Encoding::Utf8Bom))?;
                text.drain(..3);
                (text, Encoding::Utf8Bom)
            }
            _ => decode(&bytes, encoding)?,
        };
        let mut doc = Self::from_text(s);
        doc.meta.encoding = e;
        doc.path = Some(path);
        doc.disk_hash = Some(hash);
        #[cfg(unix)]
        {
            doc.disk_identity = disk_marker.as_ref().map(|marker| marker.identity);
        }
        #[cfg(windows)]
        {
            // A readable explicitly opened file can be ineligible for the
            // automatic watcher (such as a reparse-point/cloud placeholder).
            // Still retain its handle identity when the filesystem supports it.
            doc.disk_identity = disk_marker
                .as_ref()
                .and_then(|marker| marker.windows_id)
                .or_else(|| windows_file_id(&file).ok());
        }
        doc.disk_marker = disk_marker;
        Ok(doc)
    }
    pub fn save(&mut self) -> Result<(), CoreError> {
        let p = self.path.clone().ok_or(CoreError::NoPath)?;
        self.save_as(p)
    }
    /// Writes a new path without clobbering existing files. The current path can be saved only
    /// when the bytes on disk still match the last successful open/save.
    pub fn save_as(&mut self, path: impl AsRef<Path>) -> Result<(), CoreError> {
        self.save_at(path.as_ref(), false)
    }

    /// Call only after the editor user explicitly approves overwriting this destination.
    /// Saving to the current source path still requires the original conflict check.
    pub fn save_as_overwrite(&mut self, path: impl AsRef<Path>) -> Result<(), CoreError> {
        self.save_at(path.as_ref(), true)
    }

    fn save_at(&mut self, path: &Path, overwrite: bool) -> Result<(), CoreError> {
        let p = normalized(path)?;
        let expected = if self.path.as_ref() == Some(&p) {
            self.disk_hash
        } else if overwrite {
            match fs::symlink_metadata(&p) {
                Ok(m) if m.is_file() => Some(blake3::hash(&fs::read(&p)?)),
                Ok(_) => return Err(CoreError::FileConflict(p)),
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
                Err(e) => return Err(e.into()),
            }
        } else {
            None
        };
        let current_path = self.path.as_ref() == Some(&p);
        check(&p, expected)?;
        if current_path && expected.is_some() && !self.is_dirty() {
            return Ok(());
        }
        let bytes = encode(self.text(), self.encoding())?;
        atomic_write(&p, &bytes, expected)?;
        self.saved_revision = self.meta.revision;
        self.disk_hash = Some(blake3::hash(&bytes));
        self.disk_identity = file_id(&p).ok();
        self.disk_marker = DiskMarker::probe(&p);
        self.path = Some(p);
        self.recovery_source = None;
        Ok(())
    }
    /// Writes the current text and encoding to a different path, without editing
    /// this document, touching its savepoint, or taking ownership of the copy.
    pub fn save_copy(
        &self,
        path: &Path,
        overwrite: Option<&CopyOverwrite>,
    ) -> Result<(), CoreError> {
        let target = command_destination(path)?;
        if let Some(protected) = self.export_file_guard() {
            if protected.conflicts(&target)? {
                return Err(CoreError::FileConflict(target));
            }
        }
        let expected = match overwrite {
            Some(approved) if approved.path == target && file_id(&target)? == approved.identity => {
                Some(approved.hash)
            }
            Some(_) => return Err(CoreError::FileConflict(target)),
            None => None,
        };
        let bytes = encode(self.text(), self.encoding())?;
        atomic_write_with_identity(
            &target,
            &bytes,
            expected,
            overwrite.map(|review| review.identity),
        )
    }

    /// Moves the saved file without overwriting a destination or writing dirty
    /// edits. Keep the existing savepoint, encoding, recovery state and history.
    pub fn rename_file(&mut self, path: &Path) -> Result<(), CoreError> {
        let source = self.path.as_ref().ok_or(CoreError::NoPath)?;
        let target = command_destination(path)?;
        check(&target, None)?;
        check(source, self.disk_hash)?;
        if Some(file_id(source)?) != self.disk_identity {
            return Err(CoreError::FileConflict(source.clone()));
        }
        rename_exclusive(source, &target)?;
        self.disk_marker = DiskMarker::probe(&target);
        self.path = Some(target);
        Ok(())
    }

    /// Creates a UTF-8 recovery copy without clobbering any file or changing this document's state.
    pub fn save_recovery_copy(&self, path: impl AsRef<Path>) -> Result<(), CoreError> {
        atomic_write(&normalized(path.as_ref())?, self.text().as_bytes(), None)
    }
}

#[cfg(test)]
mod export_guard_tests {
    use super::*;
    #[test]
    fn protected_export_file_remembers_renamed_source_and_hardlinks() {
        let dir = tempfile::tempdir().unwrap();
        let source = dir.path().join("original.txt");
        fs::write(&source, "private").unwrap();
        let doc = Document::open(&source).unwrap();
        let canonical_source = doc.path().unwrap().to_owned();
        let guard = doc.export_file_guard().unwrap();
        // Identity must be known, not just the fail-closed unresolved case.
        assert_eq!(guard.original, Some(file_id(&source).unwrap()));
        drop(doc);
        let moved = dir.path().join("moved.txt");
        fs::rename(&source, &moved).unwrap();
        let alias = dir.path().join("alias.txt");
        fs::hard_link(&moved, &alias).unwrap();
        assert!(guard.conflicts(&source).unwrap());
        assert!(guard.conflicts(&canonical_source).unwrap());
        let child = dir.path().join("subfolder");
        fs::create_dir(&child).unwrap();
        assert!(guard
            .conflicts(&child.join("..").join("original.txt"))
            .unwrap());
        #[cfg(windows)]
        assert!(guard.conflicts(&dir.path().join("ORIGINAL.TXT")).unwrap());
        assert!(guard.conflicts(&alias).unwrap());
        assert!(guard.conflicts(&moved).unwrap());
        assert!(!guard.conflicts(&dir.path().join("brand-new.txt")).unwrap());
        let unrelated = dir.path().join("unrelated.txt");
        fs::write(&unrelated, "private").unwrap();
        // Matching bytes are not a matching filesystem identity.
        assert!(!guard.conflicts(&unrelated).unwrap());
        assert_eq!(fs::read_to_string(alias).unwrap(), "private");
    }

    #[test]
    fn detached_recovery_requires_an_unambiguous_new_export_name() {
        let dir = tempfile::tempdir().unwrap();
        let unverified = dir.path().join("unverified-parent");
        let detached = Document::restore(
            Some(unverified.join("draft.txt")),
            "recovered text".into(),
            Encoding::Utf8,
            crate::Eol::Lf,
        )
        .unwrap();
        let same_leaf = dir.path().join("draft.txt");
        assert!(matches!(
            detached.save_copy(&same_leaf, None),
            Err(CoreError::FileConflict(_))
        ));
        assert!(!unverified.exists());
        assert!(!same_leaf.exists());
        let copy = dir.path().join("export.txt");
        detached.save_copy(&copy, None).unwrap();
        assert_eq!(fs::read_to_string(&copy).unwrap(), "recovered text");
        assert!(detached.is_dirty());

        // A verified document can still create a same-named copy elsewhere.
        let other_dir = dir.path().join("other");
        fs::create_dir(&other_dir).unwrap();
        fs::write(&same_leaf, "original").unwrap();
        let attached = Document::open(&same_leaf).unwrap();
        let other = other_dir.join("draft.txt");
        attached.save_copy(&other, None).unwrap();
        assert_eq!(fs::read_to_string(&other).unwrap(), "original");
    }

    #[cfg(windows)]
    #[test]
    fn protected_windows_missing_name_accepts_dos_verbatim_unc_and_case_spellings() {
        use std::path::Path;
        // Pure spelling checks do not access a DOS drive or an SMB share.
        for (a, b) in [
            (r"C:\directory\File.txt", r"\\?\C:\directory\FILE.TXT"),
            (
                r"\\server\share\directory\File.txt",
                r"\\?\UNC\server\share\directory\FILE.TXT",
            ),
        ] {
            assert!(protected_names_match(Path::new(a), Path::new(b)).unwrap());
        }
        assert!(!protected_names_match(
            Path::new(r"C:\directory\one.txt"),
            Path::new(r"\\?\C:\directory\two.txt")
        )
        .unwrap());
        let dir = tempfile::tempdir().unwrap();
        let source = dir.path().join("original.txt");
        fs::write(&source, "private").unwrap();
        let canonical = fs::canonicalize(&source).unwrap();
        let guard = Document::open(&source)
            .unwrap()
            .export_file_guard()
            .unwrap();
        let recovered = Document::restore(
            Some(source.clone()),
            "draft".into(),
            Encoding::Utf8,
            crate::Eol::Lf,
        )
        .unwrap();
        let recovered_guard = recovered.export_file_guard().unwrap();
        fs::remove_file(&source).unwrap();
        assert!(guard.conflicts(&source).unwrap());
        assert!(recovered_guard.conflicts(&canonical).unwrap());
        assert!(!source.exists());
    }

    #[cfg(unix)]
    #[test]
    fn protected_missing_name_resolves_only_the_selected_parent_alias() {
        use std::os::unix::fs::symlink;
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path().join("folder");
        let alias = dir.path().join("alias");
        fs::create_dir(&folder).unwrap();
        symlink(&folder, &alias).unwrap();
        let source = folder.join("original.txt");
        fs::write(&source, "private").unwrap();
        let guard = Document::open(&source)
            .unwrap()
            .export_file_guard()
            .unwrap();
        fs::remove_file(&source).unwrap();
        assert!(guard.conflicts(&alias.join("original.txt")).unwrap());
        assert!(!guard.conflicts(&alias.join("new.txt")).unwrap());
    }

    #[test]
    fn save_copy_refuses_original_name_and_reviewed_renamed_hardlink() {
        let dir = tempfile::tempdir().unwrap();
        let source = dir.path().join("original.txt");
        let moved = dir.path().join("moved.txt");
        let alias = dir.path().join("alias.txt");
        fs::write(&source, "private").unwrap();
        let mut doc = Document::open(&source).unwrap();
        doc.replace_range(0..7, "modified").unwrap();
        fs::rename(&source, &moved).unwrap();
        fs::hard_link(&moved, &alias).unwrap();
        let approval = CopyOverwrite::inspect(&alias).unwrap();
        assert!(matches!(
            doc.save_copy(&alias, Some(&approval)),
            Err(CoreError::FileConflict(_))
        ));
        assert!(matches!(
            doc.save_copy(&source, None),
            Err(CoreError::FileConflict(_))
        ));
        assert!(!source.exists());
        assert_eq!(fs::read_to_string(alias).unwrap(), "private");
        assert_eq!(fs::read_to_string(moved).unwrap(), "private");
        let other = dir.path().join("other.txt");
        fs::write(&other, "unrelated").unwrap();
        let approval = CopyOverwrite::inspect(&other).unwrap();
        doc.save_copy(&other, Some(&approval)).unwrap();
        assert_eq!(fs::read_to_string(other).unwrap(), "modified");
        assert!(doc.is_dirty());
    }

    #[test]
    fn watched_document_retains_identity_after_source_moves_before_export() {
        let dir = tempfile::tempdir().unwrap();
        let source = dir.path().join("original.txt");
        fs::write(&source, "before").unwrap();
        let source = fs::canonicalize(source).unwrap();
        let marker = DiskMarker::probe(&source).unwrap();
        let doc = Document::read_watch_file(&source, Encoding::Utf8, &marker, 1024).unwrap();
        assert_eq!(doc.disk_identity, Some(file_id(&source).unwrap()));
        let moved = dir.path().join("moved.txt");
        fs::rename(&source, &moved).unwrap();
        assert!(doc.export_file_guard().unwrap().conflicts(&moved).unwrap());
    }
}
