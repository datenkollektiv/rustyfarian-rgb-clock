//! Decision logic for the build-time trust anchor (the fleet root R1).
//!
//! Included by both build scripts via `#[path]`, together with `trust_anchor_build.rs`,
//! which reads the file and hashes it. Everything here is pure and dependency-free so
//! `just trust-anchor-tests` can compile it alone with `rustc --test`.
//!
//! A `ddi-lab` or `fleet` build embeds one certificate as its only TLS trust anchor. The
//! build refuses any certificate whose DER SHA-256 is not a known pin: the fleet root R1,
//! or the check-only stand-in, which is accepted only when both hosts are `.invalid`
//! placeholders (so it can type-check but never ship against a real server).

use std::path::{Path, PathBuf};

/// SHA-256 of the fleet root R1 certificate (DER).
pub const FLEET_ROOT_R1_SHA256: [u8; 32] = [
    0x34, 0xA1, 0x3C, 0xD1, 0x7E, 0xFC, 0x6B, 0xB8, 0xBB, 0xB3, 0x11, 0x3E, 0x5D, 0x88, 0x7F, 0xD2,
    0xAC, 0xED, 0x3E, 0xC6, 0xF1, 0x66, 0x0C, 0xB9, 0x64, 0x49, 0xFF, 0x89, 0x37, 0x73, 0xD0, 0x50,
];

/// SHA-256 of `build_support/check-only-root.crt` (DER), a certificate nobody holds the key to.
pub const CHECK_ONLY_SHA256: [u8; 32] = [
    0xA4, 0xB7, 0xA0, 0x22, 0x77, 0xF4, 0x77, 0xDF, 0x64, 0xAF, 0x3A, 0x4B, 0xC5, 0xB4, 0x94, 0x7C,
    0x51, 0xC8, 0x4D, 0xEE, 0x73, 0x5B, 0x9B, 0xE0, 0xA2, 0x2C, 0xB5, 0x98, 0xD9, 0xF2, 0xD8, 0x19,
];

/// Where the default trust anchor lives, relative to the workspace root.
pub const DEFAULT_CERT_PATH: &str = "certs/fleet-root-r1.crt";

const BEGIN: &str = "-----BEGIN CERTIFICATE-----";
const END: &str = "-----END CERTIFICATE-----";

/// Which pinned certificate a build embeds.
#[derive(Debug, PartialEq, Eq, Clone, Copy)]
pub enum Anchor {
    /// The fleet root R1.
    FleetRootR1,
    /// The check-only stand-in; valid only with placeholder hosts.
    CheckOnlyStandIn,
}

/// Resolves the certificate path: `FLEET_ROOT_CERT` trimmed, empty meaning unset, unset
/// meaning `<root>/certs/fleet-root-r1.crt`, relative values joined to the workspace root.
pub fn resolve_path(raw: Option<&str>, workspace_root: &Path) -> PathBuf {
    match raw.map(str::trim).filter(|s| !s.is_empty()) {
        None => workspace_root.join(DEFAULT_CERT_PATH),
        Some(p) => {
            let p = Path::new(p);
            if p.is_absolute() {
                p.to_path_buf()
            } else {
                workspace_root.join(p)
            }
        }
    }
}

/// Decodes a PEM file holding exactly one `CERTIFICATE` block into its DER bytes.
///
/// Strict on purpose: ASCII only, nothing before or after the block except one trailing
/// newline, no carriage returns, body lines of 1 to 64 base64 characters.
pub fn pem_to_der(pem: &str) -> Result<Vec<u8>, String> {
    if !pem.is_ascii() {
        return Err("the certificate file is not ASCII; it must be a PEM file".to_string());
    }
    if pem.contains('\r') {
        return Err(
            "the certificate file has carriage returns; convert it to LF line endings".to_string(),
        );
    }
    let text = pem.strip_suffix('\n').unwrap_or(pem);
    if text.is_empty() {
        return Err("the certificate file is empty; it must hold one PEM certificate".to_string());
    }
    let lines: Vec<&str> = text.split('\n').collect();
    if lines.first() != Some(&BEGIN) {
        return Err(
            "the certificate file must start with a \"BEGIN CERTIFICATE\" line and have nothing before it".to_string(),
        );
    }
    if lines.len() < 3 || lines.last() != Some(&END) {
        return Err(
            "the certificate file must end with an \"END CERTIFICATE\" line and have nothing after it".to_string(),
        );
    }
    let mut body = String::new();
    for line in &lines[1..lines.len() - 1] {
        if line.contains("-----") {
            return Err(
                "the certificate file must hold exactly one certificate; remove the extra PEM block".to_string(),
            );
        }
        if line.is_empty() || line.len() > 64 {
            return Err(
                "the certificate file has an empty or over-long base64 line; re-export it as PEM"
                    .to_string(),
            );
        }
        body.push_str(line);
    }
    base64_decode(&body)
}

