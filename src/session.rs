use crate::circuit::{Circuit, SharedBoard};
use crate::backend::{Backend, Chip};
use crate::{ComponentRegistry, DeviceRegistry};
use crate::events::EventBatch;
use crate::backend::BackendStop as Stop;
use crate::debug::Request;
use serde::{Serialize};
use serde_json::{json,Value};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RunState { BudgetReached, Halted, ResetRequested, DebugPaused, Stopped(String) }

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
    model_catalog:Value,
    host:Option<std::rc::Rc<crate::host::Dispatcher>>,
}
impl Session {
    pub fn new(circuit: Circuit) -> Result<Self,String> {
        Self::new_with_registries(circuit,&ComponentRegistry::default(),&DeviceRegistry::default())
    }
    pub fn new_with_host(circuit:Circuit,definitions:&[crate::host::Definition],dispatch:std::rc::Rc<crate::host::Dispatcher>)->Result<Self,String>{
        let mut components=ComponentRegistry::default();let mut peripherals=DeviceRegistry::default();
        crate::host::register(definitions,&mut components,&mut peripherals,dispatch.clone())?;
        let mut session=Self::new_with_registries(circuit,&components,&peripherals)?;
        if let Some(error)=dispatch.error(){return Err(error)}
        session.host=Some(dispatch);Ok(session)
    }
    fn host_error(&self)->Option<String>{self.host.as_ref().and_then(|h|h.error())}
    fn check_host(&mut self)->Result<(),String>{if let Some(error)=self.host_error(){self.set_state(SessionState::Faulted);Err(error)}else{Ok(())}}
    pub fn new_with_registries(circuit:Circuit,components:&ComponentRegistry,peripherals:&DeviceRegistry)->Result<Self,String>{
        let mut components=components.clone();let mut peripherals=peripherals.clone();
        crate::extension::register(&circuit.models,&mut components,&mut peripherals)?;
        let chip=Chip::parse(&circuit.board)?;
        let model_catalog=crate::catalog::describe(&components,&peripherals);
        let board=circuit.instantiate_with(chip.clock_hz(),&components,&peripherals)?;
        let machine=chip.create(board.clone())?;
        Ok(Self {machine,chip,board,model_catalog,host:None,state:SessionState::Configuring,rom_loaded:false,flash_written:false,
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
        if !self.chip.is_avr() {
            let end=offset.checked_add(data.len()).ok_or("flash offset overflow")?;
            if end>self.machine.flash_len(){return Err("flash image exceeds capacity".into());}
        }
        self.machine.write_flash(offset,data)?;
        self.flash_written=true; Ok(())
    }
    pub fn boot(&mut self)->Result<(),String>{
        self.require_configuring()?;
        if !self.flash_written || (self.chip.rom_required() && !self.rom_loaded) {return Err("required firmware images have not been loaded".into());}
        self.machine.boot();self.check_host()?; self.set_state(SessionState::Ready); Ok(())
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
        self.check_host()?;self.set_state(SessionState::Ready); Ok(cause)
    }
    pub fn run(&mut self,budget:u64)->Result<RunState,String>{
        if self.state!=SessionState::Ready || budget==0 {return Err("session is not runnable or budget is zero".into());}
        let mut result=match self.machine.run(budget) {
            Ok(Stop::MaxInsns)=>RunState::BudgetReached,
            Ok(Stop::Halted)=>RunState::Halted,
            Ok(Stop::SwReset)=>RunState::ResetRequested,
            Ok(Stop::Breakpoint(pc))=>{self.board.borrow_mut().event(self.cycle(),"breakpoint",json!({"pc":pc}));RunState::DebugPaused},
            Ok(Stop::Watch(address,old,new))=>{self.board.borrow_mut().event(self.cycle(),"watchpoint",json!({"address":address,"old":old,"new":new}));RunState::DebugPaused},
            Err(error)=>RunState::Stopped(error),
            Ok(Stop::Other(reason))=>RunState::Stopped(reason),
        };
        self.machine.synchronize(&mut self.board.borrow_mut());
        if self.board.borrow().unstable(){result=RunState::Stopped("digital net failed to settle".into());}
        if let Some(error)=self.board.borrow().physical_error(){result=RunState::Stopped(error);}
        if let Some(error)=self.host_error(){result=RunState::Stopped(error);}
        match &result {
            RunState::BudgetReached=>{},
            RunState::Halted=>self.set_state(SessionState::Halted),
            RunState::DebugPaused=>self.set_state(SessionState::Paused),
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
        let result=self.board.borrow_mut().configure(id,key,value);
        self.check_host()?;result?;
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
        caps["debug"]=json!({"logic_trace":true,"breakpoints":true,"word_watchpoints":true,"registers":true,"memory_words":true,"uart_tx_capture":true,"trace_max_samples":65536});
        caps["signal_nets"]=json!(true);
        caps["physical_simulation"]=json!({"rate_hz":[100,10000],"actuators":["dc-motor","servo","stepper"],"feedback":["encoder","angle","current"],"analog":["resistor","capacitor","inductor","current-source","voltage-source","battery-source","diode"],"mixed_signal":true});
        caps["virtual_radio"]=json!({"wifi_ap":!self.chip.is_avr(),"ble_elf_hooks":!self.chip.is_avr(),"ble_full_controller":self.chip==Chip::Esp32C3});
        caps["supported_boards"]=json!(Chip::ALL.map(Chip::name));
        caps["model_catalog"]=self.model_catalog.clone();
        caps["model_catalog_version"]=json!(1);
        caps["host_models"]=json!(true);
        caps["portable_models"]=json!(["logic","i2c-registers"]);
        caps["component_models"]=json!(self.component_models);
        caps["peripheral_models"]=json!(self.peripheral_models);
        caps["event_capacity"]=json!(1024);
        caps["flash_bytes"]=json!(self.machine.flash_len());
        caps
    }
    /// Execute a debugger request on the session owner thread.
    pub fn debug(&mut self,request:Request)->Result<Value,String>{
        let ok=json!({"ok":true});
        match request {
            Request::TraceStart{nets,capacity}=>{self.board.borrow_mut().trace_start(nets,capacity)?;Ok(ok)},
            Request::TraceStop=>{self.board.borrow_mut().trace_stop();Ok(ok)},
            Request::TraceRead=>Ok(self.board.borrow().trace_read()),
            Request::TraceVcd=>Ok(json!({"vcd":self.board.borrow().trace_vcd()})),
            Request::Breakpoints{mut addresses}=>{
                if addresses.len()>256{return Err("at most 256 breakpoints".into())}
                addresses.sort_unstable();addresses.dedup();self.machine.breakpoints(addresses);Ok(ok)
            },
            Request::Watchpoints{mut addresses}=>{
                if addresses.len()>64||addresses.iter().any(|a|a%4!=0){return Err("at most 64 aligned word watchpoints".into())}
                addresses.sort_unstable();addresses.dedup();self.machine.watchpoints(addresses)?;Ok(ok)
            },
            Request::Registers=>Ok(json!({"registers":self.machine.registers()})),
            Request::Memory{address,words}=>{
                if address%4!=0||!(1..=256).contains(&words)||address.checked_add(((words-1)*4)as u32).is_none(){return Err("memory requires 1..256 aligned words".into())}
                Ok(json!({"memory":self.machine.memory(address,words)}))
            },
            Request::UartCapture{enabled}=>{self.board.borrow_mut().uart_capture(enabled);Ok(ok)},
            Request::UartRead{port}=>{if !self.chip.uart_ports().contains(&port){return Err("invalid UART controller".into())}Ok(self.board.borrow_mut().uart_read(port))}
        }
    }
    pub fn network(&mut self,request:crate::network::Request,data:&[u8])->Result<Value,String>{
        if self.state==SessionState::Faulted{return Err("session is faulted".into())}
        if matches!(&request,crate::network::Request::BleEnable{..})&&self.state!=SessionState::Configuring{return Err("enable BLE before boot".into())}
        if data.len()>32*1024*1024{return Err("firmware ELF exceeds 32 MiB".into())}
        self.machine.network(request,data)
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
            let pin=if chip.is_avr() {(0..=69).find(|&p|chip.adc_gpio(p)).unwrap()} else if chip==Chip::Esp32 {32} else {1};
            let circuit=json!({"board":chip.name(),"components":[],"connections":[],"peripherals":[{"id":"adc","connection":{"type":"adc","pin":pin}}]});
            let mut s=Session::new(Circuit::from_json(&circuit.to_string()).unwrap()).unwrap();
            assert_eq!(s.chip(),chip);
            assert_eq!(s.clock_hz(),chip.clock_hz());
            assert_eq!(s.capabilities()["board"],chip.name());
            assert_eq!(s.capabilities()["flash_bytes"],if chip.is_avr() {chip.avr_flash()} else {8<<20});
            assert_eq!(s.snapshot()["board"],chip.name());
            let raw=if chip.is_avr(){512}else{1234};
            s.configure("adc","raw",json!(raw)).unwrap();
            assert_eq!(s.snapshot()["peripherals"]["adc"]["raw"],raw);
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
