//! Local folder browser, cancellable bounded file search, and a lightweight outline.
use notepadcp_core::{Document, SearchOptions, decode};
use regex::{Regex, RegexBuilder, RegexSet, RegexSetBuilder};
use std::{
    collections::BTreeSet,
    fs,
    io::{self, Read},
    ops::Range,
    path::{Path, PathBuf},
    sync::{
        Arc, OnceLock,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
};

const MAX_DEPTH: usize = 48;
const MAX_DIRECTORY_ENTRIES: usize = 12_000;
const MAX_EXPLORER_ROWS: usize = 6_000;
const MAX_FILES: usize = 10_000;
const MAX_FILE_BYTES: usize = 4 * 1024 * 1024;
const MAX_TOTAL_BYTES: usize = 128 * 1024 * 1024;
const MAX_MATCHES: usize = 5_000;

#[derive(Debug, Clone)]
pub struct Entry {
    pub path: PathBuf,
    pub depth: usize,
    pub directory: bool,
    pub expanded: bool,
}
#[derive(Debug, Default)]
pub struct Workspace {
    pub root: Option<PathBuf>,
    pub rows: Vec<Entry>,
    expanded: BTreeSet<PathBuf>,
}
impl Workspace {
    pub fn open(&mut self, root: &Path) -> Result<(), String> {
        let root = checked_root(root)?;
        let mut new = Self {
            root: Some(root),
            ..Self::default()
        };
        new.refresh()?;
        *self = new;
        Ok(())
    }
    pub fn refresh(&mut self) -> Result<(), String> {
        let Some(root) = &self.root else {
            self.rows.clear();
            return Ok(());
        };
        let (mut pending, _) =
            read_children(root, false).map_err(|e| format!("{}: {e}", root.display()))?;
        pending.reverse();
        let mut pending: Vec<_> = pending.into_iter().map(|(p, d)| (p, d, 0)).collect();
        let mut rows = Vec::new();
        while let Some((path, directory, depth)) = pending.pop() {
            if rows.len() == MAX_EXPLORER_ROWS {
                break;
            }
            let expanded = directory && depth < MAX_DEPTH && self.expanded.contains(&path);
            if expanded && let Ok((children, _)) = read_children(&path, false) {
                let remaining = MAX_EXPLORER_ROWS - rows.len() - 1;
                pending.extend(
                    children
                        .into_iter()
                        .take(remaining)
                        .rev()
                        .map(|(p, d)| (p, d, depth + 1)),
                );
            }
            rows.push(Entry {
                path,
                depth,
                directory,
                expanded,
            });
        }
        self.rows = rows;
        Ok(())
    }
    pub fn toggle(&mut self, row: usize) -> Result<(), String> {
        let entry = self
            .rows
            .get(row)
            .ok_or_else(|| "Invalid explorer row".to_owned())?;
        if !entry.directory {
            return Ok(());
        }
        if entry.depth >= MAX_DEPTH {
            return Err("Folder depth limit reached".into());
        }
        let path = entry.path.clone();
        if !self.expanded.remove(&path) {
            // Check access before reporting a directory as expanded.
            fs::read_dir(&path).map_err(|e| format!("{}: {e}", path.display()))?;
            self.expanded.insert(path);
        }
        self.refresh()
    }
}

fn checked_root(root: &Path) -> Result<PathBuf, String> {
    let root = fs::canonicalize(root).map_err(|e| format!("{}: {e}", root.display()))?;
    if root.is_dir() {
        Ok(root)
    } else {
        Err(format!("Not a folder: {}", root.display()))
    }
}
fn excluded_name(name: &str, directory: bool) -> bool {
    name.starts_with('.')
        || directory
            && matches!(
                name.to_ascii_lowercase().as_str(),
                "target"
                    | "node_modules"
                    | "__pycache__"
                    | "dist"
                    | "build"
                    | "vendor"
                    | "coverage"
            )
}

fn read_children(dir: &Path, skip_hidden: bool) -> io::Result<(Vec<(PathBuf, bool)>, bool)> {
    let metadata = fs::symlink_metadata(dir)?;
    if !metadata.file_type().is_dir() || is_reparse(&metadata) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "Expected real folder",
        ));
    }
    let mut list = Vec::new();
    let mut truncated = false;
    for (i, entry) in fs::read_dir(dir)?.enumerate() {
        if i >= MAX_DIRECTORY_ENTRIES {
            truncated = true;
            break;
        }
        let Ok(entry) = entry else {
            continue;
        };
        let Ok(ty) = entry.file_type() else {
            continue;
        };
        if !ty.is_dir() && !ty.is_file() {
            continue;
        }
        #[cfg(windows)]
        if entry.metadata().map_or(true, |m| is_reparse(&m)) {
            continue;
        }
        if skip_hidden && excluded_name(&entry.file_name().to_string_lossy(), ty.is_dir()) {
            continue;
        }
        list.push((entry.path(), ty.is_dir()));
    }
    list.sort_by(|(a, ad), (b, bd)| {
        bd.cmp(ad).then_with(|| {
            let a = a.file_name().unwrap_or_default();
            let b = b.file_name().unwrap_or_default();
            a.to_string_lossy()
                .to_lowercase()
                .cmp(&b.to_string_lossy().to_lowercase())
                .then_with(|| a.cmp(b))
        })
    });
    Ok((list, truncated))
}
#[cfg(windows)]
fn is_reparse(metadata: &fs::Metadata) -> bool {
    use std::os::windows::fs::MetadataExt;
    metadata.file_attributes() & 0x400 != 0
}
#[cfg(not(windows))]
fn is_reparse(_: &fs::Metadata) -> bool {
    false
}

