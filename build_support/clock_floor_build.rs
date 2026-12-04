//! Reads the build-time wall-clock floor from `SOURCE_DATE_EPOCH` and git, then emits it.
//!
//! Included by both build scripts via `#[path]`, next to `clock_floor.rs`, which the
//! including crate root must declare as `mod clock_floor;`. The decision logic lives in
//! `clock_floor.rs` and is unit-tested by `just clock-floor-tests`; this file only spawns
//! git and reads the environment, so it is not host-tested.

use crate::clock_floor;

/// Emits the `rerun-if-*` lines and `CLOCK_FLOOR_SECS` for the wall-clock floor.
///
/// `build_support_dir` is the `build_support/` directory as seen from the build script's
/// working directory, which cargo sets to the package root: `build_support` for the root
/// build, `../../build_support` for the esp-hal crate.
///
/// The floor is `SOURCE_DATE_EPOCH` (release bundles set it), else the HEAD commit time,
/// else a fixed fallback with a warning. A clock below the floor is treated as unset, so
/// TLS never trusts a time that predates this build.
/// Returns `true` when the fixed fallback was used, so a caller can refuse it.
pub fn emit(build_support_dir: &str) -> bool {
    println!("cargo:rerun-if-changed={build_support_dir}/clock_floor.rs");
    println!("cargo:rerun-if-env-changed=SOURCE_DATE_EPOCH");
    let git_path = |args: &[&str]| {
        std::process::Command::new("git")
            .args(args)
            .output()
            .ok()
            .filter(|o| o.status.success())
            .and_then(|o| String::from_utf8(o.stdout).ok())
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
    };
    let head_ref = git_path(&["symbolic-ref", "-q", "HEAD"]);
    let mut watched = vec![git_path(&["rev-parse", "--git-path", "HEAD"])];
    if let Some(r) = &head_ref {
        watched.push(git_path(&["rev-parse", "--git-path", r]));
    }
    for p in watched.into_iter().flatten() {
        if std::path::Path::new(&p).exists() {
            println!("cargo:rerun-if-changed={p}");
        }
    }
    let source_date_epoch = std::env::var("SOURCE_DATE_EPOCH").ok();
    let commit_time = std::process::Command::new("git")
        .args(["log", "-1", "--format=%ct", "HEAD"])
        .output()
        .ok()
        .filter(|o| o.status.success())
        .and_then(|o| String::from_utf8(o.stdout).ok());
    let now_secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    let floor = clock_floor::resolve(
        source_date_epoch.as_deref(),
        commit_time.as_deref(),
        now_secs,
    )
    .unwrap_or_else(|e| panic!("{e}"));
    if floor.used_fallback {
        println!(
            "cargo:warning=no SOURCE_DATE_EPOCH and no commit time: the clock floor falls back to 2024-01-01; set SOURCE_DATE_EPOCH for a release image"
        );
    }
    println!("cargo:rustc-env=CLOCK_FLOOR_SECS={}", floor.secs);
    floor.used_fallback
}
