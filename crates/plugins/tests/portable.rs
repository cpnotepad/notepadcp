use notepadcp_plugins::PluginManager;
use serde_json::json;
use std::{fmt::Write, fs, path::PathBuf};

const BUFFER: &str = r#"
    (memory (export "memory") 1)
    (func (export "ncp_buffer") (result i32) i32.const 8)
    (func (export "ncp_capacity") (result i32) i32.const 1024)
"#;
struct Sandbox(tempfile::TempDir);
impl Sandbox {
    fn new() -> Self {
        Self(
            tempfile::Builder::new()
                .prefix("notepadcp-wasm-test-")
                .tempdir()
                .expect("create an isolated Wasm fixture directory"),
        )
    }
    fn source(&self, wasm: &[u8]) -> PathBuf {
        let mut hex = String::new();
        for byte in wasm {
            write!(&mut hex, "{byte:02x}").unwrap();
        }
        let source = self.0.path().join("example.json");
        fs::write(
            &source,
            json!({
                "format": "notepadcp-plugin", "id": "test-wasm", "name": "Wasm test",
                "version": "1.0.0", "permissions": ["commands"], "wasm_hex": hex,
                "commands": [{
                    "id":"test-wasm.add", "name":"Add", "action":{"op":"wasm","export":"command"}
                }]
            })
            .to_string(),
        )
        .unwrap();
        source
    }
}

#[test]
fn command_is_registered_and_runs_in_isolated_fresh_memory() {
    let body = r#"
      (global $count (mut i32) (i32.const 64))
      (func (export "command") (param $len i32) (result i32)
        global.get $count i32.const 1 i32.add global.set $count
        i32.const 8 local.get $len i32.add global.get $count i32.store8
        local.get $len i32.const 1 i32.add)
    "#;
    let wasm = wat::parse_str(format!("(module {BUFFER} {body})")).unwrap();
    let tmp = Sandbox::new();
    let source = tmp.source(&wasm);
    let installed = tmp.0.path().join("installed");
    let mut plugins = PluginManager::new();
    assert_eq!(plugins.install(&source, &installed).unwrap(), "test-wasm");
    assert!(plugins.commands().any(|cmd| cmd.id == "test-wasm.add"));
    assert_eq!(
        plugins.run_command("test-wasm.add", "你好").unwrap(),
        "你好A"
    );
    assert_eq!(plugins.run_command("test-wasm.add", "🙂").unwrap(), "🙂A");
    assert!(plugins.set_enabled("test-wasm", false));
    assert!(plugins.run_command("test-wasm.add", "untouched").is_err());
    let fingerprint = plugins
        .plugins()
        .find(|p| p.id == "test-wasm")
        .unwrap()
        .fingerprint;
    let mut reloaded = PluginManager::new();
    assert!(reloaded.load_dir(&installed).is_empty());
    let blocked = reloaded.plugins().find(|p| p.id == "test-wasm").unwrap();
    assert!(blocked.needs_approval);
    assert!(!blocked.enabled);
    assert!(blocked.executes_wasm);
    assert_eq!(blocked.command_count, 1);
    assert!(!reloaded.commands().any(|c| c.id == "test-wasm.add"));
    assert!(!reloaded.set_enabled("test-wasm", true));
    assert!(reloaded.run_command("test-wasm.add", "").is_err());
    assert!(reloaded.approve_existing("test-wasm", &fingerprint));
    assert!(reloaded.run_command("test-wasm.add", "").is_err());
    assert!(reloaded.set_enabled("test-wasm", true));
    assert_eq!(reloaded.run_command("test-wasm.add", "").unwrap(), "A");
    reloaded.uninstall("test-wasm").unwrap();
    assert!(!reloaded.commands().any(|cmd| cmd.id == "test-wasm.add"));
}

