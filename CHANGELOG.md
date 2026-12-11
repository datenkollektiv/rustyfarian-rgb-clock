# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/).
This project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

## [0.5.0] - 2026-12-11

Wave: `2026-12b`

### Changed

- **Breaking:** the `ddi-lab` image talks to the DDI server over https only, with the fleet root R1 as its one trust anchor (ADR-010), supplied at build time through `FLEET_ROOT_CERT` (default: the git-ignored `certs/fleet-root-r1.crt`) and pinned by fingerprint in the build script; check, lint and CI builds use a tracked stand-in that the build accepts only with `*.invalid` hosts; `DDI_BASE_URL` must be `https://`, and an `http://` URL fails the build.
- The `ddi-lab` DDI client starts only once the wall clock has reached the build-time floor; a pending image whose clock is still unset at the 120 s health deadline rolls back, and SNTP restarts at link-up so the clock is set a few seconds after it.
- **Breaking:** the `ddi-lab` image takes the tick and the nudge over mqtts only, with the same trust anchor, from a broker compiled in (`FLEET_MQTT_HOST`, required, and `FLEET_MQTT_PORT`, default 8883; ADR-011); the broker host, port and client id stored by the portal are ignored.
- The `ddi-lab` image starts its MQTT session and the clock app only once the wall clock has reached the build-time floor, so the ring stays dark until then.
- **Breaking:** no NTP server is built in any more: `NTP_SERVER` is required for `ddi-lab` builds, as is `FLEET_MQTT_HOST`, and the default image starts SNTP only when `NTP_SERVER` is set.
- The firmware's TLS offer is TLS 1.2 with ECDHE-ECDSA on P-256 only, with certificate validity dates checked (`CONFIG_MBEDTLS_HAVE_TIME_DATE`).
- The esp-hal image no longer hangs: a panic or a provisioning store that cannot be opened resets the board after 3 s, and a task that cannot be spawned logs and resets instead of panicking.
- An esp-hal image that is pending verification after an OTA activation resets instead of waiting in the portal, on the no-PSK pulse or on an unusable MQTT config, so the bootloader rolls it back; it offers no BOOT window. An image flashed over USB behaves as before. On the `fleet` image the DDI client then marks a pending image valid after its health check, or rolls it back at the 120 s deadline.
- `just image-check-hal` also checks that the esp-hal image fits both OTA slots.
- **Breaking:** an esp-hal board provisioned by v0.4.0 refuses its stored settings after the USB flash of this release and resets every 3 s: network 0.10 keeps them in ESP-IDF's NVS format and does not migrate the old record. Run `just erase-nvs` once, then provision again over the portal; the portal PSK stays. The ESP-IDF clock is not affected.

### Added

- `just trust-anchor-tests` (part of `just verify`): host tests for the trust-anchor pin both build scripts enforce; `just trust-anchor-check [file]` cross-checks a copy of the fleet root R1 with openssl.
- The esp-hal `fleet` image for the ESP32-C3 (`just build-hal-fleet`, `flash-hal-fleet`, `check-hal-fleet`, `clippy-hal-fleet` and `verify-hal-fleet`): mqtts to a broker compiled in from `FLEET_MQTT_HOST` and `FLEET_MQTT_PORT`, with the fleet root R1, SNTP with the build-time floor from `NTP_SERVER`, firmware updates through the upstream esp-hal DDI client with the health policy, and a nudge on the device's topic that wakes the DDI client for an early poll (ADR-011); opt-in, the default esp-hal image is unchanged, and the build needs CMake and clang.
- The esp-hal build takes `FIRMWARE_VERSION_OVERRIDE` like the ESP-IDF build: the boot line, the portal and the app descriptor report it.
- `just ddi-bundle hal_c3_rgb_clock <version>` writes the fleet bundle of the esp-hal fleet image, with the tier in the bundle name.
- `just erase-nvs`: erases only the `nvs` partition (stored settings and OTA records) and keeps the portal PSK and the apps; `just erase-nvs-tests` (part of `just verify`) covers its port and table guards.
- `just hal-flash-tests` (part of `just verify`): hardware-free tests for the rollback bootloader guard of the esp-hal fleet flash paths.
- `just firmware-version-tests` (part of `just verify`): host tests for the version override both build scripts share.

### Fixed

- The esp-hal fleet image is marked valid only after it has drawn a tick within the last 10 s, as on the ESP-IDF tier; a pending image that connects but never shows the time rolls back at the 120 s health deadline. Both tiers share the window as `clock_pure::HEALTH_TICK_WINDOW_MS`.
- The esp-hal clock app's ring reports the result of the LED driver write instead of queuing the frame for another task, so a failed write is never counted as a rendered tick and a fleet image whose writes all fail is not marked valid.
- `just flash-hal-fleet`, `save-image-hal-fleet` and `bench-flash-hal-fleet` refuse a bootloader built without rollback, or none at all, as the ESP-IDF flash path does; before, `flash-hal-fleet` fell back to espflash's bundled bootloader, which cannot roll back an update.

## [0.4.0] - 2026-12-04

Wave: `2026-12`

### Added

- Opt-in soft hands (`CLOCK_HANDS=soft`), BOOT-button portal re-entry on the ESP-IDF clock, and SNTP with a build-time wall-clock floor (`NTP_SERVER`).
- The `ddi-lab` feature with `just build-lab`, `flash-lab` and `ddi-bundle`: the upstream DDI client for lab boards, never a release image (ADR-007).
- Tooling: `just write-portal-psk`, `write-partition-table`, `save-image` and `wave`, and rustyfarian-bench checks in `bench/` (ADR-009), whose unattended `boot` check passed on the remote ESP32-C6 and ESP32-C3 on 2026-12-04.

