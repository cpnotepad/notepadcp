// SPDX-License-Identifier: MIT
//! Authenticated Windows x64 release discovery and staging; never executes an artifact.
#![forbid(unsafe_code)]
use ed25519_dalek::{Signature, VerifyingKey};
pub use semver::Version;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    fmt, fs,
    io::{Read, Write},
    path::{Path, PathBuf},
};

const MAX_MANIFEST: usize = 16 * 1024;
const MAX_ENVELOPE: usize = 2 * MAX_MANIFEST + 512;
const MAX_FILE: u64 = 128 * 1024 * 1024;
const MAX_WINDOW: u64 = 14 * 86_400;
const DOMAIN: &[u8] = b"NotepadCP Windows update manifest v1\0";

#[derive(Debug)]
pub enum Error {
    Invalid(&'static str),
    Io(std::io::Error),
    Cancelled,
}
impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Invalid(s) => f.write_str(s),
            Self::Io(e) => e.fmt(f),
            Self::Cancelled => f.write_str("update download cancelled"),
        }
    }
}
impl std::error::Error for Error {}
impl From<std::io::Error> for Error {
    fn from(e: std::io::Error) -> Self {
        Self::Io(e)
    }
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ArtifactKind {
    Installer,
    Portable,
}

/// Actual staged bytes; a response without Content-Length has indeterminate progress.
/// The signed size remains the mandatory cap and final length in either case.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StageProgress {
    Connecting,
    Receiving { downloaded: u64, total: Option<u64> },
    Verifying,
}

