# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/).
This project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

## [0.4.0] - 2026-12-04

Wave: `2026-12`

### Added

- Opt-in soft hands: `CLOCK_HANDS=soft` in `.env` spreads each hand over its two adjacent LEDs; sharp stays the default (`clock-pure` `RenderMode`, `render_time_mode`, `parse_hands`).
- DDI client for lab boards: the `ddi-lab` feature compiles the upstream DDI client (`ota-ddi`, `ota-ddi-insecure-http`) into the firmware; a `ddi-lab` image is for lab boards only and is never a release image (ADR-007).
- `ddi-lab` builds need `DDI_BASE_URL` at build time, and their portal requires a `ddi_token` field (32 to 64 lowercase hex characters, one per device).
- The `unhealthy` demo feature now implies `ddi-lab`.
- A `ddi-lab` image that is pending verification and would need the portal rolls back to the previous image instead of waiting there.
- A `ddi-lab` image counts a tick as healthy only when the ring write succeeded.
- BOOT-button portal re-entry on the ESP-IDF clock (upstream `WifiMqttBoot::load_with_reentry`): a press within 2 s of boot reopens the portal and keeps the stored record, a 3 s hold erases it first; a pending `ddi-lab` image rolls back before either, keeping the record, and one whose slot state cannot be read skips the erase.
- The esp-hal clock accepts a broker DNS name as well as an IPv4 literal; upstream network 0.8.0 resolves it on every connect.
- just: `build-lab`, `flash-lab` and `ddi-bundle` (writes `tmp/ddi-bundle/<example>-v<version>.bin` with `.sha256`, `.version` and `.chip` sidecars).
- just: `save-image example image` writes the merged whole-flash image (IDF bootloader at 0x0, partition table, app) without touching a board, and refuses a path git would track.
- just: `bench-flash part example` saves the image to `tmp/bench/` and flashes it onto a rustyfarian-bench part through the bench checkout's `pi-flash`, without SSH.
- just: `bench`, `bench-list`, `bench-detect`, `bench-submit`, `bench-boards` and `secrets-edit` run the `boot` checks in `bench/` through rustyfarian-bench v0.9.0, on an attached board or the remote bench host (ADR-009).
- bench: the unattended `boot` check passed on the remote bench for `idf_c6_rgb_clock` (ESP32-C6) and `idf_c3_rgb_clock` (ESP32-C3 SuperMini) on 2026-12-04; unattended, so not a full pass.
- `scripts/chip-env.sh` sets `FLASH_SIZE` (`4mb` for both targets), which `save-image` needs because it cannot read the size from a chip.
- Per-device portal PSK (ADR-008): a random 24-character WPA2 password per clock, stored in a `portal_psk` partition after `ota_1` and validated by `clock-pure`'s `portal_psk` module.
- just: `write-portal-psk [idf|hal]` writes the PSK over USB and keeps the previous one on file until the board's read-back confirms the new record, and `write-partition-table` adds the `portal_psk` row to an existing table without touching NVS, refusing a table whose other rows differ in geometry or flags.
- SNTP on the ESP-IDF clock: one explicit server (`NTP_SERVER`, default `ntp.clusterhat.rustbox`, a hostname or IPv4 address, validated at build time) and a build-time wall-clock floor (`SOURCE_DATE_EPOCH`, else the HEAD commit time, else 2024-01-01); the firmware logs one info line per SNTP sync (the first after link-up, then hourly) saying whether the clock reached the floor. Nothing consumes the floor yet, because this image opens no TLS session; HTTPS for DDI and mqtts will connect only past it.
- `clock-pure` `is_wall_clock_set(now_secs, floor_secs)`.
- just: `clock-floor-tests` (part of `verify` and `ci-test`); `ddi-bundle` sets `SOURCE_DATE_EPOCH` from the HEAD commit time when unset.
- just: `wave` checks the requirements and pins against the declared wave (`RUSTYFARIAN_CI` names a rustyfarian-ci checkout); `ci-wave` is its CI job recipe.
- just: `wokwi-check-tests` (part of `verify` and `ci-test`) covers `scripts/wokwi-check.sh`, which fails the `wokwi` CI job on a failed scenario, a panic marker or a reboot in the serial log.

### Changed

