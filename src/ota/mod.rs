//! The lab image's DDI client: the clock's identity, timings and health predicate,
//! wired into the upstream DDI runtime. Compiled only with the `ddi-lab` feature;
//! the default image carries no OTA code (`docs/adr/007-ddi-is-the-only-ota-path.md`).
//!
//! Everything else lives upstream in `rustyfarian_esp_idf_network::ota::ddi`: the
//! polling worker, the download thread, the persisted attempt and rollback records,
//! boot reconciliation, the health policy around our predicate, and the feedback
//! the server receives over HTTPS. Nothing is published over MQTT.
//!
//! The image talks to the DDI server over `https://` only (ADR-010). The fleet root R1
//! ([`FLEET_ROOT_R1_PEM`]) is the one certificate it trusts; upstream attaches no CA
//! bundle, keeps the host name check on and never falls back to `http://`, and with the
//! `ota-ddi-insecure-http` feature off it refuses an `http://` base URL. The image's MQTT
//! session is `mqtts://` with the same anchor, to the broker compiled in
//! ([`Lab::broker`], ADR-011). Upstream's own clock gates only know a fixed 2024 floor,
//! so [`Lab::await_clock`] holds both TLS clients back until the wall clock has reached
//! the build-time floor: `main` builds the MQTT session only after it. The only MQTT
//! part of DDI is the nudge topic, which asks the worker for an early poll; the hook only
//! compares the topic and sets a flag, and runs on the app task, never inside an
//! MQTT callback (ADR 005).
//!
//! Hook order, as the upstream module docs require: [`open_records`] early in
//! `main`, [`Lab::prepare`] before Wi-Fi, [`Lab::await_clock`] before the MQTT session,
//! then [`Lab::run`] once the clock app is spawned. On the portal path, [`roll_back_if_pending_before_portal`] runs first, so a
//! pending image never waits in the portal. The token is a secret: it is never logged, only "missing" or "invalid".

pub mod policy;

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use anyhow::Context;
use clock_app::Hooks;
use clock_pure::{
    ddi_start_gate, encode_tick_ms, is_wall_clock_set, parse_fleet_broker, DdiStartGate,
    FleetBroker,
};
use esp_idf_svc::ota::EspOta;
use rustyfarian_esp_idf_network::mqtt::MqttHandle;
#[cfg(feature = "unhealthy")]
use rustyfarian_esp_idf_network::ota::ddi::DeadlineAction;
use rustyfarian_esp_idf_network::ota::ddi::{
    DdiHandle, DdiNudge, DdiRuntime, DdiSettings, DdiToken, DdiTransportConfig, RestartFn,
    TrustAnchor,
};
#[cfg(feature = "unhealthy")]
use rustyfarian_esp_idf_network::ota::RollbackReason;
use rustyfarian_esp_idf_network::ota::{
    read_hardware_facts, url_for_log, BusyRetry, SlotState, Version, TARGET_CHIP,
};
use rustyfarian_esp_idf_network::provisioning::ProvisioningConfig;
use rustyfarian_esp_idf_network::wifi::WiFiManager;

use self::policy::HealthSignals;

pub use rustyfarian_esp_idf_network::ota::ddi::{open_records, Records};

// Upstream refuses `https://` and `mqtts://` at boot without certificate validity dates,
// without the esp-mqtt TLS transport, or with the test-only switch that skips the server
// certificate check; fail the build instead, so no such image exists.
#[cfg(any(
    not(esp_idf_mbedtls_have_time_date),
    not(esp_idf_mqtt_transport_ssl),
    esp_idf_esp_tls_skip_server_cert_verify
))]
compile_error!(
    "the ddi-lab image needs CONFIG_MBEDTLS_HAVE_TIME_DATE=y, CONFIG_MQTT_TRANSPORT_SSL=y and no CONFIG_ESP_TLS_SKIP_SERVER_CERT_VERIFY (sdkconfig.defaults): without the first mbedTLS ignores certificate validity dates, without the second esp-mqtt cannot talk TLS"
);

