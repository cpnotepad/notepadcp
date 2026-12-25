// SPDX-License-Identifier: MIT
use notepadcp_plugins::{CommandOutput, PluginManager};
use std::path::Path;
fn manager() -> (PluginManager, tempfile::TempDir) {
    let dir = tempfile::tempdir().unwrap();
    let mut mgr = PluginManager::new();
    let packages = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../official-plugins/packages");
    for id in [
        "cpnotepad-mime-tools",
        "cpnotepad-converter",
        "cpnotepad-export-tools",
    ] {
        assert!(mgr
            .plugins()
            .any(|p| p.id == id && p.builtin && p.enabled && !p.needs_approval));
        assert!(mgr.uninstall(id).is_err());
        assert!(mgr.set_enabled(id, false));
        assert!(!mgr.commands().any(|c| c.plugin_id == id));
        assert!(mgr.set_enabled(id, true));
        let original = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("bundled")
            .join(format!("{id}.json"));
        assert!(mgr.prepare_install(&original).is_err());
    }
    assert!(!mgr.plugins().any(|p| p.id == "cpnotepad-json-tools"));
    let ready = mgr
        .prepare_install(&packages.join("cpnotepad-json-tools.json"))
        .unwrap();
    mgr.install_prepared(ready, dir.path()).unwrap();
    (mgr, dir)
}
#[test]
fn json_preserves_duplicate_keys_and_nested_order() {
    let (m, _) = manager();
    let cmd = "cpnotepad-json-tools";
    let source = r#"{ "z":1e-001,"a":{"b":-0,"a":2},"z":3 }"#;
    let pretty = m.run_command(&format!("{cmd}.format"), source).unwrap();
    assert!(pretty.contains("1e-001") && pretty.contains("-0"));
    let sorted = m.run_command(&format!("{cmd}.sort"), source).unwrap();
    assert_eq!(
        m.run_command(&format!("{cmd}.minify"), &sorted).unwrap(),
        r#"{"a":{"a":2,"b":-0},"z":1e-001,"z":3}"#
    );
    assert!(m.run_command(&format!("{cmd}.sort"), "invalid").is_err());
}
#[test]
fn mime_roundtrip_unicode_padding_and_bad_input() {
    let (m, _) = manager();
    let p = "cpnotepad-mime-tools";
    for fixture in ["", "hello", "Hello 中文🙂\r\n= /+?%"] {
        for (encode, decode) in [
            ("base64-encode", "base64-decode"),
            ("url-encode", "url-decode"),
            ("qp-encode", "qp-decode"),
        ] {
            let encoded = m.run_command(&format!("{p}.{encode}"), fixture).unwrap();
            assert_eq!(
                m.run_command(&format!("{p}.{decode}"), &encoded).unwrap(),
                fixture
            );
        }
    }
    assert_eq!(
        m.run_command(&format!("{p}.base64-encode"), "foobar")
            .unwrap(),
        "Zm9vYmFy"
    );
    assert_eq!(
        m.run_command(&format!("{p}.base64-decode"), "Zg==\r\n")
            .unwrap(),
        "f"
    );
    for input in ["Zg=A", "Zg=", "Zg==AA==", "Zx==", "/w=="] {
        assert!(
            m.run_command(&format!("{p}.base64-decode"), input).is_err(),
            "{input}"
        );
    }
    assert_eq!(
        m.run_command(&format!("{p}.url-encode"), "a b/中").unwrap(),
        "a%20b%2F%E4%B8%AD"
    );
    assert!(m.run_command(&format!("{p}.url-decode"), "%FF").is_err());
    let qp = m
        .run_command(&format!("{p}.qp-encode"), &"a".repeat(100))
        .unwrap();
    assert!(qp.lines().all(|l| l.len() <= 76));
    assert_eq!(
        m.run_command(&format!("{p}.qp-decode"), &qp).unwrap(),
        "a".repeat(100)
    );
}
#[test]
fn converter_operations_and_overflow() {
    let (m, _) = manager();
    let p = "cpnotepad-converter";
    let enc = m
        .run_command(&format!("{p}.hex-encode"), "abc中文")
        .unwrap();
    assert_eq!(enc, "61 62 63 E4 B8 AD E6 96 87");
    assert_eq!(
        m.run_command(&format!("{p}.hex-decode"), &enc).unwrap(),
        "abc中文"
    );
    for (f, input, expected) in [
        ("dec-hex", "255", "FF"),
        ("hex-dec", "0xFF", "255"),
        ("dec-bin", "10", "1010"),
        ("bin-dec", "0b1010", "10"),
        ("dec-oct", "64", "100"),
        ("oct-dec", "0o100", "64"),
    ] {
        assert_eq!(m.run_command(&format!("{p}.{f}"), input).unwrap(), expected);
    }
    for (f, s) in [
        ("hex-decode", "A"),
        ("hex-decode", "FF"),
        ("dec-hex", "18446744073709551616"),
        ("bin-dec", "2"),
    ] {
        assert!(m.run_command(&format!("{p}.{f}"), s).is_err());
    }
}
#[test]
fn export_is_new_document_and_escapes_markup_and_unicode() {
    let (m, _) = manager();
    let p = "cpnotepad-export-tools";
    assert!(m
        .commands()
        .filter(|c| c.plugin_id == p && !c.host_tool)
        .all(|c| c.output == CommandOutput::NewDocument));
    let html = m
        .run_command(&format!("{p}.html"), "<script>& 中文🙂")
        .unwrap();
    assert!(html.contains("&lt;script&gt;&amp; 中文🙂") && !html.contains("<script>"));
    let rtf = m
        .run_command(&format!("{p}.rtf"), "{x}\\\t中文🙂\r\nBye")
        .unwrap();
    assert!(
        rtf.starts_with("{\\rtf1")
            && rtf.contains("\\{x\\}\\\\\\tab ")
            && rtf.contains("\\u20013?")
            && rtf.contains("\\par\nBye")
    );
}

#[test]
fn only_exact_packages_contribute_privileged_native_actions() {
    let (mut mgr, dir) = manager();
    let original = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../official-plugins/packages/cpnotepad-json-tools.json");
    let mut spoof: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&original).unwrap()).unwrap();
    spoof["name"] = serde_json::json!("Unofficial clone");
    let path = dir.path().join("clone.json");
    std::fs::write(&path, serde_json::to_vec(&spoof).unwrap()).unwrap();
    assert!(mgr.prepare_install(&path).is_err());
    assert!(mgr
        .commands()
        .any(|c| c.id == "cpnotepad-json-tools.json-from-url" && c.host_tool));
    assert!(mgr
        .run_command("cpnotepad-json-tools.json-from-url", "https://example.com")
        .is_err());
    mgr.uninstall("cpnotepad-json-tools").unwrap();
    assert!(!mgr
        .commands()
        .any(|c| c.id == "cpnotepad-json-tools.json-from-url"));
    assert!(mgr.set_enabled("cpnotepad-export-tools", false));
    assert!(!mgr
        .commands()
        .any(|c| c.id == "cpnotepad-export-tools.save-html"));
}
