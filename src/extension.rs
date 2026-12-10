//! Portable model definitions for all SDK hosts.
use crate::{ComponentRegistry,DeviceRegistry,components::{Component,Direction,Transition},signal::{Drive,Level},transport::{Connection,PeripheralModel}};
use serde::Deserialize;
use serde_json::{json,Value};
use std::collections::{BTreeMap,BTreeSet};

#[derive(Clone,Deserialize)]
#[serde(tag="kind",rename_all="kebab-case",deny_unknown_fields)]
pub enum Definition{
    Logic{name:String,inputs:u8,outputs:u8,table:Vec<Vec<Drive>>,#[serde(default)] delay_us:u32},
    I2cRegisters{name:String,addresses:Vec<u8>,registers:BTreeMap<u8,u8>,#[serde(default)] writable:Vec<u8>},
}
fn valid_name(name:&str)->bool{!name.is_empty()&&name.len()<=64&&name.bytes().all(|b|b.is_ascii_alphanumeric()||b==b'-'||b==b'_')}
const INPUTS:[&str;4]=["I0","I1","I2","I3"];
const OUTPUTS:[&str;4]=["O0","O1","O2","O3"];
// Static terminal tables avoid allocation or leaked names in extension instances.
const fn terminal_table()->[[[(&'static str,Direction);8];4];4]{
    let mut result=[[[("",Direction::Input);8];4];4];let mut i=0;
    while i<4{let mut o=0;while o<4{let mut k=0;while k<=i{result[i][o][k]=(INPUTS[k],Direction::Input);k+=1;}let mut j=0;while j<=o{result[i][o][k+j]=(OUTPUTS[j],Direction::Output);j+=1;}o+=1;}i+=1;}result
}
static TERMINALS:[[[(&str,Direction);8];4];4]=terminal_table();
fn terminals(i:u8,o:u8)->&'static[(&'static str,Direction)]{&TERMINALS[i as usize-1][o as usize-1][..(i+o)as usize]}
pub fn register(definitions:&[Definition],components:&mut ComponentRegistry,peripherals:&mut DeviceRegistry)->Result<(),String>{
    if definitions.len()>128{return Err("at most 128 portable model definitions".into())}
    let mut names:BTreeSet<String>=components.names().into_iter().chain(peripherals.names()).map(str::to_owned).collect();
    for def in definitions{
        let name=match def{Definition::Logic{name,..}|Definition::I2cRegisters{name,..}=>name};
        if !valid_name(name)||!names.insert(name.clone()){return Err(format!("invalid or duplicate extension name {name}"))}
        match def{
            Definition::Logic{inputs,outputs,table,delay_us,..}=>{
                let(i,o,d)=(*inputs,*outputs,*delay_us);
                if !(1..=4).contains(&i)||!(1..=4).contains(&o)||table.len()!=1usize<<i||table.iter().any(|row|row.len()!=o as usize)||d>1_000_000{return Err("invalid logic table dimensions or delay".into())}
                let table=table.clone();
                let names:Vec<_>=terminals(i,o).iter().map(|(n,_)|*n).collect();
                let directions:BTreeMap<_,_>=terminals(i,o).iter().map(|(n,d)|(*n,if *d==Direction::Input{"input"}else{"output"})).collect();
                let descriptor=json!({"name":name,"bus":"","terminals":names,"terminal_directions":directions,"defaults":{},"runtime":[],"address":0,"fields":{},"custom":true});
                components.register_described(name,descriptor,move|v|{
                    if v.as_object().map_or(true,|m|m.len()!=1){return Err("logic instance accepts only its type".into())}
                    Ok(Box::new(Logic{i,o,delay:d,table:table.clone(),levels:[Level::HighZ;4],drives:[Drive::HighZ;4]}))
                })?;
            }
            Definition::I2cRegisters{addresses,registers,writable,..}=>{
                if addresses.is_empty()||addresses.iter().any(|a|!(8..=119).contains(a))||writable.iter().any(|a|!registers.contains_key(a)){return Err("invalid register device declaration".into())}
                let addresses=addresses.clone();let initial=registers.clone();let writable:BTreeSet<_>=writable.iter().copied().collect();
                let descriptor=json!({"name":name,"bus":"i2c","terminals":[],"defaults":{},"runtime":["registers"],"address":addresses[0],"addresses":addresses,"fields":{"registers":{"type":"object","configuration":false,"runtime":true}},"custom":true});
                peripherals.register_described(name,descriptor,move|c,v|{
                    if !matches!(c,Connection::I2c{address,..} if addresses.contains(address))||v.as_object().map_or(true,|m|m.len()!=1){return Err("incompatible register model instance".into())}
                    Ok(Box::new(Registers{values:initial.clone(),writable:writable.clone(),pointer:0,address_next:true}))
                })?;
            }
        }
    }Ok(())
}
struct Logic{i:u8,o:u8,delay:u32,table:Vec<Vec<Drive>>,levels:[Level;4],drives:[Drive;4]}
impl Component for Logic{
    fn terminals(&self)->&'static[(&'static str,Direction)]{terminals(self.i,self.o)}
    fn receive(&mut self,_:&str,_:u64,_:bool,_:u64)->Vec<Transition>{Vec::new()}
    fn receive_signal(&mut self,terminal:&str,cycle:u64,level:Level,hz:u64)->Vec<(u64,&'static str,Drive)>{
        if let Some(i)=INPUTS.iter().position(|p|*p==terminal){self.levels[i]=level;}else{return Vec::new()}
        let mut mask=0usize;let mut valid=true;
        for i in 0..self.i as usize{match self.levels[i].boolean(){Some(true)=>mask|=1<<i,Some(false)=>{},None=>valid=false}}
        let at=cycle.saturating_add((hz as u128*self.delay as u128/1_000_000).min(u64::MAX as u128)as u64);
        let mut transitions=Vec::new();
        for i in 0..self.o as usize{let drive=if valid{self.table[mask][i]}else{Drive::HighZ};if self.drives[i]!=drive{self.drives[i]=drive;transitions.push((at,OUTPUTS[i],drive));}}
        transitions
    }
    fn initial_drives(&self)->Vec<(&'static str,Drive)>{OUTPUTS[..self.o as usize].iter().map(|&p|(p,Drive::HighZ)).collect()}
    fn state(&self)->Value{json!({"inputs":&self.levels[..self.i as usize],"drives":&self.drives[..self.o as usize]})}
}
struct Registers{values:BTreeMap<u8,u8>,writable:BTreeSet<u8>,pointer:u8,address_next:bool}
impl PeripheralModel for Registers{
    fn i2c_start(&mut self,read:bool)->bool{self.address_next=!read;true}
    fn i2c_write(&mut self,b:u8)->bool{
        if self.address_next{self.pointer=b;self.address_next=false;return true}
        if self.writable.contains(&self.pointer){self.values.insert(self.pointer,b);}
        self.pointer=self.pointer.wrapping_add(1);true
    }
    fn i2c_read(&mut self)->u8{let b=self.values.get(&self.pointer).copied().unwrap_or(0xff);self.pointer=self.pointer.wrapping_add(1);b}
    fn configure(&mut self,key:&str,v:Value)->Result<(),String>{
        if key!="registers"{return Err("unknown register parameter".into())}
        let updates:BTreeMap<u8,u8>=serde_json::from_value(v).map_err(|e|e.to_string())?;
        if updates.keys().any(|k|!self.values.contains_key(k)){return Err("unknown register".into())}
        self.values.extend(updates);Ok(())
    }
    fn state(&self)->Value{json!({"registers":self.values,"pointer":self.pointer})}
    fn guest_reset(&mut self){self.address_next=true;}
}
#[cfg(test)]
mod tests{
    use super::*;
    #[test]fn portable_logic_runs_on_net(){
        let c=crate::Circuit::from_json(r#"{"board":"esp32-s3","models":[{"kind":"logic","name":"inv","inputs":1,"outputs":1,"table":[["high"],["low"]]}],"components":[{"id":"b","model":{"type":"button"}},{"id":"gate","model":{"type":"inv"}},{"id":"lamp","model":{"type":"led"}}],"connections":[["b.OUT","gate.I0"],["gate.O0","lamp.IN"]]}"#).unwrap();
        let mut s=crate::Session::new(c).unwrap();assert_eq!(s.snapshot()["components"]["lamp"]["on"],true);s.configure("b","pressed",json!(true)).unwrap();assert_eq!(s.snapshot()["components"]["lamp"]["on"],false);
        assert!(s.capabilities()["model_catalog"].as_array().unwrap().iter().any(|x|x["name"]=="inv"));
    }
}
