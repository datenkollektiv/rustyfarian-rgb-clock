# Project Lore

Non-obvious technical discoveries: facts that caused surprising failures, took significant time to debug, or would save a future developer 30+ minutes if known upfront.

Each entry: **bold fact** → root cause → fix.
To add an entry: read this file first to avoid duplicates, then append to the relevant `##` section (or add a new one).

---

## MQTT & Networking

**Calling `subscribe()` from the MQTT `on_connect` callback deadlocks on `esp-idf-svc 0.52+`.**
`subscribe()` blocks waiting for a SUBACK, but the MQTT event loop is frozen inside the callback and cannot process the SUBACK — a self-deadlock with no clear error message, just a hung application.
Affected versions: `esp-idf-svc 0.52+`.
Fix: register subscriptions with `MqttBuilder::subscribe()`; the network crate spawns a dedicated subscriber thread after `on_connect` returns and repeats that on reconnect.
Do not add firmware-local watcher threads unless a future network crate regression removes this behavior.

**Portal form prefills are baked in at build time via `option_env!`, so a commented-out `.env` silently yields an empty form.**
The broker URL prefills only when `MQTT_HOST` is set, and editing `.env` without a rebuild changes nothing.
Fix: set `WIFI_SSID` and `MQTT_HOST` (plain hostname, no scheme or port) in `.env` and rebuild.
Historical: network `0.5.0` made `ota_url` optional for `WifiMqttDevice` (ADR 014 amendment), prefilled `dev_name` from the configured `device_name`, and re-rendered a rejected `POST /save` through `load_prefill` instead of an empty form.
Before that, empty OTA-URL and device-name fields made every submission fail with "N field error(s)" and wiped the whole form on each retry.

**Portal prefill values are chip-agnostic, so a `.env` client ID from one chip's onboarding leaks into the next chip's build.**
`justfile` (`set dotenv-load`) loads the single shared `.env` into every build and `scripts/chip-env.sh` resolves only `MCU`/`TARGET`, so flashing `idf_c3_rgb_clock` after the C6 onboarding prefilled the portal with `MQTT_CLIENT_ID=rgb-clock-c6` (found 2026-09-28 on the C3 mini1).
The client ID is in practice chip- and device-specific — two devices sharing one ID fight over the broker session.
Fix: overwrite the prefill on the portal before saving (no rebuild needed); long-term, per-chip `.env` files plus a `build.rs` fail-fast guard on client-ID-vs-`MCU` mismatch.
Superseded: neither firmware reads `MQTT_CLIENT_ID` any more ([ADR-007](adr/007-ddi-is-the-only-ota-path.md) for ESP-IDF; on esp-hal the client id is the device id since 2026-12-01).

**A `Stack protection fault` in task `main` right after `Provisioning event: Committed` is a 40-byte main-task stack overflow inside the network crate, not a provisioning failure.**
`ProvisioningSession::wait_committed` in `rustyfarian-esp-idf-network 0.5.0` does `guard.committed.clone()` on the caller's stack, and `Option<ProvisioningConfig>` is over a kilobyte of fixed-capacity `heapless` strings, which overruns `CONFIG_ESP_MAIN_TASK_STACK_SIZE=8000` after the portal's own frames.
The credentials are already persisted, and the `SW_CPU` reboot lands on the provisioned path, so the clock comes up and the crash is easy to miss; the firmware's own "Provisioning committed — restarting" line never prints.
The panic's stack-memory dump contains the freshly submitted Wi-Fi and MQTT secrets in clear text, so never paste it into an issue or commit.
Fix: `CONFIG_ESP_MAIN_TASK_STACK_SIZE=16384` in `sdkconfig.defaults` (applied 2026-09-27, verified on hardware after `just clean-idf`); upstream moved the clone off the caller's stack in network 0.6.0 (bug 002).
Symbolize a C6 dump with `riscv32-esp-elf-addr2line` from `~/.espressif/tools/esp-clang/*/esp-clang/bin/` against the release ELF; no `just` recipe wraps it yet.

**Registering `MqttBuilder::on_message` on the IDF tier silently starves `MqttHandle::receive()`: every message goes to the callback, and the async queue stays empty.**
At network `a53c434` the event loop calls `on_message` if one is set and only otherwise pushes to the `receive()` queue (`mqtt/mod.rs`, `Assembled::Message` arm); nothing warns.
An async app that awaits `receive()` next to a leftover `on_message` (here: the OTA command callback) never sees a tick.
Fix: drop `on_message` and route every topic from one receive loop (ADR-006 decision 7).

**lwIP SNTP started before the link has an address sets the clock only about 30 s after its start, or 75 s when the Wi-Fi join takes longer than 30 s.**
The first request fails at once because no DNS server is set yet, and `sntp_retry` then backs off from 15 s, doubling up to 150 s (`SNTP_RETRY_TIMEOUT`, with `CONFIG_LWIP_SNTP_MAX_SERVERS=1`); derived from the ESP-IDF v6.1 sources on 2026-12-04, not yet measured on a board.
Fix: `esp_idf_svc::sys::sntp_restart()` at link-up sends a fresh request within the 0 to 5 s startup delay; it hands the work to the TCP/IP task, so it is safe from any thread (`restart_sntp_at_link_up` in `src/ota/mod.rs`).
The wall clock survives `esp_restart` and an OTA reboot, and returns to 1970 only on a power-on reset.

---

## Toolchain & Dependencies

