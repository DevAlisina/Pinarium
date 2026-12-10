# Pinarium

An embeddable simulation library for embedded systems, combining microcontroller emulation with configurable virtual hardware.

## Architecture

Pinarium provides a platform-independent Rust library and C ABI. The ESP32, ESP32-S3, ESP32-C3 and ESP32-C6 backends use [esp32sim](https://github.com/mikroverk/esp32sim).

| Layer | Responsibility |
| --- | --- |
| Backend | Chip profiles, emulator dispatch and peripheral access |
| Session | Firmware loading, lifecycle, execution budgets, clock and console |
| Circuit | Component instances, terminals, connections, signal net resolution and scheduled transitions |
| Components | Digital component models, portable definitions and host registration |
| Transport | Routed I²C, SPI, UART, RMT, ADC and PWM endpoints |
| Virtual radio | Isolated Wi-Fi access point and BLE peer control |
| Debugger | Logic capture, VCD, instruction breakpoints, memory watchpoints and inspection |
| Host interface | Rust, C and Java APIs, state snapshots, event streams and PCM exchange |

The emulator owns virtual time. GPIO transitions and timed component responses use its cycle counter. Peripheral endpoints dispatch routed transactions to independent device models; ADC inputs and PWM observations use the backend's peripheral interfaces.

## Build

```sh
cargo build --release
cargo test
```

See [supported targets](docs/targets.md), [native library usage](docs/usage.md), [C API](include/pinarium.h), and [example circuits](examples/).

## Android

See the [Android SDK guide](docs/android.md) for AAR installation, Java integration and source builds. [Pinarium Workbench](docs/workbench.md) is a lightweight interactive Android client distributed as an APK.

## Dependencies

esp32sim is distributed under the MIT license.

See [model SDK](docs/models.md) and [virtual radio](docs/network.md) for the extension and networking contracts.
