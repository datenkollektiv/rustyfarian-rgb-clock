# Roadmap

*Last updated: December 2026*

A May 2026 deep-dive review confirmed the near-term tier is complete and repositioned the project.
The rgb-clock is the **integration test fixture** for the rustyfarian workspace.
Its testing pyramid validates that ws2812, network, and the embedded toolchain work together at every release.
v0.2.0 shipped on 2026-05-12, establishing a stable pinned integration baseline.
SoftAP provisioning and the A/B OTA baseline have shipped since.
v0.4.0 shipped on 2026-12-04 on wave `2026-12`, with the WPA2 portal PSK, the DDI lab client and the first bench checks.

The active work is a bare-metal esp-hal build of the clock ([`docs/features/esp-hal-clock-v1.md`](features/esp-hal-clock-v1.md)) next to the unchanged ESP-IDF firmware.
Items move to `Ready` when they have a feature document in `docs/features/`.

```mermaid
%%{init: {
  "theme": "base",
  "themeVariables": {
    "cScale0": "#e8f5e9",
    "cScaleLabel0": "#2e7d32",
    "cScale1": "#c8f7c5",
    "cScaleLabel1": "#1b5e20",
    "cScale2": "#fff3cd",
    "cScaleLabel2": "#7a5a00",
    "cScale3": "#e3f2fd",
    "cScaleLabel3": "#0d47a1"
  }
}}%%

timeline
    title Rustyfarian RGB Clock Roadmap

    Ready     : esp-hal clock — bare-metal C3 build next to the IDF firmware, M1 and M2 (provisioning, Wi-Fi, BOOT re-entry) hardware-validated, M3 MQTT tick implemented and awaiting its C3 hardware run (broker as IPv4 literal or DNS name), OTA through the upstream esp-hal DDI client once rustyfarian-network releases it (feature-doc) (in progress)
              : One clock app, two tiers — shared async tick app over the upstream parity traits, ladder logic in clock-pure, delivers M3 (ADR-006) (feature-doc) (in progress)
              : Soft hands — opt-in render mode spilling each hand across its two adjacent LEDs, sharp stays default (feature-doc) (in progress)
              : Hand shapes v2 — retained clock/config MQTT message sets mode, glow width, second-hand comet tail and brightness at runtime (feature-doc) (in progress)
              : DDI client — firmware updates from the fleet's DDI server through the upstream client, lab image as a build feature, MQTT OTA removed (ADR-007) (feature-doc) (in progress)
              : Secure path — the fleet image talks TLS only on both tiers: SNTP with a build-time clock floor, DDI over HTTPS, mqtts tick and nudge, WPA2 portal AP with a per-device PSK (feature-doc) (in progress)

    Near term : esp-hal fleet image hardening — minimum gap between SNTP bursts when the access point flaps, no panic when a task cannot be spawned, tier-shared rules moved into clock-pure with host tests, a CI job for the fleet build (docs/features/secure-path-v1.md)
              : README refresh — drop led-effects row, add Wokwi prose section
              : Write docs/architecture.md — threading model, MQTT callback, MqttBuilder subscriptions
              : Write docs/wokwi-simulation.md — what is modelled, CI usage, limits
              : OTA failure injection on hardware — power pulls during download and before restart, forced health deadline, update during pending verify (docs/features/archive/ota-mvp-v1.md Validation)
              : Investigate WS2812 phantom / vanishing hands — 3.3 V DIN into 5 V strips, boot self-test (docs/issues/led-display-signal-debugging.md)
              : Adopt the upstream Wi-Fi portal fallback — a wrong or changed Wi-Fi password must not need a cable (rustyfarian-network docs/features/wifi-portal-fallback-v1.md)
              : Adopt upstream graceful MQTT/Wi-Fi shutdown before planned OTA restarts (rustyfarian-network docs/features/graceful-shutdown-before-restart-v1.md)
              : Presence reporting — retained online status, a Last Will for offline and a periodic uptime message, so a fleet dashboard can see each clock (the clock publishes nothing today; needs a write grant on the broker)

    Mid term  : Adopt the upstream OTA decision core (refused versions, boot reconciliation, error codes — rustyfarian-network docs/features/ota-decision-core-v1.md); locally: host-testable command parsing, typed reason enum, one NVS writer per record
              : Write docs/testing-pyramid.md — all three tiers, what each catches and misses
              : Tier 3 — Hardware-in-the-Loop on Raspberry Pi (after Tier 2)
              : Audit clock-pure boundary tests — 0, 11, 12, 23, 59 edge cases
              : Migrate clock-pure Rgb tuple to RGB8 type from rgb crate (after boundary test audit)
              : Expand Wokwi CI matrix — additional scenarios per new upstream features
              : Wokwi scenarios drive the provisioning portal — an unprovisioned boot hides the clock face (archived wifi-softap-provisioning-v1)

    Long term : Workspace meta-doc — all four repos, roles, and coordination rules
              : Async and Embassy migration (after network ships async MQTT)
              : Cross-project adoption validation
              : Raw RGB data via MQTT (testing vehicle)
              : Provisioning pulse tuning — amber shade, brightness range and period of the ring pulse
```

See [testing-strategy.md](testing-strategy.md) for the full three-tier implementation plan.
