use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::BTreeMap;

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
pub enum Direction { Input, Output, Bidirectional }
impl Direction { pub fn receives(self)->bool{self!=Self::Output} pub fn drives(self)->bool{self!=Self::Input} }

pub type Transition = (u64, &'static str, bool);

pub trait Component {
    fn terminals(&self) -> &'static [(&'static str, Direction)];
    fn receive(&mut self, terminal: &str, cycle: u64, level: bool, hz: u64) -> Vec<Transition>;
    fn state(&self) -> Value;
    fn receive_signal(&mut self,terminal:&str,cycle:u64,level:crate::signal::Level,hz:u64)->Vec<(u64,&'static str,crate::signal::Drive)>{
        match level.boolean(){Some(v)=>self.receive(terminal,cycle,v,hz).into_iter().map(|(t,p,b)|(t,p,b.into())).collect(),None=>{self.disconnected(terminal);Vec::new()}}
    }
    fn initial_drives(&self)->Vec<(&'static str,crate::signal::Drive)>{self.initial_outputs().into_iter().map(|(p,v)|(p,v.into())).collect()}
    fn configure_signal(&mut self,key:&str,value:Value)->Result<Vec<(&'static str,crate::signal::Drive)>,String>{Ok(self.configure(key,value)?.into_iter().map(|(p,v)|(p,v.into())).collect())}
    fn pwm(&mut self, _terminal: &str, _signal: Option<(f64, u32)>) {}
    fn disconnected(&mut self, _terminal: &str) {}
    fn initial_outputs(&self) -> Vec<(&'static str, bool)> { Vec::new() }
    fn configure(&mut self, _parameter: &str, _value: Value) -> Result<Vec<(&'static str, bool)>, String> {
        Err("unsupported parameter".into())
    }
}

type Factory = std::rc::Rc<dyn Fn(Value) -> Result<Box<dyn Component>, String>>;

#[derive(Clone)]
pub struct ComponentRegistry { factories: BTreeMap<String, Factory>, descriptors:BTreeMap<String,Value> }
impl Default for ComponentRegistry {
    fn default() -> Self {
        let mut registry = Self { factories: BTreeMap::new(), descriptors:BTreeMap::new() };
        for name in ["led", "button", "hc-sr04", "sg90", "tb6612fng"] {
            registry.register(name, |config| {
                build(serde_json::from_value(config).map_err(|e| e.to_string())?)
            }).expect("unique built-in model");
        }
        crate::models::digital::register(&mut registry);
        crate::models::robotics::register_digital(&mut registry);
        registry.register("digital-io",crate::signal::digital_io).expect("unique model");
        crate::models::sensors::register_digital(&mut registry);
        registry
    }
}
impl ComponentRegistry {
    pub fn register(&mut self, name: &str, factory: impl Fn(Value) -> Result<Box<dyn Component>, String> + 'static) -> Result<(), String> {
        if name.is_empty() || self.factories.contains_key(name) { return Err("invalid or duplicate model type".into()); }
        self.factories.insert(name.into(), std::rc::Rc::new(factory));
        Ok(())
    }
    pub fn create(&self, config: Value) -> Result<Box<dyn Component>, String> {
        let name = config.get("type").and_then(Value::as_str).ok_or("model type is required")?;
        let factory = self.factories.get(name).ok_or_else(|| format!("unknown component type {name}"))?;
        factory(config)
    }
    pub fn register_described(&mut self,name:&str,descriptor:Value,factory:impl Fn(Value)->Result<Box<dyn Component>,String>+'static)->Result<(),String>{
        if descriptor.get("name").and_then(Value::as_str)!=Some(name){return Err("descriptor name mismatch".into())}
        self.register(name,factory)?;self.descriptors.insert(name.into(),descriptor);Ok(())
    }
    pub fn descriptor(&self,name:&str)->Option<&Value>{self.descriptors.get(name)}
    pub fn names(&self) -> Vec<&str> { self.factories.keys().map(String::as_str).collect() }
}

pub fn build(config: ModelConfig) -> Result<Box<dyn Component>, String> {
    Ok(match config {
        ModelConfig::Led => Box::new(Led(false)),
        ModelConfig::Button { pressed } => Box::new(Button(pressed)),
        ModelConfig::Ultrasonic { distance_cm } => Box::new(Ultrasonic {
            distance: checked_distance(distance_cm)?, rise: None, busy_until: 0,
        }),
        ModelConfig::Servo => Box::new(Servo { rise: None, angle: None }),
        ModelConfig::MotorDriver => Box::new(MotorDriver { levels: [false; 7], duty: [None; 2] }),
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
    fn disconnected(&mut self, _: &str) { self.0 = false; }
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
    fn disconnected(&mut self, _: &str) { self.rise = None; }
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
    fn pwm(&mut self, _: &str, signal: Option<(f64, u32)>) {
        if let Some((hz, duty)) = signal {
            if hz > 0.0 {
                let us = 1e6 * f64::from(duty) / (65535.0 * hz);
                if (1000.0..=2000.0).contains(&us) { self.angle = Some((us - 1000.0) * 0.18); }
            }
        }
    }
    fn disconnected(&mut self, _: &str) { self.rise = None; }
    fn state(&self) -> Value { json!({"angle_deg":self.angle}) }
}
struct MotorDriver { levels: [bool; 7], duty: [Option<u32>; 2] }
impl Component for MotorDriver {
    fn terminals(&self) -> &'static [(&'static str, Direction)] {
        &[("STBY",Direction::Input),("AIN1",Direction::Input),("AIN2",Direction::Input),
          ("PWMA",Direction::Input),("BIN1",Direction::Input),("BIN2",Direction::Input),("PWMB",Direction::Input)]
    }
    fn receive(&mut self, pin: &str, _: u64, high: bool, _: u64) -> Vec<Transition> {
        if let Some(i) = self.terminals().iter().position(|p|p.0==pin) { self.levels[i] = high; }
        Vec::new()
    }
    fn disconnected(&mut self, pin: &str) {
        if let Some(i) = self.terminals().iter().position(|p| p.0 == pin) { self.levels[i] = false; }
    }
    fn pwm(&mut self, pin: &str, signal: Option<(f64, u32)>) {
        match pin { "PWMA" => self.duty[0] = signal.map(|s| s.1), "PWMB" => self.duty[1] = signal.map(|s| s.1), _ => {} }
    }
    fn state(&self) -> Value {
        let duty = |i: usize, a: usize| self.duty[i].unwrap_or(if self.levels[a+2] { 65535 } else { 0 });
        let channel = |a: usize, i: usize| if !self.levels[0] { "standby" }
            else if duty(i,a) == 0 || (self.levels[a] && self.levels[a+1]) { "brake" }
            else { match (self.levels[a], self.levels[a+1]) { (true,false)=>"forward",(false,true)=>"reverse",_=>"coast" } };
        json!({"a":channel(1,0),"b":channel(4,1),"duty_a":duty(0,1),"duty_b":duty(1,4)})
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
