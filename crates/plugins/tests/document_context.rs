// SPDX-License-Identifier: MIT
use notepadcp_plugins::{CommandInput, PluginManager, MAX_COMMAND_INPUT};
fn package(permission: &str, input: &str, output: &str) -> String {
    format!(
        r#"{{"format":"notepadcp-plugin","id":"context-demo","name":"Context demo","version":"1","permissions":["commands"{permission}],"commands":[{{"id":"context-demo.report","name":"Report","input":"{input}","output":"{output}","action":{{"op":"wrap","before":"","after":""}}}}]}}"#
    )
}
#[test]
fn context_requires_exact_permission_approval_and_input_kind() {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("context.json");
    std::fs::write(
        &path,
        package(",\"document_context\"", "current_line", "status"),
    )
    .unwrap();
    let mut manager = PluginManager::new();
    assert!(manager.load_dir(temp.path()).is_empty());
    assert!(!manager.set_enabled("context-demo", true));
    assert!(manager
        .run_context_command("context-demo.report", CommandInput::CurrentLine, "private")
        .is_err());
    let info = manager.plugins().find(|p| p.id == "context-demo").unwrap();
    assert!(info.needs_approval && info.requires_approval());
    assert!(!manager.approve_existing(&info.id, "wrong"));
    assert!(manager.approve_existing(&info.id, &info.fingerprint));
    assert!(manager.set_enabled(&info.id, true));
    assert!(manager
        .run_command("context-demo.report", "private")
        .is_err());
    assert!(manager
        .run_context_command("context-demo.report", CommandInput::DocumentMetadata, "{}")
        .is_err());
    assert_eq!(
        manager
            .run_context_command("context-demo.report", CommandInput::CurrentLine, "中文😀")
            .unwrap(),
        "中文😀"
    );
    assert!(manager
        .run_context_command(
            "context-demo.report",
            CommandInput::CurrentLine,
            &"x".repeat(MAX_COMMAND_INPUT + 1)
        )
        .is_err());
    manager.set_enabled(&info.id, false);
    assert!(manager
        .run_context_command("context-demo.report", CommandInput::CurrentLine, "private")
        .is_err());
}
#[test]
fn undeclared_scope_and_source_replacement_are_rejected() {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("context.json");
    let manager = PluginManager::new();
    for manifest in [
        package("", "current_line", "status"),
        package(",\"document_context\"", "selection", "status"),
        package(
            ",\"document_context\"",
            "document_metadata",
            "replace_selection",
        ),
        package(
            ",\"document_context\"",
            "selection_or_document",
            "replace_selection",
        ),
    ] {
        std::fs::write(&path, manifest).unwrap();
        assert!(manager.prepare_install(&path).is_err());
    }
}

#[test]
fn import_free_wasm_context_receives_only_explicit_bounded_input() {
    let temp = tempfile::tempdir().unwrap();
    let source = temp.path().join("wasm-context.json");
    let code = wat::parse_str(
        r#"(module
      (memory (export "memory") 1)
      (func (export "ncp_buffer") (result i32) i32.const 8)
      (func (export "ncp_capacity") (result i32) i32.const 1024)
      (func (export "inspect") (param $len i32) (result i32) local.get $len))"#,
    )
    .unwrap();
    let hex = code.iter().map(|b| format!("{b:02x}")).collect::<String>();
    std::fs::write(&source, serde_json::json!({
        "format":"notepadcp-plugin","id":"wasm-context","name":"Wasm context","version":"1",
        "permissions":["commands","document_context"],"wasm_hex":hex,"commands":[{
            "id":"wasm-context.inspect","name":"Inspect","input":"document_metadata","output":"new_document",
            "action":{"op":"wasm","export":"inspect"}
        }]
    }).to_string()).unwrap();
    let mut mgr = PluginManager::new();
    mgr.install(&source, &temp.path().join("installed"))
        .unwrap();
    let metadata = r#"{"line_count":2,"utf8_bytes":4}"#;
    assert_eq!(
        mgr.run_context_command(
            "wasm-context.inspect",
            CommandInput::DocumentMetadata,
            metadata
        )
        .unwrap(),
        metadata
    );
    assert!(mgr
        .run_command("wasm-context.inspect", "not approved source scope")
        .is_err());
}
