//! Resolves the wall-clock floor and the NTP server baked into the firmware.
//!
//! Included by `build.rs` via `#[path]` and unit-tested on the host with plain
//! `rustc --test` (`just clock-floor-tests`), since the firmware crate itself
//! cannot run `cargo test` on the host.

/// 2024-01-01T00:00:00Z. No image is built before it, so no floor is lower.
pub const FALLBACK_FLOOR_SECS: u64 = 1_704_067_200;

/// How far past the build host's clock a floor may sit before the build refuses it.
pub const MAX_FUTURE_SKEW_SECS: u64 = 86_400;

/// NTP server used when `NTP_SERVER` is unset or blank.
pub const DEFAULT_NTP_SERVER: &str = "ntp.clusterhat.rustbox";

/// A resolved floor and whether it came from the fixed fallback.
#[derive(Debug, PartialEq, Eq)]
pub struct Floor {
    pub secs: u64,
    pub used_fallback: bool,
}

fn parse_secs(source: &str, raw: &str) -> Result<u64, String> {
    raw.trim().parse::<u64>().map_err(|_| {
        format!(
            "{source}=\"{}\" is not a Unix time in whole seconds",
            raw.trim()
        )
    })
}

/// Returns the clock floor in Unix seconds.
///
/// `source_date_epoch` is the raw `SOURCE_DATE_EPOCH` value: unset or blank falls
/// through, a set value is trimmed and must be whole seconds. `git_commit_time` is
/// the raw output of `git log -1 --format=%ct HEAD`, or `None` when git failed or
/// printed nothing usable. With neither, the fixed fallback applies. The result is
/// at least the fallback, and a floor more than a day past `now_secs` is refused
/// because it would block every TLS handshake until the clock caught up.
pub fn resolve(
    source_date_epoch: Option<&str>,
    git_commit_time: Option<&str>,
    now_secs: u64,
) -> Result<Floor, String> {
    let (value, used_fallback) = match source_date_epoch.map(str::trim).filter(|v| !v.is_empty()) {
        Some(raw) => (parse_secs("SOURCE_DATE_EPOCH", raw)?, false),
        None => match git_commit_time
            .map(str::trim)
            .filter(|v| !v.is_empty())
            .and_then(|v| v.parse::<u64>().ok())
        {
            Some(t) => (t, false),
            None => (FALLBACK_FLOOR_SECS, true),
        },
    };
    let secs = value.max(FALLBACK_FLOOR_SECS);
    if secs > now_secs.saturating_add(MAX_FUTURE_SKEW_SECS) {
        return Err(format!(
            "the clock floor {secs} is more than a day past this machine's clock ({now_secs}); a future-dated commit or SOURCE_DATE_EPOCH would block TLS until then"
        ));
    }
    Ok(Floor {
        secs,
        used_fallback,
    })
}

