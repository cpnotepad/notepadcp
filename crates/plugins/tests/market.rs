// SPDX-License-Identifier: MIT
use notepadcp_plugins::{
    market::{self, Catalog, Entry, Incompatibility, Transport},
    PluginError, PluginManager,
};
use serde_json::json;
use sha2::{Digest, Sha256};
use std::{cell::RefCell, fs};
fn artifact(version: &str, command: &str) -> (Entry, Vec<u8>) {
    let bytes=serde_json::to_vec(&json!({"format":"notepadcp-plugin","id":"alice-example","name":"Example","version":version,"permissions":["commands"],"commands":[{"id":"alice-example-transform","name":"Transform","action":{"op":command}}]})).unwrap();
    let entry=serde_json::from_value(json!({"id":"alice-example","name":"Example","description":"Text tools","owner":"alice","version":version,"license":"MIT","sdk":1,"min_app":"0.3.5","max_app_exclusive":null,"platforms":["all"],"source":format!("https://github.com/alice/demo/releases/download/v{version}/alice-example.json"),"sha256":format!("{:x}",Sha256::digest(&bytes)),"size":bytes.len(),"status":"active","official":false})).unwrap();
    (entry, bytes)
}
#[test]
fn index_compatibility_and_bad_metadata() {
    let (p, _) = artifact("1.0.0", "uppercase");
    p.validate().unwrap();
    let mut forged = p.clone();
    forged.official = true;
    assert!(forged.validate().is_err());
    assert_eq!(p.compatibility("0.3.5", "windows-x86_64"), Ok(()));
    assert_eq!(
        p.compatibility("0.3.4", "windows-x86_64"),
        Err(Incompatibility::AppVersion)
    );
    let mut revoked = p.clone();
    revoked.status = market::Status::Revoked;
    assert_eq!(
        revoked.compatibility("0.3.5", "macos-aarch64"),
        Err(Incompatibility::Revoked)
    );
    let mut future = p.clone();
    future.sdk = 2;
    assert_eq!(
        future.compatibility("0.3.5", "windows-x86_64"),
        Err(Incompatibility::Sdk)
    );
    let mut platform = p.clone();
    platform.platforms = vec!["linux-x86_64".into()];
    assert_eq!(
        platform.compatibility("0.3.5", "windows-x86_64"),
        Err(Incompatibility::Platform)
    );
    let mut bad = p.clone();
    bad.source = "https://github.com/alice/demo/releases/download/1.0.0/distribution.json".into();
    bad.validate().unwrap();
    for source in [
        "http://127.0.0.1/",
        "https://github.com/alice/demo/releases/download/v1.0.0/../package.json",
        "https://github.com/alice/demo/releases/download/v1.0.0/.package.json",
        "https://github.com/alice/demo/releases/download/v1.1.0/package.json",
        "https://github.com/alice/demo/releases/download/v1.0.0/package.json?x",
    ] {
        bad.source = source.into();
        assert!(bad.validate().is_err(), "{source}");
    }
    assert!(Catalog::parse(b"{\"schema\":1,\"plugins\":[]}").is_ok());
    assert!(Catalog::parse(b"{\"schema\":1,\"plugins\":[],\"surprise\":true}").is_err());
    assert!(Catalog::parse(b"{\"schema\":2,\"plugins\":[]}").is_err());
}
struct Mock {
    urls: RefCell<Vec<String>>,
    bytes: Vec<u8>,
}
impl Transport for Mock {
    fn fetch(&self, url: &str, _limit: usize) -> Result<Vec<u8>, PluginError> {
        self.urls.borrow_mut().push(url.into());
        Ok(self.bytes.clone())
    }
}
#[test]
fn downloads_fixed_origin_and_binding() {
    let (p, data) = artifact("1.0.0", "uppercase");
    let transport = Mock {
        urls: RefCell::new(vec![]),
        bytes: data.clone(),
    };
    assert_eq!(market::download(&transport, &p).unwrap(), data);
    assert_eq!(
        transport.urls.borrow()[0],
        format!("{}/artifacts/alice-example/1.0.0.json", market::REGISTRY)
    );
    let mut bad = p.clone();
    bad.sha256 = "0".repeat(64);
    assert!(market::download(&transport, &bad).is_err());
    bad.source = "https://github.com/eve/else/releases/download/v1.0.0/alice-example.json".into();
    assert!(market::download(&transport, &bad).is_err());
    assert_eq!(transport.urls.borrow().len(), 2);
}
#[test]
fn install_review_update_rollback_and_uninstall() {
    let dir = tempfile::tempdir().unwrap();
    let mut mgr = PluginManager::new();
    let (first, bytes) = artifact("1.0.0", "uppercase");
    let review = mgr
        .prepare_market(&first, bytes.clone(), "0.3.5", "linux-x86_64")
        .unwrap();
    assert!(!review.updating());
    assert!(!mgr.commands().any(|c| c.id == "alice-example-transform"));
    assert!(!dir.path().join("plugin-alice-example.json").exists());
    mgr.install_prepared(review, dir.path()).unwrap();
    assert_eq!(
        mgr.run_command("alice-example-transform", "Hello").unwrap(),
        "HELLO"
    );
    let path = dir.path().join("plugin-alice-example.json");
    let (next, next_bytes) = artifact("1.1.0", "lowercase");
    assert!(mgr
        .prepare_market(&first, bytes.clone(), "0.3.5", "linux-x86_64")
        .is_err());
    let review = mgr
        .prepare_market(&next, next_bytes.clone(), "0.3.5", "linux-x86_64")
        .unwrap();
    assert!(review.updating());
    fs::write(&path, b"changed externally").unwrap();
    assert!(mgr.install_prepared(review, dir.path()).is_err());
    assert_eq!(fs::read(&path).unwrap(), b"changed externally");
    assert_eq!(
        mgr.run_command("alice-example-transform", "Hello").unwrap(),
        "HELLO"
    );
    fs::write(&path, &bytes).unwrap();
    assert!(mgr.set_enabled("alice-example", false));
    let review = mgr
        .prepare_market(&next, next_bytes.clone(), "0.3.5", "linux-x86_64")
        .unwrap();
    mgr.install_prepared(review, dir.path()).unwrap();
    assert_eq!(fs::read(&path).unwrap(), next_bytes);
    assert!(mgr.run_command("alice-example-transform", "Hello").is_err());
    mgr.set_enabled("alice-example", true);
    assert_eq!(
        mgr.run_command("alice-example-transform", "Hello").unwrap(),
        "hello"
    );
    mgr.uninstall("alice-example").unwrap();
    assert!(!path.exists());
}

#[test]
#[ignore = "explicit HTTPS smoke; regular tests remain offline"]
fn live_registry_https() {
    let catalog = market::catalog(&market::Https::default()).unwrap();
    println!("Live reviewed registry entries: {}", catalog.plugins.len());
}
