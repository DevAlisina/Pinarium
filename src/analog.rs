//! Small grounded, lumped-element transient solver. SI units throughout.
use serde::Deserialize;
use serde_json::{json,Value};
use std::collections::{BTreeMap,BTreeSet};

#[derive(Clone,Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AnalogConfig {
    pub nodes:Vec<String>,
    #[serde(default)] pub elements:Vec<Element>,
    #[serde(default)] pub gpio_drivers:Vec<GpioDriver>,
    #[serde(default)] pub digital_inputs:Vec<DigitalInput>,
    #[serde(default)] pub adc_inputs:Vec<AdcInput>,
}
#[derive(Clone,Deserialize)]
#[serde(tag="type",rename_all="kebab-case",deny_unknown_fields)]
pub enum Element {
    Resistor { a:String,b:String,ohms:f64 },
    Capacitor { a:String,b:String,farads:f64,#[serde(default)] initial_v:f64 },
    Inductor { a:String,b:String,henries:f64,#[serde(default)] initial_a:f64 },
    CurrentSource { a:String,b:String,amps:f64 },
    VoltageSource { a:String,b:String,volts:f64,ohms:f64 },
    BatterySource { a:String,b:String,battery:String,ohms:f64 },
    Diode { a:String,b:String,forward_v:f64,on_ohms:f64 },
}
#[derive(Clone,Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GpioDriver { pub net:String,pub node:String,pub high_v:f64,pub ohms:f64 }
#[derive(Clone,Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DigitalInput { pub node:String,pub component:String,pub low_v:f64,pub high_v:f64 }
#[derive(Clone,Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AdcInput { pub node:String,pub pin:u8 }

fn finite(x:f64,lo:f64,hi:f64)->bool{x.is_finite()&&x>=lo&&x<=hi}
enum Kind { R(f64), C(f64,f64), L(f64,f64), I(f64), V(f64,f64), Battery(String,f64), D(f64,f64,bool) }
struct Branch { a:Option<usize>,b:Option<usize>,kind:Kind }
pub(crate) struct Analog {
    nodes:BTreeMap<String,usize>, volts:Vec<f64>, branches:Vec<Branch>,
    drivers:Vec<(GpioDriver,usize)>, pub inputs:Vec<DigitalInput>, pub adc:Vec<AdcInput>,
    pub battery_currents:BTreeMap<String,f64>,
}
impl Analog {
    pub fn new(c:AnalogConfig,nets:&BTreeSet<String>,batteries:&BTreeSet<String>)->Result<Self,String>{
        if c.nodes.len()>64||c.elements.len()>256||c.gpio_drivers.len()>64||c.digital_inputs.len()>64||c.adc_inputs.len()>32{return Err("analog network exceeds size limits".into())}
        let mut nodes=BTreeMap::new();
        for name in c.nodes{if name.is_empty()||name=="0"||nodes.contains_key(&name){return Err("invalid analog node".into())}nodes.insert(name,nodes.len());}
        let node=|name:&str|if name=="0"{Ok(None)}else{nodes.get(name).copied().map(Some).ok_or_else(||format!("unknown analog node {name}"))};
        let mut branches=Vec::new();
        for e in c.elements{
            let (a,b,kind)=match e{
                Element::Resistor{a,b,ohms} if finite(ohms,1e-3,1e12)=>(a,b,Kind::R(ohms)),
                Element::Capacitor{a,b,farads,initial_v} if finite(farads,1e-12,100.)&&finite(initial_v,-100.,100.)=>(a,b,Kind::C(farads,initial_v)),
                Element::Inductor{a,b,henries,initial_a} if finite(henries,1e-9,100.)&&finite(initial_a,-100.,100.)=>(a,b,Kind::L(henries,initial_a)),
                Element::CurrentSource{a,b,amps} if finite(amps,-100.,100.)=>(a,b,Kind::I(amps)),
                Element::VoltageSource{a,b,volts,ohms} if finite(volts,-100.,100.)&&finite(ohms,1e-3,1e12)=>(a,b,Kind::V(volts,ohms)),
                Element::BatterySource{a,b,battery,ohms} if batteries.contains(&battery)&&finite(ohms,1e-3,1e12)=>(a,b,Kind::Battery(battery,ohms)),
                Element::Diode{a,b,forward_v,on_ohms} if finite(forward_v,0.,10.)&&finite(on_ohms,1e-3,1e6)=>(a,b,Kind::D(forward_v,on_ohms,false)),
                _=>return Err("invalid analog element parameters".into())
            };
            let a=node(&a)?;let b=node(&b)?;if a==b{return Err("analog element terminals must differ".into())}
            branches.push(Branch{a,b,kind});
        }
        let mut drivers=Vec::new();
        for d in c.gpio_drivers{
            if !nets.contains(&d.net)||!finite(d.high_v,0.1,5.5)||!finite(d.ohms,1e-3,1e12){return Err("invalid GPIO analog driver".into())}
            let n=node(&d.node)?.ok_or("GPIO driver cannot connect directly to ground")?;drivers.push((d,n));
        }
        for d in &c.digital_inputs{node(&d.node)?;if !finite(d.low_v,0.,5.5)||!finite(d.high_v,d.low_v+1e-6,5.5){return Err("invalid digital input thresholds".into())}}
        for a in &c.adc_inputs{node(&a.node)?;}
        let volts=vec![0.;nodes.len()];
        Ok(Self{nodes,volts,branches,drivers,inputs:c.digital_inputs,adc:c.adc_inputs,battery_currents:BTreeMap::new()})
    }
    pub fn voltage(&self,node:&str)->f64{self.nodes.get(node).map_or(0.,|&n|self.volts[n])}
    fn difference(v:&[f64],b:&Branch)->f64{b.a.map_or(0.,|i|v[i])-b.b.map_or(0.,|i|v[i])}
    // A branch carries current a -> b = g*(Va-Vb) + offset.
    fn stamp(a:&mut [Vec<f64>],rhs:&mut [f64],p:Option<usize>,n:Option<usize>,g:f64,offset:f64){
        if let Some(i)=p{a[i][i]+=g;rhs[i]-=offset;}
        if let Some(j)=n{a[j][j]+=g;rhs[j]+=offset;}
        if let (Some(i),Some(j))=(p,n){a[i][j]-=g;a[j][i]-=g;}
    }
    fn solve(mut a:Vec<Vec<f64>>,mut b:Vec<f64>)->Result<Vec<f64>,String>{
        let n=b.len();
        for k in 0..n{
            let p=(k..n).max_by(|&i,&j|a[i][k].abs().total_cmp(&a[j][k].abs())).unwrap();
            if a[p][k].abs()<1e-18{return Err("singular analog network".into())}
            a.swap(k,p);b.swap(k,p);
            for i in k+1..n{let f=a[i][k]/a[k][k];a[i][k]=0.;for j in k+1..n{let v=a[k][j];a[i][j]-=f*v;}let v=b[k];b[i]-=f*v;}
        }
        for i in (0..n).rev(){for j in i+1..n{let v=b[j];b[i]-=a[i][j]*v;}b[i]/=a[i][i];}
        if b.iter().any(|x|!x.is_finite()||x.abs()>1e6){return Err("analog solution outside numerical range".into())}Ok(b)
    }
    pub fn step(&mut self,dt:f64,net:&impl Fn(&str)->Option<bool>,battery:&BTreeMap<String,f64>)->Result<(),String>{
        let n=self.volts.len();let mut solution=None;
        for _ in 0..32{
            let mut a=vec![vec![0.;n];n];let mut rhs=vec![0.;n];
            // A 1 TΩ leakage to reference gives floating nodes a defined DC state.
            for i in 0..n{a[i][i]=1e-12;}
            for b in &self.branches{
                let (g,i)=match &b.kind{
                    Kind::R(r)=>(1./r,0.),
                    Kind::C(c,v)=>(c/dt,-c/dt*v),
                    Kind::L(l,i)=>(dt/l,*i),
                    Kind::I(i)=>(0.,*i),
                    Kind::V(v,r)=>(1./r,-v/r),
                    Kind::Battery(id,r)=>(1./r,-battery[id.as_str()]/r),
                    Kind::D(v,r,on)=>if *on{(1./r,-v/r)}else{(1e-12,0.)},
                };
                Self::stamp(&mut a,&mut rhs,b.a,b.b,g,i);
            }
            for (d,i) in &self.drivers{if let Some(high)=net(&d.net){Self::stamp(&mut a,&mut rhs,Some(*i),None,1./d.ohms,-(if high{d.high_v}else{0.})/d.ohms);}}
            let v=Self::solve(a,rhs)?;
            let mut changed=false;
            for b in &mut self.branches{let delta=Self::difference(&v,b);if let Kind::D(threshold,_,on)=&mut b.kind{let next=delta>*threshold+if *on{-1e-8}else{1e-8};changed|=next!=*on;*on=next;}}
            if !changed{solution=Some(v);break}
        }
        let v=solution.ok_or("analog diode iteration did not converge")?;
        self.battery_currents.clear();
        for b in &mut self.branches{let delta=Self::difference(&v,b);match &mut b.kind{
            Kind::C(_,last)=>*last=delta,Kind::L(l,i)=>*i+=dt/ *l*delta,
            Kind::Battery(id,r)=>{*self.battery_currents.entry(id.clone()).or_default()+=(battery[id.as_str()]-delta)/ *r;},
            _=>{}
        }}
        self.volts=v;Ok(())
    }
    pub fn snapshot(&self)->Value{json!({"nodes_v":self.nodes.iter().map(|(n,&i)|(n,self.volts[i])).collect::<BTreeMap<_,_>>(),"battery_currents_a":self.battery_currents})}
}