- The Wokwi scenarios wait for the ADR-008 `No portal PSK` line and capture the red pulse; `wokwi/test-pulse-frames.yaml` replaces `wokwi/test-rainbow-frames.yaml`.
- The README describes the WPA2 portal with its per-device PSK and the no-PSK recovery path.
- ESP-IDF `v5.3.3` → `v6.1`, as in rustyfarian-ws2812, so the firmware builds on Ubuntu 26.04 hosts: its `esp-clang` no longer needs `libxml2.so.2`.
- ESP-IDF v6 moved esp-mqtt out of the IDF tree; `rustyfarian-esp-idf-network` 0.8.0 declares the managed `espressif/mqtt` component, so the firmware does not.
- `.cargo/config.toml` is now committed (was the `.cargo/config.toml.dist` template), and `just setup-cargo-config` is gone; it carries the ESP-IDF pin, so a fresh clone builds without a setup step.
- ESP-IDF v6.1 filled the C6 OTA slot to 99%, so the firmware now trims flash:
  - `sdkconfig.defaults` drops the MQTT SSL/WebSocket transports, the HTTPS client, the CA bundle, the TLS server and the DS peripheral.
  - `sdkconfig.defaults` drops 802.1X/OWE/SAE-PK/SoftAP-SAE Wi-Fi, SHA-512, PKCS#7 and unused mbedTLS curves.
  - std is built without its `backtrace` feature.
- The C6 image is 88% of the slot (199 KiB headroom).
- `sdkconfig.defaults` pins `CONFIG_ESPTOOLPY_FLASHSIZE_2MB=y`, because the flash size selects the C6 MMU page size that bootloaders already in the field were built with.
- CI firmware jobs run on `ubuntu-latest` again and install `libclang-21-dev` with a pinned `LIBCLANG_PATH`, because bindgen no longer gets `libclang` from `esp-clang`.
- just: `verify` is now a read-only, host-only gate; the firmware `check` and `clippy` moved to the new `verify-fw` gate, which `ci` runs and `pre-commit` no longer does (family recipe contract).
- just: `flash-hal` → `run-hal` (family recipe contract); the new `flash-hal` flashes without opening the monitor.
- just: `act-ci`, `act-fmt`, `act-audit`, `act-all` → `act job` (family recipe contract).
- just: `act` runs the family `catthehacker/ubuntu:act-latest` image; the repo's own `.github/act` image is gone (family recipe contract).
- just: `setup [component]` installs the pinned nightly, ldproxy, espflash, espup and the cargo tools, and every CI job has a `ci-<job>` recipe (family recipe contract).
- The device id is `rgb-clock-<mac4>` in every build (was `rgb-clock`), where `<mac4>` is the last four hex digits of the MAC address.
- Neither firmware reads `MQTT_CLIENT_ID` any more: the esp-hal clock also names itself `rgb-clock-<mac4>` and always uses that device id as its MQTT client id, ignoring any stored client id.
- A board has one device id on both tiers: esp-hal derives it like ESP-IDF, from the base MAC with the last byte plus one; the esp-hal portal SSID keeps its own suffix.
- The ESP-IDF firmware enables `rustyfarian-esp-idf-network` features `wifi`, `mqtt` and `provisioning` only; the default build carries no OTA code.
- `rustyfarian-esp-idf-network`, `rustyfarian-esp-hal-network` and `juggler` `0.7.0` → `0.8.0` from crates.io, which carries the DDI client; no git or path dependency is left.
- Wave `2026-12`: `rustyfarian-esp-idf-network`, `rustyfarian-esp-hal-network` and `juggler` `0.8.0` → `0.9`, the ws2812 crates and `ferriswheel` `0.9.0` → `0.10`, so the graph holds one `pennant` (`0.10`) again.
- Wave `2026-12` stack: `esp-idf-hal` `0.47` → `0.48`, `esp-idf-svc` `0.53` → `0.54` (`esp-idf-sys` `0.39`), `embuild` `0.33.7`, `esp-hal` `=1.2.3` and `embassy-net` `=0.9.1`.
- `.cargo/config.toml` sets `--cfg espidf_picolibc` on both ESP-IDF targets, which `esp-idf-sys` `0.39` needs on ESP-IDF v6.
- The root `Cargo.toml` declares the wave in `[workspace.metadata.rustyfarian]`, and `Cargo.lock` is now committed so the wave check can read it.
- just: `clippy` takes a chip target like `check` (e.g. `just clippy idf_c3_rgb_clock`); `verify-fw` still lints the C6.
- The SoftAP portal is WPA2-PSK on both tiers instead of an open AP (ADR-008).
  - A device without a `portal_psk` record opens no AP: it logs one ERROR line, shows the red pulse on the ring, and skips the BOOT re-entry prompt.
  - Recovery is over USB only.