/// The DDI server base URL with the tenant path, baked in by `build.rs`, which
/// refuses a lab build without it or with a scheme other than `https://`.
const DDI_BASE_URL: &str = env!("DDI_BASE_URL");
/// The broker the image dials over mqtts, from `build.rs` (`FLEET_MQTT_HOST`, required
/// for a lab build). The broker stored by the portal is ignored (ADR-011).
const FLEET_MQTT_HOST: &str = env!("FLEET_MQTT_HOST");
/// The broker's TLS port, from `build.rs` (`FLEET_MQTT_PORT`, default 8883).
const FLEET_MQTT_PORT: &str = env!("FLEET_MQTT_PORT");
/// The fleet root R1, the image's one trust anchor (ADR-010), with the trailing NUL the
/// TLS stack needs. `build.rs` reads it from `FLEET_ROOT_CERT` (default
/// `certs/fleet-root-r1.crt`), refuses any file but R1 by its pinned fingerprint and stages
/// it in `OUT_DIR`.
const FLEET_ROOT_R1_PEM: &str = concat!(
    include_str!(concat!(env!("OUT_DIR"), "/fleet-root.crt")),
    "\0"
);
/// `Cargo.toml` package version, only to flag an override in the log.
const PACKAGE_VERSION: &str = env!("CARGO_PKG_VERSION");

/// The board name the configData reports. PROVISIONAL: the fleet has not named boards yet.
#[cfg(mcu = "esp32c3")]
const BOARD: &str = "c3-devkit";
#[cfg(mcu = "esp32c6")]
const BOARD: &str = "c6-devkitc1";

/// Demo build: fail fast so the bootloader rollback is visible within the demo.
#[cfg(feature = "unhealthy")]
const UNHEALTHY_FAILURE_DEADLINE: Duration = Duration::from_secs(15);

/// Granularity of the wait for the link in [`Lab::run`].
const LINK_WAIT_STEP: Duration = Duration::from_millis(500);
/// How long after link-up an unset wall clock is worth one WARN: SNTP answers within its
/// 5 s startup delay when the server is reachable.
const CLOCK_UNSET_WARN_AFTER: Duration = Duration::from_secs(10);
/// How long the DDI runtime start waits for the MQTT session's first connect, so the two
/// TLS handshakes do not run at the same time. A handshake takes about 2 s. The wait
/// also ends at the health failure deadline when it began before it.
const MQTT_FIRST_CONNECT_WAIT: Duration = Duration::from_secs(15);

/// Pause before the restart in [`restart_after_failed_start`]: long enough to read the
/// refusal on serial, and it keeps a broken image from spinning.
const RESTART_DELAY: Duration = Duration::from_secs(5);

/// A lab image that fails to start (peripherals, provisioning store, portal, DDI client),
/// or a pending image whose explicit rollback failed ([`roll_back_if_pending_before_portal`]),
/// must not sit idle: returning from `main` only ends the main task, so a pending image
/// would stay unverified until someone resets the board. Restarting lets the bootloader
/// roll a pending image back to the previous one; an image flashed over serial restarts
/// until it is fixed.
pub fn restart_after_failed_start(error: &anyhow::Error) -> ! {
    log::error!(
        "Lab image cannot start: {error:#}; restarting in {} s",
        RESTART_DELAY.as_secs()
    );
    std::thread::sleep(RESTART_DELAY);
    esp_idf_svc::hal::reset::restart()
}

/// Rolls the running image back when it is pending verification; `why` goes into the
/// ERROR line. Returns only when it is not pending (`Ok`) or its slot state cannot be
/// read (`Err`).
///
/// The image marks its slot invalid and reboots, which every bootloader honours, even
/// one built without rollback support (see lore "OTA & Firmware Update"); only when
/// that fails, e.g. with no valid previous slot, does it fall back to
/// [`restart_after_failed_start`].
fn roll_back_if_pending(why: &str) -> Result<(), impl std::fmt::Debug> {
    match read_hardware_facts(BusyRetry::default()) {
        Ok(facts) if facts.running_state == SlotState::PendingVerify => {
            log::error!("The running image is pending verification and {why}; rolling back");
            // Returns only when the rollback failed.
            let error = match EspOta::new() {
                Ok(mut ota) => anyhow::Error::from(ota.mark_running_slot_invalid_and_reboot()),
                Err(e) => anyhow::Error::from(e),
            };
            restart_after_failed_start(&error.context("rollback of the pending image failed"));
        }
        Ok(_) => Ok(()),
        Err(e) => Err(e),
    }
}

