# Physical modeling

The optional physical object in a circuit extends the firmware simulation with coupled, lumped electromechanical models and a transient analog network. It uses the same guest clock and works with ESP32 and AVR board profiles. A circuit without this object retains the ordinary digital/peripheral execution path.

## Scheduling

The rate_hz field selects a fixed integration frequency (default 1000 Hz, supported 100–10000 Hz, divisible into the board reference clock). Physical deadlines share the digital scheduler. State evolves in virtual time, not host time. Physical calculations run at these deadlines, not on each processor instruction. Commands are sampled at the integration boundary. Encoder edges are scheduled individually across the subsequent integration interval, so their timestamps are distinct. The encoder rate must fit the selected resolution.

## Electromechanical models

| Type | Command source | State |
| --- | --- | --- |
| dc-motor | TB6612FNG, L298N, L293D, DRV8833 channel 0/1 | Shaft angle, velocity, winding current, supply current |
| servo | SG90 or PCA9685 channel 0–15 | Angle, velocity, supply current |
| stepper | A4988, DRV8825, 28BYJ-48 | Position, velocity, supply current |

DC motor dynamics use backward Euler integration of L di/dt = V - R i - Ke omega and J d omega/dt = Kt i - b omega - load. The bridge's signed duty sets the average winding voltage, brake mode applies zero winding voltage, and coast opens the winding in the lumped approximation. Torque is modeled at the shaft. Servo and stepper models use configurable speed and load limits; stepper motion also obeys an acceleration limit. These are averaged actuator models, not electromagnetic field or gear-tooth simulations.

A battery uses a linear state-of-charge open-circuit voltage curve, internal resistance and coulomb counting. Motor and other battery-connected branch currents contribute to its load. The voltage/current coupling is explicit between integration steps. Choose a smaller step or lower source impedance for rapidly changing or stiff loads. Battery and actuator IDs are distinct from component and peripheral IDs.

Each actuator names its battery and controller. DC motor fields: resistance_ohms, inductance_h, torque_constant (N m/A), back_emf_constant (V/(rad/s)), inertia_kg_m2, viscous_friction (N m s/rad), load_nm. Servo fields: speed_deg_s, stall_torque_nm, idle_current_a, stall_current_a, initial_angle_deg, load_nm. Stepper fields: steps_per_revolution, speed_deg_s, acceleration_deg_s2, holding_torque_nm, current_a, load_nm. The 28BYJ-48 command is in half-steps; use the nominal 4096 steps_per_revolution. Use measured motor parameters for a specific physical part.

The normal parameter API accepts load_nm for an actuator and base_load_a for a battery. The physical snapshot includes batteries, actuators, analog nodes, integration rate and a fault description if numerical limits are exceeded.

## Sensor feedback

| Link type | Source | Target |
| --- | --- | --- |
| encoder | Actuator | wheel-encoder; edges_per_revolution |
| angle | Actuator | AS5600 angle register (modulo one turn) |
| current | Battery or actuator | INA219 bus voltage and supply current |

Each feedback target has one owner. The standard sensor model continues to implement its normal firmware-visible interface. Physical feedback parameters cannot be overridden by manual host inputs while linked.

## Analog network

The analog object defines named nodes (reference node "0" is implicit), elements and interface bridges. All quantities use SI units. Each branch has terminals a and b; positive branch current flows from a to b.

| Element type | Parameters |
| --- | --- |
| resistor | ohms |
| capacitor | farads, initial_v (default 0) |
| inductor | henries, initial_a (default 0) |
| current-source | amps |
| voltage-source | volts, ohms (finite series resistance) |
| battery-source | battery, ohms (additional connection resistance) |
| diode | forward_v, on_ohms |

The solver uses nodal conductance equations, backward Euler companion models for capacitors and inductors, partial-pivot Gaussian elimination, and a piecewise-linear diode iteration. A weak 1 TΩ reference leakage regularizes floating nodes. The solver is bounded to 64 non-reference nodes and 256 branches. It reports a fault rather than silently accepting a nonconvergent or nonfinite solution.

gpio_drivers converts a named digital net into a high_v or zero-voltage source with specified ohms; a released/conflicted net disables the source. digital_inputs converts a node voltage into a digital-io drive using low_v/high_v hysteresis. Use a separate digital receiver net; the digital-io terminal drives the receiving MCU pin. adc_inputs attaches a node to a free ADC pin. ADC values are saturated to the AVR supply range or passed to the ESP32 voltage conversion model. ESP32 ADC streaming and scheduled encoder feedback introduce up to one integration interval of transport latency. Analog sources are idealized and do not simulate MCU pin damage, power supply resets, or protection circuitry.

## Example circuit

See [electromechanical example](../examples/physical-motor.json) for an AVR motor controller, battery, quadrature feedback, magnetic angle sensing, current measurement and an RC network coupled to a GPIO and ADC. The same JSON contract is accepted by the Rust, C and Android SDK. The Workbench preserves the physical object in circuit JSON and displays its state in the Physical monitor, and exposes runtime mechanical and battery loads through Set parameter. The Circuit tab provides digital, analog and physical schematic views for editing the same document. Analog nodes, branches and bridges can be added through typed forms and connected on the canvas. Physical controllers, loads and feedback links are editable in the Physical view. Numeric snapshot fields can be plotted against virtual time in the Plot monitor.
