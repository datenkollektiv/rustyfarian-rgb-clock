//! The SNTP wall clock of the fleet image (feature `fleet`).
//!
//! A port of the example helper `examples/common/sntp.rs` of `rustyfarian-esp-hal-network`
//! 0.9.0 (same owner, MIT or Apache-2.0): `sntpc` over one short-lived `embassy-net` UDP
//! socket, a DNS A lookup, three attempts, then the `juggler::sntp::SyncBackoff` pauses.
//! The pure rules stay upstream's: `NtpServer::parse`, `check_ntp_time` (plausible window)
//! and `check_ntp_step` (a later answer never pulls the clock back by more than 5 s).
//!
//! Differences from the example:
//!
//! - The server is the build-time `NTP_SERVER` (`build.rs` guarantees it is set and valid).
//! - An answer counts only at or above the build-time floor `CLOCK_FLOOR_SECS`
//!   (`clock_pure::is_wall_clock_set`), because the TLS gate of upstream knows only
//!   2024-01-01. A lower answer is a failed attempt and never reaches `tls::set_wall_clock`.
//! - The task starts at link-up, so no query goes out before DHCP.
//!
//! SNTP is unauthenticated: the first answer of a boot is trusted from the floor on
//! (upstream bug 026); the same threat note as the ESP-IDF tier.

use core::cell::Cell;
use core::fmt;
use core::future::{poll_fn, Future};
use core::net::{Ipv4Addr, SocketAddr};
use core::pin::pin;

use embassy_net::dns::DnsQueryType;
use embassy_net::udp::{PacketMetadata, UdpSocket};
use embassy_net::{IpAddress, Stack};
use embassy_time::{with_timeout, Duration, Instant, Timer};
use juggler::sntp::{
    check_ntp_step, check_ntp_time, ClockStepBack, ImplausibleTime, NtpHost, NtpServer,
    SyncBackoff, SyncOutcome,
};
use juggler::tls::{WallClockAnchor, WALL_CLOCK_FLOOR_SECS};
use rustyfarian_esp_hal_network::tls::set_wall_clock;
use rustyfarian_esp_hal_network::wifi::WiFiManager;
use sntpc::{get_time, NtpContext, NtpTimestampGenerator};
use sntpc_net_embassy::UdpSocketWrapper;

/// NTP server of this build, validated by `build.rs`.
const NTP_SERVER: &str = env!("NTP_SERVER");

/// Attempts of one sync call.
const ATTEMPTS: u8 = 3;
/// How long one DNS lookup may take.
const DNS_TIMEOUT: Duration = Duration::from_secs(5);
/// How long one query waits for the answer.
const QUERY_TIMEOUT: Duration = Duration::from_secs(4);
/// The pause between two attempts.
const RETRY_PAUSE: Duration = Duration::from_secs(2);
/// Most IPv4 addresses kept from one lookup; matches smoltcp's `dns-max-result-count-4`.
const MAX_ADDRESSES: usize = 4;
/// One WARN per boot when the clock is still unset this long after link-up (as on ESP-IDF).
const CLOCK_UNSET_WARN_AFTER: Duration = Duration::from_secs(10);

/// How often a backoff pause checks for a re-association while the clock is unset.
const RELINK_POLL: Duration = Duration::from_secs(1);

/// The build-time floor; an unparseable value reads as "never set", as on the ESP-IDF tier.
fn clock_floor_secs() -> u64 {
    env!("CLOCK_FLOOR_SECS").trim().parse().unwrap_or(u64::MAX)
}

/// The clock the last accepted answer set, so a later answer cannot push it back.
static SNTP_CLOCK: SntpClock = SntpClock(critical_section::Mutex::new(Cell::new(None)));

/// The anchor behind a critical section (the ESP32-C3 has no atomic 64-bit store).
struct SntpClock(critical_section::Mutex<Cell<Option<WallClockAnchor>>>);

impl SntpClock {
    fn set(&self, unix_secs: u64) {
        let anchor = WallClockAnchor::new(unix_secs, uptime());
        critical_section::with(|cs| self.0.borrow(cs).set(Some(anchor)));
    }

    fn secs(&self) -> Option<u64> {
        critical_section::with(|cs| self.0.borrow(cs).get()).map(|anchor| anchor.now(uptime()))
    }
}

