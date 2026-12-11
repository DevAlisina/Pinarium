# Architecture

Pinarium is a library for executing embedded firmware with configurable virtual hardware. A session represents one microcontroller and its external circuit. The same core serves native applications, the command-line runner and Android clients.

```text
Rust application / C host / Android application
                    |
                 Session
                    |
       +------------+------------+
       |                         |
    Backend                   VirtualBoard
       |                         |
esp32sim / simavr        +-------+--------+
                         |                |
                    Signal nets       Transport
                         |                |
                    Components      Peripheral models
```

## Responsibilities

| Module | Responsibility |
| --- | --- |
| `backend` | Chip profiles, machine construction, firmware execution and peripheral access |
| `session` | Public lifecycle, execution budgets, time, state, diagnostics and host operations |
| `circuit`, `signal` | Circuit validation, connectivity, digital resolution and scheduled transitions |
| `components`, `transport` | Model registries, digital callbacks and routed peripheral transactions |
| `models` | Standard hardware implementations and catalog metadata |
| `catalog`, `extension`, `host` | Model discovery, portable definitions and host callbacks |
| `debug`, `events`, `network` | Signal capture, event delivery and virtual radio requests |
| `ffi` | C ABI, memory ownership and native error boundary |
| `android/pinarium` | JNI bridge and managed Java API |
| `android/workbench` | Interactive client of the public Android SDK |

The backend interface connects the circuit runtime to the selected emulator. Chip-specific pin sets, clocks and controller indices belong to the chip profile. A model implements its own behavior against a digital terminal or transport contract rather than accessing CPU registers directly.

## Ownership and execution

Each session owns a backend machine, a circuit, model instances and diagnostic queues. The board adapter and session share the same circuit state. Registries supply factories; instances retain independent state. C and Java hosts create, use and destroy a session on one owner thread. Parallel simulations use separate sessions.

Session construction validates the circuit and creates its models. Firmware is supplied during configuration using the selected target’s image format. ESP32 targets load a mask ROM ELF and flash segments; AVR targets load program memory directly. Boot makes the session runnable. The host advances it with bounded scheduling-step budgets and chooses when to pause, inspect, resume or reset it. See the [native API](usage.md) for the state contract.

The backend's cycle counter is the simulation time reference. Scheduling budgets are not milliseconds or a guaranteed number of CPU cycles. Digital responses are scheduled in virtual cycles; a delayed transition becomes eligible when the machine reaches its deadline. Same-cycle changes are resolved in delta cycles before propagation continues. A guest reset retains the circuit, flash and virtual time; a newly created session represents a fresh power-on configuration.

## Signal and peripheral paths

A digital net connects MCU pins and component terminals. Driver states resolve to low, high, high impedance or conflict, with optional weak pulls and explicit open-drain behavior. The board adapter observes MCU GPIO outputs and returns external input levels and scheduled edges. The engine reports unresolved conflicts without inventing a boolean value.

Routed peripheral models use the controller's transactions and physical routing. I²C, SPI, UART and RMT deliver protocol-level observations or transfers. ADC uses the backend's raw-count or voltage input; PWM reports sampled frequency and duty. These interfaces are distinct from the digital-net graph and reserve their required pins. I²S audio and virtual radio use supported backends directly. AVR has fixed bus routing and observes PWM from digital output transitions.

The [circuit contract](circuit.md), [model guide](components.md) and [debugging guide](debug.md) define the corresponding behavior and fidelity.

## Model development

Digital models implement terminal direction, resolved signal callbacks and state. Peripheral models implement the callbacks of their selected bus. Factories validate construction parameters; runtime configuration is a separate operation. Standard model metadata lives in `src/models/catalog.json` and is exposed through the session's versioned catalog. Described extensions use the same discovery contract.

Portable logic and I²C register definitions are scoped to one session. Native Rust factories and synchronous C/Java host callbacks support more general model behavior. Host callback state is associated with an individual instance. See [Model SDK](models.md).

## Host boundary

The public interfaces expose session operations, snapshots, capabilities and bounded diagnostic streams. Snapshot reads describe current state; event and console drains consume retained output. The C ABI returns owned buffers with matching release functions. Java maps the native interface to an owner-thread, AutoCloseable session.

Workbench is a client of the published AAR. It owns document selection, circuit editing, execution scheduling and presentation. Device forms are driven by model descriptors; graphical previews interpret model state. Native simulation behavior belongs in the library so other hosts receive the same functionality.

## Physical simulation

A circuit may define a physical subsystem with a fixed virtual-clock rate. The scheduler merges its deadlines with digital events and delayed sensor feedback. The subsystem owns battery state, motor and actuator dynamics, and a grounded lumped analog network. Digital and routed devices provide actuator commands and consume sensor feedback. The analog subsystem bridges digital nets and ADC pins using bounded source impedances and threshold receivers. See [Physical modeling](physical.md).

## Scope

The engine models embedded firmware and virtual peripheral behavior at the fidelity documented for each interface. Digital nets are ideal logic networks. Physical models describe lumped electrical and electromechanical dynamics, not a general-purpose SPICE solver or a spatial robotics environment. Host application timing and real radio hardware are outside this model. Supported targets and interface differences are documented in [targets.md](targets.md).