/// Rolls a pending image back instead of letting it open the portal.
///
/// The portal waits without a deadline and the health policy runs only on the clock
/// path, so a pending image in the portal would stay unverified until someone resets
/// the board ([`roll_back_if_pending`]). An image flashed over serial is not pending and
/// reaches the portal. An unreadable slot state counts as not pending, so a read
/// error never locks a fresh board out of provisioning.
///
/// Returns whether the slot state was read: `false` means the image may still be
/// pending, so a caller must not take an irreversible step such as erasing the
/// stored record.
pub fn roll_back_if_pending_before_portal() -> bool {
    match roll_back_if_pending("needs the portal, which has no deadline") {
        Ok(()) => true,
        Err(e) => {
            log::warn!("Cannot read the running slot state ({e:?}); opening the portal");
            false
        }
    }
}

/// Whether the wall clock has reached the build-time floor, so TLS may judge certificate
/// dates against it.
fn wall_clock_set() -> bool {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    is_wall_clock_set(now, crate::clock_floor_secs())
}

/// Restarts SNTP when the link gets an address.
///
/// The app starts SNTP before Wi-Fi is up. lwIP's first request then fails at once (no
/// DNS server yet) and the next ones follow only about 30 s and 75 s later, so a slow
/// join would spend most of the health deadline waiting for the clock. A restart sends a
/// fresh request within the 5 s startup delay. Safe from any thread: `sntp_restart`
/// hands the work to the TCP/IP task.
fn restart_sntp_at_link_up() {
    // SAFETY: no preconditions; returns `false` when SNTP is not running.
    if !unsafe { esp_idf_svc::sys::sntp_restart() } {
        log::warn!("SNTP is not running at link-up; the wall clock stays unset");
    }
}

/// The stored DDI target token, or why it cannot be used.
///
/// The error text never carries the token. A missing or malformed token sends the
/// device back to the portal, which requires it under the DDI identity rule.
pub fn token(config: &ProvisioningConfig) -> anyhow::Result<DdiToken> {
    let text = match config.ddi_token() {
        Ok(Some(text)) => text,
        Ok(None) => anyhow::bail!("no DDI token stored (missing)"),
        Err(_) => anyhow::bail!("the stored DDI token is invalid"),
    };
    DdiToken::parse(text).map_err(|_| anyhow::anyhow!("the stored DDI token is invalid"))
}

/// Logs the NVS usage of the default partition once at boot, to judge from serial
/// whether the records and the provisioning store leave room.
pub fn log_nvs_stats() {
    let mut stats = esp_idf_svc::sys::nvs_stats_t::default();
    // SAFETY: a null partition name selects the default NVS partition and `stats` is a
    // valid, writable out-parameter for the duration of the call.
    let err = unsafe { esp_idf_svc::sys::nvs_get_stats(core::ptr::null(), &mut stats) };
    if err == esp_idf_svc::sys::ESP_OK {
        log::info!(
            "NVS entries: used={} free={} total={}",
            stats.used_entries,
            stats.free_entries,
            stats.total_entries
        );
    } else {
        log::warn!("NVS statistics unavailable (esp_err {err})");
    }
}

/// What the clock path needs from the early boot steps in `main`.
pub struct LabBoot {
    /// The record store, or why it could not be opened; the clock path refuses
    /// to start without it.
    records: anyhow::Result<Records>,
    /// Captured first in `main`: the health dwell and deadline are measured from it.
    booted_at: Instant,
}

impl LabBoot {
    /// Opens the record store, which also notes the boot slot so the note survives a
    /// crash later in this boot. Kept as a `Result`: the provisioning paths must not
    /// depend on it.
    pub fn open(booted_at: Instant, nvs: &rustyfarian_esp_idf_network::nvs::NvsPartition) -> Self {
        let records = open_records(nvs).context("failed to open the OTA records");
        if let Err(e) = &records {
            log::error!("{e:#}");
        }
        Self { records, booted_at }
    }
}

