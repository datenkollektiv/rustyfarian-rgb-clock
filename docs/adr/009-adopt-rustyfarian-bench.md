# ADR-009: Adopt rustyfarian-bench for On-Device Checks

## Status

Accepted.
The unattended `boot` check passed on the remote bench's C6 and C3 on 2026-12-04; no attended run has happened, so every board's "Last full pass" in `bench/README.md` is `open`.
Matches the sibling repos that run their checks through the same runner (`rustyfarian-ws2812` ADR 013, `rustyfarian-network` ADR 024).

## Context

The testing pyramid this project validates has three tiers: host tests, Wokwi simulation and hardware in the loop (`docs/testing-strategy.md`).
The third tier is manual so far: flash with `just flash`, read `just monitor` by eye, and for the remote bench `just bench-flash`, which flashes an image but judges nothing.
The rustyfarian family has `rustyfarian-bench`, a guided runner (Python + uv): a consumer describes boards and checks as TOML under `bench/`, and the runner builds, finds the board, flashes, resets, captures serial and judges each step.
Its `submit` command uploads a merged image and a scenario to a shared bench host, so a check also runs without a local board.
The family conventions (rustyfarian-ci `conventions/bench.md`) fix the board keys, the reject patterns and the recipe names for every consumer.
Since ADR-008 an unprovisioned clock without a portal PSK has one deterministic boot: a `No portal PSK` ERROR line, the red pulse, then a park with the portal closed.
The Wokwi scenarios already hold that contract for the simulated C6; no check holds it on real hardware or on the C3.

## Decision

1. On-device checks are written as `rustyfarian-bench` scenarios under `bench/<board>/`, for the catalogue boards `c6` (ESP32-C6-DevKitC-1, ring on GPIO18) and `c3-mini1` (ESP32-C3-DevKitM-1, ring on GPIO4).
2. `bench/bench.toml` calls the existing recipes: `just build`, `just flash` with `ESPFLASH_PORT` set to the detected port, and `just save-image` for the image a remote run uploads; no bench-only build, flash or image recipe is added.
3. `just bench`, `just bench-list` and `just bench-detect` match the sibling repos: they run the runner release pinned in the `justfile` through `uvx` (v0.9.0), and `RUSTYFARIAN_BENCH` points them at a local checkout instead.
4. `just bench-submit` and `just bench-boards` talk to the remote bench host; its URL, token and CA come from the environment or from the SOPS-encrypted `shared-secrets/secrets.env`, read by `scripts/bench-remote-env.sh`, the same script as in the sibling repos.
5. The first check is `boot`, one per board, for the PSK-less unprovisioned boot: the two log lines the Wokwi scenarios wait for, then a 60 s window that rejects a panic, a reboot and a ring error, then an attended watch of the red pulse.
6. The check assumes a board without a portal PSK and without a stored Wi-Fi record, because neither `just flash` nor the remote bench erases `nvs` or the `portal_psk` sector.
   The bench never writes a PSK, and the firmware gets no bench-only path.
7. Run logs, `results.jsonl` and `bench/bench.local.toml` stay git-ignored, because they record board MACs and this repository is public; `bench.toml` holds no `mac`.
8. `just bench-flash` and its `RUSTYFARIAN_BENCH_DIR` checkout stay as they are: they flash a named bench part without a check.
9. Tick, `clock/config`, portal, esp-hal and `ddi-lab` checks are not written yet; `bench/README.md` lists them as open.

## Consequences

### Positive

- The PSK-less boot is checked on both chips with one command, locally and on the remote bench, with the same verdict rules as the sibling repos.
- The remote run needs no local board and nobody at the bench.
- An automatic verdict covers what the serial log can prove; an explicit operator answer covers what it cannot (the red pulse).

### Negative

- Bench runs depend on `uv` and on GitHub access for the pinned runner (or a local checkout); builds, `just verify` and CI are unaffected.
- Scenario regexes couple to firmware log lines, as the Wokwi `wait-serial` strings do; changing either line means updating both.
- The `boot` check fails on a board that has a PSK or is provisioned, so a lab clock must be erased before it can serve as a bench board.
- A remote pass does not show what the LEDs do, and it is never a full pass.
- Two variables name a rustyfarian-bench checkout: `RUSTYFARIAN_BENCH` (the runner) and `RUSTYFARIAN_BENCH_DIR` (`pi-flash` behind `bench-flash`), until a bench release lets `bench-flash` use the runner too.
- The esp-hal clock stays outside the bench until its build and flash recipes take an example name and it has a merged-image recipe.

## References

- `bench/README.md`: usage, board state, the board table and the open checks.
- ADR-008: the per-device portal PSK and the no-PSK boot.
- `wokwi/README.md`: the same boot contract in CI.
