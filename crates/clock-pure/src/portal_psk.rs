//! Per-device provisioning-portal PSK record.
//!
//! The PSK lives in a dedicated flash sector as a fixed 76-byte record.
//! Both tiers parse it with [`parse_psk_record`]; the host encoder
//! (`examples/psk_record.rs`) builds it with [`encode_psk_record`].
//! Both run the same validation, so what is written is always what is accepted.
//!
//! # Layout
//!
//! | Bytes   | Field                                            |
//! |:--------|:-------------------------------------------------|
//! | 0..4    | magic `RCPK`                                     |
//! | 4       | version (`1`)                                    |
//! | 5       | PSK length (8 to 63)                             |
//! | 6..8    | reserved, zero                                   |
//! | 8..72   | PSK bytes, zero-padded to 64                     |
//! | 72..76  | CRC-32 (IEEE) over bytes 0..72, little-endian    |
//!
//! Errors never carry key bytes, and no type here that holds the key
//! derives `Debug`.

use core::fmt;

/// Total record length in bytes (a multiple of 4).
pub const RECORD_LEN: usize = 76;
/// Record magic.
pub const MAGIC: [u8; 4] = *b"RCPK";
/// Record format version.
pub const VERSION: u8 = 1;
/// Shortest accepted PSK in bytes (WPA2 minimum).
pub const MIN_PSK_LEN: usize = 8;
/// Longest accepted PSK in bytes (WPA2 maximum for an ASCII passphrase).
pub const MAX_PSK_LEN: usize = 63;

const PSK_FIELD_LEN: usize = 64;
const PSK_START: usize = 8;
const CRC_START: usize = PSK_START + PSK_FIELD_LEN;

/// Why a PSK or a PSK record was rejected.
///
/// Carries no key material.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PskError {
    /// The record slice is shorter than [`RECORD_LEN`].
    TooShort,
    /// The magic bytes do not match.
    BadMagic,
    /// The version byte is not supported.
    BadVersion,
    /// The length is outside 8 to 63.
    BadLength,
    /// The CRC-32 does not match.
    BadCrc,
    /// A byte is outside 0x20 to 0x7E.
    BadChar,
    /// The PSK starts or ends with a space.
    BadSpace,
    /// The reserved bytes or the padding are not zero.
    BadPadding,
}

impl fmt::Display for PskError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::TooShort => "PSK record too short",
            Self::BadMagic => "PSK record magic mismatch",
            Self::BadVersion => "PSK record version unsupported",
            Self::BadLength => "PSK length must be 8 to 63 bytes",
            Self::BadCrc => "PSK record CRC mismatch",
            Self::BadChar => "PSK must be printable ASCII (0x20 to 0x7E)",
            Self::BadSpace => "PSK must not start or end with a space",
            Self::BadPadding => "PSK record reserved or padding bytes not zero",
        })
    }
}

/// CRC-32 (IEEE 802.3, reflected, polynomial 0xEDB88320) of `data`.
#[must_use]
pub fn crc32(data: &[u8]) -> u32 {
    let mut crc = u32::MAX;
    for &byte in data {
        crc ^= u32::from(byte);
        for _ in 0..8 {
            let mask = (crc & 1).wrapping_neg();
            crc = (crc >> 1) ^ (0xEDB8_8320 & mask);
        }
    }
    !crc
}

fn validate_bytes(psk: &[u8]) -> Result<(), PskError> {
    if !(MIN_PSK_LEN..=MAX_PSK_LEN).contains(&psk.len()) {
        return Err(PskError::BadLength);
    }
    if psk.iter().any(|b| !(0x20..=0x7E).contains(b)) {
        return Err(PskError::BadChar);
    }
    if psk.first() == Some(&b' ') || psk.last() == Some(&b' ') {
        return Err(PskError::BadSpace);
    }
    Ok(())
}

/// Validates a PSK without encoding it.
///
/// # Errors
///
/// Returns [`PskError::BadLength`], [`PskError::BadChar`] or
/// [`PskError::BadSpace`] when the PSK is not a valid 8 to 63 byte printable
/// ASCII passphrase without leading or trailing space.
pub fn validate_psk(psk: &str) -> Result<(), PskError> {
    validate_bytes(psk.as_bytes())
}

