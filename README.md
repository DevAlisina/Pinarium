# Pinarium

An embeddable simulation library for embedded systems, combining microcontroller emulation with configurable virtual hardware.

## Architecture

Pinarium provides a platform-independent Rust library and C ABI. The ESP32-S3 backend uses [esp32sim](https://github.com/mikroverk/esp32sim).

| Layer | Responsibility |
| --- | --- |
| Session | Firmware loading, lifecycle, execution budgets, clock and console |
| Circuit | Component instances, terminals, connections, signal routing and scheduled transitions |
| Components | Digital component models and registration |
| Transport | Routed I²C, SPI, UART, RMT, ADC and PWM endpoints |
| Host interface | Rust, C and Java APIs, state snapshots, event streams and PCM exchange |

The emulator owns virtual time. GPIO transitions and timed component responses use its cycle counter. Peripheral endpoints dispatch routed transactions to independent device models; ADC inputs and PWM observations use the backend's peripheral interfaces.

## Build

```sh
cargo build --release
cargo test
```

See [native library usage](docs/usage.md), [C API](include/pinarium.h), and [example circuits](examples/).

## Android

See the [Android SDK guide](docs/android.md) for AAR installation, Java integration and source builds.

## Dependencies

esp32sim is distributed under the MIT license.
