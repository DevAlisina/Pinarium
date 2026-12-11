//! AVR backend using simavr.

use crate::backend::{Backend,BackendStop as Stop,Chip};
use crate::circuit::{Adapter,SharedBoard,VirtualBoard};
use esp_periph::i2c::I2cDevice;
use esp_soc::{BoardModel,uart::UartRoute};
use serde_json::Value;
use std::{ffi::{c_void,c_char,CString},ptr::NonNull,collections::{BTreeMap,BTreeSet,VecDeque},panic::{catch_unwind,AssertUnwindSafe}};

type EventFn=unsafe extern "C" fn(*mut c_void,u32,u64,u64,u64)->u32;
extern "C" {
    fn pav_create(context:*mut c_void,event:EventFn,mcu:*const c_char,layout:u32,frequency:u32,mv:u32,adc_count:u32)->*mut c_void;
    fn pav_destroy(p:*mut c_void);
    fn pav_reset(p:*mut c_void);
    fn pav_cycle(p:*mut c_void)->u64;
    fn pav_pc(p:*mut c_void)->u32;
    fn pav_data_len(p:*mut c_void)->u32;
    fn pav_data(p:*mut c_void,address:u32)->u8;
    fn pav_flash_len(p:*mut c_void)->u32;
    fn pav_write(p:*mut c_void,offset:usize,data:*const u8,size:usize)->i32;
    fn pav_write_aux(p:*mut c_void,space:u32,offset:usize,data:*const u8,size:usize)->i32;
    fn pav_inputs(p:*mut c_void,mask_lo:u64,mask_hi:u64,levels_lo:u64,levels_hi:u64);
    fn pav_adc(p:*mut c_void,channel:u32,millivolts:u32);
    fn pav_uart_send(p:*mut c_void,port:u32,data:*const u8,size:usize)->usize;
    fn pav_uart_baud(p:*mut c_void,port:u32)->u32;
    fn pav_step(p:*mut c_void)->i32;
}

