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
}

impl Chip {
    #[cfg(feature = "avr")]
    pub const ALL: [Self; 6] = [Self::Esp32, Self::Esp32S3, Self::Esp32C3, Self::Esp32C6, Self::UnoR3, Self::Nano];
    #[cfg(not(feature = "avr"))]
    pub const ALL: [Self; 4] = [Self::Esp32, Self::Esp32S3, Self::Esp32C3, Self::Esp32C6];

    pub fn parse(name: &str) -> Result<Self, String> {
        match name {
            "esp32" => Ok(Self::Esp32),
            "esp32-s3" => Ok(Self::Esp32S3),
            "esp32-c3" => Ok(Self::Esp32C3),
            "esp32-c6" => Ok(Self::Esp32C6),
            #[cfg(feature = "avr")]
            "arduino-uno-r3" => Ok(Self::UnoR3),
            #[cfg(feature = "avr")]
            "arduino-nano" => Ok(Self::Nano),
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
        }
    }
    pub const fn clock_hz(self) -> u64 {
        match self {
            Self::Esp32 => esp32::periph::CPU_HZ,
            Self::Esp32S3 => esp32s3::periph::CPU_HZ,
            Self::Esp32C3 => esp32c3::periph::CPU_HZ,
            Self::Esp32C6 => esp32c6::periph::CPU_HZ,
            Self::UnoR3 | Self::Nano => 16_000_000,
        }
    }
    pub const fn is_avr(self) -> bool { matches!(self, Self::UnoR3 | Self::Nano) }
    pub const fn gpio_prefix(self) -> &'static str {
        if self.is_avr() { "avr.GPIO" } else { "esp32.GPIO" }
    }
    pub const fn rom_required(self) -> bool { !self.is_avr() }
    pub const fn architecture(self) -> &'static str {
        match self { Self::Esp32 | Self::Esp32S3 => "xtensa", Self::UnoR3 | Self::Nano => "avr", _ => "risc-v" }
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
            Self::UnoR3 | Self::Nano => "",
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
            Self::UnoR3 | Self::Nano => pin <= 19,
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
            Self::UnoR3 | Self::Nano => (14..=19).contains(&pin),
        }
    }
    pub const fn i2c_buses(self) -> &'static [u8] {
        match self { Self::Esp32 | Self::Esp32S3 => &[0,1], _ => &[0] }
    }
    pub const fn spi_hosts(self) -> &'static [u8] {
        match self { Self::Esp32 | Self::Esp32S3 => &[2,3], Self::UnoR3 | Self::Nano => &[0], _ => &[2] }
    }
    pub const fn uart_ports(self) -> &'static [u8] {
        match self { Self::Esp32 | Self::Esp32S3 => &[0,1,2], Self::UnoR3 | Self::Nano => &[0], _ => &[0,1] }
    }
    pub const fn i2s_ports(self) -> &'static [u8] {
        match self { Self::Esp32 | Self::Esp32S3 => &[0,1], Self::UnoR3 | Self::Nano => &[], _ => &[0] }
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
            "gpio_pins": (0..=48).filter(|&p| self.valid_gpio(p)).collect::<Vec<u8>>(),
            "gpio_output_pins": (0..=48).filter(|&p| self.output_gpio(p)).collect::<Vec<u8>>(),
            "adc_pins": (0..=48).filter(|&p| self.adc_gpio(p)).collect::<Vec<u8>>(),
            "i2c_buses": self.i2c_buses(), "spi_hosts": self.spi_hosts(),
            "uart_ports": self.uart_ports(), "i2s_ports": self.i2s_ports(),
            "audio_capture": self.audio_capture(),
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
            Self::UnoR3 | Self::Nano => {
                #[cfg(feature = "avr")]
                { crate::avr::AvrBackend::new(board).map(|b| Box::new(b) as Box<dyn Backend>) }
                #[cfg(not(feature = "avr"))]
                { Err("AVR backend is not enabled in this build".into()) }
            },
        }
    }
}

/// The session delegates firmware, execution and peripheral access through this boundary.
/// CPU dispatch remains inside the native, monomorphized emulator implementation.
pub(crate) trait Backend {
    fn load_rom(&mut self, data: &[u8]) -> Result<(), String>;
    fn write_flash(&mut self, offset: usize, data: &[u8]) -> Result<(), String>;
    fn flash_len(&self) -> usize;
    fn boot(&mut self);
    fn run(&mut self, budget: u64) -> Result<Stop,String>;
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
    fn run(&mut self, budget: u64) -> Result<Stop,String> {
        let result=Machine::run(self,budget);
        self.drain_console();
        Ok(result)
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
