// SPDX-License-Identifier: MIT
use notepadcp_plugins::{PluginManager, SearchScope, MAX_COMMAND_INPUT};
const DEMO: &str = include_str!("../../plugin-sdk/examples/sample-document-replace.json");
#[test]
fn exact_approval_scope_literal_replacement_and_revocation_generation() {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("replace.json");
    std::fs::write(&path, DEMO).unwrap();
    let mut mgr = PluginManager::new();
    assert!(mgr.load_dir(temp.path()).is_empty());
    let info = mgr
        .plugins()
        .find(|p| p.id == "document-replace-demo")
        .unwrap();
    let id = "document-replace-demo.numbers";
    assert!(info.needs_approval && !mgr.set_enabled(&info.id, true));
    assert!(mgr
        .plan_document_replace(id, SearchScope::Selection, "中文42")
        .is_err());
    assert!(!mgr.approve_existing(&info.id, "wrong"));
    assert!(mgr.approve_existing(&info.id, &info.fingerprint) && mgr.set_enabled(&info.id, true));
    assert!(mgr
        .plan_document_replace(id, SearchScope::Document, "42")
        .is_err());
    assert!(mgr.run_command(id, "42").is_err());
    let plan = mgr
        .plan_document_replace(id, SearchScope::Selection, "中文42\r\n123")
        .unwrap();
    assert_eq!(plan.matches, 2);
    assert_eq!(plan.ranges, vec![6..8, 10..13]);
    assert_eq!(plan.replacement, "$1");
    assert!(!mgr.revoke_approval(&info.id, "wrong"));
    assert!(mgr.revoke_approval(&info.id, &info.fingerprint));
    assert!(mgr.replacement_authorization(id).is_none());
    assert!(mgr
        .plan_document_replace(id, SearchScope::Selection, "42")
        .is_err());
    assert!(mgr.approve_existing(&info.id, &info.fingerprint) && mgr.set_enabled(&info.id, true));
    assert_ne!(
        mgr.replacement_authorization(id).unwrap(),
        plan.authorization
    );
}
#[test]
fn strict_output_and_bounded_growth() {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("demo.json");
    for bad in [
        DEMO.replace(",\"document_replace\"", ""),
        DEMO.replace("preview_replace", "replace_selection"),
        DEMO.replace("preview_replace", "save_text_file").replace(
            "\"commands\",\"document_replace\"",
            "\"commands\",\"document_replace\",\"file_export\"",
        ),
        DEMO.replace(
            "\"output\":\"preview_replace\"",
            "\"input\":\"document_metadata\",\"output\":\"preview_replace\"",
        )
        .replace(
            "\"commands\",\"document_replace\"",
            "\"commands\",\"document_replace\",\"document_context\"",
        ),
        DEMO.replace("\"pattern\":\"[0-9]+\"", "\"pattern\":\"a*\""),
        DEMO.replace("\"replacement\":\"DONE\"", "\"replacement\":\"\\u0000\""),
    ] {
        std::fs::write(&path, bad).unwrap();
        assert!(PluginManager::new().prepare_install(&path).is_err());
    }
    let growth = DEMO.replace(
        "\"replacement\":\"DONE\"",
        &format!("\"replacement\":\"{}\"", "x".repeat(1024)),
    );
    std::fs::write(&path, growth).unwrap();
    let mut mgr = PluginManager::new();
    mgr.install(&path, &temp.path().join("installed")).unwrap();
    let id = "document-replace-demo.todo";
    assert!(mgr
        .plan_document_replace(id, SearchScope::Document, &"TODO".repeat(1200))
        .is_err());
    assert!(mgr
        .plan_document_replace(id, SearchScope::Document, &"TODO".repeat(2049))
        .is_err());
    assert!(mgr
        .plan_document_replace(
            id,
            SearchScope::Document,
            &"x".repeat(MAX_COMMAND_INPUT + 1)
        )
        .is_err());
    assert!(mgr
        .plan_document_replace(id, SearchScope::Document, "")
        .is_err());
}
