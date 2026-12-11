# Pinarium

An embeddable simulation library for embedded systems, combining microcontroller emulation with configurable virtual hardware.

Pinarium runs ESP32-family and AVR firmware against virtual circuits. It provides a Rust library, a C ABI and an Android SDK, together with a command-line runner and the Android Workbench client. The processor backends use [esp32sim](https://github.com/mikroverk/esp32sim) and [simavr](https://github.com/buserror/simavr).

## Features

- ESP32, ESP32-S3, ESP32-C3 and ESP32-C6 targets, Arduino UNO R3, Nano, Mega 2560, Mega 1280, Pro Mini, Duemilanove and Digispark targets.
- Digital signal networks, scheduled transitions and configurable hardware models.
- Coupled DC motors, servos, steppers, batteries and sensor feedback; transient analog networks with digital/ADC bridges.
- Routed I²C, SPI, UART, RMT, ADC and PWM; I²S PCM input and supported audio capture.
- Logic capture, VCD export, processor breakpoints, word watchpoints and memory inspection.
- Portable model definitions, native extensions and host callbacks.
- Isolated virtual Wi-Fi and BLE environments.

## Getting started

Download the native library, Android AAR or Workbench APK from [Releases](https://github.com/DevAlisina/Pinarium/releases).

To build the native library and CLI from source:

```sh
bash scripts/fetch-simavr.sh "$PWD/target/simavr"
export SIMAVR_SOURCE="$PWD/target/simavr"
cargo build --release
cargo test
```

A simulation requires a circuit definition and firmware for the selected target. ESP32 targets also require a mask ROM ELF. AVR targets accept BIN, Intel HEX and AVR ELF images; see the [AVR build guide](docs/avr.md). See the [native quick start](docs/usage.md) and [example circuits](examples/).

## Documentation

| Guide | Contents |
| --- | --- |
| [Architecture](docs/architecture.md) | Engine boundaries, ownership, time and execution |
| [Circuit format](docs/circuit.md) | JSON configuration and wiring contract |
| [Native API](docs/usage.md) | Session lifecycle, C/Rust integration and CLI |
| [Supported targets](docs/targets.md) | Chip profiles, firmware and interfaces |
| [AVR builds](docs/avr.md) | Arduino targets, native and Android build requirements |
| [Hardware models](docs/components.md) | Standard model behavior and configuration |
| [Physical modeling](docs/physical.md) | Electromechanical dynamics, battery loads and mixed-signal networks |
| [Model SDK](docs/models.md) | Model descriptors, portable definitions and host extensions |
| [Signals and debugging](docs/debug.md) | Signal resolution, trace capture and debugger requests |
| [Virtual radio](docs/network.md) | Wi-Fi and BLE configuration |
| [Android SDK](docs/android.md) | AAR installation, Java/Kotlin integration and builds |
| [Workbench](docs/workbench.md) | Interactive Android client |
| [Development](CONTRIBUTING.md) | Source layout, validation and releases |
| [Roadmap](docs/roadmap.md) | Remaining engineering work |

The native interface is declared in [pinarium.h](include/pinarium.h). Model metadata is available through session capabilities.

## Dependencies

esp32sim is distributed under the MIT license. Mask ROMs used by the firmware examples are distributed by Espressif; the Workbench includes the applicable ROM notices.

simavr v1.7 is distributed under GPL-3.0-or-later; see [AVR builds](docs/avr.md) for dependency setup.
