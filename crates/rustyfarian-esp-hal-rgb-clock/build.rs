//! Re-runs when the portal prefill variables change and rejects a malformed `MQTT_PORT`.
//! The values are baked by `option_env!` in `src/main.rs`; mirrors the root `build.rs`.
//! Rejects an invalid `CLOCK_HANDS` (`sharp` or `soft`).
//! Also resolves the firmware version (`FIRMWARE_VERSION_OVERRIDE`, else the package version)
//! with the root build's validation, so `just ddi-bundle` can stamp the image.
//! Also resolves the MQTT tick topic (`TICK_TOPIC_OVERRIDE`) with the root build's validation.
//!
//! Under the `fleet` feature only, it also emits `CLOCK_FLOOR_SECS` (the shared wall-clock
//! floor), validates `NTP_SERVER` and re-emits it trimmed, and parses `FLEET_MQTT_HOST` and
//! `FLEET_MQTT_PORT` with `clock_pure::parse_fleet_broker`. Without the feature none of
//! those variables is required; their `rerun-if-env-changed` lines are always printed.

// `clock_floor`, `clock_floor_build`, `trust_anchor` and `trust_anchor_build` are used only
// under `fleet`, so they would warn about dead code in the default build.
#[allow(dead_code)]
#[path = "../../build_support/clock_floor.rs"]
mod clock_floor;
#[allow(dead_code)]
#[path = "../../build_support/clock_floor_build.rs"]
mod clock_floor_build;
#[path = "../../build_support/firmware_version.rs"]
mod firmware_version;
#[path = "../../build_support/tick_topic.rs"]
mod tick_topic;
#[allow(dead_code)]
#[path = "../../build_support/trust_anchor.rs"]
mod trust_anchor;
#[allow(dead_code)]
#[path = "../../build_support/trust_anchor_build.rs"]
mod trust_anchor_build;

