# Pinarium

Native, embeddable simulation infrastructure for embedded systems.

## Status

Design and feasibility stage. Firmware execution, Android compatibility and component timing have not yet been validated in Pinarium.

## Architecture

- Library first: a platform-independent Rust core with a C-compatible public API planned for native hosts.
- Start with ESP32-S3 using [esp32sim](https://github.com/mikroverk/esp32sim) as an upstream dependency, not a rewritten CPU emulator. Preserve upstream licensing and attribution.
- Adapt the upstream `esp_soc::board::BoardModel` interface to a configurable circuit and independent component models. Route GPIO changes and scheduled input edges through the adapter; use the emulator's virtual clock, not wall time.
- Keep the core independent of Android, JNI, and any graphical frontend. A Linux CLI and Android host can be added after the backend proof of concept.
- Model externally observable behavior, not full analog circuitry. Unsupported peripherals and invalid wiring must be reported explicitly.

## First milestone

1. Pin a verified upstream revision and build its library dependencies on Linux and Android ARM64.
2. Boot an unmodified test firmware and capture UART output.
3. Attach a minimal board model, observe GPIO output and return a scheduled input edge.
4. Verify virtual timing with repeatable tests before adding more components.

No GUI, 3D simulation, plugin runtime or additional CPU architecture is required for this milestone.

## Development

Keep meaningful development history and group changes by purpose. Record test results and the actual limits of each milestone. AI-assisted changes must be reviewed and validated; do not claim untested capabilities.
