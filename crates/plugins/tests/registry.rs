use notepadcp_plugins::{PluginManager, TokenKind, MAX_HIGHLIGHT_BYTES, MAX_MANIFEST_BYTES};
use std::{
    fs,
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

struct Temp(PathBuf);
impl Temp {
    fn new() -> Self {
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let path =
            std::env::temp_dir().join(format!("notepadcp-plugin-{}-{stamp}", std::process::id()));
        fs::create_dir(&path).unwrap();
        Self(path)
    }
}
impl Drop for Temp {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn builtin_packages_and_flags() {
    let mut m = PluginManager::new();
    assert_eq!(m.plugins().count(), 3);
    assert_eq!(m.themes().count(), 3);
    assert!(!m.set_enabled("notepadcp-core-themes", false));
    assert!(m.set_enabled("notepadcp-themes", false));
    assert!(m.theme("solarized-dusk").is_none());
    assert!(m.theme("classic").is_some());
    assert!(m.theme("modern").is_some());
    assert!(m.uninstall("notepadcp-themes").is_err());
    assert!(m.set_enabled("notepadcp-syntax", false));
    assert_eq!(m.languages().count(), 0);
    assert!(m.set_enabled("notepadcp-syntax", true));
    assert!(m.languages().count() >= 20);
}

#[test]
fn lexer_returns_utf8_boundaries_and_manual_override() {
    let m = PluginManager::new();
    let code = "let 变量 = 1.25e-3; // 中文\nprintln!(\"é\");";
    let tokens = m.highlight(Path::new("TEST.RS"), code);
    let actual: Vec<_> = tokens
        .iter()
        .map(|s| (&code[s.range.clone()], s.kind))
        .collect();
    assert_eq!(
        actual,
        [
            ("let", TokenKind::Keyword),
            ("1.25e-3", TokenKind::Number),
            ("// 中文", TokenKind::Comment),
            ("\"é\"", TokenKind::String)
        ]
    );
    for pair in tokens.windows(2) {
        assert!(pair[0].range.end <= pair[1].range.start);
    }
    assert_eq!(
        m.detect_language(Path::new("hello.TSX")),
        Some("typescript")
    );
    assert_eq!(m.highlight_language("sql", "select SELECT").len(), 2);
    assert_eq!(
        m.highlight_language("html", "<a name=\"中文\">x</a>").len(),
        5
    );
    assert!(m
        .highlight_language("rust", &" ".repeat(MAX_HIGHLIGHT_BYTES + 1))
        .is_empty());
}
const PLUGIN: &str = r##"{"api_version":1,"id":"testing-only","name":"Testing","version":"1","permissions":["syntax"],"languages":[{"id":"test-config","extensions":["testcfg"],"line_comments":["#"],"keywords":["yes"]}]}"##;

#[test]
fn installation_reload_and_uninstall() {
    let t = Temp::new();
    let env_path = std::env::var_os("NOTEPADCP_TEMPLATE_MANIFEST").map(PathBuf::from);
    let (id, lang, sample, source) = if let Some(path) = env_path {
        ("example-notepadcp-plugin", "sample-config", "setting", path)
    } else {
        let path = t.0.join("source.json");
        fs::write(&path, PLUGIN).unwrap();
        ("testing-only", "test-config", "yes", path)
    };
    let installed = t.0.join("plugins");
    let mut m = PluginManager::new();
    assert_eq!(m.install(&source, &installed).unwrap(), id);
    assert!(m.install(&source, &installed).is_err());
    assert_eq!(m.highlight_language(lang, sample).len(), 1);
    assert!(m.set_enabled(id, false));
    assert!(m.highlight_language(lang, sample).is_empty());
    let mut loaded = PluginManager::new();
    assert!(loaded.load_dir(&installed).is_empty());
    assert_eq!(loaded.highlight_language(lang, sample).len(), 1);
    loaded.uninstall(id).unwrap();
    assert!(loaded.highlight_language(lang, sample).is_empty());
    assert!(fs::read_dir(installed).unwrap().next().is_none());
}

#[test]
fn malformed_and_oversized_files_do_not_block_valid_plugin() {
    let t = Temp::new();
    let mpath = t.0.join("invalid.json");
    fs::write(&mpath, PLUGIN.replace("\"syntax\"", "\"network\"")).unwrap();
    fs::write(
        t.0.join("version.json"),
        PLUGIN.replace("\"api_version\":1", "\"api_version\":2"),
    )
    .unwrap();
    fs::write(t.0.join("slow.json"), vec![b' '; MAX_MANIFEST_BYTES + 1]).unwrap();
    fs::write(t.0.join("valid.json"), PLUGIN).unwrap();
    fs::write(
        t.0.join("official.json"),
        include_str!("../../../plugins/notepadcp-syntax.json"),
    )
    .unwrap();
    let mut m = PluginManager::new();
    assert_eq!(m.load_dir(&t.0).len(), 3);
    assert_eq!(m.highlight_language("test-config", "yes").len(), 1);
}
