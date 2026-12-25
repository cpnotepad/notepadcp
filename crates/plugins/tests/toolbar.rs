// SPDX-License-Identifier: MIT
use notepadcp_plugins::PluginManager;
use serde_json::{json, Value};
use std::{
    fs,
    path::{Path, PathBuf},
};
fn rows(first: &str) -> Vec<String> {
    let mut out = vec!["0".to_owned(); 16];
    out[0] = first.into();
    out
}
fn manifest(toolbar: Value) -> Value {
    json!({"format":"notepadcp-plugin","id":"toolbar-test","name":"Toolbar fixture",
        "version":"1","permissions":["commands"],
        "commands":[{"id":"toolbar-test.action","name":"Original label","action":{"op":"uppercase"},"toolbar":toolbar}]})
}
fn source(dir: &Path, m: &Value) -> PathBuf {
    let p = dir.join("source.json");
    fs::write(&p, serde_json::to_vec(m).unwrap()).unwrap();
    p
}
fn custom(m: &PluginManager) -> Vec<notepadcp_plugins::PluginToolbarButton> {
    m.toolbar_buttons()
        .into_iter()
        .filter(|button| button.command_id.starts_with("toolbar-test."))
        .collect()
}
#[test]
fn default_label_masks_and_install_lifecycle() {
    let dir = tempfile::tempdir().unwrap();
    let src = source(dir.path(), &manifest(json!({"dark":rows("8001")})));
    let mut m = PluginManager::new();
    let ready = m.prepare_install(&src).unwrap();
    assert!(custom(&m).is_empty());
    let install = dir.path().join("installed");
    m.install_prepared(ready, &install).unwrap();
    let b = custom(&m).pop().unwrap();
    assert_eq!(b.command_id, "toolbar-test.action");
    assert_eq!(b.label, "Original label");
    assert_eq!(b.dark[0], 0x8001);
    assert_eq!(b.light, b.dark);
    assert_eq!(m.run_command(&b.command_id, "text").unwrap(), "TEXT");
    assert!(m.set_enabled("toolbar-test", false));
    assert!(custom(&m).is_empty());
    assert!(m.set_enabled("toolbar-test", true));
    assert_eq!(custom(&m).len(), 1);
    let mut reloaded = PluginManager::new();
    assert!(reloaded.load_dir(&install).is_empty());
    assert_eq!(custom(&reloaded), vec![b]);
    reloaded.uninstall("toolbar-test").unwrap();
    assert!(custom(&reloaded).is_empty());
    let src = source(
        dir.path(),
        &manifest(json!({"label":"转换","light":rows("F"),"dark":rows("ABCD")})),
    );
    reloaded.install(&src, &install).unwrap();
    let b = custom(&reloaded).pop().unwrap();
    assert_eq!(b.label, "转换");
    assert_eq!(b.light[0], 15);
    assert_eq!(b.dark[0], 0xABCD);
}
#[test]
fn strict_schema_and_namespace() {
    let t = tempfile::tempdir().unwrap();
    let manager = PluginManager::new();
    for invalid in [
        json!(null),
        json!({}),
        json!({"light":null}),
        json!({"light":["8000"]}),
        json!({"light":rows("10000")}),
        json!({"light":rows("0xF")}),
        json!({"light":rows("")}),
        json!({"light":rows("0")}),
        json!({"light":rows("8000"),"dark":rows("nope")}),
        json!({"light":rows("8000"),"svg":"<svg/>"}),
        json!({"light":rows("8000"),"path":"icon.png"}),
        json!({"light":rows("8000"),"label":""}),
        json!({"light":rows("8000"),"label":"\u{202e}evil"}),
        json!({"light":rows("8000"),"label":"a".repeat(65)}),
    ] {
        assert!(
            manager
                .prepare_install(&source(t.path(), &manifest(invalid.clone())))
                .is_err(),
            "{invalid}"
        );
    }
    let valid = manifest(json!({"light":rows("8000")}));
    let mut wrong = valid.clone();
    wrong["commands"][0]["id"] = json!("cpnotepad-json-tools.tree");
    assert!(manager.prepare_install(&source(t.path(), &wrong)).is_err());
    wrong["commands"][0]["id"] = json!("toolbar-test.");
    assert!(manager.prepare_install(&source(t.path(), &wrong)).is_err());
    let mut fake = valid.clone();
    fake["id"] = json!("cpnotepad-json-tools");
    fake["commands"][0]["id"] = json!("cpnotepad-json-tools.tree");
    assert!(manager.prepare_install(&source(t.path(), &fake)).is_err());
    let mut fallback = valid.clone();
    fallback["commands"][0]["name"] = json!("good\u{200f}bad");
    assert!(manager
        .prepare_install(&source(t.path(), &fallback))
        .is_err());
    let mut over = valid.clone();
    over["commands"] = Value::Array(
        (0..5)
            .map(|i| {
                let mut cmd = valid["commands"][0].clone();
                cmd["id"] = json!(format!("toolbar-test.action{i}"));
                cmd
            })
            .collect(),
    );
    assert!(manager.prepare_install(&source(t.path(), &over)).is_err());
    let mut duplicate = valid.clone();
    duplicate["commands"]
        .as_array_mut()
        .unwrap()
        .push(valid["commands"][0].clone());
    assert!(manager
        .prepare_install(&source(t.path(), &duplicate))
        .is_err());
    let path = source(t.path(), &valid);
    let bytes = fs::read_to_string(&path).unwrap().replace(
        "\"light\":[",
        "\"label\":\"one\",\"label\":\"two\",\"light\":[",
    );
    fs::write(&path, bytes).unwrap();
    assert!(manager.prepare_install(&path).is_err());
}
#[test]
fn wasm_toolbar_requires_existing_exact_review() {
    let t = tempfile::tempdir().unwrap();
    let wasm = wat::parse_str(
        r#"(module
        (memory (export "memory") 1)
        (func (export "ncp_buffer") (result i32) i32.const 8)
        (func (export "ncp_capacity") (result i32) i32.const 1024)
        (func (export "command") (param i32) (result i32) local.get 0)
    )"#,
    )
    .unwrap();
    let mut spec = manifest(json!({"light":rows("8000")}));
    spec["wasm_hex"] = json!(wasm.iter().map(|b| format!("{b:02x}")).collect::<String>());
    spec["commands"][0]["action"] = json!({"op":"wasm","export":"command"});
    let src = source(t.path(), &spec);
    let install = t.path().join("installed");
    let mut m = PluginManager::new();
    m.install(&src, &install).unwrap();
    let fingerprint = m
        .plugins()
        .find(|p| p.id == "toolbar-test")
        .unwrap()
        .fingerprint;
    assert_eq!(custom(&m).len(), 1);
    let mut loaded = PluginManager::new();
    assert!(loaded.load_dir(&install).is_empty());
    assert!(custom(&loaded).is_empty());
    assert!(!loaded.set_enabled("toolbar-test", true));
    assert!(!loaded.approve_existing("toolbar-test", "incorrect"));
    assert!(loaded.approve_existing("toolbar-test", &fingerprint));
    assert!(custom(&loaded).is_empty());
    assert!(loaded.set_enabled("toolbar-test", true));
    assert_eq!(custom(&loaded).len(), 1);
    let installed = install.join("plugin-toolbar-test.json");
    let mut edited: Value = serde_json::from_slice(&fs::read(&installed).unwrap()).unwrap();
    edited["commands"][0]["toolbar"]["light"] = json!(rows("4000"));
    fs::write(&installed, serde_json::to_vec(&edited).unwrap()).unwrap();
    let mut again = PluginManager::new();
    assert!(again.load_dir(&install).is_empty());
    assert!(custom(&again).is_empty());
    assert!(!again.approve_existing("toolbar-test", &fingerprint));
}
#[test]
fn genuine_candidates_are_registered_as_real_tools() {
    let t = tempfile::tempdir().unwrap();
    let mut m = PluginManager::new();
    let ids: Vec<_> = m
        .toolbar_buttons()
        .iter()
        .map(|b| b.command_id.clone())
        .collect();
    assert_eq!(
        ids,
        [
            "cpnotepad-converter.panel",
            "cpnotepad-export-tools.save-html",
            "cpnotepad-mime-tools.base64-encode"
        ]
    );
    for b in m.toolbar_buttons() {
        assert!(b.light.iter().any(|&x| x != 0));
        assert!(m.commands().any(|c| c.id == b.command_id));
    }
    assert!(m.set_enabled("cpnotepad-converter", false));
    assert_eq!(m.toolbar_buttons().len(), 2);
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../official-plugins/packages/cpnotepad-json-tools.json");
    let p = m.prepare_install(&path).unwrap();
    assert!(p.info().reviewed_first_party);
    assert!(!p.info().builtin);
    m.install_prepared(p, t.path()).unwrap();
    for id in ["cpnotepad-json-tools.format", "cpnotepad-json-tools.tree"] {
        assert!(m.toolbar_buttons().iter().any(|b| b.command_id == id));
    }
    assert!(m.set_enabled("cpnotepad-json-tools", false));
    assert_eq!(m.toolbar_buttons().len(), 2);
    assert!(m.set_enabled("cpnotepad-json-tools", true));
    assert_eq!(m.toolbar_buttons().len(), 4);
    m.uninstall("cpnotepad-json-tools").unwrap();
    assert_eq!(m.toolbar_buttons().len(), 2);
}
