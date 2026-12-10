use std::{cell::RefCell, collections::{BTreeMap, BTreeSet}, rc::Rc};
use serde::Deserialize;
use serde_json::{json, Value};
use esp_soc::{board::BoardEdge, BoardModel, pins::PinRoutes};
use crate::components::{self, Component, Direction, ModelConfig};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Circuit {
    pub board: String,
    pub components: Vec<InstanceConfig>,
    pub connections: Vec<[String; 2]>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct InstanceConfig {
    pub id: String,
    pub model: ModelConfig,
}

struct Instance {
    model: Box<dyn Component>,
    pins: BTreeMap<String, u8>,
}

pub(crate) type SharedBoard = Rc<RefCell<VirtualBoard>>;
pub(crate) struct VirtualBoard {
    hz: u64,
    now: u64,
    devices: BTreeMap<String, Instance>,
    observed: BTreeMap<u8, Option<bool>>,
    driven: BTreeMap<u8, bool>,
    pending: BTreeMap<u64, Vec<(u8, bool)>>,
    ready: Vec<BoardEdge>,
}

fn gpio(endpoint: &str) -> Option<u8> {
    let pin = endpoint.strip_prefix("esp32.GPIO")?.parse::<u8>().ok()?;
    // ESP32-S3 omits GPIO22 through GPIO25.
    (pin <= 48 && !(22..=25).contains(&pin)).then_some(pin)
}

impl Circuit {
    pub fn from_json(source: &str) -> Result<Self, String> {
        serde_json::from_str(source).map_err(|e| e.to_string())
    }
    pub(crate) fn instantiate(self, hz: u64) -> Result<SharedBoard, String> {
        if self.board != "esp32-s3" { return Err("unsupported board".into()); }
        let mut devices = BTreeMap::new();
        for spec in self.components {
            if spec.id.is_empty() || spec.id.contains('.') || spec.id == "esp32" {
                return Err("invalid component id".into());
            }
            if devices.insert(spec.id.clone(), Instance {
                model: components::build(spec.model)?, pins: BTreeMap::new(),
            }).is_some() { return Err(format!("duplicate id {}",spec.id)); }
        }
        let mut driven_pins = BTreeSet::new();
        let mut observed = BTreeMap::new();
        for pair in self.connections {
            let (pin, terminal) = if let Some(p) = gpio(&pair[0]) { (p,&pair[1]) }
                else if let Some(p) = gpio(&pair[1]) { (p,&pair[0]) }
                else { return Err("connection must contain a valid ESP32-S3 GPIO".into()); };
            let (id, name) = terminal.split_once('.').ok_or("invalid terminal")?;
            let instance = devices.get_mut(id).ok_or_else(||format!("unknown component {id}"))?;
            let direction = instance.model.terminals().iter().find(|p|p.0==name)
                .map(|p|p.1).ok_or_else(||format!("unknown terminal {terminal}"))?;
            if instance.pins.insert(name.into(),pin).is_some() { return Err(format!("duplicate connection {terminal}")); }
            match direction {
                Direction::Input => { observed.insert(pin,None); }
                Direction::Output => if !driven_pins.insert(pin) { return Err(format!("multiple drivers on GPIO{pin}")); },
            }
        }
        let mut driven = BTreeMap::new();
        for (id, d) in &devices {
            for (terminal, _) in d.model.terminals() {
                if !d.pins.contains_key(*terminal) { return Err(format!("unconnected terminal {id}.{terminal}")); }
            }
            for (terminal, value) in d.model.initial_outputs() {
                driven.insert(d.pins[terminal],value);
            }
        }
        if driven_pins.iter().any(|p|observed.contains_key(p)) {
            return Err("GPIO cannot be both a component input and output in this circuit model".into());
        }
        Ok(Rc::new(RefCell::new(VirtualBoard { hz, now:0, devices, observed, driven, pending:BTreeMap::new(), ready:Vec::new() })))
    }
}

impl VirtualBoard {
    fn advance(&mut self, cycle: u64) {
        if cycle < self.now { return; }
        while let Some((&at,_)) = self.pending.first_key_value() {
            if at > cycle { break; }
            for (pin, level) in self.pending.remove(&at).unwrap() {
                if self.driven.insert(pin, level) != Some(level) {
                    self.ready.push(BoardEdge { cycle: at, pin, level });
                }
            }
        }
        self.now=cycle;
    }

    fn observe(&mut self, cycle: u64, pin: u8, level: Option<bool>) {
        self.advance(cycle);
        let Some(previous) = self.observed.get_mut(&pin) else { return };
        if *previous == level { return; }
        *previous = level;
        let Some(level) = level else { return };
        for d in self.devices.values_mut() {
            let terminals = d.model.terminals();
            for (name, dir) in terminals {
                if *dir != Direction::Input || d.pins.get(*name) != Some(&pin) { continue; }
                for (at, output, value) in d.model.receive(name, cycle, level, self.hz) {
                    if let Some(&target) = d.pins.get(output) {
                        self.pending.entry(at.max(cycle)).or_default().push((target,value));
                    }
                }
            }
        }
        self.advance(cycle);
    }

    pub(crate) fn configure(&mut self,id:&str,key:&str,value:Value)->Result<(),String>{
        let instance=self.devices.get_mut(id).ok_or("unknown component")?;
        for (terminal,level) in instance.model.configure(key,value)? {
            let pin=instance.pins[terminal];
            if self.driven.insert(pin,level)!=Some(level) {
                self.ready.push(BoardEdge {cycle:self.now,pin,level});
            }
        }
        Ok(())
    }

    pub(crate) fn snapshot(&self)->Value {
        let states:BTreeMap<_,_>=self.devices.iter().map(|(id,d)|(id,d.model.state())).collect();
        json!({"cycle":self.now,"components":states})
    }
}

pub(crate) struct Adapter(pub SharedBoard);
impl BoardModel for Adapter {
    fn name(&self) -> &'static str { "pinarium" }
    fn uses_gpio_waveform(&self) -> bool { true }
    fn uses_gpio_edges(&self) -> bool { true }
    fn gpio_waveform_at(&mut self, cycle:u64,routes:&PinRoutes<'_>) {
        let mut board=self.0.borrow_mut();
        let pins:Vec<_>=board.observed.keys().copied().collect();
        for pin in pins { board.observe(cycle,pin,routes.software_output(pin)); }
    }
    fn input_levels(&self)->Vec<(u8,bool)> { self.0.borrow().driven.iter().map(|(&p,&v)|(p,v)).collect() }
    fn next_deadline(&self)->Option<u64> {
        let b=self.0.borrow(); b.pending.first_key_value().map(|(&t,_)|t)
    }
    fn advance_to(&mut self,cycle:u64) { self.0.borrow_mut().advance(cycle); }
    fn take_edges(&mut self)->Vec<BoardEdge> { std::mem::take(&mut self.0.borrow_mut().ready) }
}

#[cfg(test)]
mod tests {
    use super::*;
    const CIRCUIT:&str=r#"{"board":"esp32-s3","components":[{"id":"sensor","model":{"type":"hc-sr04","distance_cm":50}}],"connections":[["esp32.GPIO4","sensor.TRIG"],["sensor.ECHO","esp32.GPIO5"]]}"#;
    #[test]
    fn scheduled_input_returns_to_connected_pin() {
        let state=Circuit::from_json(CIRCUIT).unwrap().instantiate(1_000_000).unwrap();
        state.borrow_mut().observe(0,4,Some(true));
        state.borrow_mut().observe(10,4,Some(false));
        let mut a=Adapter(state);
        assert_eq!(a.next_deadline(),Some(210));
        a.advance_to(209); assert!(a.take_edges().is_empty());
        a.advance_to(210); assert_eq!(a.take_edges(),vec![BoardEdge{cycle:210,pin:5,level:true}]);
        a.advance_to(3125); assert_eq!(a.take_edges(),vec![BoardEdge{cycle:3125,pin:5,level:false}]);
    }
    #[test]
    fn rejects_duplicate_driver_and_invalid_pin() {
        let bad=CIRCUIT.replace("GPIO4","GPIO23");
        assert!(Circuit::from_json(&bad).unwrap().instantiate(1_000_000).is_err());
        let bad=r#"{"board":"esp32-s3","components":[{"id":"a","model":{"type":"button"}},{"id":"b","model":{"type":"button"}}],"connections":[["esp32.GPIO5","a.OUT"],["esp32.GPIO5","b.OUT"]]}"#;
        assert!(Circuit::from_json(bad).unwrap().instantiate(1_000_000).is_err());
    }
}
