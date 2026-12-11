//! Bare-metal (esp-hal) RGB clock for the ESP32-C3.
//!
//! Boots, logs over UART and drives the 12-LED WS2812 ring (DIN on GPIO4).
//! An unprovisioned board opens the SoftAP captive portal (`Rustyfarian-XXXX`) and
//! reboots after a commit; a provisioned board joins Wi-Fi and MQTT and runs the shared
//! `clock-app`: a rainbow until the first valid tick, then the clock face.
//! The scheduler is started once, after the BOOT window and the store load (ADR 021).
//!
//! Re-entry (upstream `provisioning-reentry-hook-v1`): BOOT (GPIO9) is polled for
//! `BOOT_WINDOW_MS` after the boot prompt. A short press reopens the portal and keeps
//! the stored record; a hold of `BOOT_HOLD_MS` erases the record, and both continue
//! into the portal.
//! Press BOOT after releasing RESET: holding it through reset enters ROM download mode.
//!
//! An image installed by OTA starts pending under the ESP-IDF bootloader's app rollback, so
//! these dead ends do not hang it: a panic, a failed init, an unusable MQTT config, and an
//! unprovisioned or PSK-less board all reset, and the bootloader falls back to the previous
//! slot. A pending image never offers the BOOT window or opens the portal. An image flashed
//! over USB is not pending and keeps the portal and the no-PSK pulse. The fleet image's DDI
//! client runs the health policy: it marks a pending image valid after its dwell and rolls it
//! back at the failure deadline.
//! Healthy means the link is up, the MQTT session is connected, and a tick was drawn within
//! `clock_pure::HEALTH_TICK_WINDOW_MS`.

#![no_std]
#![no_main]

#[cfg(feature = "fleet")]
use clock_app::Hooks;
use clock_app::{ClockAppConfig, RingPort};
use clock_pure::portal_psk::{parse_psk_record, RECORD_LEN};
use clock_pure::SlotKind;
use core::cell::RefCell;
#[cfg(feature = "fleet")]
use core::sync::atomic::{AtomicU32, Ordering};
use embassy_executor::{SpawnError, SpawnToken, Spawner};
use embassy_sync::{
    blocking_mutex::{raw::CriticalSectionRawMutex, Mutex},
    signal::Signal,
};
#[cfg(feature = "fleet")]
use embassy_time::Instant;
use embassy_time::{Duration, Ticker, Timer};
use esp_backtrace as _;
use esp_hal::{
    gpio::{Input, InputConfig, Level, Pull},
    peripherals::WIFI,
    rmt::{Rmt, TxChannelConfig, TxChannelCreator},
    rng::Rng,
    time::Rate,
    timer::timg::TimerGroup,
};
use esp_radio::wifi::Interface;
use esp_storage::FlashStorage;
use juggler::provisioning::DEVICE_NAME_MAX_LEN;
use rgb::RGB8;
#[cfg(feature = "fleet")]
use rustyfarian_esp_hal_network::mqtt::TrustAnchor;
use rustyfarian_esp_hal_network::mqtt::{MqttBuilder, MqttConfig, MqttRunner, QoS};
use rustyfarian_esp_hal_network::nvs::{
    NvsClass, NvsHardware, NvsOpenError, NvsOpenRefusal, NvsPartition, NvsProtection, SharedFlash,
    Unreadable,
};
#[cfg(feature = "fleet")]
use rustyfarian_esp_hal_network::ota::ddi::{
    open_records, DdiHandle, DdiNudge, DdiRunner, DdiRuntime, DdiSettings, DdiToken,
    DdiTransportConfig, Records,
};
#[cfg(feature = "fleet")]
use rustyfarian_esp_hal_network::ota::Version;
use rustyfarian_esp_hal_network::provisioning::{
    derive_device_name, gate_reentry, resolve_softap_ssid, DeviceName, PortalConfig,
    PortalDefaults, ProvisioningBuilder, ProvisioningConfig, ProvisioningEvent,
    ProvisioningOutcome, ProvisioningStore, ReentryGate, ReentryRequest, SchemaProfile,
};
use rustyfarian_esp_hal_network::wifi::{
    link_task, AsyncWifiHandle, WiFiConfig, WiFiConfigExt, WiFiManager, WifiPowerSave,
};
use rustyfarian_esp_hal_ws2812::{
    buffer_size, Error as RingDriverError, Ws2812RmtBlocking, RMT_CLK_DIV,
};
use static_cell::StaticCell;

#[cfg(feature = "fleet")]
mod sntp;

// The long form of `esp_app_desc!()`: the same arguments as the short form, except that the
// version is `FIRMWARE_VERSION`, so the app descriptor, the boot line and the portal agree.
esp_bootloader_esp_idf::esp_app_desc!(
    FIRMWARE_VERSION,
    env!("CARGO_PKG_NAME"),
    esp_bootloader_esp_idf::BUILD_TIME,
    esp_bootloader_esp_idf::BUILD_DATE,
    esp_bootloader_esp_idf::ESP_IDF_COMPATIBLE_VERSION,
    esp_bootloader_esp_idf::MMU_PAGE_SIZE,
    0,
    u16::MAX,
    esp_bootloader_esp_idf::SECURE_VERSION
);

const LED_COUNT: usize = clock_pure::LED_COUNT;
const RMT_BUFFER: usize = buffer_size(LED_COUNT);

/// Version this image reports: the package version, or `FIRMWARE_VERSION_OVERRIDE` for
/// bundles (validated in `build.rs`). The boot line, the portal and the app descriptor show it.
const FIRMWARE_VERSION: &str = env!("FIRMWARE_VERSION");
/// Topic carrying the ticks; resolved by `build.rs` (`TICK_TOPIC_OVERRIDE`).
const TICK_TOPIC: &str = env!("TICK_TOPIC");
/// Longest string copied into static storage for the MQTT config.
const MQTT_STR_MAX: usize = 64;
/// The fleet broker, compiled in; `build.rs` validated both (`parse_fleet_broker`).
#[cfg(feature = "fleet")]
const FLEET_MQTT_HOST: &str = env!("FLEET_MQTT_HOST");
#[cfg(feature = "fleet")]
const FLEET_MQTT_PORT: &str = env!("FLEET_MQTT_PORT");
/// The fleet root R1 with the trailing NUL the TLS stack needs; `build.rs` reads it from
/// `FLEET_ROOT_CERT`, refuses any file but R1 by its pinned fingerprint and stages it in
/// `OUT_DIR`.
#[cfg(feature = "fleet")]
const FLEET_ROOT_R1_PEM: &str = concat!(
    include_str!(concat!(env!("OUT_DIR"), "/fleet-root.crt")),
    "\0"
);
/// The DDI server the fleet image polls, with the tenant path; `build.rs` checked the scheme.
#[cfg(feature = "fleet")]
const DDI_BASE_URL: &str = env!("DDI_BASE_URL");
/// The board name the DDI configData reports; the fleet image is C3-only until M4.
#[cfg(feature = "fleet")]
const BOARD: &str = "c3-devkit";
/// Room for `rustyfarian/ota/<device id>/nudge`.
#[cfg(feature = "fleet")]
const NUDGE_TOPIC_MAX: usize = 64;
/// The clock app's hooks: the nudge intake of the DDI client and the drawn-tick record of the
/// health policy on the fleet image, none otherwise.
#[cfg(feature = "fleet")]
type AppHooks = FleetHooks;
#[cfg(not(feature = "fleet"))]
type AppHooks = ();

