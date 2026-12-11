---
gate: none
desk-work: available
---

# Feature: esp-hal Clock v1

A bare-metal `esp-hal` build of the clock, next to the unchanged ESP-IDF firmware, without OTA.
Missing upstream pieces become feature requests to the upstream repository, or code contributions where appropriate.

## Milestones

- **M1** — hal build setup and a C3 ring that boots and shows the startup animation and a fixed time.
- **M2** — SoftAP provisioning and Wi-Fi STA via `rustyfarian-esp-hal-network`.
- **M3** — MQTT `tick` subscription drives the hands; no-OTA parity with the IDF clock.
- **M4** — C6 arm (GPIO 18) once a C6 board is available again.
- **M5** — OTA, blocked on an upstream esp-hal port of the OTA consumer runtime.

## Decisions

|                                                                            Decision | Reason                                                                                 | Rejected Alternative                 |
|------------------------------------------------------------------------------------:|:---------------------------------------------------------------------------------------|:-------------------------------------|
|                                    New crate `crates/rustyfarian-esp-hal-rgb-clock` | Mirrors the knob esp-hal tier; IDF firmware stays at root                              | Feature flag in the root package     |
|                                             Not a `default-member` of the workspace | Bare `cargo` and IDF recipes stay on the espidf target                                 | `exclude` the crate                  |
|                                                          ESP32-C3 first, DIN GPIO 4 | User decision: the C6 board was given away                                             | C6 first; both chips at once         |
|                                        `rustyfarian-esp-hal-network` by git rev pin | esp-hal provisioning only on unreleased main (`01ff1b9`); `juggler` pin is gone | Local path patch; wait for 0.7       |
| BOOT (GPIO9) re-entry via `gate_reentry` | Upstream hook (part 6 of portal fallback); recovery without a cable                    | Wait for an esp-hal boot entry point |
|                     BOOT polled for 2 s after the prompt (bug 003); no ring cue yet | The hal app reaches the hook ~250 ms after reset, too early for one read               | One read like upstream; a 1 s window |
| Broker is an IPv4 literal or a DNS name | Upstream resolves names since network 0.7.0; the local IPv4 check is gone | IPv4 literals only, DNS names refused |
|                                                                  OTA left out of v1 | esp-hal tier has `EspHalOtaManager` only, no runtime                                   | Hand-roll an OTA runtime locally     |
|                                         `clock-pure` becomes `no_std` outside tests | It uses nothing from `std` already                                                     | Copy the logic into the hal crate    |
|                                       Follow the knob build pattern (ADR 006 there) | One config, `-Zbuild-std=core,alloc` per recipe, `target/hal`                          | Second workspace                     |
|                                  Store at `0x9000`/`0x6000` in the default NVS area | Default table has no free flash; survives reflash (ADR 015 §4 deviation)               | Dedicated partition (M5)             |
|                            SoftAP bring-up owned by the network session (`start()`) | Upstream since `6f6286f`; no local `ApConfig` workaround       | Local SoftAP bring-up in `main.rs`   |
|                                    72 KiB heap, 24 KiB link-time main-stack minimum | Portal `POST /save` peaks near 20.5 KiB on the shared stack                            | Smaller heap; unchecked stack        |
|                            Blocking WS2812 transmit inside `critical_section::with` | esp-hal 1.2.2 refills async RMT in `poll`; misses the ~30 µs deadline                  | Async driver; RMT driver in RAM      |

- BOOT (GPIO9) re-entry uses the hook `rustyfarian_esp_hal_network::provisioning::gate_reentry`.
- The SoftAP SSID is logged from `ap_mac()`.

## Constraints

- The ESP-IDF build must not change behaviour: `just verify`, `just build` and `just flash` keep working.
- Exact pins of the September 2026 wave: `esp-hal =1.2.2`, `esp-rtos =0.4.0`, `rustyfarian-esp-hal-ws2812 0.7`.
- Target `riscv32imc-unknown-none-elf` on the `esp` toolchain (1.95), no `anyhow` in the hal crate; the IDF nightly pin stays.
- Every build, check and flash goes through `just` (`*-hal` recipes); temporary files go in `tmp/`.
- The C3 console is the UART bridge (`esp-println` `uart`), not USB-Serial-JTAG.
- Wi-Fi init starts the scheduler, so there is no second `esp_rtos::start`: the ring starts after init and is dark for a few hundred ms.
- `ESP_HAL_CONFIG_ENSURE_MAIN_STACK_MINIMUM=24576` is exported by the `*-hal` recipes only; the link fails if the main stack is smaller.
- Since network 0.10.0 both tiers keep their records in `nvs` in ESP-IDF's format, so the `ddi-lab` and `fleet` images replace each other by DDI and keep the provisioning; a board provisioned by v0.4.0 needs `just erase-nvs` once.
- Accepted limitation, as on the IDF tier: the open SoftAP portal exposes the build-time prefill and lets anyone in range claim the device.
- Returning a board from the default hal image to the IDF A/B firmware needs a full `just flash`, since that image uses espflash's default partition table; the `fleet` image uses `partitions.csv`.