/// The lab state of a clock boot: the DDI runtime before it starts, plus the facts
/// the health predicate and the nudge hook share with the clock app.
pub struct Lab {
    runtime: DdiRuntime,
    records: Records,
    booted_at: Instant,
    /// The health policy's failure deadline, counted from boot.
    failure_deadline: Duration,
    health: Arc<HealthSignals>,
    /// Link readiness (associated with an IP) for the health predicate and the
    /// start of the runtime; the manager itself moves to the app thread.
    wifi_ready: Arc<AtomicBool>,
    /// The fleet root R1, for the DDI transport and the MQTT session alike.
    trust_anchor: TrustAnchor,
    /// The compiled-in broker of the MQTT session.
    broker: FleetBroker<'static>,
    /// Whether the first link-up has been logged, by either wait.
    link_logged: bool,
}

impl Lab {
    /// Builds the runtime from the stored device name and token. Runs before Wi-Fi;
    /// a refusal here is a startup error, which restarts the device
    /// ([`restart_after_failed_start`]), so a pending slot rolls back.
    pub fn prepare(
        early: LabBoot,
        version: &str,
        device_name: &str,
        token: DdiToken,
    ) -> anyhow::Result<Self> {
        if version != PACKAGE_VERSION {
            log::warn!(
                "Firmware version override in effect: reporting {version} (package {PACKAGE_VERSION})"
            );
        }
        log::info!(
            "DDI running version {version}, target {TARGET_CHIP}, board {BOARD}, device id {device_name}, base URL {}",
            url_for_log(DDI_BASE_URL)
        );
        let running = Version::parse(version)
            .map_err(|e| anyhow::anyhow!("firmware version {version:?} does not parse: {e}"))?;
        #[cfg_attr(not(feature = "unhealthy"), allow(unused_mut))]
        let mut settings = DdiSettings::new(running, BOARD)
            .map_err(|e| anyhow::anyhow!("DDI settings refused: {e}"))?;
        #[cfg(feature = "unhealthy")]
        {
            settings.timings.health.failure_deadline = UNHEALTHY_FAILURE_DEADLINE;
            settings.timings.health.deadline_action =
                DeadlineAction::NoteAndRestart(RollbackReason::Unhealthy);
        }
        let failure_deadline = settings.timings.health.failure_deadline;
        let trust_anchor = TrustAnchor::from_pem(FLEET_ROOT_R1_PEM.as_bytes())
            .map_err(|e| anyhow::anyhow!("fleet root R1 refused as the trust anchor: {e}"))?;
        // `build.rs` refused a bad value with the same parser, so this cannot fail.
        let broker = parse_fleet_broker(Some(FLEET_MQTT_HOST), Some(FLEET_MQTT_PORT))
            .map_err(|e| anyhow::anyhow!("compiled-in broker refused: {e}"))?;
        log::info!("Fleet broker mqtts://{}:{}", broker.host, broker.port);
        let transport = DdiTransportConfig::new(DDI_BASE_URL, device_name, token)
            .with_trust_anchor(trust_anchor);
        let restart: RestartFn = Arc::new(|| {
            // The restart after a download: the heap minimum now covers the TLS download.
            crate::log_heap("before the OTA restart");
            esp_idf_svc::hal::reset::restart()
        });
        let runtime = DdiRuntime::new(settings, transport, restart)
            .map_err(|e| anyhow::anyhow!("DDI runtime refused: {e}"))?;
        let LabBoot { records, booted_at } = early;
        Ok(Self {
            runtime,
            records: records?,
            booted_at,
            failure_deadline,
            health: Arc::new(HealthSignals::default()),
            wifi_ready: Arc::new(AtomicBool::new(false)),
            trust_anchor,
            broker,
            link_logged: false,
        })
    }

    /// The fleet root R1 as the MQTT session's trust anchor, the same one DDI uses.
    pub fn trust_anchor(&self) -> TrustAnchor {
        self.trust_anchor
    }

