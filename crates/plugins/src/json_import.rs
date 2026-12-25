// SPDX-License-Identifier: MIT
//! Explicit local JSON imports and explicitly entered HTTPS batches.
//! Paths are native PathBufs rather than tokenized text. Imported values retain
//! source order and are collected as a JSON array (no implicit array flattening).
use serde_json::Value;
use std::{
    fs::File,
    io::{self, Read, Write},
    path::{Component, Path, PathBuf},
    sync::atomic::{AtomicBool, Ordering},
    time::{Duration, Instant},
};

const MAX_FILES: usize = 32;
const MAX_URLS: usize = 8;
const MAX_BYTES: usize = 1024 * 1024;
const MAX_ENTRIES: usize = 4096;
const MAX_DEPTH: usize = 8;
const MAX_NODES: usize = 100_000;
const BATCH_TIME: Duration = Duration::from_secs(30);
const REQUEST_TIME: Duration = Duration::from_secs(12);

fn plain_absolute(path: &Path) -> bool {
    path.is_absolute()
        && !path.components().any(|c| c == Component::ParentDir)
        && path.components().count() <= 128
}
fn regular_file(path: &Path) -> Result<File, String> {
    if !plain_absolute(path) || !notepadcp_platform::safe_plugin_file(path) {
        return Err(
            "Only local regular files without symbolic links or special paths are allowed".into(),
        );
    }
    #[cfg(unix)]
    let file = open_unix(path, false)?;
    #[cfg(windows)]
    let file = {
        use std::{
            fs::OpenOptions,
            os::windows::fs::{MetadataExt, OpenOptionsExt},
        };
        // Open the named entry itself rather than following a newly introduced final reparse point.
        let file = OpenOptions::new()
            .read(true)
            .custom_flags(0x0020_0000)
            .open(path)
            .map_err(|_| "Could not open local file")?;
        if file
            .metadata()
            .map_err(|_| "Could not inspect file")?
            .file_attributes()
            & 0x400
            != 0
        {
            return Err("Reparse points are not allowed".into());
        }
        file
    };
    #[cfg(not(any(unix, windows)))]
    let file = File::open(path).map_err(|_| "Could not open local file")?;
    if !file
        .metadata()
        .map_err(|_| "Could not inspect file")?
        .is_file()
    {
        return Err("Only regular files are allowed".into());
    }
    Ok(file)
}

#[cfg(unix)]
fn open_unix(path: &Path, directory: bool) -> Result<File, String> {
    use rustix::fs::{self, AtFlags, FileType, Mode, OFlags};
    if !plain_absolute(path) {
        return Err("Invalid local import path".into());
    }
    let components: Vec<_> = path
        .components()
        .filter_map(|c| match c {
            Component::Normal(s) => Some(s),
            _ => None,
        })
        .collect();
    // Descriptor-relative walk prevents ancestor symlink substitution. Nonblocking
    // final open avoids waiting on a FIFO substituted after the metadata check.
    let dir_flags =
        OFlags::RDONLY | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC | OFlags::NONBLOCK;
    let mut fd =
        fs::open("/", dir_flags, Mode::empty()).map_err(|_| "Could not open local directory")?;
    for (i, name) in components.iter().enumerate() {
        let expected_dir = directory || i + 1 < components.len();
        let before = fs::statat(&fd, *name, AtFlags::SYMLINK_NOFOLLOW)
            .map_err(|_| "Could not inspect local entry")?;
        if FileType::from_raw_mode(before.st_mode)
            != if expected_dir {
                FileType::Directory
            } else {
                FileType::RegularFile
            }
        {
            return Err("Symbolic links and special files are not allowed".into());
        }
        let flags = if expected_dir {
            dir_flags
        } else {
            OFlags::RDONLY | OFlags::CLOEXEC | OFlags::NOFOLLOW | OFlags::NONBLOCK
        };
        let next = fs::openat(&fd, *name, flags, Mode::empty())
            .map_err(|_| "Could not open local entry")?;
        let after = fs::fstat(&next).map_err(|_| "Could not inspect opened entry")?;
        if FileType::from_raw_mode(after.st_mode)
            != if expected_dir {
                FileType::Directory
            } else {
                FileType::RegularFile
            }
            || before.st_dev != after.st_dev
            || before.st_ino != after.st_ino
        {
            return Err("Local entry changed during import".into());
        }
        #[cfg(target_os = "linux")]
        {
            // Check the opened descriptor as well, allowing common local disk and
            // memory filesystems, not network/FUSE/virtual filesystem types.
            let kind = fs::fstatfs(&next)
                .map_err(|_| "Could not inspect local filesystem")?
                .f_type as u32;
            if !matches!(
                kind,
                0xef53
                    | 0x58465342
                    | 0x9123683e
                    | 0x01021994
                    | 0x794c7630
                    | 0xf2f52010
                    | 0x5346544e
                    | 0x2fc12fc1
                    | 0x4d44
                    | 0x2011bab0
            ) {
                return Err("Only supported local filesystems are allowed".into());
            }
        }
        fd = next;
    }
    let file = File::from(fd);
    if directory
        != file
            .metadata()
            .map_err(|_| "Could not inspect local entry")?
            .is_dir()
    {
        return Err("Unexpected file type".into());
    }
    Ok(file)
}