## Open Questions

- [x] Bootloader: reuse the IDF v5.3.3 bootloader from `just build idf_c3_rgb_clock`, as the knob does?
  - Yes when built; otherwise espflash falls back to its bundled one (`scripts/flash-hal.sh`).
- [x] Does `esp-hal 1.2.2` build on `nightly-2026-01-26`, or does the hal crate need its own toolchain?
  - No: `esp-sync` needs the stable `cfg_select` (Rust 1.95).
  - The `*-hal` recipes use `cargo +esp` (1.95.0-nightly, April 2026).
  - The IDF pin is untouched.
- [x] Partition table: can the hal image reuse `partitions.csv`, or does it need a hal-specific one?
  - M1 uses espflash's default table (app at 0x10000).
  - The A/B layout waits for M5.
- [x] Partition table, further: M2 keeps the default table and puts the store in the NVS area (`0x9000`, 24 KiB), which the hal image does not otherwise use.
- [x] Does the hal tier need the Wi-Fi failure fallback to the portal?
  - Not for M2: log the reason, retry every 5 s, recover with `just erase-flash`.
- [x] Does `FactoryResetRequested` need an erase path?
  - Upstream gap: M2 only resets.
- [x] When does upstream plan an esp-hal port of the OTA consumer runtime (blocks M5)?
  - Answered: rustyfarian-network 0.10.0 ships the esp-hal DDI client, adopted for v0.5.0.

## State

