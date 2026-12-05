#[path = "build_support/clock_floor.rs"]
mod clock_floor;
#[path = "build_support/clock_floor_build.rs"]
mod clock_floor_build;
#[path = "build_support/firmware_version.rs"]
mod firmware_version;
#[path = "build_support/tick_topic.rs"]
mod tick_topic;
#[path = "build_support/trust_anchor.rs"]
mod trust_anchor;
#[path = "build_support/trust_anchor_build.rs"]
mod trust_anchor_build;

fn main() {
    // Re-run only if the chip target changes.
    println!("cargo:rerun-if-env-changed=MCU");

    // Emit a cfg flag so main.rs can select chip-specific GPIO assignments with #[cfg(mcu = "...")]
    println!("cargo:rustc-check-cfg=cfg(mcu, values(\"esp32c3\", \"esp32c6\"))");
    let mcu = std::env::var("MCU").unwrap_or_else(|_| "esp32c6".to_string());
    println!("cargo:rustc-cfg=mcu=\"{mcu}\"");

    // Wi-Fi and MQTT credentials are no longer baked into the firmware — they are
    // provisioned at runtime via the SoftAP captive portal and stored in NVS.
    // See docs/features/archive/wifi-softap-provisioning-v1.md.
    //
    // The optional, non-secret portal prefill values (read via `option_env!` in
    // main.rs) are baked at compile time, so rebuild when they change in `.env`.
    for var in ["WIFI_SSID", "MQTT_HOST", "MQTT_PORT", "MQTT_USER"] {
        println!("cargo:rerun-if-env-changed={var}");
    }

    // Fail fast on a typo'd port rather than baking an invalid form default: a
    // set-but-unparseable MQTT_PORT (e.g. "abc") can never be a valid port.
    // Empty/unset is fine — main.rs falls back to the built-in default.
    if let Some(port) = std::env::var("MQTT_PORT")
        .ok()
        .map(|p| p.trim().to_string())
        .filter(|p| !p.is_empty())
    {
        if port.parse::<u16>().is_err() {
            panic!("MQTT_PORT=\"{port}\" is not a valid port number (0-65535); fix it in .env");
        }
    }

    // The version the firmware reports and compares DDI offers against. Normally
    // the package version; `just ddi-bundle` overrides it so a bundle really
    // carries the version the server advertises. A deployment that promises a
    // version the image does not report is refused at the next boot by the
    // runtime's boot reconciliation, so a server-only override would only ever
    // roll itself back.
    // Validation lives in `build_support/firmware_version.rs`, shared with the esp-hal build
    // script and unit-tested by `just firmware-version-tests`.
    println!("cargo:rerun-if-changed=build_support/firmware_version.rs");
    println!("cargo:rerun-if-env-changed=FIRMWARE_VERSION_OVERRIDE");
    let override_raw = std::env::var("FIRMWARE_VERSION_OVERRIDE").ok();
    let package = std::env::var("CARGO_PKG_VERSION").expect("cargo sets CARGO_PKG_VERSION");
    let firmware_version = firmware_version::resolve(override_raw.as_deref(), &package)
        .unwrap_or_else(|e| panic!("{e}"));
    println!("cargo:rustc-env=FIRMWARE_VERSION={firmware_version}");

    // The MQTT topic the clock takes its time from. Normally `tick`; demo-only
    // `TICK_TOPIC_OVERRIDE=X just build-lab` points a lab image at a topic nobody
    // publishes, so the release health check genuinely never sees a fresh tick
    // and the 120 s deadline rollback runs while the shared publisher keeps going.
    // Validation lives in `build_support/tick_topic.rs` so `just tick-topic-tests`
    // can unit-test it on the host.
    println!("cargo:rerun-if-changed=build_support/tick_topic.rs");
    println!("cargo:rerun-if-env-changed=TICK_TOPIC_OVERRIDE");
    let raw = std::env::var("TICK_TOPIC_OVERRIDE").ok();
    let tick_topic = tick_topic::resolve(raw.as_deref()).unwrap_or_else(|e| panic!("{e}"));
    if tick_topic != tick_topic::DEFAULT_TICK_TOPIC {
        println!("cargo:warning=TICK_TOPIC_OVERRIDE in effect: this image subscribes to \"{tick_topic}\", not \"tick\" (OTA demo only)");
    }
    println!("cargo:rustc-env=TICK_TOPIC={tick_topic}");

    // The wall-clock floor, shared with the esp-hal build script. Reading and emitting it
    // lives in `build_support/clock_floor_build.rs`; the decision logic in
    // `build_support/clock_floor.rs` is unit-tested by `just clock-floor-tests`.
    clock_floor_build::emit("build_support");

    // The SNTP server, baked by `env!` in main.rs. The trimmed value is re-emitted so the
    // guard and the use site see the same string. No server is built in: without one the
    // default image starts no SNTP (its time is the MQTT tick), and a lab build is refused,
    // because its TLS clients wait for the wall clock.
    println!("cargo:rerun-if-env-changed=NTP_SERVER");
    let ntp_raw = std::env::var("NTP_SERVER").ok();
    let ntp_server =
        clock_floor::resolve_ntp_server(ntp_raw.as_deref()).unwrap_or_else(|e| panic!("{e}"));
    if ntp_server.is_none() && std::env::var_os("CARGO_FEATURE_DDI_LAB").is_some() {
        panic!(
            "NTP_SERVER is not set; the ddi-lab image sets its wall clock from this SNTP server before any TLS connection and has no default: set it in .env and rebuild"
        );
    }
    println!(
        "cargo:rustc-env=NTP_SERVER={}",
        ntp_server.as_deref().unwrap_or("")
    );

    // `src/ota/mod.rs` refuses a lab build without certificate validity dates. The cfg comes
    // from esp-idf-sys (`embuild::espidf::sysenv::output` below), which declares to rustc
    // only the options that are set, so name these for `unexpected_cfgs`.
    println!("cargo:rustc-check-cfg=cfg(esp_idf_mbedtls_have_time_date)");
    println!("cargo:rustc-check-cfg=cfg(esp_idf_esp_tls_skip_server_cert_verify)");
    println!("cargo:rustc-check-cfg=cfg(esp_idf_mqtt_transport_ssl)");

    // The DDI server the lab image polls, baked by `env!` in `src/ota/mod.rs`. Required
    // only for `ddi-lab`, so the default build needs no `.env` entry. The trimmed value is
    // re-emitted so the guard and the use site see the same string.
    println!("cargo:rerun-if-env-changed=DDI_BASE_URL");
    let mut ddi_base_url = String::new();
    if std::env::var_os("CARGO_FEATURE_DDI_LAB").is_some() {
        let base_url = std::env::var("DDI_BASE_URL")
            .ok()
            .map(|u| u.trim().to_string())
            .filter(|u| !u.is_empty())
            .unwrap_or_else(|| {
                panic!(
                    "DDI_BASE_URL is not set; the ddi-lab image polls the DDI server at this base URL (with the tenant path, e.g. https://host:9443/DEFAULT): set it in .env and rebuild"
                )
            });
        // The value itself stays out of the message. Everything else about the URL is
        // checked by the client at boot; the scheme is checked here because a left-over
        // `http://` is the likely slip and would otherwise ship in a bundle that refuses
        // to start: the image is https-only and the client never falls back.
        if !base_url.starts_with("https://") {
            panic!(
                "DDI_BASE_URL must start with https://: the ddi-lab image talks TLS only and the DDI client refuses any other scheme at boot; fix it in .env"
            );
        }
        println!("cargo:rustc-env=DDI_BASE_URL={base_url}");
        ddi_base_url = base_url;
    }

    // The broker the lab image dials over mqtts, baked by `env!` in `src/ota/mod.rs`; the
    // broker stored by the portal is ignored there. Separate from the `MQTT_HOST` and
    // `MQTT_PORT` portal prefills on purpose: a plain broker from `.env` must never reach a
    // fleet image. The firmware parses the re-emitted values with the same
    // `clock_pure::parse_fleet_broker`, so guard and use site cannot disagree.
    println!("cargo:rerun-if-env-changed=FLEET_MQTT_HOST");
    println!("cargo:rerun-if-env-changed=FLEET_MQTT_PORT");
    if std::env::var_os("CARGO_FEATURE_DDI_LAB").is_some() {
        let host = std::env::var("FLEET_MQTT_HOST").ok();
        let port = std::env::var("FLEET_MQTT_PORT").ok();
        let broker = clock_pure::parse_fleet_broker(host.as_deref(), port.as_deref())
            .unwrap_or_else(|e| panic!("{e}; set it in .env and rebuild"));
        println!("cargo:rustc-env=FLEET_MQTT_HOST={}", broker.host);
        println!("cargo:rustc-env=FLEET_MQTT_PORT={}", broker.port);

        // The one TLS trust anchor of the lab image, `include_str!`ed by `src/ota/mod.rs`
        // from `$OUT_DIR`. The build pins its fingerprint, so a wrong file is refused here.
        // Reading and checking lives in `build_support/trust_anchor_build.rs`; the decision
        // logic in `build_support/trust_anchor.rs` is unit-tested by `just trust-anchor-tests`.
        println!("cargo:rerun-if-changed=build_support/trust_anchor.rs");
        println!("cargo:rerun-if-changed=build_support/trust_anchor_build.rs");
        println!("cargo:rerun-if-changed=build_support/check-only-root.crt");
        let manifest_dir =
            std::env::var("CARGO_MANIFEST_DIR").expect("cargo sets CARGO_MANIFEST_DIR");
        trust_anchor_build::emit(
            std::path::Path::new(&manifest_dir),
            &ddi_base_url,
            broker.host,
        );
    }

    // Soft or sharp hands, baked by `option_env!` in main.rs. The firmware parses it with the
    // same `clock_pure::parse_hands`, so guard and use site cannot disagree.
    println!("cargo:rerun-if-env-changed=CLOCK_HANDS");
    if let Err(e) = clock_pure::parse_hands(std::env::var("CLOCK_HANDS").ok().as_deref()) {
        panic!("{e}; fix it in .env");
    }

    embuild::espidf::sysenv::output();
}
