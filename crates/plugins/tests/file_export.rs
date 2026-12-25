// SPDX-License-Identifier: MIT
use notepadcp_plugins::{CommandInput, CommandOutput, PluginManager, MAX_COMMAND_INPUT};
use serde_json::{json, Value};
use std::fs;

fn manifest() -> Value {
    json!({
        "format":"notepadcp-plugin","id":"file-demo","name":"File demo","version":"1",
        "permissions":["commands","file_export"],
        "commands":[{"id":"file-demo.save","name":"Save selected result",
            "output":"save_text_file","action":{"op":"uppercase"}}]
    })
}

#[test]
fn file_export_requires_exact_review_even_without_wasm_and_does_not_grant_events() {
    let temp = tempfile::tempdir().unwrap();
    let source = temp.path().join("manifest.json");
    let installed = temp.path().join("installed");
    let mut package = manifest();
    package["permissions"] = json!(["commands", "file_export", "events"]);
    package["events"] = json!(["document_changed"]);
    package["commands"].as_array_mut().unwrap().push(json!({"id":"file-demo.report","name":"Report","output":"new_document","action":{"op":"report_event_summary"}}));
    fs::write(&source, serde_json::to_vec(&package).unwrap()).unwrap();
    let mut mgr = PluginManager::new();
    let review = mgr.prepare_install(&source).unwrap();
    assert!(review.info().requires_approval() && review.info().needs_approval);
    assert!(!review.info().executes_wasm);
    assert!(!mgr.commands().any(|c| c.id == "file-demo.save"));
    let fingerprint = review.info().fingerprint.clone();
    mgr.install_prepared(review, &installed).unwrap();
    let cmd = mgr.commands().find(|c| c.id == "file-demo.save").unwrap();
    assert_eq!(cmd.output, CommandOutput::SaveTextFile);
    assert_eq!(cmd.input, CommandInput::Selection);
    assert_eq!(mgr.run_command(cmd.id, "中文 ab").unwrap(), "中文 AB");
    assert!(
        mgr.run_command("file-demo.report", "").is_err(),
        "file review is not an event grant"
    );

    let mut restarted = PluginManager::new();
    assert!(restarted.load_dir(&installed).is_empty());
    let info = restarted.plugins().find(|p| p.id == "file-demo").unwrap();
    assert!(info.needs_approval && !info.enabled);
    assert!(!restarted.set_enabled("file-demo", true));
    assert!(!restarted.approve_existing("file-demo", "incorrect"));
    assert!(restarted.approve_existing("file-demo", &fingerprint));
    assert!(restarted.set_enabled("file-demo", true));
    assert_eq!(
        restarted.run_command("file-demo.save", "test").unwrap(),
        "TEST"
    );
    assert!(!restarted.events_granted("file-demo"));
    assert!(restarted.run_command("file-demo.report", "").is_err());

    // A byte change invalidates approval even if the command is identical.
    let path = installed.join("plugin-file-demo.json");
    fs::write(
        &path,
        format!("{}\n", serde_json::to_string(&package).unwrap()),
    )
    .unwrap();
    let mut changed = PluginManager::new();
    assert!(changed.load_dir(&installed).is_empty());
    assert!(!changed.approve_existing("file-demo", &fingerprint));
    assert!(!changed.commands().any(|c| c.id == "file-demo.save"));
}

#[test]
fn file_export_permissions_and_input_scope_are_strict() {
    let temp = tempfile::tempdir().unwrap();
    let source = temp.path().join("manifest.json");
    let mgr = PluginManager::new();
    let reject = |v: Value| {
        fs::write(&source, serde_json::to_vec(&v).unwrap()).unwrap();
        assert!(mgr.prepare_install(&source).is_err(), "{v}");
    };
    let mut m = manifest();
    m["permissions"] = json!(["commands"]);
    reject(m);
    let mut m = manifest();
    m["commands"][0]["output"] = json!("status");
    reject(m);
    let mut m = manifest();
    m["permissions"] = json!(["commands", "file_export", "document_context"]);
    m["commands"][0]["input"] = json!("current_line");
    reject(m);
    let mut m = manifest();
    m["permissions"] = json!(["commands", "file_export", "document_context"]);
    m["commands"].as_array_mut().unwrap().push(json!({"id":"file-demo.context","name":"Context","input":"document_metadata","output":"status","action":{"op":"uppercase"}}));
    reject(m);
    let mut m = manifest();
    m["commands"][0]["action"] = json!({"op":"host_tool"});
    reject(m);
    let mut m = manifest();
    m["commands"][0]["action"] = json!({"op":"report_event_summary"});
    reject(m);
}

#[test]
fn file_export_pure_command_limits_are_the_existing_limits() {
    let root = tempfile::tempdir().unwrap();
    let source = root.path().join("manifest.json");
    let mut m = manifest();
    m["commands"][0]["action"] = json!({"op":"json_pretty"});
    fs::write(&source, serde_json::to_vec(&m).unwrap()).unwrap();
    let mut mgr = PluginManager::new();
    mgr.install(&source, &root.path().join("installed"))
        .unwrap();
    assert!(mgr
        .run_command("file-demo.save", &" ".repeat(MAX_COMMAND_INPUT + 1))
        .is_err());
    let inner = format!("{}1{}", "[".repeat(100), "]".repeat(100));
    let nested = format!("[{}]", vec![inner; 100].join(","));
    assert!(nested.len() < MAX_COMMAND_INPUT);
    assert!(mgr.run_command("file-demo.save", &nested).is_err());
    assert!(mgr
        .run_context_command("file-demo.save", CommandInput::CurrentLine, "123")
        .is_err());
}
