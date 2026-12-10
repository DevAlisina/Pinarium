# Microcontroller targets

Select a target using the circuit's `board` field. The Rust `Chip` type exposes target profiles, and the native and Java APIs report the selected profile through session capabilities.

| Board | CPU | Reference clock | ROM ELF | Bootloader offset |
| --- | --- | --- | --- | --- |
| esp32 | Dual-core Xtensa | 240 MHz | esp32_rev300_rom.elf | 0x1000 |
| esp32-s3 | Dual-core Xtensa | 240 MHz | esp32s3_rev0_rom.elf | 0x0 |
| esp32-c3 | Single-core RISC-V | 160 MHz | esp32c3_rev3_rom.elf | 0x0 |
| esp32-c6 | Single-core RISC-V | 160 MHz | esp32c6_rev0_rom.elf | 0x0 |

The reference clock expresses virtual bus time; guest CPU clock configuration may differ. ROMs are supplied by the host using the corresponding Espressif esp-rom-elfs file. Flash images must be built for the selected target and written at the offsets in the firmware build's flash manifest. All profiles allocate 8 MiB flash.

## Interfaces

| Board | I²C controllers | SPI hosts | UART controllers | I²S input controllers | PCM capture |
| --- | --- | --- | --- | --- | --- |
| esp32 | 0, 1 | 2, 3 | 0, 1, 2 | 0, 1 | — |
| esp32-s3 | 0, 1 | 2, 3 | 0, 1, 2 | 0, 1 | yes |
| esp32-c3 | 0 | 2 | 0, 1 | 0 | — |
| esp32-c6 | 0 | 2 | 0, 1 | 0 | — |

GPIO, PWM, ADC and decoded RMT transport are available through each backend. PCM capture is available on ESP32-S3; the other backends return an empty capture. Pin availability, direction and ADC support are validated against the target profile. These are SoC-level pin numbers; module-specific reserved pins and flash wiring must also be considered when designing physical hardware.

The `esp32.GPIO<N>` endpoint syntax identifies the MCU terminal for all four targets. Existing ESP32-S3 circuit definitions remain valid.

```json
{
  "board": "esp32-c3",
  "components": [{"id":"status","model":{"type":"led"}}],
  "connections": [["esp32.GPIO6","status.IN"]]
}
```

Capabilities include the board, supported boards, CPU architecture and core count, ROM filename, bootloader offset, clock frequency, GPIO and ADC pin sets, output-capable pins, controller indices and audio capture support. The component registry and event contract are shared across targets.

## Firmware examples

The ultrasonic example has a circuit for each target. The test firmware is built using the corresponding ESP-IDF target (`esp32`, `esp32s3`, `esp32c3`, `esp32c6`). The classic ESP32 uses GPIO18 for the status LED; other examples use GPIO6. Trigger and echo use GPIO4 and GPIO5.

See [native usage](usage.md) for the CLI and [Android SDK](android.md) for Java integration. The C ABI remains version 1. The [circuit format](circuit.md) defines the common configuration contract.
