# 008. Per-Device Portal PSK in a Partition

**Status:** Accepted

## Context

The SoftAP provisioning portal has been an open AP, a conscious tradeoff for local, physical, first-boot setup.
The fleet requires a WPA2 portal on both tiers (fleet R20), because a portal submission carries Wi-Fi, MQTT and DDI token secrets over plain HTTP inside the AP.
A single PSK compiled into every image would put the secret into every bundle.
A PSK derived from the device MAC would be guessable from the SSID.
The PSK must survive OTA and DDI updates, and the partition table changes only over USB.
A host tool cannot write one NVS key without the firmware's store format, so the PSK gets its own partition.

## Decision

1. The partition table has a `portal_psk` row after `ota_1`: data, subtype `undefined`, offset `0x3a0000`, size `0x1000`.
   The subtype is `undefined` because espflash 4.6.0 panics on the custom subtypes `0x40` and `0x99`.
   The firmware finds the partition by its label only, so the subtype does not affect it.
2. The partition holds one 76-byte record, written by `just write-portal-psk`.
   The fields are the magic `RCPK`, version 1, a length from 8 to 63, two reserved zero bytes, 64 PSK bytes zero-padded, and a CRC-32 (IEEE) over the first 72 bytes.
   The PSK is printable ASCII with no leading or trailing space.
   `clock-pure` validates records and encodes them with the same rules.
3. Each device gets a random PSK of 24 characters from `A-Za-z0-9`, generated on the operator's laptop.
   The PSK is stored in SOPS under the board's full MAC and the key `ap_password`, and it reaches SOPS on stdin only.
   The entry also records the short device id for the label, because two boards whose MACs end alike share it.
   A lock file next to the store, created atomically with the owner's pid, lets one run at a time hold it from reconciliation through promotion; a lock whose owner is gone is removed by hand, never automatically.
   A new PSK waits as `pending_password` until the sector read back from the board matches its record, and only then replaces `ap_password`, so a failed write never loses the password the board still holds.
   The next run promotes a leftover `pending_password` if the board holds it, and drops it otherwise.
   It never appears in argv, a log or a committed file.
4. The portal runs only with a PSK.
   Without a record, the firmware logs one ERROR line that names the recovery command, shows the red pulse on the ring, and parks without starting an AP.
   The BOOT re-entry prompt and its factory-reset hold are skipped too, because both depend on the portal.
   Recovery is over USB only: `just write-partition-table` when the row is missing, then `just write-portal-psk`.
   `just write-partition-table` adds a missing row or moves a misplaced one to `0x3a0000`; a move does not copy the record, so `just write-portal-psk` follows either way.
5. The esp-hal tier reads the same sector at `0x3a0000` with `FlashStorage::read_nor` before it opens its store.
   Its flash path uses espflash's default table, whose app partition spans the sector, so `just flash-hal` refuses an image that would reach `0x3a0000` (`just image-check-hal`).
6. Wokwi CI images carry no PSK, so their unprovisioned boot parks.
   The Wokwi scenarios wait for the no-PSK ERROR line, and CI never injects a PSK.

## Consequences

### Positive

- No fleet image opens an open AP.
- Each clock has its own PSK, and no shared secret is in any bundle.
- The PSK survives OTA, DDI updates and a reflash that keeps NVS.

### Negative

- An unprovisioned clock needs USB before the portal, the BOOT re-entry or the factory-reset hold can work again.
- Existing lab clocks need `just write-partition-table` once on ESP-IDF, and OTA slots, `otadata` and NVS stay as they are.
- The PSK is plaintext on the flash, so anyone with physical access to the board can read it.
- A new PSK takes effect at the next boot, because the firmware reads it once at boot and the AP runs only during a portal session.
- A phone that saved the portal network under the old PSK fails to join until the user forgets that network.
- WPA2-PSK has no forward secrecy, and WPA3-SAE for the SoftAP is requested upstream and not adopted here.
- Whether the bench's `pi-flash` keeps the PSK sector is unverified, so R20 stays open on the bench until a write-bin step or a segments-only guarantee exists.
- Under espflash's default table the esp-hal app partition runs from `0x10000` to the end of flash, so it covers `0x3a0000`.
  Only image segments are written, so the PSK survives while the image ends before the sector; `just flash-hal` refuses one that would not (`just image-check-hal`).
