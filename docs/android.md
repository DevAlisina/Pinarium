# Android SDK

Pinarium Android provides a Java API backed by the native Pinarium C ABI. The AAR contains the Java classes, JNI bridge, Rust shared library and consumer shrinker rules. It supports Android API 23 and higher on arm64-v8a. Kotlin applications can call the same API directly.

## Installation

Download `pinarium-android-0.5.0.aar` from the [GitHub release](https://github.com/DevAlisina/Pinarium/releases), place it in the application's `libs/` directory and add:

```kotlin
dependencies {
    implementation(files("libs/pinarium-android-0.5.0.aar"))
}
```

A Maven-layout distribution is available as a ZIP in the same release. Extract it to a directory, add that directory as a Maven repository in Gradle settings, then declare `implementation("io.github.devalisina:pinarium-android:0.5.0")`.

## Usage

Create and close a session on a single worker thread. Firmware and ROM data are supplied by the application.

```java
import io.github.devalisina.pinarium.PinariumSession;

try (PinariumSession session = PinariumSession.create(circuitJson)) {
    session.loadRom(romBytes);
    session.writeFlash(0x0, bootloaderBytes);
    session.writeFlash(0x8000, partitionTableBytes);
    session.writeFlash(0x10000, applicationBytes);
    session.boot();

    PinariumSession.RunResult result = session.run(100_000);
    String state = session.snapshot();
    byte[] uart = session.takeUart();
}
```

Flash offsets must match the firmware's generated flash layout. The circuit's board field selects the microcontroller; see [supported targets](targets.md) for ROM names and bootloader offsets. The capabilities JSON reports the selected board and available interfaces. ESP32 ROM and firmware are application inputs. When `rom_required` is false, omit `loadRom` and pass the AVR program image to `writeFlash(0, imageBytes)`. Native failures throw `PinariumException`. Calls from the wrong thread, calls after close and invalid Java arguments may throw standard Java exceptions. Calls are synchronous; the application controls execution budgets and scheduling. A session owns native memory until `close()` is called. The API implements `AutoCloseable` for deterministic cleanup. The [native API contract](usage.md#c-api-contract) defines shared state, timing and buffer semantics.

| API | Purpose |
| --- | --- |
| create, close | Session ownership and optional host model registration |
| loadRom, writeFlash, boot | Firmware initialization |
| run, pause, resume, stop, reset | Execution control |
| clock, capabilities, snapshot | Simulation state |
| debug | Signal capture, CPU debugger and UART TX observation |
| network | Virtual Wi-Fi and BLE |
| setParameter, takeEvents | Component control and event retrieval |
| sendUart, takeUart | UART I/O |
| pushPcm, audioSnapshot | PCM input and captured audio |

## Build from source

Install JDK 17, Rust, the Android SDK platform 35 and Android NDK on a Linux x86-64 development machine. Set `ANDROID_NDK_HOME` to the NDK directory.

```sh
bash scripts/fetch-simavr.sh "$PWD/target/simavr"
export SIMAVR_SOURCE="$PWD/target/simavr"
rustup target add aarch64-linux-android
export CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER="$ANDROID_NDK_HOME/toolchains/llvm/prebuilt/linux-x86_64/bin/aarch64-linux-android23-clang"
export CC_aarch64_linux_android="$CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER"
export AR_aarch64_linux_android="$ANDROID_NDK_HOME/toolchains/llvm/prebuilt/linux-x86_64/bin/llvm-ar"
export CARGO_TARGET_AARCH64_LINUX_ANDROID_RUSTFLAGS="-C link-arg=-Wl,-z,max-page-size=16384"
cargo build --release --lib --target aarch64-linux-android
cd android
./gradlew :pinarium:assembleRelease :pinarium:publishReleasePublicationToDistributionRepository
```

Gradle packages the existing Cargo build and compiles the C JNI bridge. Both shared libraries are checked for 16 KiB ELF segment alignment. The [Workbench](workbench.md) is a standalone Android client of the SDK.

## Host-defined models

Use PinariumSession.create(circuitJson, definitionsJson, handler) to register Java callback models before constructing the session. ModelHandler receives a UTF-8 JSON request and returns a JSON object. See the [model SDK](models.md) for callback events and lifetime. Callbacks run synchronously on the owner thread; they must not invoke session operations. The network(requestJson, firmwareElf) API initializes the virtual radio; see [virtual radio](network.md).
