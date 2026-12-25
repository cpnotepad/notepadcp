// SPDX-License-Identifier: MIT
use notepadcp_plugins::{PluginManager, SearchScope};
#[test]
fn real_sdk_example_requires_review_and_cannot_run_as_text_command() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("counter.json");
    std::fs::write(
        &path,
        include_str!("../../plugin-sdk/examples/sample-document-search.json"),
    )
    .unwrap();
    let mut mgr = PluginManager::new();
    assert!(mgr.load_dir(dir.path()).is_empty());
    let info = mgr
        .plugins()
        .find(|p| p.id == "document-search-demo")
        .unwrap();
    assert!(info.needs_approval && info.requires_approval());
    assert!(mgr
        .document_search_scope("document-search-demo.all-todo")
        .is_none());
    assert!(!mgr.approve_existing(&info.id, "wrong"));
    assert!(!mgr.set_enabled(&info.id, true));
    assert!(mgr.approve_existing(&info.id, &info.fingerprint));
    assert!(mgr.set_enabled(&info.id, true));
    assert_eq!(
        mgr.document_search_scope("document-search-demo.all-todo"),
        Some(SearchScope::Document)
    );
    assert_eq!(
        mgr.run_document_search(
            "document-search-demo.all-todo",
            SearchScope::Document,
            "中文 TODO\r\nTODO",
            0
        )
        .unwrap(),
        vec![7..11, 13..17]
    );
    assert!(mgr
        .run_document_search(
            "document-search-demo.all-todo",
            SearchScope::Selection,
            "TODO",
            0
        )
        .is_err());
    assert!(mgr
        .run_command("document-search-demo.all-todo", "TODO")
        .is_err());
    assert!(!mgr.revoke_approval(&info.id, "stale"));
    assert!(mgr.set_enabled(&info.id, false));
    assert!(mgr.set_enabled(&info.id, true));
    assert!(mgr.revoke_approval(&info.id, &info.fingerprint));
    assert!(!mgr.set_enabled(&info.id, true));
    assert!(
        mgr.plugins()
            .find(|p| p.id == info.id)
            .unwrap()
            .needs_approval
    );
    assert!(mgr
        .run_document_search(
            "document-search-demo.all-todo",
            SearchScope::Document,
            "TODO",
            0
        )
        .is_err());
}
#[test]
fn manifest_rejects_undeclared_privilege_or_wrong_output() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("bad.json");
    let good = include_str!("../../plugin-sdk/examples/sample-document-search.json");
    for bad in [
        good.replace(", \"document_search\"", ""),
        good.replace("select_matches", "replace_selection"),
        good.replace("select_matches", "save_text_file").replace("document_search","file_export"),
        good.replace("select_matches", "save_text_file").replace("\"commands\", \"document_search\"", "\"commands\", \"document_search\", \"file_export\""),
        good.replace("\"output\": \"select_matches\"", "\"input\": \"document_metadata\", \"output\": \"select_matches\"").replace("\"commands\", \"document_search\"", "\"commands\", \"document_search\", \"document_context\""),
        r#"{"format":"notepadcp-plugin","id":"wrong-action","name":"Wrong action","version":"1","permissions":["commands"],"commands":[{"id":"wrong-action.test","name":"Wrong action","output":"select_matches","action":{"op":"uppercase"}}]}"#.to_owned(),
        good.replace("\"pattern\":\"TODO\"", "\"pattern\":\"\""),
    ] {
        std::fs::write(&path, bad).unwrap();
        assert!(PluginManager::new().prepare_install(&path).is_err());
    }
}