#[derive(Debug)]
pub struct Response<R> {
    pub final_url: String,
    pub content_length: Option<u64>,
    pub body: R,
}
pub trait Transport {
    /// GET a URL with normal certificate validation, no redirects or credential headers.
    /// Treat max_bytes as an upper bound; the core independently bounds and verifies reads.
    fn get(&self, url: &str, max_bytes: u64) -> Result<Response<Box<dyn Read>>, Error>;
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Checkpoint {
    pub sequence: u64,
    pub sha256: [u8; 32],
    pub version: Version,
    pub artifact_bytes: [[u8; 32]; 2],
}
#[derive(Debug)]
pub struct Check {
    pub checkpoint: Checkpoint,
    pub offer: Option<Offer>,
}
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Envelope {
    payload_hex: String,
    signature_hex: String,
}
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Manifest {
    schema: u32,
    platform: String,
    sequence: u64,
    issued_unix: u64,
    expires_unix: u64,
    version: Version,
    installer: Artifact,
    portable: Artifact,
}
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Artifact {
    url: String,
    size: u64,
    sha256: String,
}
impl Artifact {
    pub fn size(&self) -> u64 {
        self.size
    }
    pub fn sha256(&self) -> &str {
        &self.sha256
    }
}
#[derive(Debug)]
pub struct Offer {
    manifest: Manifest,
    channel: [u8; 32],
}
impl Offer {
    pub fn version(&self) -> &Version {
        &self.manifest.version
    }
    pub fn artifact(&self, kind: ArtifactKind) -> &Artifact {
        match kind {
            ArtifactKind::Installer => &self.manifest.installer,
            ArtifactKind::Portable => &self.manifest.portable,
        }
    }
}
pub struct UpdateChannel {
    feed: String,
    artifact_origin: String,
    key: VerifyingKey,
    identity: [u8; 32],
}

// A deliberately narrow URL grammar: ASCII DNS host, HTTPS default port, and
// unambiguous path segments. No credentials, userinfo, query, escapes or IP literals.
fn split_url(url: &str) -> Option<(&str, &str)> {
    if url.len() > 2048 {
        return None;
    }
    let rest = url.strip_prefix("https://")?;
    let (host, path) = rest.split_once('/').unwrap_or((rest, ""));
    if !host.contains('.')
        || host.len() > 253
        || !host.split('.').all(|p| {
            !p.is_empty()
                && p.len() <= 63
                && !p.starts_with('-')
                && !p.ends_with('-')
                && p.bytes()
                    .all(|x| x.is_ascii_lowercase() || x.is_ascii_digit() || x == b'-')
        })
        || host.rsplit('.').next()?.bytes().all(|x| x.is_ascii_digit())
    {
        return None;
    }
    if !path.is_empty()
        && !path.split('/').all(|p| {
            !p.is_empty()
                && p != "."
                && p != ".."
                && p.bytes()
                    .all(|x| x.is_ascii_alphanumeric() || b"-._".contains(&x))
        })
    {
        return None;
    }
    Some((host, path))
}

fn signed(payload: &[u8]) -> Vec<u8> {
    let mut msg = DOMAIN.to_vec();
    msg.extend_from_slice(payload);
    msg
}
fn hash_hex(s: &str) -> Option<[u8; 32]> {
    if s.len() != 64
        || !s
            .bytes()
            .all(|x| x.is_ascii_digit() || (b'a'..=b'f').contains(&x))
    {
        return None;
    }
    let mut bytes = [0; 32];
    hex::decode_to_slice(s, &mut bytes).ok()?;
    Some(bytes)
}

impl UpdateChannel {
    /// Missing any trust input means updates are disabled, not discovered dynamically.
    pub fn from_config(
        feed: &str,
        artifact_origin: &str,
        key_hex: &str,
    ) -> Result<Option<Self>, Error> {
        if feed.is_empty() || artifact_origin.is_empty() || key_hex.is_empty() {
            return Ok(None);
        }
        let key = hash_hex(key_hex).ok_or(Error::Invalid("invalid update public key encoding"))?;
        Self::new(feed, artifact_origin, key).map(Some)
    }
    pub fn new(feed: &str, artifact_origin: &str, public_key: [u8; 32]) -> Result<Self, Error> {
        if !split_url(feed).is_some_and(|(_, p)| !p.is_empty())
            || !split_url(artifact_origin).is_some_and(|(_, p)| p.is_empty())
            || artifact_origin.ends_with('/')
        {
            return Err(Error::Invalid("invalid trusted HTTPS update configuration"));
        }
        let key = VerifyingKey::from_bytes(&public_key)
            .map_err(|_| Error::Invalid("invalid update public key"))?;
        if key.is_weak() {
            return Err(Error::Invalid("weak update public key"));
        }
        let mut h = Sha256::new();
        h.update(public_key);
        h.update(feed.as_bytes());
        h.update(b"\0");
        h.update(artifact_origin.as_bytes());
        Ok(Self {
            feed: feed.into(),
            artifact_origin: artifact_origin.into(),
            key,
            identity: h.finalize().into(),
        })
    }
    /// Stable, non-secret identifier for checkpoint storage. A trust change
    /// creates a separate checkpoint, not an implicit key rotation.
    pub fn cache_key(&self) -> String {
        hex::encode(self.identity)
    }
    pub fn check(
        &self,
        transport: &impl Transport,
        current: &Version,
        now_unix: u64,
        last_seen: Option<&Checkpoint>,
    ) -> Result<Check, Error> {
        let response = transport.get(&self.feed, MAX_ENVELOPE as u64)?;
        check_response(&response, &self.feed, MAX_ENVELOPE as u64)?;
        let mut bytes = vec![];
        response
            .body
            .take((MAX_ENVELOPE + 1) as u64)
            .read_to_end(&mut bytes)?;
        if bytes.len() > MAX_ENVELOPE {
            return Err(Error::Invalid("oversized update envelope"));
        }
        let env: Envelope = serde_json::from_slice(&bytes)
            .map_err(|_| Error::Invalid("invalid update envelope"))?;
        if env.payload_hex.len() > 2 * MAX_MANIFEST || env.signature_hex.len() != 128 {
            return Err(Error::Invalid("invalid manifest or signature size"));
        }
        let payload = hex::decode(env.payload_hex)
            .map_err(|_| Error::Invalid("invalid manifest encoding"))?;
        let signature = hex::decode(env.signature_hex)
            .map_err(|_| Error::Invalid("invalid signature encoding"))?;
        let signature = Signature::from_slice(&signature)
            .map_err(|_| Error::Invalid("invalid signature size"))?;
        self.key
            .verify_strict(&signed(&payload), &signature)
            .map_err(|_| Error::Invalid("update signature verification failed"))?;
        let m = self.validate_manifest(&payload)?;
        if now_unix < m.issued_unix || now_unix >= m.expires_unix {
            return Err(Error::Invalid("update metadata is not currently valid"));
        }
        let checkpoint = Checkpoint {
            sequence: m.sequence,
            sha256: Sha256::digest(&payload).into(),
            version: m.version.clone(),
            artifact_bytes: [&m.installer, &m.portable].map(|a| {
                let mut bytes = Sha256::new();
                bytes.update(a.size.to_le_bytes());
                // Hash syntax and size have already been checked by validate_manifest.
                bytes.update(a.sha256.as_bytes());
                bytes.finalize().into()
            }),
        };
        if last_seen.is_some_and(|p| {
            p.sequence > checkpoint.sequence
                || p.version.cmp_precedence(&checkpoint.version).is_gt()
                || (p.version == checkpoint.version
                    && p.artifact_bytes != checkpoint.artifact_bytes)
                || (p.sequence == checkpoint.sequence && p != &checkpoint)
        }) {
            return Err(Error::Invalid("update metadata rollback or sequence reuse"));
        }
        let newer = m.version.cmp_precedence(current).is_gt();
        Ok(Check {
            checkpoint,
            offer: newer.then_some(Offer {
                manifest: m,
                channel: self.identity,
            }),
        })
    }

