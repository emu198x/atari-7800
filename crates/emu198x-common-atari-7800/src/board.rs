//! Fixed physical board ownership over the unchanged legacy state.
use super::*;
/// Region and identity fixed by a concrete machine crate.
pub trait Atari7800Board {
    const REGION: Atari7800Region;
    const MACHINE_ID: &'static str;
}
/// One fixed board, serialized transparently as its original hardware state.
pub struct Atari7800Core<B: Atari7800Board> {
    state: Atari7800State,
    board: std::marker::PhantomData<B>,
}
impl<B: Atari7800Board> Serialize for Atari7800Core<B> {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        self.state.serialize(s)
    }
}
impl<B: Atari7800Board> Atari7800Core<B> {
    /// Construct this fixed board from a cartridge image, or an empty one for
    /// an empty slot.
    pub fn new(rom: Vec<u8>) -> Result<Self, String> {
        Ok(Self {
            state: Atari7800State::new(rom, B::REGION)?,
            board: std::marker::PhantomData,
        })
    }
    /// Bind original state only when its board/raster configuration matches.
    pub fn from_state(state: Atari7800State) -> Result<Self, String> {
        if state.region() != B::REGION
            || state.clocks_per_frame != B::REGION.frame_ticks()
            || state.framebuffer_height() != B::REGION.maria_region().framebuffer_height()
            || state.framebuffer().len()
                != state.framebuffer_width() as usize * state.framebuffer_height() as usize
        {
            return Err("snapshot hardware does not match this Atari board".into());
        }
        Ok(Self {
            state,
            board: std::marker::PhantomData,
        })
    }
    /// This board's immutable physical identity.
    pub const fn board_id(&self) -> &'static str {
        B::MACHINE_ID
    }
    /// Cold boot this board while retaining the installed cartridge configuration.
    pub fn cold_boot(&self) -> Self {
        self.cold_boot_for::<B>()
    }
    /// Common family operation: build another statically fixed board with this cartridge.
    pub fn cold_boot_for<C: Atari7800Board>(&self) -> Atari7800Core<C> {
        Atari7800Core {
            state: self.state.cold_boot(C::REGION),
            board: std::marker::PhantomData,
        }
    }
    /// Delegate to the unchanged hardware state.
    pub fn run_native_frame(&mut self) -> (u64, bool) {
        self.state.run_native_frame()
    }
    /// Delegate to the unchanged hardware state.
    pub fn run_frame(&mut self) -> u64 {
        self.state.run_frame()
    }
    /// Delegate to the unchanged hardware state.
    pub fn framebuffer(&self) -> &[u32] {
        self.state.framebuffer()
    }
    /// Delegate to the unchanged hardware state.
    pub fn framebuffer_width(&self) -> u32 {
        self.state.framebuffer_width()
    }
    /// Delegate to the unchanged hardware state.
    pub fn framebuffer_height(&self) -> u32 {
        self.state.framebuffer_height()
    }
    /// Delegate to the unchanged hardware state.
    pub fn take_audio_samples(&mut self) -> Vec<f32> {
        self.state.take_audio_samples()
    }
    /// Delegate to the unchanged hardware state.
    pub fn take_pokey_audio_samples(&mut self) -> Vec<f32> {
        self.state.take_pokey_audio_samples()
    }
    /// Delegate to the unchanged hardware state.
    pub const fn cartridge_audio(&self) -> &CartridgeAudioMixer {
        self.state.cartridge_audio()
    }
    /// Delegate to the unchanged hardware state.
    pub fn restore_cartridge_audio(&mut self, mixer: CartridgeAudioMixer) {
        self.state.restore_cartridge_audio(mixer);
    }
    /// Fit the console's own BIOS and switch the machine on. See
    /// [`Atari7800State::power_on_with_bios`].
    ///
    /// # Errors
    ///
    /// The BIOS is not 4 KB or 16 KB. The machine is then unchanged.
    pub fn power_on_with_bios(&mut self, bios: Vec<u8>) -> Result<(), String> {
        self.state.power_on_with_bios(bios)
    }
    /// The console's BIOS and its mapping, if one is fitted.
    pub const fn console_rom(&self) -> Option<&ConsoleRom> {
        self.state.console_rom()
    }
    /// Put back what [`Self::console_rom`] returned.
    ///
    /// # Errors
    ///
    /// The BIOS is not 4 KB or 16 KB. The machine is then unchanged.
    pub fn restore_console_rom(&mut self, console_rom: Option<ConsoleRom>) -> Result<(), String> {
        self.state.restore_console_rom(console_rom)
    }
    /// Whether anything is in the cartridge slot.
    pub fn has_cartridge(&self) -> bool {
        self.state.has_cartridge()
    }
    /// Delegate to the unchanged hardware state.
    pub fn audio_sample_rate(&self) -> u32 {
        self.state.audio_sample_rate()
    }
    /// Delegate to the unchanged hardware state.
    pub fn set_joystick(&mut self, up: bool, down: bool, left: bool, right: bool) {
        self.state.set_joystick(up, down, left, right)
    }
    /// Set everything held on the controller in port 1 or 2.
    pub fn set_controller(&mut self, port: u8, held: Controller) {
        self.state.set_controller(port, held)
    }
    /// Put `device` in port 1 or 2. See [`Atari7800State::set_port_device`].
    pub fn set_port_device(&mut self, port: u8, device: PortDevice) {
        self.state.set_port_device(port, device);
    }
    /// What is in `port`, or `None` if there is no such port.
    pub fn port_device(&self, port: u8) -> Option<PortDevice> {
        self.state.port_device(port)
    }
    /// Turn a paddle. See [`Atari7800State::set_paddle`].
    pub fn set_paddle(&mut self, port: u8, second: bool, position: u8) {
        self.state.set_paddle(port, second, position);
    }
    /// Aim a light gun. See [`Atari7800State::set_light_gun_aim`].
    pub fn set_light_gun_aim(&mut self, port: u8, at: Option<(u16, u16)>) {
        self.state.set_light_gun_aim(port, at);
    }
    /// Both controller ports, to save beside this board.
    pub const fn controller_ports(&self) -> &ControllerPorts {
        self.state.controller_ports()
    }
    /// Put back what [`Self::controller_ports`] returned.
    pub fn restore_controller_ports(&mut self, ports: ControllerPorts) {
        self.state.restore_controller_ports(ports);
    }
    /// Delegate to the unchanged hardware state.
    pub fn set_console(&mut self, reset: bool, select: bool, pause: bool) {
        self.state.set_console(reset, select, pause)
    }
    /// Delegate to the unchanged hardware state.
    pub fn set_fire(&mut self, pressed: bool) {
        self.state.set_fire(pressed)
    }
    /// Delegate to the unchanged hardware state.
    pub fn set_fire2(&mut self, pressed: bool) {
        self.state.set_fire2(pressed)
    }
    /// Delegate to the unchanged hardware state.
    pub fn cpu(&self) -> &M6502 {
        self.state.cpu()
    }
    /// Delegate to the unchanged hardware state.
    pub fn cpu_mut(&mut self) -> &mut M6502 {
        self.state.cpu_mut()
    }
    /// Delegate to the unchanged hardware state.
    pub fn maria(&self) -> &Maria {
        self.state.maria()
    }
    /// Delegate to the unchanged hardware state.
    pub fn region(&self) -> Atari7800Region {
        self.state.region()
    }
    /// Delegate to the unchanged hardware state.
    pub fn master_clock(&self) -> u64 {
        self.state.master_clock()
    }
    /// Delegate to the unchanged hardware state.
    pub fn frame_count(&self) -> u64 {
        self.state.frame_count()
    }
    /// Delegate to the unchanged hardware state.
    pub fn peek(&self, addr: u16) -> u8 {
        self.state.peek(addr)
    }
    /// Delegate to the unchanged hardware state.
    pub fn poke(&mut self, addr: u16, value: u8) {
        self.state.poke(addr, value)
    }
    /// Delegate to the unchanged hardware state.
    pub fn step_instruction(&mut self) -> u64 {
        self.state.step_instruction()
    }
}