fn base64_value(c: u8) -> Option<u32> {
    match c {
        b'A'..=b'Z' => Some(u32::from(c - b'A')),
        b'a'..=b'z' => Some(u32::from(c - b'a') + 26),
        b'0'..=b'9' => Some(u32::from(c - b'0') + 52),
        b'+' => Some(62),
        b'/' => Some(63),
        _ => None,
    }
}

/// Strict standard base64: length a multiple of 4, padding only at the end, zero trailing bits.
fn base64_decode(s: &str) -> Result<Vec<u8>, String> {
    let bad = || "the certificate body is not valid base64; re-export it as PEM".to_string();
    let bytes = s.as_bytes();
    if bytes.is_empty() || !bytes.len().is_multiple_of(4) {
        return Err(bad());
    }
    let mut out = Vec::with_capacity(bytes.len() / 4 * 3);
    let chunks = bytes.len() / 4;
    for (i, chunk) in bytes.chunks(4).enumerate() {
        let last = i + 1 == chunks;
        let pad = chunk.iter().rev().take_while(|&&c| c == b'=').count();
        if pad > 2 || (pad > 0 && !last) {
            return Err(bad());
        }
        let mut acc: u32 = 0;
        for &c in &chunk[..4 - pad] {
            acc = (acc << 6) | base64_value(c).ok_or_else(bad)?;
        }
        acc <<= 6 * pad as u32;
        let triple = acc.to_be_bytes();
        let n = 3 - pad;
        if triple[1 + n..4].iter().any(|&b| b != 0) {
            return Err(bad());
        }
        out.extend_from_slice(&triple[1..1 + n]);
    }
    Ok(out)
}

/// True when a URL or bare host names a reserved placeholder: `<label>.invalid` (RFC 6761).
///
/// Accepts `scheme://user@host:port/path?q#f` or a bare host; case-insensitive; one
/// trailing dot is ignored. A bare `invalid` has no label before it and is not a placeholder.
/// A backslash or inner whitespace is refused outright: URL parsers disagree on them (WHATWG
/// reads `\` as `/`), so `https://real.example\@a.invalid/` must not pass as a placeholder.
pub fn is_placeholder_host(url_or_host: &str) -> bool {
    let mut s = url_or_host.trim();
    if s.contains(|c: char| c == '\\' || c.is_whitespace()) {
        return false;
    }
    if let Some(i) = s.find("://") {
        if !s[..i].contains(['/', '?', '#']) {
            s = &s[i + 3..];
        }
    }
    let end = s.find(['/', '?', '#']).unwrap_or(s.len());
    let mut authority = &s[..end];
    if let Some(i) = authority.rfind('@') {
        authority = &authority[i + 1..];
    }
    let host = authority.split(':').next().unwrap_or("");
    let host = host.to_ascii_lowercase();
    let host = host.strip_suffix('.').unwrap_or(&host);
    match host.strip_suffix(".invalid") {
        Some(stem) => !stem.is_empty() && !stem.ends_with('.'),
        None => false,
    }
}

fn colon_hex(hash: &[u8; 32]) -> String {
    let parts: Vec<String> = hash.iter().map(|b| format!("{b:02X}")).collect();
    parts.join(":")
}

