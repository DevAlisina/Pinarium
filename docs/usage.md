# Native library

Fetch the pinned simavr dependency as described in the [AVR build guide](avr.md). Build the library with `cargo build --release` and run its tests with `cargo test`. The native API is declared in `include/pinarium.h`.

## Circuit configuration

The [circuit format reference](circuit.md) defines the complete JSON contract. A circuit selects a [supported microcontroller](targets.md) and specifies digital components, signal connections and optional routed peripherals. See [ultrasonic.json](../examples/ultrasonic.json) and [peripherals.json](../examples/peripherals.json). GPIO references use `esp32.GPIO<N>` or `avr.GPIO<N>` according to the target. Connections form undirected digital nets, including component-to-component links. Named nets specify pulls and open-drain drivers. See [signal networks and debugging](debug.md). Bus endpoints reserve their signal pins; I²C and SPI devices can share the corresponding controller signal lines.

| Digital model | Terminals | Parameters |
| --- | --- | --- |
| led | IN | |
| button | OUT | pressed |
| hc-sr04 | TRIG, ECHO | distance_cm (2–400) |
| sg90 | PWM | |
| tb6612fng | STBY, AIN1, AIN2, PWMA, BIN1, BIN2, PWMB | |

GPIO uses ideal digital levels with high-impedance and conflict resolution. SG90 and TB6612FNG accept software-driven signals and hardware PWM observations. The servo uses nominal 1–2 ms pulses; motor state describes logical drive and duty.

A peripheral entry contains an ID, a typed connection and an optional model configuration. The connection determines the default model.

| Connection | Fields | Default model | Writable parameters |
| --- | --- | --- | --- |
| i2c | bus, address, sda, scl | register-bank | registers: map of byte addresses to bytes |
| spi | host, sclk, mosi, miso, cs | spi-exchange | response: byte array |
| uart | tx, rx, baud | uart-endpoint | send: byte array |
| rmt | pin | rmt-capture | |
| adc | pin | adc-source | raw: 0–4095 |
| pwm | pin | pwm-monitor | |

I²C register banks support pointer writes, sequential reads and sequential writes. SPI devices match physical routes and chip select, and return their configured response padded with 0xff. UART pins are named from the MCU's perspective; incoming data is paced at the configured baud. RMT captures decoded transmitted bits. ADC sources supply post-attenuation counts on the selected chip's ADC-capable pins. PWM duty ranges from 0 to 65535. ESP32 ADC observations are 12-bit; AVR observations are 10-bit. Shared ADC sources use normalized 12-bit counts. The I²S API queues stereo input frames per controller and exposes a captured mono PCM tail.

The [standard component catalog](components.md) lists named hardware models, configuration, signal semantics and state fields. See [component-catalog.json](../examples/component-catalog.json) for a mixed circuit.

## Session lifecycle

Create a session, load the selected target’s firmware, and boot. ESP32 targets require the mask ROM ELF from Espressif's esp-rom-elfs package and firmware flash segments at their generated offsets. AVR targets accept BIN, HEX and AVR ELF program images without a ROM. The state transitions are:

- configuring → ready: boot
- ready → paused → ready: pause and resume; debugger stops also enter paused
- ready → halted, reset-requested or faulted: guest stop or execution fault
- booted session → stopped: stop (a faulted native handle must be destroyed)
- halted, paused, stopped, ready or reset-requested → ready: guest reset

Execution is synchronous and bounded by the scheduling-step budget passed to `pn_run`. Reset preserves flash, the circuit and the virtual clock. Create a new session for a power-on simulation. Each session is owned by one host thread.

`pn_clock` returns elapsed cycles and clock frequency. `pn_capabilities` reports available controllers, pins and models. `pn_snapshot` returns session and component state. `pn_set_parameter` accepts a JSON value for a named component or peripheral parameter.

