# Standard component catalog

Models are selected by the `type` field in a component or peripheral model object. Digital terminals may connect to MCU pins or other component terminals through [signal nets](circuit.md#named-signal-nets). The selected [chip profile](targets.md) determines available pins and controller indices. All digital models operate on ideal signals; actuator state describes control signals rather than mechanical or electrical dynamics.

The engine exposes the machine-readable model catalog through capabilities. See [Model SDK](models.md) for discovery and custom registration.

## Digital components

| Model | Terminals | Configuration / runtime parameter | State |
| --- | --- | --- | --- |
| led | IN | — | on |
| digital-io | IO (bidirectional) | drive: low, high, high-z | drive, resolved level |
| button | OUT | pressed | pressed |
| hc-sr04 | TRIG, ECHO | distance_cm | distance_cm |
| sg90 | PWM | — | angle_deg |
| tb6612fng | STBY, AIN1, AIN2, PWMA, BIN1, BIN2, PWMB | — | channel modes, duty |
| rgb-led | R, G, B | common_anode (default false) | RGB intensities 0–255 |
| relay | IN | active_low (default false) | energized |
| active-buzzer | IN | active_low (default false) | sounding |
| passive-buzzer | IN | — | level, sampled PWM frequency and duty |
| pir | OUT | detected | detected, level |
| reed-switch | OUT | closed | closed, level |
| limit-switch | OUT | pressed | pressed, level |
| ir-obstacle | OUT | detected | detected, active-low level |
| rotary-encoder | A, B, SW | phase (0–3), pressed; step (-1 or 1) at runtime | quadrature phase and edge position |
| seven-segment | A–G, DP | common_anode | segment levels and decoded decimal digit |
| 74hc595 | SER, SRCLK, RCLK, OE_N, SRCLR_N | — | shift register, latched byte, enabled output byte |
| a4988 | STEP, DIR, ENABLE_N | — | logical step count and enable state |
| hd44780 | RS, E, D4–D7 | columns (default 16), rows (default 2) | lines, CGRAM, address, display on |

The encoder advances by one Gray-code transition per step command. Execute the guest between successive transitions. The switch output SW is active low. The shift register's output byte represents latched parallel outputs; the stepper driver counts enabled rising edges. The LCD models write-only 4-bit initialization, DDRAM/CGRAM, entry direction and display enable, with ASCII text in its snapshot. Connect the control pins according to the firmware's configured GPIOs. Active buzzer and relay are logical output indicators; passive buzzer exposes PWM observations.

## Routed peripherals

| Model | Interface | Addresses / configuration | Runtime parameters |
| --- | --- | --- | --- |
| tmp102 | I²C | 0x48–0x4B; temperature_c | temperature_c |
| max30205 | I²C | 0x48–0x4F; temperature_c | temperature_c |
| bmp180 | I²C | 0x77; temperature_c, pressure_pa | both |
| bmp280 | I²C | 0x76/0x77; raw_temperature, raw_pressure | both, 20-bit counts |
| aht20, aht21 | I²C | 0x38; temperature_c, humidity_percent | both |
| sht21, htu21d, si7021 | I²C | 0x40; temperature_c, humidity_percent | both |
| tcs34725 | I²C | 0x29; rgbc (clear, red, green, blue) | rgbc, four 16-bit counts |
| adxl345 | I²C | 0x1D/0x53; acceleration_g (three axes) | acceleration_g, -16–16 g per axis |
| pcf8574 | I²C | 0x20–0x27; inputs | inputs |
| pcf8574a | I²C | 0x38–0x3F; inputs | inputs |
| mcp23008, mcp23017 | I²C | 0x20–0x27; inputs | inputs |
| ssd1306 | I²C | 0x3C/0x3D | — |
| 24c02 | I²C | 0x50–0x57; optional initial data (≤256 bytes) | — |
| ws2812 | RMT | count (1–1024, default 8) | — |
| max7219 | SPI | single device, active-low chip select | — |
| potentiometer | ADC | position (0–1, default 0.5) | position |
| photoresistor | ADC | light (0–1, default 0.5) | light |
| uart-loopback | UART | tx, rx and baud in connection | — |

The sensor, GPIO expander, SSD1306 and WS2812 protocol implementations reuse esp32sim device models. Sensor inputs are configurable environmental readings; ADC models map normalized inputs linearly to post-attenuation 12-bit counts. The photoresistor is a normalized light source rather than a resistance or voltage-divider model. EEPROM supports sequential reads and 8-byte page writes with page wrap; writes complete immediately. MAX7219 exposes eight digit registers and display controls for one device. UART loopback queues up to 65536 bytes and reports dropped bytes. WS2812 receives decoded RMT frames in GRB wire order and publishes RGB colors.

OLED snapshots contain width, height, on, invert, version and a row-major RGB565 pixel array. GPIO expanders expose their input mask, resolved levels and driven mask. Pressure sensor snapshots include the configured physical values or raw and compensated counts as appropriate. The built-in generic register bank, SPI exchange, UART endpoint, RMT capture, ADC source and PWM monitor remain available.

## Example

```json
{
  "board": "esp32-s3",
  "components": [],
  "connections": [],
  "peripherals": [
    {
      "id": "sensor",
      "connection": {"type":"i2c","bus":0,"address":72,"sda":8,"scl":9},
      "model": {"type":"tmp102","temperature_c":22.5}
    }
  ]
}
```

Set the runtime parameter `temperature_c` to a JSON number through `pn_set_parameter`. Firmware using the TMP102 register protocol then reads the model's temperature. The complete [mixed circuit](../examples/component-catalog.json) demonstrates several transport types in one session.

## Additional hardware

| Model | Interface | Configuration / runtime parameter | Protocol |
| --- | --- | --- | --- |
| dht11 | DATA, digital net | temperature_c, humidity_percent | Timed DHT11 response, integer readings and checksum |
| dht22 | DATA, digital net | temperature_c, humidity_percent | Timed DHT22 response, signed tenths and checksum |
| ds18b20 | DQ, 1-Wire | temperature_c | Reset/presence, ROM commands, conversion and scratchpad CRC |
| mpu6050 | I²C 0x68/0x69 | acceleration_g, gyro_dps, temperature_c | Sensor registers, full-scale ranges and power control |
| st7789, ili9341 | SPI and dc_pin | dc_pin at construction | DCS commands, address window and RGB565 display RAM |
| spi-nor | SPI with MISO | capacity_bytes (power of two, 64 KiB–16 MiB) | JEDEC ID, read, write-enable, page program, sector/block/chip erase |
| sd-spi | SPI with MISO | blocks (8192–131072, multiple of 1024) | SDHC initialization, CSD/CID, single-block read/write, CRC |
| voltage-source | ADC | volts (0–3.3) | Analog voltage input to the backend ADC conversion model |

DHT and 1-Wire require a pulled-up net with the MCU terminal configured as open-drain. DS18B20 models an externally powered single device with a fixed ROM ID; conversion time follows the selected resolution. Storage is session-local; use software-controlled chip select for command streams spanning SPI transfers. NOR program and erase complete immediately. SD SPI supports single-block commands and starts with zero-filled sectors. TFT uses the backend DCS pixel model and a dedicated software-driven D/C GPIO. The ADC voltage model represents a source at a pad rather than a general electrical circuit solver.

## Robotics hardware

| Model | Interface | Runtime parameters and state |
| --- | --- | --- |
| l298n, l293d | ENA, IN1, IN2, ENB, IN3, IN4 | Two H-bridge modes and signed normalized drive |
| drv8833 | SLEEP_N, AIN1, AIN2, BIN1, BIN2 | Two bridge modes and normalized drive from input PWM |
| drv8825 | STEP, DIR, ENABLE_N, RESET_N, SLEEP_N, MODE0–2 | Enabled step edges and position in full-step units |
| 28byj-48 | IN1–IN4 (ULN2003 coil inputs) | Energized coils, half-step position and nominal shaft angle |
| wheel-encoder | A, B | step (-1 or 1), quadrature phase and edge count |
| tcrt5000-digital | OUT | reflectance and threshold (0–1), detection and comparator level |
| hall-switch | OUT | detected; active-low open-collector drive |
| qtr-analog | ADC | reflectance (0–1), inverse normalized ADC source and observations |
| as5600 | I²C 0x36 | angle_deg, magnet_detected; 12-bit raw/adjusted angle and status registers |
| pca9685 | I²C 0x40–0x6F | MODE1/MODE2, prescaler, auto-increment, individual/all-channel PWM registers and channel pulse widths |
| ina219 | I²C 0x40–0x4F | bus_voltage_v, current_a; shunt voltage, bus voltage, configuration, calibration, current and power registers |

H-bridge commands describe normalized motor drive, not measured torque or speed. A PWM input is represented by its sampled duty; combined input duties are an average approximation. DRV8825 counts logical motion in 1/32 full-step units. It does not model coil current, wake-up latency or the internal electrical indexer. The ULN2003/28BYJ-48 model interprets valid coil phase transitions; its nominal 4096 half-steps per revolution do not represent gearbox tolerances or mechanical load.

Wheel encoder motion is supplied by the host: change the step parameter by one and execute the guest between transitions. Reflectance is supplied by the host, with 0 meaning dark/weak reflection and 1 meaning bright/strong reflection; digital polarity is configurable. Use a pulled-up net for the open-collector Hall output.

AS5600 models position reads and volatile zero/range configuration; OTP programming and magnetic dynamics are outside its scope. PCA9685 exposes the 16 channel waveforms as state (frequency, duty and pulse width) rather than separate digital net terminals. The modeled oscillator is 25 MHz; external clock, alternate I²C addresses and output-enable wiring are not simulated. INA219 uses an ideal host-specified shunt/current and immediate conversions; the current and power register scale follows the guest calibration.

### Hardware references

- [Pololu QTR reflectance sensor application note](https://www.pololu.com/docs/0J13/all)
- [DRV8833 carrier](https://www.pololu.com/product/2130) and [DRV8825 carrier](https://www.pololu.com/product/2132/)
- [PCA9685 servo controller](https://learn.adafruit.com/16-channel-pwm-servo-driver)
- [AS5600 register interface](https://adafruit.github.io/Adafruit_AS5600/html/_adafruit___a_s5600_8h.html)
- [INA219 current monitor](https://www.ti.com/product/INA219)