fn structure(v: &Value, depth: usize, left: &mut usize) -> Result<(), String> {
    if depth > 64 || *left == 0 {
        return Err("JSON structure exceeds import limits".into());
    }
    *left -= 1;
    match v {
        Value::Array(a) => {
            for x in a {
                structure(x, depth + 1, left)?
            }
        }
        Value::Object(m) => {
            for x in m.values() {
                structure(x, depth + 1, left)?
            }
        }
        _ => {}
    }
    Ok(())
}
struct CountWriter {
    left: usize,
}
impl Write for CountWriter {
    fn write(&mut self, b: &[u8]) -> io::Result<usize> {
        self.left = self
            .left
            .checked_sub(b.len())
            .ok_or_else(|| io::Error::other("JSON output exceeds import limit"))?;
        Ok(b.len())
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}
struct Batch {
    values: Vec<Value>,
    bytes_left: usize,
    nodes_left: usize,
    output_left: usize,
}
impl Batch {
    fn new() -> Self {
        Self {
            values: vec![],
            bytes_left: MAX_BYTES,
            nodes_left: MAX_NODES,
            output_left: MAX_BYTES - 2,
        }
    }
    fn push(&mut self, v: Value) -> Result<(), String> {
        structure(&v, 1, &mut self.nodes_left)?;
        let mut writer = CountWriter {
            left: self
                .output_left
                .saturating_sub(usize::from(!self.values.is_empty())),
        };
        serde_json::to_writer(&mut writer, &v).map_err(|_| "Combined JSON output exceeds 1 MiB")?;
        self.output_left = writer.left;
        self.values.push(v);
        Ok(())
    }
    fn read_path(&mut self, path: &Path) -> Result<(), String> {
        let file = regular_file(path)?;
        if file
            .metadata()
            .map_err(|_| "Could not inspect local file")?
            .len()
            > self.bytes_left as u64
        {
            return Err("Combined input exceeds 1 MiB".into());
        }
        let mut bytes = vec![];
        file.take(self.bytes_left as u64 + 1)
            .read_to_end(&mut bytes)
            .map_err(|_| "Could not read local file")?;
        self.bytes_left = self
            .bytes_left
            .checked_sub(bytes.len())
            .ok_or("Combined input exceeds 1 MiB")?;
        let data = bytes.strip_prefix(&[0xef, 0xbb, 0xbf]).unwrap_or(&bytes);
        let v = serde_json::from_slice(data)
            .map_err(|e| format!("Invalid JSON at line {}, column {}", e.line(), e.column()))?;
        self.push(v)
    }
    fn finish(self) -> Value {
        Value::Array(self.values)
    }
}
pub fn from_paths(paths: &[PathBuf]) -> Result<Value, String> {
    if paths.is_empty() || paths.len() > MAX_FILES {
        return Err("Select 1 to 32 local JSON files".into());
    }
    let mut batch = Batch::new();
    for (i, path) in paths.iter().enumerate() {
        batch
            .read_path(path)
            .map_err(|e| format!("File {}: {e}", i + 1))?;
    }
    Ok(batch.finish())
}

fn scan_directory(
    path: &Path,
    recursive: bool,
    glob: &regex::Regex,
    depth: usize,
    entries: &mut usize,
    paths: &mut Vec<PathBuf>,
) -> Result<(), String> {
    if depth > MAX_DEPTH {
        return Err("Directory tree exceeds 8 subdirectory levels".into());
    }
    if !plain_absolute(path) || !notepadcp_platform::safe_import_directory(path) {
        return Err(
            "Only supported local directories without symbolic links or special paths are allowed"
                .into(),
        );
    }
    // Directory handles are pinned on Unix; the portable path is revalidated
    // before visiting every descendant and opening every selected file.
    #[cfg(unix)]
    let names: Vec<(std::ffi::OsString, bool, bool)> = {
        use rustix::fs::{self, AtFlags, FileType};
        use std::os::unix::ffi::OsStrExt;
        let dir = open_unix(path, true)?;
        let mut found = vec![];
        for item in fs::Dir::read_from(&dir).map_err(|_| "Could not list local directory")? {
            let item = item.map_err(|_| "Could not list local directory")?;
            let name = item.file_name().to_bytes();
            if name == b"." || name == b".." {
                continue;
            }
            *entries = entries
                .checked_sub(1)
                .ok_or("Directory scan exceeds 4096 entries")?;
            let name = std::ffi::OsStr::from_bytes(name);
            let m = fs::statat(&dir, name, AtFlags::SYMLINK_NOFOLLOW)
                .map_err(|_| "Could not inspect local directory entry")?;
            let kind = FileType::from_raw_mode(m.st_mode);
            found.push((
                name.to_os_string(),
                kind == FileType::Directory,
                kind == FileType::RegularFile,
            ));
        }
        found
    };
    #[cfg(not(unix))]
    let names: Vec<(std::ffi::OsString, bool, bool)> = {
        let mut found = vec![];
        for item in std::fs::read_dir(path).map_err(|_| "Could not list local directory")? {
            let item = item.map_err(|_| "Could not list local directory")?;
            *entries = entries
                .checked_sub(1)
                .ok_or("Directory scan exceeds 4096 entries")?;
            let kind = item
                .file_type()
                .map_err(|_| "Could not inspect local directory entry")?;
            if kind.is_symlink() {
                continue;
            }
            #[cfg(windows)]
            {
                use std::os::windows::fs::MetadataExt;
                if std::fs::symlink_metadata(item.path())
                    .map_err(|_| "Could not inspect local entry")?
                    .file_attributes()
                    & 0x400
                    != 0
                {
                    continue;
                }
            }
            found.push((item.file_name(), kind.is_dir(), kind.is_file()));
        }
        found
    };
    let mut names = names;
    names.sort_unstable_by(|a, b| a.0.cmp(&b.0));
    for (name, is_dir, is_file) in names {
        let full = path.join(&name);
        if is_dir && recursive {
            if !notepadcp_platform::safe_import_directory(&full) {
                continue;
            }
            scan_directory(&full, true, glob, depth + 1, entries, paths)?;
        } else if is_file
            && name.to_str().is_some_and(|base| {
                base.len() <= 512 && !base.chars().any(char::is_control) && glob.is_match(base)
            })
        {
            if !notepadcp_platform::safe_plugin_file(&full) {
                continue;
            }
            if paths.len() == MAX_FILES {
                return Err("Folder contains more than 32 matching JSON files".into());
            }
            paths.push(full);
        }
    }
    Ok(())
}
pub fn from_folder(path: &Path, glob: &str, recursive: bool) -> Result<Value, String> {
    // Validate even if the directory has no files.
    crate::json_schema_tools::filename_matches(glob, "sample.json")?;
    let mut expression = String::from(r"\A");
    for ch in glob.chars() {
        match ch {
            '*' => expression.push_str(".*"),
            '?' => expression.push('.'),
            c => expression.push_str(&regex::escape(&c.to_string())),
        }
    }
    expression.push_str(r"\z");
    let glob = regex::RegexBuilder::new(&expression)
        .size_limit(128 * 1024)
        .build()
        .map_err(|_| "Invalid filename pattern")?;
    let mut paths = vec![];
    let mut entries = MAX_ENTRIES;
    scan_directory(path, recursive, &glob, 0, &mut entries, &mut paths)?;
    // Sorting by native full path gives deterministic ordering across directory traversal shape.
    paths.sort_unstable();
    if paths.is_empty() {
        return Err("No matching local JSON files found".into());
    }
    from_paths(&paths)
}

fn urls_with(
    urls: &[String],
    cancelled: &AtomicBool,
    mut fetch: impl FnMut(&str) -> Result<Value, String>,
    mut elapsed: impl FnMut() -> Duration,
) -> Result<Value, String> {
    if urls.is_empty() || urls.len() > MAX_URLS {
        return Err("Enter 1 to 8 public HTTPS JSON URLs".into());
    }
    let mut batch = Batch::new();
    for (i, url) in urls.iter().enumerate() {
        if cancelled.load(Ordering::Acquire) {
            return Err("JSON import cancelled".into());
        }
        // Each fetch is capped at 12 seconds, so never start one without
        // reserving its full time allowance in the batch deadline.
        if elapsed().saturating_add(REQUEST_TIME) > BATCH_TIME {
            return Err("JSON import exceeded its batch time limit".into());
        }
        let value =
            fetch(url).map_err(|_| format!("URL {}: Could not fetch public JSON", i + 1))?;
        if cancelled.load(Ordering::Acquire) {
            return Err("JSON import cancelled".into());
        }
        if elapsed() > BATCH_TIME {
            return Err("JSON import exceeded its batch time limit".into());
        }
        batch
            .push(value)
            .map_err(|e| format!("URL {}: {e}", i + 1))?;
    }
    Ok(batch.finish())
}
pub fn from_urls(urls: &[String], cancelled: &AtomicBool) -> Result<Value, String> {
    if urls.is_empty() || urls.len() > MAX_URLS {
        return Err("Enter 1 to 8 public HTTPS JSON URLs".into());
    }
    for (i, url) in urls.iter().enumerate() {
        crate::json_https::endpoint(url)
            .map_err(|_| format!("URL {}: Invalid public HTTPS URL", i + 1))?;
    }
    let start = Instant::now();
    urls_with(urls, cancelled, crate::json_https::fetch, || {
        start.elapsed()
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn exact_paths_order_and_errors() {
        let d = tempfile::tempdir().unwrap();
        let root = d.path().canonicalize().unwrap();
        let a = root.join("中 文;one.json");
        let b = root.join("another.json");
        std::fs::write(&a, b"\xef\xbb\xbf[1,2]").unwrap();
        std::fs::write(&b, b"{\"ok\":true}").unwrap();
        assert_eq!(
            from_paths(&[a.clone(), b.clone()]).unwrap(),
            json!([[1,2],{"ok":true}])
        );
        std::fs::write(&b, b"{").unwrap();
        let error = from_paths(&[a, b]).unwrap_err();
        assert!(error.contains("File 2") && error.contains("line") && !error.contains("another"));
    }
    #[test]
    fn deterministic_folder_and_opt_in_recursion() {
        let d = tempfile::tempdir().unwrap();
        let root = d.path().canonicalize().unwrap();
        std::fs::create_dir(root.join("sub")).unwrap();
        for (name, value) in [
            ("b.json", "2"),
            ("a.json", "1"),
            ("sub/c.json", "3"),
            ("unmatched.txt", "no"),
        ] {
            std::fs::write(root.join(name), value).unwrap()
        }
        assert_eq!(from_folder(&root, "*.json", false).unwrap(), json!([1, 2]));
        assert_eq!(
            from_folder(&root, "*.json", true).unwrap(),
            json!([1, 2, 3])
        );
        assert!(from_folder(&root, "../*.json", true).is_err());
        for i in 0..MAX_FILES {
            std::fs::write(root.join(format!("extra{i}.json")), "0").unwrap()
        }
        assert!(from_folder(&root, "*.json", true).is_err());
    }
    #[cfg(unix)]
    #[test]
    fn no_symbolic_links_or_pipes() {
        use std::os::unix::fs::symlink;
        let d = tempfile::tempdir().unwrap();
        let root = d.path().canonicalize().unwrap();
        std::fs::write(root.join("a.json"), "1").unwrap();
        symlink(root.join("a.json"), root.join("link.json")).unwrap();
        symlink(&root, root.join("loop")).unwrap();
        rustix::fs::mkfifoat(
            rustix::fs::CWD,
            root.join("pipe.json"),
            rustix::fs::Mode::RUSR,
        )
        .unwrap();
        assert!(from_paths(&[root.join("link.json")]).is_err());
        assert!(from_paths(&[root.join("pipe.json")]).is_err());
        assert_eq!(from_folder(&root, "*.json", true).unwrap(), json!([1]));
    }
    #[test]
    fn combined_raw_and_output_bounds() {
        let d = tempfile::tempdir().unwrap();
        let root = d.path().canonicalize().unwrap();
        let a = root.join("a.json");
        let b = root.join("b.json");
        std::fs::write(&a, format!("\"{}\"", "a".repeat(MAX_BYTES / 2))).unwrap();
        std::fs::write(&b, format!("\"{}\"", "b".repeat(MAX_BYTES / 2))).unwrap();
        assert!(from_paths(&[a, b]).is_err());
    }
    #[test]
    fn url_transport_order_deadline_cancel_and_redaction() {
        use std::cell::Cell;
        let urls = ["https://example.org/one", "https://example.org/two"].map(str::to_owned);
        let cancelled = AtomicBool::new(false);
        let calls = Cell::new(0);
        let result = urls_with(
            &urls,
            &cancelled,
            |_| {
                calls.set(calls.get() + 1);
                Ok(json!(calls.get()))
            },
            || Duration::ZERO,
        )
        .unwrap();
        assert_eq!(result, json!([1, 2]));
        calls.set(0);
        assert!(urls_with(
            &urls,
            &cancelled,
            |_| {
                calls.set(calls.get() + 1);
                cancelled.store(true, Ordering::Release);
                Ok(json!(1))
            },
            || Duration::ZERO
        )
        .is_err());
        assert_eq!(calls.get(), 1);
        cancelled.store(false, Ordering::Release);
        calls.set(0);
        let error = urls_with(
            &urls,
            &cancelled,
            |_| {
                calls.set(calls.get() + 1);
                Ok(json!(1))
            },
            || Duration::from_secs(19),
        )
        .unwrap_err();
        assert!(error.contains("time") && calls.get() == 0);
        let err = urls_with(
            &urls,
            &cancelled,
            |_| Err("sensitive URL".into()),
            || Duration::ZERO,
        )
        .unwrap_err();
        assert_eq!(err, "URL 1: Could not fetch public JSON");
    }
}
