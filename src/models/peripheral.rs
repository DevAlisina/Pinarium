use crate::transport::{Connection,DeviceRegistry,PeripheralModel};
use esp_periph::i2c::I2cDevice;
use esp_soc::devices::{self, gpio_expander::{GpioExpander,GpioExpanderKind}};
use serde::Deserialize;
use serde_json::{json,Value};
use std::{collections::VecDeque,sync::{Arc,Mutex,atomic::Ordering}};
use esp_soc::devices::{adxl345::Adxl345 as AccelDevice,imu_motion::ImuMotion};

pub(crate) fn register(registry:&mut DeviceRegistry){
    for name in ["tmp102","max30205","bmp180","bmp280","aht20","aht21","sht21","htu21d","si7021","tcs34725","adxl345","pcf8574","pcf8574a","mcp23008","mcp23017","ssd1306","ws2812","potentiometer","photoresistor","max7219","24c02","uart-loopback"]{
        registry.register(name,build).expect("unique peripheral model");
    }
}
fn temperature()->f64{25.0}
fn humidity()->f64{50.0}
fn pressure()->f64{101325.0}
fn raw_t()->u32{519888}
fn raw_p()->u32{415148}
fn inputs()->u16{65535}
fn count()->usize{8}
fn midpoint()->f64{0.5}
fn gravity()->[f64;3]{[0.0,0.0,1.0]}
#[derive(Deserialize)]
#[serde(tag="type",rename_all="kebab-case",deny_unknown_fields)]
enum Config{
    Tmp102{#[serde(default="temperature")] temperature_c:f64},
    Max30205{#[serde(default="temperature")] temperature_c:f64},
    Bmp180{#[serde(default="temperature")] temperature_c:f64,#[serde(default="pressure")] pressure_pa:f64},
    Bmp280{#[serde(default="raw_t")] raw_temperature:u32,#[serde(default="raw_p")] raw_pressure:u32},
    Aht20{#[serde(default="temperature")] temperature_c:f64,#[serde(default="humidity")] humidity_percent:f64},
    Aht21{#[serde(default="temperature")] temperature_c:f64,#[serde(default="humidity")] humidity_percent:f64},
    Sht21{#[serde(default="temperature")] temperature_c:f64,#[serde(default="humidity")] humidity_percent:f64},
    Htu21d{#[serde(default="temperature")] temperature_c:f64,#[serde(default="humidity")] humidity_percent:f64},
    Si7021{#[serde(default="temperature")] temperature_c:f64,#[serde(default="humidity")] humidity_percent:f64},
    Tcs34725{#[serde(default)] rgbc:[u16;4]},
    Adxl345{#[serde(default="gravity")] acceleration_g:[f64;3]},
    Pcf8574{#[serde(default="inputs")] inputs:u16},
    Pcf8574a{#[serde(default="inputs")] inputs:u16},
    Mcp23008{#[serde(default="inputs")] inputs:u16},
    Mcp23017{#[serde(default="inputs")] inputs:u16},
    Ssd1306,
    Ws2812{#[serde(default="count")] count:usize},
    Potentiometer{#[serde(default="midpoint")] position:f64},
    Photoresistor{#[serde(default="midpoint")] light:f64},
    Max7219,
    #[serde(rename="24c02")] Eeprom{#[serde(default)] data:Vec<u8>},
    UartLoopback,
}
fn finite(n:f64,min:f64,max:f64)->Result<f64,String>{if n.is_finite()&&(min..=max).contains(&n){Ok(n)}else{Err(format!("value must be in {min}..={max}"))}}
fn number(v:Value,min:f64,max:f64)->Result<f64,String>{finite(v.as_f64().ok_or("expected number")?,min,max)}
fn integer(v:Value,max:u64)->Result<u64,String>{v.as_u64().filter(|n|*n<=max).ok_or_else(||format!("expected integer 0..={max}"))}
fn decode<T:serde::de::DeserializeOwned>(v:Value)->Result<T,String>{serde_json::from_value(v).map_err(|e|e.to_string())}

struct I2cModel<T>{device:T,state:fn(&T)->Value,configure:fn(&mut T,&str,Value)->Result<(),String>}
impl<T:I2cDevice> PeripheralModel for I2cModel<T>{
    fn state(&self)->Value{(self.state)(&self.device)}
    fn configure(&mut self,k:&str,v:Value)->Result<(),String>{(self.configure)(&mut self.device,k,v)}
    fn i2c_start(&mut self,r:bool)->bool{self.device.start(r)}
    fn i2c_write(&mut self,b:u8)->bool{self.device.write(b)}
    fn i2c_read(&mut self)->u8{self.device.read()}
    fn i2c_stop(&mut self){self.device.stop()}
}
fn wrap<T:I2cDevice+'static>(device:T,state:fn(&T)->Value,configure:fn(&mut T,&str,Value)->Result<(),String>)->Box<dyn PeripheralModel>{Box::new(I2cModel{device,state,configure})}

fn thermometer(mut d:devices::PointerThermometer,t:f64)->Result<Box<dyn PeripheralModel>,String>{
    d.set_temperature(finite(t,-55.0,125.0)?);
    Ok(wrap(d,|d|json!({"temperature_c":d.temperature()}),|d,k,v|{if k!="temperature_c"{return Err("unknown thermometer parameter".into())}d.set_temperature(number(v,-55.0,125.0)?);Ok(())}))
}
fn bmp180(t:f64,p:f64)->Result<Box<dyn PeripheralModel>,String>{
    let mut d=devices::Bmp180::new();d.set_reading(finite(t,-40.0,85.0)?,finite(p,30000.0,110000.0)?);
    Ok(wrap(d,|d|{let(t,p)=d.reading();json!({"temperature_c":t,"pressure_pa":p})},|d,k,v|{let(mut t,mut p)=d.reading();match k{"temperature_c"=>t=number(v,-40.0,85.0)?,"pressure_pa"=>p=number(v,30000.0,110000.0)?,_=>return Err("unknown pressure sensor parameter".into())}d.set_reading(t,p);Ok(())}))
}
struct Pressure{device:devices::Bmp280,t:u32,p:u32}
impl PeripheralModel for Pressure{
    fn state(&self)->Value{let(t,p)=self.device.compensate();json!({"raw_temperature":self.t,"raw_pressure":self.p,"compensated_temperature":t,"compensated_pressure":p})}
    fn configure(&mut self,k:&str,v:Value)->Result<(),String>{let n=integer(v,0xfffff)? as u32;match k{"raw_temperature"=>self.t=n,"raw_pressure"=>self.p=n,_=>return Err("unknown pressure sensor parameter".into())}self.device.set_raw(self.t,self.p);Ok(())}
    fn i2c_start(&mut self,r:bool)->bool{self.device.start(r)}
    fn i2c_write(&mut self,b:u8)->bool{self.device.write(b)}
    fn i2c_read(&mut self)->u8{self.device.read()}
    fn i2c_stop(&mut self){self.device.stop()}
}
fn environment<T:I2cDevice+'static>(mut d:T,t:f64,h:f64,set:fn(&mut T,f32,f32),get:fn(&T)->(f32,f32))->Result<Box<dyn PeripheralModel>,String>{
    set(&mut d,finite(t,-40.0,85.0)? as f32,finite(h,0.0,100.0)? as f32);
    Ok(Box::new(Environment{device:d,set,get}))
}
struct Environment<T>{device:T,set:fn(&mut T,f32,f32),get:fn(&T)->(f32,f32)}
impl<T:I2cDevice> PeripheralModel for Environment<T>{
    fn state(&self)->Value{let(t,h)=(self.get)(&self.device);json!({"temperature_c":t,"humidity_percent":h})}
    fn configure(&mut self,k:&str,v:Value)->Result<(),String>{let(mut t,mut h)=(self.get)(&self.device);match k{"temperature_c"=>t=number(v,-40.0,85.0)? as f32,"humidity_percent"=>h=number(v,0.0,100.0)? as f32,_=>return Err("unknown environment sensor parameter".into())};(self.set)(&mut self.device,t,h);Ok(())}
    fn i2c_start(&mut self,r:bool)->bool{self.device.start(r)}
    fn i2c_write(&mut self,b:u8)->bool{self.device.write(b)}
    fn i2c_read(&mut self)->u8{self.device.read()}
    fn i2c_stop(&mut self){self.device.stop()}
}
fn aht(t:f64,h:f64)->Result<Box<dyn PeripheralModel>,String>{environment(devices::Aht20::new(),t,h,devices::Aht20::set_reading,devices::Aht20::reading)}
fn sht(kind:devices::Sht2xVariant,t:f64,h:f64)->Result<Box<dyn PeripheralModel>,String>{environment(devices::Sht2x::new(kind),t,h,devices::Sht2x::set_reading,devices::Sht2x::reading)}
fn color(c:[u16;4])->Box<dyn PeripheralModel>{
    let mut d=devices::Tcs34725::new();d.set_rgbc(c[0],c[1],c[2],c[3]);
    wrap(d,|d|json!({"rgbc":d.rgbc()}),|d,k,v|{if k!="rgbc"{return Err("unknown color sensor parameter".into())}let c:[u16;4]=decode(v)?;d.set_rgbc(c[0],c[1],c[2],c[3]);Ok(())})
}
fn expander(kind:GpioExpanderKind,input:u16)->Box<dyn PeripheralModel>{
    let d=GpioExpander::new(kind);d.set_inputs(input);
    wrap(d,|d|{let p=d.pins.lock().unwrap_or_else(|e|e.into_inner());json!({"inputs":p.input,"levels":p.levels,"driven":p.driven})},|d,k,v|{if k!="inputs"{return Err("unknown expander parameter".into())}d.set_inputs(integer(v,65535)? as u16);Ok(())})
}
struct Accelerometer {device:AccelDevice,motion:Arc<ImuMotion>,acceleration:[f64;3]}
impl Accelerometer{
    fn new(acceleration:[f64;3])->Result<Self,String>{
        for n in acceleration{finite(n,-16.0,16.0)?;}
        let motion=Arc::new(ImuMotion::default());
        let mut device=AccelDevice::new(motion.clone(),1_000_000_000);
        device.set_acceleration(acceleration);
        Ok(Self{device,motion,acceleration})
    }
}
impl PeripheralModel for Accelerometer{
    fn state(&self)->Value{json!({"acceleration_g":self.acceleration})}
    fn configure(&mut self,k:&str,v:Value)->Result<(),String>{
        if k!="acceleration_g"{return Err("unknown accelerometer parameter".into())}
        let values:[f64;3]=decode(v)?;
        for n in values{finite(n,-16.0,16.0)?;}
        self.device.set_acceleration(values);self.acceleration=values;Ok(())
    }
    fn uses_clock(&self)->bool{true}
    fn set_clock_hz(&mut self,hz:u64){self.device=AccelDevice::new(self.motion.clone(),hz);self.device.set_acceleration(self.acceleration);}
    fn advance_to(&mut self,cycle:u64){self.motion.cycle.store(cycle,Ordering::Relaxed);}
    fn i2c_start(&mut self,r:bool)->bool{self.device.start(r)}
    fn i2c_write(&mut self,b:u8)->bool{self.device.write(b)}
    fn i2c_read(&mut self)->u8{self.device.read()}
    fn i2c_stop(&mut self){self.device.stop()}
}
struct Oled{device:devices::Ssd1306,shared:devices::Ssd1306Shared}
impl PeripheralModel for Oled{
    fn state(&self)->Value{let s=self.shared.lock().unwrap_or_else(|e|e.into_inner());json!({"width":128,"height":s.rows,"on":s.on,"invert":s.invert,"version":s.version,"format":"rgb565","pixels":s.rgb565(128)})}
    fn i2c_start(&mut self,r:bool)->bool{self.device.start(r)}
    fn i2c_write(&mut self,b:u8)->bool{self.device.write(b)}
    fn i2c_read(&mut self)->u8{self.device.read()}
    fn i2c_stop(&mut self){self.device.stop()}
}
struct Strip(devices::Ws2812Chain);
impl PeripheralModel for Strip{
    fn rmt_frame(&mut self,bits:&[bool]){self.0.from_bits(bits);}
    fn state(&self)->Value{json!({"rgb":self.0.leds,"updates":self.0.updates})}
}
struct Analog{key:&'static str,value:f64,observation:Option<(u64,u16)>}
impl PeripheralModel for Analog{
    fn state(&self)->Value{let mut v=json!({"raw":self.adc_raw(),"observation":self.observation});v[self.key]=json!(self.value);v}
    fn configure(&mut self,k:&str,v:Value)->Result<(),String>{if k!=self.key{return Err("unknown analog parameter".into())}self.value=number(v,0.0,1.0)?;Ok(())}
    fn adc_raw(&self)->Option<u16>{Some((self.value*4095.0).round() as u16)}
    fn sample_adc(&mut self,g:u64,r:u16){self.observation=Some((g,r));}
}
struct Matrix{digits:[u8;8],decode:u8,intensity:u8,scan:u8,shutdown:bool,test:bool}
impl PeripheralModel for Matrix{
    fn spi_transfer(&mut self,tx:&[u8],rx:usize)->Vec<u8>{
        if tx.len()>=2{let a=tx[tx.len()-2]&15;let b=tx[tx.len()-1];match a{1..=8=>self.digits[(a-1) as usize]=b,9=>self.decode=b,10=>self.intensity=b&15,11=>self.scan=b&7,12=>self.shutdown=b&1==0,15=>self.test=b&1!=0,_=>{}}}vec![0xff;rx]
    }
    fn state(&self)->Value{json!({"digits":self.digits,"decode_mode":self.decode,"intensity":self.intensity,"scan_limit":self.scan,"shutdown":self.shutdown,"display_test":self.test})}
}
struct Eeprom{data:[u8;256],pointer:u8,first:bool,page:u8}
impl PeripheralModel for Eeprom{
    fn state(&self)->Value{json!({"data":self.data.to_vec(),"pointer":self.pointer})}
    fn i2c_start(&mut self,r:bool)->bool{self.first=!r;true}
    fn i2c_write(&mut self,b:u8)->bool{if self.first{self.pointer=b;self.page=b&!7;self.first=false;}else{self.data[self.pointer as usize]=b;self.pointer=self.page|(self.pointer.wrapping_add(1)&7);}true}
    fn i2c_read(&mut self)->u8{let b=self.data[self.pointer as usize];self.pointer=self.pointer.wrapping_add(1);b}
}
struct Loopback{queue:VecDeque<u8>,dropped:u64}
impl PeripheralModel for Loopback{
    fn uart_tx(&mut self,b:u8){if self.queue.len()<65536{self.queue.push_back(b);}else{self.dropped=self.dropped.saturating_add(1);}}
    fn uart_rx(&mut self,limit:usize)->Vec<u8>{let n=limit.min(self.queue.len());self.queue.drain(..n).collect()}
    fn state(&self)->Value{json!({"queued":self.queue.len(),"dropped":self.dropped})}
}
fn build(connection:&Connection,value:Value)->Result<Box<dyn PeripheralModel>,String>{
    let c:Config=decode(value)?;
    use Config::*;
    match (connection,c){
        (Connection::I2c{address,..},Tmp102{temperature_c}) if (0x48..=0x4b).contains(address)=>thermometer(devices::PointerThermometer::tmp102(),temperature_c),
        (Connection::I2c{address,..},Max30205{temperature_c}) if (0x48..=0x4f).contains(address)=>thermometer(devices::PointerThermometer::max30205(),temperature_c),
        (Connection::I2c{address:0x77,..},Bmp180{temperature_c,pressure_pa})=>bmp180(temperature_c,pressure_pa),
        (Connection::I2c{address,..},Bmp280{raw_temperature:t,raw_pressure:p}) if matches!(*address,0x76|0x77)&&t<=0xfffff&&p<=0xfffff=>{let mut device=devices::Bmp280::new();device.set_raw(t,p);Ok(Box::new(Pressure{device,t,p}))},
        (Connection::I2c{address:0x38,..},Aht20{temperature_c,humidity_percent}|Aht21{temperature_c,humidity_percent})=>aht(temperature_c,humidity_percent),
        (Connection::I2c{address:0x40,..},Sht21{temperature_c,humidity_percent})=>sht(devices::Sht2xVariant::Sht21,temperature_c,humidity_percent),
        (Connection::I2c{address:0x40,..},Htu21d{temperature_c,humidity_percent})=>sht(devices::Sht2xVariant::Htu21d,temperature_c,humidity_percent),
        (Connection::I2c{address:0x40,..},Si7021{temperature_c,humidity_percent})=>sht(devices::Sht2xVariant::Si7021,temperature_c,humidity_percent),
        (Connection::I2c{address:0x29,..},Tcs34725{rgbc})=>Ok(color(rgbc)),
        (Connection::I2c{address,..},Adxl345{acceleration_g}) if matches!(*address,0x1d|0x53)=>Ok(Box::new(Accelerometer::new(acceleration_g)?)),
        (Connection::I2c{address,..},Pcf8574{inputs}) if (0x20..=0x27).contains(address)=>Ok(expander(GpioExpanderKind::Pcf8574,inputs)),
        (Connection::I2c{address,..},Pcf8574a{inputs}) if (0x38..=0x3f).contains(address)=>Ok(expander(GpioExpanderKind::Pcf8574a,inputs)),
        (Connection::I2c{address,..},Mcp23008{inputs}) if (0x20..=0x27).contains(address)=>Ok(expander(GpioExpanderKind::Mcp23008,inputs)),
        (Connection::I2c{address,..},Mcp23017{inputs}) if (0x20..=0x27).contains(address)=>Ok(expander(GpioExpanderKind::Mcp23017,inputs)),
        (Connection::I2c{address,..},Ssd1306) if matches!(*address,0x3c|0x3d)=>{let shared=Arc::new(Mutex::new(devices::Ssd1306State::default()));Ok(Box::new(Oled{device:devices::Ssd1306::new(shared.clone()),shared}))},
        (Connection::Rmt{..},Ws2812{count}) if (1..=1024).contains(&count)=>Ok(Box::new(Strip(devices::Ws2812Chain::new(count)))),
        (Connection::Adc{..},Potentiometer{position})=>Ok(Box::new(Analog{key:"position",value:finite(position,0.0,1.0)?,observation:None})),
        (Connection::Adc{..},Photoresistor{light})=>Ok(Box::new(Analog{key:"light",value:finite(light,0.0,1.0)?,observation:None})),
        (Connection::Spi{..},Max7219)=>Ok(Box::new(Matrix{digits:[0;8],decode:0,intensity:0,scan:0,shutdown:true,test:false})),
        (Connection::I2c{address,..},Eeprom{data}) if (0x50..=0x57).contains(address)&&data.len()<=256=>{let mut memory=[0xff;256];memory[..data.len()].copy_from_slice(&data);Ok(Box::new(self::Eeprom{data:memory,pointer:0,first:true,page:0}))},
        (Connection::Uart{..},UartLoopback)=>Ok(Box::new(Loopback{queue:VecDeque::new(),dropped:0})),
        _=>Err("incompatible connection, address or model configuration".into()),
    }
}

#[cfg(test)]
mod tests{
    use super::*;
    fn i2c(a:u8)->Connection{Connection::I2c{bus:0,address:a,sda:8,scl:9}}
    #[test]fn thermometer_wire_format(){let mut d=build(&i2c(0x48),json!({"type":"tmp102","temperature_c":25.0})).unwrap();assert!(d.i2c_start(false));assert!(d.i2c_write(0));assert!(d.i2c_start(true));assert_eq!([d.i2c_read(),d.i2c_read()],[0x19,0]);assert!(d.configure("temperature_c",json!(999)).is_err());}
    #[test]fn pressure_identity(){let mut d=build(&i2c(0x76),json!({"type":"bmp280"})).unwrap();d.i2c_start(false);d.i2c_write(0xd0);d.i2c_start(true);assert_eq!(d.i2c_read(),0x58);}
    #[test]fn oled_pixels(){let mut d=build(&i2c(0x3c),json!({"type":"ssd1306"})).unwrap();d.i2c_start(false);for b in [0,0xaf]{d.i2c_write(b);}d.i2c_stop();d.i2c_start(false);for b in [0x40,1]{d.i2c_write(b);}d.i2c_stop();let s=d.state();assert_eq!(s["on"],true);assert!(s["pixels"].as_array().unwrap().iter().any(|p|*p==65535));}
    #[test]fn ws2812_grb(){let mut d=build(&Connection::Rmt{pin:21},json!({"type":"ws2812","count":1})).unwrap();let bits:Vec<bool>=[2u8,1,3].iter().flat_map(|b|(0..8).rev().map(move|i|b&(1<<i)!=0)).collect();d.rmt_frame(&bits);assert_eq!(d.state()["rgb"],json!([[1,2,3]]));}
    #[test]fn analog_and_eeprom(){let mut d=build(&Connection::Adc{pin:1},json!({"type":"potentiometer","position":0.5})).unwrap();assert_eq!(d.adc_raw(),Some(2048));assert!(d.configure("position",json!(1.1)).is_err());let mut m=build(&i2c(0x50),json!({"type":"24c02"})).unwrap();m.i2c_start(false);m.i2c_write(7);m.i2c_write(17);m.i2c_write(19);m.i2c_start(false);m.i2c_write(0);m.i2c_start(true);assert_eq!(m.i2c_read(),19);}
    #[test]fn spi_matrix_and_loopback(){let mut m=build(&Connection::Spi{host:2,sclk:10,mosi:11,miso:None,cs:13},json!({"type":"max7219"})).unwrap();m.spi_transfer(&[1,42],0);assert_eq!(m.state()["digits"][0],42);let mut u=build(&Connection::Uart{tx:17,rx:18,baud:115200},json!({"type":"uart-loopback"})).unwrap();u.uart_tx(23);assert_eq!(u.uart_rx(1),vec![23]);}
    #[test]fn accelerometer_guest_time(){let mut d=build(&i2c(0x53),json!({"type":"adxl345","acceleration_g":[0.0,0.0,1.0]})).unwrap();assert!(d.uses_clock());d.set_clock_hz(160_000_000);d.i2c_start(false);d.i2c_write(0x2d);d.i2c_write(8);d.advance_to(160_000_000);d.i2c_start(false);d.i2c_write(0x36);d.i2c_start(true);assert_eq!(i16::from_le_bytes([d.i2c_read(),d.i2c_read()]),256);}
    #[test]fn rejects_wrong_address(){assert!(build(&i2c(0x50),json!({"type":"ssd1306"})).is_err());}
}
