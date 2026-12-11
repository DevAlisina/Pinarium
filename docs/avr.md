# AVR targets

The AVR backend uses simavr v1.7. Board profiles select the MCU, reference clock, supply voltage, memory layout and peripheral routing.

## Build

Fetch the pinned dependency before building Pinarium:

```sh
bash scripts/fetch-simavr.sh "$PWD/target/simavr"
export SIMAVR_SOURCE="$PWD/target/simavr"
cargo test
cargo build --release
```

The same source checkout is used for Android builds. Configure the NDK as described in the [Android guide](android.md), set the C compiler for the target, and build the library:

```sh
export CC_aarch64_linux_android="$CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER"
export AR_aarch64_linux_android="$ANDROID_NDK_HOME/toolchains/llvm/prebuilt/linux-x86_64/bin/llvm-ar"
cargo build --release --lib --target aarch64-linux-android
cd android
./gradlew :pinarium:assembleRelease :workbench:assembleDebug
```

simavr is licensed under GPL-3.0-or-later.

## Firmware

Select a board profile in the circuit. The native and Java APIs accept raw program flash, Intel HEX or AVR ELF32 executable images through `write_flash` / `writeFlash`. HEX and ELF files use offset zero. No mask ROM is required.

| Profile | MCU | Clock | Reference voltage | Flash | EEPROM |
| --- | --- | --- | --- | --- | --- |
| arduino-uno-r3 | ATmega328P | 16 MHz | 5 V | 32 KiB | 1 KiB |
| arduino-nano | ATmega328P | 16 MHz | 5 V | 32 KiB | 1 KiB |
| arduino-pro-mini | ATmega328P | 16 MHz | 5 V | 32 KiB | 1 KiB |
| arduino-pro-mini-8mhz | ATmega328P | 8 MHz | 3.3 V | 32 KiB | 1 KiB |
| arduino-duemilanove | ATmega328P | 16 MHz | 5 V | 32 KiB | 1 KiB |
| arduino-duemilanove-168 | ATmega168 | 16 MHz | 5 V | 16 KiB | 512 B |
| arduino-mega-1280 | ATmega1280 | 16 MHz | 5 V | 128 KiB | 4 KiB |
| arduino-mega-2560 | ATmega2560 | 16 MHz | 5 V | 256 KiB | 4 KiB |
| digispark | ATtiny85 | 16.5 MHz | 5 V | 8 KiB | 512 B |

ELF nonvolatile sections and Intel HEX records at the AVR address-space offsets initialize EEPROM (0x810000), fuse bytes (0x820000), and the lock byte (0x830000). Raw images can also be written at these offsets using the native API. Fuse and lock values are stored in the MCU model; their effects depend on simavr. The guest starts at the reset vector and uses the board profile's clock. The profile models the MCU, not a USB bootloader, USB-to-serial converter or physical power circuit.

## Pin routing

Digital connections use the `avr.GPIO<N>` endpoint prefix and board pin numbers.

| Interface | UNO / Nano / Pro Mini / Duemilanove | Mega 1280 / 2560 | Digispark |
| --- | --- | --- | --- |
| GPIO | D0–D13, A0–A5 = 14–19 | D0–D53, A0–A15 = 54–69 | P0–P5 |
| UART | RX 0, TX 1 | RX/TX: 0/1, 19/18, 17/16, 15/14 | — |
| SPI | SCK 13, MOSI 11, MISO 12 | SCK 52, MOSI 51, MISO 50 | — |
| I²C | SDA 18, SCL 19 | SDA 20, SCL 21 | — |
| ADC | A0–A5; Nano and Pro Mini also A6–A7 (20–21, analog only) | A0–A15 | P5, P2, P4, P3 (ADC0–3) |
| PWM | 3, 5, 6, 9, 10, 11 | 2–13, 44–46 | 0, 1, 4 |

SPI chip select is software controlled. Digispark uses the ATtiny85 GPIO, ADC and timer model; its USI and USB protocols are not exposed as routed hardware controllers. P5 corresponds to the reset/ADC0 pin on physical boards. RMT, I²S and virtual radio are ESP32-specific capabilities.

Shared normalized ADC sources use 0–4095 mapped to the board reference voltage. ADC conversion observations use the guest's 10-bit result. PWM observations derive from output edges. Debugger program counters are byte addresses; memory inspection and word watchpoints use AVR data-memory addresses.

The simulation models digital nets and routed peripherals rather than analog circuit behavior. See [Arduino UNO example](../examples/arduino-uno-r3.json) and the [native API](usage.md).
