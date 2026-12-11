# Runbook: Provision a Clock

Takes one board over USB from any state to a running clock.
Follow the steps in order; each command block can be pasted as it is.
The examples use the ESP32-C3 (`idf_c3_rgb_clock`); leave the argument out for the ESP32-C6.

## What you need

- The board on a USB cable, with the WS2812 ring on GPIO4 (C3) or GPIO18 (C6).
- A 2.4 GHz Wi-Fi network and its password.
- An MQTT broker the clock can reach, with a publisher on the `tick` topic (see "MQTT Time Format" in the README).
- A phone or laptop to join the clock's access point.
- `just`, `rustup`, `sops` and `age` on this machine.

## Set up the machine once

Install the pinned toolchain, `ldproxy` and `espflash`, then check the result.

```sh
just setup idf
just doctor
```

The portal password of every board is kept in `shared-secrets/portal-psk.yaml`, encrypted with SOPS and age.
That file and `.sops.yaml` are git-ignored, so a fresh clone has neither.

<details>
<summary><strong>Create the age key and <code>.sops.yaml</code> (fresh clone only)</strong></summary>

Create a key and print its public part.

```sh
mkdir -p ~/.config/sops/age
age-keygen -o ~/.config/sops/age/keys.txt
age-keygen -y ~/.config/sops/age/keys.txt
```

Point SOPS at the key in every shell that runs the PSK recipes.

```sh
export SOPS_AGE_KEY_FILE=~/.config/sops/age/keys.txt
```

Create `.sops.yaml` in the repository root with this content, and replace the recipient with the public key printed above.

```yaml
creation_rules:
  - path_regex: (^|/)shared-secrets/.*\.ya?ml$
    encrypted_regex: ^(.*_)?(key|pass|password|token|secret)$
    age: age1replace-with-your-public-key
```

</details>

## Identify the board

With exactly one board attached, the recipes find the port themselves.
With several boards, export `ESPFLASH_PORT` first.

```sh
just board-info
just device-id
```

Note two values for later:

- the MAC address from `board-info`, in lowercase, for example `84:fc:e6:00:ab:cc`;
- the device id from `device-id`, for example `rgb-clock-abcd`; its last four characters are the suffix of the access point name.

## Flash the firmware

Pick the one case that matches the board.

### A new board, or a full fresh start

This erases the whole flash, including any stored Wi-Fi and MQTT settings and the portal password.
The recipe builds first and asks you to type `ERASE`.

```sh
just flash-baseline idf_c3_rgb_clock
```

### A board that already runs the clock and keeps its settings

```sh
just flash idf_c3_rgb_clock
```

If the serial log later says the flash has no `portal_psk` partition, add it once; this keeps the settings.

```sh
just write-partition-table
```

## Give the board its portal password

Each board gets its own random WPA2 password for its access point.
The recipe asks for confirmation, stores the password encrypted, writes it to the board and reads it back.
It never prints the password.

```sh
just write-portal-psk
```

The firmware reads the password at boot, so reset the board afterwards (press RESET, or unplug and plug it in).

## Watch the boot

Open the serial monitor in a second terminal and keep it open; leave it with Ctrl+C.

```sh
just monitor
```

| Ring | Serial line | Meaning |
|:--|:--|:--|
| Red pulse | `No portal PSK: …` | No portal password; go back one step |
| Amber pulse | `Not provisioned — entering SoftAP provisioning` | The access point is up; continue below |
| Rainbow | `Provisioned (wifi_mqtt) — booting clock` | Settings stored; waiting for Wi-Fi and the first tick |
| Three hands | no more lines | The clock runs |

## Enter the settings on the portal

Print the board's portal password; replace the MAC with the one you noted.
The password appears in the terminal, so close or clear it afterwards.

```sh
sops decrypt --extract '["84:fc:e6:00:ab:cc"]["ap_password"]' shared-secrets/portal-psk.yaml
```

1. Join the Wi-Fi network `Rustyfarian-XXXX` with that password.
   - On the ESP-IDF tier `XXXX` is the suffix of the device id in upper case.
   - On the esp-hal tier it is one lower, the base MAC itself: `Rustyfarian-ABCC` for `rgb-clock-abcd`.
2. The captive portal opens by itself; if it does not, browse to `http://192.168.4.1`.
3. Enter the Wi-Fi name and password, the MQTT host and port, and the MQTT user and password if the broker needs them.
4. Save.

### From a laptop instead of a phone

A laptop needs no typing at all: one recipe joins the clock's access point, the other fills in the form.
A wired network connection keeps the laptop online meanwhile.

Join the access point; the recipe reads the portal password from the encrypted store and waits for the portal.
Name the clock by its device id, the id's last four characters or its MAC; with one clock on file the name can be left out.

```sh
just portal-open abcd
```

The recipe derives the network name from the device id, which fits the ESP-IDF tier.
For a clock on the esp-hal tier, give the name in `PORTAL_SSID`:

```sh
PORTAL_SSID=Rustyfarian-ABCC just portal-open abcd
```

Three more recipes record evidence for the WPA2 portal, each named by the clock and honouring `PORTAL_SSID`:

| Recipe | What it shows |
|:--|:--|
| `just portal-check-refusal abcd` | A join with a wrong passphrase is refused (macOS) |
| `just portal-check-ap abcd` | While joined: the security mode, the saved portal page, and the count of prefilled password inputs (macOS) |
| `just portal-check-secrets abcd <file>...` | The clock's portal PSK is absent from the files, in raw, HTML-escaped, URL-encoded, hex, decimal-byte and base64 form; exit 1 when found, 2 when it could not check |

The first two write their records to `tmp/portal-check/`, or to `PORTAL_CHECK_DIR`.

Submit the form.
The recipe keeps the values the portal prefills and asks for the Wi-Fi password, the MQTT password and (on a lab image) the DDI token without showing them.

```sh
just portal-submit
```

A value the portal does not prefill, or one you want to change, comes from a `PORTAL_*` variable.

```sh
PORTAL_WIFI_SSID=<network> PORTAL_MQTT_URI=mqtt://<broker-host>:1883 PORTAL_MQTT_USER=<user> just portal-submit
```

To use the browser instead, run `just portal-open`, open `http://192.168.4.1` and paste the values.
`portal-open` works on macOS and, with `nmcli`, on Linux; it passes the portal password to the system's Wi-Fi tool as an argument.

The board restarts, the ring shows the rainbow, and with the first `tick` message it shows the time.

## Check the result

- The serial monitor shows `Provisioned (wifi_mqtt) — booting clock`, then `Setup complete`.
- The ring shows three hands that move with the time on the `tick` topic.
- After a reset the clock comes back without the portal.

## Change the settings later

No cable is needed: press and release RESET, then press BOOT within 2 s.
A short press reopens the portal with the stored values; holding BOOT for 3 s erases them first.
See "Reprovisioning & recovery" in the README.

<details>
<summary><strong>Fleet lab image (<code>ddi-lab</code>)</strong></summary>

The lab image takes firmware updates from the fleet's DDI server over https and needs a device token from the fleet operator.
The base URL is compiled in and must be `https://`.

```sh
export DDI_BASE_URL=https://<lab-host>:<port>/DEFAULT
```

For a full fresh start, flash the lab image with the baseline recipe.

```sh
FIRMWARE_FEATURES=ddi-lab just flash-baseline idf_c3_rgb_clock
```

For a board that keeps its settings, flash only.

```sh
just flash-lab idf_c3_rgb_clock
```

Then continue with the portal password as above.
On the portal, also enter the token in the `ddi_token` field: 32 to 64 lowercase hex characters, one token per device.
The fleet operator issues the token with `just lab-enrol <device-id>` in the fleet repository, or `just lab-rotate <device-id>` for a device that is already enrolled; it is shown once.
The lab image talks mqtts to the broker compiled in from `FLEET_MQTT_HOST` (port 8883 unless `FLEET_MQTT_PORT` is set); the MQTT host and port on the portal are ignored.
The MQTT user must be the device id, and the MQTT password is the one of the device's account on that broker, which the fleet operator creates.
The fleet lab keeps device accounts on its TLS listener (8883) only, by design: do not add a device account to the plain listener.
A lab image without a valid token opens the portal instead of running the clock.

Extra serial lines of a healthy lab boot:

1. `Link up <n> s after boot`
2. `SNTP: wall clock set, at or above the build-time floor`
3. `MQTT session up <n> s after boot`
4. `Starting the DDI runtime <n> s after boot`

The ring stays dark until the wall clock is set, then shows the rainbow until the first tick.

**esp-hal fleet image (C3)**

The esp-hal fleet image is an opt-in build of the bare-metal clock, with the `fleet` feature.
It takes the tick over mqtts and firmware updates over DDI, with the same health check and rollback as the ESP-IDF lab image; a nudge wakes its DDI client for an early poll.
Set `FLEET_MQTT_HOST`, `NTP_SERVER` and `DDI_BASE_URL` (`https://` with the tenant path) in `.env` (or the shell) before the build; `FLEET_MQTT_PORT` is optional and defaults to 8883.
The build reads the fleet root R1 from `FLEET_ROOT_CERT` (default: the git-ignored `certs/fleet-root-r1.crt`) and refuses any other certificate.
The build compiles Mbed TLS from source, so it needs CMake and a clang with the riscv32 back end; `scripts/esp-clang.sh cmake` and `scripts/esp-clang.sh path` check them.
The image needs UDP 123 to `NTP_SERVER` to set its clock, and the broker's TLS listener (8883) to reach the tick.

```sh
just flash-hal-fleet c3
```