`pn_take_events` drains up to 1024 retained events. Each event contains cycle, kind, source and data; the batch reports the number of dropped oldest events. SPI and RMT event payloads contain up to 256 entries and report their full lengths. UART console bytes are retrieved separately with `pn_take_uart`. The C API returns allocated JSON and byte buffers owned by the caller; release them using the matching Pinarium free function.

## C API contract

The ABI version is returned by `pn_abi_version()` (currently 1). The complete signatures are in [pinarium.h](../include/pinarium.h). Session creation returns a handle or null. Operations return PN_OK (0) on success or PN_ERROR (-1) on failure, except for the additional execution results below.

| `pn_run` result | Meaning |
| --- | --- |
| PN_OK (0) | Budget exhausted; session remains runnable |
| PN_HALTED (1) | Guest halted |
| PN_RESET_REQUESTED (2) | Guest requested reset; call pn_reset |
| PN_DEBUG_PAUSED (3) | Debugger stop; inspect or change debugger configuration, then resume |
| PN_ERROR (-1) | Invalid operation or execution fault |

Use `pn_last_error(session)` after failure, or `pn_last_error(NULL)` after failed creation. The returned string is borrowed; copy it before the next operation or destruction. A panic poisons the handle and requires destruction.

All input strings are NUL-terminated UTF-8. Input buffers are borrowed for the duration of the call. On success, JSON outputs from snapshot, capabilities, event, debug and network operations are released with `pn_free_string`. UART and PCM output bytes use `pn_free_bytes(pointer, original_size)`; an empty byte result may be null with size zero. Output parameters must be valid writable pointers and are only consumed after a successful call. Do not free engine allocations using the host allocator.

| Data | Units and behavior |
| --- | --- |
| Execution budget | Positive scheduling steps |
| Clock | Unsigned cycles and reference frequency in Hz |
| Flash offset and length | Bytes |
| UART input | Bytes; accepted count may be smaller than requested |
| UART0 output | Destructive drain |
| PCM input | Interleaved signed 16-bit stereo; counts in stereo frames |
| PCM output | Retained signed 16-bit little-endian mono bytes, sample rate in Hz, cumulative frame count |

### State and capabilities

Snapshots include `board`, `state`, `cycle`, `components`, `peripherals`, `nets` and `unstable`. Component and peripheral state objects are keyed by instance ID; their contents depend on the model. Net state includes resolved level, endpoints and driver states.

Capabilities include ABI and model catalog versions, selected and supported boards, clock, pin sets, controller indices, flash capacity, audio capture, debugger and virtual-radio support, and registered models. Hosts should use these values to select valid operations. The [model catalog](models.md) describes configuration and runtime controls.

Event batches have `dropped` and `events` fields. Consumers should tolerate additional event kinds and model state fields. A snapshot is observational state rather than a restorable execution image. Trace and UART capture semantics are specified in [debugging](debug.md).

## Rust device extensions

`ComponentRegistry::register` accepts a factory producing a `Component`. `DeviceRegistry::register` accepts a factory producing a `PeripheralModel` for a typed connection. Pass both registries to `Session::new_with_registries`. Component implementations define terminals, state and signal callbacks. Peripheral implementations define the transaction callbacks associated with their transport and their configurable state.

## CLI

```sh
cargo run --release --bin pinarium -- examples/ultrasonic.json roms/esp32s3_rev0_rom.elf 20000000 0x0:bootloader.bin 0x8000:partition-table.bin 0x10000:app.bin
```

UART0 is written to standard output and the component snapshot to standard error. For AVR targets, supply `-` instead of a ROM path:

```sh
pinarium examples/arduino-uno-r3.json - 2000000 0:firmware.hex
```

## Android

The [Android SDK guide](android.md) describes the AAR, Java API and native build requirements.

The [model SDK](models.md) describes the versioned catalog, portable circuit definitions and synchronous host callbacks. The [virtual radio API](network.md) configures the guest's isolated Wi-Fi and BLE environment.