#[derive(Default)]
struct Pulse {
    rise:Option<u64>,fall:Option<u64>,period:Option<u64>,
}
struct Context {
    board:SharedBoard,
    chip:Chip,
    i2c:BTreeMap<u8,Box<dyn I2cDevice>>,
    selected:Option<u8>,
    uart:Vec<u8>,
    enabled:u128,levels:u128,
    high_enabled:u64,high_levels:u64,
    pulses:[Pulse;70],
    failed:bool,
}
impl Context {
    fn gpio(&mut self,cycle:u64,enabled:u128,levels:u128){
        let mut board=self.board.borrow_mut();
        let changed=(self.enabled^enabled)|((self.levels^levels)&enabled);
        if changed==0 {board.avr_tick(cycle);return}
        board.avr_levels(cycle,enabled,levels);
        for pin in 0..70 {
            let bit=1u128<<pin;
            if changed&bit==0 {continue}
            let pulse=&mut self.pulses[pin];
            if enabled&bit==0 {
                *pulse=Pulse::default();board.avr_pwm(cycle,pin as u8,None);continue
            }
            let high=levels&bit!=0;
            if high {
                if let (Some(rise),Some(fall))=(pulse.rise,pulse.fall) {
                    let period=cycle.saturating_sub(rise);
                    if period>0 && fall>=rise && fall<=cycle{
                        pulse.period=Some(period);
                        let duty=((fall-rise) as u128*65535/period as u128) as u32;
                        board.avr_pwm(cycle,pin as u8,Some((self.chip.clock_hz() as f64/period as f64,duty)));
                    }
                }
                pulse.rise=Some(cycle);pulse.fall=None;
            } else if pulse.rise.is_some(){pulse.fall=Some(cycle);}
        }
        self.enabled=enabled;self.levels=levels;
    }
    fn expire_pwm(&mut self,cycle:u64){
        let mut board=self.board.borrow_mut();
        for (pin,pulse) in self.pulses.iter_mut().enumerate(){
            if let (Some(rise),Some(period))=(pulse.rise,pulse.period){
                if cycle.saturating_sub(rise)>period.saturating_mul(2){
                    pulse.period=None;board.avr_pwm(cycle,pin as u8,None);
                }
            }
        }
    }
    fn event(&mut self,kind:u32,cycle:u64,a:u64,b:u64)->u32{
        if kind==8 {self.high_enabled=a;self.high_levels=b;return 0}
        if kind==0 {self.gpio(cycle,(u128::from(self.high_enabled)<<64)|u128::from(a),(u128::from(self.high_levels)<<64)|u128::from(b));return 0}
        self.board.borrow_mut().avr_tick(cycle);
        match kind{
            1=>{
                let port=(a>>8) as usize;
                if port==0 && self.uart.len()<65536 {self.uart.push(a as u8);}
                if let Some((tx,rx))=self.chip.avr_uart_pins(port){
                    Adapter(self.board.clone()).uart_tx(cycle,UartRoute::new(port,1u64<<tx,Some(rx),Some(b as u32)),a as u8);
                }0
            },
            2=>{
                u32::from(self.board.borrow_mut().avr_spi(self.chip,self.enabled & !self.levels,a as u8))
            },
            3=>{
                let address=(a>>1) as u8;
                if let Some(previous)=self.selected.take(){
                    if previous!=address {if let Some(d)=self.i2c.get_mut(&previous){d.stop();}}
                }
                let ack=self.i2c.get_mut(&address).is_some_and(|d|d.start(a&1!=0));
                if ack{self.selected=Some(address)}
                u32::from(ack)
            },
            4=>u32::from(self.selected.and_then(|addr|self.i2c.get_mut(&addr)).is_some_and(|d|d.write(b as u8))),
            5=>u32::from(self.selected.and_then(|addr|self.i2c.get_mut(&addr)).map_or(255,|d|d.read())),
            6=>{if let Some(addr)=self.selected.take(){if let Some(d)=self.i2c.get_mut(&addr){d.stop();}}0},
            7=>{if let Some(pin)=self.chip.avr_adc_pin(a as u8){self.board.borrow_mut().avr_adc_sample(cycle,pin,b as u16);}0},
            _=>0
        }
    }
}
unsafe extern "C" fn callback(context:*mut c_void,kind:u32,cycle:u64,a:u64,b:u64)->u32{
    let context=&mut *context.cast::<Context>();
    match catch_unwind(AssertUnwindSafe(||context.event(kind,cycle,a,b))){
        Ok(result)=>result,
        Err(_)=>{context.failed=true;0}
    }
}
pub(crate) struct AvrBackend{
    core:NonNull<c_void>,
    context:Box<Context>,
    breakpoints:BTreeSet<u32>,
    watchpoints:BTreeMap<u32,u32>,
    last_breakpoint:Option<u32>,
    pending_uart:[VecDeque<u8>;4],
    physical_revision:Option<u64>,
}
impl AvrBackend{
    pub(crate) fn new(chip:Chip,board:SharedBoard)->Result<Self,String>{
        let i2c=Adapter(board.clone()).i2c_devices().into_iter()
            .filter(|(bus,_,_)|*bus==0).map(|(_,addr,d)|(addr,d)).collect();
        let mut context=Box::new(Context{board,chip,i2c,selected:None,uart:Vec::new(),enabled:0,levels:0,
            high_enabled:0,high_levels:0,pulses:std::array::from_fn(|_|Pulse::default()),failed:false});
        let mcu=CString::new(chip.avr_mcu()).unwrap();
        let adc_count=if chip.avr_mega(){16}else if chip==Chip::Digispark{4}else{8};
        let core=NonNull::new(unsafe{pav_create((&mut *context as *mut Context).cast(),callback,mcu.as_ptr(),chip.avr_layout(),chip.clock_hz() as u32,chip.avr_mv(),adc_count)})
            .ok_or_else(||format!("simavr could not initialize {}",chip.avr_mcu()))?;
        let mut result=Self{core,context,breakpoints:BTreeSet::new(),watchpoints:BTreeMap::new(),last_breakpoint:None,
            pending_uart:std::array::from_fn(|_|VecDeque::new()),physical_revision:None};
        let board=result.context.board.clone();
        result.apply_adc(&board.borrow())?;
        Ok(result)
    }
    fn ptr(&self)->*mut c_void{self.core.as_ptr()}
    fn word(&self,address:u32)->Option<u32>{
        if address.checked_add(4)?>unsafe{pav_data_len(self.ptr())}{return None}
        let bytes=std::array::from_fn(|i|unsafe{pav_data(self.ptr(),address+i as u32)});
        Some(u32::from_le_bytes(bytes))
    }
    fn drive_inputs(&self){
        let(mask,levels)=self.context.board.borrow_mut().avr_inputs();
        unsafe{pav_inputs(self.ptr(),mask as u64,(mask>>64) as u64,levels as u64,(levels>>64) as u64)}
    }
    fn receive_uart(&mut self,cycle:u64){
        let ptr=self.ptr();
        for (port,pending) in self.pending_uart.iter_mut().enumerate(){
            if pending.is_empty(){continue}
            let bytes=pending.make_contiguous();
            let sent=unsafe{pav_uart_send(ptr,port as u32,bytes.as_ptr(),bytes.len())};
            pending.drain(..sent);
        }
        let chip=self.context.chip;
        let inputs=self.context.board.borrow_mut().avr_uart_rx(cycle,|pin|{
            (0..4).any(|port|self.pending_uart[port].is_empty()&&chip.avr_uart_pins(port).is_some_and(|(_,rx)|rx==pin))
        });
        for input in inputs{
            let Some(port)=(0..4).find(|&p|self.context.chip.avr_uart_pins(p).is_some_and(|(_,rx)|rx==input.pin))else{continue};
            let baud=unsafe{pav_uart_baud(ptr,port as u32)};
            if u64::from(baud.abs_diff(input.baud))*100<=u64::from(input.baud)*3{
                let sent=unsafe{pav_uart_send(ptr,port as u32,input.data.as_ptr(),input.data.len())};
                self.pending_uart[port].extend(input.data[sent..].iter().copied());
            }
        }
    }
}
impl Drop for AvrBackend{fn drop(&mut self){unsafe{pav_destroy(self.ptr());}}}
impl Backend for AvrBackend{
    fn load_rom(&mut self,_:&[u8])->Result<(),String>{Err("AVR targets do not use a mask ROM image".into())}
    fn write_flash(&mut self,offset:usize,data:&[u8])->Result<(),String>{
        let segments=crate::avr_firmware::segments(offset,data,self.flash_len(),self.context.chip.avr_eeprom())?;
        for(address,bytes)in segments{
            let result=unsafe{
                match address {
                    0x810000..=0x81ffff=>pav_write_aux(self.ptr(),1,address-0x810000,bytes.as_ptr(),bytes.len()),
                    0x820000..=0x82ffff=>pav_write_aux(self.ptr(),2,address-0x820000,bytes.as_ptr(),bytes.len()),
                    0x830000=>pav_write_aux(self.ptr(),3,0,bytes.as_ptr(),bytes.len()),
                    _=>pav_write(self.ptr(),address,bytes.as_ptr(),bytes.len())
                }
            };
            if result!=0{return Err("AVR memory image write failed".into())}
        }
        Ok(())
    }
    fn flash_len(&self)->usize{unsafe{pav_flash_len(self.ptr()) as usize}}
    fn boot(&mut self){unsafe{pav_reset(self.ptr());}self.drive_inputs();}
    fn reset(&mut self,_:bool)->u32{
        unsafe{pav_reset(self.ptr());}
        self.context.selected=None;self.context.enabled=0;self.context.levels=0;
        self.context.high_enabled=0;self.context.high_levels=0;
        for queue in &mut self.pending_uart{queue.clear();}
        self.context.pulses=std::array::from_fn(|_|Pulse::default());
        self.context.uart.clear();self.last_breakpoint=None;
        Adapter(self.context.board.clone()).guest_reset(self.cycle(),0);
        self.drive_inputs();
        for address in self.watchpoints.keys().copied().collect::<Vec<_>>(){
            if let Some(value)=self.word(address){self.watchpoints.insert(address,value);}
        }
        0
    }
    fn run(&mut self,budget:u64)->Result<Stop,String>{
        for _ in 0..budget{
            let pc=unsafe{pav_pc(self.ptr())};
            if self.breakpoints.contains(&pc) && self.last_breakpoint!=Some(pc){
                self.last_breakpoint=Some(pc);return Ok(Stop::Breakpoint(pc));
            }
            self.last_breakpoint=None;
            self.drive_inputs();self.receive_uart(self.cycle());
            let status=unsafe{pav_step(self.ptr())};
            if self.context.failed{return Err("AVR hardware model callback failed".into())}
            let revision=self.context.board.borrow().physical_revision();
            if revision!=self.physical_revision{
                self.physical_revision=revision;
                for(channel,mv) in self.context.board.borrow().physical_avr_adc(self.context.chip){unsafe{pav_adc(self.ptr(),u32::from(channel),mv);}}
            }
            let change=self.watchpoints.iter().find_map(|(&address,&old)|{
                let new=self.word(address).unwrap_or(old);
                (new!=old).then_some((address,old,new))
            });
            if let Some((address,old,new))=change{
                self.watchpoints.insert(address,new);return Ok(Stop::Watch(address,old,new));
            }
            if status<0{return Err(format!("AVR processor fault at {pc:#x}"))}
            if status>0{return Ok(Stop::Halted)}
        }
        self.context.expire_pwm(self.cycle());
        Ok(Stop::MaxInsns)
    }
    fn cycle(&self)->u64{unsafe{pav_cycle(self.ptr())}}
    fn synchronize(&self,board:&mut VirtualBoard){board.avr_tick(self.cycle());}
    fn apply_adc(&mut self,board:&VirtualBoard)->Result<(),String>{
        for(channel,mv)in board.avr_adc_inputs(self.context.chip)?{unsafe{pav_adc(self.ptr(),u32::from(channel),mv);}}
        Ok(())
    }
    fn take_uart(&mut self)->Vec<u8>{std::mem::take(&mut self.context.uart)}
    fn send_uart(&mut self,port:usize,data:&[u8])->usize{
        if self.context.chip.avr_uart_pins(port).is_none()||!self.pending_uart[port].is_empty(){return 0}
        unsafe{pav_uart_send(self.ptr(),port as u32,data.as_ptr(),data.len())}
    }
    fn push_pcm(&mut self,_:usize,_:&[[i16;2]])->Result<usize,String>{Err("AVR target has no I2S controller".into())}
    fn audio(&self)->(&[i16],u32,u64){(&[],0,0)}
    fn breakpoints(&mut self,addresses:Vec<u32>){self.breakpoints=addresses.into_iter().collect();self.last_breakpoint=None;}
    fn watchpoints(&mut self,addresses:Vec<u32>)->Result<(),String>{
        let mut watches=BTreeMap::new();
        for address in addresses{watches.insert(address,self.word(address).ok_or("AVR watch address outside data memory")?);}
        self.watchpoints=watches;Ok(())
    }
    fn registers(&self)->String{
        let mut output=format!("PC={:#06x}\n",unsafe{pav_pc(self.ptr())});
        for register in 0..32{output.push_str(&format!("R{register}={:#04x} ",unsafe{pav_data(self.ptr(),register)}));if register%8==7{output.push('\n');}}
        output
    }
    fn memory(&mut self,address:u32,words:usize)->String{
        let mut out=String::new();
        for i in 0..words{
            let Some(at)=address.checked_add((i as u32).saturating_mul(4))else{break};
            let Some(word)=self.word(at)else{break};
            out.push_str(&format!("{at:#06x}: {word:#010x}\n"));
        }
        out
    }
    fn network(&mut self,_:crate::network::Request,_:&[u8])->Result<Value,String>{Err("AVR target has no virtual radio".into())}
}