- Existing lab clocks need `just write-partition-table` once on ESP-IDF, then `just write-portal-psk`; the esp-hal tier needs only `just write-portal-psk hal`.

### Removed

- MQTT OTA command intake: the firmware no longer subscribes to `ota/command` or publishes `ota/status`, and no MQTT message installs or rolls back an image (ADR-007).
- just recipes `ota-artifact`, `ota-image`, `ota-serve`, `ota-push`, `ota-rollback`, `ota-pub` and `ota-status`, and the scripts `scripts/ota-artifact.sh` and `scripts/ota-mqtt.sh`.
- `.env` keys `OTA_HOST`, `OTA_PORT`, `OTA_VARIANT`, `OTA_VERSION`, `OTA_TRUNCATE`, `OTA_TICK_TOPIC` and `MQTT_CLIENT_ID`.
- Boards that run an MQTT OTA image move to the DDI image by serial flash, `just erase-flash` and re-provisioning.

## [0.3.0] - 2026-11-12

### Added

- OTA application layer in `src/ota/` (spec: `docs/features/archive/ota-mvp-v1.md`):
  - `ota/command` accepts `{"manifest_url": …, "sig": …}` and `{"action": "rollback", "from": "<running version>"}`.
  - The MQTT callback only bounds, parses and enqueues (`try_send` plus an explicit busy flag).
  - A dedicated 16 KiB worker thread fetches the manifest through a bounded `EspHttpConnection` GET and refuses a `target` that is not this chip.
  - The worker applies `decide_update` from `rustyfarian-esp-idf-network 0.5.0`, streams the image via `OtaSession::fetch_and_apply`, and restarts.
  - Statuses go out on `ota/status` with fixed reason codes.
  - The worker logs its stack high-water mark after every job and before a successful restart, so the 16 KiB estimate can be measured on hardware.
  - The OTA threads use `FreeRtos::delay_ms` like the rest of the firmware.
- OTA health policy on the main thread after setup:
  - A `PENDING_VERIFY` slot is marked valid once MQTT is connected, an IPv4 lease is held, a `tick` rendered within the last 10 s, and 30 s have passed since boot.
  - A failed `mark_valid` keeps polling until the deadline.
  - At 120 s it writes a `rolled_back` record to NVS and calls `OtaSession::rollback()`.
  - The deadline rollback does not depend on NVS and retries `OtaSession::rollback()` three times.
  - A slot that is already valid is never touched, so a broker outage cannot reboot a working clock.
  - An update sent to a still-unverified image is refused early as `pending_verify`.
- OTA rollback reports:
  - `rolled_back` carries a `reason`.
  - Reports are two-stage: every reboot path only persists a request (reason plus the slot being left).
  - The next boot confirms a request into a publishable report only if a different slot is running, so a rollback that did not happen is never announced.
  - A report is published with `publish_acked` on the next boot and cleared only on a confirmed ack.
- OTA update identity:
  - `OTA_VERSION=X just ota-artifact` bakes `X` into the image through `FIRMWARE_VERSION_OVERRIDE` (validated in `build.rs`), not only into the manifest.
  - Before activation the worker persists an update-attempt record (promised version, target slot, activated flag) that every boot reconciles.
  - An attempt interrupted mid-download is discarded, and a stale one under a serial-flashed slot is ignored.
  - A booted image that does not report its promised version is rolled back as `rolled_back { version_mismatch }`.
  - A previous image booting after a crash, power loss or bootloader rollback reports `rolled_back { bootloader }`.
  - Activation is noted first thing in `main`, and update admission stays closed until the health policy has finished with the running slot.
