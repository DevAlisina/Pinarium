//! Routed peripheral endpoints and host-extensible device models.
use crate::events::SharedEvents;
use crate::backend::Chip;
use esp_periph::i2c::I2cDevice;
use esp_soc::{board::SpiPins, uart::{UartInput, UartRoute}, SocBus};
use serde::Deserialize;
use serde_json::{json, Value};
use std::{cell::{Cell, RefCell}, collections::{BTreeMap, BTreeSet, VecDeque}, rc::Rc};

const MAX_BUFFER: usize = 65536;
const EVENT_BYTES: usize = 256;

#[derive(Debug, Clone, Deserialize)]
#[serde(tag = "type", rename_all = "kebab-case", deny_unknown_fields)]
pub enum Connection {
    I2c { bus: u8, address: u8, sda: u8, scl: u8 },
    Spi { host: u8, sclk: u8, mosi: u8, miso: Option<u8>, cs: u8 },
    Uart { tx: u8, rx: u8, baud: u32 },
    Rmt { pin: u8 },
    Adc { pin: u8 },
    Pwm { pin: u8 },
}

impl Connection{
    pub(crate) fn pins(&self)->Vec<u8>{match *self{
        Self::I2c{sda,scl,..}=>vec![sda,scl],
        Self::Spi{sclk,mosi,miso,cs,..}=>[Some(sclk),Some(mosi),miso,Some(cs)].into_iter().flatten().collect(),
        Self::Uart{tx,rx,..}=>vec![tx,rx],
        Self::Rmt{pin}|Self::Adc{pin}|Self::Pwm{pin}=>vec![pin],
    }}
}
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PeripheralConfig {
    pub id: String,
    pub connection: Connection,
    #[serde(default)]
    pub model: Value,
}

pub trait PeripheralModel {
    fn state(&self) -> Value { Value::Null }
    fn configure(&mut self, _key: &str, _value: Value) -> Result<(), String> { Err("unsupported parameter".into()) }
    fn i2c_start(&mut self, _read: bool) -> bool { false }
    fn i2c_write(&mut self, _byte: u8) -> bool { false }
    fn i2c_read(&mut self) -> u8 { 0xff }
    fn i2c_stop(&mut self) {}
    fn spi_transfer(&mut self, _tx: &[u8], rx_len: usize) -> Vec<u8> { vec![0xff; rx_len] }
    fn uart_tx(&mut self, _byte: u8) {}
    fn uart_rx(&mut self, _limit: usize) -> Vec<u8> { Vec::new() }
    fn rmt_frame(&mut self, _bits: &[bool]) {}
    fn adc_raw(&self) -> Option<u16> { None }
    fn analog_voltage(&self)->Option<f32>{None}
    fn control_pins(&self)->Vec<u8>{Vec::new()}
    fn gpio_control(&mut self,_pin:u8,_level:Option<bool>){}
    fn spi_chip_select(&mut self,_pin:u8,_level:Option<bool>){}
    fn sample_adc(&mut self, _generation: u64, _raw: u16) {}
    fn sample_pwm(&mut self, _signal: Option<(f64, u32)>) {}
    fn guest_reset(&mut self) {}
    fn uses_clock(&self) -> bool { false }
    /// Called once before a model is attached to the guest.
    fn set_clock_hz(&mut self, _hz: u64) {}
    fn advance_to(&mut self, _cycle: u64) {}
}

