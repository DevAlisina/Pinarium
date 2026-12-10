use crate::components::{Component, ComponentRegistry, Direction, Transition};
use serde::Deserialize;
use serde_json::{json, Value};

use Direction::{Input, Output};

#[derive(Deserialize)]
#[serde(tag="type",rename_all="kebab-case",deny_unknown_fields)]
enum Config {
    RgbLed { #[serde(default)] common_anode: bool },
    Relay { #[serde(default)] active_low: bool },
    ActiveBuzzer { #[serde(default)] active_low: bool },
    PassiveBuzzer,
    Pir { #[serde(default)] detected: bool },
    ReedSwitch { #[serde(default)] closed: bool },
    LimitSwitch { #[serde(default)] pressed: bool },
    IrObstacle { #[serde(default)] detected: bool },
    RotaryEncoder { #[serde(default)] phase: u8, #[serde(default)] pressed: bool },
    SevenSegment { #[serde(default)] common_anode: bool },
    #[serde(rename="74hc595")] ShiftRegister,
    #[serde(rename="a4988")] StepperDriver,
    #[serde(rename="hd44780")] Lcd { #[serde(default="default_columns")] columns: u8, #[serde(default="default_rows")] rows: u8 },
}
fn default_columns()->u8 {16}
fn default_rows()->u8 {2}

pub(crate) fn register(registry:&mut ComponentRegistry) {
    for name in ["rgb-led","relay","active-buzzer","passive-buzzer","pir","reed-switch","limit-switch","ir-obstacle","rotary-encoder","seven-segment","74hc595","a4988","hd44780"] {
        registry.register(name,build).expect("unique digital model");
    }
}
fn build(value:Value)->Result<Box<dyn Component>,String> {
    let config:Config=serde_json::from_value(value).map_err(|e|e.to_string())?;
    Ok(match config {
        Config::RgbLed{common_anode}=>Box::new(Rgb {active_low:common_anode,levels:[false;3],pwm:[None;3]}),
        Config::Relay{active_low}=>Box::new(Sink::new(active_low,"energized")),
        Config::ActiveBuzzer{active_low}=>Box::new(Sink::new(active_low,"sounding")),
        Config::PassiveBuzzer=>Box::new(Buzzer{level:false,pwm:None}),
        Config::Pir{detected}=>Box::new(Switch{parameter:"detected",value:detected,invert:false}),
        Config::ReedSwitch{closed}=>Box::new(Switch{parameter:"closed",value:closed,invert:false}),
        Config::LimitSwitch{pressed}=>Box::new(Switch{parameter:"pressed",value:pressed,invert:false}),
        Config::IrObstacle{detected}=>Box::new(Switch{parameter:"detected",value:detected,invert:true}),
        Config::RotaryEncoder{phase,pressed} if phase<4=>Box::new(Encoder{phase,pressed,position:0}),
        Config::SevenSegment{common_anode}=>Box::new(SevenSegment{active_low:common_anode,levels:[false;8]}),
        Config::ShiftRegister=>Box::new(ShiftRegister::default()),
        Config::StepperDriver=>Box::new(Stepper{step:false,dir:false,disabled:true,position:0}),
        Config::Lcd{columns,rows} if (1..=40).contains(&columns)&&matches!(rows,1|2|4)&& (rows!=4||columns<=20)=>Box::new(Lcd::new(columns,rows)),
        _=>return Err("invalid digital model configuration".into()),
    })
}

struct Rgb {active_low:bool,levels:[bool;3],pwm:[Option<u32>;3]}
impl Component for Rgb {
    fn terminals(&self)->&'static [(&'static str,Direction)] { &[("R",Input),("G",Input),("B",Input)] }
    fn receive(&mut self,p:&str,_:u64,v:bool,_:u64)->Vec<Transition>{
        if let Some(i)=self.terminals().iter().position(|t|t.0==p){self.levels[i]=v^self.active_low;}vec![]
    }
    fn disconnected(&mut self,p:&str){if let Some(i)=self.terminals().iter().position(|t|t.0==p){self.levels[i]=false;self.pwm[i]=None;}}
    fn pwm(&mut self,p:&str,s:Option<(f64,u32)>){if let Some(i)=self.terminals().iter().position(|t|t.0==p){self.pwm[i]=s.map(|(_,d)|if self.active_low{65535-d.min(65535)}else{d.min(65535)});}}
    fn state(&self)->Value{let rgb:Vec<u32>=(0..3).map(|i|self.pwm[i].unwrap_or(if self.levels[i]{65535}else{0})*255/65535).collect();json!({"rgb":rgb})}
}
struct Sink {active_low:bool,on:bool,key:&'static str}
impl Sink {fn new(active_low:bool,key:&'static str)->Self{Self{active_low,on:false,key}}}
impl Component for Sink {
    fn terminals(&self)->&'static [(&'static str,Direction)]{&[("IN",Input)]}
    fn receive(&mut self,_:&str,_:u64,v:bool,_:u64)->Vec<Transition>{self.on=v^self.active_low;vec![]}
    fn disconnected(&mut self,_:&str){self.on=false;}
    fn state(&self)->Value{let mut v=json!({});v[self.key]=json!(self.on);v}
}
struct Buzzer {level:bool,pwm:Option<(f64,u32)>}
impl Component for Buzzer {
    fn terminals(&self)->&'static [(&'static str,Direction)]{&[("IN",Input)]}
    fn receive(&mut self,_:&str,_:u64,v:bool,_:u64)->Vec<Transition>{self.level=v;vec![]}
    fn disconnected(&mut self,_:&str){self.level=false;self.pwm=None;}
    fn pwm(&mut self,_:&str,s:Option<(f64,u32)>){self.pwm=s;}
    fn state(&self)->Value{json!({"level":self.level,"frequency_hz":self.pwm.map(|p|p.0),"duty":self.pwm.map(|p|p.1),"sounding":self.pwm.is_some_and(|(hz,d)|hz>0.0&&d>0&&d<65535)})}
}
struct Switch {parameter:&'static str,value:bool,invert:bool}
impl Component for Switch {
    fn terminals(&self)->&'static [(&'static str,Direction)]{&[("OUT",Output)]}
    fn receive(&mut self,_:&str,_:u64,_:bool,_:u64)->Vec<Transition>{vec![]}
    fn initial_outputs(&self)->Vec<(&'static str,bool)>{vec![("OUT",self.value^self.invert)]}
    fn configure(&mut self,key:&str,v:Value)->Result<Vec<(&'static str,bool)>,String>{
        if key!=self.parameter{return Err("unknown switch parameter".into())}self.value=v.as_bool().ok_or("expected boolean")?;Ok(self.initial_outputs())
    }
    fn state(&self)->Value{let mut v=json!({"level":self.value^self.invert});v[self.parameter]=json!(self.value);v}
}
struct Encoder {phase:u8,pressed:bool,position:i64}
impl Component for Encoder {
    fn terminals(&self)->&'static [(&'static str,Direction)]{&[("A",Output),("B",Output),("SW",Output)]}
    fn receive(&mut self,_:&str,_:u64,_:bool,_:u64)->Vec<Transition>{vec![]}
    fn initial_outputs(&self)->Vec<(&'static str,bool)>{
        let (a,b)=[(false,false),(false,true),(true,true),(true,false)][self.phase as usize];vec![("A",a),("B",b),("SW",!self.pressed)]
    }
    fn configure(&mut self,k:&str,v:Value)->Result<Vec<(&'static str,bool)>,String>{
        match k{
            "step"=>{let d=v.as_i64().filter(|n|*n==1||*n== -1).ok_or("step must be -1 or 1")?;self.phase=(i64::from(self.phase)+d).rem_euclid(4) as u8;self.position=self.position.saturating_add(d);}
            "pressed"=>self.pressed=v.as_bool().ok_or("expected boolean")?,
            _=>return Err("unknown encoder parameter".into())
        }Ok(self.initial_outputs())
    }
    fn state(&self)->Value{json!({"phase":self.phase,"position_edges":self.position,"pressed":self.pressed})}
}
struct SevenSegment {active_low:bool,levels:[bool;8]}
impl Component for SevenSegment {
    fn terminals(&self)->&'static [(&'static str,Direction)]{&[("A",Input),("B",Input),("C",Input),("D",Input),("E",Input),("F",Input),("G",Input),("DP",Input)]}
    fn receive(&mut self,p:&str,_:u64,v:bool,_:u64)->Vec<Transition>{if let Some(i)=self.terminals().iter().position(|t|t.0==p){self.levels[i]=v^self.active_low;}vec![]}
    fn disconnected(&mut self,p:&str){if let Some(i)=self.terminals().iter().position(|t|t.0==p){self.levels[i]=false;}}
    fn state(&self)->Value{let mask=self.levels[..7].iter().enumerate().fold(0u8,|m,(i,v)|m|(u8::from(*v)<<i));let digit=[0x3f,0x06,0x5b,0x4f,0x66,0x6d,0x7d,0x07,0x7f,0x6f].iter().position(|m|*m==mask);json!({"segments":self.levels,"digit":digit})}
}
#[derive(Default)]
struct ShiftRegister {data:bool,clock:bool,latch:bool,shift:u8,value:u8,disabled:bool,clear_low:bool}
impl Component for ShiftRegister {
    fn terminals(&self)->&'static [(&'static str,Direction)]{&[("SER",Input),("SRCLK",Input),("RCLK",Input),("OE_N",Input),("SRCLR_N",Input)]}
    fn receive(&mut self,p:&str,_:u64,v:bool,_:u64)->Vec<Transition>{
        match p{"SER"=>self.data=v,"SRCLK"=>{if v&&!self.clock&&!self.clear_low{self.shift=(self.shift<<1)|u8::from(self.data);}self.clock=v;},
        "RCLK"=>{if v&&!self.latch{self.value=self.shift;}self.latch=v;},"OE_N"=>self.disabled=v,"SRCLR_N"=>{self.clear_low=!v;if !v{self.shift=0;}} ,_=>{}}
        vec![]
    }
    fn disconnected(&mut self,p:&str){match p{"SRCLK"=>self.clock=false,"RCLK"=>self.latch=false,"OE_N"=>self.disabled=true,_=>{}}}
    fn state(&self)->Value{json!({"shift":self.shift,"latched":self.value,"outputs":if self.disabled{None}else{Some(self.value)}})}
}
struct Stepper {step:bool,dir:bool,disabled:bool,position:i64}
impl Component for Stepper {
    fn terminals(&self)->&'static [(&'static str,Direction)]{&[("STEP",Input),("DIR",Input),("ENABLE_N",Input)]}
    fn receive(&mut self,p:&str,_:u64,v:bool,_:u64)->Vec<Transition>{match p{"STEP"=>{if v&&!self.step&&!self.disabled{self.position=self.position.saturating_add(if self.dir{1}else{-1});}self.step=v;},"DIR"=>self.dir=v,"ENABLE_N"=>self.disabled=v,_=>{}}vec![]}
    fn disconnected(&mut self,p:&str){match p{"STEP"=>self.step=false,"ENABLE_N"=>self.disabled=true,_=>{}}}
    fn state(&self)->Value{json!({"enabled":!self.disabled,"direction":self.dir,"steps":self.position})}
}
struct Lcd {columns:u8,rows:u8,ddram:[u8;80],cgram:[u8;64],address:u8,cg:bool,increment:bool,display:bool,rs:bool,e:bool,data:u8,high:Option<u8>,four_bit:bool}
impl Lcd {
    fn new(columns:u8,rows:u8)->Self{Self{columns,rows,ddram:[b' ';80],cgram:[0;64],address:0,cg:false,increment:true,display:false,rs:false,e:false,data:0,high:None,four_bit:false}}
    fn index(a:u8)->Option<usize>{match a{0..=39=>Some(a as usize),64..=103=>Some(a as usize-24),_=>None}}
    fn advance(&mut self){if self.cg{self.address=if self.increment{self.address.wrapping_add(1)&63}else{self.address.wrapping_sub(1)&63};}else if self.increment{self.address=match self.address{39=>64,103=>0,a=>a.wrapping_add(1)&127};}else{self.address=match self.address{64=>39,0=>103,a=>a.wrapping_sub(1)&127};}}
    fn byte(&mut self,b:u8){
        if self.rs{if self.cg{self.cgram[(self.address&63) as usize]=b&31;}else if let Some(i)=Self::index(self.address){self.ddram[i]=b;}self.advance();return}
        match b{1=>{self.ddram.fill(b' ');self.address=0;self.cg=false;},2|3=>{self.address=0;self.cg=false;},4..=7=>self.increment=b&2!=0,8..=15=>self.display=b&4!=0,0x40..=0x7f=>{self.address=b&63;self.cg=true;},0x80..=0xff=>{self.address=b&127;self.cg=false;},_=>{}}
    }
}
impl Component for Lcd{
    fn terminals(&self)->&'static [(&'static str,Direction)]{&[("RS",Input),("E",Input),("D4",Input),("D5",Input),("D6",Input),("D7",Input)]}
    fn receive(&mut self,p:&str,_:u64,v:bool,_:u64)->Vec<Transition>{match p{"RS"=>self.rs=v,"E"=>{if self.e&&!v{if !self.four_bit{if !self.rs&&self.data==2{self.four_bit=true;self.high=None;}}else if let Some(hi)=self.high.take(){self.byte((hi<<4)|self.data);}else{self.high=Some(self.data);}}self.e=v;},
        "D4"|"D5"|"D6"|"D7"=>{let bit=p.as_bytes()[1]-b'4';self.data=(self.data&!(1<<bit))|(u8::from(v)<<bit);},_=>{}}vec![]}
    fn disconnected(&mut self,p:&str){if p=="E"{self.e=false;self.high=None;}}
    fn state(&self)->Value{let offsets=[0,64,self.columns,64+self.columns];let lines:Vec<String>=offsets[..self.rows as usize].iter().map(|&a|(0..self.columns).map(|c|{let b=Self::index(a+c).map_or(b' ',|i|self.ddram[i]);if (32..=126).contains(&b){b as char}else{'\u{fffd}'}}).collect()).collect();json!({"columns":self.columns,"rows":self.rows,"display_on":self.display,"lines":lines,"cgram":self.cgram.to_vec(),"address":self.address})}
}

