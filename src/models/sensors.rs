//! Timed single-wire sensors, IMU register protocol and ADC voltage source.
use crate::{ComponentRegistry,DeviceRegistry};
use crate::components::{Component,Direction,Transition};
use crate::signal::{Drive,Level};
use crate::transport::{Connection,PeripheralModel};
use serde::Deserialize;
use serde_json::{json,Value};

type Signal=(u64,&'static str,Drive);
fn us(hz:u64,t:u64)->u64{((hz as u128*t as u128)/1_000_000).min(u64::MAX as u128)as u64}
fn number(v:Value,min:f64,max:f64)->Result<f64,String>{
    v.as_f64().filter(|n|n.is_finite()&&*n>=min&&*n<=max).ok_or_else(||format!("number must be in {min}..{max}"))
}
fn vector(v:Value,min:f64,max:f64)->Result<[f64;3],String>{
    let a:[f64;3]=serde_json::from_value(v).map_err(|e|e.to_string())?;
    if a.iter().all(|v|v.is_finite()&&*v>=min&&*v<=max){Ok(a)}else{Err(format!("axes must be in {min}..{max}"))}
}
pub(crate) fn register_digital(r:&mut ComponentRegistry){
    for n in ["dht11","dht22"]{r.register(n,dht).expect("unique DHT model");}
    r.register("ds18b20",ds).expect("unique one-wire model");
}
pub(crate) fn register_peripheral(r:&mut DeviceRegistry){
    r.register("mpu6050",mpu).expect("unique IMU model");
    r.register("voltage-source",voltage).expect("unique ADC model");
}
fn temperature()->f64{25.0}fn humidity()->f64{50.0}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct DhtConfig{#[serde(rename="type")]kind:String,#[serde(default="temperature")]temperature_c:f64,#[serde(default="humidity")]humidity_percent:f64}
struct Dht{wide:bool,temp:f64,humidity:f64,low:Option<u64>,busy:u64,responses:u64}
fn dht(v:Value)->Result<Box<dyn Component>,String>{
    let c:DhtConfig=serde_json::from_value(v).map_err(|e|e.to_string())?;
    let wide=c.kind=="dht22";let(lo,hi)=if wide{(-40.,80.)}else{(0.,50.)};
    Ok(Box::new(Dht{wide,temp:number(json!(c.temperature_c),lo,hi)?,humidity:number(json!(c.humidity_percent),0.,100.)?,low:None,busy:0,responses:0}))
}
impl Dht{
    fn payload(&self)->[u8;5]{
        let mut data=[0;5];
        if self.wide{
            let h=(self.humidity*10.).round()as u16;
            let t=(self.temp.abs()*10.).round()as u16|if self.temp<0.{0x8000}else{0};
            data[..2].copy_from_slice(&h.to_be_bytes());data[2..4].copy_from_slice(&t.to_be_bytes());
        }else{data[0]=self.humidity.round()as u8;data[2]=self.temp.round()as u8;}
        data[4]=data[..4].iter().fold(0u8,|a,b|a.wrapping_add(*b));data
    }
}
impl Component for Dht{
    fn terminals(&self)->&'static [(&'static str,Direction)]{&[("DATA",Direction::Bidirectional)]}
    fn receive(&mut self,_:&str,_:u64,_:bool,_:u64)->Vec<Transition>{Vec::new()}
    fn initial_drives(&self)->Vec<(&'static str,Drive)>{vec![("DATA",Drive::HighZ)]}
    fn receive_signal(&mut self,_:&str,cycle:u64,level:Level,hz:u64)->Vec<Signal>{
        if cycle<=self.busy&&self.responses!=0{return Vec::new()}
        if level==Level::Low{self.low=Some(cycle);return Vec::new()}
        if level!=Level::High{self.low=None;return Vec::new()}
        let Some(start)=self.low.take()else{return Vec::new()};
        if cycle.saturating_sub(start)<us(hz,if self.wide{1000}else{18000}){return Vec::new()}
        let mut t=cycle.saturating_add(us(hz,30));let mut edges=Vec::with_capacity(84);
        edges.push((t,"DATA",Drive::Low));t=t.saturating_add(us(hz,80));
        edges.push((t,"DATA",Drive::HighZ));t=t.saturating_add(us(hz,80));
        for b in self.payload(){for i in (0..8).rev(){
            edges.push((t,"DATA",Drive::Low));t=t.saturating_add(us(hz,50));
            edges.push((t,"DATA",Drive::HighZ));t=t.saturating_add(us(hz,if b&(1<<i)!=0{70}else{27}));
        }}
        edges.push((t,"DATA",Drive::Low));t=t.saturating_add(us(hz,50));edges.push((t,"DATA",Drive::HighZ));
        self.busy=t;self.responses=self.responses.saturating_add(1);edges
    }
    fn configure_signal(&mut self,key:&str,v:Value)->Result<Vec<(&'static str,Drive)>,String>{
        match key{"temperature_c"=>{let(lo,hi)=if self.wide{(-40.,80.)}else{(0.,50.)};self.temp=number(v,lo,hi)?},
        "humidity_percent"=>self.humidity=number(v,0.,100.)?,_=>return Err("unknown DHT parameter".into())}Ok(Vec::new())
    }
    fn state(&self)->Value{json!({"temperature_c":self.temp,"humidity_percent":self.humidity,"responses":self.responses})}
}

fn crc8(bytes:&[u8])->u8{
    let mut crc=0u8;for &b in bytes{let mut v=b;for _ in 0..8{let mix=(crc^v)&1;crc>>=1;if mix!=0{crc^=0x8c}v>>=1;}}crc
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct DsConfig{#[serde(rename="type")]_kind:String,#[serde(default="temperature")]temperature_c:f64}
enum Phase{Rom,Function,Match(usize),Search(u8,u8),WriteScratch(usize),Dormant}
struct Ds{
    temp:f64,converted:i16,convert_at:Option<u64>,low:Option<u64>,busy:u64,rom:[u8;8],phase:Phase,
    byte:u8,bits:u8,reply:std::collections::VecDeque<bool>,scratch:[u8;3],conversions:u64,
}
fn ds(v:Value)->Result<Box<dyn Component>,String>{
    let c:DsConfig=serde_json::from_value(v).map_err(|e|e.to_string())?;
    let mut rom=[0x28,1,2,3,4,5,6,0];rom[7]=crc8(&rom[..7]);
    Ok(Box::new(Ds{temp:number(json!(c.temperature_c),-55.,125.)?,converted:85*16,convert_at:None,low:None,busy:0,rom,phase:Phase::Rom,byte:0,bits:0,reply:Default::default(),scratch:[75,70,0x7f],conversions:0}))
}
impl Ds{
    fn queue(&mut self,data:&[u8]){self.reply.extend(data.iter().flat_map(|&b|(0..8).map(move|i|b&(1<<i)!=0)));}
    fn complete(&mut self,t:u64){
        if self.convert_at.is_some_and(|at|t>=at){self.converted=(self.temp*16.).round()as i16;self.convert_at=None;self.conversions+=1;}
    }
    fn pulse(&mut self,t:u64,hz:u64,delay:u64,length:u64)->Vec<Signal>{
        let start=t.saturating_add(us(hz,delay));let end=start.saturating_add(us(hz,length));
        self.busy=end;vec![(start,"DQ",Drive::Low),(end,"DQ",Drive::HighZ)]
    }
    fn command(&mut self,b:u8,t:u64,hz:u64){
        match self.phase{
            Phase::Rom=>match b{
                0xcc=>self.phase=Phase::Function,
                0x33=>{let rom=self.rom;self.queue(&rom);self.phase=Phase::Dormant;},
                0x55=>self.phase=Phase::Match(0),
                0xf0=>self.phase=Phase::Search(0,0),
                _=>self.phase=Phase::Dormant,
            },
            Phase::Match(n)=>self.phase=if self.rom[n]!=b{Phase::Dormant}else if n==7{Phase::Function}else{Phase::Match(n+1)},
            Phase::Function=>match b{
                0x44=>{let ms=match(self.scratch[2]>>5)&3{0=>94,1=>188,2=>375,_=>750};self.convert_at=Some(t.saturating_add(us(hz,ms*1000)));},
                0xbe=>{self.complete(t);let raw=self.converted&(!0i16<<(3-((self.scratch[2]>>5)&3)));let mut s=[0;9];s[..2].copy_from_slice(&raw.to_le_bytes());s[2..5].copy_from_slice(&self.scratch);s[5]=0xff;s[6]=0x0c;s[7]=0x10;s[8]=crc8(&s[..8]);self.queue(&s);},
                0x4e=>self.phase=Phase::WriteScratch(0),
                0xb4=>self.reply.push_back(true),
                _=>self.phase=Phase::Dormant,
            },
            Phase::WriteScratch(n)=>{self.scratch[n]=if n==2{(b&0x60)|0x1f}else{b};self.phase=if n==2{Phase::Function}else{Phase::WriteScratch(n+1)};},
            _=>{}
        }
    }
}
impl Component for Ds{
    fn terminals(&self)->&'static [(&'static str,Direction)]{&[("DQ",Direction::Bidirectional)]}
    fn receive(&mut self,_:&str,_:u64,_:bool,_:u64)->Vec<Transition>{Vec::new()}
    fn initial_drives(&self)->Vec<(&'static str,Drive)>{vec![("DQ",Drive::HighZ)]}
    fn receive_signal(&mut self,_:&str,t:u64,level:Level,hz:u64)->Vec<Signal>{
        if self.busy!=0&&t<=self.busy{return Vec::new()}
        self.complete(t);
        if level==Level::Low{self.low=Some(t);return Vec::new()}
        if level!=Level::High{self.low=None;return Vec::new()}
        let Some(start)=self.low.take()else{return Vec::new()};let duration=t.saturating_sub(start);
        if duration>=us(hz,480){
            self.phase=Phase::Rom;self.byte=0;self.bits=0;self.reply.clear();
            return self.pulse(t,hz,30,120)
        }
        let one=duration<us(hz,15);
        if let Phase::Search(bit,slot)=self.phase{
            let value=(self.rom[(bit/8)as usize]>>(bit%8))&1!=0;
            if slot==2{self.phase=if one!=value{Phase::Dormant}else if bit==63{Phase::Function}else{Phase::Search(bit+1,0)};return Vec::new()}
            self.phase=Phase::Search(bit,slot+1);
            if value^(slot==1){return Vec::new()}return self.pulse(t,hz,0,45)
        }
        if let Some(bit)=self.reply.pop_front(){if bit{return Vec::new()}return self.pulse(t,hz,0,45)}
        if matches!(self.phase,Phase::Function)&&self.convert_at.is_some()&&one{return self.pulse(t,hz,0,45)}
        if matches!(self.phase,Phase::Dormant){return Vec::new()}
        if one{self.byte|=1<<self.bits}self.bits+=1;
        if self.bits==8{let b=self.byte;self.byte=0;self.bits=0;self.command(b,t,hz);}
        Vec::new()
    }
    fn configure_signal(&mut self,key:&str,v:Value)->Result<Vec<(&'static str,Drive)>,String>{
        if key!="temperature_c"{return Err("unknown DS18B20 parameter".into())}
        self.temp=number(v,-55.,125.)?;Ok(Vec::new())
    }
    fn state(&self)->Value{json!({"temperature_c":self.temp,"converted_c":self.converted as f64/16.,"rom":self.rom,"conversions":self.conversions})}
}

fn gravity()->[f64;3]{[0.,0.,1.]}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct MpuConfig{#[serde(rename="type")]_kind:String,#[serde(default="gravity")]acceleration_g:[f64;3],#[serde(default)]gyro_dps:[f64;3],#[serde(default="temperature")]temperature_c:f64}
struct Mpu{accel:[f64;3],gyro:[f64;3],temp:f64,registers:[u8;128],pointer:u8,address_next:bool}
fn mpu(connection:&Connection,v:Value)->Result<Box<dyn PeripheralModel>,String>{
    if !matches!(connection,Connection::I2c{address:0x68|0x69,..}){return Err("MPU6050 requires I2C address 0x68 or 0x69".into())}
    let c:MpuConfig=serde_json::from_value(v).map_err(|e|e.to_string())?;
    let mut m=Mpu{accel:vector(json!(c.acceleration_g),-16.,16.)?,gyro:vector(json!(c.gyro_dps),-2000.,2000.)?,temp:number(json!(c.temperature_c),-40.,85.)?,registers:[0;128],pointer:0,address_next:true};
    m.reset_registers();Ok(Box::new(m))
}
impl Mpu{
    fn reset_registers(&mut self){self.registers=[0;128];self.registers[0x6b]=0x40;self.registers[0x75]=0x68;}
    fn reading(&self)->[u8;14]{
        let accel_scale=[16384.,8192.,4096.,2048.][((self.registers[0x1c]>>3)&3)as usize];
        let gyro_scale=[131.,65.5,32.8,16.4][((self.registers[0x1b]>>3)&3)as usize];
        let to_word=|v:f64|v.round().clamp(-32768.,32767.)as i16;
        let mut b=[0;14];for i in 0..3{b[2*i..2*i+2].copy_from_slice(&to_word(self.accel[i]*accel_scale).to_be_bytes());b[8+2*i..10+2*i].copy_from_slice(&to_word(self.gyro[i]*gyro_scale).to_be_bytes());}
        b[6..8].copy_from_slice(&to_word((self.temp-36.53)*340.).to_be_bytes());b
    }
}
impl PeripheralModel for Mpu{
    fn i2c_start(&mut self,read:bool)->bool{self.address_next=!read;true}
    fn i2c_write(&mut self,b:u8)->bool{
        if self.address_next{self.pointer=b&0x7f;self.address_next=false;}else{
            let p=self.pointer as usize;
            if p==0x6b&&b&0x80!=0{self.reset_registers();}
            else if !(0x3a..=0x48).contains(&p)&&p!=0x75{self.registers[p]=b;}
            self.pointer=self.pointer.wrapping_add(1)&0x7f;
        }true
    }
    fn i2c_read(&mut self)->u8{
        let p=self.pointer as usize;self.pointer=self.pointer.wrapping_add(1)&0x7f;
        if (0x3b..=0x48).contains(&p){self.reading()[p-0x3b]}
        else if p==0x3a{u8::from(self.registers[0x6b]&0x40==0)}else{self.registers[p]}
    }
    fn configure(&mut self,key:&str,v:Value)->Result<(),String>{
        match key{"acceleration_g"=>self.accel=vector(v,-16.,16.)?,"gyro_dps"=>self.gyro=vector(v,-2000.,2000.)?,"temperature_c"=>self.temp=number(v,-40.,85.)?,_=>return Err("unknown MPU6050 parameter".into())}Ok(())
    }
    fn state(&self)->Value{json!({"acceleration_g":self.accel,"gyro_dps":self.gyro,"temperature_c":self.temp,"sleep":self.registers[0x6b]&0x40!=0,"accel_config":self.registers[0x1c],"gyro_config":self.registers[0x1b]})}
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct VoltageConfig{#[serde(rename="type")]_kind:String,volts:f64}
struct Voltage{volts:f32,observation:Option<(u64,u16)>}
fn voltage(c:&Connection,v:Value)->Result<Box<dyn PeripheralModel>,String>{
    if !matches!(c,Connection::Adc{..}){return Err("voltage source requires ADC".into())}
    let c:VoltageConfig=serde_json::from_value(v).map_err(|e|e.to_string())?;
    Ok(Box::new(Voltage{volts:number(json!(c.volts),0.,3.3)?as f32,observation:None}))
}
impl PeripheralModel for Voltage{
    fn analog_voltage(&self)->Option<f32>{Some(self.volts)}
    fn configure(&mut self,k:&str,v:Value)->Result<(),String>{if k!="volts"{return Err("unknown voltage parameter".into())}self.volts=number(v,0.,3.3)?as f32;Ok(())}
    fn sample_adc(&mut self,g:u64,r:u16){self.observation=Some((g,r));}
    fn state(&self)->Value{json!({"volts":self.volts,"observation":self.observation})}
}
#[cfg(test)]
mod tests{
    use super::*;
    #[test]fn dht22_wire_timing(){let mut d=dht(json!({"type":"dht22","temperature_c":-12.3,"humidity_percent":45.6})).unwrap();d.receive_signal("DATA",0,Level::Low,1_000_000);let edges=d.receive_signal("DATA",1100,Level::High,1_000_000);assert_eq!(edges.len(),84);assert_eq!(edges[0],(1130,"DATA",Drive::Low));assert_eq!(edges[1].0,1210);}
    #[test]fn onewire_reset_presence(){let mut d=ds(json!({"type":"ds18b20"})).unwrap();d.receive_signal("DQ",0,Level::Low,1_000_000);assert_eq!(d.receive_signal("DQ",500,Level::High,1_000_000),vec![(530,"DQ",Drive::Low),(650,"DQ",Drive::HighZ)]);assert_eq!(crc8(&[0x50,0x05,0x4b,0x46,0x7f,0xff,0x0c,0x10]),0x1c);}
    #[test]fn imu_identity_and_axis(){let c=Connection::I2c{bus:0,address:0x68,sda:8,scl:9};let mut m=mpu(&c,json!({"type":"mpu6050"})).unwrap();m.i2c_start(false);m.i2c_write(0x75);m.i2c_start(true);assert_eq!(m.i2c_read(),0x68);m.i2c_start(false);m.i2c_write(0x3f);m.i2c_start(true);assert_eq!([m.i2c_read(),m.i2c_read()],[0x40,0]);}
}
