# Bench — ESP32-C6-DevKitC-1 with a 12-LED WS2812 ring

```sh
just bench c6
```

## Fitted parts

| Part                    | Connection                                    | Status                                      |
|:------------------------|:----------------------------------------------|:--------------------------------------------|
| 12-LED WS2812 ring, DIN | GPIO18                                        | confirmed (`src/main.rs`, root README)      |
| Ring GND                | GND                                           | confirmed                                   |
| Ring supply             | 5 V pin or 3V3                                | to be confirmed                             |
| Series resistor on DIN  | 330 Ω on the sibling `rustyfarian-ws2812` rig | to be confirmed                             |
| Onboard RGB LED         | GPIO8 (on the board)                          | confirmed; not driven by the clock firmware |
| Onboard BOOT button     | GPIO9 (on the board)                          | confirmed; unused without a portal PSK      |

Nothing else is fitted.
The ring is the same wiring as the `rustyfarian-ws2812` `c6` rig (the family standard data pin), so one rig serves both repos; whether it is the pogo-pin rig or a jumper-wired ring is to be confirmed.
Which of the board's two USB ports carries the log (UART bridge or native USB) is to be confirmed on the first run.

## Checks

| Check  | Tier    | Example            | Verdict                                                                   |
|:-------|:--------|:-------------------|:--------------------------------------------------------------------------|
| `boot` | ESP-IDF | `idf_c6_rgb_clock` | `No portal PSK`, red pulse start, 60 s parked without a reboot; red pulse |

The board must hold no portal PSK and no stored Wi-Fi record; see [Board state](../README.md#board-state).
