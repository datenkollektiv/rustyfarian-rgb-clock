---
gate: upstream
gate-note: rustyfarian-network v0.9.0 on crates.io (HTTPS DDI and mqtts on both tiers) and the fleet root R1.
desk-work: available
---

# Feature: Secure Path v1

The fleet image talks TLS only: DDI over HTTPS, the tick and the nudge over mqtts, and a WPA2 portal AP, on both tiers.
Requested by rustbox-fleet as R18, R19 and R20 (fleet ADR 004, all-TLS goal); builds on [DDI Client v1](ddi-client-v1.md).

## Decisions

| Decision | Reason | Rejected Alternative |
|:---------|:-------|:---------------------|
| Network v0.9.0 from crates.io, no git rev pin | One released source for both tiers (ADR-006) | Pin a pushed upstream rev |
| SNTP from `ntp.clusterhat.rustbox`, owned by the app | Upstream sets no clock; TLS needs one | DDI `Date` header as time source |
| Clock floor = build time, for DDI and mqtts on both tiers | SNTP is unauthenticated; narrows accepting recently expired leaves | Upstream's fixed 2024-01-01 floor only |
| Floor from `SOURCE_DATE_EPOCH`, else the HEAD commit time | Reproducible bundles | Wall time of the build |
| One trust anchor: fleet root R1, compiled in | Fleet ADR 004; no CA bundle | TEST root; certificate bundle |
| Fleet images (`ddi-lab`, esp-hal) compile in broker host and port 8883 | First mqtts OTA cannot dial a stored plain port; one rule on both tiers | Migrate the stored pair; USB switchover |
| Unused config leaves `ddi-lab` or goes upstream | Fixed values must not look editable | Keep the portal broker field |
| Portal AP is WPA2 on both tiers, PSK per device, random | No secret in any bundle; no shared key | MAC-derived PSK; one build-time PSK |
| PSK in a data partition after `ota_1`, written over USB | Survives OTA and factory reset; existing record stays | NVS namespace (host cannot write one key) |
| No PSK means no portal, one ERROR line, USB recovery | No fleet image opens an open AP | Fall back to an open AP |
| esp-hal device id derived like ESP-IDF (base MAC, last byte +1), used as client id | One broker account per board, the same on both tiers | Fixed `rgb-clock`; esp-hal's own AP MAC |
| WPA3-SAE SoftAP requested upstream, not adopted here | Upstream maps `ap_password` to WPA2 only | Patch the AP auth locally |

## Constraints

- The fleet image keeps no plain `mqtt://` or `http://` path, and upstream never falls back.
- Hostname verification stays on, and the broker is dialled by name, never by IP literal.
- `CONFIG_MBEDTLS_CERTIFICATE_BUNDLE=n` stays.
- The image must fit its 0x1c0000 slot with TLS on (T17: C3 189 KiB, C6 110 KiB free).
- The PSK, the token and the MQTT password never appear in a log, the portal page or the prefill.
- The PSK is 8 to 63 characters, so WPA2 reads it as a passphrase.
- The partition table changes only over USB; OTA never rewrites it.
- The default image (user's own broker) stays the user's design.

## Open Questions

- [ ] Can a partition sit above 2 MB while `CONFIG_ESPTOOLPY_FLASHSIZE_2MB=y` stays?
  The `portal_psk` row sits at `0x3a0000`; this stays open until the user's hardware Step 0 confirms the 4 MB header and the partition table on one C3 and one C6.
- [x] How does the PSK recipe hand the PSK to the operator without echoing it?
  Answer: SOPS in `shared-secrets/portal-psk.yaml`, written with `sops set --value-stdin` under the board's lowercase full MAC and `ap_password` (the entry also records the short device id as `device_id` for the label); the PSK never goes into argv, and the clipboard is not a sink.
- [ ] Minimum free heap with mqtts up during a DDI download, on the C3 and the C6?
- [ ] Which TLS versions and curves does the clock's own generated sdkconfig offer?
- [ ] Does the 120 s health deadline cover SNTP, the handshake and the first mqtts tick?
- [ ] esp-hal: SNTP over embassy-net, and does one TLS session fit, or does the 72 KiB heap grow?
- [ ] Does the fleet grant device accounts `read tick`, and does a 1883 tick reach 8883 subscribers?

## State

- [x] Design approved (operator decisions 2026-11-30)
- [ ] T20 WPA2 portal and PSK recipe, both tiers (startable on 0.8.0)
  - Progress 2026-11-30: firmware on both tiers passes `just verify`, `just --set ramdisk /nonexistent verify-fw` and `just verify-hal c3`; nothing has run on a device yet.
  - Hardware checks (no-PSK boot, WPA2 scan, PSK join, PSK absent from logs and pages) are still open.
- [ ] T16 SNTP and build-time clock floor, ESP-IDF tier only (startable on 0.8.0; esp-hal SNTP and floor move to T19)
  - Progress 2026-11-30, ESP-IDF tier: `build_support/clock_floor.rs` resolves the floor (`SOURCE_DATE_EPOCH`, else the HEAD commit time, else 2024-01-01 with a build warning; never below 2024-01-01; refused when more than a day past the build host's clock) and `NTP_SERVER` (default `ntp.clusterhat.rustbox`, hostname or IPv4).
  - `clock-pure` `is_wall_clock_set` judges the clock; `run_clock` starts SNTP with one explicit server and logs one info line per SNTP sync (the first after link-up, then hourly) saying whether the wall clock reached the floor.
  - `just ddi-bundle` exports `SOURCE_DATE_EPOCH` from the HEAD commit time when unset.
  - Nothing has run on a device yet; the floor is not consumed by a TLS gate until T18, and the esp-hal tier waits for T19.
  - Threat note: SNTP is plaintext and unauthenticated, so an attacker on the path can pick any time between the floor and now; the floor does not stop a replay of an expired certificate.
    A second time source or a plausibility cap moves to T19.
  - Hardware checks still open: "wall clock set" within about 60 s of link-up on the C3 and the C6, UDP 123 to `ntp.clusterhat.rustbox` reachable, and whether lwIP SNTP retries when started before DHCP (fallback: start SNTP at link-up).
- [x] T15 network v0.9.0 pinned (2026-12-04, crates.io `0.9` with wave `2026-12`)
- [ ] T18 https-only DDI with R1; the DDI transport starts only once `is_wall_clock_set(now, CLOCK_FLOOR_SECS)` holds, with a bounded wait the health deadline covers
- [ ] T19a desk part on 0.8.0: esp-hal `rgb-clock-<mac4>` device id as its MQTT client id, `MQTT_CLIENT_ID` removed (2026-12-01, host gates only)
  - Hardware: the `MQTT client id:` boot line on esp-hal equals the ESP-IDF id of the same board; a re-entry portal still shows a stored `rgb-clock` name, which the client id ignores.
- [ ] T19 mqtts tick and nudge, both tiers, compiled-in broker; mqtts connects only past the build-time floor, and the esp-hal tier gains SNTP and the floor
- [ ] Fleet B9 and B10 pass; esp-hal evidence handed back
- [ ] Stale comments fixed (`sdkconfig.defaults:30-31`, `:42-43`, portal tradeoff comment)

## Session Log

- 2026-11-30 — Feature doc created from fleet R19 and R20 review; decisions on PSK source, broker and floor.
- 2026-11-30 — T20 firmware passes the host gates on both tiers (no device run); ADR-008, CHANGELOG, archive and Wokwi notes written; PSK handover decided as SOPS; bench and network upstream requests filed.
- 2026-12-04 — T15 done: network `0.9` from crates.io with wave `2026-12` (v0.4.0).