- OTA tooling:
  - `just ota-artifact` (`scripts/ota-artifact.sh`) builds, size-checks and stages the image under `tmp/ota/`, hashes the exact `.bin` with SHA-256 and writes the manifest.
  - `OTA_VERSION=X` sets the version, `OTA_VARIANT=unhealthy` selects the demo image, and `OTA_TRUNCATE=N` serves a short body under the full-image hash (checksum-mismatch scenario).
  - `just ota-serve` serves `tmp/ota/` over plain HTTP.
  - `just build-unhealthy` builds the `--features unhealthy` demo image, which fails its health check and restarts after 15 s so the bootloader rolls back.
  - `just clippy` and `just verify` lint the `unhealthy` feature build as well as the default one.
- Firmware version bumped to 0.3.0 so the first OTA push is strictly newer than the flashed 0.2.0 baseline.
- A/B partition layout and rollback bootloader:
  - `ota_0` / `ota_1` / `otadata` with 1.75 MiB slots on 4 MiB flash.
  - `CONFIG_BOOTLOADER_APP_ROLLBACK_ENABLE=y`.
  - `scripts/flash.sh` builds first and flashes the `esp-idf-sys`-built bootloader with `--bootloader` / `--ignore-app-descriptor`; `just bootloader-path` resolves it.
  - espflash otherwise writes its own ESP-IDF v5.5.1 bootloader, so no bootloader setting in this repo previously reached the device.
- Flash safety:
  - `just flash-baseline` is the one-time first flash of the OTA layout; re-provisioning is required afterwards.
  - It builds and validates before erasing, pins one serial port across both the erase and the flash, and requires typing `ERASE` to confirm.
  - `scripts/flash-image.sh` is a flash-only step, so `flash-baseline` flashes artifacts validated before its erase.
  - Previously the post-erase step rebuilt, so a compile error left the device erased with nothing to flash onto it.
  - `scripts/preflight.sh` validates everything a flash depends on without touching the device: the app binary exists and exactly one `esp-idf-sys` bootloader resolves.
  - Preflight also requires that bootloader to be compiled with `CONFIG_BOOTLOADER_APP_ROLLBACK_ENABLE=y`; a cached older one leaves rollback inert while `mark_valid()` still reports success.
  - `just board-info` prints the attached chip type (honours `ESPFLASH_PORT`), since `--ignore-app-descriptor` disables espflash's own chip-model check.
  - `DRY_RUN=1` for `just flash` and `just flash-baseline` prints every device-touching command in order (erase, chip check, flash) without prompting or running any.
- Partition and image checks:
  - `just partition-check` validates 64 KiB app alignment, slot capacity against the measured image, `otadata` size, overlaps and NVS stability on the host.
  - It enforces exact type/subtype pairs (`app/ota_0`, `app/ota_1`, `data/ota`, `data/nvs`, `data/phy`), rejects duplicate names and requires 4 KiB alignment everywhere.
  - It guards against bash 3.2.
  - `scripts/check-partitions.sh --flash-size <bytes|0xHEX|4M>` overrides the 4 MiB default; both supported boards (C6-DevKitC-1 N4, C3-DevKitM-1 N4) ship 4 MiB.
  - `just partition-check-tests` is a 12-case regression suite over fixtures in `scripts/partition-fixtures/`, asserting both verdict and diagnostic.
  - Both partition recipes run in `just verify`, `just pre-commit`, `just ci` and the `rust.yml` CI job.
  - `just image-check` (`scripts/check-image-size.sh`) generates the exact image with `espflash save-image` and fails if it does not fit both OTA slots.
  - Preflight runs it before every flash and CI on every push, so growth is caught against the real artifact rather than the historical `MIN_SLOT` in `check-partitions.sh`.
- Flash-script tests:
  - `just flash-image-tests` runs ten hardware-free cases for `scripts/flash-image.sh` against a fake `espflash`.
  - Cases: chip-mismatch refusal, unreadable board info, missing artifacts, and a dry run that must never call espflash.
  - Port cases: `ESPFLASH_PORT` precedence, single-port resolution, and refusal with zero or several detected ports.
  - An invariant asserts that no refused run ever reaches `espflash flash`.
  - `scripts/detect-port.sh` honours `DETECT_PORT_DEV_DIR` so the tests can stage fake device nodes.
  - The suite runs in `just verify`, `just pre-commit`, `just ci` and CI.