    fn validate_manifest(&self, payload: &[u8]) -> Result<Manifest, Error> {
        if payload.len() > MAX_MANIFEST {
            return Err(Error::Invalid("oversized update manifest"));
        }
        let m: Manifest = serde_json::from_slice(payload)
            .map_err(|_| Error::Invalid("invalid signed update manifest"))?;
        if m.schema != 1
            || m.platform != "windows-x64"
            || m.sequence == 0
            || m.expires_unix <= m.issued_unix
            || m.expires_unix - m.issued_unix > MAX_WINDOW
            || !m.version.pre.is_empty()
            || !m.version.build.is_empty()
        {
            return Err(Error::Invalid(
                "unsupported manifest version/platform or validity window",
            ));
        }
        let (origin, _) =
            split_url(&self.artifact_origin).ok_or(Error::Invalid("invalid artifact origin"))?;
        for (a, suffix) in [(&m.installer, "-setup.exe"), (&m.portable, ".zip")] {
            let expected = format!("NotepadCP-{}-windows-x64{}", m.version, suffix);
            if !split_url(&a.url).is_some_and(|(h, p)| {
                h == origin && p.rsplit('/').next() == Some(expected.as_str())
            }) || a.size == 0
                || a.size > MAX_FILE
                || hash_hex(&a.sha256).is_none()
            {
                return Err(Error::Invalid("invalid Windows release artifact"));
            }
        }
        Ok(m)
    }

