# Roadmap

Pinarium's next priorities are firmware compatibility, simulation performance and reliable host integration.

## Firmware and model coverage

- Exercise standard peripheral models using representative ESP-IDF drivers and real firmware. Cover normal transactions, reset behavior, routing and timing.
- Extend SD SPI commands, storage behavior and single-wire sensor compatibility as firmware tests identify gaps.
- Validate virtual Wi-Fi and BLE against supported guest frameworks.
- Add CAN/TWAI once the backend provides the required controller, interrupt and bus behavior.

## Performance and reproducibility

- Establish repeatable benchmarks for scheduling throughput, wall-clock time, peak memory and artifact size by target and circuit.
- Profile signal propagation, event dispatch, model callbacks and snapshot serialization before optimizing hot paths.
- Evaluate target-specific native and Android packages.
- Define a versioned execution checkpoint and deterministic replay contract covering CPU, memory, peripheral, circuit and pending-event state.

## Simulation fidelity

- Expand supported voltage sources and mixed-signal interaction where embedded firmware requires them.
- Evaluate a separate analog solver boundary for general electrical networks.
- Extend debug and inspection support according to backend capabilities.

The [architecture](architecture.md), [target profiles](targets.md) and [component catalog](components.md) describe the current implementation. Firmware and device validation results belong to the corresponding test runs and release evidence.