**When `rustyfarian-esp-idf-ws2812` and the network crates both depend on `pennant`, they must resolve to the same compiled `pennant` package or `WiFiManager<L: StatusLed>` fails to compile.**
`WiFiManager::new<L: StatusLed>` requires the `Ws2812Rmt` type to implement the `StatusLed` trait from the *same* compiled `pennant` package.
If the two crates pull `pennant` from different sources (e.g. one from git `v0.5.0`, the other from crates.io `v0.6.0`), Cargo produces two separate packages and the trait bound fails with a confusing type-mismatch error that names `pennant::StatusLed` twice.
Fix: ensure both crates resolve to the same `pennant` source and version. When `rustyfarian-esp-idf-ws2812 v0.6.0` (crates.io) is in use, pin `rustyfarian-network` to a commit that also resolves `pennant` from crates.io `v0.6`.

**When ws2812 crates move from git to crates.io, the `[patch]` key in `.cargo/config.toml` must change from `[patch."<git-url>"]` to `[patch.crates-io]`.**
Cargo's `[patch]` mechanism uses the source URL as the section key.
If the key is wrong, Cargo silently uses the published crates.io version instead of the local sibling repo and emits "patch was not used in the crate graph" warnings — local dev patches have no effect without a clear error.

**A `tmp/` subdirectory inherits the repo-root `.cargo/config.toml`, including its `[patch]` entries, and cannot remove them.**
Cargo merges every `.cargo/config.toml` from the working directory up to the filesystem root, so a scratch project under `tmp/` also gets `build.target`, `[env]` and `[unstable]` from the repo root.
A deeper config can repoint a patch entry to another path, but no syntax deletes it, so a build in `tmp/` still uses the sibling repo while the root patch is set.
Fix: build scratch variants in place and restore the files afterwards, or work outside the repo tree; `cargo -Zunstable-options config get patch` shows the merged value (verified 2026-11-29).
A `git worktree` of an older tag under `tmp/` hits the same merge: both configs' `rustflags` arrays are concatenated, so the esp-hal link gets `-Tlinkall.x` twice and fails with `memory.x: region 'ICACHE' already defined` (2026-12-11, v0.4.0 worktree); put the worktree beside the repo (`git worktree add ../rgb-clock-v040 v0.4.0`).

**`cargo deny` flags advisories on crates this firmware never compiles, because it scans the whole `Cargo.lock`, not the enabled-feature graph.**
`RUSTSEC-2023-0089` (`atomic-polyfill` unmaintained) fails `just deny` even though it sits behind the network crate's `lora` feature (`atomic-polyfill → heapless 0.7 → lorawan-device → juggler`), which we never enable (`features = ["wifi", "mqtt", "provisioning"]`).
`Cargo.lock` records feature-gated-off optional deps, and cargo-deny checks the full lockfile.
Fix: add a justified `[advisories] ignore` entry in `deny.toml` (note the chain + that it is never built), rather than chasing a non-existent compiled dependency.
Related: after migrating off git deps, empty `[sources] allow-git` — stale entries emit `unmatched-source` warnings since crates.io/local-path sources never match them.

