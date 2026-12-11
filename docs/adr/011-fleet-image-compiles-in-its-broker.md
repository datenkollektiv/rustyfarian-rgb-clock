# ADR-011: The Fleet Image Talks MQTT over TLS to a Compiled-in Broker

## Status

Accepted — 2026-12-04, amended 2026-12-05 for the esp-hal tier, and 2026-12-11 for its DDI client.
Adopts fleet ADR 004 (all-TLS fleet) for the MQTT session of the `ddi-lab` image on the ESP-IDF tier, as fleet request R19.
Extends [ADR-010](010-fleet-image-trusts-only-fleet-root-r1.md): the same trust anchor and the same clock rule now cover the MQTT session.
The esp-hal tier follows in the amendment of 2026-12-05; the amendment of 2026-12-11 at the end of this file supersedes its "no DDI client" points.

## Context

The `ddi-lab` image has one MQTT session: it takes the time from the `tick` topic and the DDI nudge from its own topic.
That session was plain MQTT to the broker the operator entered on the portal.
The fleet's shared broker keeps device accounts on its TLS listener (port 8883) only; its plain listener refuses a device's user name.
So a lab image on plain MQTT gets no `tick`, never passes its health check, and no update is marked valid.
Lab clocks already store a broker host and port from the portal, and that pair names a plain port.
An image that kept dialling the stored pair could not reach the TLS listener after an update over the air.
Network 0.9 offers an MQTT session with one trust anchor: `mqtts://` only, the host name check always on, no fallback.
Its clock gate knows only a fixed floor of 2024-01-01 and has no hook for the app's build-time floor.

## Decision

1. The `ddi-lab` image talks to its broker over `mqtts://` only, with the fleet root R1 as the one trust anchor, the same constant the DDI client uses.
2. The broker is compiled in: `FLEET_MQTT_HOST` (required; the repository names no broker) and `FLEET_MQTT_PORT` (default `8883`), read by `build.rs`.
   The host must be a DNS name whose last label starts with a letter, because the certificate is checked against it; an IP address, and the plain port 1883, fail the build.
   These are separate from the `MQTT_HOST` and `MQTT_PORT` portal prefills, so a plain broker in `.env` cannot reach a fleet image.
3. The image ignores the broker host, port and client id stored by the portal.
   The client id is the device id; the user name (the device id, enforced by the portal) and the password stay the stored ones.
4. The MQTT session is built only once the wall clock has reached the build-time floor.
   The clock app starts after the session, so the ring stays dark until the clock is set.
   A pending image whose clock is still unset at the 120 s health deadline rolls back without any TLS connection; a valid image waits without a bound.
5. The DDI runtime starts after the MQTT session is up, or after waiting 15 s for it with the link up (never across the health deadline), so the first two TLS handshakes do not run at the same time.
   Later polls and reconnects are not kept apart.
6. One `sdkconfig.defaults` still serves both images: `CONFIG_MQTT_TRANSPORT_SSL=y` reaches the default image too, which sets no trust anchor and stays on plain MQTT with the stored broker.
   A lab build without the option does not compile.

## Consequences

- The tick, the nudge and the MQTT password no longer cross the network in the clear, and a broker without an R1 leaf for the compiled-in name cannot feed the clock a time.
- An update over the air moves a clock from a stored plain broker to the TLS listener without a portal visit, as long as its stored password is the one of its account there.
- A lab clock that cannot reach the NTP server shows nothing: without a set clock there is no session, and without a session no tick.
- The portal of a lab image still shows a broker field, and what is entered there is ignored.
  The form only writes `mqtt://` addresses, so it is not prefilled with the compiled-in broker: a stored `mqtt://…:8883` would mislead a later default image on the same board.
- Moving the fleet's broker to another name or port needs a new build of every fleet image.
- The image keeps two TLS sessions at times, one to the broker and one to the DDI server, each with about 20 KiB of record buffers.

## Amendment 2026-12-05: The esp-hal Fleet Image

The esp-hal tier (ESP32-C3, crate `rustyfarian-esp-hal-rgb-clock`) gets the same fleet rules for its MQTT session, behind the opt-in cargo feature `fleet`.
It has no DDI client, so it takes no firmware update.
It has no wall clock of its own, and its 72 KiB heap does not fit one `mqtts://` session alone.

### Decision