#[test]
fn unsupported_manifests_and_modules_are_not_registered() {
    let cases = [
        format!("(module (import \"host\" \"unsupported\" (func)) {BUFFER})"),
        format!("(module {BUFFER} (func $init) (start $init))"),
        "(module (memory (export \"memory\") 64))".into(),
        format!("(module {BUFFER} (func (export \"command\") (result i32) i32.const 0))"),
    ];
    for wat in cases {
        let wasm = wat::parse_str(wat).unwrap();
        let tmp = Sandbox::new();
        let mut manager = PluginManager::new();
        assert!(manager
            .install(&tmp.source(&wasm), &tmp.0.path().join("installed"))
            .is_err());
        assert!(!manager.commands().any(|cmd| cmd.id == "test-wasm.add"));
    }
}

#[test]
fn malformed_output_and_instruction_limits_fail_without_a_replacement() {
    let cases = [
        "i32.const 1025",
        "i32.const -1",
        "i32.const 8 i32.const 255 i32.store8 i32.const 1",
        "(loop $loop br $loop) i32.const 0",
    ];
    for body in cases {
        let wasm = wat::parse_str(format!(
            "(module {BUFFER} (func (export \"command\") (param i32) (result i32) {body}))"
        ))
        .unwrap();
        let tmp = Sandbox::new();
        let mut manager = PluginManager::new();
        manager
            .install(&tmp.source(&wasm), &tmp.0.path().join("installed"))
            .unwrap();
        assert!(manager.run_command("test-wasm.add", "untouched").is_err());
    }
}

#[test]
fn built_rust_sdk_example_runs_non_ascii_utf8_unchanged() {
    let tmp = Sandbox::new();
    let mut manager = PluginManager::new();
    let (path, command) =
        if let Some(template) = std::env::var_os("NOTEPADCP_TEMPLATE_WASM_MANIFEST") {
            (
                PathBuf::from(template),
                "template-wasm-starter.uppercase-ascii",
            )
        } else {
            (
                PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                    .join("../plugin-sdk/examples/sample-wasm.json"),
                "sample-wasm.upper-ascii",
            )
        };
    manager
        .install(&path, &tmp.0.path().join("installed"))
        .unwrap();
    assert_eq!(
        manager.run_command(command, "hello 世界 🙂").unwrap(),
        "HELLO 世界 🙂"
    );
}

#[test]
fn approval_matches_exact_bytes_and_install_uses_reviewed_snapshot() {
    let wasm = wat::parse_str(format!(
        "(module {BUFFER} (func (export \"command\") (param i32) (result i32) local.get 0))"
    ))
    .unwrap();
    let tmp = Sandbox::new();
    let path = tmp.source(&wasm);
    let original = fs::read(&path).unwrap();
    let mut dropped = PluginManager::new();
    assert!(dropped.load_dir(tmp.0.path()).is_empty());
    assert!(dropped
        .plugins()
        .any(|p| p.id == "test-wasm" && p.needs_approval));
    assert!(!dropped.set_enabled("test-wasm", true));
    assert!(dropped.run_command("test-wasm.add", "manual").is_err());
    let mut manager = PluginManager::new();
    let prepared = manager.prepare_install(&path).unwrap();
    let info = prepared.info().clone();
    assert!(info.needs_approval);
    assert!(!manager.commands().any(|c| c.id == "test-wasm.add"));
    let mut changed = original.clone();
    changed.push(b' ');
    fs::write(&path, &changed).unwrap();
    let install = tmp.0.path().join("installed");
    manager.install_prepared(prepared, &install).unwrap();
    let on_disk = install.join("plugin-test-wasm.json");
    assert_eq!(fs::read(&on_disk).unwrap(), original);
    assert_eq!(
        manager.run_command("test-wasm.add", "original").unwrap(),
        "original"
    );

    fs::write(&on_disk, changed).unwrap();
    let mut reloaded = PluginManager::new();
    assert!(reloaded.load_dir(&install).is_empty());
    assert!(!reloaded.approve_existing("test-wasm", &info.fingerprint));
    assert!(!reloaded.set_enabled("test-wasm", true));
    let changed = reloaded.plugins().find(|p| p.id == "test-wasm").unwrap();
    assert!(changed.needs_approval);
    assert_ne!(changed.fingerprint, info.fingerprint);
    assert!(reloaded.approve_existing("test-wasm", &changed.fingerprint));
    assert!(reloaded.set_enabled("test-wasm", true));
}

