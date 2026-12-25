// SPDX-License-Identifier: MIT
use notepadcp_plugins::{PluginManager, ReplacementKind};
use serde_json::json;
use std::{fs, path::Path};

fn write(root: &Path, name: &str, id: &str, v: &str, op: &str) -> (std::path::PathBuf, Vec<u8>) {
    let p = root.join(name);
    let bytes=serde_json::to_vec(&json!({"format":"notepadcp-plugin","id":id,"name":"Example","version":v,"permissions":["commands"],"commands":[{"id":format!("{id}-transform"),"name":"Transform","action":{"op":op}}]})).unwrap();
    fs::write(&p, &bytes).unwrap();
    (p, bytes)
}
#[test]
fn local_review_upgrade_exact_bytes_and_cancel() {
    let t = tempfile::tempdir().unwrap();
    let r = t.path();
    let d = r.join("managed");
    let (first, old) = write(r, "v1.json", "example", "1.0.0", "uppercase");
    let (second, new) = write(r, "v2.json", "example", "1.1.0", "lowercase");
    let mut m = PluginManager::new();
    m.install(&first, &d).unwrap();
    let installed = d.join("plugin-example.json");
    assert!(m.prepare_install(&second).is_err());
    assert!(m
        .prepare_local_install_or_replace(&first)
        .err()
        .unwrap()
        .to_string()
        .contains("Already installed"));
    let p = m.prepare_local_install_or_replace(&second).unwrap();
    assert_eq!(p.replacement_kind(), Some(ReplacementKind::Upgrade));
    assert_eq!(p.previous_info().unwrap().version, "1.0.0");
    assert_ne!(p.previous_info().unwrap().sha256, p.info().sha256);
    assert!(!p.info().reviewed_first_party);
    drop(p);
    assert_eq!(fs::read(&installed).unwrap(), old);
    m.set_enabled("example", false);
    let p = m.prepare_local_install_or_replace(&second).unwrap();
    let epoch = m.approval_epoch();
    fs::write(&second, b"unreviewed source changed").unwrap();
    m.install_prepared(p, &d).unwrap();
    assert_ne!(m.approval_epoch(), epoch);
    assert_eq!(fs::read(&installed).unwrap(), new);
    assert!(m.run_command("example-transform", "Hello").is_err());
    m.set_enabled("example", true);
    assert_eq!(
        m.run_command("example-transform", "Hello").unwrap(),
        "hello"
    );
    assert_eq!(
        m.prepare_local_install_or_replace(&first)
            .unwrap()
            .replacement_kind(),
        Some(ReplacementKind::Downgrade)
    );
    let (same, _) = write(r, "same.json", "example", "1.1.0", "uppercase");
    assert_eq!(
        m.prepare_local_install_or_replace(&same)
            .unwrap()
            .replacement_kind(),
        Some(ReplacementKind::SameVersion)
    );
    let (unknown, _) = write(r, "unknown.json", "example", "nightly", "uppercase");
    assert_eq!(
        m.prepare_local_install_or_replace(&unknown)
            .unwrap()
            .replacement_kind(),
        Some(ReplacementKind::Unknown)
    );
}
#[test]
fn stale_managed_file_instances_and_invalid_replacement() {
    let t = tempfile::tempdir().unwrap();
    let r = t.path();
    let d = r.join("managed");
    let (a, old) = write(r, "a.json", "example", "1.0.0", "uppercase");
    let (b, new) = write(r, "b.json", "example", "1.1.0", "lowercase");
    let (c, _) = write(r, "c.json", "example", "1.2.0", "uppercase");
    let mut m = PluginManager::new();
    m.install(&a, &d).unwrap();
    let installed = d.join("plugin-example.json");
    let mut second = PluginManager::new();
    assert!(second.load_dir(&d).is_empty());
    let p = second.prepare_local_install_or_replace(&c).unwrap();
    let x = m.prepare_local_install_or_replace(&b).unwrap();
    let duplicate = m.prepare_local_install_or_replace(&b).unwrap();
    m.install_prepared(x, &d).unwrap();
    assert!(m.install_prepared(duplicate, &d).is_err());
    assert!(second.install_prepared(p, &d).is_err());
    assert_eq!(fs::read(&installed).unwrap(), new);
    let p = m.prepare_local_install_or_replace(&a).unwrap();
    fs::write(&installed, b"edited externally").unwrap();
    assert!(m.install_prepared(p, &d).is_err());
    assert_eq!(fs::read(&installed).unwrap(), b"edited externally");
    assert_eq!(
        m.run_command("example-transform", "Hello").unwrap(),
        "hello"
    );
    fs::write(&installed, &new).unwrap();
    let p = m.prepare_local_install_or_replace(&a).unwrap();
    assert!(m.install_prepared(p, &r.join("wrong")).is_err());
    assert_eq!(fs::read(&installed).unwrap(), new);
    let p = m.prepare_local_install_or_replace(&a).unwrap();
    m.set_enabled("example", false);
    assert!(m.install_prepared(p, &d).is_err());
    assert_eq!(fs::read(&installed).unwrap(), new);
    let p = m.prepare_local_install_or_replace(&a).unwrap();
    assert!(m.set_enabled("example", true));
    assert!(m.install_prepared(p, &d).is_err());
    let p = m.prepare_local_install_or_replace(&a).unwrap();
    let lock = fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open(d.join(".plugin-write.lock"))
        .unwrap();
    lock.try_lock().unwrap();
    assert!(m.install_prepared(p, &d).is_err());
    drop(lock);
    assert_eq!(fs::read(&installed).unwrap(), new);
    let (builtin, _) = write(
        r,
        "builtin.json",
        "notepadcp-core-themes",
        "9.0.0",
        "uppercase",
    );
    assert!(m.prepare_local_install_or_replace(&builtin).is_err());
    assert_ne!(old, new);
}
#[cfg(unix)]
#[test]
fn symlink_rejected_and_hardlink_not_written_through() {
    use std::os::unix::fs::symlink;
    let t = tempfile::tempdir().unwrap();
    let r = t.path();
    let d = r.join("managed");
    let (a, old) = write(r, "a.json", "example", "1.0.0", "uppercase");
    let (b, new) = write(r, "b.json", "example", "1.1.0", "lowercase");
    let mut m = PluginManager::new();
    m.install(&a, &d).unwrap();
    let installed = d.join("plugin-example.json");
    let preserved = r.join("hard");
    fs::hard_link(&installed, &preserved).unwrap();
    let p = m.prepare_local_install_or_replace(&b).unwrap();
    m.install_prepared(p, &d).unwrap();
    assert_eq!(fs::read(&preserved).unwrap(), old);
    assert_eq!(fs::read(&installed).unwrap(), new);
    let p = m.prepare_local_install_or_replace(&a).unwrap();
    fs::remove_file(&installed).unwrap();
    symlink(&b, &installed).unwrap();
    assert!(m.install_prepared(p, &d).is_err());
    assert_eq!(fs::read(&b).unwrap(), new);
    assert!(m.prepare_local_install_or_replace(&a).is_err());
}

