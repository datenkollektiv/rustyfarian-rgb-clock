# ADR-010: The Fleet Image Talks HTTPS Only and Trusts Only the Fleet Root R1

## Status

Accepted — 2026-12-04, amended 2026-12-11 (decision 2: the anchor is a build input, not a tracked file).
Adopts fleet ADR 004 (all-TLS fleet) for the `ddi-lab` image on the ESP-IDF tier, as fleet request R18.
Supersedes the plain-HTTP opt-in in decision 2 of [ADR-007](007-ddi-is-the-only-ota-path.md).
The mqtts tick and nudge follow in [ADR-011](011-fleet-image-compiles-in-its-broker.md), which reuses this anchor and holds the app back, not only the DDI runtime, until the clock is set (decision 6 below); the esp-hal tier follows in a later round.

## Context

The `ddi-lab` image polled the fleet's DDI server over plain HTTP: the device token, the deployment and the firmware image crossed the lab network in the clear.
The fleet is moving every endpoint to TLS and serves DDI at an `https://` base URL only.
Its server certificate is issued by the fleet's own root R1 (ECDSA P-256 with SHA-256), not by a public CA.
Network 0.9 brings the TLS transport: one compiled-in trust anchor, the host name check always on, and no fallback to plain HTTP.
Its clock gate refuses a TLS connect only below a fixed floor of 2024-01-01.
The clock sets its time by SNTP, which is unauthenticated, and has a build-time floor of its own (`CLOCK_FLOOR_SECS`).
The C6 image sits at about 93% of its 0x1c0000 OTA slot, and growing the slots means a USB reflash of every board.

## Decision

1. The `ddi-lab` image talks to the DDI server over `https://` only.
   The upstream opt-in `ota-ddi-insecure-http` is off, `build.rs` refuses a `DDI_BASE_URL` that is not `https://`, and nothing at runtime can turn plain HTTP on.
2. The image trusts exactly one certificate: the fleet root R1, a copy of the fleet's public file, supplied at build time through `FLEET_ROOT_CERT` (default: the git-ignored `certs/fleet-root-r1.crt`) and compiled in.
   No CA bundle (`CONFIG_MBEDTLS_CERTIFICATE_BUNDLE=n`), no global CA store and no TEST root.
   The build script pins the file to R1's SHA-256 fingerprint from the fleet's ceremony log (`build_support/trust_anchor.rs`, tested by `just trust-anchor-tests`); `just trust-anchor-check` cross-checks a copy with openssl.
3. The host name check stays on; the image has no switch for it.
4. The TLS offer is only what an R1 leaf needs: TLS 1.2, ECDHE-ECDSA on P-256 with AES-GCM or AES-CCM, certificate validity dates checked (`CONFIG_MBEDTLS_HAVE_TIME_DATE=y`).
   TLS 1.3, RSA key exchange, renegotiation and session tickets are off.
5. One `sdkconfig.defaults` serves both images, so the default image carries the https client as well; it never dials TLS.
6. The DDI runtime starts only once the wall clock has reached the build-time floor.
   With the clock still below the floor at the 120 s health deadline, a pending image rolls back without starting the runtime, and a valid image keeps showing the time and starts the runtime whenever the clock is set.
7. The lab image restarts SNTP once at link-up, because an SNTP client started before the link has an address retries only 30 s and 75 s later.

## Consequences

- The device token and the firmware image no longer cross the network in the clear, and a server without an R1 leaf for the URL's host name cannot feed the clock an image.
- A clock that cannot reach the NTP server takes no updates; it still shows the time.
- When R1 is replaced, every fleet image needs a new build, and boards that cannot update over the old root need a USB flash.
- The plain-HTTP lab proxy (`just ddi-proxy` in the network checkout) cannot serve this image.
- After the runtime has started, upstream re-checks only its own 2024 floor before each connect; a clock stepped back below the build-time floor later is not caught until upstream takes a floor from the app.
- A rollback for an unset clock happens before the runtime starts, so no reason is recorded and the server sees it as a bootloader rollback (1004).
- The health check does not prove a DDI poll over TLS, so a pending image with a broken TLS setup is still marked valid and then needs a USB flash.
- A separate sdkconfig for the lab image was rejected: every switch between the two builds would reconfigure ESP-IDF, and a stale tree would ship the wrong TLS setup.

## Amendment 2026-12-11: The Anchor Is a Build Input

The fleet root's subject names the private lab, so the certificate is no longer a tracked file of this public repository.

1. `FLEET_ROOT_CERT` names the file, like `DDI_BASE_URL` names the server; without it the build script reads the git-ignored `certs/fleet-root-r1.crt`, and fails when neither exists.
2. Both build scripts check the file (exactly one canonical `CERTIFICATE` block) and pin its SHA-256 fingerprint, so every cargo path enforces the pin, not only the `just` recipes.
3. Check, lint and CI builds, which never ship, use the tracked stand-in `build_support/check-only-root.crt` (a self-signed root nobody trusts); the build scripts accept it only when both `DDI_BASE_URL` and `FLEET_MQTT_HOST` are `*.invalid` placeholders.

Consequences: a fresh checkout builds a lab or fleet image only after the operator copies the fleet's public root in; the fingerprint stays public in the code, the subject does not.