#[cfg(test)]
mod tests{
    use super::*;
    #[test]fn rgb_pwm_and_polarity(){let mut d=build(json!({"type":"rgb-led","common_anode":true})).unwrap();d.receive("R",0,false,1);d.pwm("G",Some((100.0,32768)));assert_eq!(d.state()["rgb"],json!([255,127,0]));}
    #[test]fn input_and_encoder(){let mut d=build(json!({"type":"ir-obstacle"})).unwrap();assert_eq!(d.initial_outputs(),vec![("OUT",true)]);assert_eq!(d.configure("detected",json!(true)).unwrap(),vec![("OUT",false)]);let mut e=build(json!({"type":"rotary-encoder"})).unwrap();let a=e.initial_outputs();let b=e.configure("step",json!(1)).unwrap();assert_eq!(a.iter().zip(b).filter(|(x,y)|**x!=*y).count(),1);}
    #[test]fn segment_and_stepper(){let mut d=build(json!({"type":"seven-segment"})).unwrap();for p in ["A","B","C","D","E","F"]{d.receive(p,0,true,1);}assert_eq!(d.state()["digit"],0);let mut s=build(json!({"type":"a4988"})).unwrap();s.receive("ENABLE_N",0,false,1);s.receive("DIR",0,true,1);s.receive("STEP",1,true,1);s.receive("STEP",2,true,1);assert_eq!(s.state()["steps"],1);}
    #[test]fn shift_and_latch(){let mut d=build(json!({"type":"74hc595"})).unwrap();for b in [true,false,true,false,false,true,false,true]{d.receive("SER",0,b,1);d.receive("SRCLK",0,true,1);d.receive("SRCLK",0,false,1);}assert_eq!(d.state()["latched"],0);d.receive("RCLK",0,true,1);assert_eq!(d.state()["latched"],165);}
    #[test]fn lcd_four_bit_writes(){let mut d=Lcd::new(16,2);fn nib(d:&mut Lcd,n:u8){for (i,p) in ["D4","D5","D6","D7"].iter().enumerate(){d.receive(p,0,n&(1<<i)!=0,1);}d.receive("E",0,true,1);d.receive("E",0,false,1);}nib(&mut d,2);nib(&mut d,0);nib(&mut d,12);d.receive("RS",0,true,1);nib(&mut d,4);nib(&mut d,1);assert_eq!(d.state()["lines"][0],"A               ");assert_eq!(d.state()["display_on"],true);}
}
