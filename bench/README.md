# Bench

Guided, rerunnable hardware checks, driven by [`rustyfarian-bench`](https://github.com/datenkollektiv/rustyfarian-bench) ([ADR-009](../docs/adr/009-adopt-rustyfarian-bench.md)).

| Board                                | Directory              | Last full pass |
|:-------------------------------------|:-----------------------|:---------------|
| ESP32-C6-DevKitC-1                   | [c6/](c6/)             | open           |
| ESP32-C3-DevKitM-1 (ESP32-C3-MINI-1) | [c3-mini1/](c3-mini1/) | open           |

A full pass is every check of the board in both `--unattended` and `--attended` mode.
A date is written only after that run happened.

Unattended remote runs so far (never a full pass):

- 2026-12-04, wave `2026-12` build: `c6/boot` passed on the remote bench's ESP32-C6.
- 2026-12-04, wave `2026-12` build: `c3-mini1/boot` passed on the remote bench's ESP32-C3, which is a SuperMini, not the DevKitM-1.

## Running a check

From this repo's root; `just bench` runs `rustyfarian-bench` v0.9.0 from GitHub, or from a local checkout if `RUSTYFARIAN_BENCH` points at one:

```sh
just bench c6
just bench c3-mini1
```

One board per command; it runs every check for that board in turn.
More targets:

```sh
just bench c6 --unattended
just bench c6 --attended
just bench c3-mini1 boot --port /dev/cu.usbmodemXXXX
just bench-list
just bench-detect
```

- `--unattended` runs the steps that need nobody, `--attended` the ones that need a person; a full pass needs both.
- `just bench-list` loads every check strictly and touches no board.
- `just bench-detect` probes every serial port with espflash, which resets whatever is attached; pin `--port` while another board is attached.
- The runner builds (`just build`), waits for the board, flashes (`just flash` with `ESPFLASH_PORT` set to the detected port), resets into the app, captures serial output and guides each step.
- `RUSTYFARIAN_BENCH` is not `RUSTYFARIAN_BENCH_DIR`: the latter names the checkout whose `pi-flash` serves `just bench-flash`.

## Board state

The `boot` check expects a board that holds **no portal PSK and no stored Wi-Fi record**.
That is the state of a fresh or fully erased board, and the same boot the Wokwi scenarios cover ([wokwi/README.md](../wokwi/README.md)).

- Neither flash path changes that state: `just flash` and the remote bench both write the bootloader, the partition table and the app, and keep `nvs` and the `portal_psk` sector.
- A board with a written PSK logs the BOOT re-entry prompt instead of `No portal PSK`, so the first step fails.
- A provisioned board without a PSK logs `No portal PSK` and then starts the clock, so the red pulse line never arrives and the first step fails.
- `just erase-flash` puts a local board into the expected state; it removes the board's PSK and its Wi-Fi and MQTT settings.
- The bench never writes a PSK and the firmware has no bench-only path ([ADR-008](../docs/adr/008-per-device-portal-psk-partition.md)).

The `portal` and `portal-reentry` checks of the esp-hal fleet image expect the opposite: a board that **holds a portal PSK**.

- `portal` also expects no stored record, so the board opens the portal by itself; `portal-reentry` expects a provisioned board.
- A board without a PSK logs `No portal PSK` and fails the first step of both.
- The remote bench cannot put a board into either state: the PSK must have been written over USB with `just write-portal-psk hal` before the board went to the bench.
- `just portal-check-secrets <clock> <any file>` tells whether a PSK is on file for a clock, without touching a board.

## Remote bench

`just bench-submit BOARD EXAMPLE` builds here, writes the merged image (`just save-image`), uploads it with the scenario to a bench host's `rustyfarian-bench serve`, waits, and exits with the verdict.

```sh
just bench-submit c3-mini1 idf_c3_rgb_clock
just bench-boards
```

The settings come from the environment first, otherwise from `shared-secrets/secrets.env`, a SOPS-encrypted dotenv decrypted in memory only (`scripts/bench-remote-env.sh`, as in the sibling rustyfarian repos):

| Key                        | Required | Meaning                                            |
|:---------------------------|:---------|:---------------------------------------------------|
| `RUSTYFARIAN_BENCH_URL`    | yes      | Bench host, e.g. `https://bench.example.net:8443`  |
| `RUSTYFARIAN_BENCH_TOKEN`  | yes      | Bearer token                                       |
| `RUSTYFARIAN_BENCH_CA_B64` | no       | Base64 of the bench's private CA certificate (PEM) |

- An exported `RUSTYFARIAN_BENCH_CA` (a PEM file path) wins over `RUSTYFARIAN_BENCH_CA_B64`.
- `shared-secrets/` and `.sops.yaml` are untracked on purpose, because this repository is public; set them up once per machine, then run `just secrets-edit`.
- `--check NAME`, `--no-build` and `--image PATH` pass through.
- The remote run is unattended: only the steps without a `confirm` or `attended = true` run, so its verdict is never a full pass.
- The host picks a board by chip, and its boards may carry no LED ring: a remote pass shows the firmware boots, reaches its park and stays up, not what the LEDs show.
- `just bench-boards --probe` reads every board's chip and MAC, which resets the boards.

### esp-hal fleet image

The bare-metal fleet image has its own path to the remote bench, because `just save-image` builds the ESP-IDF tier only.
These recipes and the two checks have not run against the bench yet (2026-12-09).

```sh
just save-image-hal-fleet c3
just bench-flash-hal-fleet bench-esp32c3-mini1 c3
just bench-submit-hal-fleet portal tmp/bench/hal-portal.log
just bench-submit-hal-fleet portal-reentry tmp/bench/hal-reentry.log
```

- `save-image-hal-fleet` writes the merged image (IDF-built bootloader, `partitions.csv`, app in `ota_0`) to `tmp/bench/hal_<chip>_rgb_clock-fleet.bin`; it touches no board and holds no password or token.
- `bench-flash-hal-fleet` flashes that image onto a bench part without a check; extra arguments go to the bench's `pi-flash`, for example `--expect REGEX`.
- `bench-submit-hal-fleet <check> <log>` uploads the image with a check and keeps the job log in `<log>`.
- `portal` waits up to 7 minutes while a laptop in radio range joins with the PSK and submits the form (`just portal-open`, `just portal-submit`).
- `portal-reentry` waits up to 4 minutes for a person at the bench to press RESET and then BOOT briefly, then watches the open portal for 3 minutes; the bench cannot press BOOT.
- Both fit under the bench's default job timeout of 600 s; longer waits need a higher `--job-timeout` on the bench host.
- The esp-hal access point is named after the base MAC, one lower than the device id, so the laptop recipes need `PORTAL_SSID`.
- Both checks list the example `hal_c3_rgb_clock`, which `just build`, `just flash` and `just save-image` refuse as not an ESP-IDF example: run them through `bench-submit-hal-fleet`, and name the check (`just bench c3-mini1 boot`) for a local run.
- The uploaded image holds the `.env` portal prefill (Wi-Fi SSID, broker host and port, MQTT user), never a password or token, and the host keeps it until its outbox is cleared.
- `just bench-flash` is a different tool: it flashes an image onto a named bench part without a check (see the root [README](../README.md#remote-bench)).

## Layout

- `bench.toml` — build, flash and image commands and the boards.
- `<board>/<check>.toml` — one scenario: the examples it runs and the shared steps.
- `<board>/README.md` — the rig: every fitted part and its wiring.
- `<board>/logs/` — captured serial output per run (git-ignored).
- `<board>/results.jsonl` — one JSON line per example run (git-ignored, because it records board MACs).
- `bench.local.toml` — optional per-machine board values such as a `mac` (git-ignored); `bench.toml` never holds one.

## Checks

| Check  | Boards           | Examples                               | Unattended                                               | Attended            |
|:-------|:-----------------|:---------------------------------------|:---------------------------------------------------------|:--------------------|
| `boot` | `c6`, `c3-mini1` | `idf_c6_rgb_clock`, `idf_c3_rgb_clock` | `No portal PSK`, red pulse start, 60 s parked, no reboot | the ring pulses red |

The expected log lines are a contract with `src/main.rs` and `src/rgb_clock.rs`; changing either line means changing `boot.toml` and the Wokwi scenarios.

## Open

- A tick check: a provisioned clock shows the hands for a tick published on a private `bench-` topic; it needs a broker (`setup`/`teardown`), so it will be local-only.
- An MQTT check for the retained `clock/config` message (hand shape, brightness).
- A portal check on a board with a PSK: amber pulse, WPA2 AP, BOOT re-entry.
- The esp-hal C3 clock: `just build-hal` and `just flash-hal` take a chip, not an example name, and the tier has no merged-image recipe, so it has no check and cannot be submitted yet.
- `ddi-lab` images: the DDI run stays in the [DDI bench test runbook](../docs/runbooks/ddi-bench-test.md).