fn uptime() -> core::time::Duration {
    core::time::Duration::from_micros(Instant::now().as_micros())
}

/// Why an attempt did not set the clock.
#[derive(Debug)]
enum SntpError {
    /// The name has no A record, or the lookup failed.
    Resolve,
    /// The lookup or the query ran into its deadline.
    Timeout,
    /// The exchange failed.
    Query(sntpc::Error),
    /// Every address of the server sent a kiss-of-death.
    Refused(sntpc::Error),
    /// Outside the plausible window of `juggler::sntp`.
    Implausible(ImplausibleTime),
    /// Plausible, but below the build-time floor.
    BelowFloor { secs: u64, floor: u64 },
    /// Would pull the clock back by more than `juggler::sntp::MAX_NTP_STEP_BACK`.
    SteppedBack(ClockStepBack),
}

impl fmt::Display for SntpError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Resolve => f.write_str("no IPv4 address for the NTP host"),
            Self::Timeout => f.write_str("no answer within the deadline"),
            Self::Query(e) => write!(f, "query failed: {e:?}"),
            Self::Refused(e) => write!(f, "every address sent a kiss-of-death, the last: {e:?}"),
            Self::Implausible(e) => write!(f, "{e}"),
            Self::BelowFloor { secs, floor } => write!(
                f,
                "answer {secs} is below the build-time floor {floor}; the clock stays unset"
            ),
            Self::SteppedBack(e) => write!(f, "{e}"),
        }
    }
}

/// The client clock of `sntpc`: the TLS floor plus the uptime, which pins the NTP era.
#[derive(Clone, Copy, Default)]
struct ReferenceClock {
    micros: u64,
}

impl NtpTimestampGenerator for ReferenceClock {
    fn init(&mut self) {
        self.micros = Instant::now().as_micros();
    }

    fn timestamp_sec(&self) -> u64 {
        WALL_CLOCK_FLOOR_SECS + self.micros / 1_000_000
    }

    fn timestamp_subsec_micros(&self) -> u32 {
        (self.micros % 1_000_000) as u32
    }
}

/// The IPv4 addresses of one lookup; never empty once built.
struct Addresses {
    ips: [Ipv4Addr; MAX_ADDRESSES],
    len: usize,
}

impl Addresses {
    /// Position `n`, wrapping, so a retry asks the next server.
    fn nth(&self, n: usize) -> Ipv4Addr {
        self.ips[n % self.len]
    }

    /// Drops position `n`; `false` when no address is left.
    fn remove(&mut self, n: usize) -> bool {
        let index = n % self.len;
        self.ips.copy_within(index + 1..self.len, index);
        self.len -= 1;
        self.len > 0
    }
}

async fn resolve(stack: Stack<'static>, host: NtpHost<'_>) -> Result<Addresses, SntpError> {
    let mut found = Addresses {
        ips: [Ipv4Addr::UNSPECIFIED; MAX_ADDRESSES],
        len: 0,
    };
    match host {
        NtpHost::Ip(ip) => {
            found.ips[0] = ip;
            found.len = 1;
        }
        NtpHost::Name(name) => {
            match with_timeout(DNS_TIMEOUT, stack.dns_query(name, DnsQueryType::A)).await {
                Err(_) => return Err(SntpError::Timeout),
                Ok(Err(e)) => {
                    log::warn!("DNS lookup of {name} failed: {e:?}");
                    return Err(SntpError::Resolve);
                }
                Ok(Ok(answers)) => {
                    for answer in answers.iter() {
                        let ip = match answer {
                            IpAddress::Ipv4(ip) => *ip,
                            #[allow(unreachable_patterns)]
                            _ => continue,
                        };
                        if found.len == MAX_ADDRESSES {
                            break;
                        }
                        found.ips[found.len] = ip;
                        found.len += 1;
                    }
                }
            }
        }
    }
    if found.len == 0 {
        return Err(SntpError::Resolve);
    }
    Ok(found)
}

