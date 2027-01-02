//! Family selection among fixed regional boards.
use crate::Model;
use emu198x_common_atari_7800::*;
use emu198x_machine_atari_7800::Atari7800 as Ntsc;
use emu198x_machine_atari_7800_pal::Atari7800 as Pal;
/// Concrete physical owner held by the family runtime.
pub enum Atari7800Machine {
    Ntsc(Ntsc),
    Pal(Pal),
}
macro_rules! dispatch {
    ($s:expr,$m:ident=>$body:expr) => {
        match $s {
            Atari7800Machine::Ntsc($m) => $body,
            Atari7800Machine::Pal($m) => $body,
        }
    };
}
impl Atari7800Machine {
    pub(crate) fn new(rom: Vec<u8>, region: Atari7800Region) -> Result<Self, String> {
        match region {
            Atari7800Region::Ntsc => Ntsc::new(rom).map(Self::Ntsc),
            Atari7800Region::Pal => Pal::new(rom).map(Self::Pal),
        }
    }
    pub(crate) fn from_state(model: Model, state: Atari7800State) -> Result<Self, String> {
        match model {
            Model::A7800Ntsc => Ntsc::from_state(state).map(Self::Ntsc),
            Model::A7800Pal => Pal::from_state(state).map(Self::Pal),
        }
    }
    pub(crate) fn cold_boot(&self, region: Atari7800Region) -> Self {
        match region {
            Atari7800Region::Ntsc => {
                dispatch!(self,m=>Self::Ntsc(m.cold_boot_for::<emu198x_machine_atari_7800::Board>()))
            }
            Atari7800Region::Pal => {
                dispatch!(self,m=>Self::Pal(m.cold_boot_for::<emu198x_machine_atari_7800_pal::Board>()))
            }
        }
    }
    /// Fit the console's own BIOS and switch the machine on.
    pub(crate) fn power_on_with_bios(&mut self, bios: Vec<u8>) -> Result<(), String> {
        dispatch!(self,m=>m.power_on_with_bios(bios))
    }
    pub(crate) fn restore_console_rom(
        &mut self,
        console_rom: Option<ConsoleRom>,
    ) -> Result<(), String> {
        dispatch!(self,m=>m.restore_console_rom(console_rom))
    }
    /// The console's BIOS and its mapping, if one is fitted.
    pub fn console_rom(&self) -> Option<&ConsoleRom> {
        dispatch!(self,m=>m.console_rom())
    }
    /// Whether anything is in the cartridge slot.
    pub fn has_cartridge(&self) -> bool {
        dispatch!(self,m=>m.has_cartridge())
    }
    /// Immutable physical board identity.
    pub fn board_id(&self) -> &'static str {
        dispatch!(self,m=>m.board_id())
    }
    /// Delegate to the active board.
    pub fn run_native_frame(&mut self) -> (u64, bool) {
        dispatch!(self,m=>m.run_native_frame())
    }
    /// Delegate to the active board.
    pub fn run_frame(&mut self) -> u64 {
        dispatch!(self,m=>m.run_frame())
    }
    /// Delegate to the active board.
    pub fn framebuffer(&self) -> &[u32] {
        dispatch!(self,m=>m.framebuffer())
    }
    /// Delegate to the active board.
    pub fn framebuffer_width(&self) -> u32 {
        dispatch!(self,m=>m.framebuffer_width())
    }
    /// Delegate to the active board.
    pub fn framebuffer_height(&self) -> u32 {
        dispatch!(self,m=>m.framebuffer_height())
    }
    /// Delegate to the active board.
    pub fn take_audio_samples(&mut self) -> Vec<f32> {
        dispatch!(self,m=>m.take_audio_samples())
    }
    /// Delegate to the active board.
    pub fn take_pokey_audio_samples(&mut self) -> Vec<f32> {
        dispatch!(self,m=>m.take_pokey_audio_samples())
    }
    /// Delegate to the active board.
    pub fn cartridge_audio(&self) -> &CartridgeAudioMixer {
        dispatch!(self,m=>m.cartridge_audio())
    }
    /// Delegate to the active board.
    pub fn restore_cartridge_audio(&mut self, mixer: CartridgeAudioMixer) {
        dispatch!(self,m=>m.restore_cartridge_audio(mixer))
    }
    /// Delegate to the active board.
    pub fn audio_sample_rate(&self) -> u32 {
        dispatch!(self,m=>m.audio_sample_rate())
    }
    /// Delegate to the active board.
    pub fn set_joystick(&mut self, up: bool, down: bool, left: bool, right: bool) {
        dispatch!(self,m=>m.set_joystick(up, down, left, right))
    }
    /// Set everything held on the controller in port 1 or 2.
    pub fn set_controller(&mut self, port: u8, held: Controller) {
        dispatch!(self,m=>m.set_controller(port, held))
    }
    /// Put `device` in port 1 or 2.
    pub(crate) fn set_port_device(&mut self, port: u8, device: PortDevice) {
        dispatch!(self,m=>m.set_port_device(port, device))
    }
    /// What is in `port`, or `None` if there is no such port.
    pub fn port_device(&self, port: u8) -> Option<PortDevice> {
        dispatch!(self,m=>m.port_device(port))
    }
    /// Turn a paddle: 0 is the clockwise end and 255 the other.
    pub fn set_paddle(&mut self, port: u8, second: bool, position: u8) {
        dispatch!(self,m=>m.set_paddle(port, second, position))
    }
    /// Point the light gun in `port` at a framebuffer pixel, or off the screen.
    pub fn set_light_gun_aim(&mut self, port: u8, at: Option<(u16, u16)>) {
        dispatch!(self,m=>m.set_light_gun_aim(port, at))
    }
    /// Delegate to the active board.
    pub fn controller_ports(&self) -> &ControllerPorts {
        dispatch!(self,m=>m.controller_ports())
    }
    pub(crate) fn restore_controller_ports(&mut self, ports: ControllerPorts) {
        dispatch!(self,m=>m.restore_controller_ports(ports))
    }
    /// Delegate to the active board.
    pub fn set_console(&mut self, reset: bool, select: bool, pause: bool) {
        dispatch!(self,m=>m.set_console(reset, select, pause))
    }
    /// Delegate to the active board.
    pub fn set_fire(&mut self, pressed: bool) {
        dispatch!(self,m=>m.set_fire(pressed))
    }
    /// Delegate to the active board.
    pub fn set_fire2(&mut self, pressed: bool) {
        dispatch!(self,m=>m.set_fire2(pressed))
    }
    /// Delegate to the active board.
    pub fn cpu(&self) -> &M6502 {
        dispatch!(self,m=>m.cpu())
    }
    /// Delegate to the active board.
    pub fn cpu_mut(&mut self) -> &mut M6502 {
        dispatch!(self,m=>m.cpu_mut())
    }
    /// Delegate to the active board.
    pub fn maria(&self) -> &Maria {
        dispatch!(self,m=>m.maria())
    }
    /// Delegate to the active board.
    pub fn region(&self) -> Atari7800Region {
        dispatch!(self,m=>m.region())
    }
    /// Delegate to the active board.
    pub fn master_clock(&self) -> u64 {
        dispatch!(self,m=>m.master_clock())
    }
    /// Delegate to the active board.
    pub fn frame_count(&self) -> u64 {
        dispatch!(self,m=>m.frame_count())
    }
    /// Delegate to the active board.
    pub fn peek(&self, addr: u16) -> u8 {
        dispatch!(self,m=>m.peek(addr))
    }
    /// Delegate to the active board.
    pub fn poke(&mut self, addr: u16, value: u8) {
        dispatch!(self,m=>m.poke(addr, value))
    }
    /// Delegate to the active board.
    pub fn step_instruction(&mut self) -> u64 {
        dispatch!(self,m=>m.step_instruction())
    }
}
impl serde::Serialize for Atari7800Machine {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        dispatch!(self,m=>serde::Serialize::serialize(m,s))
    }
}
