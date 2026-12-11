//! Chip profiles and the emulator dispatch boundary.
use crate::circuit::{Adapter, SharedBoard, VirtualBoard};
use esp_soc::{Machine, Soc, SocBus, Stop};
use emu_core::Bus;
use esp_soc::observers::{Breakpoints,Watch};
use serde::Serialize;
use serde_json::{json, Value};

/// Target microcontroller selected by the circuit's board field.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Chip {
    Esp32,
    #[serde(rename = "esp32-s3")]
    Esp32S3,
    #[serde(rename = "esp32-c3")]
    Esp32C3,
    #[serde(rename = "esp32-c6")]
    Esp32C6,
    #[serde(rename = "arduino-uno-r3")]
    UnoR3,
    #[serde(rename = "arduino-nano")]
    Nano,
    #[serde(rename = "arduino-mega-2560")]
    Mega2560,
    #[serde(rename = "arduino-mega-1280")]
    Mega1280,
    #[serde(rename = "arduino-pro-mini")]
    ProMini,
    #[serde(rename = "arduino-pro-mini-8mhz")]
    ProMini8,
    #[serde(rename = "arduino-duemilanove")]
    Duemilanove,
    #[serde(rename = "arduino-duemilanove-168")]
    Duemilanove168,
    #[serde(rename = "digispark")]
    Digispark,
}

impl Chip {
    pub const ALL: [Self; 13] = [Self::Esp32, Self::Esp32S3, Self::Esp32C3, Self::Esp32C6, Self::UnoR3, Self::Nano, Self::Mega2560, Self::Mega1280, Self::ProMini, Self::ProMini8, Self::Duemilanove, Self::Duemilanove168, Self::Digispark];

