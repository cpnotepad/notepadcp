// SPDX-License-Identifier: MIT
use notepadcp_plugins::{read_picked_text, CommandInput, PluginManager, MAX_COMMAND_INPUT};
const DEMO: &str = include_str!("../../plugin-sdk/examples/sample-text-import.json");
#[test]
fn exact_approval_and_runtime_scope_never_leak_to_generic_dispatch() {
    let root = tempfile::Builder::new()
        .prefix("ncp-import-")
        .tempdir()
        .unwrap();
    let path = root.path().join("demo.json");
    std::fs::write(&path, DEMO).unwrap();
    let mut mgr = PluginManager::new();
    assert!(mgr.load_dir(root.path()).is_empty());
    let info = mgr.plugins().find(|p| p.id == "text-import-demo").unwrap();
    let cmd = "text-import-demo.upper";
    assert!(info.needs_approval);
    assert!(mgr.picked_text_authorization(cmd).is_none());
    assert!(!mgr.set_enabled(&info.id, true));
    assert!(!mgr.approve_existing(&info.id, "invalid"));
    assert!(mgr.approve_existing(&info.id, &info.fingerprint));
    assert!(mgr.set_enabled(&info.id, true));
    let auth = mgr.picked_text_authorization(cmd).unwrap();
    assert_eq!(
        mgr.run_picked_text(&auth, "中文abc\r\n").unwrap(),
        "中文ABC\r\n"
    );
    assert!(mgr.run_command(cmd, "private").is_err());
    assert!(mgr
        .run_context_command(cmd, CommandInput::PickedText, "private")
        .is_err());
    assert!(mgr
        .run_picked_text(&auth, &"x".repeat(MAX_COMMAND_INPUT + 1))
        .is_err());
    assert!(mgr.run_picked_text(&auth, "nul\0").is_err());
    mgr.revoke_approval(&info.id, &info.fingerprint);
    assert!(mgr.picked_text_authorization(cmd).is_none());
    assert!(mgr.approve_existing(&info.id, &info.fingerprint));
    assert!(mgr.set_enabled(&info.id, true));
    assert!(mgr.run_picked_text(&auth, "private").is_err());
}
#[test]
fn strict_manifest_rejects_ambiguous_privilege_and_mutating_output() {
    let root = tempfile::Builder::new()
        .prefix("ncp-import-")
        .tempdir()
        .unwrap();
    let path = root.path().join("bad.json");
    for bad in [
        DEMO.replace(",\"file_import\"", ""),
        DEMO.replace("picked_text", "selection"),
        DEMO.replace("new_document", "replace_selection"),
        DEMO.replace("new_document", "save_text_file").replace(
            "\"commands\",\"file_import\"",
            "\"commands\",\"file_import\",\"file_export\"",
        ),
        DEMO.replace("\"op\":\"uppercase\"", "\"op\":\"host_tool\""),
    ] {
        std::fs::write(&path, bad).unwrap();
        assert!(PluginManager::new().prepare_install(&path).is_err());
    }
}
#[test]
fn strict_local_file_reader_rejects_invalid_utf8_nul_protected_and_nonregular() {
    let root = tempfile::Builder::new()
        .prefix("ncp-import-")
        .tempdir()
        .unwrap();
    let root = root.path().canonicalize().unwrap();
    let profile = root.join("profile");
    std::fs::create_dir(&profile).unwrap();
    let good = root.join("chosen.txt");
    std::fs::write(&good, b"\xef\xbb\xbfabc\r\n").unwrap();
    assert_eq!(read_picked_text(&good, &profile).unwrap(), "abc\r\n");
    for (name, bytes) in [
        ("invalid.txt", vec![255]),
        ("nul.txt", vec![0]),
        ("large.txt", vec![b'x'; MAX_COMMAND_INPUT + 1]),
        ("private.txt", vec![b'x'; MAX_COMMAND_INPUT]),
        ("password.txt", b"synthetic".to_vec()),
        ("bad.json", b"synthetic".to_vec()),
    ] {
        let path = root.join(name);
        std::fs::write(&path, bytes).unwrap();
        if name == "private.txt" {
            assert_eq!(
                read_picked_text(&path, &profile).unwrap().len(),
                MAX_COMMAND_INPUT
            );
        } else {
            assert!(read_picked_text(&path, &profile).is_err(), "{name}");
        }
    }
    let protected = profile.join("note.txt");
    std::fs::write(&protected, "private synthetic").unwrap();
    assert!(read_picked_text(&protected, &profile).is_err());
    let hidden = root.join(".hidden");
    std::fs::create_dir(&hidden).unwrap();
    let h = hidden.join("note.txt");
    std::fs::write(&h, "synthetic").unwrap();
    assert!(read_picked_text(&h, &profile).is_err());
    let dir = root.join("directory.txt");
    std::fs::create_dir(&dir).unwrap();
    assert!(read_picked_text(&dir, &profile).is_err());
    assert!(read_picked_text(std::path::Path::new("relative.txt"), &profile).is_err());
    #[cfg(unix)]
    {
        use std::os::unix::fs::{symlink, FileTypeExt};
        let link = root.join("link.txt");
        symlink(&good, &link).unwrap();
        assert!(read_picked_text(&link, &profile).is_err());
        let ancestor = root.join("link-dir");
        symlink(&profile, &ancestor).unwrap();
        assert!(read_picked_text(&ancestor.join("note.txt"), &profile).is_err());
        let alias = root.join("alias.txt");
        std::fs::hard_link(&protected, &alias).unwrap();
        assert!(read_picked_text(&alias, &profile).is_err());
        let fifo = root.join("fifo.txt");
        // POSIX mkfifo is available on macOS as well as Linux; never replace this
        // fixture with a regular file, since only a real pipe exercises the guard.
        assert!(std::process::Command::new("mkfifo")
            .args(["-m", "600"])
            .arg(&fifo)
            .status()
            .expect("execute POSIX mkfifo")
            .success());
        assert!(std::fs::symlink_metadata(&fifo)
            .unwrap()
            .file_type()
            .is_fifo());
        assert!(read_picked_text(&fifo, &profile).is_err());
    }
}
#[test]
fn import_free_wasm_receives_only_host_input() {
    let root = tempfile::Builder::new()
        .prefix("ncp-import-")
        .tempdir()
        .unwrap();
    let path = root.path().join("wasm-import.json");
    let code=wat::parse_str(r#"(module (memory (export "memory") 1)(func (export "ncp_buffer")(result i32)i32.const 8)(func (export "ncp_capacity")(result i32)i32.const 1024)(func (export "echo")(param $len i32)(result i32)local.get $len))"#).unwrap();
    let hex = code.iter().map(|b| format!("{b:02x}")).collect::<String>();
    std::fs::write(&path,serde_json::json!({"format":"notepadcp-plugin","id":"wasm-import","name":"Wasm import","version":"1","permissions":["commands","file_import"],"wasm_hex":hex,
        "commands":[{"id":"wasm-import.echo","name":"Echo","input":"picked_text","output":"new_document","action":{"op":"wasm","export":"echo"}}]}).to_string()).unwrap();
    let mut mgr = PluginManager::new();
    mgr.install(&path, &root.path().join("installed")).unwrap();
    let auth = mgr.picked_text_authorization("wasm-import.echo").unwrap();
    assert_eq!(mgr.run_picked_text(&auth, "😀text").unwrap(), "😀text");
    assert!(mgr.run_command("wasm-import.echo", "path").is_err());
}