#[derive(Debug)]
pub struct Hit {
    pub path: PathBuf,
    pub buffer: Option<(u64, u64, u64)>,
    /// UTF-8 bytes in the editor-decoded text, not bytes in the on-disk encoding.
    pub range: Range<usize>,
    pub line: usize,
    pub preview: String,
}
#[derive(Debug, Default)]
pub struct SearchReport {
    /// Number of eligible text files searched.
    pub files: usize,
    /// Files skipped for I/O, size, decoding or binary content; filtered paths are not counted.
    pub skipped: usize,
    pub matches: Vec<Hit>,
    pub truncated: bool,
}

pub struct SearchJob {
    rx: mpsc::Receiver<Result<SearchReport, String>>,
    stop: Arc<AtomicBool>,
    done: bool,
}
impl SearchJob {
    pub fn poll(&mut self) -> Option<Result<SearchReport, String>> {
        if self.done {
            return None;
        }
        let out = match self.rx.try_recv() {
            Ok(v) => v,
            Err(mpsc::TryRecvError::Empty) => return None,
            Err(mpsc::TryRecvError::Disconnected) => {
                Err("Search worker stopped unexpectedly".into())
            }
        };
        self.done = true;
        Some(out)
    }
}
impl Drop for SearchJob {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

pub fn search(
    root: PathBuf,
    pattern: String,
    filters: String,
    options: SearchOptions,
    recursive: bool,
) -> SearchJob {
    let (tx, rx) = mpsc::channel();
    let stop = Arc::new(AtomicBool::new(false));
    let worker_stop = stop.clone();
    let worker_tx = tx.clone();
    if let Err(e) = std::thread::Builder::new()
        .name("notepadcp-file-search".into())
        .spawn(move || {
            let _ = worker_tx.send(run(
                &root,
                &pattern,
                &filters,
                options,
                recursive,
                &worker_stop,
            ));
        })
    {
        let _ = tx.send(Err(format!("Could not start file search: {e}")));
    }
    SearchJob {
        rx,
        stop,
        done: false,
    }
}

struct Filters {
    include: RegexSet,
    exclude: RegexSet,
}
fn glob(glob: &str) -> String {
    let mut out = String::from("(?s)^");
    let full_path = glob.contains('/');
    let mut pieces = glob.chars().peekable();
    if !full_path {
        out.push_str("(?:.*/)?");
    }
    while let Some(c) = pieces.next() {
        match c {
            '*' if pieces.peek() == Some(&'*') => {
                while pieces.peek() == Some(&'*') {
                    pieces.next();
                }
                if pieces.peek() == Some(&'/') {
                    pieces.next();
                    out.push_str("(?:.*/)?");
                } else {
                    out.push_str(".*");
                }
            }
            '*' => out.push_str("[^/]*"),
            '?' => out.push_str("[^/]"),
            _ => out.push_str(&regex::escape(&c.to_string())),
        }
    }
    out.push('$');
    out
}
impl Filters {
    fn compile(input: &str) -> Result<Self, String> {
        if input.len() > 8192 {
            return Err("File filter is too long".into());
        }
        let mut include = Vec::new();
        let mut exclude = Vec::new();
        for f in input
            .split(|c: char| matches!(c, ';' | ',') || c.is_whitespace())
            .filter(|s| !s.is_empty())
        {
            if include.len() + exclude.len() >= 64 {
                return Err("At most 64 file filters are supported".into());
            }
            if let Some(f) = f.strip_prefix('!') {
                if f.is_empty() {
                    return Err("Missing exclude filter after !".into());
                }
                exclude.push(glob(&f.replace('\\', "/")));
            } else {
                include.push(glob(&f.replace('\\', "/")));
            }
        }
        let make = |r: &[String]| {
            RegexSetBuilder::new(r)
                .case_insensitive(cfg!(windows))
                .size_limit(2 * 1024 * 1024)
                .build()
                .map_err(|e| e.to_string())
        };
        Ok(Self {
            include: make(&include)?,
            exclude: make(&exclude)?,
        })
    }
    fn accepts(&self, path: &Path) -> bool {
        let relative = path
            .components()
            .map(|c| c.as_os_str().to_string_lossy())
            .collect::<Vec<_>>()
            .join("/");
        (self.include.is_empty() || self.include.is_match(&relative))
            && !self.exclude.is_match(&relative)
    }
}

fn word(c: char) -> bool {
    static WORD: OnceLock<Regex> = OnceLock::new();
    WORD.get_or_init(|| Regex::new(r"^\w$").unwrap())
        .is_match(c.encode_utf8(&mut [0; 4]))
}
fn read_text(path: &Path, limit: usize, bytes_seen: &mut usize) -> Option<String> {
    let metadata = fs::symlink_metadata(path).ok()?;
    if !metadata.is_file() || is_reparse(&metadata) || metadata.len() > limit as u64 {
        return None;
    }
    let mut bytes = Vec::new();
    let result = fs::File::open(path)
        .ok()?
        .take((limit + 1) as u64)
        .read_to_end(&mut bytes);
    *bytes_seen += bytes.len();
    result.ok()?;
    if bytes.len() > limit {
        return None;
    }
    let (text, _) = decode(&bytes, None).ok()?;
    // Treat nulls or uncommon control codes as binary, while supporting BOM-tagged UTF-16.
    if text
        .chars()
        .take(8192)
        .any(|c| c.is_control() && !matches!(c, '\n' | '\r' | '\t' | '\u{000c}'))
    {
        return None;
    }
    Some(text)
}

fn run(
    root: &Path,
    pattern: &str,
    filters: &str,
    options: SearchOptions,
    recursive: bool,
    stop: &AtomicBool,
) -> Result<SearchReport, String> {
    let root = checked_root(root)?;
    let filters = Filters::compile(filters)?;
    if pattern.len() > 16384 {
        return Err("Search pattern is too long".into());
    }
    let mut report = SearchReport::default();
    if pattern.is_empty() {
        return Ok(report);
    }
    let pattern = if options.regex {
        pattern.to_owned()
    } else {
        regex::escape(pattern)
    };
    let re = RegexBuilder::new(&pattern)
        .case_insensitive(!options.case_sensitive)
        .multi_line(true)
        .crlf(true)
        .size_limit(8 * 1024 * 1024)
        .build()
        .map_err(|e| e.to_string())?;
    let mut pending = vec![(root.clone(), true, 0)];
    let (mut paths, mut bytes_seen) = (0, 0);
    while let Some((path, directory, depth)) = pending.pop() {
        if stop.load(Ordering::Relaxed) {
            return Err("Search cancelled".into());
        }
        paths += 1;
        if paths > MAX_FILES || bytes_seen >= MAX_TOTAL_BYTES {
            report.truncated = true;
            break;
        }
        if directory {
            if depth > 0 && !recursive {
                continue;
            }
            if depth >= MAX_DEPTH {
                report.truncated = true;
                continue;
            }
            match read_children(&path, true) {
                Ok((children, truncated)) => {
                    report.truncated |= truncated;
                    pending.extend(children.into_iter().rev().map(|(p, d)| (p, d, depth + 1)));
                }
                Err(e) if depth == 0 => return Err(format!("{}: {e}", path.display())),
                Err(_) => report.skipped += 1,
            }
            continue;
        }
        if !filters.accepts(path.strip_prefix(&root).unwrap_or(&path)) {
            continue;
        }
        let remaining = MAX_TOTAL_BYTES - bytes_seen;
        let Some(text) = read_text(&path, remaining.min(MAX_FILE_BYTES), &mut bytes_seen) else {
            if remaining < MAX_FILE_BYTES {
                report.truncated = true;
            }
            report.skipped += 1;
            continue;
        };
        report.files += 1;
        let (mut line, mut start, mut indexed) = (0, 0, 0);
        for found in re.find_iter(&text) {
            if stop.load(Ordering::Relaxed) {
                return Err("Search cancelled".into());
            }
            let range = found.range();
            if options.whole_word
                && (text[..range.start].chars().next_back().is_some_and(word)
                    || text[range.end..].chars().next().is_some_and(word))
            {
                continue;
            }
            if report.matches.len() >= MAX_MATCHES {
                report.truncated = true;
                return Ok(report);
            }
            for (offset, ch) in text[indexed..range.start].bytes().enumerate() {
                if ch == b'\n'
                    || (ch == b'\r' && text.as_bytes().get(indexed + offset + 1) != Some(&b'\n'))
                {
                    line += 1;
                    start = indexed + offset + 1;
                }
            }
            indexed = range.start;
            let mut preview_start = if range.start - start > 400 {
                range.start.saturating_sub(140)
            } else {
                start
            };
            while !text.is_char_boundary(preview_start) {
                preview_start += 1;
            }
            let mut preview: String = text[preview_start..]
                .chars()
                .take(240)
                .take_while(|&c| !matches!(c, '\r' | '\n'))
                .collect();
            if preview_start > start {
                preview.insert(0, '…');
            } else {
                preview = preview.trim_start_matches([' ', '\t']).to_owned();
            }
            report.matches.push(Hit {
                buffer: None,
                path: path.clone(),
                range,
                line,
                preview,
            });
        }
    }
    Ok(report)
}

pub fn symbols(doc: &Document) -> Vec<(usize, String)> {
    static NAMED: OnceLock<Regex> = OnceLock::new();
    static C_STYLE: OnceLock<Regex> = OnceLock::new();
    let named = NAMED.get_or_init(|| Regex::new(r"^\s*(?:(?:pub(?:\([^)]*\))?|export|default|declare|static|abstract|sealed|final|async|unsafe|private|protected|internal)\s+)*(?:fn|def|function|func|class|struct|interface|enum|trait|namespace)\s+(?:\([^)]*\)\s+)?([\p{L}_$][\w$]*)").unwrap());
    let c_style = C_STYLE.get_or_init(|| Regex::new(r"^\s*(?:(?:[\w:<>\[\]&*]+)\s+)+([\p{L}_$][\w$]*)\s*\([^;]*\)\s*(?:(?:const|noexcept|throws\s+[\w.]+)\s*)*\{").unwrap());
    (0..doc.line_count().min(200_000))
        .filter_map(|line| {
            let text = doc.line(line);
            if text.len() > 4096
                || ["//", "#", "/*"]
                    .iter()
                    .any(|p| text.trim_start().starts_with(p))
            {
                return None;
            }
            let symbol = named
                .captures(text)
                .or_else(|| c_style.captures(text))?
                .get(1)?
                .as_str();
            if matches!(symbol, "if" | "for" | "while" | "switch" | "catch") {
                return None;
            }
            Some((line, symbol.to_owned()))
        })
        .take(2000)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};

