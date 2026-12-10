//! Transaction-level SPI NOR flash and SDHC single-block storage.
use crate::{DeviceRegistry,transport::{Connection,PeripheralModel}};
use serde::Deserialize;
use serde_json::{json,Value};
use std::collections::{BTreeMap,VecDeque};

pub(crate) fn register(r:&mut DeviceRegistry){r.register("spi-nor",nor).expect("unique NOR model");r.register("sd-spi",sd).expect("unique SD model");}
fn route(c:&Connection)->Result<u8,String>{match c{Connection::Spi{miso:Some(_),cs,..}=>Ok(*cs),_=>Err("storage requires SPI with MISO".into())}}
fn duplex(tx:&[u8],rx:usize,mut byte:impl FnMut(u8)->u8)->Vec<u8>{
    if rx==tx.len()&&rx>0{return tx.iter().map(|&b|byte(b)).collect()}
    for &b in tx{byte(b);}
    (0..rx).map(|_|byte(0xff)).collect()
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct NorConfig{#[serde(rename="type")]_kind:String,capacity_bytes:usize}
struct Nor{cs:u8,data:Vec<u8>,selected:Option<bool>,wel:bool,cmd:Option<u8>,args:Vec<u8>,position:usize,programmed:bool,read_bytes:u64,writes:u64,erases:u64}
fn nor(c:&Connection,v:Value)->Result<Box<dyn PeripheralModel>,String>{
    let cs=route(c)?;let c:NorConfig=serde_json::from_value(v).map_err(|e|e.to_string())?;
    if !c.capacity_bytes.is_power_of_two()||!(65536..=16777216).contains(&c.capacity_bytes){return Err("NOR capacity must be a power of two from 64 KiB to 16 MiB".into())}
    Ok(Box::new(Nor{cs,data:vec![0xff;c.capacity_bytes],selected:None,wel:false,cmd:None,args:Vec::new(),position:0,programmed:false,read_bytes:0,writes:0,erases:0}))
}
impl Nor{
    fn finish(&mut self){if self.programmed{self.wel=false;self.writes+=1;}self.cmd=None;self.args.clear();self.position=0;self.programmed=false;}
    fn byte(&mut self,b:u8)->u8{
        let Some(cmd)=self.cmd else{
            self.cmd=Some(b);
            match b{0x06=>self.wel=true,0x04=>self.wel=false,0xc7|0x60 if self.wel=>{self.data.fill(0xff);self.wel=false;self.erases+=1;},_=>{}}
            return 0xff
        };
        match cmd{
            0x9f=>{let id=[0xef,0x40,self.data.len().trailing_zeros()as u8];let v=id.get(self.position).copied().unwrap_or(0xff);self.position+=1;v},
            0x05=>if self.wel{2}else{0},0x35=>0,
            0x03|0x0b|0x02|0x20|0x52|0xd8=>{
                let header=if cmd==0x0b{4}else{3};
                if self.args.len()<header{
                    self.args.push(b);
                    if self.args.len()==header{
                        self.position=((self.args[0]as usize)<<16)|((self.args[1]as usize)<<8)|self.args[2]as usize;
                        self.position%=self.data.len();
                        if self.wel&&matches!(cmd,0x20|0x52|0xd8){let size=match cmd{0x20=>4096,0x52=>32768,_=>65536};let start=self.position/size*size;let end=(start+size).min(self.data.len());self.data[start..end].fill(0xff);self.wel=false;self.erases+=1;}
                    }return 0xff
                }
                if cmd==0x03||cmd==0x0b{let result=self.data[self.position];self.position=(self.position+1)%self.data.len();self.read_bytes+=1;return result}
                if cmd==0x02&&self.wel{self.data[self.position]&=b;self.position=(self.position&!255)|((self.position+1)&255);self.programmed=true;}0xff
            }
            _=>0xff
        }
    }
}
impl PeripheralModel for Nor{
    fn spi_chip_select(&mut self,pin:u8,level:Option<bool>){if pin==self.cs{let next=level.map(|v|!v);if self.selected!=next{self.finish();self.selected=next;}}}
    fn spi_transfer(&mut self,tx:&[u8],rx:usize)->Vec<u8>{let implicit=self.selected!=Some(true);if implicit{self.finish();}let result=duplex(tx,rx,|b|self.byte(b));if implicit{self.finish();}result}
    fn state(&self)->Value{json!({"capacity_bytes":self.data.len(),"write_enable":self.wel,"read_bytes":self.read_bytes,"programs":self.writes,"erases":self.erases})}
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SdConfig{#[serde(rename="type")]_kind:String,blocks:u32}
struct Sd{cs:u8,blocks:u32,idle:bool,app:bool,command:Vec<u8>,reply:VecDeque<u8>,data:BTreeMap<u32,Box<[u8;512]>>,write:Option<(u32,Vec<u8>)>,reads:u64,writes:u64}
fn sd(c:&Connection,v:Value)->Result<Box<dyn PeripheralModel>,String>{
    let cs=route(c)?;let c:SdConfig=serde_json::from_value(v).map_err(|e|e.to_string())?;
    if !(8192..=131072).contains(&c.blocks)||c.blocks%1024!=0{return Err("SDHC blocks must be a multiple of 1024 in 8192..131072".into())}
    Ok(Box::new(Sd{cs,blocks:c.blocks,idle:true,app:false,command:Vec::new(),reply:VecDeque::new(),data:BTreeMap::new(),write:None,reads:0,writes:0}))
}
fn crc16(data:&[u8])->u16{let mut crc=0u16;for &b in data{crc^=(b as u16)<<8;for _ in 0..8{crc=if crc&0x8000!=0{(crc<<1)^0x1021}else{crc<<1}}}crc}
fn crc7(data:&[u8])->u8{let mut crc=0u8;for &b in data{let mut v=b;for _ in 0..8{crc<<=1;if (v^crc)&0x80!=0{crc^=0x09}v<<=1;}}(crc<<1)|1}
impl Sd{
    fn data_reply(&mut self,data:&[u8]){self.reply.push_back(0xff);self.reply.push_back(0xfe);self.reply.extend(data);self.reply.extend(crc16(data).to_be_bytes());}
    fn execute(&mut self){
        let cmd=self.command[0]&63;let arg=u32::from_be_bytes(self.command[1..5].try_into().unwrap());let crc=self.command[5];let expected=crc7(&self.command[..5]);self.command.clear();
        let r1=u8::from(self.idle);let app=std::mem::take(&mut self.app);
        if (cmd==0||cmd==8)&&crc!=expected{self.reply.push_back(r1|8);return}
        match cmd{
            0=>{self.idle=true;self.reply.push_back(1);},
            8=>{self.reply.push_back(r1);self.reply.extend([0,0,1,arg as u8]);},
            55=>{self.app=true;self.reply.push_back(r1);},
            41 if app=>{self.idle=false;self.reply.push_back(0);},
            58=>{self.reply.push_back(r1);self.reply.extend([if self.idle{0x40}else{0xc0},0xff,0x80,0]);},
            16 if !self.idle=>self.reply.push_back(if arg==512{0}else{0x40}),
            9|10 if !self.idle=>{
                self.reply.push_back(0);let mut data=[0;16];
                if cmd==9{let size=self.blocks/1024-1;data[0]=0x40;data[3]=0x32;data[5]=0x59;data[7]=(size>>16)as u8&0x3f;data[8]=(size>>8)as u8;data[9]=size as u8;data[10]=0x7f;data[12]=0x0a;data[13]=0x40;}
                else{data[..15].copy_from_slice(&[0x03,b'P',b'N',b'S',b'I',b'M',b'S',b'D',0x10,0,0,0,1,0x01,0x21]);}
                data[15]=crc7(&data[..15]);self.data_reply(&data);
            }
            17 if !self.idle&&arg<self.blocks=>{
                self.reply.push_back(0);let data=self.data.get(&arg).map(|v|**v).unwrap_or([0;512]);self.data_reply(&data);self.reads+=1;
            }
            24 if !self.idle&&arg<self.blocks=>{self.reply.push_back(0);self.write=Some((arg,Vec::new()));},
            17|24 if !self.idle=>self.reply.push_back(0x20),
            13=>self.reply.extend([r1,0]),
            _=>self.reply.push_back(r1|4)
        }
    }
    fn byte(&mut self,b:u8)->u8{
        if let Some(v)=self.reply.pop_front(){return v}
        if let Some((block,buf))=&mut self.write{
            if buf.is_empty(){if b==0xfe{buf.push(b);}return 0xff}
            buf.push(b);
            if buf.len()==515{
                let mut data=[0;512];data.copy_from_slice(&buf[1..513]);
                self.data.insert(*block,Box::new(data));self.writes+=1;self.write=None;self.reply.extend([0x05,0x00,0xff]);
            }return 0xff
        }
        if !self.command.is_empty()||b&0xc0==0x40{self.command.push(b);if self.command.len()==6{self.execute();}}
        0xff
    }
}
impl PeripheralModel for Sd{
    fn spi_chip_select(&mut self,pin:u8,level:Option<bool>){if pin==self.cs&&level==Some(true){self.command.clear();self.reply.clear();self.write=None;}}
    fn spi_transfer(&mut self,tx:&[u8],rx:usize)->Vec<u8>{duplex(tx,rx,|b|self.byte(b))}
    fn state(&self)->Value{json!({"blocks":self.blocks,"idle":self.idle,"allocated_blocks":self.data.len(),"reads":self.reads,"writes":self.writes})}
}
#[cfg(test)]
mod tests{
    use super::*;
    fn bus()->Connection{Connection::Spi{host:2,sclk:10,mosi:11,miso:Some(12),cs:13}}
    #[test]fn nor_program_read_erase(){let mut n=nor(&bus(),json!({"type":"spi-nor","capacity_bytes":65536})).unwrap();assert_eq!(n.spi_transfer(&[0x9f],3),vec![0xef,0x40,16]);n.spi_transfer(&[6],0);n.spi_transfer(&[2,0,0,4,0x5a],0);assert_eq!(n.spi_transfer(&[3,0,0,4],1),vec![0x5a]);n.spi_transfer(&[6],0);n.spi_transfer(&[0x20,0,0,0],0);assert_eq!(n.spi_transfer(&[3,0,0,4],1),vec![0xff]);}
    #[test]fn sd_initializes_and_reads(){let mut d=sd(&bus(),json!({"type":"sd-spi","blocks":8192})).unwrap();assert_eq!(d.spi_transfer(&[0x40,0,0,0,0,0x95],1),vec![1]);assert_eq!(d.spi_transfer(&[0x48,0,0,1,0xaa,0x87],5),vec![1,0,0,1,0xaa]);d.spi_transfer(&[0x77,0,0,0,0,1],1);assert_eq!(d.spi_transfer(&[0x69,0x40,0,0,0,1],1),vec![0]);let data=d.spi_transfer(&[0x51,0,0,0,0,1],517);assert_eq!(&data[..3],&[0,0xff,0xfe]);assert!(data[3..515].iter().all(|&b|b==0));}
}
