use crate::signal::Level;
use serde::{Deserialize,Serialize};
use std::{collections::{BTreeMap,BTreeSet},fmt::Write};

#[derive(Deserialize)]
#[serde(tag="op",rename_all="kebab-case",deny_unknown_fields)]
pub enum Request {
    TraceStart { #[serde(default)] nets:Vec<String>, capacity:usize },
    TraceStop, TraceRead, TraceVcd,
    Breakpoints { addresses:Vec<u32> }, Watchpoints { addresses:Vec<u32> },
    Registers, Memory { address:u32, words:usize },
    UartCapture { enabled:bool }, UartRead { port:u8 },
}
#[derive(Clone,Debug,Serialize)]
pub struct Sample {pub cycle:u64,pub net:String,pub level:Level}
#[derive(Default)]
pub(crate) struct Trace {
    active:bool, capacity:usize, overflow:bool,
    start:u64, end:u64, names:BTreeSet<String>, initial:BTreeMap<String,Level>, samples:Vec<Sample>,
}
impl Trace {
    pub fn start(&mut self,cycle:u64,levels:BTreeMap<String,Level>,names:Vec<String>,capacity:usize)->Result<(),String>{
        if !(1..=65536).contains(&capacity){return Err("trace capacity must be 1..65536".into())}
        let names:BTreeSet<_>=if names.is_empty(){levels.keys().cloned().collect()}else{names.into_iter().collect()};
        if names.is_empty()||names.iter().any(|n|!levels.contains_key(n)){return Err("trace requires existing signal nets".into())}
        let initial=levels.into_iter().filter(|(n,_)|names.contains(n)).collect();
        *self=Self{active:true,capacity,overflow:false,start:cycle,end:cycle,names,initial,samples:Vec::new()};Ok(())
    }
    pub fn record(&mut self,cycle:u64,name:&str,level:Level){
        if !self.active||!self.names.contains(name){return}
        if self.samples.len()==self.capacity{self.active=false;self.overflow=true;self.end=cycle;return}
        self.samples.push(Sample{cycle,net:name.into(),level});self.end=cycle;
    }
    pub fn stop(&mut self,cycle:u64){if self.active{self.end=cycle;}self.active=false;}
    pub fn snapshot(&self,cycle:u64)->serde_json::Value{
        serde_json::json!({"active":self.active,"overflow":self.overflow,"capacity":self.capacity,"start_cycle":self.start,"end_cycle":if self.active{cycle}else{self.end},"initial":self.initial,"samples":self.samples})
    }
    pub fn vcd(&self,hz:u64,cycle:u64)->String{
        let mut out=String::from("$version Pinarium $end\n$timescale 1 ps $end\n$scope module circuit $end\n");
        let ids:BTreeMap<_,_>=self.initial.keys().enumerate().map(|(i,k)|(k.as_str(),format!("n{i}"))).collect();
        for (name,id) in &ids{
            let safe:String=name.chars().map(|c|if c.is_ascii_alphanumeric()||c=='_'{c}else{'_'}).collect();
            let _=writeln!(out,"$var wire 1 {id} {id}_{safe} $end");
        }
        out.push_str("$upscope $end\n$enddefinitions $end\n#0\n$dumpvars\n");
        for (name,level) in &self.initial{let _=writeln!(out,"{}{}",level.vcd(),ids[name.as_str()]);}
        out.push_str("$end\n");
        let time=|c:u64|u128::from(c.saturating_sub(self.start))*1_000_000_000_000/u128::from(hz.max(1));
        for s in &self.samples{let _=writeln!(out,"#{}\n{}{}",time(s.cycle),s.level.vcd(),ids[s.net.as_str()]);}
        let _=writeln!(out,"#{}",time(if self.active{cycle}else{self.end}));
        out
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]fn bounded_capture_and_vcd(){let mut t=Trace::default();t.start(10,BTreeMap::from([("wire".into(),Level::HighZ)]),vec![],1).unwrap();t.record(12,"wire",Level::Conflict);t.record(13,"wire",Level::Low);assert_eq!(t.snapshot(99)["overflow"],true);let v=t.vcd(1_000_000,99);assert!(v.contains("#2000000\nxn0"));assert!(v.contains("zn0"));}
}
