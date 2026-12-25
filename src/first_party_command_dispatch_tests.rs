// SPDX-License-Identifier: MIT
//! Actual first-party command dispatch, synthetic fixtures and offscreen CPUI.
use super::*;
use std::collections::BTreeSet;

fn assert_registered(app: &Editor, seen: &BTreeSet<String>, packages: &[&str]) {
    let declared = app
        .plugins
        .commands()
        .filter(|c| packages.contains(&c.plugin_id))
        .map(|c| c.id.to_owned())
        .collect::<BTreeSet<_>>();
    assert_eq!(
        &declared, seen,
        "declared and exercised first-party IDs differ"
    );
}

#[test]
fn matrix62_all_mime_converter_transforms_real_host() {
    let mut seen = BTreeSet::new();
    let fixtures: &[(&str, &str, &str)] = &[
        ("mime-tools.base64-encode", "猫", "54yr"),
        ("mime-tools.base64-decode", "54yr", "猫"),
        ("mime-tools.base64-encode-padding", "f", "Zg=="),
        ("mime-tools.base64-encode-unix", "f", "Zg=="),
        ("mime-tools.base64-encode-line", "a\nb", "YQ\nYg"),
        ("mime-tools.base64-decode-strict", "Zg==", "f"),
        ("mime-tools.base64-decode-line", "YQ==\nYg==", "a\nb"),
        ("mime-tools.url-encode", "中 +", "%E4%B8%AD%20+"),
        ("mime-tools.url-decode", "%E4%B8%AD%20+", "中 +"),
        ("mime-tools.url-encode-line", "a b\nc", "a%20b\nc"),
        ("mime-tools.url-encode-extended", "+", "%2B"),
        ("mime-tools.url-encode-extended-line", "+\na", "%2B\na"),
        ("mime-tools.url-encode-full", "a", "%61"),
        ("mime-tools.url-encode-full-line", "a\nb", "%61\n%62"),
        ("mime-tools.qp-encode", "a=b", "a=3Db"),
        ("mime-tools.qp-decode", "a=3Db", "a=b"),
        ("mime-tools.saml-decode", "PHIvPg==", "<r/>"),
        ("converter.hex-encode", "abc中文", "616263E4B8ADE69687"),
        ("converter.hex-decode", "616263E4B8ADE69687", "abc中文"),
        ("converter.dec-hex", "255", "FF"),
        ("converter.hex-dec", "FF", "255"),
        ("converter.dec-bin", "10", "1010"),
        ("converter.bin-dec", "1010", "10"),
        ("converter.dec-oct", "64", "100"),
        ("converter.oct-dec", "100", "64"),
    ];
    let mut s = Desktop::new(880., 600.);
    s.app.prefs.english = true;
    for (short, input, expected) in fixtures {
        let id = format!("cpnotepad-{short}");
        assert!(seen.insert(id.clone()), "duplicate {id}");
        s.app.new_tab();
        let source = format!("before|{input}|after");
        s.app.doc_mut().replace_range(0..0, &source).unwrap();
        s.app.doc_mut().set_selection(7, 7 + input.len()).unwrap();
        assert!(s.app.plugins.commands().any(|c| c.id == id), "{id}");
        s.app.plugin_command(&id);
        assert_eq!(
            s.app.doc().text(),
            format!("before|{expected}|after"),
            "{id}"
        );
        assert_eq!(s.app.doc().selected_text(), *expected, "{id}");
        assert!(s.app.doc_mut().undo(), "{id}");
        assert_eq!(s.app.doc().text(), source, "{id}");
        println!("HOST PASS {id} selection + expected output + undo");
    }
    for short in [
        "mime-tools.about",
        "converter.about",
        "converter.edit-config",
        "converter.panel",
    ] {
        s.app.modal = Modal::None;
        let id = format!("cpnotepad-{short}");
        assert!(seen.insert(id.clone()), "duplicate {id}");
        s.app.plugin_command(&id);
        if short.ends_with(".panel") {
            assert_eq!(s.app.side, Side::Converter);
        } else {
            assert_eq!(s.app.modal, Modal::ConverterTools);
        }
        s.settle();
        println!("CPUI PASS {id} native view/modal state and rendered frames");
    }
    assert_registered(
        &s.app,
        &seen,
        &["cpnotepad-mime-tools", "cpnotepad-converter"],
    );
}

