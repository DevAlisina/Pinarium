use crate::circuit::{Circuit, SharedBoard};
use crate::backend::{Backend, Chip};
use crate::{ComponentRegistry, DeviceRegistry};
use crate::events::EventBatch;
use esp_soc::Stop;
use serde::{Serialize};
use serde_json::{json,Value};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RunState { BudgetReached, Halted, ResetRequested, Stopped(String) }

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all="kebab-case")]
pub enum SessionState { Configuring, Ready, Paused, Halted, ResetRequested, Stopped, Faulted }

pub struct Session {
    machine: Box<dyn Backend>,
    chip: Chip,
    board: SharedBoard,
    state: SessionState,
    rom_loaded: bool,
    flash_written: bool,
    component_models: Vec<String>,
    peripheral_models: Vec<String>,
}
impl Session {
    pub fn new(circuit: Circuit) -> Result<Self,String> {
        Self::new_with_registries(circuit,&ComponentRegistry::default(),&DeviceRegistry::default())
    }
    pub fn new_with_registries(circuit:Circuit,components:&ComponentRegistry,peripherals:&DeviceRegistry)->Result<Self,String>{
        let chip=Chip::parse(&circuit.board)?;
        let board=circuit.instantiate_with(chip.clock_hz(),components,peripherals)?;
        let machine=chip.create(board.clone())?;
        Ok(Self {machine,chip,board,state:SessionState::Configuring,rom_loaded:false,flash_written:false,
            component_models:components.names().into_iter().map(str::to_owned).collect(),
            peripheral_models:peripherals.names().into_iter().map(str::to_owned).collect()})
    }
    pub fn state(&self)->SessionState {self.state}
    fn set_state(&mut self,state:SessionState) {
        self.state=state; let cycle=self.cycle();
        self.board.borrow_mut().event(cycle,"state",json!({"state":state}));
    }
    fn require_configuring(&self)->Result<(),String> {
        if self.state!=SessionState::Configuring {Err("firmware loading requires a configuring session".into())} else {Ok(())}
    }
    pub fn load_rom(&mut self,data:&[u8])->Result<(),String>{
        self.require_configuring()?;
        self.rom_loaded=false;
        self.machine.load_rom(data)?;
        self.rom_loaded=true; Ok(())
    }
    pub fn write_flash(&mut self,offset:usize,data:&[u8])->Result<(),String>{
        self.require_configuring()?;
        if data.is_empty() { return Err("empty flash image".into()); }
        let end=offset.checked_add(data.len()).ok_or("flash offset overflow")?;
        if end>self.machine.flash_len(){return Err("flash image exceeds capacity".into());}
        self.machine.write_flash(offset,data)?;
        self.flash_written=true; Ok(())
    }
    pub fn boot(&mut self)->Result<(),String>{
        self.require_configuring()?;
        if !self.rom_loaded || !self.flash_written {return Err("boot requires ROM and flash".into());}
        self.machine.boot(); self.set_state(SessionState::Ready); Ok(())
    }
    pub fn pause(&mut self)->Result<(),String>{
        if self.state!=SessionState::Ready {return Err("pause requires a ready session".into());}
        self.set_state(SessionState::Paused); Ok(())
    }
    pub fn resume(&mut self)->Result<(),String>{
        if self.state!=SessionState::Paused {return Err("resume requires a paused session".into());}
        self.set_state(SessionState::Ready); Ok(())
    }
    pub fn stop(&mut self)->Result<(),String>{
        if self.state==SessionState::Configuring {return Err("session has not booted".into());}
        self.set_state(SessionState::Stopped); Ok(())
    }
    /// Reset the guest while retaining flash, external components and virtual time.
    pub fn reset(&mut self)->Result<u32,String>{
        if self.state==SessionState::Configuring || self.state==SessionState::Faulted {return Err("reset requires a booted, non-faulted session".into());}
        let cause=self.machine.reset(self.state==SessionState::ResetRequested);
        self.machine.apply_adc(&self.board.borrow())?;
        self.set_state(SessionState::Ready); Ok(cause)
    }
    pub fn run(&mut self,budget:u64)->Result<RunState,String>{
        if self.state!=SessionState::Ready || budget==0 {return Err("session is not runnable or budget is zero".into());}
        let result=match self.machine.run(budget) {
            Stop::MaxInsns=>RunState::BudgetReached,
            Stop::Halted=>RunState::Halted,
            Stop::SwReset=>RunState::ResetRequested,
            other=>RunState::Stopped(format!("{other:?}")),
        };
        self.machine.synchronize(&mut self.board.borrow_mut());
        match &result {
            RunState::BudgetReached=>{},
            RunState::Halted=>self.set_state(SessionState::Halted),
            RunState::ResetRequested=>self.set_state(SessionState::ResetRequested),
            RunState::Stopped(reason)=>{
                self.set_state(SessionState::Faulted);
                self.board.borrow_mut().event(self.cycle(),"fault",json!({"reason":reason}));
            },
        }
        Ok(result)
    }
    pub fn configure(&mut self,id:&str,key:&str,value:Value)->Result<(),String>{
        if self.state==SessionState::Faulted {return Err("session is faulted".into());}
        self.machine.synchronize(&mut self.board.borrow_mut());
        self.board.borrow_mut().configure(id,key,value)?;
        self.machine.apply_adc(&self.board.borrow())
    }
    pub fn snapshot(&self)->Value{
        let mut snapshot=self.board.borrow().snapshot();
        snapshot["cycle"]=json!(self.cycle());
        snapshot["state"]=json!(self.state);
        snapshot["board"]=json!(self.chip.name());
        snapshot
    }
    pub fn take_events(&mut self)->EventBatch { self.board.borrow_mut().take_events() }
    pub fn chip(&self)->Chip { self.chip }
    pub fn cycle(&self)->u64 { self.machine.cycle() }
    pub fn clock_hz(&self)->u64 { self.chip.clock_hz() }
    pub fn capabilities(&self)->Value {
        let mut caps=self.chip.capabilities();
        caps["abi"]=json!(1);
        caps["supported_boards"]=json!(Chip::ALL.map(Chip::name));
        caps["component_models"]=json!(self.component_models);
        caps["peripheral_models"]=json!(self.peripheral_models);
        caps["event_capacity"]=json!(1024);
        caps["flash_bytes"]=json!(self.machine.flash_len());
        caps
    }
    pub fn take_uart(&mut self)->Vec<u8>{ self.machine.take_uart() }
    pub fn send_uart(&mut self,port:usize,data:&[u8])->Result<usize,String>{
        if port>u8::MAX as usize || !self.chip.uart_ports().contains(&(port as u8)) || self.state==SessionState::Configuring || self.state==SessionState::Faulted {return Err("invalid UART port or session state".into());}
        Ok(self.machine.send_uart(port,data))
    }
    pub fn push_pcm(&mut self,port:usize,frames:&[[i16;2]])->Result<usize,String>{
        if self.state==SessionState::Faulted {return Err("session is faulted".into());}
        if port>u8::MAX as usize || !self.chip.i2s_ports().contains(&(port as u8)) {return Err("invalid I2S controller".into());}
        self.machine.push_pcm(port,frames)
    }
    pub fn audio(&self)->(&[i16],u32,u64) {
        self.machine.audio()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn every_backend_creates_and_reports_its_capabilities() {
        for chip in Chip::ALL {
            let pin=if chip==Chip::Esp32 {32} else {1};
            let circuit=json!({"board":chip.name(),"components":[],"connections":[],"peripherals":[{"id":"adc","connection":{"type":"adc","pin":pin}}]});
            let mut s=Session::new(Circuit::from_json(&circuit.to_string()).unwrap()).unwrap();
            assert_eq!(s.chip(),chip);
            assert_eq!(s.clock_hz(),chip.clock_hz());
            assert_eq!(s.capabilities()["board"],chip.name());
            assert_eq!(s.capabilities()["flash_bytes"],8<<20);
            assert_eq!(s.snapshot()["board"],chip.name());
            s.configure("adc","raw",json!(1234)).unwrap();
            assert_eq!(s.snapshot()["peripherals"]["adc"]["raw"],1234);
            assert!(s.run(1).is_err());
        }
    }
    #[test]
    fn configuration_and_invalid_lifecycle_calls() {
        let circuit=Circuit::from_json(r#"{"board":"esp32-s3","components":[],"connections":[],"peripherals":[{"id":"adc","connection":{"type":"adc","pin":1}}]}"#).unwrap();
        let mut s=Session::new(circuit).unwrap();
        assert_eq!(s.state(),SessionState::Configuring);
        assert!(s.boot().is_err()); assert!(s.run(10).is_err()); assert!(s.pause().is_err());
        s.configure("adc","raw",json!(2048)).unwrap();
        assert_eq!(s.snapshot()["peripherals"]["adc"]["raw"],2048);
        assert!(!s.take_events().events.is_empty());
        assert!(s.take_events().events.is_empty());
    }
}