    /// The broker the MQTT session dials, instead of the one the portal stored.
    pub fn broker(&self) -> FleetBroker<'static> {
        self.broker
    }

    /// Follows the link's ready state for the health predicate and the runtime start.
    pub fn watch_link(&self, wifi: &WiFiManager) {
        let ready = Arc::clone(&self.wifi_ready);
        // Seed only `true`: the sink may already have stored a newer value from the
        // reconnect worker, and a stale `false` snapshot must not overwrite it.
        if wifi.subscribe_ready(move |ready_now| ready.store(ready_now, Ordering::Relaxed)) {
            self.wifi_ready.store(true, Ordering::Relaxed);
        }
    }

    /// The topic to subscribe so the server side can ask for an early poll.
    pub fn nudge_topic(&self) -> String {
        self.runtime.nudge_topic().to_owned()
    }

    /// The app hooks: the health freshness signal and the nudge intake.
    pub fn hooks(&self) -> LabHooks {
        LabHooks {
            booted_at: self.booted_at,
            health: Arc::clone(&self.health),
            nudge: self.runtime.nudge(),
        }
    }

    /// Logs the first link-up of this boot once, whichever wait sees it.
    fn note_link(&mut self, link_up: bool) {
        if link_up && !self.link_logged {
            self.link_logged = true;
            log::info!(
                "Link up {} s after boot",
                self.booted_at.elapsed().as_secs()
            );
        }
    }

    /// Blocks until the wall clock has reached the build-time floor. Call it before the
    /// MQTT session is built: neither TLS client may exist below the floor, because TLS
    /// would judge certificate dates against a clock that is not a date, and upstream's
    /// own gates only know a fixed 2024 floor.
    ///
    /// The wait is decided by [`ddi_start_gate`]. SNTP restarts at every link-up while
    /// the clock is unset. With the clock still unset at the health failure deadline a
    /// pending image rolls back here, with no TLS connection made, and a valid image
    /// keeps waiting without a bound: it shows no time until the clock is set, since the
    /// tick needs the session. An unset clock is named by one WARN 10 s after link-up and
    /// one at the deadline.
    pub fn await_clock(&mut self) {
        let deadline = self.failure_deadline;
        let mut link_was_up = false;
        let mut link_up_since = None;
        let mut unset_warned = false;
        let mut slot_settled = false;
        let mut slot_warned = false;
        loop {
            let link_up = self.wifi_ready.load(Ordering::Relaxed);
            let clock_set = wall_clock_set();
            self.note_link(link_up);
            // Every link-up while the clock is unset, so a link that dropped before SNTP
            // answered does not wait out lwIP's backoff either.
            if link_up && !link_was_up {
                link_up_since = Some(Instant::now());
                if !clock_set {
                    restart_sntp_at_link_up();
                }
            }
            link_was_up = link_up;
            // The link plays no part here: the session and the runtime wait for it themselves.
            match ddi_start_gate(true, clock_set, self.booted_at.elapsed() >= deadline) {
                DdiStartGate::Start => break,
                DdiStartGate::Wait => {}
                DdiStartGate::ClockUnsetAtDeadline if slot_settled => {}
                // Returns only for an image that is not pending, or whose slot state is
                // unreadable; an unreadable state is read again on every step, so a
                // pending image is not left unverified by one failed read.
                DdiStartGate::ClockUnsetAtDeadline => match roll_back_if_pending(
                    "the wall clock is still unset at the health failure deadline",
                ) {
                    Ok(()) => {
                        slot_settled = true;
                        log::warn!(
                            "Wall clock still below the build-time floor at the health failure deadline ({} s); MQTT and the DDI runtime start once it is set",
                            deadline.as_secs()
                        );
                    }
                    Err(e) if !slot_warned => {
                        slot_warned = true;
                        log::warn!(
                            "Wall clock still below the build-time floor at the health failure deadline ({} s) and the running slot state is unreadable ({e:?}); retrying",
                            deadline.as_secs()
                        );
                    }
                    Err(_) => {}
                },
            }
            if !unset_warned
                && link_up
                && link_up_since.is_some_and(|since| since.elapsed() >= CLOCK_UNSET_WARN_AFTER)
            {
                unset_warned = true;
                log::warn!(
                    "Wall clock still below the build-time floor {} s after link-up; no mqtts or https connection starts until it is set",
                    CLOCK_UNSET_WARN_AFTER.as_secs()
                );
            }
            std::thread::sleep(LINK_WAIT_STEP);
        }
        log::info!(
            "Wall clock at or above the build-time floor {} s after boot",
            self.booted_at.elapsed().as_secs()
        );
    }

    /// Starts the runtime, then runs the health policy on the calling (main) thread until
    /// it settles. Keep the returned handle alive: dropping it is not part of the
    /// runtime's contract.
    ///
    /// The wall clock is set by now ([`Lab::await_clock`]). The start waits for the link
    /// (a poll before it fails and backs off by the poll interval) or for the health
    /// failure deadline, whichever comes first; at the deadline the policy must still run
    /// to roll a pending image back. With the link up it also waits, for at most
    /// [`MQTT_FIRST_CONNECT_WAIT`] and never across the deadline, for the MQTT session, so
    /// the two TLS handshakes do not overlap on the heap. Later polls and reconnects are
    /// not kept apart.
    ///
    /// # Errors
    ///
    /// The runtime cannot start (partition or thread); with no handle a pending image
    /// is not marked valid, and the caller restarts so the bootloader aborts it.
    pub fn run(mut self, mqtt: &MqttHandle) -> anyhow::Result<DdiHandle> {
        let deadline = self.failure_deadline;
        loop {
            let link_up = self.wifi_ready.load(Ordering::Relaxed);
            self.note_link(link_up);
            let deadline_passed = self.booted_at.elapsed() >= deadline;
            if ddi_start_gate(link_up, true, deadline_passed) == DdiStartGate::Start {
                break;
            }
            std::thread::sleep(LINK_WAIT_STEP);
        }
        let Self {
            runtime,
            records,
            booted_at,
            health,
            wifi_ready,
            ..
        } = self;
        if wifi_ready.load(Ordering::Relaxed) {
            let waiting = Instant::now();
            // Before the deadline the wait must not push a pending image's verdict past
            // it; after it (a clock that came late) nothing is left to protect.
            let before_deadline = booted_at.elapsed() < deadline;
            while !mqtt.is_connected()
                && waiting.elapsed() < MQTT_FIRST_CONNECT_WAIT
                && (!before_deadline || booted_at.elapsed() < deadline)
            {
                std::thread::sleep(LINK_WAIT_STEP);
            }
            if mqtt.is_connected() {
                log::info!(
                    "MQTT session up {} s after boot",
                    booted_at.elapsed().as_secs()
                );
            } else {
                log::warn!(
                    "MQTT session not up {} s after boot; starting the DDI runtime without it",
                    booted_at.elapsed().as_secs()
                );
            }
            log::info!(
                "Starting the DDI runtime {} s after boot",
                booted_at.elapsed().as_secs()
            );
        } else {
            log::warn!(
                "Link down past the health failure deadline ({} s), starting the DDI runtime anyway {} s after boot",
                deadline.as_secs(),
                booted_at.elapsed().as_secs()
            );
        }
        let handle = runtime.start(records)?;
        log::info!("Setup complete, running the DDI health policy on the main thread");
        // Returns at once unless the running slot is pending verification; otherwise
        // marks it valid once healthy or rolls back at the deadline.
        let verdict = handle.run_health_policy(
            booted_at,
            policy::healthy(booted_at, &health, mqtt, &wifi_ready),
        );
        log::info!(
            "DDI health policy finished: {verdict:?}; stack marks {:?}",
            handle.stack_high_water()
        );
        crate::log_heap("after the DDI health policy");
        Ok(handle)
    }
}

/// Tier hooks of the shared clock app: the health signal and the nudge intake.
pub struct LabHooks {
    booted_at: Instant,
    health: Arc<HealthSignals>,
    nudge: DdiNudge,
}

impl Hooks for LabHooks {
    fn tick_rendered(&mut self, _at: embassy_time::Instant) {
        // Freshness signal for the health policy: when the last tick was received,
        // parsed and rendered. Never 0, which means "no tick yet".
        let since_boot = u64::try_from(self.booted_at.elapsed().as_millis()).unwrap_or(u64::MAX);
        self.health
            .last_tick_ms
            .store(encode_tick_ms(since_boot), Ordering::Relaxed);
    }

    /// Flag only (ADR 005): the nudge compares the topic and wakes the worker, and
    /// nothing is published from here.
    fn other_message(&mut self, topic: &str, _payload: &[u8]) -> bool {
        self.nudge.on_message(topic)
    }
}
