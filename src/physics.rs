//! Coupled lumped electromechanical models on the guest's virtual clock.
use crate::analog::{Analog,AnalogConfig};
use crate::backend::Chip;
use esp_periph::analog::AnalogStream;
use serde::Deserialize;
use serde_json::{json,Value};
use std::collections::{BTreeMap,BTreeSet};

fn rate()->u32{1000}
fn zero()->f64{0.}
fn resistance()->f64{2.}
fn inductance()->f64{0.001}
fn constant()->f64{0.02}
fn inertia()->f64{0.0001}
fn friction()->f64{0.0001}
fn speed()->f64{360.}
fn acceleration()->f64{3600.}
fn steps()->f64{200.}
fn torque()->f64{0.2}
fn idle()->f64{0.02}
fn stall()->f64{0.6}
fn charged()->f64{1.}
fn valid(v:f64,min:f64,max:f64)->bool{v.is_finite()&&v>=min&&v<=max}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PhysicalConfig{
    #[serde(default="rate")] pub rate_hz:u32,
    #[serde(default)] batteries:Vec<BatteryConfig>,
    #[serde(default)] actuators:Vec<ActuatorConfig>,
    #[serde(default)] feedback:Vec<FeedbackConfig>,
    pub analog:Option<AnalogConfig>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct BatteryConfig{
    id:String,voltage_v:f64,empty_voltage_v:f64,capacity_ah:f64,internal_ohms:f64,
    #[serde(default="charged")] initial_charge:f64,
    #[serde(default)] base_load_a:f64,
}
#[derive(Deserialize)]
#[serde(tag="type",rename_all="kebab-case",deny_unknown_fields)]
enum ActuatorConfig{
    DcMotor{id:String,driver:String,channel:u8,battery:String,
        #[serde(default="resistance")] resistance_ohms:f64,
        #[serde(default="inductance")] inductance_h:f64,
        #[serde(default="constant")] torque_constant:f64,
        #[serde(default="constant")] back_emf_constant:f64,
        #[serde(default="inertia")] inertia_kg_m2:f64,
        #[serde(default="friction")] viscous_friction:f64,
        #[serde(default)] load_nm:f64},
    Servo{id:String,driver:String,#[serde(default)] channel:u8,battery:String,
        #[serde(default="speed")] speed_deg_s:f64,
        #[serde(default="torque")] stall_torque_nm:f64,
        #[serde(default="idle")] idle_current_a:f64,
        #[serde(default="stall")] stall_current_a:f64,
        #[serde(default)] load_nm:f64,
        #[serde(default="zero")] initial_angle_deg:f64},
    Stepper{id:String,driver:String,battery:String,
        #[serde(default="steps")] steps_per_revolution:f64,
        #[serde(default="speed")] speed_deg_s:f64,
        #[serde(default="acceleration")] acceleration_deg_s2:f64,
        #[serde(default="torque")] holding_torque_nm:f64,
        #[serde(default="stall")] current_a:f64,
        #[serde(default)] load_nm:f64},
}
#[derive(Deserialize)]
#[serde(tag="type",rename_all="kebab-case",deny_unknown_fields)]
enum FeedbackConfig{
    Encoder{source:String,target:String,edges_per_revolution:u32},
    Angle{source:String,target:String},
    Current{source:String,target:String},
}
struct Battery{cfg:BatteryConfig,charge:f64,voltage:f64,current:f64}
impl Battery{
    fn open(&self)->f64{self.cfg.empty_voltage_v+(self.cfg.voltage_v-self.cfg.empty_voltage_v)*self.charge}
}
struct Motor{
    resistance:f64,inductance:f64,kt:f64,ke:f64,inertia:f64,friction:f64,
    current:f64,omega:f64
}
enum Motion{
    Dc{channel:u8,motor:Motor},
    Servo{channel:u8,speed:f64,torque:f64,idle:f64,stall:f64,target:f64},
    Stepper{steps:f64,speed:f64,acceleration:f64,torque:f64,current:f64,target:f64,rate:f64},
}
struct Actuator{driver:String,battery:String,load:f64,position:f64,current:f64,velocity:f64,drive:f64,kind:Motion}
impl Actuator{
    fn step(&mut self,dt:f64,voltage:f64,command:&Value){
        match &mut self.kind{
            Motion::Dc{channel,motor:m}=>{
                let key=if *channel==0{"a"}else{"b"};
                let mode=command[key].as_str().unwrap_or("coast");
                let duty=command[if *channel==0{"duty_a"}else{"duty_b"}].as_f64().unwrap_or(0.)/65535.;
                let signed=command["channels"][*channel as usize]["signed_duty"].as_f64().map(|v|v/65535.)
                    .unwrap_or(match mode{"forward"=>duty,"reverse"=>-duty,_=>0.});
                self.drive=signed.clamp(-1.,1.);
                let open=matches!(mode,"coast"|"sleep"|"standby");
                let a=m.inductance/dt+m.resistance;
                let d=m.inertia/dt+m.friction;
                // Backward Euler on the coupled electrical and mechanical equations.
                let previous=m.omega;
                let opposing=self.load*previous.signum();
                if open{
                    m.current=0.;
                    m.omega=(m.inertia/dt*previous-opposing)/d;
                    if m.omega.signum()!=previous.signum(){m.omega=0.;}
                }else{
                    let x=m.inductance/dt*m.current+voltage*self.drive;
                    let free_torque=m.kt*x/a;
                    let load=if previous.abs()<1e-9{free_torque.clamp(-self.load,self.load)}else{opposing};
                    let y=m.inertia/dt*previous-load;
                    let det=a*d+m.kt*m.ke;
                    m.current=(x*d-m.ke*y)/det;
                    m.omega=(a*y+m.kt*x)/det;
                }
                self.velocity=m.omega*180./std::f64::consts::PI;
                self.position+=self.velocity*dt;
                self.current=if open{0.}else{m.current*self.drive};
            }
            Motion::Servo{channel,speed,torque,idle,stall,target}=>{
                let pulse=command["channels"][*channel as usize]["pulse_us"].as_f64();
                let input=command["angle_deg"].as_f64().or_else(||pulse.filter(|p|(500.0..=2500.0).contains(p)).map(|p|((p-1000.)*0.18).clamp(0.,180.)));
                if let Some(v)=input{*target=v.clamp(0.,180.);}
                let delta=*target-self.position;
                let available=(1.-self.load/ *torque).clamp(0.,1.)*(voltage/5.).clamp(0.,1.3);
                let movement=if input.is_some(){delta.clamp(-*speed*available*dt,*speed*available*dt)}else{0.};
                self.velocity=movement/dt;self.position=(self.position+movement).clamp(0.,180.);
                self.current=if voltage<=0.||input.is_none(){0.}else{*idle+(*stall-*idle)*if delta.abs()>0.01{(self.load/ *torque).clamp(0.,1.).max(0.2)}else{(self.load/ *torque).clamp(0.,1.)}};
                self.drive=if input.is_some(){delta.signum()}else{0.};
            }
            Motion::Stepper{steps,speed,acceleration,torque,current,target,rate}=>{
                let enabled=command["enabled"].as_bool().or_else(||command["energized"].as_bool()).unwrap_or(false);
                if let Some(v)=command["position_full_steps"].as_f64().or_else(||command["steps"].as_f64()).or_else(||command["half_steps"].as_f64()){
                    *target=v*360./ *steps;
                }
                let delta=*target-self.position;
                let available=(1.-self.load/ *torque).clamp(0.,1.)*(voltage/5.).clamp(0.,1.3);
                let max_speed=*speed*available;
                let max_accel=*acceleration*available;
                let desired=if enabled{delta.signum()*max_speed.min((2.*max_accel*delta.abs()).sqrt())}else{0.};
                let accel=if enabled&&max_accel>0.{max_accel}else{*acceleration};
                *rate+=(desired-*rate).clamp(-accel*dt,accel*dt);
                let movement=*rate*dt;
                if enabled&&movement.signum()==delta.signum()&&movement.abs()>=delta.abs(){self.position=*target;*rate=0.;}else{self.position+=movement;}
                self.velocity=*rate;self.current=if enabled&&voltage>0.{*current}else{0.};self.drive=desired.signum();
            }
        }
    }
    fn snapshot(&self)->Value{
        let winding=match &self.kind{Motion::Dc{motor,..}=>Some(motor.current),_=>None};
        json!({"angle_deg":self.position,"velocity_deg_s":self.velocity,"rpm":self.velocity/6.,"supply_current_a":self.current,"winding_current_a":winding,"drive":self.drive,"load_nm":self.load,"battery":self.battery})
    }
}
enum Feedback{Encoder{source:String,target:String,edges:u32,last:i64},Angle{source:String,target:String},Current{source:String,target:String}}
pub(crate) struct Action{pub at:u64,pub target:String,pub key:&'static str,pub value:Value}
pub(crate) struct Physics{
    period:u64,rate:u32,hz:u64,next:u64,
    batteries:BTreeMap<String,Battery>,actuators:BTreeMap<String,Actuator>,feedback:Vec<Feedback>,
    analog:Option<Analog>,streams:BTreeMap<u8,AnalogStream>,adc:BTreeMap<u8,f64>,revision:u64,
    digital:BTreeMap<String,bool>,
}
impl Physics{
    pub fn new(c:PhysicalConfig,hz:u64,chip:Chip,components:&BTreeMap<String,String>,peripherals:&BTreeMap<String,String>,nets:&BTreeSet<String>,reserved:&BTreeSet<u8>)->Result<Self,String>{
        if !(100..=10000).contains(&c.rate_hz)||hz==0||hz%u64::from(c.rate_hz)!=0{return Err("physical rate must be 100..10000 Hz and divide the board clock".into())}
        if c.batteries.len()>32||c.actuators.len()>64||c.feedback.len()>128{return Err("physical model limits exceeded".into())}
        let mut ids:BTreeSet<String>=components.keys().chain(peripherals.keys()).cloned().collect();
        let mut batteries=BTreeMap::new();
        for b in c.batteries{
            if b.id.is_empty()||!ids.insert(b.id.clone())||!valid(b.voltage_v,0.1,60.)||!valid(b.empty_voltage_v,0.,b.voltage_v)||!valid(b.capacity_ah,0.001,1000.)||!valid(b.internal_ohms,0.,100.)||!valid(b.initial_charge,0.,1.)||!valid(b.base_load_a,0.,100.){return Err("invalid battery configuration".into())}
            let mut state=Battery{charge:b.initial_charge,voltage:0.,current:b.base_load_a,cfg:b};state.voltage=state.open();
            batteries.insert(state.cfg.id.clone(),state);
        }
        let mut actuators=BTreeMap::new();let mut routes=BTreeSet::new();
        for a in c.actuators{
            let (id,driver,battery,load,position,kind,channel)=match a{
                ActuatorConfig::DcMotor{id,driver,channel,battery,resistance_ohms:r,inductance_h:l,torque_constant:kt,back_emf_constant:ke,inertia_kg_m2:j,viscous_friction:b,load_nm:load}
                    if channel<2&&components.get(&driver).is_some_and(|k|matches!(k.as_str(),"tb6612fng"|"l298n"|"l293d"|"drv8833"))&&valid(r,0.01,1e5)&&valid(l,1e-7,100.)&&valid(kt,1e-6,100.)&&valid(ke,1e-6,100.)&&valid(j,1e-10,100.)&&valid(b,0.,100.)=>
                        (id,driver,battery,load,0.,Motion::Dc{channel,motor:Motor{resistance:r,inductance:l,kt,ke,inertia:j,friction:b,current:0.,omega:0.}},channel),
                ActuatorConfig::Servo{id,driver,channel,battery,speed_deg_s:s,stall_torque_nm:t,idle_current_a:i,stall_current_a:j,load_nm:load,initial_angle_deg:p}
                    if ((channel==0&&components.get(&driver).is_some_and(|k|k=="sg90"))||(channel<16&&peripherals.get(&driver).is_some_and(|k|k=="pca9685")))&&valid(s,1.,10000.)&&valid(t,0.0001,100.)&&valid(i,0.,100.)&&valid(j,i,100.)&&valid(p,0.,180.)=>
                        (id,driver,battery,load,p,Motion::Servo{channel,speed:s,torque:t,idle:i,stall:j,target:p},channel),
                ActuatorConfig::Stepper{id,driver,battery,steps_per_revolution:steps,speed_deg_s:s,acceleration_deg_s2:a,holding_torque_nm:t,current_a:i,load_nm:load}
                    if components.get(&driver).is_some_and(|k|matches!(k.as_str(),"a4988"|"drv8825"|"28byj-48"))&&valid(steps,1.,100000.)&&valid(s,1.,100000.)&&valid(a,1.,1e7)&&valid(t,0.0001,100.)&&valid(i,0.,100.)=>
                        (id,driver,battery,load,0.,Motion::Stepper{steps,speed:s,acceleration:a,torque:t,current:i,target:0.,rate:0.},0),
                _=>return Err("invalid actuator or driver configuration".into())
            };
            if id.is_empty()||!ids.insert(id.clone())||!batteries.contains_key(&battery)||!valid(load,0.,100.)||!routes.insert((driver.clone(),channel)){return Err("invalid or duplicate physical actuator".into())}
            actuators.insert(id,Actuator{driver,battery,load,position,current:0.,velocity:0.,drive:0.,kind});
        }
        let mut feedback=Vec::new();let mut targets=BTreeSet::new();
        for f in c.feedback{
            let (target,model)=match f{
                FeedbackConfig::Encoder{source,target,edges_per_revolution:edges} if actuators.contains_key(&source)&&components.get(&target).is_some_and(|k|k=="wheel-encoder")&&(1..=65536).contains(&edges)=>{
                    let last=(actuators[&source].position/360.*f64::from(edges)).floor() as i64;
                    (target.clone(),Feedback::Encoder{source,target,edges,last})
                }
                FeedbackConfig::Angle{source,target} if actuators.contains_key(&source)&&peripherals.get(&target).is_some_and(|k|k=="as5600")=>(target.clone(),Feedback::Angle{source,target}),
                FeedbackConfig::Current{source,target} if (actuators.contains_key(&source)||batteries.contains_key(&source))&&peripherals.get(&target).is_some_and(|k|k=="ina219")=>(target.clone(),Feedback::Current{source,target}),
                _=>return Err("invalid physical feedback link".into())
            };
            if !targets.insert(target){return Err("duplicate physical feedback target".into())}feedback.push(model);
        }
        let battery_ids:BTreeSet<String>=batteries.keys().cloned().collect();
        let analog=c.analog.map(|a|Analog::new(a,nets,&battery_ids)).transpose()?;
        let mut streams=BTreeMap::new();let mut adc=BTreeMap::new();
        if let Some(a)=&analog{
            for d in &a.inputs{if !components.get(&d.component).is_some_and(|k|k=="digital-io")||!targets.insert(d.component.clone()){return Err("analog input requires a unique digital-io component".into())}}
            for d in &a.adc{
                if !chip.adc_gpio(d.pin)||reserved.contains(&d.pin)||adc.insert(d.pin,0.).is_some(){return Err("invalid or occupied analog ADC pin".into())}
                if !chip.is_avr(){streams.insert(d.pin,AnalogStream::new(c.rate_hz,0.,0).map_err(str::to_owned)?);}
            }
        }
        let period=hz/u64::from(c.rate_hz);
        Ok(Self{period,rate:c.rate_hz,hz,next:period,batteries,actuators,feedback,analog,streams,adc,revision:0,digital:BTreeMap::new()})
    }
    pub fn deadline(&self)->u64{self.next}
    pub fn revision(&self)->u64{self.revision}
    pub fn has_adc(&self)->bool{!self.adc.is_empty()}
    pub fn adc(&self)->&BTreeMap<u8,f64>{&self.adc}
    pub fn streams(&self)->&BTreeMap<u8,AnalogStream>{&self.streams}
    pub fn owns_target(&self,id:&str)->bool{
        self.feedback.iter().any(|f|match f{Feedback::Encoder{target,..}|Feedback::Angle{target,..}|Feedback::Current{target,..}=>target==id})||
            self.analog.as_ref().is_some_and(|a|a.inputs.iter().any(|d|d.component==id))
    }
    pub fn configure(&mut self,id:&str,key:&str,value:&Value)->Option<Result<(),String>>{
        if let Some(a)=self.actuators.get_mut(id){return Some(if key=="load_nm"{value.as_f64().filter(|&v|valid(v,0.,100.)).map(|v|a.load=v).ok_or_else(||"invalid mechanical load".into())}else{Err("unknown actuator parameter".into())})}
        if let Some(b)=self.batteries.get_mut(id){return Some(if key=="base_load_a"{value.as_f64().filter(|&v|valid(v,0.,100.)).map(|v|b.cfg.base_load_a=v).ok_or_else(||"invalid battery load".into())}else{Err("unknown battery parameter".into())})}
        None
    }
    pub fn tick(&mut self,cycle:u64,command:impl Fn(&str)->Value,net:impl Fn(&str)->Option<bool>)->Result<Vec<Action>,String>{
        let dt=1./f64::from(self.rate);
        let mut actions=Vec::new();
        let supply:BTreeMap<_,_>=self.batteries.iter().map(|(id,b)|(id.clone(),b.voltage)).collect();
        if let Some(a)=&mut self.analog{
            a.step(dt,&net,&supply)?;
            for d in &a.adc{
                let v=a.voltage(&d.node);
                self.adc.insert(d.pin,v);
                if let Some(stream)=self.streams.get(&d.pin){stream.push(&[v.clamp(0.,100.) as f32],cycle,self.hz).map_err(str::to_owned)?;}
            }
            for d in &a.inputs{
                let v=a.voltage(&d.node);
                let old=self.digital.get(&d.component).copied();
                let level=if v>=d.high_v{true}else if v<=d.low_v{false}else{old.unwrap_or(false)};
                if old!=Some(level){self.digital.insert(d.component.clone(),level);actions.push(Action{at:cycle,target:d.component.clone(),key:"drive",value:json!(if level{"high"}else{"low"})});}
            }
        }
        let mut currents:BTreeMap<String,f64>=self.batteries.iter().map(|(id,b)|(id.clone(),b.cfg.base_load_a)).collect();
        for a in self.actuators.values_mut(){
            a.step(dt,supply[&a.battery],&command(&a.driver));
            if ![a.position,a.velocity,a.current,a.drive].iter().all(|v|v.is_finite()){return Err("nonfinite actuator state".into())}
            *currents.get_mut(&a.battery).unwrap()+=a.current;
        }
        if let Some(a)=&self.analog{for (id,i) in &a.battery_currents{*currents.get_mut(id).unwrap()+=i;}}
        for (id,b) in &mut self.batteries{
            b.current=currents[id];b.charge=(b.charge-b.current*dt/(3600.*b.cfg.capacity_ah)).clamp(0.,1.);
            b.voltage=if b.charge==0.{0.}else{(b.open()-b.cfg.internal_ohms*b.current).clamp(0.,b.cfg.voltage_v*1.1)};
        }
        for f in &mut self.feedback{match f{
            Feedback::Encoder{source,target,edges,last}=>{
                let position=(self.actuators[source.as_str()].position/360.*f64::from(*edges)).floor() as i64;
                let delta=position.saturating_sub(*last);let count=delta.unsigned_abs();
                if count>4096||count>=self.period{return Err("encoder edge rate exceeds simulation resolution".into())}
                for i in 0..count{actions.push(Action{at:cycle+(i+1)*self.period/(count+1),target:target.clone(),key:"step",value:json!(delta.signum())});}
                *last=position;
            }
            Feedback::Angle{source,target}=>actions.push(Action{at:cycle,target:target.clone(),key:"angle_deg",value:json!(self.actuators[source.as_str()].position.rem_euclid(360.))}),
            Feedback::Current{source,target}=>{
                let (v,i)=if let Some(b)=self.batteries.get(source.as_str()){(b.voltage,b.current)}else{let a=&self.actuators[source.as_str()];(self.batteries[&a.battery].voltage,a.current)};
                actions.push(Action{at:cycle,target:target.clone(),key:"bus_voltage_v",value:json!(v.clamp(0.,26.))});
                actions.push(Action{at:cycle,target:target.clone(),key:"current_a",value:json!(i.clamp(-20.,20.))});
            }
        }}
        self.revision=self.revision.wrapping_add(1);self.next=cycle.saturating_add(self.period);
        Ok(actions)
    }
    pub fn snapshot(&self)->Value{json!({
        "rate_hz":self.rate,"batteries":self.batteries.iter().map(|(id,b)|(id,json!({"voltage_v":b.voltage,"current_a":b.current,"charge":b.charge,"remaining_ah":b.charge*b.cfg.capacity_ah,"base_load_a":b.cfg.base_load_a}))).collect::<BTreeMap<_,_>>(),
        "actuators":self.actuators.iter().map(|(id,a)|(id,a.snapshot())).collect::<BTreeMap<_,_>>(),
        "analog":self.analog.as_ref().map(Analog::snapshot)
    })}
}
