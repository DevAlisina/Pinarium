# Pinarium

An embeddable simulation library for embedded systems, combining microcontroller emulation with configurable virtual hardware components.

## Architecture

Pinarium is designed as a platform-independent Rust library with a public C ABI.

| Layer | Responsibility |
| --- | --- |
| Core | Simulation sessions, circuit topology, component registration and event routing |
| Emulator backend | Firmware execution and emulation of the processor and on-chip peripherals |
| Component models | Signal-level behavior of external hardware |
| Host bindings | Integration with native applications through the public C ABI |

The initial emulator backend targets the ESP32-S3 using [esp32sim](https://github.com/mikroverk/esp32sim). Its `BoardModel` interface connects the emulated SoC to the virtual circuit.

### Circuit model

A circuit consists of a microcontroller, component instances, named terminals and connections. Component models define their terminals, configuration parameters, state and responses to incoming signals. The core validates connections and routes signals between connected terminals.

### Simulation time

The emulator provides the simulation timebase. Component transitions and scheduled events use virtual timestamps. GPIO output changes are delivered to connected components, and scheduled input transitions are returned to the emulator.

### Host integration

The public C ABI defines simulation session management, firmware loading, circuit configuration, execution control and event retrieval. Platform-specific bindings reside outside the simulation core.

## Initial development target

- Linux and Android ARM64 library builds using a pinned esp32sim revision.
- ESP32-S3 firmware execution and UART output.
- Bidirectional GPIO communication with virtual components.
- Repeatable verification of virtual signal timing.

## Dependencies

The ESP32-S3 backend uses esp32sim, distributed under the MIT license.
