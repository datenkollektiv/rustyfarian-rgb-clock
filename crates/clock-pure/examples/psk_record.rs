//! Host encoder for the portal PSK sector.
//!
//! Reads the PSK from stdin (one trailing newline is stripped) and writes a
//! 4096-byte sector, the record padded with 0xFF, to the path given as the
//! first argument or to stdout. The PSK is never printed.

use clock_pure::portal_psk::{encode_psk_record, RECORD_LEN};
use std::io::{Read, Write};
use std::process::ExitCode;

const SECTOR_LEN: usize = 4096;

fn run() -> Result<(), String> {
    let mut input = String::new();
    std::io::stdin()
        .read_to_string(&mut input)
        .map_err(|e| format!("cannot read PSK from stdin: {e}"))?;
    let psk = input
        .strip_suffix('\n')
        .map(|s| s.strip_suffix('\r').unwrap_or(s))
        .unwrap_or(&input);
    let record = encode_psk_record(psk).map_err(|e| e.to_string())?;
    let mut sector = [0xFFu8; SECTOR_LEN];
    sector[..RECORD_LEN].copy_from_slice(&record);
    match std::env::args_os().nth(1) {
        Some(path) => std::fs::write(&path, sector)
            .map_err(|e| format!("cannot write {}: {e}", path.to_string_lossy())),
        None => std::io::stdout()
            .write_all(&sector)
            .map_err(|e| format!("cannot write to stdout: {e}")),
    }
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(msg) => {
            eprintln!("psk_record: {msg}");
            ExitCode::FAILURE
        }
    }
}
