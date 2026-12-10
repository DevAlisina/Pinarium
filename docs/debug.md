# Signal networks and debugging

Connections are undirected links. A connected set of terminals forms one net. Named nets declare an ID, endpoints, optional pull (none, up, down) and optional open_drain endpoint list. A driver configured as open drain releases high. Strong opposing drivers resolve to conflict; an undriven net resolves to high-z unless pulled. The digital-io component exposes a bidirectional terminal with configurable low, high or high-z drive. Component callbacks receive resolved transitions; same-cycle updates settle in bounded delta cycles. Oscillation faults the session.

```json
{
  "board":"esp32-s3",
  "components":[
    {"id":"probe","model":{"type":"digital-io","drive":"high-z"}},
    {"id":"led","model":{"type":"led"}}
  ],
  "connections":[],
  "nets":[{"id":"signal","endpoints":["esp32.GPIO4","probe.IO","led.IN"],"pull":"up","open_drain":["probe.IO"]}]
}
```

Routed peripheral connections retain their own pin reservation and transaction model. MCU software GPIO routing supplies driver levels; explicit net pull and open-drain properties describe the circuit, not automatic inference from guest pad configuration. Hardware PWM remains an averaged observation. A conflict has no boolean value; component input callbacks receive the conflict state and the adapter releases the external MCU input. Snapshots include net endpoints, driver states and resolved levels.

## Debug requests

Rust exposes Session::debug(Request); C exposes pn_debug and Java exposes PinariumSession.debug(String). JSON requests use an op tag.

| op | Arguments | Result |
| --- | --- | --- |
| trace-start | nets (array of net IDs; empty selects all), capacity (1–65536) | Start bounded capture with initial levels |
| trace-stop | — | Stop capture |
| trace-read | — | Initial levels, cycle range, samples, overflow and active status |
| trace-vcd | — | VCD string with picosecond timestamps relative to capture start |
| breakpoints | addresses (up to 256 unsigned 32-bit PCs) | Replace PC breakpoints |
| watchpoints | addresses (up to 64 aligned 32-bit word addresses) | Replace word-change watchpoints |
| registers | — | CPU register dump |
| memory | address, words (1–256 aligned words) | Word dump |
| uart-capture | enabled | Configure TX capture; enabling starts a fresh capture |
| uart-read | port | Drain TX write bytes and dropped count |

Capture stops on overflow, preserving its initial state and recorded prefix. VCD encodes high impedance as z and conflict as x. Trace observes resolved digital nets, including component-only nets.

Debug stops return PN_DEBUG_PAUSED (3) and transition the session to paused. Breakpoint events contain the PC; watchpoint events contain address, old and new values. Remove a matching PC breakpoint before resuming past it. Watchpoints compare word values after instructions. Memory inspection and watchpoints use emulated bus reads; MMIO reads may have side effects. UART TX capture observes guest writes to each supported UART controller through the emulator's pin callback, independent of the legacy UART0 console drain. Each port retains at most 65536 bytes. This is a TX write stream.
