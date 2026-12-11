#!/usr/bin/env python3
"""Exercise the ESP-IDF fixture through the public native SDK."""
import argparse
import ctypes as C
import json
from pathlib import Path
import re
import struct
import time
import wave

U8 = C.POINTER(C.c_uint8)
I16 = C.POINTER(C.c_int16)
PTR = C.c_void_p
SIZE = C.c_size_t
U64 = C.c_uint64


class Session:
    def __init__(self, library, circuit):
        self.lib = C.CDLL(str(library.resolve()))
        signatures = {
            "pn_create": (PTR, [C.c_char_p]),
            "pn_destroy": (None, [PTR]),
            "pn_last_error": (C.c_char_p, [PTR]),
            "pn_load_rom": (C.c_int, [PTR, U8, SIZE]),
            "pn_write_flash": (C.c_int, [PTR, SIZE, U8, SIZE]),
            "pn_boot": (C.c_int, [PTR]),
            "pn_run": (C.c_int, [PTR, U64]),
            "pn_set_parameter": (C.c_int, [PTR, C.c_char_p, C.c_char_p, C.c_char_p]),
            "pn_snapshot": (C.c_int, [PTR, C.POINTER(PTR)]),
            "pn_capabilities": (C.c_int, [PTR, C.POINTER(PTR)]),
            "pn_take_events": (C.c_int, [PTR, C.POINTER(PTR)]),
            "pn_debug": (C.c_int, [PTR, C.c_char_p, C.POINTER(PTR)]),
            "pn_take_uart": (C.c_int, [PTR, C.POINTER(PTR), C.POINTER(SIZE)]),
            "pn_push_pcm": (C.c_int, [PTR, C.c_uint32, I16, SIZE, C.POINTER(SIZE)]),
            "pn_audio_snapshot": (C.c_int, [PTR, C.POINTER(PTR), C.POINTER(SIZE),
                                           C.POINTER(C.c_uint32), C.POINTER(U64)]),
            "pn_free_string": (None, [PTR]),
            "pn_free_bytes": (None, [PTR, SIZE]),
            "pn_clock": (C.c_int, [PTR, C.POINTER(U64), C.POINTER(U64)]),
        }
        for name, (result, args) in signatures.items():
            fn = getattr(self.lib, name)
            fn.restype, fn.argtypes = result, args
        self.handle = self.lib.pn_create(circuit.read_bytes())
        if not self.handle:
            raise RuntimeError(self.error())

    def error(self):
        return (self.lib.pn_last_error(self.handle) or b"native error").decode(errors="replace")

    def check(self, name, *args):
        status = getattr(self.lib, name)(self.handle, *args)
        if status != 0:
            raise RuntimeError(f"{name}: {status}: {self.error()}")

    def load(self, name, path, *args):
        data = path.read_bytes()
        buf = (C.c_uint8 * len(data)).from_buffer_copy(data)
        self.check(name, *args, buf, len(data))

    def json(self, name, *args):
        out = PTR()
        self.check(name, *args, C.byref(out))
        try:
            return json.loads(C.string_at(out))
        finally:
            self.lib.pn_free_string(out)

    def debug(self, **request):
        return self.json("pn_debug", json.dumps(request).encode())

    def bytes(self, name, *args):
        out, length = PTR(), SIZE()
        self.check(name, C.byref(out), C.byref(length), *args)
        try:
            return C.string_at(out, length.value) if length.value else b""
        finally:
            self.lib.pn_free_bytes(out, length.value)

    def audio(self):
        rate, frames = C.c_uint32(), U64()
        data = self.bytes("pn_audio_snapshot", C.byref(rate), C.byref(frames))
        return data, rate.value, frames.value

    def clock(self):
        cycles, hz = U64(), U64()
        self.check("pn_clock", C.byref(cycles), C.byref(hz))
        return cycles.value, hz.value

    def close(self):
        if self.handle:
            self.lib.pn_destroy(self.handle)
            self.handle = None


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--library", type=Path, required=True)
    parser.add_argument("--rom", type=Path, required=True)
    parser.add_argument("--firmware", type=Path, required=True, help="ESP-IDF build directory")
    parser.add_argument("--output", type=Path, required=True)
    parser.add_argument("--max-steps", type=int, default=1_200_000_000)
    args = parser.parse_args()
    args.output.mkdir(parents=True, exist_ok=True)
    suite = Path(__file__).resolve().parent
    report = {"checks": {}, "execution_error": None}
    session = None
    uart = bytearray()
    state, trace = {}, {}
    audio, rate, frames = b"", 0, 0
    uart1 = {}
    steps, injected, dropped = 0, 0, 0
    button_sent = False
    tx_captured = False
    started = time.monotonic()
    try:
        session = Session(args.library, suite / "circuit.json")
        caps = session.json("pn_capabilities")
        (args.output / "capabilities.json").write_text(json.dumps(caps, indent=2))
        session.load("pn_load_rom", args.rom)
        flash = json.loads((args.firmware / "flasher_args.json").read_text())["flash_files"]
        for offset, path in flash.items():
            session.load("pn_write_flash", args.firmware / path, int(offset, 0))
        session.check("pn_boot")
        session.debug(op="trace-start", nets=["GPIO4", "GPIO5", "GPIO6", "GPIO3"], capacity=4096)
        session.debug(op="uart-capture", enabled=True)
        pcm = (C.c_int16 * 2048)(*([4321, -2345] * 1024))
        with (args.output / "events.jsonl").open("w") as events:
            while steps < args.max_steps:
                budget = min(25_000, args.max_steps - steps)
                session.check("pn_run", budget)
                steps += budget
                chunk = session.bytes("pn_take_uart")
                uart.extend(chunk)
                if chunk:
                    print(chunk.decode(errors="replace"), end="", flush=True)
                if b"BUTTON_READY" in uart and not button_sent:
                    session.check("pn_set_parameter", b"button", b"pressed", b"true")
                    button_sent = True
                if b"RESULT audio_tx " in uart and not tx_captured:
                    audio, rate, frames = session.audio()
                    tx_captured = True
                if b"AUDIO_RX_READY" in uart and injected < 32768:
                    accepted = SIZE()
                    session.check("pn_push_pcm", 1, pcm, 1024, C.byref(accepted))
                    injected += accepted.value
                batch = session.json("pn_take_events")
                dropped += batch["dropped"]
                for event in batch["events"]:
                    events.write(json.dumps(event) + "\n")
                if b"SUITE_DONE" in uart:
                    break
            else:
                raise RuntimeError("firmware did not complete within the execution budget")
    except Exception as error:
        report["execution_error"] = str(error)
    finally:
        if session:
            for name, operation in [
                ("snapshot", lambda: session.json("pn_snapshot")),
                ("trace", lambda: session.debug(op="trace-read")),
                ("vcd", lambda: session.debug(op="trace-vcd")),
                ("uart1", lambda: session.debug(op="uart-read", port=1)),
                ("audio", session.audio),
                ("clock", session.clock),
            ]:
                try:
                    value = operation()
                    if name == "snapshot":
                        state = value
                    elif name == "trace":
                        trace = value
                    elif name == "vcd":
                        (args.output / "signals.vcd").write_text(value["vcd"])
                    elif name == "uart1":
                        uart1 = value
                    elif name == "audio" and not tx_captured:
                        audio, rate, frames = value
                    elif name == "clock":
                        report["cycles"], report["clock_hz"] = value
                except Exception as error:
                    report.setdefault("collection_errors", {})[name] = str(error)
            session.close()
    (args.output / "uart.log").write_bytes(uart)
    (args.output / "state.json").write_text(json.dumps(state, indent=2))
    (args.output / "trace.json").write_text(json.dumps(trace, indent=2))
    (args.output / "uart1.json").write_text(json.dumps(uart1, indent=2))
    if audio and rate and len(audio) % 2 == 0:
        with wave.open(str(args.output / "audio.wav"), "wb") as wav:
            wav.setnchannels(1)
            wav.setsampwidth(2)
            wav.setframerate(rate)
            wav.writeframes(audio)

    checks = report["checks"]
    statuses = {}
    for name, status in re.findall(rb"RESULT ([a-z0-9_]+) (PASS|FAIL)", uart):
        statuses[name.decode()] = status == b"PASS"
    for name in ("distance", "button", "pwm", "i2c_sensors", "oled", "tft", "adc",
                 "uart", "audio_tx", "audio_rx", "i2s"):
        checks["firmware." + name] = statuses.get(name, False)
    checks["firmware.completed"] = b"SUITE_DONE" in uart
    components, peripherals = state.get("components", {}), state.get("peripherals", {})
    checks["gpio.led"] = components.get("status", {}).get("on") is True
    checks["gpio.button"] = button_sent and components.get("button", {}).get("pressed") is True
    angle = components.get("servo", {}).get("angle_deg")
    checks["pwm.servo"] = isinstance(angle, (float, int)) and abs(angle - 90) <= 10
    for name, duties in (("motor_left", (.25, .5)), ("motor_right", (.75, .375))):
        motor = components.get(name, {})
        for key, direction, duty in zip(("a", "b"), ("forward", "reverse"), duties):
            actual = motor.get("duty_" + key)
            checks[f"pwm.{name}.{key}"] = (motor.get(key) == direction and
                isinstance(actual, (int, float)) and abs(actual / 65535 - duty) <= .04)
    oled = peripherals.get("oled", {})
    checks["display.oled"] = (oled.get("on") is True and
                             65535 in oled.get("pixels", []) and 0 in oled.get("pixels", []))
    tft = peripherals.get("tft", {})
    pixels = tft.get("pixels", [])
    checks["display.tft"] = tft.get("on") is True and all(v in pixels for v in (0xf800, 0x07e0, 0x001f, 0xffff))
    obs = peripherals.get("analog", {}).get("observation")
    checks["adc.observed"] = isinstance(obs, list) and len(obs) == 2 and 2040 <= obs[1] <= 2056
    tx = bytes(uart1.get("bytes", []))
    checks["uart.controller_1"] = b"\x50\x4e\x00\xa5\xff" in tx
    samples = [v[0] for v in struct.iter_unpack("<h", audio[:len(audio)//2*2])]
    checks["audio.capture"] = rate == 16000 and frames > 0 and len(samples) >= 128
    checks["audio.waveform"] = bool(samples) and max(samples) > 5000 and min(samples) < -5000
    checks["audio.input_queued"] = injected > 0
    transitions = {(v["net"], v["level"]) for v in trace.get("samples", [])}
    checks["logic.trace"] = all((pin, level) in transitions for pin in ("GPIO4", "GPIO5")
                                 for level in ("high", "low"))
    checks["logic.stable"] = state.get("unstable") is False
    report.update(steps=steps, elapsed_seconds=round(time.monotonic()-started, 3),
                  injected_frames=injected, captured_frames=frames,
                  sample_rate=rate, retained_samples=len(samples), dropped_events=dropped)
    report["passed"] = all(checks.values()) and report["execution_error"] is None and not report.get("collection_errors")
    (args.output / "report.json").write_text(json.dumps(report, indent=2) + "\n")
    print(json.dumps(report, indent=2))
    return 0 if report["passed"] else 1


if __name__ == "__main__":
    raise SystemExit(main())
