# Model SDK

Session capabilities include `model_catalog_version` and `model_catalog`. Version 1 describes the registered model name, bus (empty for digital), terminals and directions, default configuration, runtime parameter names, field types and constraints, and default or supported I2C addresses. Rust factories may supply descriptors using register_described. A factory registered without a descriptor still appears by name.

The standard descriptors are maintained in [catalog.json](../src/models/catalog.json). Each descriptor includes a model name, bus, terminal names, defaults, runtime parameter names, and field metadata. The `configuration` and `runtime` flags distinguish construction options from writable runtime values. Numeric bounds, enumerations and array constraints are provided where applicable. Digital descriptors may include `terminal_directions`; I²C descriptors include a default address and may list supported addresses.

Descriptors support discovery and form generation. The factory and runtime parameter implementation remain the authority for validation. A host must tolerate additional descriptor fields. A new model's descriptor, implementation and tests should be maintained together.

## Portable definitions

The circuit's optional models array defines reusable types independently of the host language. Definitions are scoped to the session and cannot replace a standard or previously registered type.

```json
{
  "board":"esp32-s3",
  "models":[{"kind":"logic","name":"inverter","inputs":1,"outputs":1,"table":[["high"],["low"]]}],
  "components":[
    {"id":"button","model":{"type":"button"}},
    {"id":"gate","model":{"type":"inverter"}},
    {"id":"lamp","model":{"type":"led"}}
  ],
  "connections":[["button.OUT","gate.I0"],["gate.O0","lamp.IN"]]
}
```

Logic definitions have 1–4 inputs and outputs. I0 is the least significant truth-table index bit. Each row contains low, high or high-z drives; unresolved inputs release all outputs. Optional delay_us schedules transport-delayed transitions in virtual time.

An I2C register model specifies kind i2c-registers, name, addresses, registers (map of decimal register addresses to bytes), and writable (guest-writable register addresses). The first written byte selects the register pointer; subsequent reads and writes auto-increment it. The registers runtime parameter updates declared registers from the host.

## Host-defined models

The native C entry point pn_create_host accepts circuit JSON, an array of definitions, a callback, context and optional release callback. Java uses PinariumSession.create(circuitJson, definitionsJson, ModelHandler). Rust uses Session::new_with_host or the native registries.

A definition contains name, bus, defaults, fields, runtime and, for digital models, inputs, outputs and bidirectional counts (0–4 each). Terminal names are I0… I3, O0… O3 and B0… B3. Routed models select i2c, spi, uart, rmt, adc or pwm; I2C descriptors include a default address. Optional clocked requests virtual-cycle callbacks.

The create request contains model, event=create, config and connection (null for digital). Other requests contain model, event, state and data. Return an object with optional state (replaces the instance's state), and event-specific results. State is separate for each instance. The engine does not call the handler to obtain snapshots.

| Event | Data | Response |
| --- | --- | --- |
| create | config and connection | state, initial drives or ADC source |
| configure | key, value | state and immediate drives or ADC source |
| signal | terminal, cycle, level, clock_hz | drives (pin, drive, optional after_cycles) |
| pwm | terminal (digital), signal | state |
| i2c-start | read | ack |
| i2c-write | byte | ack |
| i2c-read | null | byte |
| i2c-stop | null | state |
| spi-transfer | tx, rx_len | bytes (up to rx_len) |
| spi-select | pin, level | state |
| uart-tx | byte | state |
| uart-rx | limit | bytes (up to limit) |
| rmt-frame | bits | state |
| adc | generation, raw | state |
| clock | hz | state |
| advance | cycle | state |
| reset | null | state |

ADC source responses can set raw (0–4095) or volts (0–3.3); a null value clears that selection in the host model. ADC sources are applied by the engine at construction, parameter updates and guest reset. For digital drives, pin identifies an output or bidirectional terminal, drive is low, high or high-z, and after_cycles is allowed on signal responses. The response can contain error to fault the callback dispatcher.

Callbacks execute synchronously on the session owner thread. Do not call back into session operations from a handler. The C response buffer is 65536 bytes including the terminating NUL; the Java bridge enforces the same UTF-8 limit. Context ownership transfers at pn_create_host entry; release is called once when initialization fails or the session is destroyed. Callback errors fault the session. No host code is loaded by portable model declarations.
