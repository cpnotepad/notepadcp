// SPDX-License-Identifier: MIT
//! Only the owner-reviewed registry is contacted. Downloaded JSON is inert until
//! the normal manifest validator and exact-byte explicit installation review.
use super::{error, id, label, PluginError, MAX_MANIFEST_BYTES};
use semver::Version;
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::{collections::BTreeSet, io::Read, time::Duration};

pub const SDK: u16 = 2;
pub const fn supports_sdk(required: u16) -> bool {
    required >= 1 && required <= SDK
}
pub const REGISTRY: &str = "https://raw.githubusercontent.com/cpnotepad/plugin-registry/main";
const INDEX_BYTES: usize = 1024 * 1024;
const PLATFORMS: &[&str] = &[
    "all",
    "windows-x86_64",
    "windows-aarch64",
    "linux-x86_64",
    "linux-aarch64",
    "macos-x86_64",
    "macos-aarch64",
];
const LICENSES: &[&str] = &[
    "MIT",
    "Apache-2.0",
    "BSD-2-Clause",
    "BSD-3-Clause",
    "ISC",
    "MPL-2.0",
    "GPL-2.0-only",
    "GPL-2.0-or-later",
    "GPL-3.0-only",
    "GPL-3.0-or-later",
    "LGPL-2.1-only",
    "LGPL-2.1-or-later",
    "LGPL-3.0-only",
    "LGPL-3.0-or-later",
    "Unlicense",
    "Zlib",
];

pub fn stable(s: &str) -> Option<Version> {
    let v = Version::parse(s).ok()?;
    (v.pre.is_empty()
        && v.build.is_empty()
        && v.to_string() == s
        && [v.major, v.minor, v.patch]
            .iter()
            .all(|&n| n <= 999_999_999))
    .then_some(v)
}

