//! Reads the build-time trust anchor (the fleet root R1), checks it and stages it for `include_str!`.
//!
//! Included by both build scripts via `#[path]`, next to `trust_anchor.rs`, which the
//! including crate root must declare as `mod trust_anchor;`. The decision logic lives in
//! `trust_anchor.rs` and is unit-tested by `just trust-anchor-tests`; this file only reads
//! the environment and the file system, so it is not host-tested.

use crate::trust_anchor;
use sha2::{Digest, Sha256};
use std::path::Path;

/// Resolves, verifies and stages the certificate as `$OUT_DIR/fleet-root.crt`.
///
/// The path is `FLEET_ROOT_CERT`, else `<workspace_root>/certs/fleet-root-r1.crt`. The
/// DER SHA-256 must match a pin (see `trust_anchor::classify`); the PEM bytes are copied
/// unchanged, so the firmware embeds exactly what was checked.
pub fn emit(workspace_root: &Path, ddi_url: &str, mqtt_host: &str) {
    println!("cargo:rerun-if-env-changed=FLEET_ROOT_CERT");
    let raw = std::env::var("FLEET_ROOT_CERT").ok();
    let path = trust_anchor::resolve_path(raw.as_deref(), workspace_root);
    // Both the given path and its target: re-pointing a symlink must rerun the check too.
    println!("cargo:rerun-if-changed={}", path.display());
    if let Ok(target) = path.canonicalize() {
        if target != path {
            println!("cargo:rerun-if-changed={}", target.display());
        }
    }

    let bytes = std::fs::read(&path).unwrap_or_else(|e| {
        panic!(
            "cannot read the fleet root certificate ({e}); set FLEET_ROOT_CERT to the fleet root R1 PEM file, or place it at {}",
            workspace_root.join(trust_anchor::DEFAULT_CERT_PATH).display()
        )
    });
    let pem = String::from_utf8(bytes).unwrap_or_else(|_| {
        panic!(
            "the file at FLEET_ROOT_CERT is not ASCII; point FLEET_ROOT_CERT at the fleet root R1 PEM file"
        )
    });
    let der = trust_anchor::pem_to_der(&pem).unwrap_or_else(|e| panic!("FLEET_ROOT_CERT: {e}"));
    let hash: [u8; 32] = Sha256::digest(&der).into();
    let anchor =
        trust_anchor::classify(&hash, ddi_url, mqtt_host).unwrap_or_else(|e| panic!("{e}"));
    if anchor == trust_anchor::Anchor::CheckOnlyStandIn {
        println!(
            "cargo:warning=trust anchor is the check-only stand-in: this image can type-check but must never be flashed; set FLEET_ROOT_CERT to the fleet root R1 for a real build"
        );
    }

    let out_dir = std::env::var("OUT_DIR").expect("cargo sets OUT_DIR");
    std::fs::write(Path::new(&out_dir).join("fleet-root.crt"), pem.as_bytes())
        .unwrap_or_else(|e| panic!("cannot stage the certificate in OUT_DIR: {e}"));
}