/// Decides whether a certificate may be embedded, from the SHA-256 of its DER.
///
/// The fleet root R1 is always accepted. The stand-in is accepted only when both the DDI
/// URL and the MQTT host are placeholders. Anything else is refused. Error messages never
/// repeat the host values.
pub fn classify(der_sha256: &[u8; 32], ddi_url: &str, mqtt_host: &str) -> Result<Anchor, String> {
    if der_sha256 == &FLEET_ROOT_R1_SHA256 {
        return Ok(Anchor::FleetRootR1);
    }
    if der_sha256 == &CHECK_ONLY_SHA256 {
        let ddi_ph = is_placeholder_host(ddi_url);
        let mqtt_ph = is_placeholder_host(mqtt_host);
        return match (ddi_ph, mqtt_ph) {
            (true, true) => Ok(Anchor::CheckOnlyStandIn),
            (false, true) => Err("the check-only stand-in certificate is for .invalid placeholder hosts only, but DDI_BASE_URL is a real host; point FLEET_ROOT_CERT at the fleet root R1".to_string()),
            (true, false) => Err("the check-only stand-in certificate is for .invalid placeholder hosts only, but FLEET_MQTT_HOST is a real host; point FLEET_ROOT_CERT at the fleet root R1".to_string()),
            (false, false) => Err("the check-only stand-in certificate is for .invalid placeholder hosts only, but DDI_BASE_URL and FLEET_MQTT_HOST are real hosts; point FLEET_ROOT_CERT at the fleet root R1".to_string()),
        };
    }
    Err(format!(
        "the certificate at FLEET_ROOT_CERT is not the fleet root R1 (SHA-256 {}); point FLEET_ROOT_CERT at the fleet root R1 PEM",
        colon_hex(der_sha256)
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    const STAND_IN_PEM: &str = include_str!("check-only-root.crt");
    const PH_URL: &str = "https://ddi.invalid/DEFAULT";
    const PH_HOST: &str = "mqtt.invalid";

    /// The pin must match the tracked stand-in file. Hashing needs a dependency these tests
    /// do not have, so `scripts/trust-anchor-tests.sh` passes openssl's fingerprint in.
    #[test]
    fn the_stand_in_pin_matches_the_file() {
        let expected = std::env::var("CHECK_ONLY_FINGERPRINT").expect(
            "CHECK_ONLY_FINGERPRINT is unset; run these tests via scripts/trust-anchor-tests.sh",
        );
        assert_eq!(colon_hex(&CHECK_ONLY_SHA256), expected.trim());
    }

    fn body(n: usize) -> String {
        "A".repeat(n)
    }

    #[test]
    fn stand_in_decodes_to_der() {
        let der = pem_to_der(STAND_IN_PEM).expect("stand-in decodes");
        assert_eq!(&der[..2], &[0x30, 0x82]);
        let declared = usize::from(der[2]) << 8 | usize::from(der[3]);
        assert_eq!(declared + 4, der.len());
    }

    #[test]
    fn pem_without_trailing_newline_is_fine() {
        let pem = STAND_IN_PEM.strip_suffix('\n').unwrap();
        assert_eq!(pem_to_der(pem), pem_to_der(STAND_IN_PEM));
    }

    #[test]
    fn pem_decodes_known_value() {
        let pem = format!("{BEGIN}\nAQID\n{END}\n");
        assert_eq!(pem_to_der(&pem).unwrap(), vec![1, 2, 3]);
        let pem = format!("{BEGIN}\nAQI=\n{END}\n");
        assert_eq!(pem_to_der(&pem).unwrap(), vec![1, 2]);
        let pem = format!("{BEGIN}\nAQ==\n{END}\n");
        assert_eq!(pem_to_der(&pem).unwrap(), vec![1]);
    }

    #[test]
    fn pem_accepts_64_char_lines() {
        let pem = format!("{BEGIN}\n{}\n{}\n{END}\n", body(64), body(8));
        assert_eq!(pem_to_der(&pem).unwrap().len(), 54);
    }

    #[test]
    fn pem_rejects_long_line() {
        let pem = format!("{BEGIN}\n{}\n{END}\n", body(68));
        assert!(pem_to_der(&pem).is_err());
    }

    #[test]
    fn pem_rejects_two_blocks() {
        let pem = format!("{STAND_IN_PEM}{STAND_IN_PEM}");
        assert!(pem_to_der(&pem).is_err());
        let pem = format!("{BEGIN}\nAQID\n{END}\n{BEGIN}\nAQID\n{END}\n");
        assert!(pem_to_der(&pem).is_err());
    }

    #[test]
    fn pem_rejects_text_around() {
        assert!(pem_to_der(&format!("Bag Attributes\n{STAND_IN_PEM}")).is_err());
        assert!(pem_to_der(&format!("{STAND_IN_PEM}trailing\n")).is_err());
        assert!(pem_to_der(&format!("{STAND_IN_PEM}\n")).is_err());
        assert!(pem_to_der(&format!("\n{STAND_IN_PEM}")).is_err());
    }

    #[test]
    fn pem_rejects_crlf() {
        assert!(pem_to_der(&STAND_IN_PEM.replace('\n', "\r\n")).is_err());
    }

    #[test]
    fn pem_rejects_bad_base64() {
        for bad in ["AQ!D", "AQI", "A===", "AQ=D", "AQ==AQID", "AR==", "AQJ="] {
            let pem = format!("{BEGIN}\n{bad}\n{END}\n");
            assert!(pem_to_der(&pem).is_err(), "{bad} must be refused");
        }
    }

    #[test]
    fn pem_rejects_wrong_label() {
        let pem = "-----BEGIN PRIVATE KEY-----\nAQID\n-----END PRIVATE KEY-----\n";
        assert!(pem_to_der(pem).is_err());
        let pem = format!("{BEGIN}\nAQID\n-----END PRIVATE KEY-----\n");
        assert!(pem_to_der(&pem).is_err());
    }

    #[test]
    fn pem_rejects_empty_and_non_ascii() {
        assert!(pem_to_der("").is_err());
        assert!(pem_to_der("\n").is_err());
        assert!(pem_to_der(&format!("{BEGIN}\n{END}\n")).is_err());
        assert!(pem_to_der(&format!("{BEGIN}\nAQ\u{e9}D\n{END}\n")).is_err());
    }

    #[test]
    fn placeholder_hosts() {
        for ok in [
            "https://ddi.invalid/DEFAULT",
            "https://DDI.INVALID.:9443/x",
            "mqtt.invalid",
            "https://user@a.invalid/",
            "a.b.invalid:8883",
            "https://a.invalid?x=1",
            "https://a.invalid#frag",
        ] {
            assert!(is_placeholder_host(ok), "{ok} is a placeholder");
        }
        for no in [
            "https://real.example/x.invalid",
            "invalid",
            ".invalid",
            "https://invalid/x",
            "https://ddi.example.com/DEFAULT",
            "mqtt.example.com",
            "https://a.invalid@real.example/",
            "https://a.invalid.example/",
            "https://real.example\\@a.invalid/",
            "https://real.example @a.invalid/",
            "",
        ] {
            assert!(!is_placeholder_host(no), "{no} is not a placeholder");
        }
    }

    #[test]
    fn classify_matrix() {
        let real_url = "https://ddi.example.com/DEFAULT";
        let real_host = "mqtt.example.com";
        let unknown = [0u8; 32];

        for (url, host) in [
            (PH_URL, PH_HOST),
            (real_url, real_host),
            (PH_URL, real_host),
        ] {
            assert_eq!(
                classify(&FLEET_ROOT_R1_SHA256, url, host),
                Ok(Anchor::FleetRootR1)
            );
        }
        assert_eq!(
            classify(&CHECK_ONLY_SHA256, PH_URL, PH_HOST),
            Ok(Anchor::CheckOnlyStandIn)
        );
        for (url, host) in [
            (real_url, PH_HOST),
            (PH_URL, real_host),
            (real_url, real_host),
        ] {
            let e = classify(&CHECK_ONLY_SHA256, url, host).unwrap_err();
            assert!(e.contains("FLEET_ROOT_CERT"));
            assert!(!e.contains("example.com"));
        }
        let e = classify(&unknown, PH_URL, PH_HOST).unwrap_err();
        assert!(e.contains(&"00:".repeat(31)));
        assert!(e.contains("FLEET_ROOT_CERT"));
    }

    #[test]
    fn pins_are_distinct() {
        assert_ne!(FLEET_ROOT_R1_SHA256, CHECK_ONLY_SHA256);
    }

    #[test]
    fn resolve_path_cases() {
        let root = Path::new("/work/repo");
        assert_eq!(
            resolve_path(None, root),
            PathBuf::from("/work/repo/certs/fleet-root-r1.crt")
        );
        assert_eq!(
            resolve_path(Some("  "), root),
            PathBuf::from("/work/repo/certs/fleet-root-r1.crt")
        );
        assert_eq!(
            resolve_path(Some(" a/b.crt "), root),
            PathBuf::from("/work/repo/a/b.crt")
        );
        assert_eq!(
            resolve_path(Some("/etc/r1.crt"), root),
            PathBuf::from("/etc/r1.crt")
        );
    }
}