/// One query on a fresh socket, so a late answer of an earlier attempt never reaches it.
async fn query_once(stack: Stack<'static>, addr: SocketAddr) -> Result<u64, SntpError> {
    let mut rx_meta = [PacketMetadata::EMPTY; 1];
    let mut rx_buffer = [0u8; 128];
    let mut tx_meta = [PacketMetadata::EMPTY; 1];
    let mut tx_buffer = [0u8; 128];
    let mut socket = UdpSocket::new(
        stack,
        &mut rx_meta,
        &mut rx_buffer,
        &mut tx_meta,
        &mut tx_buffer,
    );
    socket
        .bind(0)
        .map_err(|_| SntpError::Query(sntpc::Error::Network))?;
    let socket = UdpSocketWrapper::from(socket);
    let context = NtpContext::new(ReferenceClock::default());
    match with_timeout(QUERY_TIMEOUT, get_time(addr, &socket, context)).await {
        Err(_) => Err(SntpError::Timeout),
        Ok(Err(e)) => Err(SntpError::Query(e)),
        Ok(Ok(result)) => Ok(result.sec()),
    }
}

/// Asks `server` for the time; on success sets the TLS wall clock.
///
/// Lookups and queries are counted apart, so a failed lookup never costs an address its
/// turn: up to [`ATTEMPTS`] lookups until one succeeds, then up to [`ATTEMPTS`] queries, or
/// one per resolved address when the lookup returned more.
///
/// An answer must be plausible, at or above `floor`, and not a step back; otherwise it is
/// a failed attempt and `tls::set_wall_clock` is not called.
async fn sync_wall_clock(
    stack: Stack<'static>,
    server: NtpServer<'_>,
    floor: u64,
) -> Result<u64, SntpError> {
    let mut last = SntpError::Timeout;
    let mut addresses: Option<Addresses> = None;
    let mut next = 0;
    let mut limit = usize::from(ATTEMPTS);
    let mut lookups: u8 = 0;
    let mut attempt = 0;
    while lookups < ATTEMPTS && attempt < limit {
        if lookups > 0 || attempt > 0 {
            Timer::after(RETRY_PAUSE).await;
        }
        if addresses.is_none() {
            lookups += 1;
            match resolve(stack, server.host).await {
                Ok(found) => {
                    // The lookup budget is spent only by failures.
                    lookups = 0;
                    limit = limit.max(found.len);
                    addresses = Some(found);
                }
                Err(e) => {
                    log::warn!("SNTP lookup {lookups}/{ATTEMPTS} of {server} failed: {e}");
                    last = e;
                    continue;
                }
            }
        }
        let Some(found) = addresses.as_mut() else {
            continue;
        };
        attempt += 1;
        let ip = found.nth(next);
        let outcome = match query_once(stack, SocketAddr::new(ip.into(), server.port)).await {
            Ok(secs) => check_ntp_time(secs)
                .map_err(SntpError::Implausible)
                .and_then(|secs| {
                    if clock_pure::is_wall_clock_set(secs, floor) {
                        Ok(secs)
                    } else {
                        Err(SntpError::BelowFloor { secs, floor })
                    }
                })
                .and_then(|secs| {
                    check_ntp_step(secs, SNTP_CLOCK.secs()).map_err(SntpError::SteppedBack)
                }),
            Err(e) => Err(e),
        };
        match outcome {
            Ok(secs) => {
                set_wall_clock(secs);
                SNTP_CLOCK.set(secs);
                return Ok(secs);
            }
            Err(SntpError::Query(kod @ sntpc::Error::KissOfDeath(_))) => {
                if !found.remove(next) {
                    log::error!(
                        "SNTP {server} ({ip}) sent a kiss-of-death and no other address is left: {kod:?}"
                    );
                    return Err(SntpError::Refused(kod));
                }
                log::warn!(
                    "SNTP attempt {attempt}/{limit}: {server} ({ip}) sent a kiss-of-death, moving on: {kod:?}"
                );
                last = SntpError::Query(kod);
            }
            Err(e) => {
                log::warn!("SNTP attempt {attempt}/{limit} to {server} ({ip}) failed: {e}");
                next += 1;
                last = e;
            }
        }
    }
    log::error!("Wall clock not set from {server}: {last}");
    Err(last)
}