type Factory = Rc<dyn Fn(&Connection, Value) -> Result<Box<dyn PeripheralModel>, String>>;
#[derive(Clone)]
pub struct DeviceRegistry { factories: BTreeMap<String, Factory>, descriptors:BTreeMap<String,Value> }
impl Default for DeviceRegistry {
    fn default() -> Self {
        let mut registry = Self { factories: BTreeMap::new(), descriptors:BTreeMap::new() };
        for name in ["register-bank", "spi-exchange", "uart-endpoint", "rmt-capture", "adc-source", "pwm-monitor"] {
            registry.register(name, builtin).expect("unique built-in model");
        }
        crate::models::peripheral::register(&mut registry);
        crate::models::sensors::register_peripheral(&mut registry);
        crate::models::storage::register(&mut registry);
        crate::models::display::register(&mut registry);
        crate::models::robotics::register_peripheral(&mut registry);
        registry
    }
}
impl DeviceRegistry {
    pub fn register(&mut self, name: &str, factory: impl Fn(&Connection, Value) -> Result<Box<dyn PeripheralModel>, String> + 'static) -> Result<(), String> {
        if name.is_empty() || self.factories.contains_key(name) { return Err("invalid or duplicate peripheral model".into()); }
        self.factories.insert(name.into(), Rc::new(factory)); Ok(())
    }
    pub fn register_described(&mut self,name:&str,descriptor:Value,factory:impl Fn(&Connection,Value)->Result<Box<dyn PeripheralModel>,String>+'static)->Result<(),String>{
        if descriptor.get("name").and_then(Value::as_str)!=Some(name){return Err("descriptor name mismatch".into())}
        self.register(name,factory)?;self.descriptors.insert(name.into(),descriptor);Ok(())
    }
    pub fn descriptor(&self,name:&str)->Option<&Value>{self.descriptors.get(name)}
    pub fn names(&self) -> Vec<&str> { self.factories.keys().map(String::as_str).collect() }
    pub fn create(&self, connection: &Connection, config: Value) -> Result<Box<dyn PeripheralModel>, String> {
        let config = if config.is_null() {
            let name = match connection {
                Connection::I2c { .. } => "register-bank", Connection::Spi { .. } => "spi-exchange",
                Connection::Uart { .. } => "uart-endpoint", Connection::Rmt { .. } => "rmt-capture",
                Connection::Adc { .. } => "adc-source", Connection::Pwm { .. } => "pwm-monitor",
            };
            json!({"type":name})
        } else { config };
        let kind = config.get("type").and_then(Value::as_str).ok_or("peripheral model type required")?;
        let factory = self.factories.get(kind).ok_or_else(|| format!("unknown peripheral model {kind}"))?;
        factory(connection, config)
    }
}