/// SoftAP SSID prefix; the AP MAC's last two bytes are appended as `Rustyfarian-XXXX`.
const AP_SSID_PREFIX: &str = "Rustyfarian";
/// Device id prefix; `device_id()` appends the MAC suffix (`rgb-clock-<mac4>`).
const DEVICE_NAME: &str = "rgb-clock";
/// Single source for the AP channel: consumed by `PortalConfig`.
const AP_CHANNEL: u8 = 1;
/// MQTT broker port prefilled in the portal when `MQTT_PORT` is not supplied at build time.
const DEFAULT_MQTT_PORT: &str = "1883";

/// Per-device portal PSK sector: the `portal_psk` row of `partitions.csv` (ADR-008).
/// Written over USB by `just write-portal-psk hal`; the hal image only reads it.
const PSK_OFFSET: u32 = 0x3a_0000;

/// The DRAM heap for the Wi-Fi radio buffers and the provisioning session.
const DRAM_HEAP_SIZE: usize = 72 * 1024;
/// Fleet image only: RAM the bootloader leaves behind, one `mqtts://` session on top of Wi-Fi
/// (upstream ADR 028; one TLS session does not fit the 72 KiB alone).
#[cfg(feature = "fleet")]
const RECLAIMED_HEAP_SIZE: usize = 64 * 1024;
#[cfg(not(feature = "fleet"))]
const RECLAIMED_HEAP_SIZE: usize = 0;
/// Total heap, as the log lines print it.
const HEAP_SIZE: usize = DRAM_HEAP_SIZE + RECLAIMED_HEAP_SIZE;

/// Gives the phone time to receive the "saved" page before the radio goes down.
const COMMIT_FLUSH_MS: u64 = 1500;
/// Lets the UART drain the last log line before a software reset (bug 004); ~11 ms at 115200 baud.
const LOG_DRAIN_MS: u64 = 50;
/// Pause before rebooting on a possibly transient error, so the log can be read.
const REBOOT_DELAY_MS: u32 = 3000;
/// Holding BOOT this long answers `FactoryReset`; a shorter press answers `Portal`.
const BOOT_HOLD_MS: u32 = 3000;
/// How long after the prompt a BOOT press is accepted; every normal boot waits this long.
const BOOT_WINDOW_MS: u32 = 2000;
/// A low read is confirmed after this delay, so one noisy read does not open the portal.
const BOOT_DEBOUNCE_MS: u32 = 20;
/// Poll interval for the BOOT window and while BOOT is held.
const BOOT_POLL_MS: u32 = 20;

// Portal prefill values are baked at build time from `.env`; `build.rs` guards the port.
// Passwords are never prefilled.
const PREFILL_WIFI_SSID: &str = match option_env!("WIFI_SSID") {
    Some(v) => v,
    None => "",
};
const PREFILL_MQTT_HOST: &str = match option_env!("MQTT_HOST") {
    Some(v) => v,
    None => "",
};
const PREFILL_MQTT_USER: &str = match option_env!("MQTT_USER") {
    Some(v) => v,
    None => "",
};
// The port falls back through `clock_pure::prefill_or` in `run_portal`: it trims,
// as `build.rs` does when it guards them, so a padded value cannot pass the guard yet ship padded.
const PREFILL_MQTT_PORT_RAW: Option<&str> = option_env!("MQTT_PORT");
// `build.rs` guards CLOCK_HANDS with the same `clock_pure::parse_hands`, so it trims identically.
const HANDS_RAW: Option<&str> = option_env!("CLOCK_HANDS");

/// What the ring shows; switched between frames by `ring_task`.
#[derive(Clone, Copy)]
enum RingMode {
    Rainbow,
    Pairing,
    /// Slow red pulse: no portal PSK is written, so the portal stays closed.
    NoPsk,
    Connecting,
    /// The shared clock app draws through `HalRing::show`; `ring_task` only waits for the next mode.
    App,
}

static RING_MODE: Signal<CriticalSectionRawMutex, RingMode> = Signal::new();

type Ring = Ws2812RmtBlocking<'static, RMT_BUFFER>;

/// The ring driver, shared by `ring_task` (animations) and `HalRing` (clock frames).
///
/// Installed once by `main` before `ring_task` is spawned.
/// Both users run on the one cooperative embassy executor and nothing awaits while the cell is
/// borrowed, so the `RefCell` cannot be double-borrowed.
static RING: Mutex<CriticalSectionRawMutex, RefCell<Option<Ring>>> = Mutex::new(RefCell::new(None));

/// Why a frame did not reach the LEDs.
enum RingError {
    /// The RMT driver rejected or failed the write.
    Driver(RingDriverError),
    /// `main` has not installed the driver yet.
    NoRing,
}

/// Written by hand: a derived `Debug` does not count as reading the driver error.
impl core::fmt::Debug for RingError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::Driver(e) => write!(f, "driver: {:?}", e),
            Self::NoRing => f.write_str("no ring installed"),
        }
    }
}

/// Writes a frame to the ring and returns the driver result.
///
/// The default `LongFramePolicy::CriticalSection` masks this multi-LED frame, so interrupts
/// (Wi-Fi above all) cannot delay the RMT refill past its ~30 µs deadline (bug 002).
/// The driver is taken out of `RING` for the write and put back after it, so only the driver's
/// own critical section masks interrupts, as before; nothing awaits in between, and both
/// writers run on the one cooperative executor of the single-core C3.
fn write_frame(pixels: &[RGB8; LED_COUNT]) -> Result<(), RingError> {
    let Some(mut ring) = RING.lock(|cell| cell.borrow_mut().take()) else {
        return Err(RingError::NoRing);
    };
    let result = ring
        .set_pixels_slice(pixels.as_slice())
        .map_err(RingError::Driver);
    RING.lock(|cell| *cell.borrow_mut() = Some(ring));
    result
}