- `just doctor` reports the bash on `PATH` and flags anything below 4, which the partition validator needs; macOS ships 3.2 as `/bin/bash`.
- CI job `build-c3` builds `idf_c3_rgb_clock` and runs `just image-check` on every push (1,417,120 bytes, 77% of a slot, on 2026-09-27); no Wokwi scenario, no hardware validation.
- SoftAP captive-portal provisioning for the ESP-IDF firmware replaces the `.env`-baked Wi-Fi and MQTT credentials (spec: `docs/features/archive/wifi-softap-provisioning-v1.md`).
- Bare-metal `esp-hal` clock for the ESP32-C3 (spec: `docs/features/esp-hal-clock-v1.md`):
  - Crate `crates/rustyfarian-esp-hal-rgb-clock`, built next to the unchanged ESP-IDF firmware.
  - Drives the WS2812 ring on GPIO 4 with a rainbow at boot, then a fixed time (M1, hardware-validated 2026-10-27).
  - SoftAP captive-portal provisioning and Wi-Fi station mode through `rustyfarian-esp-hal-network`, credentials in raw flash at `0x9000` (M2, hardware-validated 2026-10-30); the network session owns SoftAP bring-up since the `01ff1b9` pin (re-validated 2026-10-31).
  - Boot-time re-entry via the upstream hook re-exported from `rustyfarian_esp_hal_network::provisioning`: a short BOOT (GPIO 9) press after reset reopens the portal and keeps the record (hardware-validated).
  - A 3 s BOOT hold erases the stored record first.
  - `just check-hal`, `clippy-hal`, `build-hal`, `flash-hal`, `verify-hal` and `clean-hal` take a chip argument (`c3` only), run `cargo +esp`, and have no OTA support.
- One clock app on both tiers (ADR-006, spec: `docs/features/one-clock-app-two-tiers-v1.md`):
  - Crate `crates/clock-app` drives the ring from MQTT ticks over the `juggler` `NetworkLink` and `MqttClient` traits, host-tested against the `juggler` mocks.
  - Tick parsing lives in `clock-pure`: a tick needs exactly `hour`, `minute` and `second` in range, else the ring keeps its rainbow or last frame.
  - The esp-hal clock shows live ticks instead of the fixed 12:34:56 face (M3).
  - The IDF clock leaves the rainbow on the first valid tick, retries Wi-Fi forever instead of rebooting after 30 s, and its onboard status LED stays dark.
  - IDF OTA commands arrive through the app's receive loop, since an `on_message` callback would starve `MqttHandle::receive()`.

### Validated

- 2026-09-27, both chip arms hardware-validated:
  - ESP32-C6 GPIO 18: the ring lit up on the pogo-pin test rig after flashing.
  - ESP32-C3 GPIO 4: a WS2812 strip (`just flash idf_c3_rgb_clock`, chip check `esp32c3` rev v0.4) showed the rainbow, then the clock with all three hands moving.
- 2026-09-27, the A/B OTA baseline and the September 2026 dependency wave on an ESP32-C6-DevKitC-1, first run (upstream had shipped the wave compile-verified only):
  - Erase, flash with the IDF-built rollback bootloader, SoftAP re-provisioning, MQTT `tick` rendering, and two power cycles all booted `ota_0` at `0x20000`.
  - One regression: the main task overflowed its stack in network `0.5.0`'s `wait_committed` after the portal committed, masked by the following reboot (see `docs/project-lore.md`).
  - Fixed the same day by the 16384-byte main stack (see Fixed), re-verified with a second erase, flash and provisioning cycle that also exercised the new live chip check.

### Changed

- `rustyfarian-ws2812` crates move to 0.9.0 from crates.io on both tiers; the esp-hal crate drops its git pin.
  - The esp-hal C3 ring calls `set_pixels_slice` instead of the deprecated `set_pixels_slice_masked`; the default `LongFramePolicy::CriticalSection` masks the 12-LED frame the same way.
  - `pennant` resolves twice (0.9 via ws2812, 0.7 via network 0.7) until network adopts the 0.9 wave; neither tier hands the ring to network.