    fn poll(mut job: SearchJob) -> Result<SearchReport, String> {
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            if let Some(report) = job.poll() {
                assert!(job.poll().is_none());
                return report;
            }
            assert!(Instant::now() < deadline, "search timed out");
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    #[test]
    fn explorer_orders_folders_and_toggles() {
        let tmp = tempfile::tempdir().unwrap();
        fs::create_dir(tmp.path().join("Zfolder")).unwrap();
        fs::write(tmp.path().join("A.txt"), "a").unwrap();
        fs::write(tmp.path().join("Zfolder/child.rs"), "b").unwrap();
        let mut tree = Workspace::default();
        tree.open(tmp.path()).unwrap();
        assert!(tree.rows[0].directory);
        assert_eq!(tree.rows.len(), 2);
        tree.toggle(0).unwrap();
        assert!(tree.rows[0].expanded);
        assert_eq!(tree.rows[1].depth, 1);
        assert!(tree.rows[1].path.ends_with("child.rs"));
        tree.toggle(0).unwrap();
        assert_eq!(tree.rows.len(), 2);
        assert!(tree.open(&tmp.path().join("A.txt")).is_err());
        assert_eq!(tree.rows.len(), 2);
    }

    #[test]
    fn search_reads_text_filters_and_preserves_offsets() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        fs::create_dir(root.join("src")).unwrap();
        fs::create_dir(root.join(".git")).unwrap();
        fs::write(root.join(".git/hidden.rs"), "Needle").unwrap();
        fs::write(root.join("src/ignore.rs"), "Needle").unwrap();
        fs::write(root.join("src/match.rs"), "中\r\nNeedle xneedle\rNeedle").unwrap();
        fs::write(root.join("root.h"), "needle").unwrap();
        fs::write(root.join("broken.rs"), b"\x00Needle").unwrap();
        let options = SearchOptions {
            whole_word: true,
            ..Default::default()
        };
        let report = poll(search(
            root.into(),
            "needle".into(),
            "*.rs *.cpp;*.h !**/ignore.rs".into(),
            options,
            true,
        ))
        .unwrap();
        assert_eq!(
            (report.files, report.skipped, report.matches.len()),
            (2, 1, 3)
        );
        assert_eq!(report.matches[0].line, 1);
        assert_eq!(report.matches[0].range, 5..11);
        assert_eq!(report.matches[1].line, 2);
        let report = poll(search(
            root.into(),
            "needle".into(),
            "*.h *.rs".into(),
            options,
            false,
        ))
        .unwrap();
        assert_eq!(report.matches.len(), 1);
        let regex = SearchOptions {
            regex: true,
            ..Default::default()
        };
        assert!(poll(search(root.into(), "[".into(), String::new(), regex, true)).is_err());
    }