- [x] Design approved
- [x] M1 — build setup and C3 ring (hardware-validated 2026-10-27: rainbow, then the clock hands)
  - 2026-10-30 rerun: the same async image garbles the first frames, then settles; the 2026-10-27 pass was likely luck (bug 002).
  - C3 flash check expects, for `FIXED_TIME` 12:34:56: blue on LED 11 (12 o'clock), green on LED 5 (6 o'clock), red on LED 10 (11 o'clock), all three separate; LED 0 is the 1 o'clock position.
- [x] M2 — provisioning and Wi-Fi (hardware-validated on the C3 2026-10-30)
  - Passed: unprovisioned boot → amber pulse, portal `Rustyfarian-XXXX`, `POST /save` → `Committed`, software reset, STA join, `Got IP`.
  - Passed: clean rainbow and steady hands (blue LED 11, green LED 5, red LED 10), Wi-Fi unaffected by the blocking ring transmit.
  - Passed: BOOT short press → portal with the record kept, then STA rejoin; 3 s hold → record erased, re-provisioned, STA join.
  - Fixed on the way: garbled ring (`docs/bugs/archive/002-esp-hal-async-rmt-garbles-ring-2026-10-30.md`) and BOOT window (`docs/bugs/archive/003-esp-hal-boot-reentry-window-too-short-2026-10-30.md`).
  - Fixed 2026-11-11: the "restarting into normal boot" line was cut off by the reset; a 50 ms drain keeps it (`docs/bugs/archive/004-commit-restart-log-line-cut-2026-10-30.md`).
  - Check on the next C3 run.
  - Deferred: a static ring cue during the BOOT window; it needs the ring built before `gate_reentry`.
  - Known gap: a wrong Wi-Fi password retries forever with the ring on the rainbow; recover with `just erase-flash`.
  - 2026-10-30 pin move to `01ff1b9`: re-entry types come from `rustyfarian-esp-hal-network`, the session owns SoftAP bring-up, store read-back fix `7727443` included.
  - Passed on the C3 2026-10-31: AP `Rustyfarian-XXXX` with portal name `rgb-clock`, pairing ring, BOOT short press keeps the record, 3 s hold erases it, provision/commit/reboot into the face.
  - Boot now logs `Showing fixed time 12:34:56`.
  - Observed: two or three hitches in the rainbow while Wi-Fi connects (radio bring-up shares the one executor); cosmetic, recheck when M3 lands.
- [x] M3 — MQTT tick
  - Implemented 2026-11-05 through the shared `clock-app` (ADR-006, `one-clock-app-two-tiers-v1.md`).
  - Passed on the C3 2026-12-11 in the `fleet` image: mqtts tick from a broker given as a DNS name, steady hands with the ring write that reports the driver result.
- [ ] M4 — C6 arm
- [x] M5 — OTA (the `fleet` image)
  - 2026-12-05, prepared without upstream: the version override, the `hal_c3_rgb_clock` bundle, and a pending image that resets instead of hanging.
  - Done with network 0.10.0: the upstream esp-hal DDI client, the records of both tiers in `nvs`, and `flash-hal-fleet` on `partitions.csv` with a rollback bootloader.
  - Passed on the C3: the tier switch ESP-IDF to esp-hal to ESP-IDF by DDI (2026-12-09), a no-tick update rolled back at the deadline and a normal one marked valid (2026-12-11).
  - Still open, bench part only: a provoked panic resets after 3 s.
- [x] Documentation updated (README, AGENTS.md, CHANGELOG; 2026-12-11 for v0.5.0)

## Session Log

- 2026-10-27 — Feature doc created via /feature dialog
- 2026-10-27 — M1 implemented: hal crate, `*-hal` recipes, `clock-pure::render_time`; `just verify`, `verify-hal`, `build-hal`, `deny` green; not yet flashed
- 2026-10-27 — M1 hardware-validated on the C3; `*-hal` recipes take a `chip` argument (default `c3`, `just flash-hal c3`)
- 2026-10-27 — M2 implemented (SoftAP portal, STA, store at `0x9000`, 24 KiB stack floor, 7 outbox requests); `just verify`, `verify-hal`, `build-hal`, `deny` green
- 2026-10-27 — M2 not yet flashed
- 2026-10-27 — Broker prefill must be an IPv4 literal
- 2026-10-28 — M2 committed (`39c86a4`); adopted the upstream re-entry hook: pin `bae2dc4`, direct `juggler` pin, BOOT short press → portal, 3 s → erase; awaiting hardware test
- 2026-10-30 — M2 hardware test on the C3 (`just flash-hal c3`, log via the new `just monitor-log`); provisioning to STA join passed
- 2026-10-30 — M2 hardware test: DHCP took over 10 s once, retried fine
- 2026-10-30 — M2 hardware test: ring garbled; control images pin it on the async RMT refill (blocking + critical section is clean); fix needs its own plan
- 2026-10-30 — M2 hardware test: BOOT re-entry not caught (~250 ms sample window); erase untested
- 2026-10-30 — M3 not started
- 2026-10-30 — Filed bugs 002 (ring), 003 (BOOT window), 004 (cut log line) and an upstream ws2812 request; next session starts with bug 002
- 2026-10-30 — Bug 003 fixed: 2 s BOOT window; short press, STA rejoin, 3 s erase and re-provisioning verified on the C3; next is the full M2 rerun
- 2026-10-30 — M2 closed on the bug 003 hardware log (portal, commit, STA, BOOT short press, 3 s erase); next is M3
- 2026-10-30 — Pin moved from `bae2dc4` to `01ff1b9`; the second `juggler` git pin is dropped; `check-hal`, `clippy-hal`, `build-hal`, `verify` and `build` pass
- 2026-10-31 — Pin move hardware-validated on the C3 (portal, short press, 3 s erase, commit/reboot); boot logs the fixed time; README states the static face
- 2026-11-05 — M3 implemented via the shared clock app; pin moved to `a53c434` (temporary local source); `verify-hal`, `build-hal` green; not yet flashed
- 2026-11-27 — Dropped the local IPv4-only broker check; network 0.8.0 resolves DNS names; awaits a C3 run with a hostname broker
- 2026-12-05 — M5 groundwork (fleet R24a): `FIRMWARE_VERSION_OVERRIDE` on the esp-hal build, the esp-hal bundle, and no hang of a pending image; host, hal and IDF gates passed, nothing run on a board.
- 2026-12-06 — The two shared partition rows are taken out again: upstream keeps the records of both tiers in `nvs` through `esp-nvs` (its ADR 029), so no new rows and no table write are needed.
- 2026-12-11 — M3 and M5 passed on the C3 for v0.5.0 (fresh-tick health check, rollback, honest ring write); M4 (C6) stays open.
