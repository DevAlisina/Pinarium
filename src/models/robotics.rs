//! Digital robotics components and routed robotics peripherals.
use crate::{ComponentRegistry, DeviceRegistry};
use crate::components::{Component,Direction,Transition};
use crate::signal::Drive;
use crate::transport::{Connection,PeripheralModel};
use serde::Deserialize;
use serde_json::{json,Value};

use Direction::{Input,Output};

pub(crate) fn register_digital(r:&mut ComponentRegistry){
    for name in ["l298n","l293d","drv8833","drv8825","28byj-48","wheel-encoder","tcrt5000-digital","hall-switch"]{
        r.register(name,digital).expect("unique robotics component");
    }
}
pub(crate) fn register_peripheral(r:&mut DeviceRegistry){
    for name in ["qtr-analog","as5600","pca9685","ina219"]{
        r.register(name,peripheral).expect("unique robotics peripheral");
    }
}
fn decode<T:serde::de::DeserializeOwned>(v:Value)->Result<T,String>{serde_json::from_value(v).map_err(|e|e.to_string())}
fn number(v:Value,lo:f64,hi:f64)->Result<f64,String>{
    v.as_f64().filter(|n|n.is_finite()&&*n>=lo&&*n<=hi).ok_or_else(||format!("expected number in {lo}..={hi}"))
}
fn boolean(v:Value)->Result<bool,String>{v.as_bool().ok_or_else(||"expected boolean".into())}
fn midpoint()->f64{0.5}
fn magnet()->bool{true}
fn shunt()->f64{0.1}
fn voltage()->f64{5.0}
#[derive(Deserialize)]
#[serde(tag="type",rename_all="kebab-case",deny_unknown_fields)]
enum DigitalConfig{
    L298n,L293d,Drv8833,Drv8825,
    #[serde(rename="28byj-48")] Byj48,
    WheelEncoder{#[serde(default)] phase:u8},
    Tcrt5000Digital{#[serde(default="midpoint")] reflectance:f64,#[serde(default="midpoint")] threshold:f64,#[serde(default)] active_high:bool},
    HallSwitch{#[serde(default)] detected:bool},
}
fn digital(v:Value)->Result<Box<dyn Component>,String>{
    Ok(match decode(v)?{
        DigitalConfig::L298n|DigitalConfig::L293d=>Box::new(Bridge::new(false)),
        DigitalConfig::Drv8833=>Box::new(Bridge::new(true)),
        DigitalConfig::Drv8825=>Box::new(StepDir::default()),
        DigitalConfig::Byj48=>Box::new(Unipolar::default()),
        DigitalConfig::WheelEncoder{phase} if phase<4=>Box::new(Encoder{phase,count:0}),
        DigitalConfig::WheelEncoder{..}=>return Err("phase must be 0..3".into()),
        DigitalConfig::Tcrt5000Digital{reflectance,threshold,active_high}=>Box::new(Line{reflectance:number(json!(reflectance),0.,1.)?,threshold:number(json!(threshold),0.,1.)?,active_high}),
        DigitalConfig::HallSwitch{detected}=>Box::new(Hall(detected)),
    })
}

struct Bridge{direct:bool,levels:[bool;6],pwm:[Option<u32>;6]}
impl Bridge{
    fn new(direct:bool)->Self{Self{direct,levels:[false;6],pwm:[None;6]}}
    fn duty(&self,i:usize)->u32{self.pwm[i].unwrap_or(if self.levels[i]{65535}else{0}).min(65535)}
    fn channel(&self,i:usize)->Value{
        let (first,second,enable)=if self.direct{(1+i*2,2+i*2,0)}else{(i*3+1,i*3+2,i*3)};
        let a=self.duty(first);let b=self.duty(second);
        let en=if self.direct{if self.levels[0]{65535}else{0}}else{self.duty(enable)};
        let drive=((i64::from(a)-i64::from(b))*i64::from(en)/65535) as i32;
        let mode=if en==0{if self.direct{"sleep"}else{"coast"}}else if drive>0{"forward"}else if drive<0{"reverse"}else if self.direct&&a==0{"coast"}else{"brake"};
        json!({"mode":mode,"signed_duty":drive,"duty":drive.unsigned_abs(),"input_duty":[a,b],"enable_duty":en})
    }
}
impl Component for Bridge{
    fn terminals(&self)->&'static [(&'static str,Direction)]{
        if self.direct{&[("SLEEP_N",Input),("AIN1",Input),("AIN2",Input),("BIN1",Input),("BIN2",Input)]}
        else{&[("ENA",Input),("IN1",Input),("IN2",Input),("ENB",Input),("IN3",Input),("IN4",Input)]}
    }
    fn receive(&mut self,p:&str,_:u64,v:bool,_:u64)->Vec<Transition>{
        if let Some(i)=self.terminals().iter().position(|t|t.0==p){self.levels[i]=v;}Vec::new()
    }
    fn disconnected(&mut self,p:&str){if let Some(i)=self.terminals().iter().position(|t|t.0==p){self.levels[i]=false;self.pwm[i]=None;}}
    fn pwm(&mut self,p:&str,s:Option<(f64,u32)>){if let Some(i)=self.terminals().iter().position(|t|t.0==p){self.pwm[i]=s.map(|(_,d)|d);}}
    fn state(&self)->Value{let a=self.channel(0);let b=self.channel(1);json!({"a":a["mode"],"b":b["mode"],"duty_a":a["duty"],"duty_b":b["duty"],"channels":[a,b]})}
}
#[derive(Default)]
struct StepDir{pins:[bool;8],position:i64,steps:i64}
impl StepDir{
    fn divisor(&self)->i64{[1,2,4,8,16,32,32,32][usize::from(self.pins[5])+2*usize::from(self.pins[6])+4*usize::from(self.pins[7])]}
    fn enabled(&self)->bool{!self.pins[2]&&self.pins[3]&&self.pins[4]}
}
impl Component for StepDir{
    fn terminals(&self)->&'static [(&'static str,Direction)]{&[("STEP",Input),("DIR",Input),("ENABLE_N",Input),("RESET_N",Input),("SLEEP_N",Input),("MODE0",Input),("MODE1",Input),("MODE2",Input)]}
    fn receive(&mut self,p:&str,_:u64,v:bool,_:u64)->Vec<Transition>{
        if let Some(i)=self.terminals().iter().position(|t|t.0==p){
            if i==0&&v&&!self.pins[0]&&self.enabled(){
                let direction=if self.pins[1]{1}else{-1};
                self.steps=self.steps.saturating_add(direction);
                self.position=self.position.saturating_add(direction*32/self.divisor());
            }
            self.pins[i]=v;
        }Vec::new()
    }
    fn disconnected(&mut self,p:&str){if let Some(i)=self.terminals().iter().position(|t|t.0==p){self.pins[i]=false;}}
    fn state(&self)->Value{json!({"enabled":self.enabled(),"direction":self.pins[1],"steps":self.steps,"microstep_divisor":self.divisor(),"position_full_steps":self.position as f64/32.0})}
}
#[derive(Default)]
struct Unipolar{coils:u8,phase:Option<usize>,position:i64,invalid:u64}
impl Unipolar{
    fn update(&mut self){
        const SEQUENCE:[u8;8]=[1,3,2,6,4,12,8,9];
        if self.coils==0{return}
        let Some(next)=SEQUENCE.iter().position(|&x|x==self.coils)else{return};
        if let Some(prev)=self.phase{
            let delta=(next+8-prev)%8;
            match delta{0=>{},1|2=>self.position=self.position.saturating_add(delta as i64),6|7=>self.position=self.position.saturating_sub((8-delta) as i64),_=>{self.invalid=self.invalid.saturating_add(1);}}
        }
        self.phase=Some(next);
    }
}
impl Component for Unipolar{
    fn terminals(&self)->&'static [(&'static str,Direction)]{&[("IN1",Input),("IN2",Input),("IN3",Input),("IN4",Input)]}
    fn receive(&mut self,p:&str,_:u64,v:bool,_:u64)->Vec<Transition>{
        if let Some(i)=self.terminals().iter().position(|t|t.0==p){let bit=1<<i;if v{self.coils|=bit}else{self.coils&=!bit}self.update();}Vec::new()
    }
    fn disconnected(&mut self,p:&str){self.receive(p,0,false,1);}
    fn state(&self)->Value{json!({"coils":self.coils,"energized":self.coils!=0,"half_steps":self.position,"nominal_angle_deg":self.position as f64*360.0/4096.0,"invalid_transitions":self.invalid})}
}
struct Encoder{phase:u8,count:i64}
impl Component for Encoder{
    fn terminals(&self)->&'static [(&'static str,Direction)]{&[("A",Output),("B",Output)]}
    fn receive(&mut self,_:&str,_:u64,_:bool,_:u64)->Vec<Transition>{Vec::new()}
    fn initial_outputs(&self)->Vec<(&'static str,bool)>{let bits=[0,1,3,2][self.phase as usize];vec![("A",bits&2!=0),("B",bits&1!=0)]}
    fn configure(&mut self,k:&str,v:Value)->Result<Vec<(&'static str,bool)>,String>{
        match k{
            "step"=>{let d=v.as_i64().filter(|&d|d==1||d== -1).ok_or("step must be -1 or 1")?;
                self.phase=(i64::from(self.phase)+d).rem_euclid(4) as u8;self.count=self.count.saturating_add(d);}
            _=>return Err("unknown encoder parameter".into())
        }Ok(self.initial_outputs())
    }
    fn state(&self)->Value{json!({"phase":self.phase,"position_edges":self.count})}
}
struct Line{reflectance:f64,threshold:f64,active_high:bool}
impl Component for Line{
    fn terminals(&self)->&'static [(&'static str,Direction)]{&[("OUT",Output)]}
    fn receive(&mut self,_:&str,_:u64,_:bool,_:u64)->Vec<Transition>{Vec::new()}
    fn initial_outputs(&self)->Vec<(&'static str,bool)>{vec![("OUT",(self.reflectance>=self.threshold)==self.active_high)]}
    fn configure(&mut self,k:&str,v:Value)->Result<Vec<(&'static str,bool)>,String>{
        match k{"reflectance"=>self.reflectance=number(v,0.,1.)?,"threshold"=>self.threshold=number(v,0.,1.)?,_=>return Err("unknown reflectance parameter".into())}Ok(self.initial_outputs())
    }
    fn state(&self)->Value{json!({"reflectance":self.reflectance,"threshold":self.threshold,"detected":self.reflectance>=self.threshold,"level":self.initial_outputs()[0].1})}
}
struct Hall(bool);
impl Component for Hall{
    fn terminals(&self)->&'static [(&'static str,Direction)]{&[("OUT",Output)]}
    fn receive(&mut self,_:&str,_:u64,_:bool,_:u64)->Vec<Transition>{Vec::new()}
    fn initial_drives(&self)->Vec<(&'static str,Drive)>{vec![("OUT",if self.0{Drive::Low}else{Drive::HighZ})]}
    fn configure_signal(&mut self,k:&str,v:Value)->Result<Vec<(&'static str,Drive)>,String>{
        if k!="detected"{return Err("unknown hall parameter".into())}self.0=boolean(v)?;Ok(self.initial_drives())
    }
    fn state(&self)->Value{json!({"detected":self.0,"drive":if self.0{"low"}else{"high-z"}})}
}

