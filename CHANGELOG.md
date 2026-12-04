# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/).
This project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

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

[Unreleased]: https://github.com/datenkollektiv/rustyfarian-rgb-clock/compare/v0.4.0...HEAD
[0.4.0]: https://github.com/datenkollektiv/rustyfarian-rgb-clock/compare/v0.3.0...v0.4.0
[0.3.0]: https://github.com/datenkollektiv/rustyfarian-rgb-clock/compare/v0.2.0...v0.3.0
[0.2.0]: https://github.com/datenkollektiv/rustyfarian-rgb-clock/compare/v0.1.0...v0.2.0
[0.1.0]: https://github.com/datenkollektiv/rustyfarian-rgb-clock/releases/tag/v0.1.0