### Changed

- **Breaking:** the SoftAP portal is WPA2-PSK with a per-device PSK instead of an open AP (ADR-008); a clock without a PSK opens no AP, and existing clocks need `just write-partition-table` once on ESP-IDF, then `just write-portal-psk`.
- **Breaking:** the firmware builds on wave `2026-12`: ESP-IDF `v6.1` with `--cfg espidf_picolibc`, `esp-idf-hal` `0.48`, `esp-idf-svc` `0.54`, `esp-hal` `=1.2.3`, the network crates `0.9` and the ws2812 crates `0.10`, with `Cargo.lock` and `.cargo/config.toml` committed.
- The device id is `rgb-clock-<mac4>` on both tiers and always the MQTT client id, and the just recipes follow the family contract (host-only `verify`, `verify-fw`, `run-hal`, `act job`, `setup`).

### Removed

- **Breaking:** MQTT OTA command intake: no `ota/command` or `ota/status`, and no MQTT message installs or rolls back an image (ADR-007).
- The `ota-*` just recipes and scripts, and the `.env` keys `OTA_*` and `MQTT_CLIENT_ID`.
- Boards that run an MQTT OTA image move to the DDI image by serial flash, `just erase-flash` and re-provisioning.

## [0.3.0] - 2026-11-12

### Added

- OTA over MQTT with an A/B partition layout, a rollback bootloader, a health policy and rollback reports (`docs/features/archive/ota-mvp-v1.md`).
- SoftAP captive-portal provisioning instead of `.env`-baked credentials, and a bare-metal `esp-hal` clock for the ESP32-C3 that shares one clock app with the ESP-IDF tier (ADR-006).
- Flash safety and host checks: `just flash-baseline`, `partition-check`, `image-check`, `flash-image-tests` and a `build-c3` CI job.

### Validated

- 2026-09-27: both chip arms on hardware, the ESP32-C6 ring on GPIO 18 and an ESP32-C3 strip on GPIO 4.
- 2026-09-27: the A/B OTA baseline and the September 2026 dependency wave on an ESP32-C6-DevKitC-1.

### Changed

- The ws2812 crates move to `0.9.0` and the network crates to `0.7.0` from crates.io on both tiers, with `esp-idf-hal` `0.47`, `esp-idf-svc` `0.53` and nightly `nightly-2026-01-26`.
- The WS2812 ring DIN moved from GPIO 10 to the rustyfarian standard pins: ESP32-C3 GPIO 4, ESP32-C6 GPIO 18, with no GPIO 10 fallback.
- The flash scripts require exactly one serial port and check the chip with `espflash board-info` before writing.

### Fixed

- `CONFIG_ESP_MAIN_TASK_STACK_SIZE` raised from 8000 to 16384, which ends the `Stack protection fault` after the portal commits.
- The portal's OTA URL field no longer needs a placeholder, and the esp-hal clock no longer cuts off its last log line before the provisioning reset (bug 004).
- Shell fixes in `scripts/build.sh`, `scripts/chip-env.sh` and `just monitor` for bash older than 4.4.

### Security

- Fresh dependency resolution clears RUSTSEC-2026-0204 (`crossbeam-epoch`) and the unsound-advisory warnings on `anyhow` and `rand`.

## [0.2.0] - 2026-05-12

### Added

- Expanded `clock-pure` host test suite: color blending, edge cases, and hand-mapping boundary values.
- CI pipeline split into separate jobs with a `cargo-deny` dependency audit.

### Changed

- Cross-repo dependencies pinned to release tags (ws2812 v0.5.0, network v0.2.1), with `esp-idf-hal` `0.46` and the `MqttBuilder` lifecycle-callback API.
- Stabilised Wokwi simulation harness: merged binary with bootloader, UART console, and Tx/Rx wiring.
- Renamed pure crate `clock-core` → `clock-pure` for consistency with the workspace `*-pure` convention.

### Removed

- Unused `experimental` Cargo feature gate (`esp-idf-svc/experimental`); no runtime behavior changed.

## [0.1.0] - 2026-02-13

### Added

- ESP32-C6 firmware that receives time over MQTT (`tick` topic) and shows hour, minute and second hands on 12 WS2812 LEDs, with a rainbow until the first tick.
- `clock-pure` crate: pure Rust, `no_std`-compatible mapping of hour, minute and second values to 12-LED clock positions.
- Wokwi simulation, a GitHub Actions CI workflow and a `justfile` with the standard recipes.

[Unreleased]: https://github.com/datenkollektiv/rustyfarian-rgb-clock/compare/v0.5.0...HEAD
[0.5.0]: https://github.com/datenkollektiv/rustyfarian-rgb-clock/compare/v0.4.0...v0.5.0
[0.4.0]: https://github.com/datenkollektiv/rustyfarian-rgb-clock/compare/v0.3.0...v0.4.0
[0.3.0]: https://github.com/datenkollektiv/rustyfarian-rgb-clock/compare/v0.2.0...v0.3.0
[0.2.0]: https://github.com/datenkollektiv/rustyfarian-rgb-clock/compare/v0.1.0...v0.2.0
[0.1.0]: https://github.com/datenkollektiv/rustyfarian-rgb-clock/releases/tag/v0.1.0