    /// Re-check staged bytes just before asking the user to open the exact file.
    /// The editor must not silently run it or assume an earlier check guarantees
    /// that a user-writable path cannot change afterwards.
    pub fn verify_staged(
        &self,
        offer: &Offer,
        kind: ArtifactKind,
        path: &Path,
        now_unix: u64,
    ) -> Result<(), Error> {
        let a = self.approved_artifact(offer, kind, now_unix)?;
        if !path.is_absolute()
            || path.file_name().and_then(|n| n.to_str()) != a.url.rsplit('/').next()
        {
            return Err(Error::Invalid("unexpected staged artifact path"));
        }
        let meta = fs::symlink_metadata(path)?;
        if !meta.is_file() || meta.len() != a.size {
            return Err(Error::Invalid(
                "staged artifact is not the expected regular file",
            ));
        }
        let mut bytes = fs::File::open(path)?.take(a.size + 1);
        let mut hash = Sha256::new();
        let size = std::io::copy(&mut bytes, &mut hash)?;
        let actual: [u8; 32] = hash.finalize().into();
        if size != a.size || Some(actual) != hash_hex(&a.sha256) {
            return Err(Error::Invalid(
                "staged artifact did not match signed size or SHA-256",
            ));
        }
        Ok(())
    }
    fn approved_artifact<'a>(
        &self,
        offer: &'a Offer,
        kind: ArtifactKind,
        now_unix: u64,
    ) -> Result<&'a Artifact, Error> {
        if offer.channel != self.identity
            || now_unix < offer.manifest.issued_unix
            || now_unix >= offer.manifest.expires_unix
        {
            return Err(Error::Invalid(
                "update offer is expired or for another channel",
            ));
        }
        Ok(offer.artifact(kind))
    }
    /// Stage one authenticated artifact without overwriting or running anything.
    pub fn stage(
        &self,
        transport: &impl Transport,
        offer: &Offer,
        kind: ArtifactKind,
        dir: &Path,
        now_unix: u64,
    ) -> Result<PathBuf, Error> {
        self.stage_with_progress(transport, offer, kind, dir, now_unix, |_| Ok(()))
    }

    /// Report values only from the authenticated artifact and bytes actually
    /// written. A callback error aborts before making a staged file available.
    pub fn stage_with_progress(
        &self,
        transport: &impl Transport,
        offer: &Offer,
        kind: ArtifactKind,
        dir: &Path,
        now_unix: u64,
        mut progress: impl FnMut(StageProgress) -> Result<(), Error>,
    ) -> Result<PathBuf, Error> {
        let a = self.approved_artifact(offer, kind, now_unix)?;
        if !dir.is_absolute() || !fs::symlink_metadata(dir)?.is_dir() {
            return Err(Error::Invalid(
                "staging directory must be an existing absolute directory",
            ));
        }
        progress(StageProgress::Connecting)?;
        let response = transport.get(&a.url, a.size)?;
        check_response(&response, &a.url, a.size)?;
        if response.content_length.is_some_and(|n| n != a.size) {
            return Err(Error::Invalid("artifact did not match signed length"));
        }
        let total = response.content_length;
        progress(StageProgress::Receiving {
            downloaded: 0,
            total,
        })?;
        let mut src = response.body.take(a.size + 1);
        let mut temp = tempfile::NamedTempFile::new_in(dir)?;
        let mut hasher = Sha256::new();
        let mut size = 0;
        let mut buffer = [0_u8; 32768];
        loop {
            let n = src.read(&mut buffer)?;
            if n == 0 {
                break;
            }
            size += n as u64;
            if size > a.size {
                return Err(Error::Invalid("artifact exceeds signed length"));
            }
            hasher.update(&buffer[..n]);
            temp.write_all(&buffer[..n])?;
            progress(StageProgress::Receiving {
                downloaded: size,
                total,
            })?;
        }
        progress(StageProgress::Verifying)?;
        let actual: [u8; 32] = hasher.finalize().into();
        if size != a.size || Some(actual) != hash_hex(&a.sha256) {
            return Err(Error::Invalid(
                "artifact did not match signed size or SHA-256",
            ));
        }
        temp.as_file().sync_all()?;
        let destination = dir.join(
            a.url
                .rsplit('/')
                .next()
                .ok_or(Error::Invalid("invalid artifact name"))?,
        );
        progress(StageProgress::Verifying)?;
        temp.persist_noclobber(&destination)
            .map_err(|e| Error::Io(e.error))?;
        Ok(destination)
    }
}
fn check_response<R>(r: &Response<R>, url: &str, max: u64) -> Result<(), Error> {
    if r.final_url != url || r.content_length.is_some_and(|n| n > max) {
        return Err(Error::Invalid("unexpected redirect or oversized download"));
    }
    Ok(())
}