    pub fn parse(name: &str) -> Result<Self, String> {
        match name {
            "esp32" => Ok(Self::Esp32),
            "esp32-s3" => Ok(Self::Esp32S3),
            "esp32-c3" => Ok(Self::Esp32C3),
            "esp32-c6" => Ok(Self::Esp32C6),
            "arduino-uno-r3" => Ok(Self::UnoR3),
            "arduino-nano" => Ok(Self::Nano),
            "arduino-mega-2560" => Ok(Self::Mega2560),
            "arduino-mega-1280" => Ok(Self::Mega1280),
            "arduino-pro-mini" => Ok(Self::ProMini),
            "arduino-pro-mini-8mhz" => Ok(Self::ProMini8),
            "arduino-duemilanove" => Ok(Self::Duemilanove),
            "arduino-duemilanove-168" => Ok(Self::Duemilanove168),
            "digispark" => Ok(Self::Digispark),
            _ => Err(format!("unsupported board {name}")),
        }
    }
    pub const fn name(self) -> &'static str {
        match self {
            Self::Esp32 => "esp32",
            Self::Esp32S3 => "esp32-s3",
            Self::Esp32C3 => "esp32-c3",
            Self::Esp32C6 => "esp32-c6",
            Self::UnoR3 => "arduino-uno-r3",
            Self::Nano => "arduino-nano",
            Self::Mega2560 => "arduino-mega-2560",
            Self::Mega1280 => "arduino-mega-1280",
            Self::ProMini => "arduino-pro-mini",
            Self::ProMini8 => "arduino-pro-mini-8mhz",
            Self::Duemilanove => "arduino-duemilanove",
            Self::Duemilanove168 => "arduino-duemilanove-168",
            Self::Digispark => "digispark",
        }
    }
    pub const fn clock_hz(self) -> u64 {
        match self {
            Self::Esp32 => esp32::periph::CPU_HZ,
            Self::Esp32S3 => esp32s3::periph::CPU_HZ,
            Self::Esp32C3 => esp32c3::periph::CPU_HZ,
            Self::Esp32C6 => esp32c6::periph::CPU_HZ,
            Self::ProMini8 => 8_000_000,
            Self::Digispark => 16_500_000,
            _ => 16_000_000,
        }
    }
    pub const fn is_avr(self) -> bool { !matches!(self, Self::Esp32 | Self::Esp32S3 | Self::Esp32C3 | Self::Esp32C6) }
    pub const fn avr_mega(self) -> bool { matches!(self, Self::Mega1280 | Self::Mega2560) }
    pub const fn avr_mcu(self) -> &'static str {
        match self { Self::Mega2560=>"atmega2560", Self::Mega1280=>"atmega1280", Self::Duemilanove168=>"atmega168", Self::Digispark=>"attiny85", _=>"atmega328p" }
    }
    pub const fn avr_layout(self) -> u32 { if self.avr_mega(){1}else if matches!(self,Self::Digispark){2}else{0} }
    pub const fn avr_mv(self) -> u32 { if matches!(self,Self::ProMini8){3300}else{5000} }
    pub const fn avr_flash(self) -> usize {
        match self {Self::Mega2560=>262144,Self::Mega1280=>131072,Self::Duemilanove168=>16384,Self::Digispark=>8192,_=>32768}
    }
    pub const fn avr_eeprom(self) -> usize {
        match self {Self::Mega2560|Self::Mega1280=>4096,Self::Duemilanove168|Self::Digispark=>512,_=>1024}
    }
    pub fn avr_adc_channel(self,pin:u8)->Option<u8>{
        if !self.is_avr()||!self.adc_gpio(pin){return None}
        if self.avr_mega(){Some(pin-54)}else if self==Self::Digispark{match pin{5=>Some(0),2=>Some(1),4=>Some(2),3=>Some(3),_=>None}}else{Some(pin-14)}
    }
    pub fn avr_adc_pin(self,channel:u8)->Option<u8>{
        (0..=69).find(|&p|self.avr_adc_channel(p)==Some(channel))
    }
    pub const fn avr_i2c_pins(self)->(u8,u8){if self.avr_mega(){(20,21)}else{(18,19)}}
    pub const fn avr_spi_pins(self)->(u8,u8,u8,u8){if self.avr_mega(){(52,51,50,53)}else{(13,11,12,10)}}
    pub const fn avr_uart_pins(self,port:usize)->Option<(u8,u8)>{
        if matches!(self,Self::Digispark){return None}
        match port{0=>Some((1,0)),1 if self.avr_mega()=>Some((18,19)),2 if self.avr_mega()=>Some((16,17)),3 if self.avr_mega()=>Some((14,15)),_=>None}
    }
    pub const fn gpio_prefix(self) -> &'static str {
        if self.is_avr() { "avr.GPIO" } else { "esp32.GPIO" }
    }
    pub const fn rom_required(self) -> bool { !self.is_avr() }
    pub const fn architecture(self) -> &'static str {
        match self { Self::Esp32 | Self::Esp32S3 => "xtensa", Self::Esp32C3 | Self::Esp32C6 => "risc-v", _ => "avr" }
    }
    pub const fn cores(self) -> u8 {
        match self { Self::Esp32 | Self::Esp32S3 => 2, _ => 1 }
    }
    pub const fn rom_elf(self) -> &'static str {
        match self {
            Self::Esp32 => "esp32_rev300_rom.elf",
            Self::Esp32S3 => "esp32s3_rev0_rom.elf",
            Self::Esp32C3 => "esp32c3_rev3_rom.elf",
            Self::Esp32C6 => "esp32c6_rev0_rom.elf",
            _ => "",
        }
    }
    pub const fn bootloader_offset(self) -> usize {
        match self { Self::Esp32 => 0x1000, _ => 0 }
    }
    pub fn valid_gpio(self, pin: u8) -> bool {
        match self {
            Self::Esp32 => pin <= 39 && !matches!(pin, 20 | 24 | 28..=31),
            Self::Esp32S3 => pin <= 48 && !(22..=25).contains(&pin),
            Self::Esp32C3 => pin <= 21,
            Self::Esp32C6 => pin <= 30,
            Self::Mega2560 | Self::Mega1280 => pin <= 69,
            Self::Digispark => pin <= 5,
            _ => pin <= 19,
        }
    }
    pub fn output_gpio(self, pin: u8) -> bool {
        self.valid_gpio(pin) && match self {
            Self::Esp32 => pin < 34,
            Self::Esp32S3 => pin != 46,
            _ => true,
        }
    }
    pub fn adc_gpio(self, pin: u8) -> bool {
        match self {
            Self::Esp32 => matches!(pin, 0 | 2 | 4 | 12..=15 | 25..=27 | 32..=39),
            Self::Esp32S3 => (1..=20).contains(&pin),
            Self::Esp32C3 => pin <= 5,
            Self::Esp32C6 => pin <= 6,
            Self::Mega2560 | Self::Mega1280 => (54..=69).contains(&pin),
            Self::Nano | Self::ProMini | Self::ProMini8 => (14..=21).contains(&pin),
            Self::Digispark => matches!(pin,2..=5),
            _ => (14..=19).contains(&pin),
        }
    }
    pub const fn i2c_buses(self) -> &'static [u8] {
        match self { Self::Esp32 | Self::Esp32S3 => &[0,1], Self::Digispark=>&[], _ => &[0] }
    }
    pub const fn spi_hosts(self) -> &'static [u8] {
        match self { Self::Esp32 | Self::Esp32S3 => &[2,3], Self::Digispark=>&[], Self::Esp32C3 | Self::Esp32C6=>&[2], _=>&[0] }
    }
    pub const fn uart_ports(self) -> &'static [u8] {
        match self { Self::Esp32 | Self::Esp32S3 => &[0,1,2], Self::Mega1280|Self::Mega2560=>&[0,1,2,3],Self::Digispark=>&[],Self::Esp32C3|Self::Esp32C6=>&[0,1],_=>&[0] }
    }
    pub const fn i2s_ports(self) -> &'static [u8] {
        match self { Self::Esp32 | Self::Esp32S3 => &[0,1], Self::Esp32C3|Self::Esp32C6=>&[0],_=>&[] }
    }
    pub const fn audio_capture(self) -> bool { matches!(self, Self::Esp32S3) }

    /// Host-visible interfaces provided by the pinned emulator backend.
    pub fn capabilities(self) -> Value {
        json!({
            "board": self.name(), "architecture": self.architecture(), "cores": self.cores(),
            "clock_hz": self.clock_hz(), "rom_elf": self.rom_elf(),
            "bootloader_offset": self.bootloader_offset(),
            "rom_required": self.rom_required(), "gpio_prefix": self.gpio_prefix(),
            "adc_bits": if self.is_avr() {10} else {12},
            "firmware_formats": if self.is_avr() {json!(["bin","hex","elf"])} else {json!(["bin"])},
            "gpio_pins": (0..=69).filter(|&p| self.valid_gpio(p)).collect::<Vec<u8>>(),
            "gpio_output_pins": (0..=69).filter(|&p| self.output_gpio(p)).collect::<Vec<u8>>(),
            "adc_pins": (0..=69).filter(|&p| self.adc_gpio(p)).collect::<Vec<u8>>(),
            "i2c_buses": self.i2c_buses(), "spi_hosts": self.spi_hosts(),
            "uart_ports": self.uart_ports(), "i2s_ports": self.i2s_ports(),
            "audio_capture": self.audio_capture(),
            "mcu": if self.is_avr(){Some(self.avr_mcu())}else{None},
            "adc_reference_mv": if self.is_avr(){Some(self.avr_mv())}else{None},
            "eeprom_bytes": if self.is_avr(){self.avr_eeprom()}else{0},
            "avr_routes": if self.is_avr(){json!({"i2c": if self.i2c_buses().is_empty(){None}else{Some(self.avr_i2c_pins())},"spi":if self.spi_hosts().is_empty(){None}else{Some(self.avr_spi_pins())},"uart":self.uart_ports().iter().filter_map(|&p|self.avr_uart_pins(p as usize)).collect::<Vec<_>>()})}else{Value::Null},
            "pwm": "sampled-frequency-duty", "rmt": if self.is_avr() {Value::Null} else {json!("decoded-transmit-bits")}
        })
    }

    pub(crate) fn create(self, board: SharedBoard) -> Result<Box<dyn Backend>, String> {
        const MAC: [u8; 6] = [2,0,0,0,0,1];
        const FLASH: usize = 8 << 20;
        macro_rules! attach {
            ($machine:expr) => {{
                let mut machine = $machine;
                machine.bus.board = Box::new(Adapter(board.clone()));
                machine.bus.attach_board_devices();
                board.borrow().apply_adc(&mut machine.bus)?;
                machine.console.capture = true;
                Ok(Box::new(machine) as Box<dyn Backend>)
            }};
        }
        match self {
            Self::Esp32 => attach!(esp32::machine(MAC, FLASH)),
            Self::Esp32S3 => attach!(esp32s3::machine(MAC)),
            Self::Esp32C3 => attach!(esp32c3::machine(MAC, FLASH)),
            Self::Esp32C6 => attach!(esp32c6::machine(MAC, FLASH)),
            _ => crate::avr::AvrBackend::new(self,board).map(|b| Box::new(b) as Box<dyn Backend>),
        }
    }
}

