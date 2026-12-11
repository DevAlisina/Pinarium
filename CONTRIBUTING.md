# Development

## Source tree

The [architecture guide](docs/architecture.md) describes the responsibilities of the core modules. The public contracts are maintained in `include/pinarium.h`, the Rust API, the Android SDK and the [documentation](README.md#documentation). Sample circuits and ESP-IDF firmware live in `examples/`.

## Build and validate

Use a stable Rust toolchain for the native core. Cargo dependencies on esp32sim share a pinned upstream revision in `Cargo.toml`.

```sh
bash scripts/fetch-simavr.sh "$PWD/target/simavr"
export SIMAVR_SOURCE="$PWD/target/simavr"
cargo test
cargo build --release
```

With JDK 17 available, test the Java/JNI binding on Linux after the native release build:

```sh
bash android/scripts/test-host.sh
```

Android builds require the SDK platform and NDK described in the [Android guide](docs/android.md). Build the native ARM64 library first, then package the AAR and Workbench. The client uses the public SDK.

Firmware smoke tests use ESP-IDF v5.4.2 and the target-specific mask ROMs. The [build workflow](.github/workflows/build.yml) contains the ROM retrieval, firmware build and invocation commands. Match the target and use offsets from the generated flash manifest when adding firmware fixtures.

## Changes to models and interfaces

- Keep target-specific implementation behind the backend and chip profile. Put reusable hardware behavior in a component or peripheral model.
- Validate model configuration and signal routing at construction. Define runtime parameter behavior and observable state alongside each model.
- For a standard model, maintain its registry entry, `src/models/catalog.json` descriptor, catalog documentation and representative tests together. Check protocol behavior, timing and invalid inputs where applicable.
- Expose new host operations through the public Rust API and the appropriate C and Java bindings. Update ownership, return codes and input/output units in their reference documentation. Keep client-specific presentation in Workbench.
- Preserve existing circuit definitions and public behavior where practical. Add optional fields and new operations for compatible extensions. Coordinate incompatible C ABI changes with the native version and bindings.

## Validation levels

| Level | Coverage |
| --- | --- |
| Rust tests | Model behavior, signal propagation, validation and core contracts |
| JNI host smoke test | Java/native calls, ownership, errors and callback integration |
| Firmware smoke tests | Actual ESP-IDF firmware, ROM boot, ultrasonic GPIO response and console output on all four targets |
| Android packaging | ARM64 native build, JNI bridge, ELF alignment and AAR contents |
| Workbench packaging | APK assembled against the same AAR and verified demo assets |

Protocol unit tests and package checks complement firmware integration tests; they do not establish compatibility with every guest driver or Android device. For new hardware behavior, use representative firmware when the relevant controller path is available. Test interactive changes on an ARM64 Android device, including session lifecycle and document selection.

## Versions and distribution

The package version in `Cargo.toml` drives release names and Android SDK versioning. The C ABI currently reports version 1; the model catalog reports version 1 independently of the package version.

The build workflow validates the source and publishes a new version from `main` after its required jobs succeed. Published version tags and assets are retained. An existing release is not overwritten by subsequent builds of the same version.

A release contains:

- `pinarium-linux-<version>.zip`: CLI, native libraries and C header.
- `pinarium-native-android-arm64-<version>.zip`: native Android library and header.
- `pinarium-android-<version>.aar`: Android SDK.
- `pinarium-maven-<version>.zip`: local Maven distribution.
- `pinarium-workbench-<version>.apk`: standalone development client.
- `SHA256SUMS`: checksums of the distribution files.

Keep dependency versions, ROM retrieval and firmware fixtures aligned with the backend. The [AVR build guide](docs/avr.md) defines the pinned simavr source and build requirements. Review affected contracts and test coverage when changing the upstream revision. Documentation changes alone do not require a package version change.

Use focused commits with Conventional Commits subjects, such as `feat(models): add a sensor model`, `fix(core): correct net resolution` or `docs: describe the circuit format`.
