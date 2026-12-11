//! ATmega328P backend using simavr.

use crate::backend::Backend;
use crate::circuit::{Adapter,SharedBoard,VirtualBoard};
use esp_periph::i2c::I2cDevice;
use esp_soc::{BoardModel,Stop,board::SpiPins,uart::UartRoute};
use serde_json::Value;
use std::{ffi::c_void,ptr::NonNull,collections::{BTreeMap,BTreeSet},panic::{catch_unwind,AssertUnwindSafe}};

type EventFn=unsafe extern "C" fn(*mut c_void,u32,u64,u32,u32)->u32;
extern "C" {
    fn pav_create(context:*mut c_void,event:EventFn)->*mut c_void;
    fn pav_destroy(p:*mut c_void);
    fn pav_reset(p:*mut c_void);
    fn pav_cycle(p:*mut c_void)->u64;
    fn pav_pc(p:*mut c_void)->u32;
    fn pav_data_len(p:*mut c_void)->u32;
    fn pav_data(p:*mut c_void,address:u32)->u8;
    fn pav_flash_len(p:*mut c_void)->u32;
    fn pav_write(p:*mut c_void,offset:usize,data:*const u8,size:usize)->i32;
    fn pav_inputs(p:*mut c_void,mask:u32,levels:u32);
    fn pav_adc(p:*mut c_void,channel:u32,millivolts:u32);
    fn pav_uart_send(p:*mut c_void,data:*const u8,size:usize)->usize;
    fn pav_uart_baud(p:*mut c_void)->u32;
    fn pav_step(p:*mut c_void)->i32;
}

#[derive(Default)]
struct Pulse {
    rise:Option<u64>,fall:Option<u64>,period:Option<u64>,
}
struct Context {
    board:SharedBoard,
    i2c:BTreeMap<u8,Box<dyn I2cDevice>>,
    selected:Option<u8>,
    uart:Vec<u8>,
    enabled:u32,levels:u32,
    pulses:[Pulse;20],
    failed:bool,
}
impl Context {
    fn gpio(&mut self,cycle:u64,enabled:u32,levels:u32){
        let mut board=self.board.borrow_mut();
        let changed=(self.enabled^enabled)|((self.levels^levels)&enabled);
        if changed==0 {board.avr_tick(cycle);return}
        board.avr_levels(cycle,enabled,levels);
        for pin in 0..20 {
            let bit=1u32<<pin;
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
                        board.avr_pwm(cycle,pin as u8,Some((16_000_000.0/period as f64,duty)));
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
    fn event(&mut self,kind:u32,cycle:u64,a:u32,b:u32)->u32{
        if kind==0 {self.gpio(cycle,a,b);return 0}
        self.board.borrow_mut().avr_tick(cycle);
        match kind{
            1=>{
                if self.uart.len()<65536 {self.uart.push(a as u8);}
                Adapter(self.board.clone()).uart_tx(cycle,UartRoute::new(0,1<<1,Some(0),Some(b)),a as u8);0
            },
            2=>{
                let pins=SpiPins{sclk:1<<13,mosi:1<<11,miso:Some(12),cs:u64::from(b)};
                u32::from(Adapter(self.board.clone()).spi_transfer_pins(0,pins,&[a as u8],1).first().copied().unwrap_or(255))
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
            7=>{if a<6{self.board.borrow_mut().avr_adc_sample(cycle,a as u8+14,b as u16);}0},
            _=>0
        }
    }
}
unsafe extern "C" fn callback(context:*mut c_void,kind:u32,cycle:u64,a:u32,b:u32)->u32{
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
}
impl AvrBackend{
    pub(crate) fn new(board:SharedBoard)->Result<Self,String>{
        let i2c=Adapter(board.clone()).i2c_devices().into_iter()
            .filter(|(bus,_,_)|*bus==0).map(|(_,addr,d)|(addr,d)).collect();
        let mut context=Box::new(Context{board,i2c,selected:None,uart:Vec::new(),enabled:0,levels:0,
            pulses:std::array::from_fn(|_|Pulse::default()),failed:false});
        let core=NonNull::new(unsafe{pav_create((&mut *context as *mut Context).cast(),callback)})
            .ok_or("simavr could not initialize ATmega328P")?;
        let mut result=Self{core,context,breakpoints:BTreeSet::new(),watchpoints:BTreeMap::new(),last_breakpoint:None};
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
        unsafe{pav_inputs(self.ptr(),mask,levels)}
    }
    fn receive_uart(&mut self,cycle:u64){
        let baud=unsafe{pav_uart_baud(self.ptr())};
        let inputs=Adapter(self.context.board.clone()).uart_rx(cycle);
        for input in inputs{
            if input.pin==0 && baud.abs_diff(input.baud) as u64*100<=u64::from(input.baud)*3{
                unsafe{pav_uart_send(self.ptr(),input.data.as_ptr(),input.data.len());}
            }
        }
    }
}
impl Drop for AvrBackend{fn drop(&mut self){unsafe{pav_destroy(self.ptr());}}}
impl Backend for AvrBackend{
    fn load_rom(&mut self,_:&[u8])->Result<(),String>{Err("AVR targets do not use a mask ROM image".into())}
    fn write_flash(&mut self,offset:usize,data:&[u8])->Result<(),String>{
        let segments=crate::avr_firmware::segments(offset,data,self.flash_len())?;
        for(address,bytes)in segments{
            if unsafe{pav_write(self.ptr(),address,bytes.as_ptr(),bytes.len())}!=0{return Err("AVR flash write failed".into())}
        }
        Ok(())
    }
    fn flash_len(&self)->usize{unsafe{pav_flash_len(self.ptr()) as usize}}
    fn boot(&mut self){unsafe{pav_reset(self.ptr());}self.drive_inputs();}
    fn reset(&mut self,_:bool)->u32{
        unsafe{pav_reset(self.ptr());}
        self.context.selected=None;self.context.enabled=0;self.context.levels=0;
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
        for(channel,mv)in board.avr_adc_inputs()?{unsafe{pav_adc(self.ptr(),u32::from(channel),mv);}}
        Ok(())
    }
    fn take_uart(&mut self)->Vec<u8>{std::mem::take(&mut self.context.uart)}
    fn send_uart(&mut self,port:usize,data:&[u8])->usize{
        if port!=0{return 0}
        unsafe{pav_uart_send(self.ptr(),data.as_ptr(),data.len())}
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
