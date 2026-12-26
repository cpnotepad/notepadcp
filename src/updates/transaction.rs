//! Persistent anti-rollback state and isolated download staging.
use notepadcp_updater::{
    ArtifactKind, Check, Checkpoint, Error, Offer, StageProgress, Transport, UpdateChannel, Version,
};
use std::{
    fs::{self, File, OpenOptions},
    io::{self, Read, Write},
    path::{Path, PathBuf},
    sync::Arc,
    time::{SystemTime, UNIX_EPOCH},
};
use tempfile::{NamedTempFile, TempDir};

const CHECKPOINT_LIMIT: u64 = 2048;

fn plain_path(m: &fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        // FILE_ATTRIBUTE_REPARSE_POINT, including junctions.
        m.file_attributes() & 0x400 == 0
    }
    #[cfg(not(windows))]
    !m.file_type().is_symlink()
}

pub(super) fn read_small(path: &Path, limit: u64) -> Result<Vec<u8>, Error> {
    let metadata = fs::symlink_metadata(path)?;
    if !metadata.is_file() || !plain_path(&metadata) {
        return Err(Error::Invalid("not a regular file"));
    }
    let mut bytes = vec![];
    File::open(path)?.take(limit + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > limit {
        return Err(Error::Invalid("oversized local update file"));
    }
    Ok(bytes)
}

pub(super) fn clock() -> Result<u64, Error> {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .map_err(|_| Error::Invalid("invalid system clock"))
}

fn private_dir(path: &Path) -> Result<PathBuf, Error> {
    if !path.is_absolute() {
        return Err(Error::Invalid("update storage must be absolute"));
    }
    fs::create_dir_all(path)?;
    let metadata = fs::symlink_metadata(path)?;
    if !metadata.is_dir() || !plain_path(&metadata) {
        return Err(Error::Invalid("unsafe update storage directory"));
    }
    Ok(path.canonicalize()?)
}

pub(super) struct Storage {
    pub(super) root: PathBuf,
    checkpoint: PathBuf,
    _guard: File,
}
impl Storage {
    pub(super) fn lock(dir: &Path, channel: &UpdateChannel) -> Result<Self, Error> {
        let root = private_dir(&private_dir(dir)?.join("updates"))?;
        let id = channel.cache_key();
        let lock = root.join(format!("{id}.lock"));
        // Reject pre-existing links and open without truncating or rewriting.
        match fs::symlink_metadata(&lock) {
            Ok(m) if !m.is_file() || !plain_path(&m) => {
                return Err(Error::Invalid("unsafe update lock"));
            }
            Ok(_) => {}
            Err(e) if e.kind() == io::ErrorKind::NotFound => {}
            Err(e) => return Err(e.into()),
        }
        let guard = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(lock)?;
        guard
            .try_lock()
            .map_err(|_| Error::Invalid("another editor is checking this update channel"))?;
        Ok(Self {
            checkpoint: root.join(format!("{id}.json")),
            root,
            _guard: guard,
        })
    }

    fn last(&self) -> Result<Option<Checkpoint>, Error> {
        match read_small(&self.checkpoint, CHECKPOINT_LIMIT) {
            Ok(bytes) => serde_json::from_slice(&bytes)
                .map(Some)
                .map_err(|_| Error::Invalid("corrupt update checkpoint")),
            Err(Error::Io(e)) if e.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(e),
        }
    }

    fn save(&self, checkpoint: &Checkpoint) -> Result<(), Error> {
        let data = serde_json::to_vec(checkpoint)
            .map_err(|_| Error::Invalid("invalid update checkpoint"))?;
        let mut tmp = NamedTempFile::new_in(&self.root)?;
        tmp.write_all(&data)?;
        tmp.as_file().sync_all()?;
        tmp.persist(&self.checkpoint).map_err(|e| e.error)?;
        Ok(())
    }

    pub(super) fn require_current(&self, expected: &Checkpoint) -> Result<(), Error> {
        if self.last()?.as_ref() != Some(expected) {
            return Err(Error::Invalid(
                "a newer update check has superseded this offer",
            ));
        }
        Ok(())
    }
}

#[derive(Clone)]
pub(super) struct Approved {
    pub(super) offer: Arc<Offer>,
    pub(super) checkpoint: Checkpoint,
}

#[derive(Debug)]
pub(super) struct Download {
    pub(super) file: PathBuf,
    // A verified install/read folder explicitly handed to the user survives exit.
    cleanup: Option<TempDir>,
}
impl Download {
    pub(super) fn verify(
        &self,
        store: &Storage,
        channel: &UpdateChannel,
        approved: &Approved,
        kind: ArtifactKind,
    ) -> Result<(), Error> {
        store.require_current(&approved.checkpoint)?;
        if self.file.parent().and_then(Path::parent) != Some(store.root.as_path()) {
            return Err(Error::Invalid("unexpected update staging directory"));
        }
        channel.verify_staged(&approved.offer, kind, &self.file, clock()?)
    }

    pub(super) fn keep(&mut self) {
        if let Some(dir) = self.cleanup.take() {
            let _ = dir.keep();
        }
    }
}

pub(super) fn check_in(
    dir: &Path,
    channel: &UpdateChannel,
    transport: &impl Transport,
    current: &Version,
) -> Result<Check, Error> {
    let store = Storage::lock(dir, channel)?;
    let previous = store.last()?;
    let checked = channel.check(transport, current, clock()?, previous.as_ref())?;
    if previous.as_ref() != Some(&checked.checkpoint) {
        store.save(&checked.checkpoint)?;
    }
    Ok(checked)
}

#[cfg(test)]
pub(super) fn stage_in(
    dir: &Path,
    channel: &UpdateChannel,
    transport: &impl Transport,
    approved: &Approved,
    kind: ArtifactKind,
) -> Result<Download, Error> {
    stage_in_with_progress(dir, channel, transport, approved, kind, |_| Ok(()))
}

pub(super) fn stage_in_with_progress(
    dir: &Path,
    channel: &UpdateChannel,
    transport: &impl Transport,
    approved: &Approved,
    kind: ArtifactKind,
    progress: impl FnMut(StageProgress) -> Result<(), Error>,
) -> Result<Download, Error> {
    let store = Storage::lock(dir, channel)?;
    store.require_current(&approved.checkpoint)?;
    let stage = tempfile::Builder::new()
        .prefix("verified-")
        .tempdir_in(&store.root)?;
    let file = channel.stage_with_progress(
        transport,
        &approved.offer,
        kind,
        stage.path(),
        clock()?,
        progress,
    )?;
    Ok(Download {
        file,
        cleanup: Some(stage),
    })
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    use ed25519_dalek::{Signer, SigningKey};
    use serde_json::json;
    use sha2::{Digest, Sha256};
    use std::cell::RefCell;

    const FEED: &str = "https://updates.example.org/latest.json";
    const ORIGIN: &str = "https://assets.example.org";
    const SETUP: &[u8] = b"synthetic setup fixture\n";
    const PORTABLE: &[u8] = b"synthetic portable fixture\n";

    struct Mock {
        expected: &'static str,
        bytes: RefCell<Option<Vec<u8>>>,
    }
    impl Mock {
        fn new(expected: &'static str, bytes: Vec<u8>) -> Self {
            Self {
                expected,
                bytes: RefCell::new(Some(bytes)),
            }
        }
    }
    impl Transport for Mock {
        fn get(
            &self,
            url: &str,
            bound: u64,
        ) -> Result<notepadcp_updater::Response<Box<dyn Read>>, Error> {
            assert_eq!(url, self.expected);
            let data = self.bytes.take().expect("each request is authorized once");
            assert!(data.len() as u64 <= bound);
            Ok(notepadcp_updater::Response {
                final_url: url.to_owned(),
                content_length: Some(data.len() as u64),
                body: Box::new(io::Cursor::new(data)),
            })
        }
    }

    // A deterministic TEST ONLY key is not configured in any shipped build.
    fn key() -> SigningKey {
        SigningKey::from_bytes(&[134; 32])
    }
    fn channel() -> UpdateChannel {
        UpdateChannel::new(FEED, ORIGIN, key().verifying_key().to_bytes()).unwrap()
    }
    fn manifest(sequence: u64, version: &str, issued: u64, expires: u64) -> Vec<u8> {
        let item = |ext, bytes: &[u8]| {
            json!({
                "url": format!("{ORIGIN}/NotepadCP-{version}-windows-x64{ext}"),
                "size": bytes.len(),
                "sha256": hex::encode(Sha256::digest(bytes)),
            })
        };
        let payload = serde_json::to_vec(&json!({
            "schema":1, "platform":"windows-x64", "sequence":sequence,
            "issued_unix":issued, "expires_unix":expires, "version":version,
            "installer":item("-setup.exe", SETUP), "portable":item(".zip", PORTABLE),
        }))
        .unwrap();
        let bytes = [
            b"NotepadCP Windows update manifest v1\0".as_slice(),
            &payload,
        ]
        .concat();
        serde_json::to_vec(&json!({
            "payload_hex": hex::encode(&payload),
            "signature_hex": hex::encode(key().sign(&bytes).to_bytes()),
        }))
        .unwrap()
    }
    fn fresh(sequence: u64, version: &str) -> Mock {
        let t = clock().unwrap();
        Mock::new(
            FEED,
            manifest(sequence, version, t.saturating_sub(1), t + 600),
        )
    }
    fn fixture(dir: &Path) -> (UpdateChannel, Approved) {
        let channel = channel();
        let check = check_in(dir, &channel, &fresh(410, "1.7.2"), &Version::new(1, 7, 1)).unwrap();
        (
            channel,
            Approved {
                offer: Arc::new(check.offer.unwrap()),
                checkpoint: check.checkpoint,
            },
        )
    }
    fn payload(kind: ArtifactKind, data: &[u8]) -> Mock {
        Mock::new(
            match kind {
                ArtifactKind::Installer => {
                    "https://assets.example.org/NotepadCP-1.7.2-windows-x64-setup.exe"
                }
                ArtifactKind::Portable => {
                    "https://assets.example.org/NotepadCP-1.7.2-windows-x64.zip"
                }
            },
            data.to_vec(),
        )
    }

    #[cfg(all(windows, target_arch = "x86_64"))]
    pub(in crate::updates) fn installer_fixture(
        dir: &Path,
    ) -> (Arc<UpdateChannel>, Approved, Download) {
        let (channel, approved) = fixture(dir);
        let kind = ArtifactKind::Installer;
        let prepared = stage_in(dir, &channel, &payload(kind, SETUP), &approved, kind).unwrap();
        (Arc::new(channel), approved, prepared)
    }

    #[test]
    fn cancelled_transfer_cleans_private_staging_and_preserves_approval() {
        let dir = tempfile::tempdir().unwrap();
        let (channel, approved) = fixture(dir.path());
        let kind = ArtifactKind::Installer;
        let result = stage_in_with_progress(
            dir.path(),
            &channel,
            &payload(kind, SETUP),
            &approved,
            kind,
            |p| match p {
                StageProgress::Receiving { downloaded, .. } if downloaded != 0 => {
                    Err(Error::Cancelled)
                }
                _ => Ok(()),
            },
        );
        assert!(matches!(result, Err(Error::Cancelled)));
        let root = dir.path().join("updates");
        assert!(!fs::read_dir(root).unwrap().any(|item| {
            item.unwrap()
                .file_name()
                .to_string_lossy()
                .starts_with("verified-")
        }));
        assert!(stage_in(dir.path(), &channel, &payload(kind, SETUP), &approved, kind).is_ok());
    }

    #[test]
    fn signed_fixture_stages_exact_package_and_never_overwrites_existing_downloads() {
        let storage = tempfile::tempdir().unwrap();
        let dir = storage.path();
        let (channel, approved) = fixture(dir);
        for (kind, bytes) in [
            (ArtifactKind::Installer, SETUP),
            (ArtifactKind::Portable, PORTABLE),
        ] {
            let mut staged =
                stage_in(dir, &channel, &payload(kind, bytes), &approved, kind).unwrap();
            let regular = staged.file.clone();
            let other = stage_in(dir, &channel, &payload(kind, bytes), &approved, kind).unwrap();
            assert_ne!(regular, other.file);
            assert_eq!(fs::read(&regular).unwrap(), bytes);
            let store = Storage::lock(dir, &channel).unwrap();
            staged.verify(&store, &channel, &approved, kind).unwrap();
            drop(store);
            drop(other);
            // Explicit handoff leaves the verified download accessible on application exit.
            staged.keep();
            drop(staged);
            assert_eq!(fs::read(regular).unwrap(), bytes);
        }
    }

    #[test]
    fn stale_or_corrupted_metadata_never_changes_the_persisted_checkpoint() {
        let storage = tempfile::tempdir().unwrap();
        let dir = storage.path();
        let (channel, approved) = fixture(dir);
        let current = Version::new(1, 7, 1);
        let now = clock().unwrap();
        let expired = Mock::new(FEED, manifest(411, "1.7.3", now.saturating_sub(601), now));
        assert!(check_in(dir, &channel, &expired, &current).is_err());
        assert!(check_in(dir, &channel, &fresh(409, "1.7.3"), &current).is_err());
        assert!(check_in(dir, &channel, &fresh(411, "1.7.0"), &current).is_err());
        assert!(
            check_in(
                dir,
                &channel,
                &Mock::new(FEED, b"invalid".to_vec()),
                &current
            )
            .is_err()
        );
        let store = Storage::lock(dir, &channel).unwrap();
        assert!(Storage::lock(dir, &channel).is_err());
        assert_eq!(store.last().unwrap(), Some(approved.checkpoint.clone()));
        let corrupted = store.checkpoint.clone();
        drop(store);
        fs::write(&corrupted, b"corrupt local state").unwrap();
        let untouched = fresh(412, "1.8.0");
        assert!(check_in(dir, &channel, &untouched, &current).is_err());
        assert!(untouched.bytes.borrow().is_some());
        assert_eq!(fs::read(&corrupted).unwrap(), b"corrupt local state");
    }

    #[test]
    fn verification_after_staging_rejects_modified_bytes_and_superseded_checks() {
        let storage = tempfile::tempdir().unwrap();
        let dir = storage.path();
        let (channel, old) = fixture(dir);
        let kind = ArtifactKind::Installer;
        let tampered = vec![b'x'; SETUP.len()];
        assert!(stage_in(dir, &channel, &payload(kind, &tampered), &old, kind).is_err());
        let staged = stage_in(dir, &channel, &payload(kind, SETUP), &old, kind).unwrap();
        fs::write(&staged.file, &tampered).unwrap();
        assert!(
            staged
                .verify(&Storage::lock(dir, &channel).unwrap(), &channel, &old, kind)
                .is_err()
        );
        fs::write(&staged.file, SETUP).unwrap();
        check_in(dir, &channel, &fresh(411, "1.7.3"), &Version::new(1, 7, 1)).unwrap();
        assert!(
            staged
                .verify(&Storage::lock(dir, &channel).unwrap(), &channel, &old, kind)
                .is_err()
        );
        let file = staged.file.clone();
        drop(staged);
        assert!(!file.exists());
    }
}