#[test]
fn matrix62_json_actual_host_metadata_and_commands() {
    let mut seen = BTreeSet::new();
    let mut s = Desktop::new(900., 680.);
    s.app.prefs.english = true;
    let p = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("official-plugins/packages/cpnotepad-json-tools.json");
    s.app
        .plugins
        .install(&p, &s.app.dir.join("plugins"))
        .unwrap();
    for (mode, input) in [
        ("docs", "not-json"),
        ("about", "not-json"),
        ("settings", "not-json"),
        ("run-tests", "not-json"),
        ("error-history", "not-json"),
        ("schema-associate", "not-json"),
        ("schema-validate", "{}"),
        ("json-from-files", "not-json"),
        ("json-from-url", "not-json"),
        ("regex-results", "abc123"),
        ("sort-arrays", "[2,1]"),
        ("ini-tree", "[x]\na=b"),
        ("path-at-caret", "{\"x\":2}"),
    ] {
        s.app.modal = Modal::None;
        s.app.new_tab();
        s.app.doc_mut().replace_range(0..0, input).unwrap();
        s.app.doc_mut().set_selection(0, 0).unwrap();
        let id = format!("cpnotepad-json-tools.{mode}");
        assert!(seen.insert(id.clone()), "duplicate {id}");
        s.app.plugin_command(&id);
        assert_eq!(s.app.modal, Modal::JsonTools, "{id}: {}", s.app.message);
        assert_eq!(s.app.doc().text(), input, "{id}");
        if mode == "run-tests" {
            assert!(!s.app.json_tools.status.is_empty());
        }
        s.settle();
        println!("CPUI PASS {id} modal + source unchanged + frames");
        s.app.cancel_json_tools_dialog();
        s.app.modal = Modal::None;
    }
    for (mode, input, expected) in [
        (
            "format",
            "{\"b\":1,\"a\":2}",
            "{\n  \"b\": 1,\n  \"a\": 2\n}",
        ),
        ("minify", "[ 1, 2 ]", "[1,2]"),
        ("sort", "{\"b\":1,\"a\":2}", "{\n  \"a\": 2,\n  \"b\": 1\n}"),
        ("json-to-jsonl", "[1,2]", "1\n2"),
    ] {
        let id = format!("cpnotepad-json-tools.{mode}");
        assert!(seen.insert(id.clone()), "duplicate {id}");
        // New buffers inherit the host preference (CRLF on Windows, LF on
        // Unix). Exercise native defaults AND all explicit preferences on every
        // platform. Compare exact bytes, not normalized actual output.
        use notepadcp_core::Eol;
        let original_preference = s.app.prefs.new_eol;
        for (preference, expected_eol) in [
            (None, if cfg!(windows) { Eol::CrLf } else { Eol::Lf }),
            (Some(0), Eol::Lf),
            (Some(1), Eol::CrLf),
            (Some(2), Eol::Cr),
        ] {
            s.app.prefs.new_eol = preference;
            let separator = expected_eol.as_str();
            for trailing in [false, true] {
                s.app.new_tab();
                assert_eq!(
                    s.app.doc().eol(),
                    expected_eol,
                    "{id}: new buffer preference"
                );
                let suffix = if trailing { separator } else { "" };
                let source = format!("{input}{suffix}");
                let wanted = format!("{}{suffix}", expected.replace('\n', separator));
                s.app.doc_mut().replace_range(0..0, &source).unwrap();
                s.app.doc_mut().set_selection(0, 0).unwrap();
                s.app.plugin_command(&id);
                assert_eq!(
                    s.app.doc().text().as_bytes(),
                    wanted.as_bytes(),
                    "{id}: {expected_eol:?}, trailing={trailing}: {}",
                    s.app.message
                );
                assert_eq!(
                    s.app.doc().eol(),
                    expected_eol,
                    "{id}: existing EOL unchanged"
                );
                assert!(s.app.doc_mut().undo(), "{id}: one Undo");
                assert_eq!(s.app.doc().text(), source, "{id}: original restored");
                assert_eq!(s.app.doc().eol(), expected_eol, "{id}: Undo preserves EOL");
                assert!(s.app.doc_mut().redo(), "{id}: one Redo");
                assert_eq!(s.app.doc().text(), wanted, "{id}: redo exact output");
            }
        }
        s.app.prefs.new_eol = original_preference;
        println!("HOST PASS {id} expected exact native/LF/CRLF/CR output + one undo/redo");
    }
    for (mode, input, expected) in [("quote", "abc", "\"abc\""), ("unquote", "\"abc\"", "abc")] {
        s.app.new_tab();
        s.app.doc_mut().replace_range(0..0, input).unwrap();
        s.app.doc_mut().set_selection(0, input.len()).unwrap();
        s.app.tab_mut().read_only = true;
        let before = s.app.tabs.len();
        let old = s.app.current;
        let revision = s.app.doc().revision();
        let id = format!("cpnotepad-json-tools.{mode}");
        assert!(seen.insert(id.clone()));
        s.app.plugin_command(&id);
        assert_eq!(s.app.tabs.len(), before + 1, "{id}");
        assert_eq!(s.app.doc().text(), expected, "{id}");
        assert_eq!(s.app.tabs[old].doc.text(), input, "{id}");
        assert_eq!(s.app.tabs[old].doc.revision(), revision);
        assert_eq!(s.app.tabs[old].doc.selection(), 0..input.len());
        println!("HOST PASS {id} new tab + source/selection/revision unchanged");
    }
    for (mode, input) in [
        ("jsonl-to-json", "1\n2"),
        ("schema-infer", "{\"x\":2}"),
        ("schema-sample", "{\"type\":\"string\"}"),
        ("yaml-export", "{\"x\":2}"),
    ] {
        s.app.new_tab();
        s.app.doc_mut().replace_range(0..0, input).unwrap();
        s.app.doc_mut().set_selection(0, 0).unwrap();
        let id = format!("cpnotepad-json-tools.{mode}");
        assert!(seen.insert(id.clone()), "duplicate {id}");
        let before = s.app.tabs.len();
        s.app.plugin_command(&id);
        assert_ne!(s.app.doc().text(), input, "{id}: {}", s.app.message);
        if mode == "jsonl-to-json" {
            assert_eq!(
                serde_json::from_str::<serde_json::Value>(s.app.doc().text()).unwrap(),
                serde_json::json!([1, 2])
            );
        } else {
            assert_eq!(s.app.tabs.len(), before + 1, "{id}");
        }
        println!("HOST PASS {id} output/new-document path");
    }
    for (mode, input) in [
        ("check-syntax", "{}"),
        ("select-fragments", "before [1] after"),
        ("tree", "{\"x\":2}"),
    ] {
        s.app.new_tab();
        s.app.doc_mut().replace_range(0..0, input).unwrap();
        s.app.doc_mut().set_selection(0, 0).unwrap();
        let id = format!("cpnotepad-json-tools.{mode}");
        assert!(seen.insert(id.clone()), "duplicate {id}");
        s.app.plugin_command(&id);
        match mode {
            "tree" => assert_eq!(s.app.side, Side::JsonTree),
            "select-fragments" => assert_eq!(s.app.doc().selected_text(), "[1]"),
            _ => assert!(s.app.json_tools.status.contains("valid")),
        }
        assert_eq!(s.app.doc().text(), input);
        s.settle();
        println!("HOST PASS {id} expected state + source unchanged");
    }
    assert_registered(&s.app, &seen, &["cpnotepad-json-tools"]);
}

