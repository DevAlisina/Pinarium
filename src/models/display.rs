//! SPI DCS display transport.
use crate::{DeviceRegistry,transport::{Connection,PeripheralModel}};
use esp_soc::devices::DcsPanel;
use serde::Deserialize;
use serde_json::{json,Value};
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Config{#[serde(rename="type")]kind:String,dc_pin:u8}
struct Display{panel:DcsPanel,dc:u8}
pub(crate) fn register(r:&mut DeviceRegistry){for n in ["st7789","ili9341"]{r.register(n,build).expect("unique display");}}
fn build(c:&Connection,v:Value)->Result<Box<dyn PeripheralModel>,String>{
    if !matches!(c,Connection::Spi{..}){return Err("DCS display requires SPI".into())}
    let c:Config=serde_json::from_value(v).map_err(|e|e.to_string())?;
    let panel=if c.kind=="st7789"{DcsPanel::st7789()}else{DcsPanel::new(240,320)};
    Ok(Box::new(Display{panel,dc:c.dc_pin}))
}
impl PeripheralModel for Display{
    fn control_pins(&self)->Vec<u8>{vec![self.dc]}
    fn gpio_control(&mut self,p:u8,level:Option<bool>){if p==self.dc{self.panel.dc=level.unwrap_or(false);}}
    fn spi_transfer(&mut self,tx:&[u8],rx:usize)->Vec<u8>{for &b in tx{self.panel.byte(b)}vec![0xff;rx]}
    fn state(&self)->Value{json!({"width":self.panel.cols,"height":self.panel.rows,"on":self.panel.on&&!self.panel.sleeping,"invert":self.panel.inverted,"version":self.panel.pixels_written,"format":"rgb565","pixels":self.panel.gram,"madctl":self.panel.madctl,"frames":self.panel.frames})}
}
#[cfg(test)]
mod tests{
    use super::*;
    #[test]fn write_pixel(){
        let c=Connection::Spi{host:2,sclk:10,mosi:11,miso:None,cs:13};
        let mut d=build(&c,json!({"type":"st7789","dc_pin":14})).unwrap();
        d.gpio_control(14,Some(false));d.spi_transfer(&[0x11,0x29,0x2c],0);d.gpio_control(14,Some(true));d.spi_transfer(&[0xf8,0x00],0);
        assert_eq!(d.state()["pixels"][0],0xf800);
    }
}
