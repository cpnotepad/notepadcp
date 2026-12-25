// SPDX-License-Identifier: MIT
use notepadcp_plugins::{
    CommandOutput, PluginManager, SearchScope, MAX_COMMAND_INPUT, MAX_DOCUMENT_EDITS,
};
use serde_json::{json, Value};

fn fixture(edits: Value) -> Value {
    json!({"format":"notepadcp-plugin","id":"edit-demo","name":"Edit demo","version":"1.0.0",
        "permissions":["commands","document_edit"],"commands":[{"id":"edit-demo.plan","name":"Preview range edits",
            "output":"preview_edit","action":{"op":"edit_ranges","scope":"selection","edits":edits}}]})
}
fn one(start: usize, end: usize, replacement: &str) -> Value {
    json!({"start":start,"end":end,"replacement":replacement})
}
fn install(m: Value) -> (tempfile::TempDir, PluginManager) {
    let t = tempfile::tempdir().unwrap();
    let p = t.path().join("demo.json");
    std::fs::write(&p, m.to_string()).unwrap();
    let mut manager = PluginManager::new();
    let approved = manager.prepare_install(&p).unwrap();
    assert!(approved.info().requires_approval() && approved.info().needs_approval);
    manager
        .install_prepared(approved, &t.path().join("plugins"))
        .unwrap();
    (t, manager)
}
#[test]
fn reviewed_utf8_edits_are_relative_and_frozen() {
    let (t, mut m) = install(fixture(json!([one(0, 3, "好"), one(6, 6, "!")])));
    let id = "edit-demo.plan";
    let cmd = m.commands().find(|c| c.id == id).unwrap();
    assert_eq!(cmd.output, CommandOutput::PreviewEdit);
    assert!(!cmd.output.nonmutating());
    let p = m
        .plan_document_edit(id, SearchScope::Selection, "中文")
        .unwrap();
    assert_eq!(p.edits, vec![(0..3, "好".into()), (6..6, "!".into())]);
    assert!(m.run_command(id, "中文").is_err());
    assert!(m
        .plan_document_edit(id, SearchScope::Document, "中文")
        .is_err());
    assert!(m
        .plan_document_edit(id, SearchScope::Selection, "x中中")
        .is_err());
    assert!(m
        .plan_document_edit(id, SearchScope::Selection, "")
        .is_err());
    assert!(m
        .plan_document_edit(
            id,
            SearchScope::Selection,
            &"x".repeat(MAX_COMMAND_INPUT + 1)
        )
        .is_err());
    let fp = m
        .plugins()
        .find(|p| p.id == "edit-demo")
        .unwrap()
        .fingerprint;
    assert!(m.revoke_approval("edit-demo", &fp));
    assert!(m.edit_authorization(id).is_none());
    assert!(m.approve_existing("edit-demo", &fp));
    assert!(m.set_enabled("edit-demo", true));
    assert_ne!(m.edit_authorization(id).unwrap(), p.authorization);
    let mut fresh = PluginManager::new();
    assert!(fresh.load_dir(&t.path().join("plugins")).is_empty());
    assert!(fresh.edit_authorization(id).is_none());
}
#[test]
fn invalid_manifest_ranges_or_combined_capabilities_refused() {
    let t = tempfile::tempdir().unwrap();
    let p = t.path().join("bad.json");
    let m = PluginManager::new();
    let mut invalids = vec![
        fixture(json!([])),
        fixture(json!([one(4, 2, "x")])),
        fixture(json!([one(0, 2, "x"), one(1, 3, "y")])),
        fixture(json!([one(2, 2, "x"), one(2, 2, "y")])),
        fixture(json!([one(0, 2, "x"), one(2, 2, "y")])),
        fixture(json!([one(3, 4, "x"), one(0, 1, "y")])),
        fixture(json!([one(0, MAX_COMMAND_INPUT + 1, "x")])),
        fixture(json!([one(0, 1, "\0")])),
        fixture(Value::Array(
            (0..=MAX_DOCUMENT_EDITS)
                .map(|i| one(i * 2, i * 2, "x"))
                .collect(),
        )),
    ];
    let mut bad = fixture(json!([one(0, 1, "x")]));
    bad["commands"][0]["output"] = json!("replace_selection");
    invalids.push(bad);
    let mut bad = fixture(json!([one(0, 1, "x")]));
    bad["permissions"] = json!(["commands"]);
    invalids.push(bad);
    let mut bad = fixture(json!([one(0, 1, "x")]));
    bad["commands"]
        .as_array_mut()
        .unwrap()
        .push(json!({"id":"edit-demo.other","name":"Other","action":{"op":"uppercase"}}));
    invalids.push(bad);
    let mut bad = fixture(json!([one(0, 1, "x")]));
    bad["commands"][0]["action"]["edits"][0]["unknown"] = json!(true);
    invalids.push(bad);
    for bad in invalids {
        std::fs::write(&p, bad.to_string()).unwrap();
        assert!(m.prepare_install(&p).is_err(), "{bad}");
    }
}
#[test]
fn no_effective_change_or_split_scalar_never_returns_plan() {
    let (_t, m) = install(fixture(json!([one(0, 1, "ab"), one(1, 2, "")])));
    assert!(m
        .plan_document_edit("edit-demo.plan", SearchScope::Selection, "ab")
        .is_err());
    let (_t, m) = install(fixture(json!([one(1, 1, "x")])));
    assert!(m
        .plan_document_edit("edit-demo.plan", SearchScope::Selection, "中")
        .is_err());
}