#[derive(Deserialize)]
#[serde(tag="type",rename_all="kebab-case",deny_unknown_fields)]
enum PeripheralConfig{
    QtrAnalog{#[serde(default="midpoint")] reflectance:f64},
    As5600{#[serde(default)] angle_deg:f64,#[serde(default="magnet")] magnet_detected:bool},
    Pca9685,
    Ina219{#[serde(default="voltage")] bus_voltage_v:f64,#[serde(default)] current_a:f64,#[serde(default="shunt")] shunt_ohms:f64},
}
fn peripheral(c:&Connection,v:Value)->Result<Box<dyn PeripheralModel>,String>{
    Ok(match (c,decode(v)?){
        (Connection::Adc{..},PeripheralConfig::QtrAnalog{reflectance})=>Box::new(Reflectance{value:number(json!(reflectance),0.,1.)?,observation:None}),
        (Connection::I2c{address:0x36,..},PeripheralConfig::As5600{angle_deg,magnet_detected})=>Box::new(Angle{angle:number(json!(angle_deg),0.,360.)?.rem_euclid(360.),magnet:magnet_detected,pointer:0,first:true,registers:[0;9]}),
        (Connection::I2c{address,..},PeripheralConfig::Pca9685) if (0x40..=0x6f).contains(address)=>Box::new(PwmExpander::new()),
        (Connection::I2c{address,..},PeripheralConfig::Ina219{bus_voltage_v,current_a,shunt_ohms}) if (0x40..=0x4f).contains(address)=>Box::new(Current{voltage:number(json!(bus_voltage_v),0.,26.)?,current:number(json!(current_a),-20.,20.)?,shunt:number(json!(shunt_ohms),0.001,1.)?,config:0x399f,calibration:0,pointer:0,first:true,high:None,read_low:false}),
        _=>return Err("incompatible robotics peripheral connection".into()),
    })
}
struct Reflectance{value:f64,observation:Option<(u64,u16)>}
impl PeripheralModel for Reflectance{
    fn adc_raw(&self)->Option<u16>{Some(((1.-self.value)*4095.).round() as u16)}
    fn sample_adc(&mut self,g:u64,r:u16){self.observation=Some((g,r));}
    fn configure(&mut self,k:&str,v:Value)->Result<(),String>{if k!="reflectance"{return Err("unknown reflectance parameter".into())}self.value=number(v,0.,1.)?;Ok(())}
    fn state(&self)->Value{json!({"reflectance":self.value,"raw":self.adc_raw(),"observation":self.observation})}
}
struct Angle{angle:f64,magnet:bool,pointer:u8,first:bool,registers:[u8;9]}
impl Angle{
    fn raw(&self)->u16{((self.angle*4096./360.).floor() as u16)&4095}
    fn word(&self,at:usize)->u16{u16::from_be_bytes([self.registers[at]&15,self.registers[at+1]])}
    fn adjusted(&self)->u16{
        let delta=self.raw().wrapping_sub(self.word(1))&4095;
        let programmed=self.word(5);
        let end=self.word(3);
        let range=if programmed!=0{programmed}else if end!=0{end.wrapping_sub(self.word(1))&4095}else{0};
        if range==0{delta}else{((u32::from(delta.min(range))*4095)/u32::from(range)) as u16}
    }
    fn reg(&self,p:u8)->u8{match p{
        0..=8=>self.registers[p as usize],
        0x0b=>if self.magnet{0x20}else{0},
        0x0c=> (self.raw()>>8) as u8,0x0d=>self.raw() as u8,
        0x0e=> (self.adjusted()>>8) as u8,0x0f=>self.adjusted() as u8,
        0x1a=>if self.magnet{128}else{255},0x1b=>if self.magnet{8}else{0},0x1c=>0,
        _=>0
    }}
}
impl PeripheralModel for Angle{
    fn configure(&mut self,k:&str,v:Value)->Result<(),String>{match k{"angle_deg"=>self.angle=number(v,0.,360.)?.rem_euclid(360.),"magnet_detected"=>self.magnet=boolean(v)?,_=>return Err("unknown angle parameter".into())}Ok(())}
    fn i2c_start(&mut self,r:bool)->bool{self.first=!r;true}
    fn i2c_write(&mut self,b:u8)->bool{if self.first{self.pointer=b;self.first=false;}else{if (1..=8).contains(&self.pointer){self.registers[self.pointer as usize]=if matches!(self.pointer,1|3|5){b&15}else if self.pointer==7{b&0x3f}else{b};}self.pointer=self.pointer.wrapping_add(1);}true}
    fn i2c_read(&mut self)->u8{let b=self.reg(self.pointer);self.pointer=self.pointer.wrapping_add(1);b}
    fn state(&self)->Value{json!({"angle_deg":self.angle,"magnet_detected":self.magnet,"raw_angle":self.raw(),"angle":self.adjusted()})}
}
struct PwmExpander{registers:[u8;256],outputs:[[u8;4];16],pointer:u8,first:bool}
impl PwmExpander{
    fn new()->Self{let mut r=[0;256];r[0]=0x11;r[1]=4;r[2]=0xe2;r[3]=0xe4;r[4]=0xe8;r[5]=0xe0;r[0xfe]=0x1e;Self{registers:r,outputs:[[0;4];16],pointer:0,first:true}}
    fn latch(&mut self){for (i,out) in self.outputs.iter_mut().enumerate(){out.copy_from_slice(&self.registers[6+4*i..10+4*i]);}}
    fn advance(&mut self){if self.registers[0]&0x20!=0{self.pointer=self.pointer.wrapping_add(1);}}
    fn write(&mut self,p:u8,b:u8){
        match p{
            0=>self.registers[0]=b&0x7f,
            1=>self.registers[1]=b&0x1f,
            2..=5=>self.registers[p as usize]=b&0xfe,
            6..=69=>self.registers[p as usize]=if (p-6)%2==1{b&0x1f}else{b},
            0xfa..=0xfd=>{let i=(p-0xfa) as usize;let b=if i%2==1{b&0x1f}else{b};self.registers[p as usize]=b;for ch in 0..16{self.registers[6+ch*4+i]=b;}},
            0xfe if self.registers[0]&0x10!=0=>self.registers[0xfe]=b.max(3),
            _=>{}
        }
        if self.registers[1]&8!=0{self.latch();}
    }
    fn frequency(&self)->f64{25_000_000.0/(4096.0*(f64::from(self.registers[0xfe])+1.))}
}
impl PeripheralModel for PwmExpander{
    fn i2c_start(&mut self,r:bool)->bool{self.first=!r;true}
    fn i2c_write(&mut self,b:u8)->bool{if self.first{self.pointer=b;self.first=false;}else{self.write(self.pointer,b);self.advance();}true}
    fn i2c_read(&mut self)->u8{let b=self.registers[self.pointer as usize];self.advance();b}
    fn i2c_stop(&mut self){self.latch();}
    fn state(&self)->Value{
        let sleeping=self.registers[0]&0x10!=0;let hz=self.frequency();let inverted=self.registers[1]&0x10!=0;
        let channels:Vec<_>=self.outputs.iter().enumerate().map(|(i,r)|{
            let on=u16::from_le_bytes([r[0],r[1]&15]);let off=u16::from_le_bytes([r[2],r[3]&15]);
            let ticks=if r[3]&16!=0{0}else if r[1]&16!=0{4096}else{off.wrapping_sub(on)&4095};
            let ticks=if sleeping{0}else if inverted{4096-ticks}else{ticks};
            json!({"channel":i,"on":on,"off":off,"duty":u32::from(ticks)*65535/4096,"pulse_us":f64::from(ticks)*1e6/(4096.*hz)})
        }).collect();
        json!({"sleeping":sleeping,"frequency_hz":hz,"prescale":self.registers[0xfe],"channels":channels})
    }
}
struct Current{voltage:f64,current:f64,shunt:f64,config:u16,calibration:u16,pointer:u8,first:bool,high:Option<u8>,read_low:bool}
impl Current{
    fn shunt_raw(&self)->i16{
        let full=[4000.,8000.,16000.,32000.][((self.config>>11)&3) as usize];
        (self.current*self.shunt*100000.).round().clamp(-full,full-1.) as i16
    }
    fn bus_raw(&self)->u16{(self.voltage.min(if self.config&0x2000!=0{32.}else{16.})/0.004).round() as u16}
    fn current_raw(&self)->i64{i64::from(self.shunt_raw())*i64::from(self.calibration)/4096}
    fn word(&self)->u16{let cur=self.current_raw();match self.pointer{
        0=>self.config,1=>self.shunt_raw() as u16,
        2=>(self.bus_raw()<<3)|2|u16::from(!(-32768..=32767).contains(&cur)),
        3=>(cur.max(0)*i64::from(self.bus_raw())/5000).clamp(0,65535) as u16,
        4=>cur.clamp(-32768,32767) as i16 as u16,5=>self.calibration,_=>0
    }}
}
impl PeripheralModel for Current{
    fn configure(&mut self,k:&str,v:Value)->Result<(),String>{match k{"bus_voltage_v"=>self.voltage=number(v,0.,26.)?,"current_a"=>self.current=number(v,-20.,20.)?,_=>return Err("unknown current parameter".into())}Ok(())}
    fn i2c_start(&mut self,r:bool)->bool{self.first=!r;self.high=None;self.read_low=false;true}
    fn i2c_write(&mut self,b:u8)->bool{if self.first{self.pointer=b;self.first=false;}else if let Some(h)=self.high.take(){let v=u16::from_be_bytes([h,b]);match self.pointer{0=>if v&0x8000!=0{self.config=0x399f;self.calibration=0;}else{self.config=v&0x3fff;},5=>self.calibration=v&0xfffe,_=>{}}}else{self.high=Some(b);}true}
    fn i2c_read(&mut self)->u8{let b=self.word().to_be_bytes()[usize::from(self.read_low)];self.read_low=!self.read_low;b}
    fn state(&self)->Value{json!({"bus_voltage_v":self.voltage,"current_a":self.current,"shunt_ohms":self.shunt,"power_w":self.voltage*self.current,"configuration":self.config,"calibration":self.calibration})}
}