/// Writes an animation frame; a failed write is logged, never fatal.
fn show(pixels: &[RGB8; LED_COUNT]) {
    if let Err(e) = write_frame(pixels) {
        log::warn!("LED update failed: {:?}", e);
    }
}

/// Runs the rainbow until another mode is requested.
async fn run_rainbow() -> RingMode {
    let Some(mut rainbow) = clock_app::rainbow_effect() else {
        log::warn!("Rainbow setup failed");
        return RING_MODE.wait().await;
    };
    let mut buffer = [RGB8::default(); LED_COUNT];
    let mut ticker = Ticker::every(Duration::from_millis(u64::from(
        clock_pure::RAINBOW_FRAME_DELAY_MS,
    )));
    loop {
        if let Some(next) = RING_MODE.try_take() {
            return next;
        }
        if let Err(e) = rainbow.update(&mut buffer) {
            log::warn!("Rainbow update failed: {:?}", e);
            return RING_MODE.wait().await;
        }
        show(&buffer);
        ticker.next().await;
    }
}

/// Runs a provisioning-style pulse until another mode is requested.
///
/// `no_psk` picks the red no-PSK pulse over the amber pairing pulse; the label names it in the logs.
async fn run_pulse(no_psk: bool) -> RingMode {
    let (effect, label) = if no_psk {
        (clock_app::no_psk_pulse_effect(), "No-PSK")
    } else {
        (clock_app::pulse_effect(), "Provisioning")
    };
    let Some(mut pulse) = effect else {
        log::warn!("{label} pulse setup failed");
        return RING_MODE.wait().await;
    };
    let mut buffer = [RGB8::default(); LED_COUNT];
    let mut ticker = Ticker::every(Duration::from_millis(u64::from(
        clock_pure::PROVISION_FRAME_DELAY_MS,
    )));
    loop {
        if let Some(next) = RING_MODE.try_take() {
            return next;
        }
        if let Err(e) = pulse.update(&mut buffer) {
            log::warn!("{label} pulse update failed: {:?}", e);
            return RING_MODE.wait().await;
        }
        show(&buffer);
        ticker.next().await;
    }
}

/// The shared clock app's ring: writes each frame to the driver itself.
///
/// `show` returns the driver result, so a failed write is never a rendered tick;
/// the fleet health policy relies on this (`clock-app` calls `tick_rendered` only on `Ok`).
struct HalRing;

impl RingPort for HalRing {
    type Error = RingError;

    fn show(&mut self, pixels: &[RGB8; LED_COUNT]) -> Result<(), Self::Error> {
        // Stops a running animation before its next frame can draw over the face.
        RING_MODE.signal(RingMode::App);
        write_frame(pixels)
    }
}

/// Runs the boot and status animations; the mode switch happens between frames.
///
/// In `RingMode::App` it only waits: the clock app draws through `HalRing::show`.
#[embassy_executor::task]
async fn ring_task() -> ! {
    let mut mode = RingMode::Rainbow;
    loop {
        mode = match mode {
            RingMode::Rainbow | RingMode::Connecting => run_rainbow().await,
            RingMode::Pairing => run_pulse(false).await,
            RingMode::NoPsk => run_pulse(true).await,
            RingMode::App => RING_MODE.wait().await,
        };
    }
}

static LINK: WiFiManager = WiFiManager::new();

/// `clock_pure::encode_tick_ms` of the embassy `Instant` at the last drawn tick.
/// `0` means never.
#[cfg(feature = "fleet")]
static LAST_TICK_MS: AtomicU32 = AtomicU32::new(0);

#[embassy_executor::task]
async fn net_task(mut runner: embassy_net::Runner<'static, Interface>) -> ! {
    runner.run().await
}

#[embassy_executor::task]
async fn mqtt_task(runner: MqttRunner) -> ! {
    runner.run().await
}

/// The app's diagnostics hook: free heap on link-up and after the first tick.
#[cfg(not(feature = "fleet"))]
fn diagnostics(when: &str) {
    log::info!("Free heap at {}: {} bytes", when, esp_alloc::HEAP.free());
}

/// Fleet image: the same hook, plus the smallest free heap since boot.
#[cfg(feature = "fleet")]
fn diagnostics(when: &str) {
    log::info!(
        "Free heap at {}: {} bytes, minimum since boot {} bytes",
        when,
        esp_alloc::HEAP.free(),
        heap_minimum_free()
    );
}

/// The smallest free heap since boot: the heap size less esp-alloc's peak usage, which it
/// updates on every allocation (`internal-heap-stats`), so a short TLS handshake peak counts.
#[cfg(feature = "fleet")]
fn heap_minimum_free() -> usize {
    let stats = esp_alloc::HEAP.stats();
    stats.size.saturating_sub(stats.max_usage)
}

/// How often `heap_watch_task` looks for a new MQTT session.
#[cfg(feature = "fleet")]
const HEAP_WATCH_POLL_MS: u64 = 250;

/// Fleet image: logs the heap after every MQTT connect, so the log holds the low point of
/// each TLS handshake, not only the first one.
#[cfg(feature = "fleet")]
#[embassy_executor::task]
async fn heap_watch_task(mqtt: rustyfarian_esp_hal_network::mqtt::MqttHandle) -> ! {
    let mut seen = mqtt.connect_count();
    loop {
        let count = mqtt.connect_count();
        if count != seen && mqtt.is_connected() {
            seen = count;
            log::info!(
                "Free heap after MQTT connect {}: {} bytes, minimum since boot {} bytes",
                count,
                esp_alloc::HEAP.free(),
                heap_minimum_free()
            );
        }
        Timer::after_millis(HEAP_WATCH_POLL_MS).await;
    }
}

/// The device id (`rgb-clock-<mac4>`): the portal's device name and the MQTT client id.
///
/// Derived exactly as the ESP-IDF tier derives it, so one board has one id on both tiers:
/// ESP-IDF's SoftAP MAC is the base MAC with the last byte plus one (no carry), while
/// esp-hal's own AP MAC only flips a bit in the first byte. The `Rustyfarian-XXXX` SSID
/// still comes from esp-hal's AP MAC, so its suffix can differ from the id's.
fn device_id() -> heapless::String<DEVICE_NAME_MAX_LEN> {
    let mut mac = [0u8; 6];
    mac.copy_from_slice(esp_hal::efuse::base_mac_address().as_bytes());
    mac[5] = mac[5].wrapping_add(1);
    derive_device_name(DEVICE_NAME, &mac)
}

/// Copies `value` into static storage; `None` when it does not fit.
fn static_str<const N: usize>(
    cell: &'static StaticCell<heapless::String<N>>,
    value: &str,
) -> Option<&'static str> {
    let copy = heapless::String::<N>::try_from(value).ok()?;
    Some(cell.init(copy).as_str())
}

