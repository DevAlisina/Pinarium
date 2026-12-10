use crate::components::{Component,Direction,Transition};
use serde::{Deserialize,Serialize};
use serde_json::{json,Value};

#[derive(Clone,Copy,Debug,Default,PartialEq,Eq,Serialize,Deserialize)]
#[serde(rename_all="kebab-case")]
pub enum Drive { Low, High, #[default] HighZ }
impl From<bool> for Drive {fn from(v:bool)->Self{if v{Self::High}else{Self::Low}}}
#[derive(Clone,Copy,Debug,Default,PartialEq,Eq,Serialize)]
#[serde(rename_all="kebab-case")]
pub enum Level { Low, High, #[default] HighZ, Conflict }
impl Level {
    pub fn boolean(self)->Option<bool>{match self{Self::Low=>Some(false),Self::High=>Some(true),_=>None}}
    pub fn vcd(self)->char{match self{Self::Low=>'0',Self::High=>'1',Self::HighZ=>'z',Self::Conflict=>'x'}}
}
#[derive(Clone,Copy,Debug,Default,PartialEq,Eq,Deserialize)]
#[serde(rename_all="kebab-case")]
pub enum Pull { #[default] None, Up, Down }
pub fn resolve(drives:impl IntoIterator<Item=Drive>,pull:Pull)->Level{
    let(mut low,mut high)=(false,false);
    for drive in drives{match drive{Drive::Low=>low=true,Drive::High=>high=true,Drive::HighZ=>{}}}
    match(low,high){(true,true)=>Level::Conflict,(true,false)=>Level::Low,(false,true)=>Level::High,
        _=>match pull{Pull::None=>Level::HighZ,Pull::Up=>Level::High,Pull::Down=>Level::Low}}
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NetConfig {
    pub id:String,
    pub endpoints:Vec<String>,
    #[serde(default)] pub pull:Pull,
    #[serde(default)] pub open_drain:Vec<String>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct IoConfig {#[serde(rename="type")] kind:String,#[serde(default)] drive:Drive}
struct DigitalIo{drive:Drive,level:Level}
pub(crate) fn digital_io(value:Value)->Result<Box<dyn Component>,String>{
    let c:IoConfig=serde_json::from_value(value).map_err(|e|e.to_string())?;
    if c.kind!="digital-io"{return Err("invalid digital IO type".into())}
    Ok(Box::new(DigitalIo{drive:c.drive,level:Level::HighZ}))
}
impl Component for DigitalIo{
    fn terminals(&self)->&'static [(&'static str,Direction)]{&[("IO",Direction::Bidirectional)]}
    fn receive(&mut self,_:&str,_:u64,level:bool,_:u64)->Vec<Transition>{self.level=if level{Level::High}else{Level::Low};Vec::new()}
    fn receive_signal(&mut self,_:&str,_:u64,level:Level,_:u64)->Vec<(u64,&'static str,Drive)>{self.level=level;Vec::new()}
    fn initial_drives(&self)->Vec<(&'static str,Drive)>{vec![("IO",self.drive)]}
    fn configure_signal(&mut self,key:&str,value:Value)->Result<Vec<(&'static str,Drive)>,String>{
        if key!="drive"{return Err("unknown digital IO parameter".into())}
        self.drive=serde_json::from_value(value).map_err(|e|e.to_string())?;Ok(self.initial_drives())
    }
    fn state(&self)->Value{json!({"drive":self.drive,"level":self.level})}
}
#[cfg(test)]
mod tests{
    use super::*;
    #[test] fn resolution(){assert_eq!(resolve([Drive::HighZ],Pull::Up),Level::High);assert_eq!(resolve([Drive::Low,Drive::High],Pull::Up),Level::Conflict);assert_eq!(resolve([Drive::Low,Drive::HighZ],Pull::Up),Level::Low);assert_eq!(resolve([],Pull::None),Level::HighZ);}
}