#[test]
fn mixed_contributions_remain_disabled_until_entire_package_is_reviewed() {
    let tmp = Sandbox::new();
    let example = include_str!("../../plugin-sdk/examples/sample-wasm.json");
    let mut manifest: serde_json::Value = serde_json::from_str(example).unwrap();
    manifest["id"] = "mixed-fixture".into();
    manifest["name"] = "Mixed Fixture".into();
    manifest["permissions"] = json!(["themes", "syntax", "commands"]);
    let example: serde_json::Value =
        serde_json::from_str(include_str!("../../../plugins/notepadcp-themes.json")).unwrap();
    let mut theme = example["themes"][0].clone();
    theme["id"] = "mixed-theme".into();
    manifest["themes"] = json!([theme]);
    manifest["languages"] = json!([{
        "id":"mixed-syntax","extensions":["mixed"],"keywords":["hello"]
    }]);
    manifest["commands"].as_array_mut().unwrap().push(json!({
        "id":"mixed-fixture.brackets","name":"Wrap in brackets",
        "action":{"op":"wrap","before":"[","after":"]"}
    }));
    let source = tmp.0.path().join("mixed.json");
    let content = serde_json::to_vec(&manifest).unwrap();
    fs::write(&source, &content).unwrap();
    let mut m = PluginManager::new();
    assert!(m.load_dir(tmp.0.path()).is_empty());
    let info = m.plugins().find(|p| p.id == "mixed-fixture").unwrap();
    assert!(info.needs_approval && !info.enabled && info.executes_wasm);
    assert!(m.theme("mixed-theme").is_none());
    assert!(m.detect_language(&PathBuf::from("fixture.mixed")).is_none());
    assert!(m.run_command("mixed-fixture.brackets", "test").is_err());
    assert!(!m.set_enabled("mixed-fixture", true));
    assert!(m.approve_existing("mixed-fixture", &info.fingerprint));
    assert!(m.set_enabled("mixed-fixture", true));
    let theme = m.theme("mixed-theme").unwrap();
    assert!(!theme.palette(false).is_dark());
    assert!(theme.palette(true).is_dark());
    assert_eq!(
        m.detect_language(&PathBuf::from("fixture.mixed")),
        Some("mixed-syntax")
    );
    assert_eq!(
        m.run_command("mixed-fixture.brackets", "你好").unwrap(),
        "[你好]"
    );
    assert_eq!(
        m.run_command("sample-wasm.upper-ascii", "hello 世界")
            .unwrap(),
        "HELLO 世界"
    );

    let mut changed = content;
    changed.push(b'\n');
    fs::write(&source, &changed).unwrap();
    let mut changed = PluginManager::new();
    assert!(changed.load_dir(tmp.0.path()).is_empty());
    assert!(!changed.approve_existing("mixed-fixture", &info.fingerprint));
    assert!(changed.theme("mixed-theme").is_none());
    assert!(changed
        .run_command("mixed-fixture.brackets", "test")
        .is_err());
}

#[test]
fn wasm_must_match_declared_commands_and_capabilities() {
    let tmp = Sandbox::new();
    let example = include_str!("../../plugin-sdk/examples/sample-wasm.json");
    let base: serde_json::Value = serde_json::from_str(example).unwrap();
    let target = tmp.0.path().join("installed");
    let manifest = tmp.0.path().join("fixture.json");
    let mut no_module = base.clone();
    no_module.as_object_mut().unwrap().remove("wasm_hex");
    let mut unused_module = base.clone();
    unused_module["commands"][0]["action"] = json!({"op":"wrap","before":"(","after":")"});
    let mut null_value = base.clone();
    null_value["wasm_hex"] = serde_json::Value::Null;
    let mut duplicated_capability = base.clone();
    duplicated_capability["permissions"] = json!(["commands", "commands"]);
    let mut no_capability = base;
    no_capability["permissions"] = json!([]);
    for bad in [
        no_module,
        unused_module,
        null_value,
        duplicated_capability,
        no_capability,
    ] {
        fs::write(&manifest, serde_json::to_vec(&bad).unwrap()).unwrap();
        assert!(PluginManager::new().install(&manifest, &target).is_err());
    }
    assert!(!target.exists());
}
