# Native library

The initial backend uses the ESP32-S3 model in esp32sim. Supply the ESP32-S3 mask ROM ELF from Espressif's esp-rom-elfs package and a flash image built for that chip.

## Build

```sh
cargo build --release
cargo test
```

The library exports a C ABI declared in `include/pinarium.h`. A session owns an independent emulator and circuit. Use one host thread per session. The host provides ROM bytes, flash segments and successive scheduling-step budgets, and retrieves UART0 bytes and JSON component states. Pausing is accomplished by withholding further execution budgets. Destroy the session to stop it.

## Circuit format

See `examples/ultrasonic.json`. Each component has a unique ID, a model configuration and one connection per signal terminal. GPIO references use `esp32.GPIO<N>`. The initial topology supports MCU-to-component connections, one external driver per GPIO, and fan-out to component inputs. Signals represent ideal digital levels. Power rails and analog loading are outside the signal model.

| Model | Signal terminals | Parameters |
| --- | --- | --- |
| led | IN | |
| button | OUT | pressed (boolean) |
| hc-sr04 | TRIG, ECHO | distance_cm (2–400) |
| sg90 | PWM | |
| tb6612fng | STBY, AIN1, AIN2, PWMA, BIN1, BIN2, PWMB | |

The GPIO adapter receives software-routed output levels. The servo model decodes nominal 1–2 ms software pulses, and the motor driver reports instantaneous digital channel states. Hardware-generated PWM routing and motor dynamics require additional backend integration. The ultrasonic model uses nominal acoustic propagation and a fixed response latency.

## CLI

```sh
cargo run --release --bin pinarium -- examples/ultrasonic.json roms/esp32s3_rev0_rom.elf 20000000 0x0:bootloader.bin 0x8000:partition-table.bin 0x10000:app.bin
```

Flash offsets must match the firmware's generated flash layout. UART0 is written to standard output; the component snapshot is written to standard error.

## Android

Install the Rust aarch64-linux-android target and Android NDK, then set `CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER` to the NDK's aarch64-linux-android23-clang executable. Build with `cargo build --release --lib --target aarch64-linux-android`. The resulting shared library is intended for native hosts; Java/Kotlin applications require a JNI binding.