    #[test]
    fn utf16_and_truncation() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("file.txt");
        let bytes = [0xff, 0xfe]
            .into_iter()
            .chain("中\nword".encode_utf16().flat_map(u16::to_le_bytes))
            .collect::<Vec<_>>();
        fs::write(&path, bytes).unwrap();
        let report = poll(search(
            tmp.path().into(),
            "word".into(),
            "*.txt".into(),
            Default::default(),
            true,
        ))
        .unwrap();
        assert_eq!(
            (report.matches[0].range.clone(), report.matches[0].line),
            (4..8, 1)
        );
        fs::write(path, "x ".repeat(MAX_MATCHES + 1)).unwrap();
        let report = poll(search(
            tmp.path().into(),
            "x".into(),
            String::new(),
            Default::default(),
            true,
        ))
        .unwrap();
        assert!(report.truncated);
        assert_eq!(report.matches.len(), MAX_MATCHES);
    }

    #[cfg(unix)]
    #[test]
    fn refuses_symlink_loops() {
        let tmp = tempfile::tempdir().unwrap();
        std::os::unix::fs::symlink(tmp.path(), tmp.path().join("loop")).unwrap();
        fs::write(tmp.path().join("x"), "one").unwrap();
        let report = poll(search(
            tmp.path().into(),
            "one".into(),
            String::new(),
            Default::default(),
            true,
        ))
        .unwrap();
        assert_eq!(report.files, 1);
        let mut tree = Workspace::default();
        tree.open(tmp.path()).unwrap();
        assert_eq!(tree.rows.len(), 1);
    }

    #[test]
    fn outline_gets_symbol_lines() {
        let doc = Document::from_text(
            "pub async fn hello() {}\ndef hola():\nclass World:\nint main() {\n//class No:\n",
        );
        assert_eq!(
            symbols(&doc),
            [
                (0, "hello".into()),
                (1, "hola".into()),
                (2, "World".into()),
                (3, "main".into())
            ]
        );
    }
}