/// Scoped per-test final native sink. Other tests retain the real native path.
pub(crate) mod matrix_clipboard {
    use std::{cell::RefCell, marker::PhantomData, rc::Rc};
    type Capture = (String, Option<String>, Option<String>);
    #[derive(Default)]
    struct State {
        active: bool,
        data: Option<Capture>,
    }
    thread_local! { static STATE: RefCell<State> = RefCell::new(State::default()); }

    pub(super) struct Scope {
        _same_thread: PhantomData<Rc<()>>,
    }
    impl Scope {
        pub(super) fn new() -> Self {
            STATE.with(|cell| {
                let mut state = cell.borrow_mut();
                assert!(!state.active, "nested clipboard capture");
                state.active = true;
                state.data = None;
            });
            Self {
                _same_thread: PhantomData,
            }
        }
        pub(super) fn take(&self) -> Option<Capture> {
            STATE.with(|cell| {
                let mut state = cell.borrow_mut();
                assert!(state.active);
                state.data.take()
            })
        }
    }
    impl Drop for Scope {
        fn drop(&mut self) {
            STATE.with(|cell| *cell.borrow_mut() = State::default());
        }
    }

    pub(crate) fn copy(plain: &str, html: Option<&str>, rtf: Option<&str>) -> Result<(), String> {
        let captured = STATE.with(|cell| {
            let mut state = cell.borrow_mut();
            if !state.active {
                return false;
            }
            assert!(
                state.data.is_none(),
                "previous clipboard invocation was not asserted"
            );
            assert!(html.is_some() || rtf.is_some());
            state.data = Some((
                plain.to_owned(),
                html.map(str::to_owned),
                rtf.map(str::to_owned),
            ));
            true
        });
        if captured {
            Ok(())
        } else {
            notepadcp_platform::rich_clipboard::copy(plain, html, rtf)
        }
    }
}

