use notepadcp_plugins::{PluginManager, TokenKind, MAX_HIGHLIGHT_BYTES, MAX_MANIFEST_BYTES};
use std::{
    fs,
    path::{Path, PathBuf},
};

fn fixture_dir() -> tempfile::TempDir {
    tempfile::Builder::new()
        .prefix("notepadcp-plugin-test-")
        .tempdir()
        .expect("create an isolated plugin fixture directory")
}

#[test]
fn fixture_directories_are_unique_even_when_created_together() {
    let ready = std::sync::Barrier::new(12);
    let dirs = std::thread::scope(|threads| {
        (0..12)
            .map(|_| {
                threads.spawn(|| {
                    ready.wait();
                    fixture_dir()
                })
            })
            .collect::<Vec<_>>()
            .into_iter()
            .map(|worker| worker.join().unwrap())
            .collect::<Vec<_>>()
    });
    assert!(dirs.iter().all(|dir| dir.path().is_dir()));
    let paths: std::collections::BTreeSet<_> = dirs.iter().map(|dir| dir.path()).collect();
    assert_eq!(paths.len(), dirs.len());
}

#[test]
fn builtin_packages_and_flags() {
    let mut m = PluginManager::new();
    assert_eq!(m.plugins().count(), 4);
    assert_eq!(m.themes().count(), 3);
    assert!(!m.set_enabled("notepadcp-core-themes", false));
    assert!(m.set_enabled("notepadcp-themes", false));
    assert!(m.theme("solarized-dusk").is_none());
    assert!(m.theme("classic").is_some());
    assert!(m.theme("modern").is_some());
    let builtins: Vec<_> = m.plugins().filter(|p| p.builtin).map(|p| p.id).collect();
    assert_eq!(builtins.len(), 4);
    for id in builtins {
        assert!(m.uninstall(&id).is_err());
        assert!(m.plugins().any(|p| p.id == id && p.builtin));
    }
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
const PLUGIN: &str = r##"{"format":"notepadcp-plugin","id":"testing-only","name":"Testing","version":"1","permissions":["syntax"],"languages":[{"id":"test-config","extensions":["testcfg"],"line_comments":["#"],"keywords":["yes"]}]}"##;

#[test]
fn installation_reload_and_uninstall() {
    let t = fixture_dir();
    let env_path = std::env::var_os("NOTEPADCP_TEMPLATE_MANIFEST").map(PathBuf::from);
    let verify_template = env_path.is_some();
    let (id, lang, sample, source) = if let Some(path) = env_path {
        ("example-notepadcp-plugin", "sample-config", "setting", path)
    } else {
        let path = t.path().join("source.json");
        fs::write(&path, PLUGIN).unwrap();
        ("testing-only", "test-config", "yes", path)
    };
    let installed = t.path().join("plugins");
    let mut m = PluginManager::new();
    assert_eq!(m.install(&source, &installed).unwrap(), id);
    assert!(m.install(&source, &installed).is_err());
    assert_eq!(m.highlight_language(lang, sample).len(), 1);
    if verify_template {
        let theme = m.theme("sample-night").unwrap();
        assert!(!theme.palette(false).is_dark());
        assert!(theme.palette(true).is_dark());
        assert_eq!(
            m.run_command("sample.bold", "测试 hello").unwrap(),
            "**测试 hello**"
        );
    }
    assert!(m.set_enabled(id, false));
    assert!(m.highlight_language(lang, sample).is_empty());
    let mut loaded = PluginManager::new();
    assert!(loaded.load_dir(&installed).is_empty());
    assert_eq!(loaded.highlight_language(lang, sample).len(), 1);
    loaded.uninstall(id).unwrap();
    assert!(loaded.highlight_language(lang, sample).is_empty());
    assert!(fs::read_dir(installed).unwrap().all(|entry| entry
        .unwrap()
        .path()
        .extension()
        .is_none_or(|ext| ext != "json")));
}

#[test]
fn malformed_and_oversized_files_do_not_block_valid_plugin() {
    let t = fixture_dir();
    let mpath = t.path().join("invalid.json");
    fs::write(&mpath, PLUGIN.replace("\"syntax\"", "\"network\"")).unwrap();
    fs::write(
        t.path().join("version.json"),
        PLUGIN.replace("\"notepadcp-plugin\"", "\"unsupported-plugin\""),
    )
    .unwrap();
    fs::write(
        t.path().join("slow.json"),
        vec![b' '; MAX_MANIFEST_BYTES + 1],
    )
    .unwrap();
    fs::write(t.path().join("valid.json"), PLUGIN).unwrap();
    fs::write(
        t.path().join("official.json"),
        include_str!("../../../plugins/notepadcp-syntax.json"),
    )
    .unwrap();
    let mut m = PluginManager::new();
    assert_eq!(m.load_dir(t.path()).len(), 3);
    assert_eq!(m.highlight_language("test-config", "yes").len(), 1);
}

#[test]
fn legacy_numeric_manifests_are_rejected_and_left_on_disk() {
    let t = fixture_dir();
    let install = t.path().join("installed");
    let mut manager = PluginManager::new();
    for legacy in [1, 2] {
        let path = t.path().join(format!("legacy-{legacy}.json"));
        let json = PLUGIN.replace(
            r#""format":"notepadcp-plugin""#,
            &format!(r#""api_version":{legacy}"#),
        );
        fs::write(&path, &json).unwrap();
        let error = manager.install(&path, &install).unwrap_err().to_string();
        assert!(
            error.contains("current NotepadCP plugin template"),
            "{error}"
        );
        assert_eq!(fs::read_to_string(&path).unwrap(), json);
    }
    assert!(!install.exists());
    assert_eq!(manager.load_dir(t.path()).len(), 2);
    assert_eq!(manager.highlight_language("test-config", "yes").len(), 0);
    assert_eq!(fs::read_dir(t.path()).unwrap().count(), 2);
}

#[test]
fn imported_udl_is_used_as_syntax_data_under_the_current_format() {
    let t = fixture_dir();
    let source = if let Some(path) = std::env::var_os("NOTEPADCP_TEMPLATE_UDL_MANIFEST") {
        PathBuf::from(path)
    } else {
        let p = t.path().join("udl.json");
        fs::write(
            &p,
            r##"{
            "format":"notepadcp-plugin","id":"fixture-udl-cjk","name":"Fixture",
            "version":"1.0.0","permissions":["syntax"],"languages":[{
                "id":"fixture-udl-cjk","extensions":["fixturezh"],"keywords":["设置"],
                "line_comments":["#"],"quotes":["'"]
            }]
        }"##,
        )
        .unwrap();
        p
    };
    let mut m = PluginManager::new();
    assert_eq!(
        m.install(&source, &t.path().join("installed")).unwrap(),
        "fixture-udl-cjk"
    );
    let input = "设置 # 中文\n'字符'";
    let result: Vec<_> = m
        .highlight(Path::new("test.fixturezh"), input)
        .into_iter()
        .map(|hit| (&input[hit.range], hit.kind))
        .collect();
    assert_eq!(
        result,
        [
            ("设置", TokenKind::Keyword),
            ("# 中文", TokenKind::Comment),
            ("'字符'", TokenKind::String)
        ]
    );
    assert!(m.command_ids_for("fixture-udl-cjk").is_empty());
}

const COMMAND_PLUGIN: &str = r#"{
    "format":"notepadcp-plugin", "id":"commands-test","name":"Command Test","version":"1",
    "permissions":["commands"],"commands":[{
        "id":"test.braces","name":"Wrap in braces",
        "action":{"op":"wrap","before":"{","after":"}"}
    }]
}"#;

