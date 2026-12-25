// SPDX-License-Identifier: MIT
//! User-initiated public JSON GET. No proxy/cookies/auth/redirects. Only vetted
//! DNS answers are passed to the connector, without an independent second lookup.
use serde_json::Value;
use std::{io::Read, net::IpAddr, time::Duration};
use ureq::{
    config::Config,
    http::Uri,
    unversioned::{
        resolver::{DefaultResolver, ResolvedSocketAddrs, Resolver},
        transport::{DefaultConnector, NextTimeout},
    },
};

#[derive(Debug)]
struct PublicDns;
fn public(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(x) => {
            let [a, b, c, _] = x.octets();
            !(a == 0
                || a == 10
                || a == 127
                || a >= 224
                || a == 100 && (64..128).contains(&b)
                || a == 169 && b == 254
                || a == 172 && (16..32).contains(&b)
                || a == 192 && (b == 168 || b == 0 || b == 2 || b == 88 && c == 99)
                || a == 198 && (b == 18 || b == 19 || b == 51 && c == 100)
                || a == 203 && b == 0 && c == 113)
        }
        IpAddr::V6(x) => {
            let s = x.segments();
            (s[0] & 0xe000) == 0x2000
                && !(s[0] == 0x2001 && (s[1] < 0x200 || s[1] == 0xdb8)
                    || s[0] == 0x2002
                    || s[0] == 0x3fff && (s[1] & 0xf000) == 0)
        }
    }
}
impl Resolver for PublicDns {
    fn resolve(
        &self,
        uri: &Uri,
        config: &Config,
        timeout: NextTimeout,
    ) -> Result<ResolvedSocketAddrs, ureq::Error> {
        let answers = DefaultResolver::default().resolve(uri, config, timeout)?;
        if answers.is_empty() || answers.iter().any(|a| a.port() != 443 || !public(a.ip())) {
            return Err(ureq::Error::HostNotFound);
        }
        Ok(answers)
    }
}
pub(crate) fn endpoint(url: &str) -> Result<Uri, String> {
    if url.len() > 2048
        || url.contains(['#', '\\'])
        || url.chars().any(|c| c.is_control() || c.is_whitespace())
    {
        return Err("Invalid HTTPS URL".into());
    }
    let uri: Uri = url.parse().map_err(|_| "Invalid HTTPS URL")?;
    let a = uri.authority().ok_or("A public HTTPS host is required")?;
    if uri.scheme_str() != Some("https")
        || a.as_str().contains('@')
        || a.port_u16().is_some_and(|p| p != 443)
        || a.port().is_some() && a.port_u16().is_none()
    {
        return Err("Only public HTTPS on port 443 without credentials is supported".into());
    }
    let host = a.host().trim_matches(['[', ']']).to_ascii_lowercase();
    let host = host.strip_suffix('.').unwrap_or(&host);
    if let Ok(ip) = host.parse::<IpAddr>() {
        if !public(ip) {
            return Err("Local and reserved addresses are not allowed".into());
        }
    } else {
        // Standard DNS labels are 1..63 ASCII bytes, never empty or edge-hyphenated.
        // Internationalized hosts are accepted in their ASCII A-label form.
        let mut labels = host.split('.');
        let valid_label = |label: &str| {
            !label.is_empty()
                && label.len() <= 63
                && label
                    .as_bytes()
                    .first()
                    .is_some_and(u8::is_ascii_alphanumeric)
                && label
                    .as_bytes()
                    .last()
                    .is_some_and(u8::is_ascii_alphanumeric)
                && label
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'-')
        };
        if host.len() > 253
            || !host.contains('.')
            || !labels.all(valid_label)
            || [
                ".local",
                ".localhost",
                ".internal",
                ".home.arpa",
                ".onion",
                ".invalid",
                ".test",
            ]
            .iter()
            .any(|suffix| host.ends_with(*suffix))
        {
            return Err("Only public DNS names are allowed".into());
        }
    }
    Ok(uri)
}
pub fn fetch(url: &str) -> Result<Value, String> {
    const LIMIT: usize = 1024 * 1024;
    let uri = endpoint(url)?;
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
        .timeout_global(Some(Duration::from_secs(12)))
        .timeout_connect(Some(Duration::from_secs(5)))
        .tls_config(tls)
        .build();
    let res = ureq::Agent::with_parts(config, DefaultConnector::default(), PublicDns)
        .get(uri.to_string())
        .header("accept", "application/json")
        .header("accept-encoding", "identity")
        .call()
        .map_err(|e| match e {
            ureq::Error::StatusCode(s) => format!("HTTP status {s}"),
            _ => "Cannot fetch JSON: check public DNS, TLS, endpoint and timeout".into(),
        })?;
    response_headers(res.status().as_u16(), res.headers())?;
    let mut data = vec![];
    res.into_body()
        .into_reader()
        .take(LIMIT as u64 + 1)
        .read_to_end(&mut data)
        .map_err(|_| "Could not read JSON response")?;
    if data.len() > LIMIT {
        return Err("JSON response exceeds 1 MiB".into());
    }
    parse_response(&data)
}
fn response_headers(status: u16, headers: &ureq::http::HeaderMap) -> Result<(), String> {
    const LIMIT: u64 = 1024 * 1024;
    let all_enc = headers.get_all("content-encoding");
    if status != 200
        || all_enc.iter().count() > 1
        || all_enc
            .iter()
            .any(|v| !v.as_bytes().eq_ignore_ascii_case(b"identity"))
    {
        return Err("Only uncompressed HTTP 200 JSON responses are supported".into());
    }
    let all_len = headers.get_all("content-length");
    if all_len.iter().count() > 1
        || all_len.iter().any(|v| {
            v.to_str()
                .ok()
                .and_then(|s| s.parse::<u64>().ok())
                .is_none_or(|s| s > LIMIT)
        })
    {
        return Err("Invalid or oversized JSON response".into());
    }
    Ok(())
}
fn parse_response(data: &[u8]) -> Result<Value, String> {
    if data.len() > 1024 * 1024 {
        return Err("JSON response exceeds 1 MiB".into());
    }
    let value: Value =
        serde_json::from_slice(data.strip_prefix(&[0xef, 0xbb, 0xbf]).unwrap_or(data))
            .map_err(|e| format!("Invalid JSON at line {}, column {}", e.line(), e.column()))?;
    fn check(v: &Value, depth: usize, left: &mut usize) -> Result<(), String> {
        if depth > 64 || *left == 0 {
            return Err("JSON response has too many values or is nested too deeply".into());
        }
        *left -= 1;
        match v {
            Value::Object(m) => {
                for x in m.values() {
                    check(x, depth + 1, left)?
                }
            }
            Value::Array(a) => {
                for x in a {
                    check(x, depth + 1, left)?
                }
            }
            _ => {}
        }
        Ok(())
    }
    check(&value, 0, &mut 100_000)?;
    Ok(value)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn policy_without_network() {
        for s in [
            "http://example.org",
            "https://user@example.org",
            "https://127.0.0.1",
            "https://[::1]",
            "https://localhost",
            "https://a.example.org:8443",
            "https://169.254.169.254",
            "https://service.internal",
        ] {
            assert!(endpoint(s).is_err(), "{s}")
        }
        assert!(endpoint("https://example.org/a?b=c").is_ok());
    }
    #[test]
    fn resolved_targets() {
        for s in [
            "0.0.0.0",
            "100.64.1.2",
            "224.0.0.1",
            "::ffff:127.0.0.1",
            "fc00::1",
            "2002::1",
            "2001:db8::a",
            "3fff:0::1",
        ] {
            assert!(!public(s.parse().unwrap()), "{s}")
        }
        assert!(public("1.1.1.1".parse().unwrap()));
        assert!(public("2606:4700:4700::1111".parse().unwrap()));
    }
    #[test]
    fn dns_labels_and_bounded_json() {
        for s in [
            "https://a..example.org",
            "https://-a.example.org",
            "https://a-.example.org",
            "https://example.org..",
            "https://a.local",
            "https://a.onion",
            "https://a.invalid",
            "https://a.test",
        ] {
            assert!(endpoint(s).is_err(), "{s}");
        }
        assert!(endpoint("https://xn--bcher-kva.example.org/").is_ok());
        assert_eq!(
            parse_response(b"\xef\xbb\xbf{\"ok\":true}").unwrap(),
            serde_json::json!({"ok":true})
        );
        assert!(parse_response(b"{unfinished").is_err());
        let deep = format!("{}0{}", "[".repeat(65), "]".repeat(65));
        assert!(parse_response(deep.as_bytes()).is_err());
        let many = format!("[{}0]", "0,".repeat(100_000));
        assert!(parse_response(many.as_bytes()).is_err());
    }
    #[test]
    fn headers_policy() {
        let mut headers = ureq::http::HeaderMap::new();
        assert!(response_headers(200, &headers).is_ok());
        assert!(response_headers(302, &headers).is_err());
        headers.append("content-encoding", "identity".parse().unwrap());
        headers.append("content-encoding", "gzip".parse().unwrap());
        assert!(response_headers(200, &headers).is_err());
        headers.remove("content-encoding");
        headers.insert("content-length", "1048577".parse().unwrap());
        assert!(response_headers(200, &headers).is_err());
        headers.insert("content-length", "10".parse().unwrap());
        assert!(response_headers(200, &headers).is_ok());
        headers.append("content-length", "10".parse().unwrap());
        assert!(response_headers(200, &headers).is_err());
    }
}