/// Lifecycle callback; runs on the portal's HTTP task, so it only logs.
fn on_provisioning_event(event: ProvisioningEvent) {
    log::info!("Provisioning event: {:?}", event);
}

/// Recovery for errors: wait, then reboot like the ESP-IDF tier does, so a pending image
/// rolls back and an image flashed over USB retries instead of freezing.
/// Busy-waits because it must work before and after the scheduler starts.
fn reboot_after_error() -> ! {
    esp_hal::delay::Delay::new().delay_millis(REBOOT_DELAY_MS);
    esp_hal::system::software_reset()
}

/// Called by `esp-backtrace` (feature `custom-halt`) after it printed a panic backtrace.
///
/// A panicking pending image must reset so the bootloader rolls it back; the default
/// `loop {}` would keep it pending for good. An image flashed over USB then restarts every
/// few seconds instead of freezing, like the ESP-IDF tier.
#[unsafe(no_mangle)]
pub fn custom_halt() -> ! {
    reboot_after_error()
}

// `clock_pure::classify_ota_state` takes the raw otadata values; pin them to this crate.
const _: () = assert!(
    esp_bootloader_esp_idf::ota::OtaImageState::New as u32 == 0
        && esp_bootloader_esp_idf::ota::OtaImageState::PendingVerify as u32 == 1
);

/// Reads the otadata state of the running slot.
///
/// The state is that of the otadata entry with the highest sequence, which describes the
/// running slot only when that slot is the one that booted. When a newly selected image
/// fails to load, the bootloader has already marked it pending and fell back to the previous
/// one, so a selected slot that differs from the booted one (or a booted slot that cannot be
/// determined) counts as not pending: the fallback image is the good one.
///
/// A plain function, so the partition-table buffer is on the stack only for the call.
/// Every error counts as not pending and logs at `debug` only: an image flashed over USB
/// on espflash's default table has no otadata or fewer than two OTA slots, and a blank or
/// torn otadata cannot be told apart from a slot that was never activated.
#[inline(never)]
fn running_slot_kind(flash: &mut FlashStorage<'_>) -> SlotKind {
    use esp_bootloader_esp_idf::{
        ota_updater::OtaUpdater,
        partitions::{read_partition_table, PartitionType, PARTITION_TABLE_MAX_LEN},
    };
    let mut buf = [0u8; PARTITION_TABLE_MAX_LEN];
    let booted = match read_partition_table(flash, &mut buf).map(|pt| pt.booted_partition()) {
        Ok(Ok(Some(entry))) => match entry.partition_type() {
            PartitionType::App(subtype) => Some(subtype),
            _ => None,
        },
        _ => None,
    };
    let read = OtaUpdater::new(flash, &mut buf).and_then(|mut updater| {
        let selected = updater.selected_partition()?;
        Ok((selected, updater.current_ota_state()?))
    });
    let (selected, state) = match read {
        Ok(read) => read,
        Err(e) => {
            log::debug!(
                "Running slot state not read ({:?}); treating the image as not pending",
                e
            );
            return SlotKind::NotPending;
        }
    };
    if booted != Some(selected) {
        log::info!(
            "Selected slot {:?} is not the running one ({:?}); treating the image as not pending",
            selected,
            booted
        );
        return SlotKind::NotPending;
    }
    log::info!("Running slot OTA state: {:?}", state);
    let kind = clock_pure::classify_ota_state(state as u32);
    if kind == SlotKind::NoRollbackBootloader {
        log::info!(
            "The running slot reads {:?}: the bootloader has no app rollback; a reset would not roll this image back",
            state
        );
    }
    kind
}

/// Resets a pending image so the bootloader rolls it back; returns when the image is not
/// pending.
///
/// A plain reset on purpose, with no otadata write: a slot that reads `PendingVerify` was
/// marked by a rollback bootloader, which aborts it on the next boot and boots the
/// previous slot.
fn roll_back_if_pending(pending: bool, why: &str) {
    if pending {
        log::error!(
            "The running image is pending verification and {why}; resetting so the bootloader rolls it back"
        );
        reboot_after_error();
    }
}

/// Spawns a task, or reboots when the executor refuses it: a task that cannot start leaves
/// the clock half-built, and a retry (or the rollback of a pending image) is the recovery.
fn spawn_or_reboot<S>(spawner: &Spawner, name: &str, token: Result<SpawnToken<S>, SpawnError>) {
    match token {
        Ok(token) => spawner.spawn(token),
        Err(e) => {
            log::error!("Cannot spawn the {} task: {:?}", name, e);
            reboot_after_error();
        }
    }
}

/// Word-aligned, so `read_nor` reads straight into it without a sector-sized stack copy.
#[repr(align(4))]
struct PskBuf([u8; RECORD_LEN]);

/// Reads and validates the portal PSK record from flash.
///
/// Runs on the storage inside the shared flash handle (`SharedFlash::with`). The buffer lives
/// in `buf`, which is never formatted; no log line carries key bytes. `None` means the portal
/// stays closed.
fn read_portal_psk(flash: &mut FlashStorage<'_>, buf: &'static mut PskBuf) -> Option<&'static str> {
    if let Err(e) = flash.read_nor(PSK_OFFSET, &mut buf.0) {
        log::error!("Portal PSK read failed: {:?}", e);
        return None;
    }
    match parse_psk_record(&buf.0) {
        Ok(psk) => Some(psk),
        Err(e) => {
            log::debug!("Portal PSK record rejected: {}", e);
            None
        }
    }
}

/// Polls BOOT for up to `BOOT_WINDOW_MS`; true once a low read survives the debounce.
/// A bounced read keeps polling, and its debounce counts toward the window.
fn wait_for_press(button: &Input<'_>, delay: &esp_hal::delay::Delay) -> bool {
    let mut waited_ms = 0;
    while waited_ms < BOOT_WINDOW_MS {
        if button.is_low() {
            delay.delay_millis(BOOT_DEBOUNCE_MS);
            if button.is_low() {
                return true;
            }
            waited_ms += BOOT_DEBOUNCE_MS;
        }
        delay.delay_millis(BOOT_POLL_MS);
        waited_ms += BOOT_POLL_MS;
    }
    false
}