On the portal the MQTT host, port and user fields are ignored, because the image uses the compiled-in broker and the device id as its user name.
The MQTT password must be the one of the device's account on the TLS listener, and an empty password stops the image with an error line.
The form also asks for the device's DDI token; without a valid one the image opens the portal again.
Then it connects only after SNTP has set the clock to at least the build-time floor.

Healthy boot lines, in this order, with `<n>` and `<host>` filled in:

1. `Provisioned (wifi_mqtt) — booting clock`
2. `Free heap after Wi-Fi bring-up: <n> of 139264 bytes`
3. `Fleet broker mqtts://<host>:8883`
4. `Stored MQTT broker is ignored by the fleet image`
5. `MQTT client id and user name: rgb-clock-<mac4>`
6. `Subscribing to nudge topic "rustyfarian/ota/rgb-clock-<mac4>/nudge"`
7. `Subscribed to tick topic "tick"`
8. `Link up <n> s after boot`
9. `Wall clock at or above the build-time floor <n> s after boot`
10. `Wall clock set to <secs> from <server>; next sync in <n> s`
11. `[mqtt] TLS handshake with <host> done (<tls version>) in <n> ms`
12. `[mqtt] connected (session present: <yes|no>, 2 subscriptions)`
13. `First tick received, leaving the rainbow`

The free-heap readings to record are `Free heap at link up: <n> bytes, minimum since boot <m> bytes`, `Free heap after MQTT connect <count>: <n> bytes, minimum since boot <m> bytes` and `Free heap at first tick: <n> bytes, minimum since boot <m> bytes`.
The minimum after the MQTT connect is the low point of the TLS handshake.
Lines 8 to 10 and the two free-heap lines can come in a different order, but the clock lines always come before the TLS handshake.
A clock that is still below the floor 10 s after link-up logs one WARN, and no mqtts connection starts until it is set.
The DDI client logs `[ota] DDI poll answered: Ok` once the clock is set; a USB-flashed image ends its health policy with `NothingToVerify`.

Updates, rollback and measurements are in the [DDI bench test runbook](ddi-bench-test.md).

</details>

## Troubleshooting

| Symptom | Likely cause | Action |
|:--|:--|:--|
| `No serial ports could be detected` | The board is not visible over USB | Replug the cable, check with `ls /dev/cu.usb*` (macOS) or `ls /dev/ttyUSB* /dev/ttyACM*` (Linux), try a data cable |
| `no unique serial port detected` | Several boards, or none | Attach one board, or export `ESPFLASH_PORT` |
| `write-portal-psk` cannot pin the board | A monitor holds the port | Close `just monitor`, then run it again |
| `write-portal-psk` cannot create the store | No age key or no `.sops.yaml` | Do "Set up the machine once" |
| Red pulse after writing the password | The board was not reset | Press RESET |
| `Rustyfarian-XXXX` does not appear | No portal password, or settings are stored | Check the serial line; use the BOOT button to reopen the portal |
| `portal-open` cannot join although the ring pulses amber | The clock runs the esp-hal tier, whose network name is one lower than the device id | Read the name from the `Provisioning AP "…" up` serial line and pass it in `PORTAL_SSID` |
| A short BOOT press right after an update does nothing (esp-hal tier) | The new image is not marked valid yet, and offers no re-entry until it is | Wait for `the slot is marked valid`, press RESET, then BOOT |
| `[wifi] disconnected — reason 15 (4WAY_HANDSHAKE_TIMEOUT)`, repeating | The stored Wi-Fi password is wrong | Reopen the portal with the BOOT button and submit again with the right password |
| `mqtt_client: Connection refused, not authorized` every 10 s | The broker listener the clock dials has no account for the MQTT user, or the password is wrong; a lab image always logs in as its device id, and a listener that admits anonymous clients still refuses an unknown user name | Create the account on that listener of the broker, or reopen the portal with the BOOT button and enter the right MQTT user and password |
| `just portal-submit` cannot reach the portal, although a browser on the same laptop shows it | macOS blocks the terminal app from the local network (`No route to host` at once) | Allow the terminal under System Settings, Privacy & Security, Local Network; close a captive-portal pop-up with Cancel, then Use Without Internet; or paste the values in the browser |
| Rainbow never turns into hands | No Wi-Fi, no broker, or nobody publishes `tick` | Check the settings on the portal and the publisher |
| esp-hal fleet image stays on the rainbow, `Provisioned record has no MQTT password` | The portal was submitted with an empty MQTT password | Reopen the portal with the BOOT button and submit the password of the device's broker account |
| esp-hal board resets every 3 s after a USB flash, `Failed to open the NVS partition` | Its settings were stored by v0.4.0, which the newer network crate cannot read | Run `just erase-nvs` once (keeps the portal password), then provision again |
| Lab build fails: `DDI_BASE_URL must start with https://` | A plain-HTTP base URL | Use the `https://` URL of the DDI server |
