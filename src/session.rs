use crate::circuit::{Adapter, Circuit, SharedBoard};
use esp_soc::Stop;
use serde_json::Value;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RunState { BudgetReached, Halted, ResetRequested, Stopped(String) }

pub struct Session {
    machine: esp32s3::Machine,
    board: SharedBoard,
    booted: bool,
    rom_loaded: bool,
    flash_written: bool,
    stopped: bool,
}
impl Session {
    pub fn new(circuit: Circuit) -> Result<Self,String> {
        let board=circuit.instantiate(esp32s3::periph::CPU_HZ)?;
        let mut machine=esp32s3::machine([2,0,0,0,0,1]);
        machine.bus.board=Box::new(Adapter(board.clone()));
        machine.bus.attach_board_devices();
        machine.console.capture=true;
        Ok(Self {machine,board,booted:false,rom_loaded:false,flash_written:false,stopped:false})
    }
    pub fn load_rom(&mut self,data:&[u8])->Result<(),String>{
        if self.booted { return Err("session has already booted".into()); }
        self.machine.load_rom(data)?;
        self.rom_loaded=true;
        Ok(())
    }
    pub fn write_flash(&mut self,offset:usize,data:&[u8])->Result<(),String>{
        if self.booted { return Err("session has already booted".into()); }
        if data.is_empty() { return Err("empty flash image".into()); }
        let end=offset.checked_add(data.len()).ok_or("flash offset overflow")?;
        if end>self.machine.flash_len(){return Err("flash image exceeds capacity".into());}
        self.machine.write_flash(offset,data)?;
        self.flash_written=true;
        Ok(())
    }
    pub fn boot(&mut self)->Result<(),String>{
        if self.booted || !self.rom_loaded || !self.flash_written {return Err("boot requires ROM and flash in a new session".into());}
        self.machine.boot_rom(); self.booted=true; Ok(())
    }
    pub fn run(&mut self,budget:u64)->Result<RunState,String>{
        if !self.booted || self.stopped || budget==0 {return Err("session is not runnable or budget is zero".into());}
        let result=match self.machine.run(budget) {
            Stop::MaxInsns=>RunState::BudgetReached,
            Stop::Halted=>RunState::Halted,
            Stop::SwReset=>RunState::ResetRequested,
            other=>RunState::Stopped(format!("{other:?}")),
        };
        self.machine.drain_console();
        if result!=RunState::BudgetReached {self.stopped=true;}
        Ok(result)
    }
    pub fn configure(&mut self,id:&str,key:&str,value:Value)->Result<(),String>{
        self.board.borrow_mut().configure(id,key,value)
    }
    pub fn snapshot(&self)->Value{self.board.borrow().snapshot()}
    pub fn cycle(&self)->u64{self.machine.bus.cycles}
    pub fn take_uart(&mut self)->Vec<u8>{
        self.machine.drain_console(); std::mem::take(&mut self.machine.console.uart0)
    }
}
