//! Machine-readable model descriptors shared by native and managed hosts.
use crate::{ComponentRegistry,DeviceRegistry};
use serde_json::{json,Value};
use std::collections::BTreeSet;

pub fn describe(components:&ComponentRegistry,peripherals:&DeviceRegistry)->Value{
    let standard:Vec<Value>=serde_json::from_str(include_str!("models/catalog.json")).expect("valid standard catalog");
    let mut result=Vec::new();
    let mut found=BTreeSet::new();
    for mut model in standard{
        let name=model["name"].as_str().unwrap().to_owned();
        if model["bus"]==""{
            if !components.names().contains(&name.as_str()){continue}
            let mut config=model["defaults"].clone();config["type"]=json!(name);
            if let Ok(instance)=components.create(config){
                model["terminal_directions"]=json!(instance.terminals().iter().map(|(p,d)|(*p,match d{crate::components::Direction::Input=>"input",crate::components::Direction::Output=>"output",crate::components::Direction::Bidirectional=>"bidirectional"})).collect::<std::collections::BTreeMap<_,_>>());
            }
        }else if !peripherals.names().contains(&name.as_str()){continue}
        found.insert(name);result.push(model);
    }
    for name in components.names().into_iter().chain(peripherals.names()){
        if found.insert(name.to_owned()){
            if let Some(model)=components.descriptor(name).or_else(||peripherals.descriptor(name)){result.push(model.clone());}
            else {result.push(json!({"name":name,"custom":true}));}
        }
    }
    json!(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]fn standard_catalog_matches_registries(){
        let c=ComponentRegistry::default();let p=DeviceRegistry::default();let entries=describe(&c,&p);
        assert_eq!(entries.as_array().unwrap().len(),c.names().len()+p.names().len());
        for entry in entries.as_array().unwrap(){assert!(entry.get("fields").is_some(),"{}",entry);}
    }
}