/// The re-entry hook: polls BOOT (GPIO9, active low) for `BOOT_WINDOW_MS`, because the
/// hal image reaches it ~250 ms after reset, too early for upstream's single read in
/// `idf_c3_provision_mqtt`. A normal boot waits the window; a press then blocks while
/// BOOT is held. Busy-waits: the scheduler is not running yet.
fn boot_button_reentry(pin: esp_hal::peripherals::GPIO9<'static>) -> ReentryRequest {
    let button = Input::new(pin, InputConfig::default().with_pull(Pull::Up));
    let delay = esp_hal::delay::Delay::new();

    if !wait_for_press(&button, &delay) {
        return ReentryRequest::None;
    }

    log::info!(
        "BOOT held — release before {} ms to reopen the portal, keep holding to factory-reset",
        BOOT_HOLD_MS
    );
    let mut held_ms = 0;
    while button.is_low() && held_ms < BOOT_HOLD_MS {
        delay.delay_millis(BOOT_POLL_MS);
        held_ms += BOOT_POLL_MS;
    }

    // Decide from the loop's exit reason: still low means the hold ran out.
    if button.is_low() {
        log::info!(
            "BOOT held for {} ms — factory reset requested",
            BOOT_HOLD_MS
        );
        ReentryRequest::FactoryReset
    } else {
        log::info!("BOOT released early — portal requested");
        ReentryRequest::Portal
    }
}

#[esp_rtos::main]
async fn main(spawner: Spawner) {
    esp_println::logger::init_logger(log::LevelFilter::Info);
    let peripherals = esp_hal::init(esp_hal::Config::default());
    #[cfg(feature = "fleet")]
    esp_alloc::heap_allocator!(#[esp_hal::ram(reclaimed)] size: RECLAIMED_HEAP_SIZE);
    esp_alloc::heap_allocator!(size: DRAM_HEAP_SIZE);

    log::info!(
        "rustyfarian-esp-hal-rgb-clock {} (esp-hal, ESP32-C3, WS2812 DIN GPIO4, {} LEDs)",
        FIRMWARE_VERSION,
        LED_COUNT
    );
    if FIRMWARE_VERSION != env!("CARGO_PKG_VERSION") {
        log::warn!(
            "Firmware version override in effect: reporting {} (package {})",
            FIRMWARE_VERSION,
            env!("CARGO_PKG_VERSION")
        );
    }

    // The firmware's one flash handle, shared by the NVS partition below.
    let flash = match SharedFlash::new(peripherals.FLASH) {
        Ok(flash) => flash,
        Err(e) => {
            log::error!("Shared flash handle failed: {}", e);
            reboot_after_error();
        }
    };
    // Two read-only reads on the storage inside the shared handle, the one the fleet image's
    // `flash-size-fallback` repairs; a `FlashStorage` opened here would read capacity 0 on a
    // board with an unknown flash ID. Interrupts are masked for the call, which is harmless
    // before the scheduler starts. Without a PSK there is no portal: the BOOT prompt is skipped
    // and the re-entry gate answers `None`.
    static PSK_BUF: StaticCell<PskBuf> = StaticCell::new();
    let psk_buf = PSK_BUF.init(PskBuf([0; RECORD_LEN]));
    let Some((psk, slot)) = flash.with(|storage| {
        let psk = read_portal_psk(storage, psk_buf);
        let slot = running_slot_kind(storage);
        (psk, slot)
    }) else {
        log::error!("Shared flash handle is lent out at boot");
        reboot_after_error();
    };
    if psk.is_none() {
        log::error!(
            "No portal PSK: the portal stays closed; run `just write-portal-psk hal` over USB"
        );
    }
    let pending = slot == SlotKind::Pending;
    let reentry = clock_pure::reentry_allowed(slot, psk.is_some());
    // The one NVS open of the boot, after the heap exists and before anything else touches
    // the store. A refusal is fatal and never erased by the firmware. A board provisioned by an
    // image on network 0.9 (rgb-clock v0.4.0) holds its old record inside `nvs`, which upstream
    // refuses as foreign (`today_a_0_9_0_store_at_the_nvs_offset_is_refused_and_an_nvs_erase_clears_it`):
    // the operator runs `just erase-nvs` once over USB, which keeps the portal PSK, then
    // provisions again.
    let nvs = match NvsPartition::open(NvsHardware::new(flash), NvsProtection::Plaintext) {
        Ok(nvs) => nvs,
        Err(e) => {
            log::error!("Failed to open the NVS partition: {}", e);
            if matches!(
                e,
                NvsOpenError::Refused(NvsOpenRefusal::Probe(NvsClass::Unreadable(
                    Unreadable::Foreign
                )))
            ) {
                log::error!(
                    "A record from rgb-clock v0.4.0 or older (network 0.9) reads as foreign: run `just erase-nvs` once over USB (keeps the portal PSK), then provision again"
                );
            }
            reboot_after_error();
        }
    };
    let mut store = match ProvisioningStore::open(&nvs) {
        Ok(s) => s,
        Err(e) => {
            log::error!("Failed to open the provisioning store: {:?}", e);
            reboot_after_error();
        }
    };
    // The hook runs before the store is read, so a re-entry answer never loads the record.
    // `load` alone: the config is ~1.3 KiB, so it is moved, never cloned.
    if reentry {
        log::info!(
            "Re-entry: press BOOT within {} ms to reopen the portal (hold {} ms to factory-reset)",
            BOOT_WINDOW_MS,
            BOOT_HOLD_MS
        );
    }
    let gate = match gate_reentry(
        || {
            if reentry {
                boot_button_reentry(peripherals.GPIO9)
            } else {
                ReentryRequest::None
            }
        },
        || store.load(),
    ) {
        Ok(gate) => gate,
        Err(e) => {
            log::error!("Failed to read the provisioning store: {:?}", e);
            reboot_after_error();
        }
    };
    let provisioned = match gate {
        ReentryGate::Proceed(Some(cfg)) if cfg.profile() == SchemaProfile::WifiMqttDevice => {
            Some(cfg)
        }
        ReentryGate::Proceed(Some(cfg)) => {
            log::warn!(
                "Provisioned under {:?}, not WifiMqttDevice — entering SoftAP provisioning",
                cfg.profile()
            );
            None
        }
        ReentryGate::Proceed(None) => {
            log::info!("Not provisioned — entering SoftAP provisioning");
            None
        }
        ReentryGate::Portal => {
            log::info!("Re-entry: portal requested — the stored record is kept");
            None
        }
        ReentryGate::FactoryReset => {
            // The library never erases; the consumer does, before the store moves into the portal.
            match store.erase_all() {
                Ok(()) => log::info!("Re-entry: stored record erased"),
                Err(e) => log::warn!(
                    "Re-entry: erase failed ({:?}); continuing into the portal",
                    e
                ),
            }
            None
        }
    };

    let rmt = match Rmt::new(peripherals.RMT, Rate::from_mhz(80)) {
        Ok(rmt) => rmt,
        Err(e) => {
            log::error!("RMT init failed: {:?}", e);
            reboot_after_error();
        }
    };
    let tx_config = TxChannelConfig::default()
        .with_clk_divider(RMT_CLK_DIV)
        .with_idle_output_level(Level::Low)
        .with_idle_output(true)
        .with_carrier_modulation(false);
    let channel = match rmt.channel0.configure_tx(&tx_config) {
        Ok(channel) => channel.with_pin(peripherals.GPIO4),
        Err(e) => {
            log::error!("RMT TX channel failed: {:?}", e);
            reboot_after_error();
        }
    };
    let ring: Ring = Ws2812RmtBlocking::new(channel);
    RING.lock(|cell| *cell.borrow_mut() = Some(ring));

    // The scheduler starts once per boot, here, after the BOOT window and the store load;
    // the Wi-Fi and portal entry points below are the `scheduler_running` variants (ADR 021).
    let timg0 = TimerGroup::new(peripherals.TIMG0);
    esp_rtos::start(timg0.timer0, peripherals.FROM_CPU_INTR0);
    // The health dwell and deadline are counted from here.
    #[cfg(feature = "fleet")]
    let boot = Instant::now();
    spawn_or_reboot(&spawner, "ring", ring_task());

    match provisioned {
        Some(cfg) => {
            log::info!("Provisioned (wifi_mqtt) — booting clock");
            // Fleet image: the runtime refuses a missing token or a bad setting before anything
            // touches the radio, and the record store notes the boot slot early so the note
            // survives a crash in the Wi-Fi bring-up (a rollback is then still reported).
            #[cfg(feature = "fleet")]
            let Some(runtime) = fleet_ddi(&cfg) else {
                park_or_roll_back(pending, "has no usable DDI runtime").await
            };
            #[cfg(feature = "fleet")]
            let records = match open_records(&nvs) {
                Ok(records) => records,
                Err(e) => {
                    log::error!("The OTA record store cannot be opened: {e}");
                    park_or_roll_back(pending, "cannot open its OTA records").await
                }
            };
            let wifi_config = WiFiConfig::new(cfg.wifi_ssid(), cfg.wifi_password())
                .with_power_save(WifiPowerSave::MinModem)
                .with_wifi_scheduler_running(peripherals.WIFI);
            let handle = match WiFiManager::init_async(wifi_config) {
                Ok(h) => h,
                Err(e) => {
                    log::error!("Wi-Fi init failed: {}", e);
                    reboot_after_error();
                }
            };
            run_station(
                spawner,
                handle,
                &cfg,
                pending,
                #[cfg(feature = "fleet")]
                runtime,
                #[cfg(feature = "fleet")]
                records,
                #[cfg(feature = "fleet")]
                boot,
            )
            .await;
        }
        None => match psk {
            Some(psk) => {
                roll_back_if_pending(pending, "needs the portal, which has no deadline");
                RING_MODE.signal(RingMode::Pairing);
                run_portal(spawner, peripherals.WIFI, &nvs, psk).await;
            }
            None => {
                RING_MODE.signal(RingMode::NoPsk);
                park_or_roll_back(pending, "has no portal PSK and no provisioning").await
            }
        },
    }
}

/// Parks the task forever; the ring keeps whatever `ring_task` shows.
async fn park() -> ! {
    core::future::pending().await
}

/// Parks like [`park`], except that a pending image resets so the bootloader rolls it
/// back (see [`roll_back_if_pending`]); `why` names the dead end for the log.
async fn park_or_roll_back(pending: bool, why: &str) -> ! {
    roll_back_if_pending(pending, why);
    park().await
}

/// Builds the MQTT config from static copies of the provisioned strings.
///
/// Logs lengths only and returns `None` when the broker cannot be used: a missing or
/// oversized field. The host may be an IPv4 literal or a DNS name; upstream resolves a
/// name on every connect.
#[cfg(not(feature = "fleet"))]
fn mqtt_config(cfg: &ProvisioningConfig) -> Option<MqttConfig<'static>> {
    static HOST: StaticCell<heapless::String<MQTT_STR_MAX>> = StaticCell::new();
    static CLIENT: StaticCell<heapless::String<MQTT_STR_MAX>> = StaticCell::new();
    static USER: StaticCell<heapless::String<MQTT_STR_MAX>> = StaticCell::new();
    static PASS: StaticCell<heapless::String<MQTT_STR_MAX>> = StaticCell::new();

    let Some(mqtt) = cfg.mqtt() else {
        log::error!("Provisioned record has no MQTT fields");
        return None;
    };
    let host = mqtt.host().trim();
    let client_id = device_id();
    log::info!("MQTT target: host len={}, port={}", host.len(), mqtt.port());
    log::info!("MQTT client id: {}", client_id);
    if mqtt.client_id().is_some_and(|stored| stored != client_id) {
        log::info!("Stored MQTT client id differs from the device id and is ignored");
    }
    let (Some(host), Some(client_id)) = (static_str(&HOST, host), static_str(&CLIENT, &client_id))
    else {
        log::error!("MQTT host or client id does not fit {MQTT_STR_MAX} bytes");
        return None;
    };
    let mut config = MqttConfig::new(host, mqtt.port(), client_id);
    if let Some(user) = mqtt.username() {
        let Some(user) = static_str(&USER, user) else {
            log::error!("MQTT username does not fit {MQTT_STR_MAX} bytes");
            return None;
        };
        config = match mqtt.password() {
            Some(pass) => {
                let Some(pass) = static_str(&PASS, pass) else {
                    log::error!("MQTT password does not fit {MQTT_STR_MAX} bytes");
                    return None;
                };
                config.with_auth(user, pass)
            }
            None => config.with_username_only(user),
        };
    }
    Some(config)
}

