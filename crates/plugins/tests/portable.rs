use notepadcp_plugins::PluginManager;
use serde_json::json;
use std::{fmt::Write, fs, path::PathBuf};

const BUFFER: &str = r#"
    (memory (export "memory") 1)
    (func (export "ncp_buffer") (result i32) i32.const 8)
    (func (export "ncp_capacity") (result i32) i32.const 1024)
"#;
struct Sandbox(PathBuf);
impl Sandbox {
    fn new() -> Self {
        use std::sync::atomic::{AtomicUsize, Ordering};
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let dir = std::env::temp_dir().join(format!(
            "ncp-wasm-tests-{}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&dir).unwrap();
        Self(dir)
    }
    fn source(&self, wasm: &[u8], version: u32) -> PathBuf {
        let mut hex = String::new();
        for byte in wasm {
            write!(&mut hex, "{byte:02x}").unwrap();
        }
        let source = self.0.join("example.json");
        fs::write(
            &source,
            json!({
                "api_version": version, "id": "test-wasm", "name": "Wasm test",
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
impl Drop for Sandbox {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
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
    let source = tmp.source(&wasm, 2);
    let installed = tmp.0.join("installed");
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
    assert_eq!(blocked.api_version, 2);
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
        (1, format!("(module {BUFFER} (func (export \"command\") (param i32) (result i32) local.get 0))")),
        (2, format!("(module (import \"host\" \"unsupported\" (func)) {BUFFER})")),
        (2, format!("(module {BUFFER} (func $init) (start $init))")),
        (2, "(module (memory (export \"memory\") 64))".into()),
        (2, format!("(module {BUFFER} (func (export \"command\") (result i32) i32.const 0))")),
    ];
    for (version, wat) in cases {
        let wasm = wat::parse_str(wat).unwrap();
        let tmp = Sandbox::new();
        let mut manager = PluginManager::new();
        assert!(manager
            .install(&tmp.source(&wasm, version), &tmp.0.join("installed"))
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
            .install(&tmp.source(&wasm, 2), &tmp.0.join("installed"))
            .unwrap();
        assert!(manager.run_command("test-wasm.add", "untouched").is_err());
    }
}

#[test]
fn built_rust_sdk_example_runs_non_ascii_utf8_unchanged() {
    let tmp = Sandbox::new();
    let mut manager = PluginManager::new();
    let path =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../plugin-sdk/examples/sample-wasm.json");
    manager.install(&path, &tmp.0.join("installed")).unwrap();
    assert_eq!(
        manager
            .run_command("sample-wasm.upper-ascii", "hello 世界 🙂")
            .unwrap(),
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
    let path = tmp.source(&wasm, 2);
    let original = fs::read(&path).unwrap();
    let mut dropped = PluginManager::new();
    assert!(dropped.load_dir(&tmp.0).is_empty());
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
    let install = tmp.0.join("installed");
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
