use crate::circuit::{Adapter, Circuit, SharedBoard};
use crate::{ComponentRegistry, DeviceRegistry};
use crate::events::EventBatch;
use esp_soc::{Stop,SocBus};
use serde::{Serialize};
use serde_json::{json,Value};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RunState { BudgetReached, Halted, ResetRequested, Stopped(String) }

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all="kebab-case")]
pub enum SessionState { Configuring, Ready, Paused, Halted, ResetRequested, Stopped, Faulted }

pub struct Session {
    machine: esp32s3::Machine,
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
        let board=circuit.instantiate_with(esp32s3::periph::CPU_HZ,components,peripherals)?;
        let mut machine=esp32s3::machine([2,0,0,0,0,1]);
        machine.bus.board=Box::new(Adapter(board.clone()));
        machine.bus.attach_board_devices();
        board.borrow().apply_adc(&mut machine.bus)?;
        machine.console.capture=true;
        Ok(Self {machine,board,state:SessionState::Configuring,rom_loaded:false,flash_written:false,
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
        self.machine.boot_rom(); self.set_state(SessionState::Ready); Ok(())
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
        if self.state!=SessionState::ResetRequested {self.machine.bus.request_reset(esp_periph::RST_SW_SYS);}
        let cause=self.machine.reboot();
        self.board.borrow().apply_adc(&mut self.machine.bus)?;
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
        self.machine.drain_console();
        self.board.borrow_mut().synchronize(&self.machine.bus,self.cycle());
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
        self.board.borrow_mut().synchronize(&self.machine.bus,self.cycle());
        self.board.borrow_mut().configure(id,key,value)?;
        self.board.borrow().apply_adc(&mut self.machine.bus)
    }
    pub fn snapshot(&self)->Value{
        let mut snapshot=self.board.borrow().snapshot();
        snapshot["cycle"]=json!(self.cycle());
        snapshot["state"]=json!(self.state);
        snapshot
    }
    pub fn take_events(&mut self)->EventBatch { self.board.borrow_mut().take_events() }
    pub fn cycle(&self)->u64{self.machine.bus.cycles}
    pub fn clock_hz(&self)->u64{esp32s3::periph::CPU_HZ}
    pub fn capabilities(&self)->Value {
        json!({
            "abi":1,"board":"esp32-s3","clock_hz":self.clock_hz(),
            "gpio_pins":(0u8..=48).filter(|p| !(22..=25).contains(p)).collect::<Vec<_>>(),
            "adc_pins":(1u8..=20).collect::<Vec<_>>(),
            "i2c_buses":[0,1],"spi_hosts":[2,3],"uart_ports":[0,1,2],"i2s_ports":[0,1],
            "component_models":self.component_models,"peripheral_models":self.peripheral_models,
            "pwm":"sampled-frequency-duty","rmt":"decoded-transmit-bits",
            "event_capacity":1024,"flash_bytes":self.machine.flash_len()
        })
    }
    pub fn take_uart(&mut self)->Vec<u8>{
        self.machine.drain_console(); std::mem::take(&mut self.machine.console.uart0)
    }
    pub fn send_uart(&mut self,port:usize,data:&[u8])->Result<usize,String>{
        if port>2 || self.state==SessionState::Configuring || self.state==SessionState::Faulted {return Err("invalid UART port or session state".into());}
        let n=data.len().min(self.machine.bus.uart_input_room(port));
        self.machine.bus.uart_input(port,&data[..n]); Ok(n)
    }
    pub fn push_pcm(&mut self,port:usize,frames:&[[i16;2]])->Result<usize,String>{
        if self.state==SessionState::Faulted {return Err("session is faulted".into());}
        let input=self.machine.bus.i2s_input(port).ok_or("invalid I2S controller")?;
        Ok(input.push(frames))
    }
    pub fn audio(&self)->(&[i16],u32,u64) {
        let (samples,rate)=self.machine.bus.audio();
        (samples,rate,self.machine.bus.audio_frames())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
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
