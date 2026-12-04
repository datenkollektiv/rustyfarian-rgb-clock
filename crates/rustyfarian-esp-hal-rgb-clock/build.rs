//! Re-runs when the portal prefill variables change and rejects a malformed `MQTT_PORT`.
//! The values are baked by `option_env!` in `src/main.rs`; mirrors the root `build.rs`.
//! Rejects an invalid `CLOCK_HANDS` (`sharp` or `soft`).
//! Also resolves the MQTT tick topic (`TICK_TOPIC_OVERRIDE`) with the root build's validation.
//!
//! Under the `fleet` feature only, it also emits `CLOCK_FLOOR_SECS` (the shared wall-clock
//! floor), validates `NTP_SERVER` and re-emits it trimmed, and parses `FLEET_MQTT_HOST` and
//! `FLEET_MQTT_PORT` with `clock_pure::parse_fleet_broker`. Without the feature none of
//! those variables is required; their `rerun-if-env-changed` lines are always printed.

// `clock_floor` and `clock_floor_build` are used only under `fleet`, so they would warn
// about dead code in the default build.
#[allow(dead_code)]
#[path = "../../build_support/clock_floor.rs"]
mod clock_floor;
#[allow(dead_code)]
#[path = "../../build_support/clock_floor_build.rs"]
mod clock_floor_build;
#[path = "../../build_support/tick_topic.rs"]
mod tick_topic;

fn main() {
    for var in ["WIFI_SSID", "MQTT_HOST", "MQTT_PORT", "MQTT_USER"] {
        println!("cargo:rerun-if-env-changed={var}");
    }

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
    }
}