#[derive(Debug)]
pub(crate) enum BackendStop { MaxInsns, Halted, SwReset, Breakpoint(u32), Watch(u32,u32,u32), Other(String) }

/// The session delegates firmware, execution and peripheral access through this boundary.
pub(crate) trait Backend {
    fn load_rom(&mut self, data: &[u8]) -> Result<(), String>;
    fn write_flash(&mut self, offset: usize, data: &[u8]) -> Result<(), String>;
    fn flash_len(&self) -> usize;
    fn boot(&mut self);
    fn run(&mut self, budget: u64) -> Result<BackendStop,String>;
    fn reset(&mut self, requested: bool) -> u32;
    fn cycle(&self) -> u64;
    fn synchronize(&self, board: &mut VirtualBoard);
    fn apply_adc(&mut self, board: &VirtualBoard) -> Result<(), String>;
    fn take_uart(&mut self) -> Vec<u8>;
    fn send_uart(&mut self, port: usize, data: &[u8]) -> usize;
    fn push_pcm(&mut self, port: usize, frames: &[[i16;2]]) -> Result<usize,String>;
    fn audio(&self) -> (&[i16],u32,u64);
    fn breakpoints(&mut self,addresses:Vec<u32>);
    fn watchpoints(&mut self,addresses:Vec<u32>)->Result<(),String>;
    fn registers(&self)->String;
    fn memory(&mut self,address:u32,words:usize)->String;
    fn network(&mut self,request:crate::network::Request,data:&[u8])->Result<Value,String>;
}

