//! Isolated virtual radio configuration and BLE peer control.
use serde::Deserialize;
#[derive(Deserialize)]
#[serde(tag="op",rename_all="kebab-case",deny_unknown_fields)]
pub enum Request{
    WifiAp{ssid:String,channel:u8,#[serde(default)]passphrase:Option<String>,#[serde(default)]epoch_s:Option<u64>},
    BleEnable{#[serde(default)]full_controller:bool},
    BleCommand{command:String},
    BleStatus,
    BleLogs,
}