/// Direct HTTPS transport (platform TLS trust, no proxy credentials or redirects).
#[cfg(feature = "network")]
pub struct HttpsTransport(ureq::Agent);
#[cfg(feature = "network")]
impl Default for HttpsTransport {
    fn default() -> Self {
        use std::time::Duration;
        use ureq::tls::{RootCerts, TlsConfig, TlsProvider};
        let tls = TlsConfig::builder()
            .provider(TlsProvider::NativeTls)
            .root_certs(RootCerts::PlatformVerifier)
            .build();
        let config = ureq::Agent::config_builder()
            .https_only(true)
            .proxy(None)
            .max_redirects(0)
            .max_redirects_will_error(true)
            .max_response_header_size(16 * 1024)
            .timeout_global(Some(Duration::from_secs(90)))
            .timeout_connect(Some(Duration::from_secs(8)))
            .timeout_recv_response(Some(Duration::from_secs(10)))
            .tls_config(tls)
            .build();
        Self(ureq::Agent::new_with_config(config))
    }
}
#[cfg(feature = "network")]
impl Transport for HttpsTransport {
    fn get(&self, url: &str, max_bytes: u64) -> Result<Response<Box<dyn Read>>, Error> {
        if !split_url(url).is_some_and(|(_, p)| !p.is_empty()) || max_bytes > MAX_FILE {
            return Err(Error::Invalid("invalid HTTPS update request"));
        }
        let response = self
            .0
            .get(url)
            .header("accept-encoding", "identity")
            .call()
            .map_err(|_| Error::Invalid("HTTPS update request failed"))?;
        if response.status().as_u16() != 200
            || response
                .headers()
                .get("content-encoding")
                .is_some_and(|h| h.as_bytes() != b"identity")
        {
            return Err(Error::Invalid("unexpected update HTTP status or encoding"));
        }
        let content_length = response
            .headers()
            .get("content-length")
            .map(|x| {
                x.to_str()
                    .ok()
                    .and_then(|s| s.parse::<u64>().ok())
                    .ok_or(Error::Invalid("invalid update content length"))
            })
            .transpose()?;
        if content_length.is_some_and(|len| len > max_bytes) {
            return Err(Error::Invalid("oversized HTTPS update response"));
        }
        Ok(Response {
            final_url: url.into(),
            content_length,
            body: Box::new(response.into_body().into_reader()),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ed25519_dalek::{Signer, SigningKey};
    use serde_json::{Value, json};
    use std::{cell::RefCell, io::Cursor};
    const FEED: &str = "https://updates.example.org/releases/stable.json";
    const ORIGIN: &str = "https://artifacts.example.org";
    const NOW: u64 = 1_000_000;
    const SETUP: &[u8] = b"setup-fixture";
    const PORTABLE: &[u8] = b"portable-fixture";
    fn key() -> SigningKey {
        SigningKey::from_bytes(&[53; 32])
    }
    fn manifest() -> Value {
        let artifact = |name, data: &[u8]| {
            json!({
                "url": format!("{ORIGIN}/v1.2.3/{name}"),
                "size": data.len(), "sha256": hex::encode(Sha256::digest(data))
            })
        };
        json!({
            "schema":1, "platform":"windows-x64", "sequence":7, "issued_unix":NOW-1,
            "expires_unix":NOW+30, "version":"1.2.3",
            "installer":artifact("NotepadCP-1.2.3-windows-x64-setup.exe",SETUP),
            "portable":artifact("NotepadCP-1.2.3-windows-x64.zip",PORTABLE)
        })
    }
    fn envelope(data: &Value) -> Vec<u8> {
        let bytes = serde_json::to_vec(data).unwrap();
        serde_json::to_vec(&json!({
            "payload_hex": hex::encode(&bytes),
            "signature_hex": hex::encode(key().sign(&signed(&bytes)).to_bytes()),
        }))
        .unwrap()
    }
    type MockReply = (String, Option<u64>, Vec<u8>);
    struct Mock {
        replies: RefCell<Vec<MockReply>>,
    }
    impl Mock {
        fn new(entries: Vec<(&str, Option<u64>, Vec<u8>)>) -> Self {
            Self {
                replies: RefCell::new(
                    entries
                        .into_iter()
                        .map(|(u, l, b)| (u.into(), l, b))
                        .collect(),
                ),
            }
        }
        fn feed(bytes: Vec<u8>) -> Self {
            Self::new(vec![(FEED, None, bytes)])
        }
    }
    impl Transport for Mock {
        fn get(&self, _url: &str, _max: u64) -> Result<Response<Box<dyn Read>>, Error> {
            let (final_url, content_length, bytes) = self.replies.borrow_mut().remove(0);
            Ok(Response {
                final_url,
                content_length,
                body: Box::new(Cursor::new(bytes)),
            })
        }
    }
    fn channel() -> UpdateChannel {
        UpdateChannel::new(FEED, ORIGIN, key().verifying_key().to_bytes()).unwrap()
    }
    fn check(t: &Mock, prev: Option<&Checkpoint>) -> Result<Check, Error> {
        channel().check(t, &Version::new(1, 2, 2), NOW, prev)
    }
    fn offer() -> Offer {
        check(&Mock::feed(envelope(&manifest())), None)
            .unwrap()
            .offer
            .unwrap()
    }

    #[test]
    fn stable_only_semver_and_replay() {
        let initial = check(&Mock::feed(envelope(&manifest())), None).unwrap();
        assert!(initial.offer.is_some());
        assert!(
            check(
                &Mock::feed(envelope(&manifest())),
                Some(&initial.checkpoint)
            )
            .is_ok()
        );
        let mut modified = manifest();
        modified["issued_unix"] = json!(NOW - 2);
        assert!(check(&Mock::feed(envelope(&modified)), Some(&initial.checkpoint)).is_err());
        modified["sequence"] = json!(6);
        assert!(check(&Mock::feed(envelope(&modified)), Some(&initial.checkpoint)).is_err());
        modified["sequence"] = json!(8);
        assert!(check(&Mock::feed(envelope(&modified)), Some(&initial.checkpoint)).is_ok());
        let mut swapped = modified.clone();
        swapped["portable"]["sha256"] = json!(hex::encode([221; 32]));
        assert!(check(&Mock::feed(envelope(&swapped)), Some(&initial.checkpoint)).is_err());
        modified["version"] = json!("1.2.2");
        modified["installer"]["url"] =
            json!(format!("{ORIGIN}/NotepadCP-1.2.2-windows-x64-setup.exe"));
        modified["portable"]["url"] = json!(format!("{ORIGIN}/NotepadCP-1.2.2-windows-x64.zip"));
        assert!(check(&Mock::feed(envelope(&modified)), Some(&initial.checkpoint)).is_err());
        let same = channel()
            .check(
                &Mock::feed(envelope(&manifest())),
                &Version::new(1, 2, 3),
                NOW,
                None,
            )
            .unwrap();
        assert!(same.offer.is_none());
    }
    #[test]
    fn rejects_invalid_metadata_redirect_and_origins() {
        for mut unauth in [
            json!({"payload_hex":"00", "signature_hex":hex::encode([0;64])}),
            serde_json::from_slice(&envelope(&manifest())).unwrap(),
        ] {
            unauth["payload_hex"] = json!("aabb");
            assert!(check(&Mock::feed(serde_json::to_vec(&unauth).unwrap()), None).is_err());
        }
        let mut m = manifest();
        m["expires_unix"] = json!(NOW);
        assert!(check(&Mock::feed(envelope(&m)), None).is_err());
        let mut m = manifest();
        m["installer"]["url"] =
            json!("https://artifacts.example.org.evil.org/NotepadCP-1.2.3-windows-x64-setup.exe");
        assert!(check(&Mock::feed(envelope(&m)), None).is_err());
        assert!(check(&Mock::feed(vec![b' '; MAX_ENVELOPE + 1]), None).is_err());
        assert!(
            check(
                &Mock::new(vec![(ORIGIN, None, envelope(&manifest()))]),
                None
            )
            .is_err()
        );
        for bad in [
            "http://updates.example.org/a",
            "https://foo@updates.example.org/a",
            "https://updates.example.org/a%2Fb",
            "https://updates.example.org:443/a",
            "https://updates.example.org/../a",
            "https://127.0.0.1/a",
            "https://updates.example.org/a?q=x",
        ] {
            assert!(
                UpdateChannel::new(bad, ORIGIN, key().verifying_key().to_bytes()).is_err(),
                "{bad}"
            );
        }
    }
    #[test]
    fn stage_progress_reports_real_bytes_and_unknown_length_without_weakening_checks() {
        for header in [Some(SETUP.len() as u64), None] {
            let offer = offer();
            let channel = channel();
            let dir = tempfile::tempdir().unwrap();
            let a = offer.artifact(ArtifactKind::Installer);
            let t = Mock::new(vec![(&a.url, header, SETUP.into())]);
            let mut events = Vec::new();
            let path = channel
                .stage_with_progress(
                    &t,
                    &offer,
                    ArtifactKind::Installer,
                    dir.path(),
                    NOW,
                    |event| {
                        events.push(event);
                        Ok(())
                    },
                )
                .unwrap();
            assert_eq!(events[0], StageProgress::Connecting);
            assert_eq!(
                events[1],
                StageProgress::Receiving {
                    downloaded: 0,
                    total: header
                }
            );
            assert_eq!(
                events[2],
                StageProgress::Receiving {
                    downloaded: SETUP.len() as u64,
                    total: header
                }
            );
            assert!(
                events[3..]
                    .iter()
                    .all(|event| *event == StageProgress::Verifying)
            );
            channel
                .verify_staged(&offer, ArtifactKind::Installer, &path, NOW)
                .unwrap();
            assert_eq!(fs::read(path).unwrap(), SETUP);
        }
    }

    #[test]
    fn stage_cancellation_and_bad_length_leave_no_staged_artifact() {
        let offer = offer();
        let channel = channel();
        let a = offer.artifact(ArtifactKind::Installer);
        for stop in [
            StageProgress::Connecting,
            StageProgress::Receiving {
                downloaded: SETUP.len() as u64,
                total: Some(a.size),
            },
            StageProgress::Verifying,
        ] {
            let dir = tempfile::tempdir().unwrap();
            let t = Mock::new(vec![(&a.url, Some(a.size), SETUP.into())]);
            let result = channel.stage_with_progress(
                &t,
                &offer,
                ArtifactKind::Installer,
                dir.path(),
                NOW,
                |p| {
                    if p == stop {
                        Err(Error::Cancelled)
                    } else {
                        Ok(())
                    }
                },
            );
            assert!(matches!(result, Err(Error::Cancelled)));
            assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 0);
        }
        let dir = tempfile::tempdir().unwrap();
        let mut invalid = SETUP.to_vec();
        invalid.push(0);
        let t = Mock::new(vec![(&a.url, None, invalid)]);
        assert!(
            channel
                .stage_with_progress(
                    &t,
                    &offer,
                    ArtifactKind::Installer,
                    dir.path(),
                    NOW,
                    |_| Ok(())
                )
                .is_err()
        );
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 0);
    }

    #[test]
    fn stages_exact_installer_or_portable_and_reverifies() {
        let offer = offer();
        let channel = channel();
        let dir = tempfile::tempdir().unwrap();
        for (kind, data) in [
            (ArtifactKind::Installer, SETUP),
            (ArtifactKind::Portable, PORTABLE),
        ] {
            let a = offer.artifact(kind);
            let t = Mock::new(vec![(&a.url, Some(a.size), data.into())]);
            let path = channel.stage(&t, &offer, kind, dir.path(), NOW).unwrap();
            channel.verify_staged(&offer, kind, &path, NOW).unwrap();
            let t = Mock::new(vec![(&a.url, Some(a.size), data.into())]);
            assert!(channel.stage(&t, &offer, kind, dir.path(), NOW).is_err());
            assert_eq!(fs::read(&path).unwrap(), data);
            fs::write(&path, vec![0; data.len()]).unwrap();
            assert!(channel.verify_staged(&offer, kind, &path, NOW).is_err());
        }
    }
    #[test]
    fn rejects_hash_length_redirect_and_expired_before_staging() {
        let offer = offer();
        let channel = channel();
        let dir = tempfile::tempdir().unwrap();
        let kind = ArtifactKind::Installer;
        let a = offer.artifact(kind);
        for t in [
            Mock::new(vec![(&a.url, None, vec![0; a.size as usize])]),
            Mock::new(vec![(&a.url, None, vec![0; a.size as usize + 1])]),
            Mock::new(vec![(&a.url, Some(a.size + 1), SETUP.to_vec())]),
            Mock::new(vec![(ORIGIN, None, SETUP.to_vec())]),
            Mock::new(vec![(&a.url, None, vec![0; a.size as usize - 1])]),
        ] {
            assert!(channel.stage(&t, &offer, kind, dir.path(), NOW).is_err());
            assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 0);
        }
        assert!(
            channel
                .stage(&Mock::new(vec![]), &offer, kind, dir.path(), NOW + 30)
                .is_err()
        );
    }
    #[test]
    fn renewed_same_version_metadata_advances_checkpoint_and_reports_up_to_date() {
        let ch = channel();
        let current = Version::new(1, 2, 3);
        let mut m1 = manifest();
        m1["sequence"] = json!(1);
        m1["issued_unix"] = json!(NOW - 10);
        m1["expires_unix"] = json!(NOW + 7 * 86_400 - 10);
        let first = ch
            .check(&Mock::feed(envelope(&m1)), &current, NOW, None)
            .unwrap();
        assert!(first.offer.is_none());
        assert_eq!(first.checkpoint.sequence, 1);

        // Renewed manifest for the same version with incremented sequence and fresh window.
        let mut m2 = m1.clone();
        m2["sequence"] = json!(2);
        m2["issued_unix"] = json!(NOW + 4 * 86_400);
        m2["expires_unix"] = json!(NOW + 11 * 86_400);
        let renewed = ch
            .check(
                &Mock::feed(envelope(&m2)),
                &current,
                NOW + 5 * 86_400,
                Some(&first.checkpoint),
            )
            .unwrap();
        assert!(renewed.offer.is_none());
        assert_eq!(renewed.checkpoint.sequence, 2);

        // Older client sees an offer from the renewed manifest.
        let older = ch
            .check(
                &Mock::feed(envelope(&m2)),
                &Version::new(1, 2, 2),
                NOW + 5 * 86_400,
                Some(&first.checkpoint),
            )
            .unwrap();
        assert_eq!(older.offer.unwrap().version(), &current);

        // Sequence rollback after renewal is rejected.
        assert!(
            ch.check(
                &Mock::feed(envelope(&m1)),
                &current,
                NOW + 5 * 86_400,
                Some(&renewed.checkpoint),
            )
            .is_err()
        );

        // Equal-sequence timestamp modification is rejected.
        let mut reused = m2.clone();
        reused["issued_unix"] = json!(NOW + 4 * 86_400 + 1);
        assert!(
            ch.check(
                &Mock::feed(envelope(&reused)),
                &current,
                NOW + 5 * 86_400,
                Some(&renewed.checkpoint),
            )
            .is_err()
        );

        // Silent binary swap on same version with higher sequence is rejected.
        let mut swapped = m2.clone();
        swapped["sequence"] = json!(3);
        swapped["installer"]["sha256"] = json!(hex::encode([0xaa; 32]));
        assert!(
            ch.check(
                &Mock::feed(envelope(&swapped)),
                &current,
                NOW + 5 * 86_400,
                Some(&renewed.checkpoint),
            )
            .is_err()
        );
    }
}
