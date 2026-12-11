---
gate: upstream
gate-note: rustyfarian-network v0.9.0 on crates.io (HTTPS DDI and mqtts on both tiers) and the fleet root R1.
desk-work: available
---

# Feature: Secure Path v1

The fleet image talks TLS only: DDI over HTTPS, the tick and the nudge over mqtts, and a WPA2 portal AP, on both tiers.
Requested by the fleet as R18, R19 and R20 (fleet ADR 004, all-TLS goal); builds on [DDI Client v1](ddi-client-v1.md).

## Decisions

| Decision | Reason | Rejected Alternative |
|:---------|:-------|:---------------------|
| Network v0.9.0 from crates.io, no git rev pin | One released source for both tiers (ADR-006) | Pin a pushed upstream rev |
| SNTP from the build-time `NTP_SERVER` (no built-in default), owned by the app | Upstream sets no clock; TLS needs one | DDI `Date` header as time source |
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
| One `sdkconfig.defaults` for both images; the default image carries the https client too | A `ddi-lab` overlay reconfigures ESP-IDF on every switch and can ship a stale TLS setup | Separate lab sdkconfig |
| TLS offer cut to TLS 1.2, ECDHE-ECDSA, P-256 | All an R1 leaf needs; the fleet's listener accepts 1.2 | TLS 1.3; RSA key exchange |
| The app holds the DDI runtime back until the build-time floor ([ADR-010](../adr/010-fleet-image-trusts-only-fleet-root-r1.md)) | Upstream's gate knows only its fixed 2024 floor | Start at link-up and rely on upstream |
| Clock unset at the health deadline: a pending image rolls back, a valid one keeps waiting | The runtime must never start below the floor | Start anyway at the deadline |
| The lab image restarts SNTP at link-up | lwIP retries only 30 s and 75 s after a start without a link | Leave the retry to lwIP |

## Constraints

