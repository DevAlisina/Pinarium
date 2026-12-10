use serde::Deserialize;
use serde_json::{json, Value};

#[derive(Debug, Clone, Deserialize)]
#[serde(tag = "type", rename_all = "kebab-case", deny_unknown_fields)]
pub enum ModelConfig {
    Led,
    Button { #[serde(default)] pressed: bool },
    #[serde(rename = "hc-sr04")]
    Ultrasonic { distance_cm: f64 },
    #[serde(rename = "sg90")]
    Servo,
    #[serde(rename = "tb6612fng")]
    MotorDriver,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Direction { Input, Output }

pub type Transition = (u64, &'static str, bool);

pub trait Component {
    fn terminals(&self) -> &'static [(&'static str, Direction)];
    fn receive(&mut self, terminal: &str, cycle: u64, level: bool, hz: u64) -> Vec<Transition>;
    fn state(&self) -> Value;
    fn initial_outputs(&self) -> Vec<(&'static str, bool)> { Vec::new() }
    fn configure(&mut self, _parameter: &str, _value: Value) -> Result<Vec<(&'static str, bool)>, String> {
        Err("unsupported parameter".into())
    }
}

pub fn build(config: ModelConfig) -> Result<Box<dyn Component>, String> {
    Ok(match config {
        ModelConfig::Led => Box::new(Led(false)),
        ModelConfig::Button { pressed } => Box::new(Button(pressed)),
        ModelConfig::Ultrasonic { distance_cm } => Box::new(Ultrasonic {
            distance: checked_distance(distance_cm)?, rise: None, busy_until: 0,
        }),
        ModelConfig::Servo => Box::new(Servo { rise: None, angle: None }),
        ModelConfig::MotorDriver => Box::new(MotorDriver([false; 7])),
    })
}

fn checked_distance(value: f64) -> Result<f64, String> {
    if value.is_finite() && (2.0..=400.0).contains(&value) { Ok(value) }
    else { Err("distance_cm must be between 2 and 400".into()) }
}
fn cycles(hz: u64, us: f64) -> u64 { (hz as f64 * us / 1_000_000.0).round() as u64 }

struct Led(bool);
impl Component for Led {
    fn terminals(&self) -> &'static [(&'static str, Direction)] { &[("IN", Direction::Input)] }
    fn receive(&mut self, _: &str, _: u64, level: bool, _: u64) -> Vec<Transition> {
        self.0 = level; Vec::new()
    }
    fn state(&self) -> Value { json!({"on":self.0}) }
}
struct Button(bool);
impl Component for Button {
    fn terminals(&self) -> &'static [(&'static str, Direction)] { &[("OUT", Direction::Output)] }
    fn receive(&mut self, _: &str, _: u64, _: bool, _: u64) -> Vec<Transition> { Vec::new() }
    fn initial_outputs(&self) -> Vec<(&'static str, bool)> { vec![("OUT", self.0)] }
    fn state(&self) -> Value { json!({"pressed":self.0}) }
    fn configure(&mut self, p: &str, v: Value) -> Result<Vec<(&'static str, bool)>, String> {
        if p != "pressed" { return Err("unknown button parameter".into()); }
        self.0 = v.as_bool().ok_or("pressed must be a boolean")?;
        Ok(self.initial_outputs())
    }
}

struct Ultrasonic { distance: f64, rise: Option<u64>, busy_until: u64 }
impl Component for Ultrasonic {
    fn terminals(&self) -> &'static [(&'static str, Direction)] {
        &[("TRIG", Direction::Input), ("ECHO", Direction::Output)]
    }
    fn initial_outputs(&self) -> Vec<(&'static str, bool)> { vec![("ECHO", false)] }
    fn receive(&mut self, _: &str, t: u64, high: bool, hz: u64) -> Vec<Transition> {
        if high { self.rise = Some(t); return Vec::new(); }
        let Some(start) = self.rise.take() else { return Vec::new() };
        if t < self.busy_until || t.saturating_sub(start) < cycles(hz, 10.0) { return Vec::new(); }
        let on = t.saturating_add(cycles(hz, 200.0));
        let off = on.saturating_add(cycles(hz, self.distance * 2.0 / 0.0343));
        self.busy_until = t.saturating_add(cycles(hz, 60_000.0)).max(off);
        vec![(on, "ECHO", true), (off, "ECHO", false)]
    }
    fn state(&self) -> Value { json!({"distance_cm": self.distance}) }
    fn configure(&mut self, p: &str, v: Value) -> Result<Vec<(&'static str, bool)>, String> {
        if p != "distance_cm" { return Err("unknown ultrasonic parameter".into()); }
        self.distance = checked_distance(v.as_f64().ok_or("distance_cm must be numeric")?)?;
        Ok(Vec::new())
    }
}
struct Servo { rise: Option<u64>, angle: Option<f64> }
impl Component for Servo {
    fn terminals(&self) -> &'static [(&'static str, Direction)] { &[("PWM", Direction::Input)] }
    fn receive(&mut self, _: &str, t: u64, high: bool, hz: u64) -> Vec<Transition> {
        if high { self.rise = Some(t); }
        else if let Some(rise) = self.rise.take() {
            let us = t.saturating_sub(rise) as f64 * 1e6 / hz as f64;
            if (1000.0..=2000.0).contains(&us) { self.angle = Some((us - 1000.0) * 0.18); }
        }
        Vec::new()
    }
    fn state(&self) -> Value { json!({"angle_deg":self.angle}) }
}
struct MotorDriver([bool; 7]);
impl Component for MotorDriver {
    fn terminals(&self) -> &'static [(&'static str, Direction)] {
        &[("STBY",Direction::Input),("AIN1",Direction::Input),("AIN2",Direction::Input),
          ("PWMA",Direction::Input),("BIN1",Direction::Input),("BIN2",Direction::Input),("PWMB",Direction::Input)]
    }
    fn receive(&mut self, pin: &str, _: u64, high: bool, _: u64) -> Vec<Transition> {
        if let Some(i) = self.terminals().iter().position(|p|p.0==pin) { self.0[i] = high; }
        Vec::new()
    }
    fn state(&self) -> Value {
        let channel = |a: usize| if !self.0[0] { "standby" }
            else if !self.0[a+2] || (self.0[a] && self.0[a+1]) { "brake" }
            else { match (self.0[a], self.0[a+1]) { (true,false)=>"forward",(false,true)=>"reverse",_=>"coast" } };
        json!({"a":channel(1),"b":channel(4)})
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn ultrasonic_echo_has_expected_duration() {
        let mut model = build(ModelConfig::Ultrasonic { distance_cm: 50.0 }).unwrap();
        model.receive("TRIG",0,true,1_000_000);
        let edges = model.receive("TRIG",10,false,1_000_000);
        assert_eq!(edges, vec![(210,"ECHO",true),(3125,"ECHO",false)]);
        model.receive("TRIG",20,true,1_000_000);
        assert!(model.receive("TRIG",30,false,1_000_000).is_empty());
    }
    #[test]
    fn short_trigger_is_ignored() {
        let mut model = build(ModelConfig::Ultrasonic { distance_cm: 50.0 }).unwrap();
        model.receive("TRIG",0,true,1_000_000);
        assert!(model.receive("TRIG",9,false,1_000_000).is_empty());
    }
    #[test]
    fn servo_decodes_nominal_pulse() {
        let mut model = build(ModelConfig::Servo).unwrap();
        model.receive("PWM",0,true,1_000_000);
        model.receive("PWM",1500,false,1_000_000);
        assert_eq!(model.state(),json!({"angle_deg":90.0}));
    }
}
