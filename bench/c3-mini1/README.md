# Bench — ESP32-C3-DevKitM-1 (ESP32-C3-MINI-1) with a 12-LED WS2812 ring

```sh
just bench c3-mini1
```

## Fitted parts

| Part                   | Connection                                    | Status                                      |
|:-----------------------|:----------------------------------------------|:--------------------------------------------|
| 12 WS2812 LEDs, DIN    | GPIO4                                         | confirmed (`src/main.rs`, root README)      |
| LED GND                | GND                                           | confirmed                                   |
| LED supply             | 5 V pin or 3V3                                | to be confirmed                             |
| Series resistor on DIN | 330 Ω on the sibling `rustyfarian-ws2812` rig | to be confirmed                             |
| Onboard RGB LED        | GPIO8 (on the board)                          | confirmed; not driven by the clock firmware |
| Onboard BOOT button    | GPIO9 (on the board)                          | confirmed; unused without a portal PSK      |

Nothing else is fitted.
The LEDs use the same wiring as the `rustyfarian-ws2812` `c3-mini1` rig (the family standard data pin), so one rig serves both repos.
Whether the 12 LEDs are a ring or a strip on this rig is to be confirmed; the check's prompts say "ring".
The remote bench part `bench-esp32c3-mini1` is this board model; whether it carries LEDs is to be confirmed, and a remote run does not judge them.

## Checks

| Check  | Tier    | Example            | Verdict                                                                   |
|:-------|:--------|:-------------------|:--------------------------------------------------------------------------|
| `boot` | ESP-IDF | `idf_c3_rgb_clock` | `No portal PSK`, red pulse start, 60 s parked without a reboot; red pulse |

The board must hold no portal PSK and no stored Wi-Fi record; see [Board state](../README.md#board-state).
The esp-hal C3 clock has no check yet; see [Open](../README.md#open).