**`rustyfarian-esp-idf-ws2812 0.7.0` declares `rust-version = "1.95"`, so the ws2812 0.7 wave fails with `requires rustc 1.95 or newer` on the older nightly pin — and staying on 0.6 instead fails the `pennant 0.7` trait bound once network moves.**
The ws2812 crates, `esp-idf-hal 0.47` / `esp-idf-svc 0.53`, the network pin, and the nightly must move as one wave (September 2026: `nightly-2025-12-01` → `nightly-2026-01-26`, which reports `1.95.0-nightly` and satisfies `1.95`).
The nightly is pinned in two places — `rust-toolchain.toml` and `.github/workflows/rust.yml` — and both must change together.
A locally installed rolling `nightly` of the right date is not the dated toolchain: rustup leaves a broken stub and every `rustc` call (including the justfile's `scripts/host-target.sh` backtick) fails with `missing manifest in toolchain`; run `rustup toolchain install nightly-YYYY-MM-DD` explicitly.
Verify the wave without the local `[patch]` redirects too (comment them out, rebuild, restore) — local builds otherwise test the sibling working trees, not the published crates and git rev CI uses.

**The macOS RAM disk at `/Volumes/RustBuilds` is shared by every rustyfarian project, so another repo's ESP-IDF target (several GiB each) can fill it and fail this build with `No space left on device (os error 28)`.**
The error surfaces as unrelated `could not compile core`/linker failures, and a toolchain bump rebuilds everything, so it usually hits during upgrades.
Check with `df -h /Volumes/RustBuilds` and `du -sh /Volumes/RustBuilds/targets/*/*`; build on disk meanwhile with `just --set idf_dir target <recipe>`, or remount a bigger RAM disk (24 GiB fits the full rgb-clock build with room to spare).

**`just clean-idf` cleans only the target `idf_dir` resolves to in that run, so an IDF tree built with the RAM disk off survives a clean while the RAM disk is mounted.**
`idf_dir` is the RAM disk path when it is mounted and `target` otherwise, and `RUSTBUILDS_RAMDISK=/nonexistent` also selects `target`.
After a T17 overlay measurement built in `./target`, `just clean-idf` removed nothing there, and HTTPS, MQTT SSL and `HAVE_TIME_DATE` stayed on in its `out/sdkconfig`, ready for the next on-disk build (2026-11-29).
Fix: clean the target the build used, e.g. `just --set idf_dir target clean-idf`, and check `out/sdkconfig` under `esp-idf-sys-*/` afterwards.

**RustRover's Cargo run configurations do not build what `just build` builds: they skip `.env` and use a different ESP-IDF tool install.**
`ESP_IDF_TOOLS_INSTALL_DIR` comes from `.cargo/config.toml` `[env]` (`global`) in the IDE, but the justfile exports `workspace` when the RAM disk is unmounted, and both write to `./target`.
Without `set dotenv-load`, the portal prefill (`WIFI_SSID`, `MQTT_*`) falls back to hardcoded defaults, and a Cargo "Run" config flashes the board via the `espflash flash --monitor` runner.
Fix: use a Shell Script run configuration that calls `just build` (login shell `/bin/zsh -l`), stored in the git-ignored `.idea/runConfigurations/` — `.run/` is tracked in this public repo.
"Sync Cargo changes" cannot be routed through `just`: it runs `cargo check --target riscv32imac-esp-espidf --all-targets` itself and fails with `CMake Error: The source ".../.espressif/esp-idf/..." does not match the source ".../.embuild/espressif/esp-idf/..."` when a `just` build already configured `./target`.
That failed build script also leaves no `esp-idf-sys` bindings, so RustRover flags `esp_idf_svc::sys` items with E0425 although `just verify-fw` passes.
Fix: uncomment `[build] target-dir = "target/ide"` in `.cargo/config.toml` locally and never commit it (CI's bare `cargo build` expects `./target`); every non-`just` cargo caller (RustRover, rust-analyzer, bare `cargo`) reads it, and the justfile always exports `CARGO_TARGET_DIR`, which overrides it.
Never move this folder: the ESP-IDF CMake cache stores absolute paths, so delete it and let the next sync rebuild it.

**The esp-hal wave (`esp-hal 1.2.2`, `esp-sync 0.3.0`, `esp-rom-sys`) does not compile on the repo's IDF pin `nightly-2026-01-26`: E0658 on `cfg_select`.**
Those crates use `cfg_select` as stabilised in Rust 1.95, and that January nightly predates the stabilisation although it already reports `1.95.0-nightly`.
Fix: the `*-hal` recipes run `cargo +esp` (espup's `esp` toolchain, 1.95, as in rustyfarian-knob); leave the IDF pin in `rust-toolchain.toml` alone.
See `docs/features/esp-hal-clock-v1.md`.

**The bare `archive` pattern in `.gitignore` ignores every `archive/` directory, including `docs/bugs/archive/` and `docs/features/archive/`.**
A doc already tracked stays tracked after `git mv`, but one filed and archived before its first commit is silently skipped by `git add` (bug 002, 2026-10-30).
Detect: `git status --short --ignored docs` lists such files as `!!`.
Fix (2026-10-30): the pattern is gone and the local dump it hid moved out of the repo; keep local material outside the worktree, not behind a broad ignore.

**The tier-parity traits (`NetworkLink`, `MqttClient`, `MqttMessage`) live only in `juggler`, so generic clock code needs a direct `juggler` dependency, at the exact source and rev of the network crates.**
Neither tier crate re-exports them at network `a53c434`; a `juggler` from another source or rev compiles as a different crate, and `WifiLink: NetworkLink` then fails like the `pennant` split above.
Check: `cargo tree -i juggler` must show exactly one source.

**`ubuntu-latest` is Ubuntu 26.04, whose `libxml2.so.16` breaks ESP-IDF v5.3.3's prebuilt `esp-clang` 16 (needs `libxml2.so.2`), so every `esp-idf-sys` CI build dies after about 2 minutes.**
The CI log shows only cargo's exit code 101; host jobs (tests, clippy, fmt, audit) stay green, and macOS builds of the same commit pass.
It first hit the `v0.3.0` release commit, because the 12 `device-name` commits since 2026-10-27 never ran in CI.
Fix: `runs-on: ubuntu-24.04` for the two firmware jobs in `rust.yml`, as rustyfarian-network `06c5bd2`; unpin only with an ESP-IDF upgrade.
Resolved 2026-11-12: ESP-IDF v5.5.6, then v6.1 the same day (see the next entry); the firmware jobs run on `ubuntu-latest` again, with an explicit libclang 21 install for bindgen (see the libclang 22 entry below).

**ESP-IDF v5.4 and later run on Ubuntu 26.04, because their `esp-clang` (18.1.2 in v5.4.3, 19.1.2 in v5.5.5) links LLVM statically and needs no `libxml2`.**
In v5.3.3 the `libxml2.so.2` dependency comes from the shared `libLLVM-16.so`; there `clang --version` fails, while 18 and 19 run, as tested in an `ubuntu:26.04` container on 2026-11-12.
`esp-idf-sys 0.38.1` always installs `esp-clang` for bindgen and has no opt-out, so the only fix in the repo is changing `ESP_IDF_VERSION` (the crate itself defaults to v5.5.5).
From v5.4, `libclang` is in a separate `esp-clang-libs` package that `esp-idf-sys` never installs, so bindgen falls back to `LIBCLANG_PATH`, the espup symlink, or the system `libclang`.

**Changing `ESP_IDF_VERSION` leaves the old CMake tree in `esp-idf-sys`'s `out/build`, so a reused `target/` fails with `include could not find requested file: .../esp-idf/<old version>/tools/cmake/toolchain-<chip>.cmake`.**
The `esp-idf-sys-<hash>` directory name ignores the IDF version, and `CMakeCache.txt` still points at the old toolchain file and gcc (`esp-13.2.0_20240530` for v5.3).
CI hit it on the v5.5.6 bump (2026-11-12) because `Swatinem/rust-cache` keys on `Cargo.lock` and rustc, not on the ESP-IDF pin in `.cargo/config.toml`.
Fix: the firmware jobs key the cache on `hashFiles('.cargo/config.toml', 'sdkconfig.defaults')`; locally, run `just clean-idf` after any IDF version or `sdkconfig.defaults` change.

**ESP-IDF v6.1 grew the C6 image from 1,789,488 (v5.5.6) to 1,834,432 bytes, 576 bytes short of the 0x1c0000 OTA slot; std's `backtrace` feature was the cheapest big win.**
`libespidf.map` in `esp-idf-sys`'s `out/build` is the final application's link map (it lists the Rust rlibs), so `python -m esp_idf_size --archives` from the IDF Python env attributes flash per archive.
Its `libesp_stdio.a` row (~60 KiB `.rodata.esp_stdio_register.str1.4`) is the program-wide merged string pool, not stdio.
`build-std-features = ["panic-unwind"]` (no `backtrace`) saved 152 KiB (gimli, addr2line, miniz_oxide, rustc-demangle); the Kconfig trims in `sdkconfig.defaults` saved 47 KiB more (2026-11-12).
`CONFIG_MBEDTLS_RSA_C=n` does not build on v6.1: TF-PSA-Crypto's default `crypto_config.h` enables `PSA_WANT_ALG_RSA_PSS` unconditionally, and ESP-IDF's `esp_config.h` only gates OAEP.
`CONFIG_MBEDTLS_TLS_SERVER=n` is silently ignored, because the role is the choice `MBEDTLS_TLS_MODE`; set `CONFIG_MBEDTLS_TLS_CLIENT_ONLY=y`.

**On Docker Desktop for Apple Silicon, GNU tar 1.35 in an amd64 `ubuntu:26.04` container cannot extract the `esp-clang` archives: `Cannot mkdir`/`Cannot create symlink`: `Function not implemented`.**
The amd64 emulation lacks a syscall that this tar uses, and the error appears on `overlayfs` and on `tmpfs` alike, so the result looks like a toolchain failure even though it isn't one.
Fix: install `python3` in the container and extract with `tarfile.open(...).extractall(filter='fully_trusted')`.
Bind mounts of repo paths fail with `mounts denied`, so pipe the probe script in with `docker run -i ... sh -s < script.sh`.

**A target directory outside the workspace (the macOS RAM disk) silently drops every `extra_components` declaration, so the ESP-IDF v6.1 build lacks `espressif/mqtt` and fails in `rustyfarian-esp-idf-network` (`esp_mqtt_client_stop` not found, no `esp_idf_svc::mqtt`).**
`esp-idf-sys` guesses the workspace as the parent of the target directory and runs `cargo metadata` there to read `[[package.metadata.esp-idf-sys.extra_components]]`.
On the RAM disk that directory has no `Cargo.toml`; the failure is downgraded to a build warning (`cargo metadata exited with an error: could not find Cargo.toml in /Volumes/RustBuilds/targets/idf`), visible only in `build/esp-idf-sys-*/output`.
Fixed 2026-12-04 with `CARGO_WORKSPACE_DIR = { value = "", relative = true }` in `.cargo/config.toml` `[env]`; the missing `sdkconfig.defaults` on the RAM disk had the same cause.
`esp-idf-sys` does not track `CARGO_WORKSPACE_DIR`, so a change takes effect only after `just clean-idf`; a partial rebuild also leaves a stale `esp-idf-svc` without its `mqtt` module.

**Every `just` call, even `just ci-wokwi prepare`, runs `rustc` first, so a CI job without a Rust setup step makes rustup install the pinned nightly from `rust-toolchain.toml`.**
`just` evaluates backtick variables at load time, and `host_target` shells out to `scripts/host-target.sh` (`rustc -vV`) whatever recipe runs.
Without rustup the recipe fails with `Failed to determine rustc host target` before its first line.
Fix: give such jobs `RUSTUP_TOOLCHAIN: stable` (the `wokwi` job has it since 2026-11-14), or a Rust setup step.

**`setup-esp-idf` exports `ESP_IDF_VERSION` and `ESP_IDF_TOOLS_INSTALL_DIR=global` through `GITHUB_ENV`, and a process variable beats a non-`force` `[env]` entry in `.cargo/config.toml`.**
So an IDF bump in `.cargo/config.toml` alone leaves CI building the old IDF, while the cache key, which hashes that file, still changes.
The tools dir does not leak: the justfile's `export ESP_IDF_TOOLS_INSTALL_DIR` overrides the action for every `just` recipe.
Fix: bump `IDF_VERSION` in `.github/workflows/rust.yml` together with `ESP_IDF_VERSION` in `.cargo/config.toml`.

**A throwaway `[patch]` to a crate extracted under `tmp/` fails with `` `workspace.package.version` was not defined ``, because Cargo makes it a member of this workspace.**
Path dependencies inside the workspace directory join it implicitly, so `version.workspace = true` resolves against our root, not the extracted crate's own workspace.
Fix: add `exclude = ["tmp"]` to `[workspace]` for the run, and restore `Cargo.toml` and `Cargo.lock` afterwards.
With `-Zbuild-std`, Cargo also prints `patch … was not used in the crate graph` for every config `[patch]` entry even when the patch applies; trust the `Compiling <crate> (<path>)` lines instead (T17, 2026-11-29).

**Turning on `CONFIG_ESP_HTTP_CLIENT_ENABLE_HTTPS` and `CONFIG_MQTT_TRANSPORT_SSL` adds only about 3.6 KiB, because mbedTLS and esp-tls are already linked with both off.**
Measured on the `ddi-lab` image with network `1976609` (2026-11-29): C3 1,641,232 bytes and C6 1,721,856 bytes with `CONFIG_MBEDTLS_HAVE_TIME_DATE=y` as well, both inside the 0x1c0000 slots.
To measure a Kconfig variant without editing `sdkconfig.defaults`, set `ESP_IDF_SDKCONFIG_DEFAULTS="<abs>/sdkconfig.defaults;<abs>/tmp/<overlay>"`; the shell value beats the non-`force` `[env]` entry, and later files win.
Check the result in `out/sdkconfig` under `esp-idf-sys`'s build directory.

**espflash 4.6.0 panics on a custom data subtype in `partitions.csv` (`0x40`, `0x99`), so every recipe that passes `--partition-table` breaks, not only the one being edited.**
ESP-IDF accepts those subtypes, which hides the problem until the next `just flash` or `save-image`.
Fix: use a named subtype espflash parses, such as `undefined` (0x06), and look the partition up by label; `just partition-espflash-check` round-trips the table through espflash in `verify` (ADR-008, 2026-11-30).

**The repo's `.sops.yaml` encrypts only YAML keys matching `^(.*_)?(key|pass|password|token|secret)$`, so a secret under any other key name is stored in plain text without a warning.**
A key such as `ap_password_previous` or `psk` would land unencrypted in `shared-secrets/`, which is safe only because the directory is git-ignored.
Fix: name every secret key to match the regex (`ap_password`, `pending_password`), and keep non-secret fields such as `device_id` deliberately outside it.

**An `esp_idf_*` cfg used in the firmware crate needs its own `cargo:rustc-check-cfg` line in `build.rs`, or `clippy -D warnings` fails with `unexpected cfg condition name`.**
`embuild::espidf::sysenv::output()` passes the cfg values of the options that are set, but declares none to rustc, so `cargo check` only warns and the lint gate fails later.
A cfg guard on an unset option also proves nothing by compiling: invert it once and confirm the `compile_error!` fires (done for `esp_idf_mbedtls_have_time_date` on 2026-12-04).

---

## OTA & Firmware Update

**A truncated or corrupted firmware image does not exercise bootloader rollback — it never reaches the bootloader.**
`OtaSession::fetch_and_apply` compares the streamed SHA-256 against the expected digest *before* calling `complete()`, which is the call that sets the boot partition.
A digest mismatch aborts the write and leaves the boot slot unchanged, so the device keeps running the old image and no rollback occurs.
Rollback fires only when a well-formed, correctly-hashed image is activated and then fails to call `esp_ota_mark_app_valid_cancel_rollback()` before the next reboot, moving the slot from `PENDING_VERIFY` to `ABORTED`.
`INVALID` is the state an *explicit* `esp_ota_mark_app_invalid_rollback_and_reboot()` sets, not the automatic path — the two are easy to conflate when reading a slot's state during a rollback demo.
Note also that withholding `mark_valid` does not itself reboot anything: something else must trigger the reset (a watchdog, a crash, or a power cycle) before the bootloader can act.
Fix: to demonstrate rollback, build a valid image that deliberately skips `mark_valid` and reboots; use the truncated image to demonstrate verify-before-swap instead.

**A cached bootloader silently disables rollback while every log line still looks healthy.**
`CONFIG_BOOTLOADER_APP_ROLLBACK_ENABLE=y` in `sdkconfig.defaults` only takes effect once the bootloader is rebuilt, and `mark_valid()` returns success against a rollback-disabled bootloader.
Fix: run `just clean-idf` after changing `sdkconfig.defaults`, and treat a passing `mark_valid()` as no evidence that rollback is armed.

**`espflash` writes its own bundled ESP-IDF v5.5.1 bootloader unless `--bootloader` is passed, so no `sdkconfig` bootloader setting in this repo currently reaches the device.**
`scripts/flash.sh` does not pass `--bootloader`, so the bootloader on the chip is never the one `esp-idf-sys` builds from `sdkconfig.defaults`, and it uses a 32 KB MMU page size against the v5.3.3 app's 64 KB.
Any bootloader-level feature — rollback above all — is therefore inert while the build logs look correct.
Fix: `scripts/flash.sh` now builds first and passes `--bootloader` plus `--ignore-app-descriptor`, resolving the path via `find_idf_bootloader` in `scripts/lib.sh`; `just bootloader-path` prints what it will use.
A second `esp-idf-sys-*` build directory makes that resolution ambiguous and is a hard error — run `just clean-idf`.

**App partition offsets must be 64 KiB aligned; 4 KiB alignment is only enough for data partitions.**
`gen_esp32part.py` rejects a misaligned `app` partition, even though the C6 maps flash in 32 KiB MMU pages at the default 2 MB flash size (`CONFIG_MMU_PAGE_SIZE=0x8000`; the C3 uses 64 KiB).
Fix: start the first app slot at the next `0x10000` boundary and accept the padding, rather than packing app partitions tightly behind `otadata`/`phy_init`.

**`uxTaskGetStackHighWaterMark` returns bytes on ESP-IDF, not the words the FreeRTOS docs and the generated binding comment describe.**
ESP-IDF's RISC-V and Xtensa ports define `portSTACK_TYPE` as `uint8_t` (`StackType_t = u8` in the `esp-idf-sys` bindings), so one unit is one byte; multiplying by four, as upstream FreeRTOS guidance suggests, overstates free stack fourfold and hides an imminent overflow.
The OTA worker logs this figure after every job to right-size `WORKER_STACK_BYTES`; read it as bytes and compare directly with `std::thread::Builder::stack_size`, which is also bytes.
Superseded by [ADR-007](adr/007-ddi-is-the-only-ota-path.md) for the MQTT OTA worker, which the firmware no longer has.

**Serial silence after an OTA job is expected, but it is not proof of health — a hung MQTT client looks exactly the same.**
Tick handling logs at `log::debug!` while the firmware prints only `info` and above, and a failed OTA job ends on the `OTA stack high-water mark` line without rebooting, so a healthy idle clock prints nothing.
The MQTT deadlock below is just as silent, so judge liveness only from outside the serial console: the ring keeps tracking the published time, and a fresh `ota/status` message still arrives.
Found 2026-09-28 on the ESP32-C3: silence after the `checksum_mismatch` step was healthy, silence after a malformed command was the deadlock.
Superseded by [ADR-007](adr/007-ddi-is-the-only-ota-path.md): the firmware no longer publishes `ota/status`, so liveness cannot be judged from it.

**`try_publish` from inside an `on_message` callback deadlocks the MQTT client for good; the ring freezes and only a reset recovers.**
`rustyfarian-esp-idf-network 0.5.0` runs `on_message` while the received event is still borrowed, and the ESP-IDF MQTT task waits for that event to be released while holding its API lock, so `enqueue` from the callback thread never returns.
Mechanism: `esp_mqtt_task` takes `MQTT_API_LOCK` per loop and dispatches on a no-task event loop; esp-idf-svc's handler blocks in `zerocopy::Channel::share` until the next `connection.next()`; `esp_mqtt_client_enqueue` takes the same lock.
No `publish dropped` warning appears (the call never returns an error), no ticks or commands are processed afterwards, and an already-valid slot never rolls back.
Hit 2026-09-28 on the ESP32-C3: one malformed `ota/command` made `OtaSubmitter::reject` hang the client (feature doc item 8 add-on check).
Fix: never publish from `on_message`; `try_send` the rejection to the `ota-reporter` thread, not the OTA worker (a `busy` rejection arrives exactly while the worker is blocked in a download) — the network crate itself subscribes from a spawned thread for the same reason.
Fixed 2026-09-28 (bug 001, verified on the C3).
The `Connected` event is dispatched under the same lock, so network 0.5.0's startup-message and `on_connect` enqueue share the hazard (unverified): do not enable `on_connect` or a startup topic without re-checking.
Upstream 0.5.1 (guard in git `511b37f`, ADR 017 in `4ac3d42`) fixes both paths: `MqttHandle` calls from any callback now fail fast with `WrongThread`, and `on_connect` runs on a helper thread — the rule "never publish from `on_message`" still holds.

**`CONFIG_RMT_ISR_IRAM_SAFE=y` stops the IDF clock at boot: `Ws2812Rmt::new` fails with `ESP_ERR_INVALID_ARG`.**
esp-idf-hal 0.47 `TxChannelDriver` registers a flash-resident `on_trans_done` callback, which ESP-IDF rejects when the RMT ISR is IRAM-safe (`E rmt: … on_trans_done callback not in IRAM`), so `app_main` returns and an OTA image with it never marks itself valid.
Leave the setting unset: with the default, a 12-LED ring stayed clean through a 17 s OTA download on the C3 (2026-11-01), and the bootloader rolled the broken image back on the next reset.
To judge ring glitches during OTA, publish identical ticks on a private `OTA_TICK_TOPIC`: a moving sweep looks like flicker by itself, and the shared `tick` publisher flips the image between two valid times.
Superseded by [ADR-007](adr/007-ddi-is-the-only-ota-path.md): `OTA_TICK_TOPIC` no longer exists.

---

## Clock Display

**At `DEFAULT_BRIGHTNESS = 10`, the cyan blend from overlapping hour and minute hands is visually indistinguishable from blue.**
When the current minute falls in the same 5-minute LED segment as the hour, both hands land on one LED: blue `(0,0,1)` + green `(0,1,0)` = cyan `(0,1,1)`, which renders as `(0, 10, 10)` after brightness scaling.
At that dim level the green component is imperceptible; the user sees "blue and red" and reports a missing green LED.
Fix: increase `DEFAULT_BRIGHTNESS` (30–50) so the cyan is perceptibly distinct from blue.

**LED 0 is the 1 o'clock position, so a ring check worked out "by eye" from the clock face is off by one LED.**
`hour_to_index(12)` is 11, and `minute_to_index` adds 55 before dividing by 5, so 12:34:56 lights LED 11 (hour), LED 5 (minute) and LED 10 (second) with no overlap.
Fix: derive expected LEDs for a hardware check from `clock_pure::render_time` or its tests, never from the face.

---

## Hardware

**Intermittent or briefly flashing LEDs on the WS2812 clock ring are more likely loose cables than firmware bugs.**
WS2812 strips use thin wires that fracture easily.
A momentary open circuit in the data chain causes all LEDs from that point onward to go dark or flash unexpectedly — while the firmware reports no errors and `just monitor` shows normal tick messages.
Diagnostic: flex the cable while watching the LEDs; if the symptom tracks movement, resolder or replace the wire.

**The remote bench names a board only from its deployed parts file, so `just bench-flash <part>` fails with `422 … is not attached or not verified` even when the probe reads that board's MAC.**
A part added to the rustyfarian-bench checkout's `deploy/ansible/parts.toml` reaches the bench only through `pi-provision`; until then `pi-boards` shows the MAC with an empty `NAME`.
`bench-flash` always sends `--part`, and the bench client refuses `--port` next to `--part`, so the recipe cannot fall back to the port.
Workaround (2026-11-25, a C3 on `/dev/ttyUSB0`): match the MAC from `pi-boards` against `parts.toml`, then run the bench's `pi-flash --port <port> <absolute image> --wait` on the image `bench-flash` saved under `tmp/bench/`.
A board "plugged in" that never shows as `/dev/cu.usb*` on the laptop may be on the bench Pi; `pi-boards` (no `--probe`) lists it without a reset.

**The `boot` bench check passes only on an erased board, so it must never be run on a provisioned fleet board.**
A board with a PSK and a Wi-Fi record fails the first step, and the erase that would make it pass wipes the PSK, the Wi-Fi record and the MQTT password.
Identify the board before any erase: the MAC is in the flash output, in `bench/<board>/results.jsonl` and in `just board-info` (2026-12-09: the "anonymous" C3 on USB was a provisioned fleet board).

**The remote bench cannot run the portal checks on a board that never got a PSK over USB: it writes no `portal_psk` sector, erases no NVS, presses no BOOT and has no Wi-Fi station.**
Its flash writes the bootloader, the table and the app partitions and leaves every other data partition alone, so a bench part has a portal PSK only if `just write-portal-psk` ran on it before it went to the bench.
2026-12-09: the bench's ESP32-C3 (`bench-esp32c3-mini1`) was planned for the esp-hal WPA2 portal checks and had no PSK on file, so the run moved to a board on the laptop's USB.
Ask the PSK store first, without touching a board: `just portal-check-secrets <clock> <any file>` answers `<clock> is not in …` when no PSK was ever written.
A "bench part" is on the bench host, not on the desk: a sheet for it uses `bench-boards`, `bench-flash` and `bench-submit`, never a local serial port.
Prepared and not yet run against the bench: `just bench-flash-hal-fleet`, `just bench-submit-hal-fleet` and the checks `c3-mini1/portal` and `c3-mini1/portal-reentry` (the BOOT press still needs a person at the bench).

---

## esp-hal Tier

**The async `Ws2812Rmt` garbles a 12-LED C3 ring even without Wi-Fi, because esp-hal 1.2.2 refills RMT memory from `TxFuture::poll`, not the ISR.**
A frame is 289 pulse codes on a 48-code channel, so each half-buffer refill has a ~30 µs deadline that executor wake-up latency misses at random.
Symptoms: flickering rainbow, stray green LEDs instead of the hands; Wi-Fi makes it worse, and `place-rmt-driver-in-ram` does not help.
The same board renders cleanly with the blocking driver inside `critical_section::with`, so it is not the unshifted 3.3 V data line.
Fix (2026-10-30, bug 002): `Ws2812RmtBlocking` with `set_pixels_slice` inside `critical_section::with`; ~0.4 ms interrupts off per frame, Wi-Fi unaffected.

**Busy-polling the async `TxFuture` inside a critical section garbles the ring once Wi-Fi is up, unless esp-hal's RMT driver runs from RAM.**
Upstream ws2812 `b2b2022` (`LongFramePolicy::CriticalSection`) did this; on the C3 (2026-11-01) the hands showed briefly, then collapsed to one green LED.
Bisected: clean with the radio never started, broken with Wi-Fi on with or without modem sleep, clean again with `ESP_HAL_CONFIG_PLACE_RMT_DRIVER_IN_RAM=true`.
The driver still returns `Ok`, and frame duration does not separate good from bad frames (clean and garbled both took ~840 µs), so only the ring or a logic analyser validates a WS2812 fix.
Upstream `3a1d3f8` puts its poll loop in RAM (`#[esp_hal::ram]`); with it the async path ran clean with Wi-Fi even without the esp-hal setting.
The blocking driver inside `critical_section::with` stays clean with the radio and needs no RAM placement; upstream's `set_pixels_slice_masked` is the same pattern and passed too.

**The hal clock sampled BOOT (GPIO9) once at ~250 ms after reset, too early to hit by hand (fixed: 2 s window).**
The IDF boot leaves ~500 ms before the same single-sample hook, and holding BOOT through reset enters ROM download mode instead.
Five manual RESET-then-BOOT attempts on 2026-10-30 never registered; the hook needs a sampling window.
Fix (2026-10-30, bug 003): `wait_for_press` polls GPIO9 for `BOOT_WINDOW_MS` (2000 ms) after the prompt; a press landed 0.86 s in on the C3.

**`just monitor` and `just run-hal` fail without a TTY (`Failed to initialize input reader`), so agents cannot read the serial log through them.**
Flashing still completes before the monitor fails.
Fix: `just monitor-log tmp/<name>.log` runs `espflash monitor --non-interactive` into a file.

**`just monitor-log` can die mid-session with `Error: × Broken pipe` while the board keeps running, so the log silently stops at the last boot.**
Presses and resets made after that never reach the file, and an unchanged log reads like a failed test (bug 003, 2026-10-30).
Fix: before trusting a missing line, check `pgrep -fl espflash` and the recipe's stderr; restart the capture (it resets the board once).
Pipe the file through a timestamping `tail -F` to measure boot windows, since `espflash` prints no host time.

**The esp-hal flash path uses espflash's default partition table, whose app partition runs from `0x10000` to the end of flash (4,128,768 bytes on 4 MB), so it covers the `portal_psk` sector at `0x3a0000`.**
The table therefore never stops a large esp-hal image from overwriting the PSK record, and a PSK write could corrupt such an image.
Fix: `scripts/check-hal-image-size.sh` (run by `just flash-hal`, alone as `just image-check-hal`) refuses an image that would reach `0x3a0000`; espflash's `App/part. size` line shows the default partition size (2026-12-01).

**The esp-hal fleet image reboot-loops on espflash's default partition table with `DDI runtime start failed: no OTA update partition: partition_not_found`.**
Its DDI runtime needs `otadata` and two OTA slots, and the default table has one `factory` app; the first sign is `read_hardware_facts: found no otadata partition`.
Fix (2026-12-09): `just flash-hal-fleet` passes `--ota-table` to `scripts/flash-hal.sh`, which writes `partitions.csv`, puts the app into `ota_0` and erases `otadata`.
Plain `just flash-hal` keeps the default table, because the default image has no OTA.

**The esp-hal portal access point is named one lower than the device id: `Rustyfarian-ABCC` for `rgb-clock-abcd`.**
ESP-IDF names the access point after the SoftAP MAC (the base MAC with its last byte plus one); the esp-hal tier's `softap_mac()` reads the base MAC itself.
The device id follows the ESP-IDF rule on both tiers on purpose, so one board keeps one broker account, and only the network name differs.
Upstream saw the same on 2026-10-30 (`…ABCD` under ESP-IDF, `…ABCC` under esp-hal on one board), so it is a tier difference, not a bug.
Symptom (2026-12-09): the ring pulses amber and the serial log says `Provisioning AP "Rustyfarian-ABCC" up`, while `just portal-open abcd` looks for `Rustyfarian-ABCD`.
Fix: `PORTAL_SSID=Rustyfarian-ABCC just portal-open abcd`; the `portal-check-*` recipes take the same variable.

**An esp-hal image booted by an update offers no BOOT re-entry until its slot is marked valid.**
The re-entry prompt is printed only at boot and only when the running slot is not `PendingVerify`, so a press during the first minutes after a DDI update does nothing.
Wait for `[ota] image <version> is healthy; the slot is marked valid`, press RESET, then BOOT briefly (2026-12-09, esp-hal 0.4.13 on a C3: `Running slot OTA state: Valid`, then the prompt).
On esp-hal `GET /status` answers with the portal page, not with a JSON status as on ESP-IDF.

**An esp-hal board provisioned by rgb-clock v0.4.0 resets every 3 s after a USB flash of a network 0.10 image, with `Failed to open the NVS partition`.**
The 0.9 provisioning store kept its old TLV record at `0x9000`/`0x6000`, the `nvs` offset; network 0.10 mounts `nvs` in ESP-IDF's format, refuses that record as `Unreadable::Foreign` and never migrates it (upstream ADR 029).
Upstream characterises exactly this layout in `today_a_0_9_0_store_at_the_nvs_offset_is_refused_and_an_nvs_erase_clears_it`; the firmware never erases a refused store, so the loop needs a cable.
Fix (2026-12-11): `just erase-nvs` erases only the `nvs` row (same offset in `partitions.csv` and espflash's default table) and keeps the portal PSK, then provision again over the portal; `erase-flash` would remove the PSK too.
The pure refusal is characterised upstream but not yet seen on a board.
Seen on the C3 on 2026-12-11: a v0.4.0 board whose `nvs` still held ESP-IDF NVS pages from earlier 0.10 images is accepted instead, logs `Not provisioned — entering SoftAP provisioning` and opens the portal (upstream's `today_an_old_tlv_record_beside_valid_nvs_pages_is_left_alone_…`); the v0.4.0 record, credentials included, stays on flash until `just erase-nvs`.

**An esp-hal fleet image provisioned with an empty MQTT password stays on the rainbow: `ERROR - Provisioned record has no MQTT password; the fleet broker has no anonymous access`.**
Wi-Fi, SNTP and DDI come up, but the image never builds its MQTT session, so no tick arrives; `portal-submit` saves an empty password when the prompt is skipped (2026-12-11, v0.5.0 acceptance).
Fix: BOOT re-entry (the slot must be `Valid`), then submit again with the password of the device's broker account and the DDI token, for example with the `PORTAL_*` values from the SOPS dotenv through `sops exec-env`.

---

## Host Script Tests

**A test fake that rewrites a shared executable in place (`cat > file`) hands a truncated, empty script to any concurrent run that executes it mid-rewrite.**
In `portal-psk-tests.sh` the four-run lock race made the fake `cargo` rebuild the fake encoder while other runs used it, so about one run in eight got a 0-byte sector ("did not produce a 4096-byte sector"), and only intermittently.
Eight full suite runs never reproduced it; a direct stress loop of 12 concurrent rebuild-and-run pairs did (47 of 360).
Fix: write the fake to a temporary file beside the target and `mv -f` it into place, so a running process keeps a complete file (2026-12-01).

**macOS `networksetup -setairportnetwork` prints an error for every failed join, so "any output" does not prove that a wrong passphrase was refused.**
`You cannot join a network when Wi-Fi power is off` and `Could not find network …` mean the access point was never tried; only `Failed to join network …` is a refusal.
The first version of `scripts/portal-check.sh refusal` counted any output as a pass and would have passed with the laptop's Wi-Fi off (2026-12-09).
Fix: pass only on `Failed to join`, report everything else as `UNCLEAR` and exit non-zero.

---

## Wokwi Simulation

**`save-to` in Wokwi CI scenario files resolves relative to the scenario file, not the project root.**
A scenario at `wokwi/test-startup.yaml` with `save-to: ../screenshots/foo.png` writes to `screenshots/foo.png` at the project root — not `./screenshots/foo.png` relative to whatever directory the CI runner uses.
Keep `save-to` paths relative to the scenario file when authoring new scenarios.

**A `wokwi` job that fails with "serial log is missing or empty" and a tiny `wokwi-screenshots` artifact means Wokwi refused to simulate, usually for quota.**
The free plan gives 50 CI minutes in a rolling 30-day window with no reset date, and `wokwi-cli` exits with `API Error: You have used up your Free plan monthly CI minute quota` before it writes any serial output.
A scenario that times out burns its full `timeout` on every run, so a broken `wait-serial` empties the quota in about 15 runs.
Read the scenario step log before touching the scenarios; a real scenario failure leaves a serial log.

**The `wait-serial` strings in `wokwi/*.yaml` are a contract with firmware log lines, and `continue-on-error` hid a broken one for weeks.**
`74bba35` removed the rainbow start line, both scenarios timed out from then on, and the job stayed green because the check step only printed warnings.
`scripts/wokwi-check.sh` now decides the job result: it fails on a non-`success` outcome, a missing log, a missing `No portal PSK` line, a panic marker, a pulse error or a second `rst:0x` banner.
Change `No portal PSK` (`src/main.rs`) or `Starting provisioning indicator` (`src/rgb_clock.rs`) only together with the scenarios.
