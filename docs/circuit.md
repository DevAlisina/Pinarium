# Circuit format

A circuit is a UTF-8 JSON object describing one microcontroller, its virtual devices and their connections. It is validated when a session is created.

## Document structure

| Field | Type | Required | Purpose |
| --- | --- | --- | --- |
| `board` | string | yes | Target chip name |
| `components` | array | yes | Digital component instances |
| `connections` | array | yes | Pairs of connected terminal names |
| `nets` | array | no | Named digital networks and drive rules |
| `peripherals` | array | no | Routed peripheral instances |
| `models` | array | no | Portable custom model definitions |

Empty required arrays are valid. Optional arrays default to empty. Board names and GPIO availability are specified in [supported targets](targets.md). Unknown document fields are rejected.

```json
{
  "board": "esp32-s3",
  "components": [
    {"id": "button", "model": {"type": "button", "pressed": false}},
    {"id": "lamp", "model": {"type": "led"}}
  ],
  "connections": [
    ["button.OUT", "esp32.GPIO4"],
    ["esp32.GPIO6", "lamp.IN"]
  ]
}
```

The circuit describes external hardware, not the firmware or its flash layout. ROM and flash images are loaded separately by the host.

## Instances and terminals

Every component has an `id` and a `model` object. Its model's `type` selects a registered factory; the other properties configure that model. Instance IDs are nonempty, unique across components and peripherals, cannot contain a period and cannot be `esp32` or `avr`. Model-specific options are described in the [catalog](components.md).

MCU endpoints use `esp32.GPIO<N>` for ESP32 targets and `avr.GPIO<N>` for AVR targets. The selected profile defines the endpoint prefix and pin numbering. Component endpoints use `<id>.<terminal>`, with the model's exact terminal name. A digital terminal has direction input, output or bidirectional.

Each declared component terminal must belong to a connected network. A connection joins two endpoints without imposing direction. Connections sharing an endpoint form the same net, including links between components and between GPIOs. A net containing listeners must have an output-capable terminal or a pull. An MCU input-only pin can receive external signals but cannot drive the network.

## Named signal nets

```json
{
  "id": "sensor-data",
  "endpoints": ["esp32.GPIO4", "sensor.DATA"],
  "pull": "up",
  "open_drain": ["esp32.GPIO4"]
}
```

A named net requires a unique, nonempty ID and a nonempty endpoint array. `pull` defaults to `none` and accepts `up` or `down`. `open_drain` defaults to an empty array and identifies output-capable endpoints listed in the same net. Two named nets cannot overlap or be joined by connections. Unnamed nets receive generated IDs based on a GPIO or terminal name; named IDs must not collide with these.

An open-drain endpoint releases the net when it would otherwise drive high. With no strong drivers, a pull determines the resolved level; without a pull the result is high-z. Opposing strong drivers produce conflict. A single-wire sensor normally needs a pulled-up net and an open-drain MCU endpoint. See [signal resolution](debug.md) and [extended sensors](../examples/extended-sensors.json).

## Routed peripherals

A peripheral has an `id`, a required `connection` object and an optional `model` object. The connection type selects the default model when model is absent or null.

| Type | Connection fields | Default model |
| --- | --- | --- |
| i2c | bus, address, sda, scl | register-bank |
| spi | host, sclk, mosi, miso, cs | spi-exchange |
| uart | tx, rx, baud | uart-endpoint |
| rmt | pin | rmt-capture |
| adc | pin | adc-source |
| pwm | pin | pwm-monitor |

All pin and controller indices are nonnegative integers from the selected chip's capabilities. AVR uses fixed bus routing described in [AVR builds](avr.md). I²C addresses are 7-bit integers from 8 to 119. SPI MISO may be null or omitted for a write-only device. UART TX/RX names are from the MCU's perspective; baud is the configured line rate.

I²C devices may share controller signal lines with distinct addresses; SPI devices may share bus signal lines with distinct chip selects. Routed signal pins cannot also belong to digital nets or unrelated transport roles. Output routes must use output-capable GPIOs, and ADC routes must use ADC-capable GPIOs. Some models reserve additional control pins, such as TFT `dc_pin`.

```json
{
  "id": "imu",
  "connection": {
    "type": "i2c",
    "bus": 0,
    "address": 104,
    "sda": 8,
    "scl": 9
  },
  "model": {"type": "mpu6050"}
}
```

## Custom types and configuration

The optional `models` array contains portable `logic` and `i2c-registers` definitions, registered before instances are constructed. Native and managed hosts can also register callback models at session creation. See [Model SDK](models.md) for the definition and callback formats.

Construction options and writable runtime parameters are discoverable through `model_catalog`. Runtime parameters change an existing model instance through the session API; changing the circuit structure requires a new session. Snapshots describe the current state and do not serve as circuit definitions or saved execution checkpoints.

See [examples](../examples/) for complete circuits and [native usage](usage.md) for firmware loading.
