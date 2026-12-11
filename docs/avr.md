# AVR targets

The AVR backend uses simavr v1.7 and executes ATmega328P firmware for Arduino UNO R3 and classic Nano. Both profiles use a 16 MHz reference clock and 32 KiB of program flash.

## Build

Fetch the pinned dependency and enable the Cargo feature:

```sh
bash scripts/fetch-simavr.sh "$PWD/target/simavr"
export SIMAVR_SOURCE="$PWD/target/simavr"
cargo test --features avr
cargo build --release --features avr
```

The same source checkout is used for Android builds. Configure the NDK as described in the [Android guide](android.md), set the C compiler for the target, and build the library:

```sh
export CC_aarch64_linux_android="$CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER"
export AR_aarch64_linux_android="$ANDROID_NDK_HOME/toolchains/llvm/prebuilt/linux-x86_64/bin/llvm-ar"
cargo build --release --lib --features avr --target aarch64-linux-android
cd android
./gradlew :pinarium:assembleRelease :workbench:assembleDebug
```

simavr is licensed under GPL-3.0-or-later. The AVR feature is opt-in. Distribution of a linked AVR build must comply with the applicable GPL terms, including corresponding source and license notices. The standard ESP32 distribution does not link simavr.

## Firmware

Select `arduino-uno-r3` or `arduino-nano` in the circuit. The native and Java APIs accept a raw program flash image, Intel HEX or AVR ELF32 executable through `write_flash` / `writeFlash`. HEX and ELF files use offset zero. No mask ROM is required.

The guest starts at the reset vector. EEPROM and fuse sections of ELF images are not loaded; firmware must target ATmega328P and the 16 MHz board clock. The board profile models the microcontroller rather than the USB-to-serial converter or the physical board's power circuit.

## Pin routing

Use the Arduino digital pin numbers in the circuit format.

| Interface | Pins / controller |
| --- | --- |
| GPIO | D0–D13 = 0–13; A0–A5 = 14–19 |
| UART | Controller 0, RX D0, TX D1 |
| SPI | Host 0, MOSI D11, MISO D12, SCK D13, software-controlled chip select |
| I²C | Bus 0, SDA A4 (18), SCL A5 (19) |
| ADC | A0–A5, 10-bit conversion, 5 V board reference |
| Hardware PWM | D3, D5, D6, D9, D10, D11 |

Nano A6 and A7 are not exposed by the common ATmega328P profile. AVR supports digital nets, scheduled transitions, routed bus models and virtual ADC sources through the common circuit runtime. PWM observations derive from output edges. RMT, I²S and virtual radio are ESP32-specific capabilities. Models requiring those controllers are not available on AVR.

The GPIO endpoint prefix is `avr.GPIO`; for example, the built-in Arduino D13 pin is `avr.GPIO13`. External pulls can be defined on named nets. The simulation is a digital and peripheral model, not an analog circuit solver.

Shared normalized ADC sources use the 0–4095 input scale, mapped onto 0–5 V for AVR. ADC conversion observations use the guest's 10-bit result. Debugger program counters are byte addresses; memory inspection and word watchpoints use the AVR data-memory address space.

See [Arduino UNO example](../examples/arduino-uno-r3.json) and the [native API](usage.md).
