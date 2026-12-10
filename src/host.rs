//! Synchronous host-defined component and peripheral models.
use crate::{ComponentRegistry,DeviceRegistry,components::{Component,Direction,Transition},signal::{Drive,Level},transport::{Connection,PeripheralModel}};
use serde::Deserialize;
use serde_json::{json,Value};
use std::{cell::RefCell,collections::{BTreeMap,BTreeSet},rc::Rc};

fn object()->Value{json!({})}
#[derive(Clone,Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Definition{
    pub name:String,
    #[serde(default)] pub bus:String,
    #[serde(default)] pub inputs:u8,
    #[serde(default)] pub outputs:u8,
    #[serde(default)] pub bidirectional:u8,
    #[serde(default)] pub address:u8,
    #[serde(default="object")] pub defaults:Value,
    #[serde(default="object")] pub fields:Value,
    #[serde(default)] pub runtime:Vec<String>,
    #[serde(default)] pub clocked:bool,
}
type Callback=Box<dyn Fn(&Value)->Result<Value,String>>;
pub struct Dispatcher{callback:Callback,error:RefCell<Option<String>>}
impl Dispatcher{
    pub fn new(callback:impl Fn(&Value)->Result<Value,String>+'static)->Rc<Self>{
        Rc::new(Self{callback:Box::new(callback),error:RefCell::new(None)})
    }
    pub fn error(&self)->Option<String>{self.error.borrow().clone()}
    fn fault(&self,message:String)->String{
        let mut error=self.error.borrow_mut();
        if error.is_none(){*error=Some(message.clone());}
        error.clone().unwrap()
    }
    fn call(&self,request:Value)->Result<Value,String>{
        if let Some(error)=self.error(){return Err(error)}
        let result=(self.callback)(&request).and_then(|value|{
            if !value.is_object(){return Err("host response must be an object".into())}
            if let Some(error)=value.get("error").and_then(Value::as_str){return Err(error.to_owned())}
            Ok(value)
        });
        result.map_err(|e|self.fault(format!("host model callback: {e}")))
    }
}
const I:[&str;4]=["I0","I1","I2","I3"];
const O:[&str;4]=["O0","O1","O2","O3"];
const B:[&str;4]=["B0","B1","B2","B3"];
type Term=(&'static str,Direction);
const fn terminal_table()->[[[[Term;12];5];5];5]{
    let mut result=[[[[("",Direction::Input);12];5];5];5];let mut i=0;
    while i<5{let mut o=0;while o<5{let mut b=0;while b<5{
        let mut j=0;while j<i{result[i][o][b][j]=(I[j],Direction::Input);j+=1;}
        let mut k=0;while k<o{result[i][o][b][j+k]=(O[k],Direction::Output);k+=1;}
        let mut n=0;while n<b{result[i][o][b][j+k+n]=(B[n],Direction::Bidirectional);n+=1;}
        b+=1;}o+=1;}i+=1;}result
}
static TERMINALS:[[[[Term;12];5];5];5]=terminal_table();
fn terminals(d:&Definition)->&'static[Term]{
    &TERMINALS[d.inputs as usize][d.outputs as usize][d.bidirectional as usize][..(d.inputs+d.outputs+d.bidirectional)as usize]
}
fn bus_name(c:&Connection)->&'static str{match c{Connection::I2c{..}=>"i2c",Connection::Spi{..}=>"spi",Connection::Uart{..}=>"uart",Connection::Rmt{..}=>"rmt",Connection::Adc{..}=>"adc",Connection::Pwm{..}=>"pwm"}}
fn routing(c:&Connection)->Value{
    match c{
        Connection::I2c{bus,address,sda,scl}=>json!({"type":"i2c","bus":bus,"address":address,"sda":sda,"scl":scl}),
        Connection::Spi{host,sclk,mosi,miso,cs}=>json!({"type":"spi","host":host,"sclk":sclk,"mosi":mosi,"miso":miso,"cs":cs}),
        Connection::Uart{tx,rx,baud}=>json!({"type":"uart","tx":tx,"rx":rx,"baud":baud}),
        Connection::Rmt{pin}=>json!({"type":"rmt","pin":pin}),
        Connection::Adc{pin}=>json!({"type":"adc","pin":pin}),
        Connection::Pwm{pin}=>json!({"type":"pwm","pin":pin})
    }
}
pub fn register(defs:&[Definition],components:&mut ComponentRegistry,peripherals:&mut DeviceRegistry,dispatcher:Rc<Dispatcher>)->Result<(),String>{
    if defs.len()>128{return Err("at most 128 host model definitions".into())}
    let mut names:BTreeSet<String>=components.names().into_iter().chain(peripherals.names()).map(str::to_owned).collect();
    for definition in defs{
        let d=definition.clone();let name=d.name.clone();
        if name.is_empty()||name.len()>64||!name.bytes().all(|b|b.is_ascii_alphanumeric()||b==b'-'||b==b'_')||!names.insert(name.clone())||!d.defaults.is_object()||!d.fields.is_object(){return Err(format!("invalid host model descriptor {name}"))}
        if d.inputs>4||d.outputs>4||d.bidirectional>4{return Err("host model supports up to four terminals of each direction".into())}
        let pins=terminals(&d);
        let direction:BTreeMap<_,_>=pins.iter().map(|(n,d)|(*n,match d{Direction::Input=>"input",Direction::Output=>"output",Direction::Bidirectional=>"bidirectional"})).collect();
        let descriptor=json!({"name":name,"bus":d.bus,"terminals":pins.iter().map(|(p,_)|*p).collect::<Vec<_>>(),"terminal_directions":direction,"defaults":d.defaults,"fields":d.fields,"runtime":d.runtime,"address":d.address,"custom":true,"host_callback":true});
        let dispatch=dispatcher.clone();
        if d.bus.is_empty(){
            if pins.is_empty()||d.clocked{return Err("digital host model requires terminals and uses signal-driven timing".into())}
            components.register_described(&name,descriptor,move|v|{
                let (core,response)=Instance::create(&d,dispatch.clone(),v,Value::Null)?;
                let initial=parse_drives(pins,&response,0,true).map_err(|e|core.dispatch.fault(e))?;
                Ok(Box::new(Digital{core,pins,initial:initial.into_iter().map(|(_,pin,drive)|(pin,drive)).collect()}))
            })?;
        }else{
            if !pins.is_empty()||!["i2c","spi","uart","rmt","adc","pwm"].contains(&d.bus.as_str())||(d.bus=="i2c"&&!(8..=119).contains(&d.address)){return Err("invalid host peripheral bus or address".into())}
            peripherals.register_described(&name,descriptor,move|c,v|{
                if bus_name(c)!=d.bus{return Err("host model connection type mismatch".into())}
                let (core,response)=Instance::create(&d,dispatch.clone(),v,routing(c))?;
                let mut model=Peripheral{core,clocked:d.clocked,raw:None,volts:None};
                model.update_adc(&response)?;Ok(Box::new(model))
            })?;
        }
    }Ok(())
}
struct Instance{dispatch:Rc<Dispatcher>,name:String,state:Value}
impl Instance{
    fn create(d:&Definition,dispatch:Rc<Dispatcher>,config:Value,connection:Value)->Result<(Self,Value),String>{
        let response=dispatch.call(json!({"model":d.name,"event":"create","config":config,"connection":connection}))?;
        let state=response.get("state").cloned().unwrap_or(Value::Null);
        Ok((Self{dispatch,name:d.name.clone(),state},response))
    }
    fn call(&mut self,event:&str,data:Value)->Result<Value,String>{
        let response=self.dispatch.call(json!({"model":self.name,"event":event,"state":self.state,"data":data}))?;
        if let Some(state)=response.get("state"){self.state=state.clone();}
        Ok(response)
    }
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Output{pin:String,drive:Drive,#[serde(default)]after_cycles:u64}
fn parse_drives(pins:&'static[Term],response:&Value,cycle:u64,immediate:bool)->Result<Vec<(u64,&'static str,Drive)>,String>{
    let Some(value)=response.get("drives")else{return Ok(Vec::new())};
    let outputs:Vec<Output>=serde_json::from_value(value.clone()).map_err(|e|e.to_string())?;
    if outputs.len()>256{return Err("too many host output transitions".into())}
    let mut result=Vec::new();
    for output in outputs{
        let pin=pins.iter().find(|(p,d)|*p==output.pin&&d.drives()).map(|(p,_)|*p).ok_or("unknown or input-only host terminal")?;
        if immediate&&output.after_cycles!=0{return Err("immediate host operation cannot schedule delayed drives".into())}
        result.push((cycle.saturating_add(output.after_cycles),pin,output.drive));
    }Ok(result)
}
struct Digital{core:Instance,pins:&'static[Term],initial:Vec<(&'static str,Drive)>}
impl Component for Digital{
    fn terminals(&self)->&'static[Term]{self.pins}
    fn receive(&mut self,_:&str,_:u64,_:bool,_:u64)->Vec<Transition>{Vec::new()}
    fn receive_signal(&mut self,terminal:&str,cycle:u64,level:Level,hz:u64)->Vec<(u64,&'static str,Drive)>{
        let result=self.core.call("signal",json!({"terminal":terminal,"cycle":cycle,"level":level,"clock_hz":hz})).and_then(|r|parse_drives(self.pins,&r,cycle,false));
        match result{Ok(v)=>v,Err(e)=>{self.core.dispatch.fault(e);Vec::new()}}
    }
    fn initial_drives(&self)->Vec<(&'static str,Drive)>{self.initial.clone()}
    fn configure_signal(&mut self,key:&str,value:Value)->Result<Vec<(&'static str,Drive)>,String>{
        let response=self.core.call("configure",json!({"key":key,"value":value}))?;
        Ok(parse_drives(self.pins,&response,0,true).map_err(|e|self.core.dispatch.fault(e))?.into_iter().map(|(_,p,d)|(p,d)).collect())
    }
    fn pwm(&mut self,terminal:&str,signal:Option<(f64,u32)>){let _=self.core.call("pwm",json!({"terminal":terminal,"signal":signal}));}
    fn state(&self)->Value{self.core.state.clone()}
}
struct Peripheral{core:Instance,clocked:bool,raw:Option<u16>,volts:Option<f32>}
impl Peripheral{
    fn update_adc(&mut self,r:&Value)->Result<(),String>{
        if let Some(value)=r.get("raw"){
            self.raw=if value.is_null(){None}else{Some(value.as_u64().filter(|v|*v<=4095).ok_or_else(||self.core.dispatch.fault("invalid host ADC count".into()))?as u16)};
            if self.raw.is_some(){self.volts=None}
        }
        if let Some(value)=r.get("volts"){
            self.volts=if value.is_null(){None}else{Some(value.as_f64().filter(|v|(0.0..=3.3).contains(v)).ok_or_else(||self.core.dispatch.fault("invalid host ADC voltage".into()))?as f32)};
            if self.volts.is_some(){self.raw=None}
        }Ok(())
    }
    fn event(&mut self,event:&str,data:Value)->Result<Value,String>{
        let r=self.core.call(event,data)?;self.update_adc(&r)?;Ok(r)
    }
    fn bytes(&mut self,event:&str,data:Value,limit:usize)->Vec<u8>{
        let result=self.event(event,data).and_then(|r|serde_json::from_value::<Vec<u8>>(r.get("bytes").cloned().unwrap_or_else(||json!([]))).map_err(|e|e.to_string()));
        match result{Ok(v)if v.len()<=limit=>v,Ok(_)=>{self.core.dispatch.fault("host response exceeds requested byte count".into());Vec::new()},Err(e)=>{self.core.dispatch.fault(e);Vec::new()}}
    }
}
impl PeripheralModel for Peripheral{
    fn state(&self)->Value{self.core.state.clone()}
    fn configure(&mut self,key:&str,value:Value)->Result<(),String>{self.event("configure",json!({"key":key,"value":value})).map(|_|())}
    fn i2c_start(&mut self,read:bool)->bool{self.event("i2c-start",json!({"read":read})).ok().and_then(|r|r["ack"].as_bool()).unwrap_or(false)}
    fn i2c_write(&mut self,byte:u8)->bool{self.event("i2c-write",json!({"byte":byte})).ok().and_then(|r|r["ack"].as_bool()).unwrap_or(false)}
    fn i2c_read(&mut self)->u8{self.event("i2c-read",Value::Null).ok().and_then(|r|r["byte"].as_u64().filter(|v|*v<=255)).unwrap_or(255)as u8}
    fn i2c_stop(&mut self){let _=self.event("i2c-stop",Value::Null);}
    fn spi_transfer(&mut self,tx:&[u8],rx_len:usize)->Vec<u8>{self.bytes("spi-transfer",json!({"tx":tx,"rx_len":rx_len}),rx_len)}
    fn spi_chip_select(&mut self,pin:u8,level:Option<bool>){let _=self.event("spi-select",json!({"pin":pin,"level":level}));}
    fn uart_tx(&mut self,byte:u8){let _=self.event("uart-tx",json!({"byte":byte}));}
    fn uart_rx(&mut self,limit:usize)->Vec<u8>{self.bytes("uart-rx",json!({"limit":limit}),limit)}
    fn rmt_frame(&mut self,bits:&[bool]){let _=self.event("rmt-frame",json!({"bits":bits}));}
    fn adc_raw(&self)->Option<u16>{self.raw}
    fn analog_voltage(&self)->Option<f32>{self.volts}
    fn sample_adc(&mut self,generation:u64,raw:u16){let _=self.event("adc",json!({"generation":generation,"raw":raw}));}
    fn sample_pwm(&mut self,signal:Option<(f64,u32)>){let _=self.event("pwm",json!({"signal":signal}));}
    fn guest_reset(&mut self){let _=self.event("reset",Value::Null);}
    fn set_clock_hz(&mut self,hz:u64){let _=self.event("clock",json!({"hz":hz}));}
    fn uses_clock(&self)->bool{self.clocked}
    fn advance_to(&mut self,cycle:u64){let _=self.event("advance",json!({"cycle":cycle}));}
}
#[cfg(test)]
mod tests{
    use super::*;
    #[test]fn callback_component(){
        let definitions:Vec<Definition>=serde_json::from_value(json!([{"name":"host-toggle","inputs":1,"outputs":1}])).unwrap();
        let dispatcher=Dispatcher::new(|r|{
            if r["event"]=="create"{Ok(json!({"state":0}))}
            else if r["event"]=="signal"{Ok(json!({"state":1,"drives":[{"pin":"O0","drive":if r["data"]["level"]=="high"{"low"}else{"high"}}]}))}
            else{Ok(json!({}))}
        });
        let circuit=crate::Circuit::from_json(r#"{"board":"esp32-s3","components":[{"id":"button","model":{"type":"button"}},{"id":"gate","model":{"type":"host-toggle"}},{"id":"led","model":{"type":"led"}}],"connections":[["button.OUT","gate.I0"],["gate.O0","led.IN"]]}"#).unwrap();
        let mut s=crate::Session::new_with_host(circuit,&definitions,dispatcher).unwrap();
        assert_eq!(s.snapshot()["components"]["led"]["on"],true);s.configure("button","pressed",json!(true)).unwrap();assert_eq!(s.snapshot()["components"]["led"]["on"],false);
    }
}
