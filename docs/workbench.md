# Pinarium Workbench

Workbench is an interactive Android client of the public Pinarium Java SDK. Download the APK from the [releases page](https://github.com/DevAlisina/Pinarium/releases). Android API 23 or newer and ARM64 are required.

## Circuit and firmware

Select a board and inspect its capabilities. ESP32 requires a ROM ELF and flash images at their generated offsets. AVR requires one BIN, HEX or ELF program image at offset zero. Available boards come from the native SDK. The built-in ESP32-S3 ultrasonic demo includes all required firmware and ROM files. Circuit follows the [circuit format](circuit.md) and offers a JSON editor, document import/export, engine validation and a device editor for the complete standard model catalog. Digital terminals have GPIO selectors; routed devices have controller and GPIO selectors, address and baud fields. Boolean and numeric model options use typed controls; arrays and maps use JSON inputs. The engine checks model parameters, pin availability, conflicts and controller indices before accepting a device edit.

## Execution

Run boots the selected firmware, Pause and Resume control execution, Step runs a bounded scheduling budget from a paused session, Reset reboots the guest, Stop retains the stopped session, and Close releases it. Budget changes the continuous execution slice size (1–250000 scheduling steps). The worker thread exclusively owns the native session; leaving the application pauses execution.

## Monitor

- Devices: inspect individual component state, including OLED RGB565 pixels, character LCD, LED/RGB indicators, WS2812, seven-segment, servo angle and MAX7219 register matrix. Other models expose their full state fields. MAX7219 is a raw register visualization, not a decoded display driver.
- Set parameter: choose a device and a supported runtime parameter or enter a raw parameter and JSON value.
- UART: monitor UART0 console output and send UTF-8 or hexadecimal bytes to any supported UART input controller. Routed UART peripheral state and events provide additional observations.
- Events: inspect the bounded event tail, including dropped-event counts. Raw state and capabilities expose the engine JSON.
- Audio: import raw signed 16-bit little-endian stereo PCM (up to 4 MiB) to a supported I²S input controller, cancel pending host input, and inspect, play or export the retained signed 16-bit mono capture as WAV. Output capture is supported by the ESP32-S3 backend. The input is raw PCM at the guest's configured sample rate; there is no resampling.

The client uses native Android widgets and builds against the exact AAR published in the same release. It has no network permission or compiler dependency. The demo reuses the verified CI firmware and ROM. The APK uses a debug signature for development testing.

## Session ownership

The simulation worker owns the native session, executes bounded slices and posts periodic observations to the UI thread. The circuit editor and firmware selectors configure a new session. Close the active session before changing its circuit. Stop retains the guest state for inspection or reset; Close releases the native resources.

## Build

After building the Android SDK, run from `android/`:

```sh
./gradlew :workbench:assembleDebug
```

Use `-PpinariumAar=/absolute/path/to/pinarium.aar` to consume a packaged SDK and `-PpinariumDemo=/absolute/path/to/assets` for optional demo assets containing demo/circuit.json, demo/rom.elf, demo/bootloader.bin, demo/partition-table.bin and demo/app.bin.

## Debugger

The Debug menu configures net capture, displays waveforms and exports VCD, manages PC breakpoints and aligned word-change watchpoints, displays registers and memory, and reads per-controller UART TX writes. Edit explicit named nets in the circuit JSON editor. A debug stop pauses execution; remove the matching PC breakpoint before resuming past it.

## Model catalog and virtual radio

Device forms use the engine's model_catalog descriptors. Portable custom models defined in the circuit's models array appear in the same catalog. Single-wire sensor forms create a pulled-up open-drain net. TFT snapshots are displayed as RGB565 images. Virtual radio setup configures a Wi-Fi AP or BLE initialization before boot; the Radio monitor reads BLE status and logs and sends virtual peer commands.
