use std::{cell::RefCell,collections::{BTreeMap,BTreeSet,VecDeque},rc::Rc};
use serde::Deserialize;
use serde_json::{json,Value};
use esp_soc::{board::{BoardEdge,SpiPins},BoardModel,pins::PinRoutes,uart::{UartRoute,UartInput},SocBus};
use crate::components::{Component,ComponentRegistry,Direction};
use crate::transport::{DeviceRegistry,PeripheralConfig,Transport};
use crate::backend::Chip;
use crate::events::{EventQueue,SharedEvents,EventBatch};
use crate::signal::{Drive,Level,Pull,NetConfig,resolve};
use crate::debug::Trace;
use crate::physics::{PhysicalConfig,Physics,Action};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Circuit {
    pub board:String,
    pub components:Vec<InstanceConfig>,
    pub connections:Vec<[String;2]>,
    #[serde(default)] pub peripherals:Vec<PeripheralConfig>,
    #[serde(default)] pub nets:Vec<NetConfig>,
    #[serde(default)] pub models:Vec<crate::extension::Definition>,
    #[serde(default)] pub physical:Option<PhysicalConfig>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct InstanceConfig {pub id:String,pub model:Value}
struct Instance {model:Box<dyn Component>,pins:BTreeMap<String,usize>}
#[derive(Clone)]
struct Terminal {id:String,name:String,direction:Direction}
struct Net {
    id:String,endpoints:Vec<String>,gpio:Vec<(u8,String)>,listeners:Vec<Terminal>,
    drives:BTreeMap<String,Drive>,open_drain:BTreeSet<String>,pull:Pull,level:Level,
}
impl Net {
    fn effective(&self,name:&str,drive:Drive)->Drive{
        if drive==Drive::High&&self.open_drain.contains(name){Drive::HighZ}else{drive}
    }
    fn resolve(&self,exclude:Option<&str>)->Level{
        resolve(self.drives.iter().filter(|(k,_)|Some(k.as_str())!=exclude).map(|(k,&v)|self.effective(k,v)),self.pull)
    }
}
pub(crate) type SharedBoard=Rc<RefCell<VirtualBoard>>;
type Change=(usize,String,Drive);
pub(crate) struct VirtualBoard {
    hz:u64,now:u64,devices:BTreeMap<String,Instance>,nets:Vec<Net>,
    gpio:BTreeMap<u8,usize>,driven:BTreeMap<u8,bool>,
    pending:BTreeMap<u64,Vec<Change>>,ready:Vec<BoardEdge>,released:BTreeSet<u8>,
    events:SharedEvents,transport:Transport,pwm:BTreeMap<u8,Option<(f64,u32)>>,
    trace:Trace,uart_capture:bool,uart:[VecDeque<u8>;4],uart_dropped:[u64;4],
    unstable:bool,
    physics:Option<Physics>,
    feedback:BTreeMap<u64,Vec<Action>>,
    physical_error:Option<String>,
}
fn gpio(endpoint:&str,chip:Chip)->Option<u8>{
    let pin=endpoint.strip_prefix(chip.gpio_prefix())?.parse::<u8>().ok()?;
    (chip.valid_gpio(pin)&&endpoint==format!("{}{pin}",chip.gpio_prefix())).then_some(pin)
}
impl Circuit {
    pub fn from_json(source:&str)->Result<Self,String>{serde_json::from_str(source).map_err(|e|e.to_string())}
    #[cfg(test)]
    pub(crate) fn instantiate(self,hz:u64)->Result<SharedBoard,String>{self.instantiate_with(hz,&ComponentRegistry::default(),&DeviceRegistry::default())}
    pub(crate) fn instantiate_with(self,hz:u64,registry:&ComponentRegistry,peripheral_registry:&DeviceRegistry)->Result<SharedBoard,String>{
        let chip=Chip::parse(&self.board)?;
        let mut devices=BTreeMap::new();
        let mut component_kinds=BTreeMap::new();
        let peripheral_kinds:BTreeMap<String,String>=self.peripherals.iter().map(|p|(p.id.clone(),p.model.get("type").and_then(Value::as_str).unwrap_or("").to_owned())).collect();
        let mut terminals=BTreeMap::new();
        for spec in self.components{
            if spec.id.is_empty()||spec.id.contains('.')||(spec.id=="esp32"||spec.id=="avr"){return Err("invalid component id".into())}
            component_kinds.insert(spec.id.clone(),spec.model.get("type").and_then(Value::as_str).unwrap_or("").to_owned());
            let model=registry.create(spec.model)?;
            for &(name,direction) in model.terminals(){
                terminals.insert(format!("{}.{name}",spec.id),Terminal{id:spec.id.clone(),name:name.into(),direction});
            }
            if devices.insert(spec.id.clone(),Instance{model,pins:BTreeMap::new()}).is_some(){return Err(format!("duplicate id {}",spec.id))}
        }
        let mut graph:BTreeMap<String,BTreeSet<String>>=BTreeMap::new();
        let mut connect=|ends:&[String]|->Result<(),String>{
            if ends.is_empty(){return Err("empty net".into())}
            for end in ends{
                if gpio(end,chip).is_none()&&!terminals.contains_key(end){return Err(format!("unknown endpoint {end}"))}
                graph.entry(end.clone()).or_default();
            }
            for pair in ends.windows(2){
                graph.get_mut(&pair[0]).unwrap().insert(pair[1].clone());
                graph.get_mut(&pair[1]).unwrap().insert(pair[0].clone());
            }Ok(())
        };
        for pair in &self.connections{if pair[0]==pair[1]{return Err("self connection".into())}connect(pair)?;}
        let mut names=BTreeSet::new();
        for n in &self.nets{
            if n.id.is_empty()||!names.insert(n.id.clone()){return Err("invalid or duplicate net ID".into())}
            if n.open_drain.iter().any(|p|!n.endpoints.contains(p)){return Err("open-drain endpoint is not in net".into())}
            connect(&n.endpoints)?;
        }
        drop(connect);
        for end in terminals.keys(){if !graph.contains_key(end){return Err(format!("unconnected terminal {end}"))}}
        let mut visited=BTreeSet::new();let mut nets=Vec::new();let mut pin_map=BTreeMap::new();let mut actual_names=BTreeSet::new();
        for root in graph.keys(){
            if visited.contains(root){continue}
            let mut stack=vec![root.clone()];let mut ends=BTreeSet::new();
            while let Some(end)=stack.pop(){if !visited.insert(end.clone()){continue}stack.extend(graph[&end].iter().cloned());ends.insert(end);}
            let specs:Vec<_>=self.nets.iter().filter(|n|n.endpoints.iter().any(|e|ends.contains(e))).collect();
            if specs.len()>1{return Err("named nets must not overlap or be joined".into())}
            let pins:Vec<_>=ends.iter().filter_map(|e|gpio(e,chip).map(|p|(p,e.clone()))).collect();
            let id=specs.first().map(|n|n.id.clone()).unwrap_or_else(||pins.first().map(|(p,_)|format!("GPIO{p}")).unwrap_or_else(||root.clone()));
            if !actual_names.insert(id.clone()){return Err(format!("duplicate resolved net name {id}"))}
            let pull=specs.first().map_or(Pull::None,|n|n.pull);
            let open_drain:BTreeSet<_>=specs.first().map(|n|n.open_drain.iter().cloned().collect()).unwrap_or_default();
            let mut drives=BTreeMap::new();let mut listeners=Vec::new();
            for (p,end) in &pins{pin_map.insert(*p,nets.len());if chip.output_gpio(*p){drives.insert(end.clone(),Drive::HighZ);}}
            for end in &ends{
                if let Some(t)=terminals.get(end){
                    devices.get_mut(&t.id).unwrap().pins.insert(t.name.clone(),nets.len());
                    if t.direction.drives(){drives.insert(end.clone(),Drive::HighZ);}
                    if t.direction.receives(){listeners.push(t.clone());}
                }
            }
            if !listeners.is_empty()&&drives.is_empty()&&pull==Pull::None{return Err(format!("net {id} has no output-capable terminal"))}
            if open_drain.iter().any(|e|!drives.contains_key(e)){return Err("open-drain requires a driver terminal".into())}
            nets.push(Net{id,endpoints:ends.into_iter().collect(),gpio:pins,listeners,drives,open_drain,pull,level:Level::HighZ});
        }
        let events=Rc::new(RefCell::new(EventQueue::default()));
        let reserved:BTreeSet<u8>=pin_map.keys().copied().chain(self.peripherals.iter().flat_map(|p|p.connection.pins())).collect();
        let physics=self.physical.map(|p|Physics::new(p,hz,chip,&component_kinds,&peripheral_kinds,&actual_names,&reserved)).transpose()?;
        let mut transport_pins:BTreeSet<u8>=pin_map.keys().copied().collect();
        if let Some(p)=&physics{transport_pins.extend(p.adc().keys().copied());}
        let transport=Transport::new(self.peripherals,peripheral_registry,devices.keys().cloned().collect(),transport_pins,events.clone(),hz,chip)?;
        let mut b=VirtualBoard{hz,now:0,devices,nets,gpio:pin_map,driven:BTreeMap::new(),pending:BTreeMap::new(),ready:Vec::new(),released:BTreeSet::new(),events,transport,pwm:BTreeMap::new(),trace:Trace::default(),uart_capture:false,uart:std::array::from_fn(|_|VecDeque::new()),uart_dropped:[0;4],unstable:false,physics,feedback:BTreeMap::new(),physical_error:None};
        let mut initial=Vec::new();
        for (id,d) in &b.devices{for (p,drive) in d.model.initial_drives(){
            let Some(&net)=d.pins.get(p)else{return Err("unknown initial drive terminal".into())};
            let name=format!("{id}.{p}");if !b.nets[net].drives.contains_key(&name){return Err("initial drive on input terminal".into())}
            initial.push((net,name,drive));
        }}
        let all=(0..b.nets.len()).collect();
        b.settle(0,initial,all);
        b.ready.clear();b.released.clear();
        if b.unstable{return Err("circuit does not settle".into())}
        Ok(Rc::new(RefCell::new(b)))
    }
}
impl VirtualBoard {
    fn apply_input(&mut self,cycle:u64,pin:u8,level:Option<bool>){
        match level{
            Some(v)=>{self.released.remove(&pin);if self.driven.insert(pin,v)!=Some(v){self.ready.push(BoardEdge{cycle,pin,level:v});self.events.borrow_mut().push(cycle,"gpio-input",format!("GPIO{pin}"),json!({"level":v}));}}
            None=>{if self.driven.remove(&pin).is_some(){self.released.insert(pin);self.events.borrow_mut().push(cycle,"gpio-input",format!("GPIO{pin}"),json!({"level":null}));}}
        }
    }
    fn settle(&mut self,cycle:u64,mut changes:Vec<Change>,mut dirty:BTreeSet<usize>){
        for _ in 0..256{
            for (n,name,drive) in changes.drain(..){
                if let Some(old)=self.nets[n].drives.get_mut(&name){if *old!=drive{*old=drive;dirty.insert(n);}}
            }
            if dirty.is_empty(){return}
            for n in std::mem::take(&mut dirty){
                let (id,level,changed,listeners,inputs)={
                    let net=&mut self.nets[n];let level=net.resolve(None);let changed=net.level!=level;net.level=level;
                    let inputs=net.gpio.iter().map(|(pin,name)|{
                        let external=net.resolve(Some(name.as_str()));
                        (*pin,if external==Level::HighZ||level==Level::Conflict{None}else{level.boolean()})
                    }).collect::<Vec<_>>();
                    (net.id.clone(),level,changed,if changed{net.listeners.clone()}else{Vec::new()},inputs)
                };
                for (pin,level) in inputs{self.apply_input(cycle,pin,level);}
                if !changed{continue}
                self.trace.record(cycle,&id,level);
                self.events.borrow_mut().push(cycle,if level==Level::Conflict{"net-conflict"}else{"net-level"},id,json!({"level":level}));
                for t in listeners{
                    let d=self.devices.get_mut(&t.id).unwrap();
                    for (at,output,drive) in d.model.receive_signal(&t.name,cycle,level,self.hz){
                        if let Some(&target)=d.pins.get(output){
                            let name=format!("{}.{output}",t.id);
                            if at<=cycle{changes.push((target,name,drive));}else{self.pending.entry(at).or_default().push((target,name,drive));}
                        }
                    }
                }
            }
            if changes.is_empty(){return}
        }
        self.unstable=true;self.events.borrow_mut().push(cycle,"net-oscillation","circuit",json!({"limit":256}));
    }
    fn next_deadline(&self)->Option<u64>{
        self.pending.first_key_value().map(|(&t,_)|t).into_iter()
            .chain(self.feedback.first_key_value().map(|(&t,_)|t))
            .chain(self.physics.as_ref().filter(|_|self.physical_error.is_none()).map(Physics::deadline)).min()
    }
    fn physical_fault(&mut self,error:String){
        self.physical_error=Some(error.clone());self.feedback.clear();
        self.event(self.now,"physical-fault",json!({"reason":error}));
    }
    fn apply_feedback(&mut self,a:Action){
        if let Err(e)=self.configure_device(&a.target,a.key,a.value){self.physical_fault(e);}
    }
    fn advance(&mut self,cycle:u64){
        if cycle<self.now{return}
        while let Some(at)=self.next_deadline(){
            if at>cycle{break}
            self.now=at;self.transport.set_clock(at);
            if let Some(changes)=self.pending.remove(&at){self.settle(at,changes,BTreeSet::new());}
            if let Some(actions)=self.feedback.remove(&at){for a in actions{self.apply_feedback(a);}}
            if self.physical_error.is_none()&&self.physics.as_ref().is_some_and(|p|p.deadline()==at){
                let mut p=self.physics.take().unwrap();
                let result=p.tick(at,|id|self.devices.get(id).map(|d|d.model.state()).or_else(||self.transport.model_state(id)).unwrap_or(Value::Null),
                    |name|self.nets.iter().find(|n|n.id==name).and_then(|n|n.level.boolean()));
                self.physics=Some(p);
                match result{
                    Ok(actions)=>for a in actions{if self.physical_error.is_some(){break}if a.at<=at{self.apply_feedback(a);}else{self.feedback.entry(a.at).or_default().push(a);}},
                    Err(e)=>self.physical_fault(e),
                }
            }
        }
        self.now=cycle;self.transport.set_clock(cycle);
    }
    pub(crate) fn physical_error(&self)->Option<String>{self.physical_error.clone()}
    pub(crate) fn physical_revision(&self)->Option<u64>{self.physics.as_ref().filter(|p|p.has_adc()).map(Physics::revision)}
    pub(crate) fn physical_avr_adc(&self,chip:Chip)->Vec<(u8,u32)>{
        self.physics.as_ref().map(|p|p.adc().iter().filter_map(|(&pin,&v)|chip.avr_adc_channel(pin).map(|channel|(channel,(v*1000.).round().clamp(0.,f64::from(chip.avr_mv())) as u32))).collect()).unwrap_or_default()
    }
    fn observe_many(&mut self,cycle:u64,levels:Vec<(u8,Option<bool>)>){
        self.advance(cycle);let mut changes=Vec::new();
        for (pin,level) in levels{
            let Some(&n)=self.gpio.get(&pin)else{continue};
            let name=self.nets[n].gpio.iter().find(|(p,_)|*p==pin).unwrap().1.clone();let drive=level.map(Drive::from).unwrap_or_default();
            if self.nets[n].drives.get(&name).is_some_and(|old|*old!=drive){
                self.events.borrow_mut().push(cycle,"gpio-output",format!("GPIO{pin}"),json!({"level":level}));
                changes.push((n,name,drive));
            }
        }
        self.settle(cycle,changes,BTreeSet::new());
    }
    pub(crate) fn configure(&mut self,id:&str,key:&str,value:Value)->Result<(),String>{
        if let Some(p)=&mut self.physics{
            if let Some(result)=p.configure(id,key,&value){return result}
            if p.owns_target(id){return Err("parameter is controlled by physical feedback".into())}
        }
        self.configure_device(id,key,value)
    }
    fn configure_device(&mut self,id:&str,key:&str,value:Value)->Result<(),String>{
        if self.transport.has(id){return self.transport.configure(id,key,value)}
        let d=self.devices.get_mut(id).ok_or("unknown component")?;
        let mut changes=Vec::new();
        for (terminal,drive) in d.model.configure_signal(key,value)?{
            let n=*d.pins.get(terminal).ok_or("unknown drive terminal")?;
            let name=format!("{id}.{terminal}");
            if !self.nets[n].drives.contains_key(&name){return Err("drive on input terminal".into())}
            changes.push((n,name,drive));
        }
        self.settle(self.now,changes,BTreeSet::new());
        self.events.borrow_mut().push(self.now,"parameter",id,json!({"key":key}));Ok(())
    }
    pub(crate) fn unstable(&self)->bool{self.unstable}
    pub(crate) fn take_events(&mut self)->EventBatch{self.events.borrow_mut().take()}
    pub(crate) fn event(&mut self,cycle:u64,kind:&'static str,data:Value){self.events.borrow_mut().push(cycle,kind,"session",data);}
    pub(crate) fn apply_adc<B:SocBus>(&self,bus:&mut B)->Result<(),String>{
        self.transport.apply_adc(bus)?;
        if let Some(p)=&self.physics{for (&pin,stream) in p.streams(){bus.analog_set(pin,esp_periph::AnalogSource::Stream(stream.clone()));}}
        Ok(())
    }
    pub(crate) fn synchronize<B:SocBus>(&mut self,bus:&B,cycle:u64){
        self.advance(cycle);self.transport.sample(bus,cycle);
        for (&pin,&n) in &self.gpio{
            let signal=bus.pwm_output(pin);
            if self.pwm.get(&pin).copied().flatten()==signal{continue}
            self.pwm.insert(pin,signal);
            for t in &self.nets[n].listeners{self.devices.get_mut(&t.id).unwrap().model.pwm(&t.name,signal);}
            self.events.borrow_mut().push(cycle,"pwm",format!("GPIO{pin}"),json!({"signal":signal}));
        }
    }
    pub(crate) fn avr_levels(&mut self, cycle:u64, enabled:u128, levels:u128) {
        let value=|pin:u8| (enabled&(1u128<<pin)!=0).then_some(levels&(1u128<<pin)!=0);
        let pins=self.gpio.keys().map(|&p|(p,value(p))).collect();
        self.observe_many(cycle,pins);
        let controls:Vec<_>=self.transport.control_pins().map(|p|(p,value(p))).collect();
        for (pin,level) in controls { self.transport.gpio_control(pin,level); }
    }
    pub(crate) fn avr_inputs(&mut self)->(u128,u128) {
        self.ready.clear();self.released.clear();
        self.driven.iter().fold((0,0),|(mask,levels),(&pin,&value)|
            (mask|(1u128<<pin),levels|if value {1u128<<pin} else {0}))
    }
    pub(crate) fn avr_tick(&mut self,cycle:u64) { self.advance(cycle); }
    pub(crate) fn avr_uart_rx(&mut self,cycle:u64,accept:impl Fn(u8)->bool)->Vec<UartInput>{self.transport.uart_rx_where(cycle,accept)}
    pub(crate) fn avr_pwm(&mut self,cycle:u64,pin:u8,signal:Option<(f64,u32)>) {
        self.transport.avr_pwm(cycle,pin,signal);
        if self.pwm.get(&pin).copied().flatten()==signal {return}
        self.pwm.insert(pin,signal);
        if let Some(&n)=self.gpio.get(&pin) {
            for t in &self.nets[n].listeners {self.devices.get_mut(&t.id).unwrap().model.pwm(&t.name,signal);}
            self.events.borrow_mut().push(cycle,"pwm",format!("GPIO{pin}"),json!({"signal":signal}));
        }
    }
    pub(crate) fn avr_adc_inputs(&self,chip:Chip)->Result<Vec<(u8,u32)>,String>{let mut values=self.transport.avr_adc_inputs(chip)?;values.extend(self.physical_avr_adc(chip));Ok(values)}
    pub(crate) fn avr_spi(&mut self,chip:Chip,cs:u128,byte:u8)->u8{let(sclk,mosi,miso,_)=chip.avr_spi_pins();self.transport.spi_transfer_mask(0,1u128<<sclk,1u128<<mosi,Some(miso),cs,&[byte],1)[0]}
    pub(crate) fn avr_adc_sample(&mut self,cycle:u64,pin:u8,raw:u16){self.transport.avr_adc_sample(cycle,pin,raw);}
    pub(crate) fn snapshot(&self)->Value{
        let states:BTreeMap<_,_>=self.devices.iter().map(|(id,d)|(id,d.model.state())).collect();
        let nets:BTreeMap<_,_>=self.nets.iter().map(|n|(&n.id,json!({"level":n.level,"endpoints":n.endpoints,"drivers":n.drives}))).collect();
        let mut state=json!({"cycle":self.now,"components":states,"peripherals":self.transport.snapshot(),"nets":nets,"unstable":self.unstable});
        if let Some(p)=&self.physics{state["physical"]=p.snapshot();state["physical"]["error"]=json!(self.physical_error);}
        state
    }
    pub(crate) fn trace_start(&mut self,names:Vec<String>,capacity:usize)->Result<(),String>{
        self.trace.start(self.now,self.nets.iter().map(|n|(n.id.clone(),n.level)).collect(),names,capacity)
    }
    pub(crate) fn trace_stop(&mut self){self.trace.stop(self.now);}
    pub(crate) fn trace_read(&self)->Value{self.trace.snapshot(self.now)}
    pub(crate) fn trace_vcd(&self)->String{self.trace.vcd(self.hz,self.now)}
    pub(crate) fn uart_capture(&mut self,enabled:bool){self.uart_capture=enabled;if enabled{for q in &mut self.uart{q.clear();}self.uart_dropped=[0;4];}}
    pub(crate) fn uart_read(&mut self,port:u8)->Value{
        let i=port as usize;let data:Vec<_>=self.uart[i].drain(..).collect();
        json!({"port":port,"bytes":data,"dropped":std::mem::take(&mut self.uart_dropped[i])})
    }
}
pub(crate) struct Adapter(pub SharedBoard);
impl BoardModel for Adapter{
    fn name(&self)->&'static str{"pinarium"}
    fn uses_gpio_waveform(&self)->bool{true}
    fn uses_gpio_edges(&self)->bool{true}
    fn uses_spi_pins(&self)->bool{self.0.borrow().transport.has_spi()}
    fn uses_uart_pins(&self)->bool{true}
    fn i2c_devices(&mut self)->Vec<(u8,u8,Box<dyn esp_periph::i2c::I2cDevice>)>{self.0.borrow().transport.i2c_devices()}
    fn spi_transfer_pins(&mut self,host:u8,pins:SpiPins,tx:&[u8],rx_len:usize)->Vec<u8>{self.0.borrow_mut().transport.spi_transfer(host,pins,tx,rx_len)}
    fn uart_tx(&mut self,cycle:u64,route:UartRoute,byte:u8){
        let mut b=self.0.borrow_mut();let port=route.port;
        if b.uart_capture&&port<4{if b.uart[port].len()==65536{b.uart[port].pop_front();b.uart_dropped[port]=b.uart_dropped[port].saturating_add(1);}b.uart[port].push_back(byte);}
        b.transport.uart_tx(cycle,route,byte);
    }
    fn uart_rx(&mut self,cycle:u64)->Vec<UartInput>{self.0.borrow_mut().transport.uart_rx(cycle)}
    fn rmt_frame(&mut self,pin:u8,bits:&[bool]){self.0.borrow_mut().transport.rmt_frame(pin,bits);}
    fn guest_reset(&mut self,cycle:u64,cause:u32){
        let mut b=self.0.borrow_mut();let pins=b.gpio.keys().map(|&p|(p,None)).collect();
        b.observe_many(cycle,pins);let controls:Vec<_>=b.transport.control_pins().collect();for pin in controls{b.transport.gpio_control(pin,None);}b.transport.reset(cycle);b.pwm.clear();
        for d in b.devices.values_mut(){for(name,dir)in d.model.terminals(){if dir.receives(){d.model.pwm(name,None);}}}
        b.event(cycle,"guest-reset",json!({"cause":cause}));
    }
    fn gpio_waveform_at(&mut self,cycle:u64,routes:PinRoutes<'_>){
        let mut b=self.0.borrow_mut();
        let pins=b.gpio.keys().map(|&p|(p,routes.software_output(p))).collect();
        b.observe_many(cycle,pins);
        let controls:Vec<_>=b.transport.control_pins().map(|p|(p,routes.software_output(p))).collect();
        for(pin,level)in controls{b.transport.gpio_control(pin,level);}
    }
    fn input_levels(&self)->Vec<(u8,bool)>{self.0.borrow().driven.iter().map(|(&p,&v)|(p,v)).collect()}
    fn next_deadline(&self)->Option<u64>{self.0.borrow().next_deadline()}
    fn advance_inputs_with_clock(&mut self,cycle:u64,clock:&dyn Fn(u8)->Option<(f64,u32)>){
        let mut b=self.0.borrow_mut();
        if b.physics.as_ref().is_some_and(|p|p.deadline()<=cycle){
            let pins:Vec<_>=b.gpio.keys().copied().collect();
            for pin in pins{let signal=clock(pin);if b.pwm.get(&pin).copied().flatten()!=signal{let now=b.now;b.avr_pwm(now,pin,signal);}}
        }
        b.advance(cycle);
    }
    fn advance_to(&mut self,cycle:u64){self.0.borrow_mut().advance(cycle);}
    fn take_edges(&mut self)->Vec<BoardEdge>{std::mem::take(&mut self.0.borrow_mut().ready)}
    fn released_inputs(&mut self)->Vec<u8>{std::mem::take(&mut self.0.borrow_mut().released).into_iter().collect()}
}
#[cfg(test)]
mod tests{
    use super::*;
    const CIRCUIT:&str=r#"{"board":"esp32-s3","components":[{"id":"sensor","model":{"type":"hc-sr04","distance_cm":50}}],"connections":[["esp32.GPIO4","sensor.TRIG"],["sensor.ECHO","esp32.GPIO5"]]}"#;
    #[test]fn scheduled_input_returns_to_connected_pin(){
        let b=Circuit::from_json(CIRCUIT).unwrap().instantiate(1_000_000).unwrap();
        b.borrow_mut().observe_many(0,vec![(4,Some(true))]);
        b.borrow_mut().observe_many(10,vec![(4,Some(false))]);
        let mut a=Adapter(b);assert_eq!(a.next_deadline(),Some(210));
        a.advance_to(209);assert!(a.take_edges().is_empty());
        a.advance_to(210);assert_eq!(a.take_edges(),vec![BoardEdge{cycle:210,pin:5,level:true}]);
        a.advance_to(3125);assert_eq!(a.take_edges(),vec![BoardEdge{cycle:3125,pin:5,level:false}]);
    }
    #[test]fn chip_specific_pin_validation(){
        let led=|board:&str,pin:u8|json!({"board":board,"components":[{"id":"led","model":{"type":"led"}}],"connections":[[format!("esp32.GPIO{pin}"),"led.IN"]]}).to_string();
        assert!(Circuit::from_json(&led("esp32",34)).unwrap().instantiate(1_000_000).is_err());
        assert!(Circuit::from_json(&led("esp32-c3",22)).unwrap().instantiate(1_000_000).is_err());
        assert!(Circuit::from_json(&led("esp32-c6",22)).unwrap().instantiate(1_000_000).is_ok());
        assert!(Circuit::from_json(&led("esp32-s3",46)).unwrap().instantiate(1_000_000).is_err());
    }
    #[test]fn direct_connections_pull_and_conflict(){
        let b=Circuit::from_json(r#"{"board":"esp32-s3","components":[{"id":"a","model":{"type":"digital-io","drive":"high"}},{"id":"b","model":{"type":"digital-io","drive":"high-z"}},{"id":"led","model":{"type":"led"}}],"connections":[["a.IO","led.IN"],["b.IO","led.IN"]],"nets":[{"id":"bus","endpoints":["a.IO","b.IO"],"pull":"up","open_drain":["a.IO"]}]}"#).unwrap().instantiate(1_000_000).unwrap();
        let mut b=b.borrow_mut();assert_eq!(b.snapshot()["components"]["led"]["on"],true);
        b.configure("a","drive",json!("low")).unwrap();assert_eq!(b.snapshot()["nets"]["bus"]["level"],"low");
        b.configure("b","drive",json!("high")).unwrap();assert_eq!(b.snapshot()["nets"]["bus"]["level"],"conflict");
        b.configure("a","drive",json!("high-z")).unwrap();assert_eq!(b.snapshot()["components"]["led"]["on"],true);
    }
    #[test]fn mcu_external_release(){
        let b=Circuit::from_json(r#"{"board":"esp32-s3","components":[{"id":"io","model":{"type":"digital-io","drive":"low"}}],"connections":[["io.IO","esp32.GPIO4"]]}"#).unwrap().instantiate(1_000_000).unwrap();
        let mut a=Adapter(b.clone());assert_eq!(a.input_levels(),vec![(4,false)]);
        b.borrow_mut().configure("io","drive",json!("high-z")).unwrap();assert_eq!(a.released_inputs(),vec![4]);assert!(a.input_levels().is_empty());
    }
    #[test]fn invalid_pin_rejected(){let bad=CIRCUIT.replace("GPIO4","GPIO23");assert!(Circuit::from_json(&bad).unwrap().instantiate(1_000_000).is_err());}
}