fn main() {
    for var in ["WIFI_SSID", "MQTT_HOST", "MQTT_PORT", "MQTT_USER"] {
        println!("cargo:rerun-if-env-changed={var}");
    }

    println!("cargo:rerun-if-changed=../../build_support/firmware_version.rs");
    println!("cargo:rerun-if-env-changed=FIRMWARE_VERSION_OVERRIDE");
    let override_raw = std::env::var("FIRMWARE_VERSION_OVERRIDE").ok();
    let package = std::env::var("CARGO_PKG_VERSION").expect("cargo sets CARGO_PKG_VERSION");
    let firmware_version = firmware_version::resolve(override_raw.as_deref(), &package)
        .unwrap_or_else(|e| panic!("{e}"));
    println!("cargo:rustc-env=FIRMWARE_VERSION={firmware_version}");

    println!("cargo:rerun-if-changed=../../build_support/tick_topic.rs");
    println!("cargo:rerun-if-env-changed=TICK_TOPIC_OVERRIDE");
    let raw = std::env::var("TICK_TOPIC_OVERRIDE").ok();
    let tick_topic = tick_topic::resolve(raw.as_deref()).unwrap_or_else(|e| panic!("{e}"));
    if tick_topic != tick_topic::DEFAULT_TICK_TOPIC {
        println!("cargo:warning=TICK_TOPIC_OVERRIDE in effect: this image subscribes to \"{tick_topic}\", not \"tick\" (OTA demo only)");
    }
    println!("cargo:rustc-env=TICK_TOPIC={tick_topic}");

    // Guard and use site agree: main.rs trims the same way and treats empty as the default.
    if let Some(port) = std::env::var("MQTT_PORT")
        .ok()
        .map(|p| p.trim_ascii().to_string())
        .filter(|p| !p.is_empty())
    {
        if port.parse::<u16>().is_err() {
            panic!("MQTT_PORT=\"{port}\" is not a valid port number (0-65535); fix it in .env");
        }
    }

    // Soft or sharp hands, baked by `option_env!` in main.rs. The firmware parses it with the
    // same `clock_pure::parse_hands`, so guard and use site cannot disagree.
    println!("cargo:rerun-if-env-changed=CLOCK_HANDS");
    if let Err(e) = clock_pure::parse_hands(std::env::var("CLOCK_HANDS").ok().as_deref()) {
        panic!("{e}; fix it in .env");
    }

    // The fleet image sets its wall clock from SNTP before any TLS connection, and dials the
    // fleet broker over mqtts. Its inputs are checked here only under the feature, so the
    // default image needs none of them. The checks mirror the root build's `ddi-lab` block.
    println!("cargo:rerun-if-env-changed=NTP_SERVER");
    println!("cargo:rerun-if-env-changed=FLEET_MQTT_HOST");
    println!("cargo:rerun-if-env-changed=FLEET_MQTT_PORT");
    println!("cargo:rerun-if-env-changed=DDI_BASE_URL");
    if std::env::var_os("CARGO_FEATURE_FLEET").is_some() {
        // The fleet image trusts the first SNTP answer from the floor on, so the 2024 fallback
        // would let a forged answer in; a build with no git history needs SOURCE_DATE_EPOCH.
        if clock_floor_build::emit("../../build_support") {
            panic!(
                "no SOURCE_DATE_EPOCH and no git history: the fleet image refuses the 2024-01-01 clock floor; set SOURCE_DATE_EPOCH (unix seconds of this build) and rebuild"
            );
        }

        // The trimmed value is re-emitted so the guard and the use site see the same string.
        let ntp_raw = std::env::var("NTP_SERVER").ok();
        let ntp_server =
            clock_floor::resolve_ntp_server(ntp_raw.as_deref()).unwrap_or_else(|e| panic!("{e}"));
        let Some(ntp_server) = ntp_server else {
            panic!(
                "NTP_SERVER is not set; the fleet image sets its wall clock from this SNTP server before any TLS connection and has no default: set it in .env and rebuild"
            );
        };
        println!("cargo:rustc-env=NTP_SERVER={ntp_server}");

        // The firmware parses the re-emitted values with the same `clock_pure::parse_fleet_broker`.
        let host = std::env::var("FLEET_MQTT_HOST").ok();
        let port = std::env::var("FLEET_MQTT_PORT").ok();
        let broker = clock_pure::parse_fleet_broker(host.as_deref(), port.as_deref())
            .unwrap_or_else(|e| panic!("{e}; set it in .env and rebuild"));
        println!("cargo:rustc-env=FLEET_MQTT_HOST={}", broker.host);
        println!("cargo:rustc-env=FLEET_MQTT_PORT={}", broker.port);

        // The DDI server the fleet image polls, with the tenant path. The trimmed value is
        // re-emitted so the guard and the use site see the same string; the value itself stays
        // out of the message. Only the scheme is checked here (a left-over `http://` is the
        // likely slip): the client never falls back, and the rest is checked at boot.
        let base_url = std::env::var("DDI_BASE_URL")
            .ok()
            .map(|u| u.trim().to_string())
            .filter(|u| !u.is_empty())
            .unwrap_or_else(|| {
                panic!(
                    "DDI_BASE_URL is not set; the fleet image polls the DDI server at this base URL (with the tenant path, e.g. https://host:9443/DEFAULT): set it in .env and rebuild"
                )
            });
        if !base_url.starts_with("https://") {
            panic!(
                "DDI_BASE_URL must start with https://: the fleet image talks TLS only and the DDI client refuses any other scheme at boot; fix it in .env"
            );
        }
        println!("cargo:rustc-env=DDI_BASE_URL={base_url}");

        // The one TLS trust anchor of the fleet image, `include_str!`ed by `src/main.rs`
        // from `$OUT_DIR`. The build pins its fingerprint, so a wrong file is refused here.
        println!("cargo:rerun-if-changed=../../build_support/trust_anchor.rs");
        println!("cargo:rerun-if-changed=../../build_support/trust_anchor_build.rs");
        println!("cargo:rerun-if-changed=../../build_support/check-only-root.crt");
        let manifest_dir =
            std::env::var("CARGO_MANIFEST_DIR").expect("cargo sets CARGO_MANIFEST_DIR");
        let workspace_root = std::path::Path::new(&manifest_dir).join("../..");
        trust_anchor_build::emit(&workspace_root, &base_url, broker.host);
    }
}
