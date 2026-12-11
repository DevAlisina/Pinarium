import json
import pathlib
import subprocess
import tempfile

root = pathlib.Path(__file__).resolve().parents[2]
fixture = json.loads((root / "validation/avr/circuit.json").read_text())
with tempfile.TemporaryDirectory() as directory:
    out = pathlib.Path(directory)
    elf = out / "firmware.elf"
    subprocess.run(["avr-gcc", "-mmcu=atmega328p", "-DF_CPU=16000000UL",
                    "-Os", str(root / "validation/avr/firmware.c"), "-o", str(elf)], check=True)
    for fmt, suffix in [("ihex", "hex"), ("binary", "bin")]:
        subprocess.run(["avr-objcopy", "-O", fmt, "-R", ".eeprom", str(elf),
                        str(out / ("firmware." + suffix))], check=True)
    for board in ["arduino-uno-r3", "arduino-nano"]:
        fixture["board"] = board
        circuit = out / "circuit.json"
        circuit.write_text(json.dumps(fixture))
        for suffix in ["elf", "hex", "bin"]:
            result = subprocess.run([str(root / "target/release/pinarium"), str(circuit),
                                     "-", "1000000", "0:" + str(out / ("firmware." + suffix))],
                                    capture_output=True, text=True, check=True, timeout=120)
            assert "PINARIUM_AVR_OK" in result.stdout, (board, suffix, result.stdout, result.stderr)
            state = json.loads(result.stderr.strip().splitlines()[-1])
            assert state["peripherals"]["i2c"]["registers"]["16"] == 42, state
            assert state["peripherals"]["spi"]["transfers"] >= 1, state
            assert 500 <= state["peripherals"]["adc"]["observation"][1] <= 524, state
            assert state["peripherals"]["serial"]["received_from_guest"] >= 16, state
            pwm = state["peripherals"]["pwm"]
            assert pwm is not None and 950 <= pwm["frequency_hz"] <= 1000, state
            assert 31000 <= pwm["duty"] <= 34500, state
            assert state["components"]["status"]["on"], state
            print(board, suffix, "passed")
