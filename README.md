# Rustyfarian RGB Clock

<p align="center">
  <img src="docs/rustyfarian-rgb-clock.png"
    alt="rustyfarian-rgb-clock — a smart RGB clock powered by ferriswheel, juggler, and stoker, running on ESP32-C6.
    A steampunk control panel showing the rustyfarian mascots tending a 12-LED clock face that reads 20:24.
    The mascots cover WS2812 LED control (ferriswheel), network &amp; messaging (juggler), and battery &amp; power management (stoker)."
    width="720">
</p>

[![CI](https://github.com/datenkollektiv/rustyfarian-rgb-clock/actions/workflows/rust.yml/badge.svg)](https://github.com/datenkollektiv/rustyfarian-rgb-clock/actions/workflows/rust.yml)
[![License](https://img.shields.io/badge/license-MIT%2FApache--2.0-blue.svg)](#license)
[![Rust](https://img.shields.io/badge/rust-1.95%2B-orange.svg)](https://www.rust-lang.org)
[![cargo fmt](https://github.com/datenkollektiv/rustyfarian-rgb-clock/actions/workflows/fmt.yml/badge.svg)](https://github.com/datenkollektiv/rustyfarian-rgb-clock/actions/workflows/fmt.yml)
[![cargo clippy](https://github.com/datenkollektiv/rustyfarian-rgb-clock/actions/workflows/clippy.yml/badge.svg)](https://github.com/datenkollektiv/rustyfarian-rgb-clock/actions/workflows/clippy.yml)
[![cargo audit](https://github.com/datenkollektiv/rustyfarian-rgb-clock/actions/workflows/audit.yml/badge.svg)](https://github.com/datenkollektiv/rustyfarian-rgb-clock/actions/workflows/audit.yml)

An RGB LED clock for the ESP32-C6 and ESP32-C3 that shows the time on a ring of 12 WS2812 NeoPixel LEDs, with the time received via MQTT.

> **Note:** Large parts of this project (and its documentation) were developed with the assistance of AI tools.
> All generated code has been reviewed and curated by the maintainer.

## Vision

> Validate a replicable three-tier embedded testing pyramid (host tests, Wokwi simulation, hardware-in-the-loop) using a working RGB clock as the test fixture.
> That lets future rustyfarian projects adopt the approach with confidence.

**We are building this for:** ourselves — learning and preparation for future embedded Rust projects and for future rustyfarian projects that will inherit this testing approach.

**Long-term goals:**
- All three testing tiers running green in CI
- Documentation is good enough to replicate the testing pyramid in new projects
- Mature the shared rustyfarian crates through real usage and test coverage

**Out of scope:** new clock features (those belong in other projects), hardware compatibility beyond ESP32-C6, and building a general-purpose testing framework.

*Full vision, success signals, and open questions: [VISION.md](./VISION.md)*

## Rustyfarian Philosophy

This project embodies the principle of **extracting testable pure logic from hardware-specific code** — a pattern common in application development but rare in embedded Rust.

- `clock-pure` maps the time to LED indices and colours with no hardware dependencies, so `just test` covers it on the host.
- `clock-app` is the shared async clock loop (MQTT tick in, ring frame out) that both firmware tiers run unchanged.
- The ESP-IDF firmware and `rustyfarian-esp-hal-rgb-clock` only wire LEDs, Wi-Fi and MQTT to that logic.

## Rustyfarian Family

`rustyfarian-rgb-clock` is one repo in the **rustyfarian** family — composable embedded-Rust libraries for battery-powered ESP32 field deployments (e.g. remote beehive monitoring over LoRaWAN).

```mermaid
graph TD
    app["rustyfarian-rgb-clock<br/>reference application<br/>(this repo)"]
    net["rustyfarian-network<br/>Wi-Fi · MQTT · LoRa · ESP-NOW · OTA"]
    leds["rustyfarian-ws2812<br/>WS2812 / NeoPixel effects"]
    pwr["rustyfarian-power<br/>battery · deep sleep · rail gating"]
    periph["rustyfarian-peripherals<br/>pins · debounce · encoders · buttons · tones"]
    app --> leds
    app --> net
    app -.-> pwr
    app -.-> periph
    net --> leds
    net -.->|PowerRailGate| pwr
```

Solid edge: depends on it today.
Dotted edge: a natural fit, not adopted yet.

| Repo                                                                             | Role                                                    |
|:---------------------------------------------------------------------------------|:--------------------------------------------------------|
| [rustyfarian-ws2812](https://github.com/datenkollektiv/rustyfarian-ws2812)       | WS2812 / NeoPixel LED effects and drivers               |
| [rustyfarian-network](https://github.com/datenkollektiv/rustyfarian-network)     | Wi-Fi, MQTT, LoRa, ESP-NOW, OTA                         |
| [rustyfarian-peripherals](https://github.com/datenkollektiv/rustyfarian-peripherals) | Pins, debounce, encoders, buttons, tones            |
| [rustyfarian-power](https://github.com/datenkollektiv/rustyfarian-power)         | Battery monitoring, deep sleep, power rail gating       |
| **rustyfarian-rgb-clock** (this repo)                                            | Reference application tying the libraries together      |

## Hardware

| Signal                   | ESP32-C6 pin | ESP32-C3 pin |
|:-------------------------|:-------------|:-------------|
| WS2812 clock ring (DIN)  | **GPIO 18**  | **GPIO 4**   |
| Onboard RGB LED          | GPIO 8       | GPIO 8       |

The ring uses the rustyfarian standard WS2812 data pin per chip, the same wiring as the `rustyfarian-ws2812` examples.
Pin assignments live in `src/main.rs`.

## Quick Start

Build for ESP32-C6 (default)

```sh
just build
```

Build for ESP32-C3

```sh
just build idf_c3_rgb_clock
```

Flash and open monitor (ESP32-C6 default)

```sh
just run
just monitor
```

Flash or run for ESP32-C3

```sh
just flash idf_c3_rgb_clock
just run idf_c3_rgb_clock
```

Port auto-detection in `scripts/detect-port.sh` works on macOS and Linux.
On Windows, set `ESPFLASH_PORT` before flashing:

```sh
ESPFLASH_PORT=COM3 just flash
```

Run the host checks (format, partition table, host clippy, host tests), then the firmware check and clippy

```sh
just verify
just verify-fw
```

The partition checks run first because they are the cheapest and guard the most expensive mistake.
`just partition-check` validates `partitions.csv` against the rules ESP-IDF enforces only at flash time:

- 64 KiB alignment for app partitions
- exact `type/subtype` pairs
- `otadata` sized to two sectors
- no overlaps
- slots large enough for the image
- `nvs` still at its original offset so provisioned credentials survive

`just partition-check-tests` runs a 12-case regression suite over the fixtures in `scripts/partition-fixtures/`.
It asserts that each way a table can be wrong is still rejected with the right diagnostic.
`just partition-check` and `just partition-check-tests` both run in CI.

Wi-Fi and MQTT credentials are provisioned at runtime via a WPA2-protected SoftAP captive portal — no credentials live in the firmware image.
A `.env` is optional: it only supplies **non-secret** defaults that pre-fill the portal form (see `.env.example`); passwords are never set there.
Each clock has its own random portal PSK, written over USB with `just write-portal-psk`, so no shared secret is in any firmware image (see [ADR-008](docs/adr/008-per-device-portal-psk-partition.md)).
A clock with a PSK and no usable settings pulses its ring amber and hosts a WPA2 access point named `Rustyfarian-XXXX`.
On the ESP-IDF tier the four hex digits match its device id; on the esp-hal tier they are one lower (the base MAC itself), for example `Rustyfarian-ABCC` for `rgb-clock-abcd`.
Connect with the PSK, open the captive portal, and submit your Wi-Fi + MQTT details.
The [provisioning runbook](docs/runbooks/provision-a-clock.md) walks through all of it, from a fresh clone to a running clock.

### Portal PSK

A clock without a portal PSK opens no access point.
Its ring pulses red, and the serial console logs one ERROR line that starts with `No portal PSK`.

- Write the PSK over USB with the board attached: `just write-portal-psk` for the ESP-IDF clock, or `just write-portal-psk hal` for the esp-hal C3.
- If the line names a missing `portal_psk` partition, run `just write-partition-table` first, which adds only that partition row and keeps your Wi-Fi and MQTT settings.
- Reset the board after writing, because the firmware reads the PSK at boot.
- The PSK is stored encrypted in `shared-secrets/portal-psk.yaml`, and the recipe never prints it.
- `just erase-flash` also removes the PSK, so run `just flash`, then `just write-portal-psk`, before provisioning again.

### Reprovisioning & recovery

To change credentials — or recover from a mistyped password, a broker change, or a renamed/vanished
Wi-Fi network — reopen the portal with the BOOT button, no cable needed:

1. Press and release RESET, then press BOOT right away: the clock watches for it during the first 2 s of every boot.
2. Release BOOT before 3 s to reopen the portal with the stored settings prefilled, or hold it for 3 s to erase them first.

Do not hold BOOT through the reset, because that enters ROM download mode.
The ring gives no cue during the window; on a serial console the window opens with `Re-entry: press BOOT now`.
The BOOT window exists only on a board with a portal PSK, so a board without one needs the PSK written first (see [Portal PSK](#portal-psk)).
A `ddi-lab` image that is pending verification rolls back to the previous image without opening the portal or erasing the stored settings, so press BOOT again after that reboot.
Then join the `Rustyfarian-XXXX` access point with the PSK, open the captive portal, and submit the new Wi-Fi + MQTT details.
With a cable, `just erase-nvs` clears the stored config and keeps the PSK, so the next boot opens the portal; `just erase-flash` clears the PSK too.
An esp-hal board provisioned by v0.4.0 needs `just erase-nvs` once after it is flashed with a newer release, because the newer network crate cannot read the old record; until then it resets every 3 s.

The provisioning AP is WPA2-PSK with the per-device PSK, so the Wi-Fi and MQTT secrets never cross an open network.
It comes up only when a PSK is written and no usable record is stored (or, on a `ddi-lab` image, no valid token), or after a BOOT press, and it is never exposed over the joined network.
The PSK sits in plaintext on the flash, so anyone with physical access to the board can read it; this is an accepted residual risk.
See [ADR-008](docs/adr/008-per-device-portal-psk-partition.md) for the decision.

## Bare-metal esp-hal clock (ESP32-C3)

The same clock also builds as a bare-metal `esp-hal` firmware for the ESP32-C3, next to the ESP-IDF firmware, which stays the default.
OTA comes in two images: the ESP-IDF `ddi-lab` image and the esp-hal `fleet` image; the default images of both tiers have none.
It needs the `esp` toolchain from `espup`, and the recipes take the chip as an argument (`c3` is the only one for now).

```sh
just run-hal c3
```

The ring shows a rainbow at boot and the clock face from the first valid MQTT `tick` on, through the same shared clock app as the ESP-IDF firmware.

The opt-in `fleet` feature builds the esp-hal fleet image: it talks mqtts to a broker compiled in from `FLEET_MQTT_HOST` (required) and `FLEET_MQTT_PORT` (default 8883), sets its wall clock over SNTP from `NTP_SERVER` (required), and never dials plain MQTT.
It takes firmware updates from the DDI server at `DDI_BASE_URL` (required, `https://` with the tenant path), with the same health check and rollback as the ESP-IDF `ddi-lab` image (see [OTA updates](#ota-updates)).
It trusts only the fleet root R1, read at build time from `FLEET_ROOT_CERT` (default: the git-ignored `certs/fleet-root-r1.crt`).
Its `*-hal-fleet` recipes read these values from `.env` or the shell, and the build stops before compiling when one is missing.
The fleet build compiles Mbed TLS from source, so it needs CMake and a clang with the riscv32 back end.

```sh
FLEET_MQTT_HOST=<broker> NTP_SERVER=<ntp-host> DDI_BASE_URL=https://<lab-host>:<port>/DEFAULT just flash-hal-fleet c3
```

- SoftAP provisioning, Wi-Fi station mode and BOOT-button portal re-entry were validated on the C3 with the earlier open AP.
- The WPA2 portal with its per-device PSK, the mqtts tick from a broker given as a DNS name, and DDI updates with rollback ran on the C3 on 2026-12-11.
- The `fleet` image runs on the C3 (design in [ADR-011](docs/adr/011-fleet-image-compiles-in-its-broker.md)): on 2026-12-09 one board went from the ESP-IDF `ddi-lab` image to the esp-hal `fleet` image and back over DDI, both marked valid, and kept its provisioning.
- The `ddi-lab` and `fleet` images share `partitions.csv` and keep their records in `nvs` in ESP-IDF's format, so a board switches between them by a DDI update.
- The default esp-hal image uses espflash's default table and has no OTA, so moving a board onto or off it needs a USB flash; a board provisioned by v0.4.0 then needs `just erase-nvs` once (see [Reprovisioning & recovery](#reprovisioning--recovery)).

Design and milestones: [docs/features/esp-hal-clock-v1.md](docs/features/esp-hal-clock-v1.md).

## MQTT Time Format

The clock subscribes to the `tick` topic and expects JSON messages:

```json
{"hour": 14, "minute": 23, "second": 45}
```

Example using mosquitto_pub:

```sh
mosquitto_pub -h <MQTT_HOST> -t tick -m '{"hour":14,"minute":23,"second":45}'
```

Fields:
- `hour`: 0-23 (24-hour format, mapped to 12 positions)
- `minute`: 0-59 (mapped to 12 positions)
- `second`: 0-59 (mapped to 12 positions)

Both firmwares reject a tick with a value out of range, a missing or extra key, or more than 64 bytes, and keep the current face.

Each hand lights one LED by default (`sharp`).
Build with `CLOCK_HANDS=soft` (in `.env` or the shell) to spread each hand over its two nearest LEDs; the mode is baked in at build time.

## Flashing

The 4 MiB flash carries an A/B OTA layout: `ota_0` and `ota_1` at 1.75 MiB each, plus `otadata`, `nvs` and `phy_init`, as defined in `partitions.csv`.

```sh
just flash
just monitor
```

- `just flash` flashes the bootloader built from this project's `sdkconfig.defaults`, never espflash's bundled one, because only that one has OTA rollback enabled.
- Before flashing it validates the partition table and checks that the image fits both slots (`just image-check`).
- It refuses an attached chip that differs from the target, and needs exactly one serial port or an explicit `ESPFLASH_PORT`.
- `DRY_RUN=1 just flash` prints the device-touching commands without running them.
- A partition layout change needs a full erase with `just flash-baseline`, which also clears `nvs`, so the device must be re-provisioned afterwards.

Pass the target for the C3 (`just flash idf_c3_rgb_clock`).
The reasoning behind each safeguard is in the [OTA feature doc](docs/features/archive/ota-mvp-v1.md#decisions).

### Remote bench

`just save-image` builds a target and writes its merged whole-flash image, touching no board.
`just bench-flash` saves that image to `tmp/bench/<example>.bin` and flashes it onto a part of the remote [rustyfarian-bench](https://github.com/datenkollektiv/rustyfarian-bench) without SSH.

```sh
just save-image idf_c3_rgb_clock tmp/bench/idf_c3_rgb_clock.bin
just bench-flash bench-esp32c3-mini1 idf_c3_rgb_clock
```

- The image carries the same IDF bootloader and partition table as `just flash`, with a 4 MiB flash size from `scripts/chip-env.sh`.
- `bench-flash` runs `pi-flash` from a rustyfarian-bench checkout, `../rustyfarian-bench` or `RUSTYFARIAN_BENCH_DIR`, until a bench release ships `flash`.
- The part `bench-esp32c3-mini1` takes `idf_c3_rgb_clock`; the bench has no C6 part yet, and it refuses an image whose chip differs from the part's.
- The bench keeps `nvs` and `phy_init`, so a provisioned clock stays provisioned, and erases `otadata`, so the board boots the new image from `ota_0`.
- The image holds the `.env` portal prefill (Wi-Fi SSID, broker host and port, MQTT user, and the DDI URL in lab images), but never a password or token.
- The bench keeps uploaded images until they are cleared by hand, and `save-image` refuses a path git would track.

## OTA updates

The default firmware has no over-the-air update code, so it is updated over serial with `just flash`.
The `ddi-lab` feature compiles in the DDI client: the clock polls the fleet's DDI server with its own token, and an offered image is downloaded into the inactive slot.
The clock reboots into the new image and marks it valid only after a health check: a fresh `tick`, MQTT connected, an IP lease, and a 30 s dwell.
An image that is not healthy by the 120 s failure deadline rolls back to the previous slot.
The server refuses an offer of the running version, or of a version that was rolled back, before any download.

The `ddi-lab` image is for lab boards only and is never a release image.
It talks to the DDI server over https only and trusts one certificate, the fleet root R1, which the build reads from `FLEET_ROOT_CERT` (default: the git-ignored `certs/fleet-root-r1.crt`) and pins by fingerprint ([ADR-010](docs/adr/010-fleet-image-trusts-only-fleet-root-r1.md)); it never falls back to plain HTTP.
`DDI_BASE_URL` is compiled in, so it must name the DDI server with its tenant path, for example `https://<lab-host>:<port>/DEFAULT`.
A `ddi-lab` build without it, or with an `http://` URL, fails in `build.rs`.
Its MQTT session is mqtts with the same trust anchor, to the broker compiled in from `FLEET_MQTT_HOST` (required, no default) and `FLEET_MQTT_PORT` (default 8883, [ADR-011](docs/adr/011-fleet-image-compiles-in-its-broker.md)).
The broker host and port entered on the portal are ignored; the MQTT user is the device id and the password is the one of the device's account on that broker.
MQTT and the DDI client start only once SNTP has set the wall clock to at least the build-time floor, because TLS judges certificate dates against it; the ring stays dark until then.
The recipes take `idf_c3_rgb_clock` as the argument for the C3.

```sh
DDI_BASE_URL=https://<lab-host>:<port>/DEFAULT just flash-lab
```

A `ddi-lab` image on a board without a valid token opens the WPA2 provisioning portal instead of running the clock, so the board needs its PSK first (see [Portal PSK](#portal-psk)).
Enter the token from the fleet operator in the `ddi_token` field: 32 to 64 lowercase hex characters, one token per device.

The device id is `rgb-clock-<mac4>`, where `<mac4>` is the last four hex digits of the Wi-Fi SoftAP MAC (the base MAC with its last byte plus one), so a board keeps one id on both tiers.
`just device-id` prints it for the attached board.
In a `ddi-lab` image the device id is also the DDI controller id, the MQTT user name and the MQTT client id.
The `ddi-lab` image also subscribes to `rustyfarian/ota/<device-id>/nudge`; a message there asks for an early poll and carries no authority.

The bundle for the fleet's ingest is a `.bin` with `.bin.sha256`, `.bin.version` and `.bin.chip` sidecars, written to `tmp/ddi-bundle/`.
The version must be `MAJOR.MINOR.PATCH`.
The example names the tier: `idf_c3_rgb_clock` bundles the `ddi-lab` image, `hal_c3_rgb_clock` the esp-hal fleet image.

```sh
DDI_BASE_URL=https://<lab-host>:<port>/DEFAULT just ddi-bundle idf_c6_rgb_clock 0.3.1
```

- Testing on hardware: [DDI bench test runbook](docs/runbooks/ddi-bench-test.md)
- Design and decision: [ADR-007](docs/adr/007-ddi-is-the-only-ota-path.md) and the [DDI feature doc](docs/features/ddi-client-v1.md)
- The MQTT OTA contract that DDI replaces: [archived OTA feature doc](docs/features/archive/ota-mvp-v1.md)

## Dependencies

This project uses external crates from companion repositories:

All of them are consumed from crates.io; this repository has no git dependencies.

| Crate                         | Version               | Repository                                                                   | Description                               |
|:------------------------------|:----------------------|:-----------------------------------------------------------------------------|:------------------------------------------|
| `ferriswheel`                 | 0.9.0                 | [rustyfarian-ws2812](https://github.com/datenkollektiv/rustyfarian-ws2812)   | RGB ring effects (rainbow animations)     |
| `rustyfarian-esp-idf-ws2812`  | 0.9.0                 | [rustyfarian-ws2812](https://github.com/datenkollektiv/rustyfarian-ws2812)   | ESP-IDF RMT driver for WS2812             |
| `rustyfarian-esp-idf-network` | 0.8.0                 | [rustyfarian-network](https://github.com/datenkollektiv/rustyfarian-network) | Wi-Fi, MQTT, SoftAP provisioning, and OTA |

The separate `rustyfarian-esp-idf-wifi` and `rustyfarian-esp-idf-mqtt` crates were consolidated upstream into `rustyfarian-esp-idf-network`.
This firmware enables its features explicitly (`wifi`, `mqtt`, `provisioning`); the `ddi-lab` image adds `ota-ddi`.

## Project Structure

```text
rustyfarian-rgb-clock/           # This repository
├── src/                         # Application code
│   ├── main.rs                  # Entry point, provisioning and Wi-Fi/MQTT setup
│   └── rgb_clock.rs             # Clock display logic
├── crates/
│   └── clock-pure/              # Pure Rust clock utilities (host-testable)
├── partitions.csv               # A/B OTA flash layout (validated by just partition-check)
├── sdkconfig.defaults           # ESP-IDF settings, incl. bootloader rollback
└── scripts/                     # just recipe implementations
    ├── preflight.sh             # Build and validate before any flash
    ├── flash.sh                 # Build, then flash via flash-image.sh
    ├── flash-image.sh           # Flash-only step (no build, no validation), or save the merged image
    ├── save-image.sh            # Build, then save the merged whole-flash image (no board)
    ├── check-partitions.sh      # Partition table validator
    └── partition-fixtures/      # Fixtures for the validator's regression suite
```

## Development

For developing alongside the external crates, `.cargo/config.toml` can redirect them to sibling working trees.
Every dependency now resolves from crates.io, so the patches belong under the `crates-io` key:

```toml
[patch.crates-io]
bunting = { path = "../rustyfarian-ws2812/crates/bunting" }
pennant = { path = "../rustyfarian-ws2812/crates/pennant" }
ferriswheel = { path = "../rustyfarian-ws2812/crates/ferriswheel" }
rustyfarian-esp-idf-ws2812 = { path = "../rustyfarian-ws2812/crates/rustyfarian-esp-idf-ws2812" }
rustyfarian-esp-idf-network = { path = "../rustyfarian-network/crates/rustyfarian-esp-idf-network" }
```

Cargo keys `[patch]` sections by dependency source, so a leftover `[patch."https://github.com/..."]` section silently stops applying once a crate moves to crates.io.
Builds quietly use the published version, and only a "patch was not used in the crate graph" warning hints at it.
Leave the network entry out while verifying a release, or a local-only fix will mask a gap in the published crate.

Comment out the patches to build against the published crates.io versions.

## License

Licensed under either of

- [Apache License, Version 2.0](LICENSE-APACHE)
- [MIT License](LICENSE-MIT)

at your option.

Unless you explicitly state otherwise, any contribution intentionally submitted for inclusion in the work by you, as defined in the Apache-2.0 license, shall be dual licensed as above, without any additional terms or conditions.