#[test]
fn old_market_package_can_be_replaced_with_exact_local_candidate_only() {
    use notepadcp_plugins::market::Entry;
    use sha2::{Digest, Sha256};
    let t = tempfile::tempdir().unwrap();
    let d = t.path().join("managed");
    let old=serde_json::to_vec(&json!({"format":"notepadcp-plugin","id":"cpnotepad-json-tools","name":"JSON Tools","version":"1.0.0","permissions":["commands"],"commands":[{"id":"cpnotepad-json-tools.format","name":"Format JSON","action":{"op":"json_pretty"}}]})).unwrap();
    let entry:Entry=serde_json::from_value(json!({"id":"cpnotepad-json-tools","name":"JSON Tools","description":"JSON tools","owner":"cpnotepad","version":"1.0.0","license":"MIT","sdk":1,"min_app":"0.3.5","max_app_exclusive":null,"platforms":["all"],"source":"https://github.com/cpnotepad/json-tools/releases/download/v1.0.0/cpnotepad-json-tools.json","sha256":format!("{:x}",Sha256::digest(&old)),"size":old.len(),"status":"active","official":true})).unwrap();
    let mut m = PluginManager::new();
    let p = m
        .prepare_market(&entry, old, "0.3.5", "linux-x86_64")
        .unwrap();
    m.install_prepared(p, &d).unwrap();
    let candidate = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../official-plugins/packages/cpnotepad-json-tools.json");
    let p = m.prepare_local_install_or_replace(&candidate).unwrap();
    assert_eq!(p.replacement_kind(), Some(ReplacementKind::Upgrade));
    assert!(p.info().reviewed_first_party);
    assert!(!p.previous_info().unwrap().reviewed_first_party); // pinned digest, not marketplace provenance
    m.install_prepared(p, &d).unwrap();
    assert!(m
        .commands()
        .any(|c| c.id == "cpnotepad-json-tools.json-from-url" && c.host_tool));
    let mut fake: serde_json::Value =
        serde_json::from_slice(&fs::read(&candidate).unwrap()).unwrap();
    fake["name"] = json!("fake");
    let bad = t.path().join("fake.json");
    fs::write(&bad, serde_json::to_vec(&fake).unwrap()).unwrap();
    assert!(m.prepare_local_install_or_replace(&bad).is_err());
    let (ordinary, _) = write(
        t.path(),
        "ordinary.json",
        "cpnotepad-json-tools",
        "2.0.0",
        "uppercase",
    );
    let p = m.prepare_local_install_or_replace(&ordinary).unwrap();
    assert!(!p.info().reviewed_first_party);
    m.install_prepared(p, &d).unwrap();
    assert!(!m
        .commands()
        .any(|c| c.plugin_id == "cpnotepad-json-tools" && c.host_tool));
}