impl<S: Soc> Backend for Machine<S> {
    fn load_rom(&mut self, data: &[u8]) -> Result<(), String> { Machine::load_rom(self,data) }
    fn write_flash(&mut self, offset: usize, data: &[u8]) -> Result<(), String> { Machine::write_flash(self,offset,data) }
    fn flash_len(&self) -> usize { Machine::flash_len(self) }
    fn boot(&mut self) { self.boot_rom(); }
    fn run(&mut self, budget: u64) -> Result<BackendStop,String> {
        let result=Machine::run(self,budget);
        self.drain_console();
        Ok(match result { Stop::MaxInsns=>BackendStop::MaxInsns, Stop::Halted=>BackendStop::Halted, Stop::SwReset=>BackendStop::SwReset, Stop::Breakpoint(pc)=>BackendStop::Breakpoint(pc), Stop::Watch(a,o,n)=>BackendStop::Watch(a,o,n), other=>BackendStop::Other(format!("{other:?}")) })
    }
    fn reset(&mut self, requested: bool) -> u32 {
        if !requested { self.bus.request_reset(esp_periph::RST_SW_SYS); }
        self.reboot()
    }
    fn cycle(&self) -> u64 { self.bus.cycles() }
    fn synchronize(&self, board: &mut VirtualBoard) {
        board.synchronize(&self.bus,self.bus.cycles());
    }
    fn apply_adc(&mut self, board: &VirtualBoard) -> Result<(), String> {
        board.apply_adc(&mut self.bus)
    }
    fn take_uart(&mut self) -> Vec<u8> {
        self.drain_console();
        std::mem::take(&mut self.console.uart0)
    }
    fn send_uart(&mut self, port: usize, data: &[u8]) -> usize {
        let n=data.len().min(self.bus.uart_input_room(port));
        self.bus.uart_input(port,&data[..n]); n
    }
    fn push_pcm(&mut self, port: usize, frames: &[[i16;2]]) -> Result<usize,String> {
        let input=self.bus.i2s_input(port).ok_or("invalid I2S controller")?;
        Ok(input.push(frames))
    }
    fn breakpoints(&mut self,addresses:Vec<u32>){self.remove_observer("breakpoints");if !addresses.is_empty(){self.add_observer(Box::new(Breakpoints{pcs:addresses}));}}
    fn watchpoints(&mut self,addresses:Vec<u32>)->Result<(),String>{
        let mut watches=Vec::new();for addr in addresses{let value=self.bus.read32_unpriced(addr).map_err(|_|format!("cannot read watch address {addr:#x}"))?;watches.push(Watch{addr,value});}
        self.remove_observer("watch");for watch in watches{self.add_observer(Box::new(watch));}Ok(())
    }
    fn registers(&self)->String{self.dump_regs()}
    fn memory(&mut self,address:u32,words:usize)->String{self.peek(address,words)}
    fn network(&mut self,request:crate::network::Request,data:&[u8])->Result<Value,String>{
        use crate::network::Request;
        match request{
            Request::WifiAp{ssid,channel,passphrase,epoch_s}=>{
                if ssid.is_empty()||ssid.len()>32||!(1..=13).contains(&channel)||passphrase.as_ref().is_some_and(|p|!(8..=63).contains(&p.len())){return Err("invalid Wi-Fi AP configuration".into())}
                let cfg=esp_soc::wifi::ApConfig{ssid,bssid:[2,0x50,0x4e,0,0,1],channel,psk:passphrase,epoch_s};
                self.bus.attach_wifi(cfg,None)?;Ok(json!({"ok":true}))
            },
            Request::BleEnable{full_controller}=>{
                if full_controller{self.bus.enable_ble_full(false)?;}else{let elf=esp_soc::elf::parse(data)?;self.bus.enable_ble(&elf)?;}
                self.bus.ble_keep_log();Ok(json!({"enabled":self.bus.ble_enabled()}))
            },
            Request::BleCommand{command}=>{if command.len()>4096{return Err("BLE command exceeds limit".into())}self.bus.ble_command(&command)?;Ok(json!({"ok":true}))},
            Request::BleStatus=>Ok(json!({"enabled":self.bus.ble_enabled(),"pending_commands":self.bus.ble_pending_commands()})),
            Request::BleLogs=>{let mut lines=Vec::new();while lines.len()<1024{match self.bus.ble_log_take(){Some(line)=>lines.push(line),None=>break}}Ok(json!({"lines":lines}))}
        }
    }
    fn audio(&self) -> (&[i16],u32,u64) {
        let (samples,rate)=self.bus.audio();
        (samples,rate,self.bus.audio_frames())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn profiles_reflect_chip_pin_and_controller_limits() {
        assert!(Chip::Esp32.valid_gpio(39));
        assert!(!Chip::Esp32.output_gpio(39));
        assert!(Chip::Esp32.adc_gpio(39));
        assert!(!Chip::Esp32S3.valid_gpio(23));
        assert!(!Chip::Esp32S3.output_gpio(46));
        assert!(!Chip::Esp32C3.valid_gpio(22));
        assert!(Chip::Esp32C6.valid_gpio(30));
        assert!(!Chip::Esp32C6.adc_gpio(7));
        assert_eq!(Chip::Esp32C3.spi_hosts(), &[2]);
        assert_eq!(Chip::Esp32.bootloader_offset(),0x1000);
        for chip in Chip::ALL { assert_eq!(Chip::parse(chip.name()).unwrap(),chip); }
    }
}
