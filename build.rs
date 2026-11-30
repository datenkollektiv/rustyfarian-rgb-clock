#[path = "build_support/clock_floor.rs"]
mod clock_floor;
#[path = "build_support/tick_topic.rs"]
mod tick_topic;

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
    println!("cargo:rerun-if-env-changed=FIRMWARE_VERSION_OVERRIDE");
    let firmware_version = match std::env::var("FIRMWARE_VERSION_OVERRIDE")
        .ok()
        .map(|v| v.trim().to_string())
        .filter(|v| !v.is_empty())
    {
        Some(v) => {
            // Each part must fit the `u16` fields of the network crate's `Version`,
            // or every device would reject the manifest as `manifest_invalid`.
            let semver =
                v.split('.').count() == 3 && v.split('.').all(|part| part.parse::<u16>().is_ok());
            if !semver {
                panic!(
                    "FIRMWARE_VERSION_OVERRIDE=\"{v}\" is not MAJOR.MINOR.PATCH with parts below 65536"
                );
            }
            v
        }
        None => std::env::var("CARGO_PKG_VERSION").expect("cargo sets CARGO_PKG_VERSION"),
    };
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

    // The wall-clock floor: a clock below it is treated as unset, so TLS never trusts a
    // time that predates this build. `SOURCE_DATE_EPOCH` (release bundles set it), else the
    // HEAD commit time, else a fixed fallback with a warning. Resolution lives in
    // `build_support/clock_floor.rs` so `just clock-floor-tests` can unit-test it.
    println!("cargo:rerun-if-changed=build_support/clock_floor.rs");
    println!("cargo:rerun-if-env-changed=SOURCE_DATE_EPOCH");
    let git_path = |args: &[&str]| {
        std::process::Command::new("git")
            .args(args)
            .output()
            .ok()
            .filter(|o| o.status.success())
            .and_then(|o| String::from_utf8(o.stdout).ok())
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
    };
    let head_ref = git_path(&["symbolic-ref", "-q", "HEAD"]);
    let mut watched = vec![git_path(&["rev-parse", "--git-path", "HEAD"])];
    if let Some(r) = &head_ref {
        watched.push(git_path(&["rev-parse", "--git-path", r]));
    }
    for p in watched.into_iter().flatten() {
        if std::path::Path::new(&p).exists() {
            println!("cargo:rerun-if-changed={p}");
        }
    }
    let source_date_epoch = std::env::var("SOURCE_DATE_EPOCH").ok();
    let commit_time = std::process::Command::new("git")
        .args(["log", "-1", "--format=%ct", "HEAD"])
        .output()
        .ok()
        .filter(|o| o.status.success())
        .and_then(|o| String::from_utf8(o.stdout).ok());
    let now_secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    let floor = clock_floor::resolve(
        source_date_epoch.as_deref(),
        commit_time.as_deref(),
        now_secs,
    )
    .unwrap_or_else(|e| panic!("{e}"));
    if floor.used_fallback {
        println!(
            "cargo:warning=no SOURCE_DATE_EPOCH and no commit time: the clock floor falls back to 2024-01-01; set SOURCE_DATE_EPOCH for a release image"
        );
    }
    println!("cargo:rustc-env=CLOCK_FLOOR_SECS={}", floor.secs);

    // The SNTP server, baked by `env!` in main.rs. The trimmed value is re-emitted so the
    // guard and the use site see the same string.
    println!("cargo:rerun-if-env-changed=NTP_SERVER");
    let ntp_raw = std::env::var("NTP_SERVER").ok();
    let ntp_server =
        clock_floor::resolve_ntp_server(ntp_raw.as_deref()).unwrap_or_else(|e| panic!("{e}"));
    println!("cargo:rustc-env=NTP_SERVER={ntp_server}");

    // The DDI server the lab image polls, baked by `env!` in `src/ota/mod.rs`. Required
    // only for `ddi-lab`, so the default build needs no `.env` entry. The trimmed value is
    // re-emitted so the guard and the use site see the same string.
    println!("cargo:rerun-if-env-changed=DDI_BASE_URL");
    if std::env::var_os("CARGO_FEATURE_DDI_LAB").is_some() {
        let base_url = std::env::var("DDI_BASE_URL")
            .ok()
            .map(|u| u.trim().to_string())
            .filter(|u| !u.is_empty())
            .unwrap_or_else(|| {
                panic!(
                    "DDI_BASE_URL is not set; the ddi-lab image polls the DDI server at this base URL (with the tenant path, e.g. http://host:8080/DEFAULT): set it in .env and rebuild"
                )
            });
        // The value itself stays out of the message. Everything else about the URL is
        // checked by the client at boot; the scheme is checked here because `https://`
        // is the likely slip and would otherwise ship in a bundle that refuses to start.
        if !base_url.starts_with("http://") {
            panic!(
                "DDI_BASE_URL must start with http://: the ddi-lab image has no TLS yet and the DDI client refuses any other scheme at boot; fix it in .env"
            );
        }
        println!("cargo:rustc-env=DDI_BASE_URL={base_url}");
    }

    // Soft or sharp hands, baked by `option_env!` in main.rs. The firmware parses it with the
    // same `clock_pure::parse_hands`, so guard and use site cannot disagree.
    println!("cargo:rerun-if-env-changed=CLOCK_HANDS");
    if let Err(e) = clock_pure::parse_hands(std::env::var("CLOCK_HANDS").ok().as_deref()) {
        panic!("{e}; fix it in .env");
    }

    embuild::espidf::sysenv::output();
}