pub fn platform() -> String {
    format!("{}-{}", std::env::consts::OS, std::env::consts::ARCH)
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Status {
    Active,
    Revoked,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Incompatibility {
    Revoked,
    Sdk,
    Platform,
    AppVersion,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Entry {
    pub id: String,
    pub name: String,
    pub description: String,
    pub owner: String,
    pub version: String,
    pub license: String,
    pub sdk: u16,
    pub min_app: String,
    pub max_app_exclusive: Option<String>,
    pub platforms: Vec<String>,
    pub source: String,
    pub sha256: String,
    pub size: usize,
    pub status: Status,
    pub official: bool,
}

fn text(s: &str, max: usize) -> bool {
    !s.trim().is_empty()
        && s.len() <= max
        && !s.chars().any(|c| {
            c.is_control() || matches!(c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
        })
}
fn login(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 39
        && s.as_bytes()[0].is_ascii_alphanumeric()
        && s.as_bytes()[s.len() - 1].is_ascii_alphanumeric()
        && s.bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}

impl Entry {
    pub fn validate(&self) -> Result<(), PluginError> {
        let Some(_) = stable(&self.version) else {
            return Err(error("invalid plugin version"));
        };
        let Some(min) = stable(&self.min_app) else {
            return Err(error("invalid minimum app version"));
        };
        let max_valid = self
            .max_app_exclusive
            .as_ref()
            .is_none_or(|s| stable(s).is_some_and(|v| v > min));
        let unique = self.platforms.iter().collect::<BTreeSet<_>>();
        // Source is shown as text, never used as a destination by the client.
        let source_valid = self
            .source
            .strip_prefix("https://github.com/")
            .and_then(|rest| rest.split_once('/'))
            .filter(|(owner, _)| owner.eq_ignore_ascii_case(&self.owner))
            .and_then(|(_, rest)| rest.split_once("/releases/download/"))
            .is_some_and(|(repo, asset)| {
                !repo.is_empty()
                    && repo.len() <= 100
                    && repo.as_bytes()[0].is_ascii_alphanumeric()
                    && repo
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
                    && asset.split_once('/').is_some_and(|(tag, filename)| {
                        (tag == self.version || tag == format!("v{}", self.version))
                            && filename.len() <= 126
                            && filename.ends_with(".json")
                            && filename.as_bytes()[0].is_ascii_alphanumeric()
                            && filename.bytes().all(|b| {
                                b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-')
                            })
                    })
            });
        if !login(&self.owner)
            || self.official != (self.owner == "cpnotepad")
            || !id(&self.id)
            || !self.id.starts_with(&format!("{}-", self.owner))
            || self.id.starts_with("notepadcp-")
            || self.id.starts_with(super::USER_LANGUAGE_PREFIX)
            || !label(&self.name)
            || !text(&self.name, 100)
            || !text(&self.description, 500)
            || !max_valid
            || self.sdk == 0
            || !LICENSES.contains(&self.license.as_str())
            || unique.is_empty()
            || unique.len() != self.platforms.len()
            || !self
                .platforms
                .iter()
                .all(|p| PLATFORMS.contains(&p.as_str()))
            || (unique.contains(&"all".to_owned()) && unique.len() != 1)
            || !source_valid
            || self.size == 0
            || self.size > MAX_MANIFEST_BYTES
            || self.sha256.len() != 64
            || !self
                .sha256
                .bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        {
            return Err(error("invalid registry metadata"));
        }
        Ok(())
    }

    pub fn compatibility(&self, app: &str, target: &str) -> Result<(), Incompatibility> {
        if self.status == Status::Revoked {
            return Err(Incompatibility::Revoked);
        }
        if !supports_sdk(self.sdk) {
            return Err(Incompatibility::Sdk);
        }
        if !self.platforms.iter().any(|p| p == "all" || p == target) {
            return Err(Incompatibility::Platform);
        }
        let Some(app) = stable(app) else {
            return Err(Incompatibility::AppVersion);
        };
        if stable(&self.min_app).is_none_or(|v| app < v)
            || self
                .max_app_exclusive
                .as_ref()
                .is_some_and(|s| stable(s).is_none_or(|v| app >= v))
        {
            return Err(Incompatibility::AppVersion);
        }
        Ok(())
    }

    pub fn newer_than(&self, installed: &str) -> bool {
        stable(&self.version)
            .zip(stable(installed))
            .is_some_and(|(available, current)| available > current)
    }

    fn artifact_url(&self) -> Result<String, PluginError> {
        self.validate()?;
        if self.status != Status::Active {
            return Err(error("registry version has been revoked"));
        }
        Ok(format!(
            "{REGISTRY}/artifacts/{}/{}.json",
            self.id, self.version
        ))
    }

    pub fn verify_bytes(&self, bytes: &[u8]) -> Result<(), PluginError> {
        self.validate()?;
        if self.status != Status::Active
            || bytes.len() != self.size
            || format!("{:x}", Sha256::digest(bytes)) != self.sha256
        {
            return Err(error(
                "plugin artifact size or SHA-256 mismatch, or revoked version",
            ));
        }
        Ok(())
    }
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Catalog {
    schema: u32,
    pub plugins: Vec<Entry>,
}
impl Catalog {
    pub fn parse(bytes: &[u8]) -> Result<Self, PluginError> {
        if bytes.len() > INDEX_BYTES {
            return Err(error("registry index is too large"));
        }
        let catalog: Self =
            serde_json::from_slice(bytes).map_err(|_| error("invalid registry index"))?;
        if catalog.schema != 1 || catalog.plugins.len() > 512 {
            return Err(error("unsupported registry index schema or count"));
        }
        let mut prev: Option<&str> = None;
        for entry in &catalog.plugins {
            entry.validate()?;
            if prev.is_some_and(|p| p >= entry.id.as_str()) {
                return Err(error("registry IDs must be unique and sorted"));
            }
            prev = Some(&entry.id);
        }
        Ok(catalog)
    }
}

pub trait Transport {
    fn fetch(&self, url: &str, limit: usize) -> Result<Vec<u8>, PluginError>;
}

pub struct Https(ureq::Agent);
fn https_proxy() -> Option<ureq::Proxy> {
    // HTTPS-specific environment settings take precedence for this HTTPS
    // client. Preserve the standard no-proxy list and proxy authentication
    // settings; these are host configuration, never plugin metadata.
    if let Some(proxy) = ["HTTPS_PROXY", "https_proxy"]
        .into_iter()
        .filter_map(|key| std::env::var(key).ok())
        .find_map(|value| ureq::Proxy::new(&value).ok())
    {
        let mut builder = ureq::Proxy::builder(proxy.protocol())
            .host(proxy.host())
            .port(proxy.port())
            .resolve_target(proxy.resolve_target());
        if let Some(user) = proxy.username() {
            builder = builder.username(user)
        }
        if let Some(password) = proxy.password() {
            builder = builder.password(password)
        }
        if let Ok(no_proxy) = std::env::var("NO_PROXY").or_else(|_| std::env::var("no_proxy")) {
            for pattern in no_proxy.split(',') {
                builder = builder.no_proxy(pattern.trim());
            }
        }
        return builder.build().ok();
    }
    ureq::Proxy::try_from_env()
}
impl Default for Https {
    fn default() -> Self {
        use ureq::tls::{RootCerts, TlsConfig, TlsProvider};
        let tls = TlsConfig::builder()
            .provider(TlsProvider::NativeTls)
            .root_certs(RootCerts::PlatformVerifier)
            .build();
        // Honor the host's configured HTTPS proxy for public downloads while
        // retaining platform certificate verification and the fixed origin.
        let config = ureq::Agent::config_builder()
            .https_only(true)
            .proxy(https_proxy())
            .max_redirects(0)
            .max_redirects_will_error(true)
            .max_response_header_size(16 * 1024)
            .timeout_global(Some(Duration::from_secs(30)))
            .timeout_connect(Some(Duration::from_secs(8)))
            .timeout_recv_response(Some(Duration::from_secs(10)))
            .tls_config(tls)
            .build();
        Self(ureq::Agent::new_with_config(config))
    }
}
impl Transport for Https {
    fn fetch(&self, url: &str, limit: usize) -> Result<Vec<u8>, PluginError> {
        if !url.starts_with(&format!("{REGISTRY}/")) || limit > INDEX_BYTES {
            return Err(error("invalid registry URL"));
        }
        let response = self
            .0
            .get(url)
            .header("accept-encoding", "identity")
            .call()
            .map_err(|e| match e {
                ureq::Error::HostNotFound => error("Plugin registry host resolution failed"),
                ureq::Error::Timeout(_) => error("Plugin registry request timed out"),
                ureq::Error::StatusCode(code) => {
                    error(format!("Plugin registry returned HTTP {code}"))
                }
                ureq::Error::NativeTls(_) | ureq::Error::Tls(_) | ureq::Error::TlsRequired => {
                    error("Plugin registry TLS verification or handshake failed")
                }
                ureq::Error::Io(io) => error(format!(
                    "Plugin registry connection failed ({:?})",
                    io.kind()
                )),
                ureq::Error::ConnectProxyFailed(_) | ureq::Error::InvalidProxyUrl => {
                    error("Plugin registry proxy connection failed")
                }
                _ => error("HTTPS plugin registry request failed"),
            })?;
        if response.status().as_u16() != 200
            || response
                .headers()
                .get("content-encoding")
                .is_some_and(|h| h.as_bytes() != b"identity")
            || response.headers().get("content-length").is_some_and(|len| {
                len.to_str()
                    .ok()
                    .and_then(|s| s.parse::<usize>().ok())
                    .is_none_or(|n| n > limit)
            })
        {
            return Err(error(
                "unexpected registry response status, encoding or length",
            ));
        }
        let mut bytes = Vec::new();
        response
            .into_body()
            .into_reader()
            .take((limit + 1) as u64)
            .read_to_end(&mut bytes)?;
        if bytes.len() > limit {
            return Err(error("registry response too large"));
        }
        Ok(bytes)
    }
}

pub fn catalog(transport: &impl Transport) -> Result<Catalog, PluginError> {
    Catalog::parse(&transport.fetch(&format!("{REGISTRY}/index.json"), INDEX_BYTES)?)
}
pub fn download(transport: &impl Transport, entry: &Entry) -> Result<Vec<u8>, PluginError> {
    let data = transport.fetch(&entry.artifact_url()?, entry.size)?;
    entry.verify_bytes(&data)?;
    Ok(data)
}