- The fleet image keeps no plain `mqtt://` or `http://` path, and upstream never falls back.
- Hostname verification stays on, and the broker is dialled by name, never by IP literal.
- `CONFIG_MBEDTLS_CERTIFICATE_BUNDLE=n` stays.
- The image must fit its 0x1c0000 slot with TLS on (T18 on 0.9, https only: C3 1,659,328 B with 171 KiB free, C6 1,740,368 B with 92 KiB free).
- The PSK, the token and the MQTT password never appear in a log, the portal page or the prefill.
- The PSK is 8 to 63 characters, so WPA2 reads it as a passphrase.
- The partition table changes only over USB; OTA never rewrites it.
- The default image (user's own broker) stays the user's design.

## Open Questions

- [ ] Can a partition sit above 2 MB while `CONFIG_ESPTOOLPY_FLASHSIZE_2MB=y` stays?
  The `portal_psk` row sits at `0x3a0000`; this stays open until the user's hardware Step 0 confirms the 4 MB header and the partition table on one C3 and one C6.
  C3 evidence (2026-12-04): the bootloader reports `SPI Flash Size : 4MB`, lists `portal_psk` at `0x3a0000`, and the firmware read the PSK there and opened the WPA2 portal; the C6 is still open.
- [x] How does the PSK recipe hand the PSK to the operator without echoing it?
  Answer: SOPS in `shared-secrets/portal-psk.yaml`, written with `sops set --value-stdin` under the board's lowercase full MAC and `ap_password` (the entry also records the short device id as `device_id` for the label); the PSK never goes into argv, and the clipboard is not a sink.
- [ ] Minimum free heap with mqtts up during a DDI download, on the C3 and the C6?
  C3 (2026-12-05): 37 KiB minimum across the https download with the mqtts session up (83 KiB free after it); 62 KiB minimum in steady state with both sessions; the C6 is still open.
- [x] Which TLS versions and curves does the clock's own generated sdkconfig offer?
  Answer (C3 and C6, read from the generated sdkconfig on 2026-12-04): TLS 1.2 only, key exchange ECDHE-ECDSA only, curve P-256 only, AES-GCM and AES-CCM with SHA-256 and SHA-384; no TLS 1.3, X25519, ChaCha20, RSA key exchange, renegotiation or session tickets.
- [x] Does the 120 s health deadline cover SNTP, the handshake and the first mqtts tick?
  Answer (C3, 2026-12-05): yes; after the update the new image had its clock, the mqtts session at 8 s and the first tick at 9 s, and was marked valid 31 s after boot, which is the 30 s dwell.
  Desk answer for SNTP (from the lwIP sources, not yet measured): with the restart at link-up the clock is set within about 5 s of link-up; without it, about 30 s after SNTP started, or 75 s when the join takes longer than 30 s.
- [x] esp-hal: SNTP over embassy-net, and does one TLS session fit, or does the 72 KiB heap grow?
  Answer (desk, 2026-12-05, upstream's measurements): the heap grows, because one session does not fit 72 KiB with Wi-Fi up.
  The fleet image adds a 64 KiB region reclaimed from bootloader RAM, 136 KiB in total ([ADR-011](../adr/011-fleet-image-compiles-in-its-broker.md), amendment of 2026-12-05).
  SNTP runs over one short-lived `embassy-net` UDP socket (`sntpc`), and only an answer at or above the build-time floor sets the clock.
  Our own heap numbers come with the hardware run.
- [x] Does the fleet grant device accounts `read tick`, and does a 1883 tick reach 8883 subscribers?
  Answer (C3, 2026-12-05): yes to both; the clock subscribed to `tick` on 8883 with its device account and showed the time.

## State

- [x] Design approved (operator decisions 2026-11-30)
- [ ] T20 WPA2 portal and PSK recipe, both tiers (startable on 0.8.0)
  - Progress 2026-11-30: firmware on both tiers passes `just verify`, `just --set ramdisk /nonexistent verify-fw` and `just verify-hal c3`; nothing has run on a device yet.
  - ESP-IDF tier on the C3 (2026-12-05, image 0.4.2): the AP is WPA2-Personal, a join with a wrong passphrase is refused, a full submission with the token commits, and the clock is back on https DDI and the mqtts tick 13 s after the restart.
  - The PSK has 0 occurrences in the serial capture, in the re-entry portal page and in `/status` (raw and encoded forms, counts only); no password or token input carries a value.
  - BOOT re-entry: a short press on the provisioned clock reopened the same WPA2 AP with the stored record kept, and a 3 s hold (factory reset) opened it with the record erased.
  - ESP-IDF tier on the C3: done (fleet R20 acceptance, all six checks). Still open: the no-PSK boot, and every check on the esp-hal tier and the C6.
- [ ] T16 SNTP and build-time clock floor, ESP-IDF tier only (startable on 0.8.0; esp-hal SNTP and floor move to T19)
  - Progress 2026-11-30, ESP-IDF tier: `build_support/clock_floor.rs` resolves the floor (`SOURCE_DATE_EPOCH`, else the HEAD commit time, else 2024-01-01 with a build warning; never below 2024-01-01; refused when more than a day past the build host's clock) and `NTP_SERVER` (no built-in default since 2026-12-04, hostname or IPv4).
  - `clock-pure` `is_wall_clock_set` judges the clock; `run_clock` starts SNTP with one explicit server and logs one info line per SNTP sync (the first after link-up, then hourly) saying whether the wall clock reached the floor.
  - `just ddi-bundle` exports `SOURCE_DATE_EPOCH` from the HEAD commit time when unset.
  - Nothing has run on a device yet; the floor is not consumed by a TLS gate until T18, and the esp-hal tier waits for T19.
  - Threat note: SNTP is plaintext and unauthenticated, so an attacker on the path can pick any time between the floor and now; the floor does not stop a replay of an expired certificate.
    A second time source or a plausibility cap moves to T19.
  - B6 on the C3 (2026-12-04): the lab image set the wall clock 4 s after link-up (SNTP restarted at link-up); the default image set it 1 s after the address arrived, only because lwIP's random startup delay ended after it.
  - Hardware checks still open: "wall clock set" within about 60 s of link-up on the C6, UDP 123 to the NTP server reachable, and whether lwIP SNTP retries when started before DHCP (fallback: start SNTP at link-up).
- [x] T15 network v0.9.0 pinned (2026-12-04, crates.io `0.9` with wave `2026-12`)
- [x] T18 https-only DDI with R1; the DDI transport starts only once `is_wall_clock_set(now, CLOCK_FLOOR_SECS)` holds, with a bounded wait the health deadline covers
  - Progress 2026-12-04: implemented on the ESP-IDF tier; `just verify`, `verify-fw` (C6), check and clippy (C3) and `image-check` for both chips pass; nothing has run on a device yet.
  - C3 hardware run (2026-12-04, USB flash, power-on reset): link up 5 s, SNTP answer and wall clock at the floor 10 s, DDI runtime start 10 s after boot; the first https poll was answered 1.6 s later (`DDI poll answered: Unauthorized`, so the handshake against R1 and the host name check passed and the server refused the token).
  - Heap on that boot: 255 KiB free at boot, 148 KiB at link-up, 93 KiB free and 88 KiB minimum after the first TLS poll started.
  - A laptop check with the clock's offer (TLS 1.2, P-256, ECDHE-ECDSA AES-GCM, R1 as the only CA) negotiated `ECDHE-ECDSA-AES128-GCM-SHA256` with a leaf for the DDI host name (valid until 2027-05-31).
  - Accepted on the C3 (2026-12-05, with the T19 mqtts image): `DDI poll answered: Ok` 11 s after boot, an update to 0.4.2 downloaded over https in 27 s (1,664,320 B, SHA-256 verified), and the new image marked valid 31 s after its boot.
  - A lab image without mqtts gets no tick from the fleet's broker, which keeps device accounts on its TLS listener only, so "marked valid" could only be shown together with T19.
  - Still open: the same run on a C6.
- [ ] T19a desk part on 0.8.0: esp-hal `rgb-clock-<mac4>` device id as its MQTT client id, `MQTT_CLIENT_ID` removed (2026-12-01, host gates only)
  - Hardware: the `MQTT client id:` boot line on esp-hal equals the ESP-IDF id of the same board; a re-entry portal still shows a stored `rgb-clock` name, which the client id ignores.
- [ ] T19 mqtts tick and nudge, both tiers, compiled-in broker; mqtts connects only past the build-time floor, and the esp-hal tier gains SNTP and the floor
  - Progress 2026-12-04, ESP-IDF tier: implemented ([ADR-011](../adr/011-fleet-image-compiles-in-its-broker.md)); `just verify`, `verify-fw` (C6), check and clippy (C3) pass; nothing has run on a device yet.
  - The broker comes from `FLEET_MQTT_HOST` and `FLEET_MQTT_PORT` (`clock-pure` `parse_fleet_broker`); the stored host, port and client id are ignored.
  - `Lab::await_clock` runs before the MQTT session is built, so the ring is dark until the clock is set; a waiting animation is a possible follow-up.
  - Sizes with both TLS clients: C6 lab 1,743,456 B (89 KiB free), C3 lab 1,662,640 B (168 KiB free); the option costs each image about 3 KiB.
  - Fleet host tests: the nudge spacing and in-flight rules are tested upstream (`juggler` 0.9.0 `ota/ddi/poller.rs`); the payload never reaches the nudge hook, and `clock-app` tests that other topics reach only the hook.
  - C3 hardware run (2026-12-05, USB flash, then an update over DDI): wall clock set 6 s, mqtts session up 9 s, first tick 12 s after a power-on boot; no plain MQTT attempt in the log.
  - A nudge on the device's topic triggered the poll that admitted the update; the stored broker of the board named a plain port and was ignored.
  - Heap on the C3: 65 KiB free and 62 KiB minimum with both TLS sessions up; 37 KiB minimum across the download.
  - Progress 2026-12-05, esp-hal tier: the `fleet` feature is implemented on `rustyfarian-esp-hal-rgb-clock` ([ADR-011](../adr/011-fleet-image-compiles-in-its-broker.md), amendment): an SNTP task (`src/sntp.rs`), mqtts with the compiled-in broker and R1, the device id as client id and user name, and the nudge subscription logged.
  - Host and build gates passed on 2026-12-05: `just verify`, `just verify-hal c3`, `just verify-hal-fleet c3`, `just deny`, and `just build-hal-fleet c3` with `just image-check-hal c3`.
  - Sizes: the default esp-hal image is 812,672 B, unchanged, and ends at 0xd6680; the fleet image is 1,002,896 B, ends at 0x104d90 and leaves 2668 KiB before `portal_psk`.
  - Nothing has run on a board; the 72 KiB default heap and the 136 KiB fleet heap are not measured on hardware yet.
  - The fleet image logs the free heap and the minimum since boot after every MQTT connect; the build script pins the trust anchor (`FLEET_ROOT_CERT`, since 2026-12-11; before that `build-hal-fleet` ran `trust-anchor-check` first).
  - Review fixes 2026-12-05: one SNTP sync asks every resolved address even after failed lookups, a refusal by every address keeps its one-hour pause across reconnects, and `TICK_TOPIC_OVERRIDE` refuses the `rustyfarian/ota/` tree on every image.
  - Follow-ups, not blocking R21: a minimum gap between SNTP bursts when the access point flaps, no panic when a task cannot be spawned, the tier-shared rules (floor parsing, unset-clock warning, nudge topic, SNTP retry decisions) in `clock-pure` with host tests, a CI job for the fleet build.
  - Review fix 2026-12-11: the esp-hal health check also needs a tick drawn within `clock_pure::HEALTH_TICK_WINDOW_MS` (10 s), as on the ESP-IDF tier; a pending image that connects but draws no tick rolls back at the 120 s deadline.
  - Passed on the C3 2026-12-11: a no-tick bundle (`TICK_TOPIC_OVERRIDE=nobody/tick`, 0.5.1) rolled back at the deadline, and a normal 0.5.2 was marked valid (fleet actions 18 and 19).
  - The same run showed the esp-hal WPA2 portal with its PSK, the mqtts tick from a DNS-named broker, and DDI over TLS 1.3 on the C3.
  - Still open: the C6, the refusal cases (wrong CA, wrong name, unset clock), and the esp-hal hardware run (fleet R21).
- [ ] Fleet B9 and B10 pass; esp-hal evidence handed back
- [ ] Stale comments fixed (`sdkconfig.defaults` TLS block rewritten 2026-12-04; portal tradeoff comment still open)

## Session Log

- 2026-11-30 — Feature doc created from fleet R19 and R20 review; decisions on PSK source, broker and floor.
- 2026-11-30 — T20 firmware passes the host gates on both tiers (no device run); ADR-008, CHANGELOG, archive and Wokwi notes written; PSK handover decided as SOPS; bench and network upstream requests filed.
- 2026-12-04 — T15 done: network `0.9` from crates.io with wave `2026-12` (v0.4.0).
- 2026-12-04 — T18 implemented (fleet R18): https-only `ddi-lab` with R1, clock gate before the DDI runtime, SNTP restart at link-up, ADR-010; hardware checks open.
- 2026-12-04 — T19 ESP-IDF slice implemented (fleet R19): mqtts with R1 to a compiled-in broker, clock wait before the session, ADR-011; no built-in NTP server or broker name.
- 2026-12-05 — C3 hardware run passed for T18 and the T19 ESP-IDF slice: https poll, download, mqtts tick and nudge, image marked valid after 31 s.
- 2026-12-05 — T19 esp-hal tier implemented (fleet R19b): `fleet` feature with SNTP at the build-time floor, mqtts with R1 to the compiled-in broker, nudge logged; ADR-011 amendment; host and build gates passed, nothing run on a board.