/// Fleet image: the broker is the compiled-in one (`build.rs` validated it), the stored
/// host and port are ignored. Client id and user name are the device id; the password is
/// the stored one, because the fleet broker has no anonymous access.
///
/// Logs lengths and ids only and returns `None` when the session cannot be built.
#[cfg(feature = "fleet")]
fn mqtt_config(cfg: &ProvisioningConfig) -> Option<MqttConfig<'static>> {
    static CLIENT: StaticCell<heapless::String<MQTT_STR_MAX>> = StaticCell::new();
    static PASS: StaticCell<heapless::String<MQTT_STR_MAX>> = StaticCell::new();

    let Some(mqtt) = cfg.mqtt() else {
        log::error!("Provisioned record has no MQTT fields");
        return None;
    };
    let Ok(port) = FLEET_MQTT_PORT.parse::<u16>() else {
        log::error!("Compiled-in fleet broker port is not a number");
        return None;
    };
    log::info!("Fleet broker mqtts://{FLEET_MQTT_HOST}:{port}");
    log::info!("Stored MQTT broker is ignored by the fleet image");
    let device = device_id();
    log::info!("MQTT client id and user name: {}", device);
    let Some(client_id) = static_str(&CLIENT, &device) else {
        log::error!("MQTT client id does not fit {MQTT_STR_MAX} bytes");
        return None;
    };
    let Some(password) = mqtt.password() else {
        log::error!(
            "Provisioned record has no MQTT password; the fleet broker has no anonymous access"
        );
        return None;
    };
    let Some(password) = static_str(&PASS, password) else {
        log::error!("MQTT password does not fit {MQTT_STR_MAX} bytes");
        return None;
    };
    Some(MqttConfig::new(FLEET_MQTT_HOST, port, client_id).with_auth(client_id, password))
}