1. The default esp-hal image does not change: plain MQTT to the stored broker, no SNTP and no Mbed TLS.
2. The `fleet` image compiles in its broker from `FLEET_MQTT_HOST` (required) and `FLEET_MQTT_PORT` (default 8883), under the rules of decision 2 above, and `build.rs` checks both.
   The stored host, port and client id are ignored.
3. The client id and the MQTT user name are the device id (`rgb-clock-<mac4>`), and the password is the stored one.
   A record without a password logs an error and parks the image, so it never connects.
4. The one trust anchor is the fleet root R1, supplied at build time through `FLEET_ROOT_CERT` and pinned by the build script (ADR-010, amendment 2026-12-11), and the session is `mqtts://` only, with the host name check on and no fallback.
5. The wall clock comes from SNTP at `NTP_SERVER` (required; a host name or an IPv4 address).
   An answer counts only from the build-time floor `CLOCK_FLOOR_SECS` on, because upstream's gate knows only 2024-01-01; a lower answer never sets the clock.
   The build fails when there is neither `SOURCE_DATE_EPOCH` nor git history, so the floor cannot fall back silently to 2024-01-01.
6. The heap is 72 KiB from DRAM plus a 64 KiB region reclaimed from bootloader RAM (`#[esp_hal::ram(reclaimed)]`), 136 KiB in total.
   The reclaimed region is RAM nothing else uses, so the main stack and `.bss` do not shrink.
   The layout follows upstream's measured C3 image with mqtts up, which had about 56.9 KB free; one 104 KiB region was rejected, because it would take 32 KiB from the main stack.
   These are upstream's numbers; the free-heap lines of our own hardware run are the evidence still to come.
7. The fleet image subscribes to its nudge topic `rustyfarian/ota/<device id>/nudge` and logs each nudge, because this tier has no DDI client; the payload is dropped.
   The subscription shows the broker's account rules and the delivery over 8883.
8. The session is built at once, but upstream makes no connect until the clock is set, so no TLS connection starts below the floor.
9. The fleet image logs the free heap and the smallest free heap since boot after every MQTT connect, so the log holds the low point of each TLS handshake.

### Threat Note: SNTP Is Unauthenticated

- The first answer of a boot is trusted from the build-time floor on, so an attacker on the path picks any time between the floor and the plausibility ceiling.
- A later answer may pull the clock back by at most 5 s, so a re-sync cannot make an expired certificate valid again.
- A forged later answer can push the clock forward; the real time then counts as a step back and is refused until the next reboot.
- No forward cap is added: the effect is lost availability until a reboot, and an attacker who can forge the answer can drop the traffic anyway.

### Consequences

- The esp-hal fleet image takes its tick and nudge only over TLS from the compiled-in broker.
- Its portal still shows the broker fields, which the image ignores.
- The fleet build needs CMake and a clang with the riscv32 back end, for Mbed TLS.
- The fleet image needs UDP 123 to `NTP_SERVER` before its TLS session can start.
- Moving the fleet broker or the NTP server needs a new build of the image.
- Nothing has run on a board yet; the hardware run must show the free-heap lines and the refusal cases.

## Amendment 2026-12-11: The esp-hal Fleet Image Takes DDI Updates

With network 0.10.0 the esp-hal fleet image runs the upstream esp-hal DDI client, so the "no DDI client" statements of the 2026-12-05 amendment (its context and decision 7) no longer hold.

1. The DDI client polls `DDI_BASE_URL` (required, `https://` only) with the same trust anchor and the same build-time clock floor as the MQTT session.
2. A nudge on `rustyfarian/ota/<device id>/nudge` wakes the DDI client for an early poll instead of being only logged; the payload is still never read.
3. The health policy marks a pending image valid only when the link is up, the MQTT session is connected and a tick was drawn within `clock_pure::HEALTH_TICK_WINDOW_MS`; otherwise it rolls back at the 120 s deadline.
4. Both tiers keep their records in `nvs` in ESP-IDF's format, so the ESP-IDF `ddi-lab` image and the esp-hal fleet image replace each other by a DDI update and keep the provisioning.

Hardware evidence on the C3 (2026-12-09 and 2026-12-11): an ESP-IDF to esp-hal to ESP-IDF switch by DDI, an esp-hal update without ticks rolled back at the deadline, and a normal one marked valid.