/// Runs one sync call; while the clock is unset, warns once when the call is still
/// running (or has failed) [`CLOCK_UNSET_WARN_AFTER`] after link-up.
async fn sync_with_warning(
    stack: Stack<'static>,
    server: NtpServer<'_>,
    floor: u64,
    warn_at: Option<Instant>,
    warned: &mut bool,
) -> Result<u64, SntpError> {
    let mut sync = pin!(sync_wall_clock(stack, server, floor));
    let Some(warn_at) = warn_at.filter(|_| !*warned) else {
        return sync.await;
    };
    let mut timer = pin!(Timer::at(warn_at));
    poll_fn(|cx| {
        if !*warned && timer.as_mut().poll(cx).is_ready() {
            *warned = true;
            log::warn!(
                "Wall clock still below the build-time floor {} s after link-up; no mqtts connection starts until it is set",
                CLOCK_UNSET_WARN_AFTER.as_secs()
            );
        }
        sync.as_mut().poll(cx)
    })
    .await
}

fn next_pause(backoff: &mut SyncBackoff, result: &Result<u64, SntpError>) -> Duration {
    let outcome = match result {
        Ok(_) => SyncOutcome::Set,
        Err(SntpError::Refused(_)) => SyncOutcome::Refused,
        Err(_) => SyncOutcome::Failed,
    };
    Duration::from_secs(backoff.after(outcome).as_secs())
}

/// Waits out `pause` after a sync call. While the clock is unset (`announced` is false) it
/// also logs the once-per-boot unset WARN on time and ends early, returning `true`, when
/// the link has associated again since `seen`, so a long backoff never outlasts an outage.
/// A `cooldown` pause (every address refused us) is never cut short: a re-association
/// must not make the clock ask a server again that told it to stay away.
/// Once the clock is set it is a plain sleep.
async fn wait_before_retry(
    link: &WiFiManager,
    pause: Duration,
    linked_at: Instant,
    seen: &mut u32,
    announced: bool,
    cooldown: bool,
    warned: &mut bool,
) -> bool {
    if announced {
        Timer::after(pause).await;
        return false;
    }
    let end = Instant::now() + pause;
    loop {
        let now = Instant::now();
        if now >= end {
            // A re-association during a cooldown is used up by the sync that follows.
            *seen = link.connect_count();
            return false;
        }
        if !*warned && now >= linked_at + CLOCK_UNSET_WARN_AFTER {
            *warned = true;
            log::warn!(
                "Wall clock still below the build-time floor {} s after link-up; no mqtts connection starts until it is set",
                CLOCK_UNSET_WARN_AFTER.as_secs()
            );
        }
        let count = link.connect_count();
        if !cooldown && count != *seen && link.is_ready() {
            *seen = count;
            return true;
        }
        Timer::after(RELINK_POLL).await;
    }
}

/// Waits for link-up, then syncs for as long as the image runs: the first success opens
/// the TLS gate, later ones follow the `SyncBackoff` pauses.
#[embassy_executor::task]
pub async fn sntp_task(stack: Stack<'static>, link: &'static WiFiManager) {
    let Ok(server) = NtpServer::parse(NTP_SERVER) else {
        // build.rs validated the value with the same rules, so this cannot happen.
        log::error!("NTP_SERVER is not a valid server spec; no wall clock");
        return;
    };
    let floor = clock_floor_secs();
    link.wait_connected().await;
    let linked_at = Instant::now();
    log::info!("Link up {} s after boot", linked_at.as_secs());

    let mut seen = link.connect_count();
    let mut backoff = SyncBackoff::new();
    let mut warned = false;
    let mut announced = false;
    loop {
        let warn_at = (!announced).then(|| linked_at + CLOCK_UNSET_WARN_AFTER);
        let result = sync_with_warning(stack, server, floor, warn_at, &mut warned).await;
        let pause = next_pause(&mut backoff, &result);
        let cooldown = matches!(result, Err(SntpError::Refused(_)));
        match result {
            Ok(secs) => {
                if !announced {
                    announced = true;
                    log::info!(
                        "Wall clock at or above the build-time floor {} s after boot",
                        Instant::now().as_secs()
                    );
                }
                log::info!(
                    "Wall clock set to {secs} from {server}; next sync in {} s",
                    pause.as_secs()
                );
            }
            Err(_) => log::warn!(
                "No usable time from {server}; next sync in {} s",
                pause.as_secs()
            ),
        }
        if wait_before_retry(
            link,
            pause,
            linked_at,
            &mut seen,
            announced,
            cooldown,
            &mut warned,
        )
        .await
        {
            log::info!("Link re-associated while the clock is unset; syncing again at once");
            backoff = SyncBackoff::new();
        }
    }
}