/// Returns the NTP server for a raw `NTP_SERVER` value.
///
/// Unset, empty, or whitespace-only means the default. A set value is trimmed and
/// must be a dotted IPv4 address or a hostname (at most 253 characters, labels of
/// 1 to 63 letters, digits, or inner hyphens). The firmware trims the same way.
pub fn resolve_ntp_server(raw: Option<&str>) -> Result<String, String> {
    let server = match raw.map(str::trim).filter(|s| !s.is_empty()) {
        Some(s) => s,
        None => return Ok(DEFAULT_NTP_SERVER.to_string()),
    };
    let label_ok = |l: &str| {
        (1..=63).contains(&l.len())
            && l.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
            && !l.starts_with('-')
            && !l.ends_with('-')
    };
    let all_numeric = server.bytes().all(|b| b.is_ascii_digit() || b == b'.');
    let valid = server.len() <= 253
        && server.split('.').all(label_ok)
        && (!all_numeric || server.parse::<std::net::Ipv4Addr>().is_ok())
        && !server
            .rsplit('.')
            .next()
            .is_some_and(|l| l.bytes().all(|b| b.is_ascii_digit()) && !all_numeric);
    if valid {
        Ok(server.to_string())
    } else {
        Err(format!(
            "NTP_SERVER=\"{server}\" must be a hostname or an IPv4 address (letters, digits, hyphens and dots, labels up to 63 characters)"
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: u64 = 1_800_000_000;

    #[test]
    fn source_date_epoch_wins_and_is_trimmed() {
        let f = resolve(Some(" 1760000000 "), Some("1750000000"), NOW).unwrap();
        assert_eq!(
            f,
            Floor {
                secs: 1_760_000_000,
                used_fallback: false
            }
        );
    }

    #[test]
    fn invalid_source_date_epoch_is_an_error_not_a_fallthrough() {
        assert!(resolve(Some("yesterday"), Some("1750000000"), NOW).is_err());
        assert!(resolve(Some("-5"), None, NOW).is_err());
    }

    #[test]
    fn blank_source_date_epoch_falls_through_to_git() {
        let f = resolve(Some("  "), Some("1750000000\n"), NOW).unwrap();
        assert_eq!(f.secs, 1_750_000_000);
        assert!(!f.used_fallback);
        assert_eq!(
            resolve(Some(""), Some("1750000000"), NOW).unwrap().secs,
            1_750_000_000
        );
    }

    #[test]
    fn missing_or_unusable_git_output_uses_the_fallback() {
        for git in [None, Some(""), Some("not a number")] {
            let f = resolve(None, git, NOW).unwrap();
            assert_eq!(
                f,
                Floor {
                    secs: FALLBACK_FLOOR_SECS,
                    used_fallback: true
                }
            );
        }
    }

    #[test]
    fn floor_never_drops_below_the_fallback() {
        let f = resolve(Some("1000000000"), None, NOW).unwrap();
        assert_eq!(f.secs, FALLBACK_FLOOR_SECS);
        assert!(!f.used_fallback);
    }

    #[test]
    fn future_floor_is_bounded_by_one_day() {
        let within = NOW + MAX_FUTURE_SKEW_SECS;
        assert_eq!(
            resolve(Some(&within.to_string()), None, NOW).unwrap().secs,
            within,
            "a SOURCE_DATE_EPOCH up to a day ahead is kept, not lowered"
        );
        assert!(resolve(
            Some(&(NOW + MAX_FUTURE_SKEW_SECS + 1).to_string()),
            None,
            NOW
        )
        .is_err());
        assert!(resolve(None, Some(&(NOW + 10 * 86_400).to_string()), NOW).is_err());
    }

    #[test]
    fn ntp_server_default_and_valid_values() {
        assert_eq!(resolve_ntp_server(None).unwrap(), "ntp.clusterhat.rustbox");
        assert_eq!(
            resolve_ntp_server(Some("  \t")).unwrap(),
            "ntp.clusterhat.rustbox"
        );
        assert_eq!(
            resolve_ntp_server(Some(" 192.168.1.1 ")).unwrap(),
            "192.168.1.1"
        );
        assert_eq!(
            resolve_ntp_server(Some("pool.ntp.org")).unwrap(),
            "pool.ntp.org"
        );
        assert_eq!(resolve_ntp_server(Some("ntp-1")).unwrap(), "ntp-1");
    }

    #[test]
    fn ntp_server_rejects_malformed_values() {
        for bad in [
            "ntp server",
            "ntp..org",
            ".ntp.org",
            "ntp.org.",
            "-ntp.org",
            "ntp-.org",
            "ntp_x.org",
            "tické.org",
            "300.1.1.1",
            "1.2.3",
            "999",
            "ntp.org:123",
            "http://ntp.org",
        ] {
            assert!(resolve_ntp_server(Some(bad)).is_err(), "{bad}");
        }
        assert!(resolve_ntp_server(Some(&"a".repeat(64))).is_err());
        assert!(resolve_ntp_server(Some(&format!(
            "{}.{}.{}.{}",
            "a".repeat(63),
            "b".repeat(63),
            "c".repeat(63),
            "d".repeat(63)
        )))
        .is_err());
    }
}