- `rustyfarian-esp-idf-network`, `rustyfarian-esp-hal-network` and `juggler` move to 0.7.0 from crates.io on both tiers; `deny.toml` `allow-git` is empty again.
  - Station TX power defaults to `Low` (about 8.5 dBm) on both tiers: down from `Medium` (13 dBm) on IDF, up from esp-radio's 5 dBm on esp-hal.
  - The Wi-Fi country defaults to `WORLD` (channels 1–11, 802.11d on; esp-hal was `CN`); an AP on channel 12 or 13 is found only by passive scan.
  - Both tiers join the strongest AP (`ApSelection::Strongest`); esp-hal now scans all channels first.
  - IDF MQTT runs on a persistent 8 KiB `mqtt-net` thread instead of a 12 KiB helper thread per connect.
  - Both tiers log the upstream `[wifi]` and `[mqtt]` lines; `link up` includes the BSSID and RSSI at `info`.
- OTA firmware downloads have a total deadline through the `rustyfarian-esp-idf-network 0.6.0` OTA runtime (`with_deadline`), so a trickling server no longer keeps the worker busy.
- The WS2812 ring DIN moved from GPIO 10 to the rustyfarian standard pin: ESP32-C3 GPIO 4, ESP32-C6 GPIO 18 (the `rustyfarian-ws2812` examples and shared pogo-pin rigs).
  - `src/main.rs` selects the pin via the `mcu` cfg from `build.rs`; the Wokwi diagram and docs follow.
  - There is no GPIO 10 fallback, so units wired to GPIO 10 need the data line moved.
- Flash scripts:
  - `scripts/flash-image.sh` (behind `just flash` and `just flash-baseline`) requires exactly one serial port: the single USB device `scripts/detect-port.sh` finds, or `ESPFLASH_PORT`.
  - It asks the chip what it is with `espflash board-info` before writing and refuses a mismatch; `--ignore-app-descriptor` had left that check to the operator.
  - `scripts/preflight.sh` runs `check-partitions.sh` before building, so plain `just flash` validates the table instead of relying on the `flash-baseline` recipe dependency.
  - `check-image-size.sh` requires exactly one `app/ota_0` and one `app/ota_1` row rather than any two OTA-like rows.
  - `just bootloader-path` takes the chip target (`idf_c6_rgb_clock` default, `idf_c3_rgb_clock`) instead of always resolving the C6 bootloader.
  - `DRY_RUN=1` output states that `espflash board-info` is skipped because no device command runs, rather than implying the chip was verified.
  - `just partition-check` rejects rows not in strictly increasing offset order.
  - The previous-row overlap check was only sound for sorted input, so an unsorted table could hide a real overlap behind a misleading "overlaps" message.
- Dependencies and toolchain:
  - `rustyfarian-esp-idf-network` moved from a git pin to crates.io `0.5.0` with the `ota` feature; `deny.toml` `allow-git` is empty and `Cargo.lock` has no git sources.
  - September 2026 rustyfarian wave: `rustyfarian-esp-idf-ws2812` and `ferriswheel` `0.6.0` → `0.7.0` (`pennant 0.7`).
  - Same wave: `esp-idf-hal` `0.46` → `0.47`, `esp-idf-svc` `0.52` → `0.53` (resolves `esp-idf-sys 0.38.1`), network git pin `8fc9f5f` → `fcf536d`.
  - The wave needed no firmware source changes.
  - Nightly `nightly-2025-12-01` → `nightly-2026-01-26` (`1.95.0-nightly`) and `rust-version` `1.77` → `1.95`, required by `rustyfarian-esp-idf-ws2812 0.7`.
  - CI: `actions/checkout` `v4` → `v5`, `extractions/setup-just` `v2` → `v4`, `actions/upload-artifact` `v4` → `v7`, `actions/download-artifact` `v4` → `v8`.
  - The CI bumps follow Node 20's removal from GitHub runners.

### Fixed

- The esp-hal clock waits 50 ms before its provisioning reset, so the last log line is no longer cut off (bug 004).
- `scripts/build.sh` and `scripts/chip-env.sh` no longer use `${1:?...}` with a `}` in the message, which closed the expansion early and leaked the usage text into the target name.
- `just monitor` builds its `--port` arguments with `${arr[@]+"${arr[@]}"}`, so an empty array no longer trips `set -u` on bash older than 4.4.
- The portal's OTA URL field no longer needs a placeholder:
  - Network `0.5.0` makes `ota_url` optional for `WifiMqttDevice` (ADR 014 amendment) and stores an empty value as "no OTA configured".
  - The `http://ota.invalid/` prefill and its `OTA_URL_PLACEHOLDER` constant are gone.