#[test]
fn import_free_wasm_plans_use_same_strict_contract() {
    use std::fmt::Write;
    // A synthetic guest emits the supplied JSON at the existing ABI buffer,
    // never calls any host import. Output is not interpreted as replacement text.
    fn wasm_manifest(output: &str) -> Value {
        let mut bytes = String::new();
        for b in output.bytes() {
            write!(&mut bytes, "\\{b:02x}").unwrap();
        }
        let source = format!(
            r#"(module
            (memory (export "memory") 2)
            (data (i32.const 65536) "{bytes}")
            (func (export "ncp_buffer") (result i32) i32.const 0)
            (func (export "ncp_capacity") (result i32) i32.const 65536)
            (func (export "plan") (param i32) (result i32)
                i32.const 0 i32.const 65536 i32.const {n} memory.copy
                i32.const {n}))"#,
            n = output.len()
        );
        let wasm = wat::parse_str(source).unwrap();
        let hex = wasm.iter().fold(String::new(), |mut s, b| {
            write!(&mut s, "{b:02x}").unwrap();
            s
        });
        let mut m = fixture(json!([one(0, 1, "x")]));
        m["wasm_hex"] = json!(hex);
        m["commands"][0]["action"] =
            json!({"op":"wasm_edit_ranges","scope":"selection","export":"plan"});
        m
    }
    let (_t, m) = install(wasm_manifest(
        r#"[{"start":0,"end":3,"replacement":"好"},{"start":6,"end":6,"replacement":"!"}]"#,
    ));
    let p = m
        .plan_document_edit("edit-demo.plan", SearchScope::Selection, "中文")
        .unwrap();
    assert_eq!(p.edits, vec![(0..3, "好".into()), (6..6, "!".into())]);
    assert!(m.run_command("edit-demo.plan", "中文").is_err());
    for invalid in [
        r#"{"edits":[]}"#,
        r#"[]"#,
        r#"[{"start":0,"start":1,"end":3,"replacement":"x"}]"#,
        r#"[{"start":-1,"end":3,"replacement":"x"}]"#,
        r#"[{"start":0,"end":3,"replacement":"x","extra":true}]"#,
        r#"[{"start":0,"end":1,"replacement":"x"}]"#,
        r#"[{"start":0,"end":3,"replacement":"\u0000"}]"#,
        r#"[{"start":0,"end":3,"replacement":"x"}] trailing"#,
    ] {
        let (_t, m) = install(wasm_manifest(invalid));
        assert!(
            m.plan_document_edit("edit-demo.plan", SearchScope::Selection, "中文")
                .is_err(),
            "{invalid}"
        );
    }
}
