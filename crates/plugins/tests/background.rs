use notepadcp_plugins::{
    market::{Entry, Incompatibility},
    PluginManager,
};
use serde_json::json;
use sha2::{Digest, Sha256};
const BYTES: &[u8] = include_bytes!("fixtures/background-image-sdk2.json");
#[test]
fn sdk2_addon_is_external_reviewed_and_version_gated() {
    let id = "cpnotepad-background-image";
    let entry:Entry=serde_json::from_value(json!({"id":id,"name":"Background Image","description":"Editor background","owner":"cpnotepad","version":"1.0.0","license":"MIT","sdk":2,"min_app":"0.3.7","max_app_exclusive":null,"platforms":["all"],"source":format!("https://github.com/cpnotepad/plugin-background-image/releases/download/v1.0.0/{id}.json"),"sha256":format!("{:x}",Sha256::digest(BYTES)),"size":BYTES.len(),"status":"active","official":true})).unwrap();
    assert_eq!(
        entry.compatibility("0.3.6", "windows-x86_64"),
        Err(Incompatibility::AppVersion)
    );
    let mut mgr = PluginManager::new();
    assert!(mgr.background_providers().next().is_none());
    let dir = tempfile::tempdir().unwrap();
    let install = mgr
        .prepare_market(&entry, BYTES.to_vec(), "0.3.7", "windows-x86_64")
        .unwrap();
    assert!(install.info().requires_approval());
    assert!(!install.info().builtin);
    let mut lie = entry.clone();
    lie.sdk = 1;
    assert!(mgr
        .prepare_market(&lie, BYTES.to_vec(), "0.3.7", "windows-x86_64")
        .is_err());
    mgr.install_prepared(install, dir.path()).unwrap();
    assert!(mgr.background_fingerprint(id).is_some());
    assert!(mgr.set_enabled(id, false));
    assert!(mgr.background_fingerprint(id).is_none());
    assert!(mgr.set_enabled(id, true));
    mgr.uninstall(id).unwrap();
    assert!(mgr.background_fingerprint(id).is_none());
    let path = dir.path().join("external.json");
    for (k, val) in [
        ("sdk", json!(1)),
        ("sdk", json!(3)),
        ("permissions", json!(["editor_background", "file_import"])),
        ("image_path", json!("somefile.png")),
    ] {
        let mut m: serde_json::Value = serde_json::from_slice(BYTES).unwrap();
        m[k] = val;
        std::fs::write(&path, serde_json::to_vec(&m).unwrap()).unwrap();
        assert!(mgr.prepare_local_install_or_replace(&path).is_err());
    }
}

#[test]
fn image_reader_enforces_link_and_size_bounds_and_accepts_local_host_path() {
    use notepadcp_plugins::read_background_image;
    let root = tempfile::tempdir().unwrap();
    let actual = root.path().canonicalize().unwrap();
    #[cfg(windows)]
    let chosen = root.path().to_path_buf();
    #[cfg(not(windows))]
    let chosen = actual.clone();
    let image = chosen.join("wall.png");
    std::fs::write(&image, b"local image test").unwrap();
    assert_eq!(read_background_image(&image).unwrap(), b"local image test");
    assert_eq!(
        read_background_image(&actual.join("wall.png")).unwrap(),
        b"local image test"
    );
    let large = chosen.join("large.png");
    std::fs::File::create(&large)
        .unwrap()
        .set_len(16 * 1024 * 1024 + 1)
        .unwrap();
    assert!(read_background_image(&large).is_err());
    assert!(read_background_image(&chosen).is_err());
    let alias = chosen.join("alias.png");
    std::fs::hard_link(&image, &alias).unwrap();
    assert!(read_background_image(&alias).is_err());
    assert!(read_background_image(&image).is_err());
    #[cfg(unix)]
    {
        let link = chosen.join("link.png");
        std::os::unix::fs::symlink(&image, &link).unwrap();
        assert!(read_background_image(&link).is_err());
    }
}