- `CONFIG_ESP_MAIN_TASK_STACK_SIZE` raised from 8000 to 16384 (the `rustyfarian-ws2812` / `rustyfarian-peripherals` default):
  - Network `0.5.0`'s `wait_committed` cloned `Option<ProvisioningConfig>` on the main stack and overran 8000 by 40 bytes right after the portal committed.
  - Provisioning then ended in a `Stack protection fault` and an extra reboot.
  - Upstream moved the clone off the caller's stack in network 0.6.0.
  - The bump needs `just clean-idf` to reach the generated `sdkconfig`.
  - Verified on the ESP32-C6 on 2026-09-27: after the clean rebuild, erase and re-provisioning logged "Provisioning committed — restarting into normal boot" with no fault.

### Security
- Fresh dependency resolution clears RUSTSEC-2026-0204 (`crossbeam-epoch` 0.9.18 → 0.9.21, via `embuild` 0.33.5) and the unsound-advisory warnings on `anyhow` (1.0.104) and `rand` (0.9.5).

## [0.2.0] - 2026-05-12

### Added
- Expanded `clock-pure` host test suite — color blending, edge cases, and hand-mapping boundary values.
- CI pipeline split into separate jobs with `cargo-deny` dependency audit.

### Changed
- Pinned cross-repo dependencies to release tags — ws2812 v0.5.0, network v0.2.1.
- Stabilised Wokwi simulation harness — merged binary with bootloader, UART console, and Tx/Rx wiring.
- Updated `esp-idf-hal` to `0.46` and migrated MQTT integration to `MqttBuilder` lifecycle-callback API.
- Renamed pure crate `clock-core` → `clock-pure` for consistency with the workspace `*-pure` convention.

### Removed
- Unused `experimental` Cargo feature gate (`esp-idf-svc/experimental`) — it was defined but never referenced in source code. No runtime behavior changed.

## [0.1.0] - 2026-02-13

### Added

- ESP32-C6 firmware that receives time via MQTT and displays it on 12 WS2812 LEDs arranged as a clock face.
- Three configurable clock hands — hour (blue), minute (green), second (red) — with additive color mixing when hands overlap.
- `clock-pure` crate: pure Rust, `no_std`-compatible utilities for mapping hour/minute/second values to 12-LED clock positions.
- Rainbow startup animation that runs until the first MQTT `tick` message is received, then hands off to the clock display.
- MQTT subscriber for the `tick` topic, expecting `{"hour": H, "minute": M, "second": S}` JSON payloads.
- Wi-Fi connection with an onboard LED status indicator during the connection phase.
- Compile-time credential embedding via `.env` and `build.rs` — no secrets in source control.
- Wokwi simulation configuration (`wokwi.toml`, `diagram.json`) for hardware-free testing of the firmware.
- GitHub Actions CI workflow with Wokwi-based automated smoke test and screenshot capture.
- `justfile` with standard recipes: `build`, `flash`, `monitor`, `check`, `clippy`, `test`, `fmt`, `doc`, `verify`, `ci`.
- Custom `partitions.csv` and `sdkconfig.defaults` tuned for the ESP32-C6-DevKitC-1.
- `.cargo/config.toml.dist` template with local path patch stubs for cross-repo development against `rustyfarian-ws2812` and `rustyfarian-network`.

[Unreleased]: https://github.com/datenkollektiv/rustyfarian-rgb-clock/compare/v0.4.0...HEAD
[0.4.0]: https://github.com/datenkollektiv/rustyfarian-rgb-clock/compare/v0.3.0...v0.4.0
[0.3.0]: https://github.com/datenkollektiv/rustyfarian-rgb-clock/compare/v0.2.0...v0.3.0
[0.2.0]: https://github.com/datenkollektiv/rustyfarian-rgb-clock/compare/v0.1.0...v0.2.0
[0.1.0]: https://github.com/datenkollektiv/rustyfarian-rgb-clock/releases/tag/v0.1.0
