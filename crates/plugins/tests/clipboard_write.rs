// SPDX-License-Identifier: MIT
use notepadcp_plugins::{CommandInput, CommandOutput, PluginManager, MAX_COMMAND_INPUT};
use serde_json::{json, Value};
use std::{fmt::Write, fs};
const ID: &str = "clipboard-demo.copy";
fn manifest() -> Value {
    json!({"format":"notepadcp-plugin","id":"clipboard-demo","name":"Clipboard demo","version":"1",
        "permissions":["commands","clipboard_write"],"commands":[{"id":ID,"name":"Copy transformed selection","output":"copy_text","action":{"op":"uppercase"}}]})
}
fn add(m: &mut Value, permission: &str, command: Value) {
    m["permissions"]
        .as_array_mut()
        .unwrap()
        .push(json!(permission));
    m["commands"].as_array_mut().unwrap().push(command);
}
#[test]
fn exact_permission_review_and_authority_epoch() {
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("manifest.json");
    let installed = root.path().join("installed");
    fs::write(&path, manifest().to_string()).unwrap();
    let mut mgr = PluginManager::new();
    let review = mgr.prepare_install(&path).unwrap();
    assert!(
        review.info().requires_approval()
            && review.info().needs_approval
            && !review.info().executes_wasm
    );
    assert!(mgr.clipboard_authorization(ID).is_none());
    let fp = review.info().fingerprint.clone();
    mgr.install_prepared(review, &installed).unwrap();
    let cmd = mgr.commands().find(|c| c.id == ID).unwrap();
    assert_eq!(cmd.output, CommandOutput::CopyText);
    assert_eq!(cmd.input, CommandInput::Selection);
    assert!(cmd.output.nonmutating());
    assert!(mgr.run_command(ID, "abcd").is_err());
    let (old, out) = mgr.prepare_clipboard_text(ID, "中文 ab😀").unwrap();
    assert_eq!(out, "中文 AB😀");
    assert_eq!(mgr.clipboard_authorization(ID), Some(old.clone()));
    mgr.set_enabled("clipboard-demo", false);
    assert!(mgr.prepare_clipboard_text(ID, "a").is_err());
    mgr.set_enabled("clipboard-demo", true);
    assert_ne!(mgr.clipboard_authorization(ID), Some(old));
    let auth = mgr.clipboard_authorization(ID).unwrap();
    assert!(mgr.revoke_approval("clipboard-demo", &fp));
    assert!(mgr.clipboard_authorization(ID).is_none());
    assert!(mgr.approve_existing("clipboard-demo", &fp));
    assert!(mgr.set_enabled("clipboard-demo", true));
    assert_ne!(mgr.clipboard_authorization(ID), Some(auth));
    let mut restarted = PluginManager::new();
    assert!(restarted.load_dir(&installed).is_empty());
    assert!(restarted.clipboard_authorization(ID).is_none());
    assert!(!restarted.set_enabled("clipboard-demo", true));
    assert!(restarted.approve_existing("clipboard-demo", &fp));
    assert!(restarted.set_enabled("clipboard-demo", true));
    assert_eq!(
        restarted.prepare_clipboard_text(ID, "abc").unwrap().1,
        "ABC"
    );
    restarted.uninstall("clipboard-demo").unwrap();
    assert!(restarted.clipboard_authorization(ID).is_none());
}
#[test]
fn clipboard_capability_declares_no_private_data_sources_or_read_api() {
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("manifest.json");
    let mgr = PluginManager::new();
    let reject = |m: Value| {
        fs::write(&path, m.to_string()).unwrap();
        assert!(mgr.prepare_install(&path).is_err(), "{m}");
    };
    let mut m = manifest();
    m["permissions"] = json!(["commands"]);
    reject(m);
    let mut m = manifest();
    m["commands"][0]["output"] = json!("status");
    reject(m);
    let mut m = manifest();
    m["commands"].as_array_mut().unwrap().push(json!({"id":"clipboard-demo.whole","name":"Whole JSON","output":"new_document","action":{"op":"json_pretty"}}));
    reject(m);
    for input in [
        "current_line",
        "selection_or_document",
        "document_metadata",
        "plugin_settings",
        "picked_text",
    ] {
        let mut m = manifest();
        m["commands"][0]["input"] = json!(input);
        reject(m);
    }
    let mut m = manifest();
    add(
        &mut m,
        "document_context",
        json!({"id":"clipboard-demo.ctx","name":"Context","input":"current_line","output":"status","action":{"op":"uppercase"}}),
    );
    reject(m);
    let mut m = manifest();
    add(
        &mut m,
        "file_export",
        json!({"id":"clipboard-demo.file","name":"File","output":"save_text_file","action":{"op":"uppercase"}}),
    );
    reject(m);
    let mut m = manifest();
    add(
        &mut m,
        "file_import",
        json!({"id":"clipboard-demo.import","name":"Import","input":"picked_text","output":"new_document","action":{"op":"uppercase"}}),
    );
    reject(m);
    let mut m = manifest();
    m["permissions"] = json!(["commands", "clipboard_write", "events"]);
    m["events"] = json!(["document_changed"]);
    reject(m);
    for capability in [
        "clipboard_read",
        "clipboard_watch",
        "clipboard_listen",
        "clipboard_monitor",
        "network",
    ] {
        let mut m = manifest();
        m["permissions"]
            .as_array_mut()
            .unwrap()
            .push(json!(capability));
        reject(m);
    }
    for op in ["host_tool", "report_event_summary"] {
        let mut m = manifest();
        m["commands"][0]["action"] = json!({"op":op});
        reject(m);
    }
}
#[test]
fn input_and_result_limits_and_isolated_wasm() {
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("manifest.json");
    let mut m = manifest();
    m["commands"].as_array_mut().unwrap().extend([
        json!({"id":"clipboard-demo.nul","name":"NUL","output":"copy_text","action":{"op":"insert_snippet","text":"x\u{0}"}}),
        json!({"id":"clipboard-demo.empty","name":"Empty","output":"copy_text","action":{"op":"insert_snippet","text":""}}),
        json!({"id":"clipboard-demo.big","name":"Big","output":"copy_text","action":{"op":"json_pretty"}}),
    ]);
    fs::write(&path, m.to_string()).unwrap();
    let mut mgr = PluginManager::new();
    mgr.install(&path, &root.path().join("installed")).unwrap();
    assert!(mgr.prepare_clipboard_text(ID, "").is_err());
    assert!(mgr.prepare_clipboard_text(ID, "a\0b").is_err());
    assert!(mgr
        .prepare_clipboard_text(ID, &"a".repeat(MAX_COMMAND_INPUT + 1))
        .is_err());
    assert!(mgr
        .prepare_clipboard_text("clipboard-demo.nul", "x")
        .is_err());
    assert!(mgr
        .prepare_clipboard_text("clipboard-demo.empty", "x")
        .is_err());
    let inner = format!("{}1{}", "[".repeat(100), "]".repeat(100));
    let nested = format!("[{}]", vec![inner; 100].join(","));
    assert!(mgr
        .prepare_clipboard_text("clipboard-demo.big", &nested)
        .is_err());

    let wasm = wat::parse_str(
        r#"(module
      (memory (export "memory") 1)
      (func (export "ncp_buffer") (result i32) i32.const 8)
      (func (export "ncp_capacity") (result i32) i32.const 1024)
      (func (export "copy") (param $len i32) (result i32)
        i32.const 8 local.get $len i32.add i32.const 33 i32.store8
        local.get $len i32.const 1 i32.add))"#,
    )
    .unwrap();
    let mut hex = String::new();
    for byte in wasm {
        write!(&mut hex, "{byte:02x}").unwrap();
    }
    let m = json!({"format":"notepadcp-plugin","id":"wasm-clipboard","name":"Wasm Clipboard","version":"1",
        "permissions":["commands","clipboard_write"],"wasm_hex":hex,"commands":[{"id":"wasm-clipboard.copy","name":"Copy","output":"copy_text","action":{"op":"wasm","export":"copy"}}]});
    fs::write(&path, m.to_string()).unwrap();
    mgr.install(&path, &root.path().join("installed")).unwrap();
    assert_eq!(
        mgr.prepare_clipboard_text("wasm-clipboard.copy", "中文😀")
            .unwrap()
            .1,
        "中文😀!"
    );
}