/// Fleet image: the DDI runtime, built from the stored token and the compiled-in server and
/// anchor before anything touches the radio or the record store.
///
/// The text of a refusal never carries the token. `None` means the image cannot update and
/// must never mark itself valid: the caller parks or rolls back.
#[cfg(feature = "fleet")]
fn fleet_ddi(cfg: &ProvisioningConfig) -> Option<DdiRuntime> {
    static DEVICE: StaticCell<heapless::String<DEVICE_NAME_MAX_LEN>> = StaticCell::new();

    let running = match Version::parse(FIRMWARE_VERSION) {
        Ok(version) => version,
        Err(e) => {
            log::error!("Firmware version {FIRMWARE_VERSION:?} does not parse: {e}");
            return None;
        }
    };
    let settings = match DdiSettings::new(running, BOARD) {
        Ok(settings) => settings,
        Err(e) => {
            log::error!("DDI settings refused: {e}");
            return None;
        }
    };
    let token = match cfg.ddi_token() {
        Ok(Some(text)) => match DdiToken::parse(text) {
            Ok(token) => token,
            Err(_) => {
                log::error!("The stored DDI token is invalid; provision the device again");
                return None;
            }
        },
        Ok(None) => {
            log::error!("No DDI token stored; provision the device again");
            return None;
        }
        Err(_) => {
            log::error!("The stored DDI token is invalid; provision the device again");
            return None;
        }
    };
    let anchor = match TrustAnchor::from_pem(FLEET_ROOT_R1_PEM.as_bytes()) {
        Ok(anchor) => anchor,
        Err(e) => {
            log::error!("Fleet root R1 refused as the trust anchor: {e}");
            return None;
        }
    };
    // The stored name, as the ESP-IDF tier uses it: the portal's DDI rule made it a device id equal
    // to the MQTT user name, and the server knows the token under it.
    let Some(device) = static_str(&DEVICE, cfg.device_name()) else {
        log::error!("Stored device name does not fit {DEVICE_NAME_MAX_LEN} bytes");
        return None;
    };
    let transport = DdiTransportConfig::new(DDI_BASE_URL, device, token).with_trust_anchor(anchor);
    match DdiRuntime::new(settings, transport, restart_device) {
        Ok(runtime) => Some(runtime),
        Err(e) => {
            log::error!("DDI runtime refused: {e}");
            None
        }
    }
}

/// The restart callback of the DDI runtime: after a new image is selected, after a rollback and
/// at the health deadline. The one place the DDI client resets the device.
#[cfg(feature = "fleet")]
fn restart_device() {
    esp_hal::system::software_reset();
}

/// Fleet image: the R1 anchor (`mqtts://` only, never a fallback) and the nudge subscription.
///
/// Upstream makes no connect until the wall clock is set (`clock_gate_open` in the runner),
/// so the session can be built at once. `None` when the anchor or the topic is unusable.
#[cfg(feature = "fleet")]
fn fleet_session(builder: MqttBuilder, runtime: &DdiRuntime) -> Option<(MqttBuilder, AppHooks)> {
    static NUDGE: StaticCell<heapless::String<NUDGE_TOPIC_MAX>> = StaticCell::new();

    let anchor = match TrustAnchor::from_pem(FLEET_ROOT_R1_PEM.as_bytes()) {
        Ok(anchor) => anchor,
        Err(e) => {
            log::error!("Fleet root R1 refused as the trust anchor: {e}");
            return None;
        }
    };
    let Some(topic) = static_str(&NUDGE, runtime.nudge_topic()) else {
        log::error!("Nudge topic does not fit {NUDGE_TOPIC_MAX} bytes");
        return None;
    };
    log::info!("Subscribing to nudge topic {topic:?}");
    let builder = builder
        .subscribe(topic, QoS::AtMostOnce)
        .with_trust_anchor(anchor);
    Some((
        builder,
        FleetHooks {
            nudge: runtime.nudge(),
        },
    ))
}

/// Fleet image hooks: a message on the nudge topic wakes the DDI worker; its payload is never read.
/// They also record the drawn tick for the health policy.
#[cfg(feature = "fleet")]
struct FleetHooks {
    nudge: DdiNudge,
}

#[cfg(feature = "fleet")]
impl Hooks for FleetHooks {
    fn other_message(&mut self, topic: &str, _payload: &[u8]) -> bool {
        if !self.nudge.on_message(topic) {
            return false;
        }
        log::info!("nudge received");
        true
    }

    fn tick_rendered(&mut self, at: Instant) {
        LAST_TICK_MS.store(
            clock_pure::encode_tick_ms(at.as_millis()),
            Ordering::Relaxed,
        );
    }
}

/// Fleet image: starts the DDI runtime and the health policy on their own tasks, because the
/// clock app never returns. The policy marks the image valid after its dwell and rolls back at
/// its failure deadline, and acts on a pending slot only.
/// Healthy means the link is up, the MQTT session is connected, and a tick was drawn within
/// `clock_pure::HEALTH_TICK_WINDOW_MS`.
#[cfg(feature = "fleet")]
fn start_ddi(
    spawner: &Spawner,
    runtime: DdiRuntime,
    records: Records,
    stack: embassy_net::Stack<'static>,
    boot: Instant,
    mqtt: rustyfarian_esp_hal_network::mqtt::MqttHandle,
) {
    let (handle, runner) = match runtime.start(records, stack) {
        Ok(pair) => pair,
        Err(e) => {
            log::error!("DDI runtime start failed: {e}");
            reboot_after_error();
        }
    };
    spawn_or_reboot(spawner, "ddi", ddi_task(runner));
    spawn_or_reboot(spawner, "health", health_task(handle, boot, mqtt));
}

#[cfg(feature = "fleet")]
#[embassy_executor::task]
async fn ddi_task(runner: DdiRunner) -> ! {
    runner.run().await
}

