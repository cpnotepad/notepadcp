use crate::{CoreError, Document};
use std::{
    fs::{self},
    io::Write,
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
impl Document {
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
        let bytes = fs::read(&path)?;
        let (s, e) = decode(&bytes, encoding)?;
        let mut doc = Self::from_text(s);
        doc.meta.encoding = e;
        doc.path = Some(path);
        doc.disk_hash = Some(blake3::hash(&bytes));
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
        self.path = Some(p);
        self.recovery_source = None;
        Ok(())
    }
    /// Creates a UTF-8 recovery copy without clobbering any file or changing this document's state.
    pub fn save_recovery_copy(&self, path: impl AsRef<Path>) -> Result<(), CoreError> {
        atomic_write(&normalized(path.as_ref())?, self.text().as_bytes(), None)
    }
}
