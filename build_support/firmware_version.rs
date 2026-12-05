//! Resolves the firmware version baked into the image.
//!
//! Included by both build scripts via `#[path]` and unit-tested on the host with plain
//! `rustc --test` (`just firmware-version-tests`), since the firmware crates themselves
//! cannot run `cargo test` on the host.

/// Returns the version the firmware reports.
///
/// `override_raw` is the raw `FIRMWARE_VERSION_OVERRIDE` value: unset or blank falls back
/// to `package`, a set value is trimmed and must be `MAJOR.MINOR.PATCH` with every part
/// below 65536. Each part must fit the `u16` fields of the network crate's `Version`, or
/// every device would reject the manifest as `manifest_invalid`.
pub fn resolve(override_raw: Option<&str>, package: &str) -> Result<String, String> {
    match override_raw.map(str::trim).filter(|v| !v.is_empty()) {
        Some(v) => {
            let semver =
                v.split('.').count() == 3 && v.split('.').all(|part| part.parse::<u16>().is_ok());
            if !semver {
                return Err(format!(
                    "FIRMWARE_VERSION_OVERRIDE=\"{v}\" is not MAJOR.MINOR.PATCH with parts below 65536"
                ));
            }
            Ok(v.to_string())
        }
        None => Ok(package.to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unset_or_blank_uses_the_package_version() {
        assert_eq!(resolve(None, "0.1.0").unwrap(), "0.1.0");
        assert_eq!(resolve(Some(""), "0.1.0").unwrap(), "0.1.0");
        assert_eq!(resolve(Some("  \t"), "0.1.0").unwrap(), "0.1.0");
    }

    #[test]
    fn a_valid_override_is_trimmed_and_wins() {
        assert_eq!(resolve(Some(" 0.4.4\n"), "0.1.0").unwrap(), "0.4.4");
        assert_eq!(
            resolve(Some("65535.65535.65535"), "0.1.0").unwrap(),
            "65535.65535.65535"
        );
    }

    #[test]
    fn a_sign_or_leading_zeros_pass_as_u16_parsing_allows() {
        assert_eq!(resolve(Some("+1.2.3"), "0.1.0").unwrap(), "+1.2.3");
        assert_eq!(resolve(Some("01.02.03"), "0.1.0").unwrap(), "01.02.03");
    }

    #[test]
    fn a_malformed_override_names_the_variable_and_the_value() {
        for bad in [
            "1.2",
            "1.2.3.4",
            "1.2.x",
            "1..3",
            "-1.2.3",
            "v1.2.3",
            "1.2.65536",
        ] {
            let e = resolve(Some(bad), "0.1.0").unwrap_err();
            assert!(e.contains("FIRMWARE_VERSION_OVERRIDE"), "{e}");
            assert!(e.contains(bad), "{e}");
        }
    }

    #[test]
    fn the_package_version_is_not_validated() {
        assert_eq!(resolve(None, "0.1.0-rc1").unwrap(), "0.1.0-rc1");
    }
}
