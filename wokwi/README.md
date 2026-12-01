# Wokwi Test Scenarios

This directory contains automation scenarios for Wokwi CI testing.
The CI image never holds a `portal_psk` record, and CI never injects one ([ADR-008](../docs/adr/008-per-device-portal-psk-partition.md)), so every scenario runs the unprovisioned, PSK-less boot.

## Scenarios

### test-startup.yaml

Verifies the PSK-less boot reaches its park:
- Waits for the `No portal PSK` ERROR line, the contract from ADR-008 point 6 and a log line in `src/main.rs`
- Waits for the `Starting provisioning indicator (red, no portal PSK pulse)` line from `src/rgb_clock.rs`, which marks the start of the pulse
- Screenshots the ring about 3.4 s after the pulse starts, near the peak of the red pulse

### test-pulse-frames.yaml

Captures three frames of the red pulse, at about 0.2 s, 3.4 s and 5.5 s after the pulse starts, near the trough, the peak and the descent:
- Produces visual artifacts showing the ring pulsing while the device stays parked
- The log check flags a panic marker or a second ROM reset banner; the scenario does not render a clock tick

## Running Locally

### VS Code Extension

1. Install the [Wokwi for VS Code](https://marketplace.visualstudio.com/items?itemName=Wokwi.wokwi-vscode) extension
2. Build the merged image: `just --set idf_dir target ci-build`
3. Press F1 and select "Wokwi: Start Simulator"
4. The simulation uses `diagram.json` in the project root

### Wokwi CLI

Install the CLI, then set the token from https://wokwi.com/dashboard/ci.
The scenario runs against the merged image that `just --set idf_dir target ci-build` writes under `target/riscv32imac-esp-espidf/release/`.

```sh
curl -L https://wokwi.com/ci/install.sh | sh
export WOKWI_CLI_TOKEN=your_token_here
wokwi-cli --scenario wokwi/test-startup.yaml
```

## Unprovisioned Boot

The CI image has no `portal_psk` record (ADR-008), so an unprovisioned boot logs one `No portal PSK` ERROR line, pulses the ring red and parks with no portal.
Both scenarios wait for that line; the prefix matches both message variants.
They then wait for the pulse thread's start line, so both strings are a contract with the firmware log.

## Result Classification

Both scenario steps use `continue-on-error` so the screenshots upload even on failure.
The final step runs `just ci-wokwi check <startup> <pulse>`, which calls `scripts/wokwi-check.sh` and fails the job when:
- a scenario outcome is not `success`
- a serial log is missing or empty
- a serial log lacks the `No portal PSK` line
- a serial log holds a panic or abort marker (`Guru Meditation`, `panicked at`, `abort() was called`, `Stack protection fault`, `Backtrace:`, `***ERROR***`, `register dump`, `Rebooting...`)
- a serial log holds a red pulse error (`Failed to create provisioning pulse effect`, `Provisioning pulse update error`, `Provisioning display error`), because the pulse start line is logged before the first LED write
- a serial log shows more than one ROM reset banner (`rst:0x`), meaning a reboot

The expected `No portal PSK` ERROR line is not a failure.
Nothing checks the screenshots themselves, so a ring that stays dark without a logged error still passes.
A pull request without access to `WOKWI_CLI_TOKEN` (a fork or Dependabot) skips the scenarios and the check with a notice.
A push or a manual run without the token fails the check, because the skipped scenarios are not `success`.
`just wokwi-check-tests` covers this logic with fixture logs and runs in `just verify`.

## Screenshots

Test runs produce screenshots and serial logs in the `screenshots/` directory.
These are uploaded as GitHub Actions artifacts for inspection.
The red pulse is dim by design (brightness 5 to 60 of 255), so the first frame, near the trough, looks almost black.

## Circuit Description

The `diagram.json` defines:
- ESP32-C6-DevKitC-1 board
- 12-LED NeoPixel ring on GPIO18 (clock display)
- Status LED on GPIO8 (onboard RGB LED position)

This matches the physical hardware configuration.