/// Healthy means the link is up, the MQTT session is connected, and a tick was drawn within
/// `clock_pure::HEALTH_TICK_WINDOW_MS`.
#[cfg(feature = "fleet")]
#[embassy_executor::task]
async fn health_task(
    handle: DdiHandle,
    boot: Instant,
    mqtt: rustyfarian_esp_hal_network::mqtt::MqttHandle,
) {
    let verdict = handle
        .run_health_policy(boot, || {
            LINK.is_ready()
                && mqtt.is_connected()
                && clock_pure::tick_is_fresh(
                    Instant::now().as_millis(),
                    LAST_TICK_MS.load(Ordering::Relaxed),
                    clock_pure::HEALTH_TICK_WINDOW_MS,
                )
        })
        .await;
    log::info!("Health policy settled: {verdict:?}");
}

/// Default image: plain MQTT as configured, no extra hooks.
#[cfg(not(feature = "fleet"))]
fn fleet_session(builder: MqttBuilder) -> Option<(MqttBuilder, AppHooks)> {
    Some((builder, ()))
}

/// Provisioned path: join Wi-Fi, then hand the link, MQTT and the ring to the clock app.
///
/// The ring already shows the rainbow (`ring_task`'s default), which also stays when the
/// broker config is unusable.
async fn run_station(
    spawner: Spawner,
    handle: AsyncWifiHandle,
    cfg: &ProvisioningConfig,
    pending: bool,
    #[cfg(feature = "fleet")] runtime: DdiRuntime,
    #[cfg(feature = "fleet")] records: Records,
    #[cfg(feature = "fleet")] boot: Instant,
) {
    let AsyncWifiHandle {
        controller,
        stack,
        runner,
    } = handle;
    spawn_or_reboot(&spawner, "net", net_task(runner));
    spawn_or_reboot(&spawner, "link", link_task(&LINK, controller, stack));

    log::info!(
        "Free heap after Wi-Fi bring-up: {} of {} bytes",
        esp_alloc::HEAP.free(),
        HEAP_SIZE
    );

    let Some(config) = mqtt_config(cfg) else {
        park_or_roll_back(pending, "has an unusable MQTT config").await
    };
    let builder = MqttBuilder::new(config).subscribe(TICK_TOPIC, QoS::AtLeastOnce);
    #[cfg(feature = "fleet")]
    let session = fleet_session(builder, &runtime);
    #[cfg(not(feature = "fleet"))]
    let session = fleet_session(builder);
    let Some((builder, hooks)) = session else {
        park_or_roll_back(pending, "has no usable fleet session").await
    };
    let (mqtt, mqtt_runner) = match builder.build(stack) {
        Ok(pair) => pair,
        Err(e) => {
            log::error!("MQTT build failed: {}", e);
            park_or_roll_back(pending, "cannot build its MQTT client").await
        }
    };
    spawn_or_reboot(&spawner, "mqtt", mqtt_task(mqtt_runner));
    #[cfg(feature = "fleet")]
    spawn_or_reboot(&spawner, "sntp", sntp::sntp_task(stack, &LINK));
    #[cfg(feature = "fleet")]
    spawn_or_reboot(&spawner, "heap watch", heap_watch_task(mqtt));
    #[cfg(feature = "fleet")]
    start_ddi(&spawner, runtime, records, stack, boot, mqtt);
    log::info!("Subscribed to tick topic {:?}", TICK_TOPIC);

    let mode = clock_pure::parse_hands(HANDS_RAW).unwrap_or_default();
    let app_config = ClockAppConfig {
        tick_topic: TICK_TOPIC,
        colors: clock_pure::ClockColors::default(),
        brightness: mode.default_brightness(),
        mode,
        diagnostics: Some(diagnostics),
    };
    clock_app::run(&LINK, &mqtt, &mut HalRing, hooks, app_config).await
}

/// Portal path: serve the captive portal until the session ends, then reboot.
async fn run_portal(spawner: Spawner, wifi: WIFI<'static>, nvs: &NvsPartition, psk: &str) {
    // WPA2 AP with the per-device PSK (ADR-008). Never format `PortalConfig` or
    // `PortalPlan` with `{:?}`: upstream derives `Debug` on them and the output would
    // carry the PSK.
    let device_id = device_id();
    let portal_config = PortalConfig {
        ssid_prefix: AP_SSID_PREFIX,
        ssid_override: None,
        ap_password: Some(psk),
        channel: AP_CHANNEL,
        device_name: DeviceName::Fixed(device_id.as_str()),
        firmware_version: FIRMWARE_VERSION,
        profile: SchemaProfile::WifiMqttDevice,
        defaults: PortalDefaults {
            wifi_ssid: PREFILL_WIFI_SSID,
            mqtt_host: PREFILL_MQTT_HOST,
            mqtt_port: clock_pure::prefill_or(PREFILL_MQTT_PORT_RAW, DEFAULT_MQTT_PORT),
            mqtt_user: PREFILL_MQTT_USER,
            ..PortalDefaults::default()
        },
    };
    let builder = ProvisioningBuilder::new(portal_config).on_event(on_provisioning_event);
    // The fleet image provisions for its DDI client: the portal asks for the target token.
    #[cfg(feature = "fleet")]
    let builder =
        builder.with_identity(rustyfarian_esp_hal_network::provisioning::IdentityRule::Ddi);
    let session = match builder.start_scheduler_running(spawner, wifi, nvs, Rng::new()) {
        Ok(s) => s,
        Err(e) => {
            log::error!("Provisioning start failed: {:?}", e);
            reboot_after_error();
        }
    };

    let ip = session.ap_ip();
    // `start()` already rejected an invalid SSID; this re-derives it for the log line only.
    let ssid = resolve_softap_ssid(None, AP_SSID_PREFIX, &session.ap_mac());
    log::info!(
        "Provisioning AP \"{}\" up — open http://{}.{}.{}.{}/ to configure",
        ssid.as_ref().map_or("?", |s| s.as_str()),
        ip[0],
        ip[1],
        ip[2],
        ip[3]
    );
    log::info!(
        "Free heap after portal bring-up: {} of {} bytes",
        esp_alloc::HEAP.free(),
        HEAP_SIZE
    );

    match session.wait_outcome().await {
        ProvisioningOutcome::Committed(cfg) => {
            log::info!(
                "Credentials committed (ssid len={}, profile={:?})",
                cfg.wifi_ssid().len(),
                cfg.profile()
            );
            RING_MODE.signal(RingMode::Connecting);
            Timer::after_millis(COMMIT_FLUSH_MS).await;
            log::info!("Provisioning committed — restarting into normal boot");
        }
        ProvisioningOutcome::FactoryResetRequested => {
            // The session offers no erase, so nothing is erased from here.
            log::warn!("Factory reset requested but the hal session offers no erase — restarting");
        }
        _ => log::warn!("Provisioning ended without a commit — restarting"),
    }
    Timer::after_millis(LOG_DRAIN_MS).await;
    esp_hal::system::software_reset()
}
