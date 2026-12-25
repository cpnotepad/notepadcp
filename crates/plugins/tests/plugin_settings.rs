// SPDX-License-Identifier: MIT
use notepadcp_plugins::{
    market::{Entry, Status},
    CommandInput, PluginManager, PluginSettingValue as V, PluginSettingsStore,
};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{fs, path::Path};

const ID: &str = "sample-settings";
const CMD: &str = "sample-settings.report";
fn sample() -> Value {
    serde_json::from_str(include_str!(
        "../../plugin-sdk/examples/sample-settings.json"
    ))
    .unwrap()
}
fn write(dir: &Path, name: &str, package: &Value) -> std::path::PathBuf {
    let path = dir.join(name);
    fs::write(&path, serde_json::to_vec(package).unwrap()).unwrap();
    path
}
fn report(mgr: &PluginManager, cmd: &str, store: &PluginSettingsStore) -> Value {
    serde_json::from_str(&mgr.run_settings_command(cmd, store).unwrap()).unwrap()
}

#[test]
fn settings_declaration_review_values_isolation_and_reload() {
    let root = tempfile::tempdir().unwrap();
    let installed = root.path().join("installed");
    let path = write(root.path(), "main.json", &sample());
    let mut mgr = PluginManager::new();
    let mut store = PluginSettingsStore::default();
    let ready = mgr.prepare_install(&path).unwrap();
    assert!(
        !ready.info().executes_wasm
            && ready.info().requires_approval()
            && ready.info().needs_approval
    );
    let fingerprint = ready.info().fingerprint.clone();
    assert!(mgr.run_settings_command(CMD, &store).is_err());
    mgr.install_prepared(ready, &installed).unwrap();
    assert_eq!(
        report(&mgr, CMD, &store),
        json!({"enabled":true,"mode":"brief","count":2})
    );
    assert!(mgr.set_plugin_setting(ID, &fingerprint, "enabled", V::Boolean(false), &mut store));
    assert!(mgr.set_plugin_setting(
        ID,
        &fingerprint,
        "mode",
        V::Enum("detailed".into()),
        &mut store
    ));
    assert!(mgr.set_plugin_setting(ID, &fingerprint, "count", V::Integer(5), &mut store));
    assert!(!mgr.set_plugin_setting(ID, &fingerprint, "count", V::Integer(100), &mut store));
    assert!(!mgr.set_plugin_setting(
        ID,
        &fingerprint,
        "mode",
        V::Enum("https://evil.test".into()),
        &mut store
    ));
    assert!(!mgr.set_plugin_setting(ID, &fingerprint, "count", V::Boolean(true), &mut store));
    assert!(!mgr.set_plugin_setting(ID, "stale", "enabled", V::Boolean(true), &mut store));
    let expected = json!({"enabled":false,"mode":"detailed","count":5});
    assert_eq!(report(&mgr, CMD, &store), expected);

    let mut other = sample();
    other["id"] = json!("other-settings");
    other["name"] = json!("Independent settings");
    for cmd in other["commands"].as_array_mut().unwrap() {
        cmd["id"] = json!(cmd["id"]
            .as_str()
            .unwrap()
            .replace("sample-settings", "other-settings"));
    }
    let other_path = write(root.path(), "other.json", &other);
    mgr.install(&other_path, &installed).unwrap();
    assert_eq!(
        report(&mgr, "other-settings.report", &store),
        json!({"enabled":true,"mode":"brief","count":2})
    );
    assert!(mgr.run_command(CMD, r#"{"other":"secret"}"#).is_err());
    assert!(mgr
        .run_context_command(CMD, CommandInput::PluginSettings, r#"{"mode":"injected"}"#)
        .is_err());
    assert!(mgr
        .run_context_command(CMD, CommandInput::CurrentLine, "private document")
        .is_err());

    // A disabled or revoked package keeps its own local values but cannot read them.
    assert!(mgr.set_enabled(ID, false));
    assert!(mgr.plugin_settings(ID, &store).is_none());
    assert!(mgr.run_settings_command(CMD, &store).is_err());
    assert!(!mgr.set_plugin_setting(ID, &fingerprint, "count", V::Integer(3), &mut store));
    assert!(!mgr.reset_plugin_settings(ID, &fingerprint, &mut store));
    assert!(mgr.set_enabled(ID, true));
    assert_eq!(report(&mgr, CMD, &store), expected);
    assert!(mgr.revoke_approval(ID, &fingerprint));
    assert!(mgr.plugin_settings(ID, &store).is_none());
    assert!(!mgr.set_enabled(ID, true));
    assert!(mgr.run_settings_command(CMD, &store).is_err());

    // Disk loading requires the exact reviewed fingerprint, even without Wasm.
    let serialized = serde_json::to_string(&store).unwrap();
    let mut restored = serde_json::from_str::<PluginSettingsStore>(&serialized).unwrap();
    let mut restarted = PluginManager::new();
    assert!(restarted.load_dir(&installed).is_empty());
    assert!(restarted.plugin_settings(ID, &restored).is_none());
    assert!(!restarted.approve_existing(ID, "wrong"));
    assert!(restarted.approve_existing(ID, &fingerprint));
    assert!(restarted.set_enabled(ID, true));
    assert_eq!(report(&restarted, CMD, &restored), expected);

    assert!(restarted.reset_plugin_settings(ID, &fingerprint, &mut restored));
    assert_eq!(
        report(&restarted, CMD, &restored),
        json!({"enabled":true,"mode":"brief","count":2})
    );
    assert!(restarted.set_plugin_setting(ID, &fingerprint, "count", V::Integer(7), &mut restored));
    restarted.uninstall(ID).unwrap();
    assert!(restarted.prune_plugin_settings(&mut restored));
    assert!(!serde_json::to_string(&restored).unwrap().contains(ID));
}

#[test]
fn reviewed_upgrade_resets_changed_type_range_or_option_shape_not_labels() {
    let root = tempfile::tempdir().unwrap();
    let installed = root.path().join("installed");
    let path = write(root.path(), "main.json", &sample());
    let mut mgr = PluginManager::new();
    mgr.install(&path, &installed).unwrap();
    let mut store = PluginSettingsStore::default();
    let fp = mgr.plugin_settings(ID, &store).unwrap().fingerprint;
    assert!(mgr.set_plugin_setting(ID, &fp, "enabled", V::Boolean(false), &mut store));
    assert!(mgr.set_plugin_setting(ID, &fp, "mode", V::Enum("detailed".into()), &mut store));
    assert!(mgr.set_plugin_setting(ID, &fp, "count", V::Integer(5), &mut store));
    let mut upgrade = sample();
    upgrade["version"] = json!("2.0.0");
    upgrade["settings"][0] = json!({"id":"enabled","label":"Enabled count","type":"integer","min":0,"max":3,"default":1});
    // The override remains representable under a narrowed range, but a
    // changed declared range still resets it. Labels alone retain values.
    upgrade["settings"][2]["max"] = json!(6);
    upgrade["settings"][1]["label"] = json!("Renamed mode");
    upgrade["settings"][1]["options"][1]["label"] = json!("Verbose");
    let bytes = serde_json::to_vec(&upgrade).unwrap();
    let entry = Entry {
        id: ID.into(),
        name: "Sample Plugin Settings".into(),
        description: "settings upgrade fixture".into(),
        owner: "sample".into(),
        version: "2.0.0".into(),
        license: "MIT".into(),
        sdk: 1,
        min_app: "0.3.0".into(),
        max_app_exclusive: None,
        platforms: vec!["all".into()],
        source: "https://github.com/sample/repo/releases/download/v2.0.0/plugin.json".into(),
        sha256: format!("{:x}", Sha256::digest(&bytes)),
        size: bytes.len(),
        status: Status::Active,
        official: false,
    };
    let ready = mgr
        .prepare_market(&entry, bytes, "0.3.5", "windows-x86_64")
        .unwrap();
    assert!(ready.updating() && ready.info().requires_approval());
    mgr.install_prepared(ready, &installed).unwrap();
    assert!(mgr.prune_plugin_settings(&mut store));
    assert!(!mgr.set_plugin_setting(ID, &fp, "count", V::Integer(4), &mut store));
    assert_eq!(
        report(&mgr, CMD, &store),
        json!({"enabled":1,"mode":"detailed","count":2})
    );
    let saved = serde_json::to_value(&store).unwrap();
    assert_eq!(saved[ID].as_object().unwrap().len(), 1);
    assert!(saved[ID].get("mode").is_some());
    assert!(!mgr.prune_plugin_settings(&mut store));
    // Adding an enum ID changes the allowed shape even if 'detailed'
    // remains valid. Removing a setting's entire declaration also clears it.
    let mut v3 = upgrade.clone();
    v3["version"] = json!("3.0.0");
    v3["settings"][1]["options"]
        .as_array_mut()
        .unwrap()
        .push(json!({"id":"extra","label":"Extra"}));
    v3["settings"].as_array_mut().unwrap().remove(2);
    let fp2 = mgr.plugin_settings(ID, &store).unwrap().fingerprint;
    assert!(mgr.set_plugin_setting(ID, &fp2, "count", V::Integer(4), &mut store));
    let bytes = serde_json::to_vec(&v3).unwrap();
    let mut entry3 = entry.clone();
    entry3.version = "3.0.0".into();
    entry3.source = "https://github.com/sample/repo/releases/download/v3.0.0/plugin.json".into();
    entry3.sha256 = format!("{:x}", Sha256::digest(&bytes));
    entry3.size = bytes.len();
    let ready = mgr
        .prepare_market(&entry3, bytes, "0.3.5", "windows-x86_64")
        .unwrap();
    mgr.install_prepared(ready, &installed).unwrap();
    assert!(mgr.prune_plugin_settings(&mut store));
    assert_eq!(
        report(&mgr, CMD, &store),
        json!({"enabled":1,"mode":"brief"})
    );
    assert!(!serde_json::to_string(&store).unwrap().contains(ID));
}

#[test]
fn strict_settings_schema_and_permission_isolation() {
    let root = tempfile::tempdir().unwrap();
    let mgr = PluginManager::new();
    let reject = |m: Value| {
        assert!(
            mgr.prepare_install(&write(root.path(), "bad.json", &m))
                .is_err(),
            "{m}"
        );
    };
    let mut m = sample();
    m["permissions"] = json!(["commands"]);
    reject(m);
    let mut m = sample();
    m["settings"] = json!([]);
    reject(m);
    let mut m = sample();
    m["settings"][0]["type"] = json!("text");
    reject(m);
    let mut m = sample();
    m["settings"][0]["url"] = json!("https://evil.test");
    reject(m);
    let mut m = sample();
    m["settings"][0]["label"] = json!("\u{202e}evil");
    reject(m);
    let mut m = sample();
    m["settings"][0]["id"] = json!("../../config");
    reject(m);
    let mut m = sample();
    m["settings"][1]["id"] = json!("enabled");
    reject(m);
    let mut m = sample();
    m["settings"][1]["default"] = json!("wrong");
    reject(m);
    let mut m = sample();
    m["settings"][1]["options"][1]["id"] = json!("brief");
    reject(m);
    let mut m = sample();
    m["settings"][2]["max"] = json!(10_001);
    reject(m);
    let mut m = sample();
    m["settings"][2]["default"] = json!(2.5);
    reject(m);
    let mut m = sample();
    m["settings"]=json!((0..9).map(|n|json!({"id":format!("option{n}"),"label":format!("Option {n}"),"type":"boolean","default":true})).collect::<Vec<_>>());
    reject(m);
    let mut m = sample();
    m["commands"][0]["output"] = json!("replace_selection");
    reject(m);
    let mut m = sample();
    m["permissions"] = json!(["commands", "plugin_settings", "file_export"]);
    m["commands"].as_array_mut().unwrap().push(json!({"id":"sample-settings.save","name":"Export","output":"save_text_file","action":{"op":"uppercase"}}));
    reject(m);
    let mut m = sample();
    m["commands"][0]["action"] = json!({"op":"host_tool"});
    reject(m);
    let mut m = sample();
    m["id"] = json!("notepadcp-core-themes");
    reject(m);
    let mut m = sample();
    m["id"] = json!("cpnotepad-json-tools");
    reject(m);

    // Independent document-context permission is allowed but must not turn
    // own-settings input into a document read.
    let mut allowed = sample();
    allowed["permissions"] = json!(["commands", "plugin_settings", "document_context"]);
    allowed["commands"].as_array_mut().unwrap().push(json!({"id":"sample-settings.line","name":"Current line","input":"current_line","output":"status","action":{"op":"uppercase"}}));
    let mut mgr = PluginManager::new();
    mgr.install(
        &write(root.path(), "allowed.json", &allowed),
        &root.path().join("installed"),
    )
    .unwrap();
    let store = PluginSettingsStore::default();
    assert!(mgr
        .run_context_command(CMD, CommandInput::PluginSettings, "PRIVATE")
        .is_err());
    assert!(mgr
        .run_settings_command("sample-settings.line", &store)
        .is_err());
    assert_eq!(
        report(&mgr, CMD, &store),
        json!({"enabled":true,"mode":"brief","count":2})
    );
}

#[test]
fn wasm_settings_uses_bounded_own_data_and_corrupt_prefs_fail_closed() {
    let root = tempfile::tempdir().unwrap();
    let mut package: Value =
        serde_json::from_str(include_str!("../../plugin-sdk/examples/sample-wasm.json")).unwrap();
    package["permissions"] = json!(["commands", "plugin_settings"]);
    package["settings"] = json!([{"id":"mode","label":"Mode","type":"enum","options":[{"id":"brief","label":"Brief"}],"default":"brief"}]);
    package["commands"][0]["input"] = json!("plugin_settings");
    package["commands"][0]["output"] = json!("status");
    let mut mgr = PluginManager::new();
    mgr.install(
        &write(root.path(), "wasm.json", &package),
        &root.path().join("installed"),
    )
    .unwrap();
    let store=serde_json::from_value::<PluginSettingsStore>(json!({
        "sample-wasm":{"mode":{"shape":"bad","value":"private-path"},"junk":{"shape":"0".repeat(64),"value":["bad"]}}
    })).unwrap();
    assert_eq!(
        mgr.run_settings_command("sample-wasm.upper-ascii", &store)
            .unwrap(),
        "{\"MODE\":\"BRIEF\"}"
    );
    assert!(mgr
        .run_command("sample-wasm.upper-ascii", "document")
        .is_err());
    assert!(!serde_json::to_string(&store)
        .unwrap()
        .contains("private-path"));
}