#[test]
fn commands_require_permission_and_respect_enable_disable() {
    let t = fixture_dir();
    let source = t.path().join("command.json");
    let mut m = PluginManager::new();
    for wrong in [
        COMMAND_PLUGIN.replace("\"commands\"]", "\"syntax\"]"),
        COMMAND_PLUGIN.replace("\"op\":\"wrap\"", "\"op\":\"eval\""),
        COMMAND_PLUGIN.replace("\"before\"", "\"shell\""),
        COMMAND_PLUGIN.replace("test.braces", "text-tools.uppercase"),
    ] {
        fs::write(&source, wrong).unwrap();
        assert!(m.install(&source, &t.path().join("installed")).is_err());
    }
    fs::write(&source, COMMAND_PLUGIN).unwrap();
    m.install(&source, &t.path().join("installed")).unwrap();
    assert_eq!(m.run_command("test.braces", "猫").unwrap(), "{猫}");
    assert!(m
        .commands()
        .any(|c| c.id == "test.braces" && c.name == "Wrap in braces"));
    assert!(m.set_enabled("commands-test", false));
    assert!(m.run_command("test.braces", "text").is_err());
    assert!(!m.commands().any(|c| c.id == "test.braces"));
    assert_eq!(m.run_command("text-tools.uppercase", "éß").unwrap(), "ÉSS");
    assert_eq!(
        m.run_command("text-tools.snippet-divider", "").unwrap(),
        "---"
    );
    assert!(m
        .run_command("text-tools.wrap-parens", &"a".repeat(256 * 1024 + 1))
        .is_err());
    assert!(m
        .run_command("text-tools.number", &"\n".repeat(32_769))
        .is_err());
    assert!(m
        .run_command(
            "text-tools.json-pretty",
            &format!("{}0{}", "[".repeat(200), "]".repeat(200))
        )
        .is_err());
}
