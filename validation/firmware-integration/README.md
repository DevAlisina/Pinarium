# Firmware integration validation

The fixture exercises the ESP32-S3 through ESP-IDF v5.4.2 and the native Pinarium C API on Linux. Its circuit contains an ultrasonic sensor, button, LED, servo, two dual-channel motor drivers, I²C sensors, OLED and TFT displays, ADC source and UART loopback. I²S tests send a known stereo waveform and receive host-provided PCM.

The host checks firmware results, component state, motor duty and direction, display pixels, ADC readings, UART bytes, audio samples and recorded signal edges. An incomplete or failed check fails the suite. Artifacts include the UART log, event log, state, logic trace, VCD, WAV capture (when available) and machine-readable report.

Run **Firmware integration** from GitHub Actions, or build the fixture with ESP-IDF v5.4.2 for esp32s3 and run:

```sh
cargo build --release --lib
python3 validation/firmware-integration/run.py \
  --library target/release/libpinarium.so \
  --rom roms/esp32s3_rev0_rom.elf \
  --firmware validation/firmware-integration/firmware/build \
  --output integration-results
```

The runner loads the flash offsets from ESP-IDF's generated flasher_args.json. The suite uses virtual scheduling budgets and records wall-clock duration separately. Motor checks validate control behavior rather than mechanical motion. The radio, storage and remaining model-specific protocols have separate validation requirements.