#[test]
fn matrix62_export_all_commands_real_host_capture_only() {
    let mut seen = BTreeSet::new();
    let capture = matrix_clipboard::Scope::new();
    let mut s = Desktop::new(940., 680.);
    s.app.prefs.english = true;
    let source = "let value = \"中文😀<&\";";
    for mode in [
        "html",
        "rtf",
        "save-html",
        "save-rtf",
        "copy-html",
        "copy-rtf",
        "copy-all",
    ] {
        s.open(&format!("{mode}.rs"), source);
        s.app.doc_mut().set_selection(0, source.len()).unwrap();
        s.app.tab_mut().read_only = true;
        let tabs = s.app.tabs.len();
        let old = s.app.current;
        let rev = s.app.doc().revision();
        let id = format!("cpnotepad-export-tools.{mode}");
        assert!(seen.insert(id.clone()), "duplicate {id}");
        s.app.plugin_command(&id);
        if mode.starts_with("copy-") {
            let (plain, h, r) = capture
                .take()
                .expect("real host reached mocked native clipboard");
            assert_eq!(plain, source);
            assert_eq!(h.is_some(), mode != "copy-rtf");
            assert_eq!(r.is_some(), mode != "copy-html");
            if let Some(h) = h {
                assert!(h.contains("中文😀&lt;&amp;") && h.contains("color:#"));
            }
            if let Some(r) = r {
                assert!(r.contains("\\u20013?\\u25991?\\u-10179?\\u-8704?") && r.contains("\\cf"));
            }
            assert_eq!(s.app.tabs.len(), tabs);
            assert_eq!(s.app.doc().text(), source);
            assert_eq!(s.app.doc().revision(), rev);
            println!(
                "HOST PASS {id} correct format subset/bytes + plain fallback + unchanged source (mock native sink)"
            );
        } else if mode.starts_with("save-") {
            assert_eq!(s.app.picker, Some(Picker::Export));
            let (picker, dialog) = s.frame().file_dialog.expect("actual CPUI save picker");
            assert_eq!(dialog.kind, FileDialogKind::SaveFile);
            let ext = mode.strip_prefix("save-").unwrap();
            let path = s.root.path().join(format!("safe.{ext}"));
            s.ctx.input.file_dialog = Some((picker, vec![path.clone()]));
            s.settle();
            let text = fs::read_to_string(path).unwrap();
            if ext == "html" {
                assert!(text.contains("中文😀&lt;&amp;") && text.contains("color:#"));
            } else {
                assert!(
                    text.contains("\\u20013?\\u25991?\\u-10179?\\u-8704?") && text.contains("\\cf")
                );
            }
            assert_eq!(s.app.tabs.len(), tabs);
            assert_eq!(s.app.doc().revision(), rev);
            assert_eq!(s.app.doc().text(), source);
            println!("CPUI PASS {id} save picker -> real file bytes + unchanged source");
        } else {
            assert_eq!(s.app.tabs.len(), tabs + 1);
            let text = s.app.doc().text();
            if mode == "html" {
                assert!(text.contains("中文😀&lt;&amp;"));
            } else {
                assert!(text.contains("\\u20013?\\u25991?"));
            }
            assert_eq!(s.app.tabs[old].doc.text(), source);
            assert_eq!(s.app.tabs[old].doc.revision(), rev);
            println!("HOST PASS {id} new tab content + unchanged source");
        }
    }
    assert_registered(&s.app, &seen, &["cpnotepad-export-tools"]);
}