#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "kebab-case", deny_unknown_fields)]
enum Builtin {
    RegisterBank { #[serde(default)] registers: BTreeMap<u8,u8> },
    SpiExchange { #[serde(default)] response: Vec<u8> },
    UartEndpoint,
    RmtCapture,
    AdcSource { #[serde(default)] raw: u16 },
    PwmMonitor,
}

fn builtin(connection: &Connection, config: Value) -> Result<Box<dyn PeripheralModel>, String> {
    let config: Builtin = serde_json::from_value(config).map_err(|e| e.to_string())?;
    Ok(match (connection, config) {
        (Connection::I2c { .. }, Builtin::RegisterBank { registers }) =>
            Box::new(RegisterBank { registers, pointer: 0, address_next: true }),
        (Connection::Spi { .. }, Builtin::SpiExchange { response }) if response.len() <= MAX_BUFFER =>
            Box::new(SpiExchange { response, transfers: 0 }),
        (Connection::Uart { .. }, Builtin::UartEndpoint) =>
            Box::new(SerialEndpoint { queue: VecDeque::new(), received: 0 }),
        (Connection::Rmt { .. }, Builtin::RmtCapture) =>
            Box::new(RmtCapture { frames: 0, bits: Vec::new(), bit_count: 0 }),
        (Connection::Adc { .. }, Builtin::AdcSource { raw }) if raw <= 4095 =>
            Box::new(AdcSource { raw, observation: None }),
        (Connection::Pwm { .. }, Builtin::PwmMonitor) => Box::new(PwmMonitor(None)),
        _ => return Err("incompatible connection or invalid peripheral configuration".into()),
    })
}

struct RegisterBank { registers: BTreeMap<u8,u8>, pointer: u8, address_next: bool }
impl PeripheralModel for RegisterBank {
    fn state(&self) -> Value { json!({"registers":self.registers,"pointer":self.pointer}) }
    fn configure(&mut self, key: &str, value: Value) -> Result<(), String> {
        if key != "registers" { return Err("unknown register-bank parameter".into()); }
        let updates: BTreeMap<u8,u8> = serde_json::from_value(value).map_err(|e| e.to_string())?;
        self.registers.extend(updates); Ok(())
    }
    fn i2c_start(&mut self, read: bool) -> bool { self.address_next = !read; true }
    fn i2c_write(&mut self, byte: u8) -> bool {
        if self.address_next { self.pointer = byte; self.address_next = false; }
        else { self.registers.insert(self.pointer, byte); self.pointer = self.pointer.wrapping_add(1); }
        true
    }
    fn i2c_read(&mut self) -> u8 {
        let byte = self.registers.get(&self.pointer).copied().unwrap_or(0);
        self.pointer = self.pointer.wrapping_add(1); byte
    }
    fn guest_reset(&mut self) { self.address_next = true; }
}
struct SpiExchange { response: Vec<u8>, transfers: u64 }
impl PeripheralModel for SpiExchange {
    fn state(&self) -> Value { json!({"transfers":self.transfers,"response_len":self.response.len()}) }
    fn configure(&mut self, key: &str, value: Value) -> Result<(), String> {
        if key != "response" { return Err("unknown spi-exchange parameter".into()); }
        let data: Vec<u8> = serde_json::from_value(value).map_err(|e| e.to_string())?;
        if data.len() > MAX_BUFFER { return Err("response exceeds buffer capacity".into()); }
        self.response = data; Ok(())
    }
    fn spi_transfer(&mut self, _: &[u8], rx_len: usize) -> Vec<u8> {
        self.transfers = self.transfers.saturating_add(1);
        let mut result = vec![0xff; rx_len];
        let n = rx_len.min(self.response.len());
        result[..n].copy_from_slice(&self.response[..n]); result
    }
}
struct SerialEndpoint { queue: VecDeque<u8>, received: u64 }
impl PeripheralModel for SerialEndpoint {
    fn state(&self) -> Value { json!({"queued_to_guest":self.queue.len(),"received_from_guest":self.received}) }
    fn configure(&mut self, key: &str, value: Value) -> Result<(), String> {
        if key != "send" { return Err("unknown uart-endpoint parameter".into()); }
        let data: Vec<u8> = serde_json::from_value(value).map_err(|e| e.to_string())?;
        if data.len() > MAX_BUFFER - self.queue.len() { return Err("UART queue full".into()); }
        self.queue.extend(data); Ok(())
    }
    fn uart_tx(&mut self, _: u8) { self.received = self.received.saturating_add(1); }
    fn uart_rx(&mut self, limit: usize) -> Vec<u8> {
        let n = limit.min(self.queue.len()); self.queue.drain(..n).collect()
    }
}
struct RmtCapture { frames: u64, bits: Vec<bool>, bit_count: usize }
impl PeripheralModel for RmtCapture {
    fn state(&self) -> Value { json!({"frames":self.frames,"bits":self.bits,"bit_count":self.bit_count}) }
    fn rmt_frame(&mut self, bits: &[bool]) {
        self.frames = self.frames.saturating_add(1);
        self.bit_count = bits.len();
        self.bits = bits.iter().take(MAX_BUFFER).copied().collect();
    }
}
struct AdcSource { raw: u16, observation: Option<(u64,u16)> }
impl PeripheralModel for AdcSource {
    fn state(&self) -> Value { json!({"raw":self.raw,"observation":self.observation}) }
    fn adc_raw(&self) -> Option<u16> { Some(self.raw) }
    fn configure(&mut self, key: &str, value: Value) -> Result<(), String> {
        if key != "raw" { return Err("unknown adc-source parameter".into()); }
        let raw = value.as_u64().filter(|v| *v <= 4095).ok_or("ADC raw count must be 0..4095")?;
        self.raw = raw as u16; Ok(())
    }
    fn sample_adc(&mut self, generation: u64, raw: u16) { self.observation = Some((generation,raw)); }
}
struct PwmMonitor(Option<(f64,u32)>);
impl PeripheralModel for PwmMonitor {
    fn state(&self) -> Value { match self.0 { Some((hz,duty))=>json!({"frequency_hz":hz,"duty":duty}), None=>Value::Null } }
    fn sample_pwm(&mut self, signal: Option<(f64,u32)>) { self.0 = signal; }
}

struct Endpoint {
    connection: Connection,
    model: Box<dyn PeripheralModel>,
    uart_next: u64,
    last_adc: Option<(u64,u16)>,
    last_pwm: Option<(f64,u32)>,
}
type SharedEndpoint = Rc<RefCell<Endpoint>>;

struct I2cAdapter {
    id: String,
    endpoint: SharedEndpoint,
    pins: (u8,u8),
    events: SharedEvents,
    clock: Rc<Cell<u64>>,
}
impl I2cAdapter {
    fn event(&self, kind: &'static str, data: Value) {
        self.events.borrow_mut().push(self.clock.get(), kind, &self.id, data);
    }
}
impl I2cDevice for I2cAdapter {
    fn pins(&self) -> Option<(u8,u8)> { Some(self.pins) }
    fn start(&mut self, read: bool) -> bool {
        let ack = self.endpoint.borrow_mut().model.i2c_start(read);
        self.event("i2c-start",json!({"read":read,"ack":ack})); ack
    }
    fn write(&mut self, byte: u8) -> bool {
        let ack = self.endpoint.borrow_mut().model.i2c_write(byte);
        self.event("i2c-write",json!({"byte":byte,"ack":ack})); ack
    }
    fn read(&mut self) -> u8 {
        let byte = self.endpoint.borrow_mut().model.i2c_read();
        self.event("i2c-read",json!({"byte":byte})); byte
    }
    fn stop(&mut self) {
        self.endpoint.borrow_mut().model.i2c_stop(); self.event("i2c-stop",Value::Null);
    }
}

pub(crate) struct Transport {
    endpoints: BTreeMap<String, SharedEndpoint>,
    clocked: Vec<SharedEndpoint>,
    controls:BTreeMap<u8,Vec<SharedEndpoint>>,
    selects:BTreeMap<u8,Vec<SharedEndpoint>>,
    control_levels:BTreeMap<u8,Option<bool>>,
    clock: Rc<Cell<u64>>,
    events: SharedEvents,
    hz: u64,
}
impl Transport {
    pub fn new(configs: Vec<PeripheralConfig>, registry: &DeviceRegistry, mut ids: BTreeSet<String>, digital: BTreeSet<u8>, events: SharedEvents, hz: u64, chip: Chip) -> Result<Self,String> {
        let mut endpoints = BTreeMap::new();
        let mut claims: BTreeMap<u8,String> = digital.into_iter().map(|p|(p,"digital".into())).collect();
        let mut addresses = BTreeSet::new();
        let mut spi_selects = BTreeSet::new();
        for config in configs {
            if config.id.is_empty() || config.id.contains('.') || (config.id == "esp32" || config.id == "avr") || !ids.insert(config.id.clone()) {
                return Err(format!("invalid or duplicate peripheral ID {}",config.id));
            }
            let mut claim = |pin: u8, role: String| -> Result<(),String> {
                if !chip.valid_gpio(pin) && !(role.starts_with("adc:") && chip.adc_gpio(pin)) { return Err(format!("invalid GPIO{pin} on {}",chip.name())); }
                if let Some(existing) = claims.get(&pin) {
                    if existing != &role { return Err(format!("GPIO{pin} is already assigned to {existing}")); }
                } else { claims.insert(pin,role); }
                Ok(())
            };
            match &config.connection {
                Connection::I2c { bus,address,sda,scl } => {
                    if !chip.i2c_buses().contains(bus) || (chip.is_avr() && (*sda,*scl)!=chip.avr_i2c_pins()) || !chip.output_gpio(*sda) || !chip.output_gpio(*scl) || !(8..=119).contains(address) || sda == scl ||
                        !addresses.insert((*bus,*address,*sda,*scl)) { return Err("invalid or duplicate I2C endpoint".into()); }
                    claim(*sda,format!("i2c{bus}:sda"))?; claim(*scl,format!("i2c{bus}:scl"))?;
                }
                Connection::Spi { host,sclk,mosi,miso,cs } => {
                    if !chip.spi_hosts().contains(host) || (chip.is_avr() && {let(s,m,i,_)=chip.avr_spi_pins();*sclk!=s||*mosi!=m||miso.is_some_and(|pin|pin!=i)}) || ![*sclk,*mosi,*cs].iter().all(|&p|chip.output_gpio(p)) || !spi_selects.insert((*host,*cs)) { return Err("invalid or duplicate SPI endpoint".into()); }
                    claim(*sclk,format!("spi{host}:sclk"))?; claim(*mosi,format!("spi{host}:mosi"))?;
                    if let Some(p) = miso { claim(*p,format!("spi{host}:miso"))?; }
                    claim(*cs,format!("{}:cs",config.id))?;
                }
                Connection::Uart { tx,rx,baud } => {
                    if (chip.is_avr() && !(0..4).any(|port|chip.avr_uart_pins(port)==Some((*tx,*rx)))) || !chip.output_gpio(*tx) || *baud == 0 || *baud > 5_000_000 { return Err("invalid UART baud".into()); }
                    claim(*tx,format!("{}:tx",config.id))?; claim(*rx,format!("{}:rx",config.id))?;
                }
                Connection::Rmt { pin } => { if chip.is_avr() || !chip.output_gpio(*pin){return Err("RMT requires a supported controller and output-capable GPIO".into())} claim(*pin,config.id.clone())?; },
                Connection::Adc { pin } => {
                    if !chip.adc_gpio(*pin) { return Err(format!("GPIO{pin} has no ADC on {}",chip.name())); }
                    claim(*pin,format!("adc:{}",config.id))?;
                }
                Connection::Pwm { pin } => { if !chip.output_gpio(*pin){return Err("PWM requires an output-capable GPIO".into())} claim(*pin,config.id.clone())?; },
            }
            let mut model = registry.create(&config.connection,config.model)?;
            for pin in model.control_pins(){if !chip.output_gpio(pin){return Err("invalid peripheral control pin".into())}claim(pin,format!("{}:control",config.id))?;}
            model.set_clock_hz(hz);
            endpoints.insert(config.id,Rc::new(RefCell::new(Endpoint {
                connection:config.connection,model,uart_next:0,last_adc:None,last_pwm:None
            })));
        }
        let clocked=endpoints.values().filter(|e|e.borrow().model.uses_clock()).cloned().collect();
        let mut controls:BTreeMap<u8,Vec<SharedEndpoint>>=BTreeMap::new();
        for endpoint in endpoints.values(){for pin in endpoint.borrow().model.control_pins(){controls.entry(pin).or_default().push(endpoint.clone());}}
        let mut selects:BTreeMap<u8,Vec<SharedEndpoint>>=BTreeMap::new();
        for e in endpoints.values(){if let Connection::Spi{cs,..}=&e.borrow().connection{selects.entry(*cs).or_default().push(e.clone());}}
        Ok(Self { endpoints, clocked, controls, selects, control_levels:BTreeMap::new(), clock: Rc::new(Cell::new(0)), events, hz })
    }
    pub fn set_clock(&self, cycle:u64) {
        if cycle<=self.clock.get(){return}
        self.clock.set(cycle);
        for e in &self.clocked {e.borrow_mut().model.advance_to(cycle);}
    }
    pub fn has(&self,id:&str)->bool { self.endpoints.contains_key(id) }
    pub(crate) fn model_state(&self,id:&str)->Option<Value>{self.endpoints.get(id).map(|e|e.borrow().model.state())}
    pub fn snapshot(&self)->BTreeMap<String,Value> {
        self.endpoints.iter().map(|(id,e)|(id.clone(),e.borrow().model.state())).collect()
    }
    pub fn configure(&mut self,id:&str,key:&str,value:Value)->Result<(),String> {
        let endpoint=self.endpoints.get(id).ok_or("unknown peripheral")?;
        let mut e=endpoint.borrow_mut();
        e.model.configure(key,value)?;
        self.events.borrow_mut().push(self.clock.get(),"parameter",id,json!({"key":key}));
        Ok(())
    }
    pub fn i2c_devices(&self)->Vec<(u8,u8,Box<dyn I2cDevice>)> {
        self.endpoints.iter().filter_map(|(id,e)| {
            let Connection::I2c {bus,address,sda,scl}=e.borrow().connection.clone() else{return None};
            let device: Box<dyn I2cDevice> = Box::new(I2cAdapter {
                id:id.clone(), endpoint:e.clone(), pins:(sda,scl), events:self.events.clone(),clock:self.clock.clone()
            });
            Some((bus,address,device))
        }).collect()
    }
    pub fn control_pins(&self)->impl Iterator<Item=u8>+'_ {self.controls.keys().chain(self.selects.keys()).copied()}
    pub fn gpio_control(&mut self,pin:u8,level:Option<bool>){
        if self.control_levels.insert(pin,level)==Some(level){return}
        if let Some(endpoints)=self.controls.get(&pin){for e in endpoints{e.borrow_mut().model.gpio_control(pin,level);}}
        if let Some(endpoints)=self.selects.get(&pin){for e in endpoints{e.borrow_mut().model.spi_chip_select(pin,level);}}
    }
    pub fn has_spi(&self)->bool { self.endpoints.values().any(|e|matches!(&e.borrow().connection,Connection::Spi{..})) }
    pub fn has_uart(&self)->bool { self.endpoints.values().any(|e|matches!(&e.borrow().connection,Connection::Uart{..})) }
    pub fn spi_transfer(&mut self,host:u8,pins:SpiPins,tx:&[u8],rx_len:usize)->Vec<u8> {
        self.spi_transfer_mask(host,pins.sclk.into(),pins.mosi.into(),pins.miso,pins.cs.into(),tx,rx_len)
    }
    pub(crate) fn spi_transfer_mask(&mut self,host:u8,sclk_mask:u128,mosi_mask:u128,miso_pin:Option<u8>,cs_mask:u128,tx:&[u8],rx_len:usize)->Vec<u8> {
        let mut response=vec![0xff;rx_len];
        for (id,e) in &self.endpoints {
            let mut e=e.borrow_mut();
            let Connection::Spi {host:bus,sclk,mosi,miso,cs}=e.connection.clone() else{continue};
            if bus!=host || sclk_mask&(1u128<<sclk)==0 || mosi_mask&(1u128<<mosi)==0 ||
                cs_mask&(1u128<<cs)==0 || miso.is_some() && miso_pin!=miso {continue}
            let mut rx=e.model.spi_transfer(tx,rx_len);
            rx.resize(rx_len,0xff);
            if miso.is_some() { for (out,b) in response.iter_mut().zip(&rx) {*out&=*b;} }
            self.events.borrow_mut().push(self.clock.get(),"spi-transfer",id,json!({
                "tx":&tx[..tx.len().min(EVENT_BYTES)],"rx":&rx[..rx.len().min(EVENT_BYTES)],
                "tx_len":tx.len(),"rx_len":rx_len
            }));
        }
        response
    }
    pub fn uart_tx(&mut self,cycle:u64,route:UartRoute,byte:u8) {
        self.set_clock(cycle);
        for (id,e) in &self.endpoints {
            let mut e=e.borrow_mut();
            let Connection::Uart {tx,baud,..}=e.connection.clone() else{continue};
            if route.tx_pins&(1u64<<tx)==0 || !route.matches_baud(baud) {continue}
            e.model.uart_tx(byte);
            self.events.borrow_mut().push(cycle,"uart-tx",id,json!({"byte":byte,"port":route.port}));
        }
    }
    pub fn uart_rx(&mut self,cycle:u64)->Vec<UartInput> { self.uart_rx_where(cycle, |_|true) }
    pub(crate) fn uart_rx_where(&mut self,cycle:u64,accept:impl Fn(u8)->bool)->Vec<UartInput> {
        let mut inputs=Vec::new();
        for (id,e) in &self.endpoints {
            let mut e=e.borrow_mut();
            let Connection::Uart {rx,baud,..}=e.connection.clone() else{continue};
            if cycle<e.uart_next || !accept(rx) {continue}
            let mut data=e.model.uart_rx(1); data.truncate(1);
            if data.is_empty(){continue}
            let frame_cycles=(self.hz*10).div_ceil(u64::from(baud)).max(1);
            e.uart_next=cycle.saturating_add(frame_cycles);
            self.events.borrow_mut().push(cycle,"uart-rx",id,json!({"byte":data[0]}));
            inputs.push(UartInput::new(rx,baud,data));
        }
        inputs
    }
    pub fn rmt_frame(&mut self,pin:u8,bits:&[bool]) {
        for (id,e) in &self.endpoints {
            let mut e=e.borrow_mut();
            if !matches!(&e.connection,Connection::Rmt{pin:p} if *p==pin){continue}
            e.model.rmt_frame(bits);
            self.events.borrow_mut().push(self.clock.get(),"rmt-frame",id,json!({"pin":pin,"bits":&bits[..bits.len().min(EVENT_BYTES)],"bit_count":bits.len()}));
        }
    }
    pub fn apply_adc<B:SocBus>(&self,bus:&mut B)->Result<(),String> {
        for e in self.endpoints.values() {
            let e=e.borrow();
            if let Connection::Adc {pin}=&e.connection {
                if let Some(volts)=e.model.analog_voltage(){bus.analog_set(*pin,esp_periph::AnalogSource::Const(volts));}
                else if let Some(raw)=e.model.adc_raw() {
                    if !bus.adc_set_raw(*pin,raw) {return Err(format!("invalid ADC source on GPIO{pin}"));}
                }
            }
        }
        Ok(())
    }
    pub fn sample<B:SocBus>(&mut self,bus:&B,cycle:u64) {
        self.set_clock(cycle);
        for (id,e) in &self.endpoints {
            let mut e=e.borrow_mut();
            match e.connection.clone() {
                Connection::Pwm {pin}=>{
                    let signal=bus.pwm_output(pin);
                    if e.last_pwm!=signal {
                        e.last_pwm=signal; e.model.sample_pwm(signal);
                        self.events.borrow_mut().push(cycle,"pwm",id,json!({"pin":pin,"signal":signal}));
                    }
                }
                Connection::Adc {pin}=>if let Some(obs)=bus.adc_observation(pin) {
                    let signal=(obs.generation,obs.raw);
                    if obs.generation!=0 && e.last_adc!=Some(signal) {
                        e.last_adc=Some(signal); e.model.sample_adc(obs.generation,obs.raw);
                        self.events.borrow_mut().push(cycle,"adc",id,json!({"pin":pin,"generation":obs.generation,"raw":obs.raw}));
                    }
                },
                _=>{}
            }
        }
    }
    pub(crate) fn avr_adc_inputs(&self,chip:Chip)->Result<Vec<(u8,u32)>,String>{
        let mut inputs=Vec::new();
        for endpoint in self.endpoints.values(){
            let e=endpoint.borrow();
            if let Connection::Adc{pin}=&e.connection{
                let mv=if let Some(volts)=e.model.analog_voltage(){
                    if !volts.is_finite() || !(0.0..=chip.avr_mv() as f32/1000.0).contains(&volts){return Err("AVR ADC voltage exceeds board reference".into())}
                    (volts*1000.0).round() as u32
                }else if let Some(raw)=e.model.adc_raw(){
                    if raw>4095{return Err("ADC raw count must be 0..4095".into())}
                    (u32::from(raw)*chip.avr_mv()+2047)/4095
                }else{continue};
                inputs.push((chip.avr_adc_channel(*pin).ok_or("invalid AVR ADC pin")?,mv));
            }
        }
        Ok(inputs)
    }
    pub(crate) fn avr_adc_sample(&mut self,cycle:u64,pin:u8,raw:u16){
        self.set_clock(cycle);
        for(id,endpoint)in &self.endpoints{
            let mut e=endpoint.borrow_mut();
            if matches!(&e.connection,Connection::Adc{pin:p} if *p==pin){
                let generation=e.last_adc.map_or(1,|(n,_)|n.saturating_add(1));
                e.last_adc=Some((generation,raw));e.model.sample_adc(generation,raw);
                self.events.borrow_mut().push(cycle,"adc",id,json!({"pin":pin,"generation":generation,"raw":raw}));
            }
        }
    }
    pub(crate) fn avr_pwm(&mut self,cycle:u64,pin:u8,signal:Option<(f64,u32)>){
        self.set_clock(cycle);
        for(id,endpoint)in &self.endpoints{
            let mut e=endpoint.borrow_mut();
            if matches!(&e.connection,Connection::Pwm{pin:p} if *p==pin) && e.last_pwm!=signal{
                e.last_pwm=signal;e.model.sample_pwm(signal);
                self.events.borrow_mut().push(cycle,"pwm",id,json!({"pin":pin,"signal":signal}));
            }
        }
    }
    pub fn reset(&mut self,cycle:u64) {
        self.set_clock(cycle);
        for e in self.endpoints.values() {
            let mut e=e.borrow_mut(); e.uart_next=cycle; e.last_adc=None; e.last_pwm=None;
            e.model.sample_pwm(None); e.model.guest_reset();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::events::EventQueue;
    fn transport(config:&str)->Transport {
        Transport::new(serde_json::from_str(config).unwrap(),&DeviceRegistry::default(),BTreeSet::new(),BTreeSet::new(),Rc::new(RefCell::new(EventQueue::default())),1_000_000,Chip::Esp32S3).unwrap()
    }
    #[test]
    fn register_read_and_write_survive_adapter_reattachment() {
        let t=transport(r#"[{"id":"reg","connection":{"type":"i2c","bus":0,"address":72,"sda":8,"scl":9}}]"#);
        let (_,_,mut device)=t.i2c_devices().pop().unwrap();
        assert!(device.start(false)); assert!(device.write(5)); assert!(device.write(77)); device.stop();
        let (_,_,mut device)=t.i2c_devices().pop().unwrap();
        assert!(device.start(false)); assert!(device.write(5)); assert!(device.start(true)); assert_eq!(device.read(),77);
    }
    #[test]
    fn spi_routes_and_chip_select() {
        let mut t=transport(r#"[{"id":"spi","connection":{"type":"spi","host":2,"sclk":10,"mosi":11,"miso":12,"cs":13},"model":{"type":"spi-exchange","response":[42]}}]"#);
        let mut p=SpiPins{sclk:1<<10,mosi:1<<11,miso:Some(12),cs:1<<13};
        assert_eq!(t.spi_transfer(2,p,&[1],2),[42,255]);
        p.cs=0; assert_eq!(t.spi_transfer(2,p,&[1],2),[255,255]);
    }
    #[test]
    fn uart_is_paced_and_rmt_captures() {
        let mut t=transport(r#"[{"id":"serial","connection":{"type":"uart","tx":17,"rx":18,"baud":100000}},{"id":"rmt","connection":{"type":"rmt","pin":21}}]"#);
        t.configure("serial","send",json!([1,2])).unwrap();
        assert_eq!(t.uart_rx(0)[0].data,[1]); assert!(t.uart_rx(99).is_empty());
        assert_eq!(t.uart_rx(100)[0].data,[2]);
        t.rmt_frame(21,&[true,false]); assert_eq!(t.snapshot()["rmt"]["frames"],1);
    }
    #[test]
    fn rejects_unsupported_peripherals_by_chip() {
        for config in [
            r#"[{"id":"i2c","connection":{"type":"i2c","bus":1,"address":72,"sda":8,"scl":9}}]"#,
            r#"[{"id":"spi","connection":{"type":"spi","host":3,"sclk":10,"mosi":11,"cs":13}}]"#,
            r#"[{"id":"adc","connection":{"type":"adc","pin":6}}]"#
        ] {
            let configs=serde_json::from_str(config).unwrap();
            assert!(Transport::new(configs,&DeviceRegistry::default(),BTreeSet::new(),BTreeSet::new(),Rc::new(RefCell::new(EventQueue::default())),160_000_000,Chip::Esp32C3).is_err());
        }
    }
    #[test]
    fn rejects_conflicting_pins() {
        let configs=serde_json::from_str(r#"[{"id":"rmt","connection":{"type":"rmt","pin":4}}]"#).unwrap();
        assert!(Transport::new(configs,&DeviceRegistry::default(),BTreeSet::new(),BTreeSet::from([4]),Rc::new(RefCell::new(EventQueue::default())),1_000_000,Chip::Esp32S3).is_err());
    }
}