/// Encodes a PSK into a [`RECORD_LEN`]-byte record.
///
/// # Errors
///
/// Fails exactly when [`validate_psk`] fails.
///
/// # Example
///
/// ```
/// use clock_pure::portal_psk::{encode_psk_record, parse_psk_record};
///
/// let record = encode_psk_record("correct horse").unwrap();
/// assert_eq!(parse_psk_record(&record).unwrap(), "correct horse");
/// ```
pub fn encode_psk_record(psk: &str) -> Result<[u8; RECORD_LEN], PskError> {
    validate_psk(psk)?;
    let bytes = psk.as_bytes();
    let mut rec = [0u8; RECORD_LEN];
    rec[..4].copy_from_slice(&MAGIC);
    rec[4] = VERSION;
    // Length is at most 63 after validation.
    rec[5] = u8::try_from(bytes.len()).map_err(|_| PskError::BadLength)?;
    rec[PSK_START..PSK_START + bytes.len()].copy_from_slice(bytes);
    let crc = crc32(&rec[..CRC_START]);
    rec[CRC_START..].copy_from_slice(&crc.to_le_bytes());
    Ok(rec)
}

/// Parses a PSK record, returning the PSK borrowed from `raw`.
///
/// Only the first [`RECORD_LEN`] bytes are read, so a whole flash sector may
/// be passed.
///
/// # Errors
///
/// Returns a [`PskError`] for a short slice, bad magic, version, CRC or
/// length, a byte outside 0x20 to 0x7E, a leading or trailing space, or
/// non-zero reserved or padding bytes.
pub fn parse_psk_record(raw: &[u8]) -> Result<&str, PskError> {
    let rec = raw.get(..RECORD_LEN).ok_or(PskError::TooShort)?;
    if rec[..4] != MAGIC {
        return Err(PskError::BadMagic);
    }
    if rec[4] != VERSION {
        return Err(PskError::BadVersion);
    }
    let mut stored = [0u8; 4];
    stored.copy_from_slice(&rec[CRC_START..]);
    if u32::from_le_bytes(stored) != crc32(&rec[..CRC_START]) {
        return Err(PskError::BadCrc);
    }
    let len = usize::from(rec[5]);
    if !(MIN_PSK_LEN..=MAX_PSK_LEN).contains(&len) {
        return Err(PskError::BadLength);
    }
    if rec[6] != 0 || rec[7] != 0 {
        return Err(PskError::BadPadding);
    }
    let field = &rec[PSK_START..CRC_START];
    let (psk, pad) = field.split_at(len);
    if pad.iter().any(|&b| b != 0) {
        return Err(PskError::BadPadding);
    }
    validate_bytes(psk)?;
    core::str::from_utf8(psk).map_err(|_| PskError::BadChar)
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    const GOOD: &str = "abcdEFGH1234";

    fn good() -> [u8; RECORD_LEN] {
        encode_psk_record(GOOD).unwrap()
    }

    fn refresh_crc(rec: &mut [u8; RECORD_LEN]) {
        let crc = crc32(&rec[..CRC_START]);
        rec[CRC_START..].copy_from_slice(&crc.to_le_bytes());
    }

    #[test]
    fn crc32_check_value() {
        assert_eq!(crc32(b"123456789"), 0xCBF4_3926);
        assert_eq!(crc32(b""), 0);
    }

    #[test]
    fn round_trip_and_layout() {
        let rec = good();
        assert_eq!(&rec[..4], b"RCPK");
        assert_eq!(rec[4], 1);
        assert_eq!(usize::from(rec[5]), GOOD.len());
        assert_eq!(parse_psk_record(&rec), Ok(GOOD));
        let mut sector = [0xFFu8; 4096];
        sector[..RECORD_LEN].copy_from_slice(&rec);
        assert_eq!(parse_psk_record(&sector), Ok(GOOD));
    }

    #[test]
    fn erased_and_zeroed_flash_rejected() {
        assert_eq!(
            parse_psk_record(&[0xFF; RECORD_LEN]),
            Err(PskError::BadMagic)
        );
        assert_eq!(
            parse_psk_record(&[0x00; RECORD_LEN]),
            Err(PskError::BadMagic)
        );
    }

    #[test]
    fn truncation_rejected() {
        let rec = good();
        assert_eq!(
            parse_psk_record(&rec[..RECORD_LEN - 1]),
            Err(PskError::TooShort)
        );
        assert_eq!(parse_psk_record(&[]), Err(PskError::TooShort));
    }

    #[test]
    fn bad_header_fields() {
        let mut rec = good();
        rec[0] = b'X';
        assert_eq!(parse_psk_record(&rec), Err(PskError::BadMagic));
        let mut rec = good();
        rec[4] = 2;
        assert_eq!(parse_psk_record(&rec), Err(PskError::BadVersion));
        let mut rec = good();
        rec[PSK_START] ^= 1;
        assert_eq!(parse_psk_record(&rec), Err(PskError::BadCrc));
    }

    #[test]
    fn length_boundaries() {
        let cases = [(7, false), (8, true), (63, true), (64, false)];
        for (n, ok) in cases {
            let psk = "a".repeat(n);
            assert_eq!(encode_psk_record(&psk).is_ok(), ok, "len {n}");
            assert_eq!(validate_psk(&psk).is_ok(), ok, "len {n}");
        }
        let mut rec = good();
        rec[5] = 64;
        refresh_crc(&mut rec);
        assert_eq!(parse_psk_record(&rec), Err(PskError::BadLength));
        rec[5] = 7;
        refresh_crc(&mut rec);
        assert_eq!(parse_psk_record(&rec), Err(PskError::BadLength));
    }

    #[test]
    fn character_rules() {
        assert_eq!(encode_psk_record("abcd\u{1}efgh"), Err(PskError::BadChar));
        assert_eq!(encode_psk_record("abcd\u{7f}efgh"), Err(PskError::BadChar));
        assert_eq!(encode_psk_record("abcd\u{e9}efgh"), Err(PskError::BadChar));
        assert_eq!(encode_psk_record(" abcdefgh"), Err(PskError::BadSpace));
        assert_eq!(encode_psk_record("abcdefgh "), Err(PskError::BadSpace));
        assert!(encode_psk_record("abcd efgh").is_ok());
        let mut rec = good();
        rec[PSK_START] = 0x01;
        refresh_crc(&mut rec);
        assert_eq!(parse_psk_record(&rec), Err(PskError::BadChar));
        let mut rec = good();
        rec[PSK_START] = b' ';
        refresh_crc(&mut rec);
        assert_eq!(parse_psk_record(&rec), Err(PskError::BadSpace));
    }

    #[test]
    fn nonzero_padding_and_reserved_rejected() {
        let mut rec = good();
        rec[CRC_START - 1] = 1;
        refresh_crc(&mut rec);
        assert_eq!(parse_psk_record(&rec), Err(PskError::BadPadding));
        let mut rec = good();
        rec[6] = 1;
        refresh_crc(&mut rec);
        assert_eq!(parse_psk_record(&rec), Err(PskError::BadPadding));
    }

    #[test]
    fn error_display_has_no_key() {
        let err = encode_psk_record(" secretvalue").unwrap_err();
        let mut out = std::string::String::new();
        core::fmt::Write::write_fmt(&mut out, format_args!("{err} {err:?}")).unwrap();
        assert!(!out.contains("secretvalue"));
    }

    proptest! {
        #[test]
        fn valid_psk_round_trips(psk in "[!-~][ -~]{6,61}[!-~]") {
            let rec = encode_psk_record(&psk).unwrap();
            prop_assert_eq!(parse_psk_record(&rec), Ok(psk.as_str()));
        }

        #[test]
        fn encode_and_validate_agree(psk in ".{0,70}") {
            let enc = encode_psk_record(&psk);
            prop_assert_eq!(enc.is_ok(), validate_psk(&psk).is_ok());
            if let Ok(rec) = enc {
                prop_assert_eq!(parse_psk_record(&rec), Ok(psk.as_str()));
            }
        }

        #[test]
        fn random_bytes_never_panic(raw in proptest::collection::vec(any::<u8>(), 0..200)) {
            let _ = parse_psk_record(&raw);
        }
    }
}
