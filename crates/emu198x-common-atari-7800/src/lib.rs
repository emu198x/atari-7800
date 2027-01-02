//! Atari 7800 ProSystem machine wiring.
//!
//! Shared original wiring and state encoding for fixed regional owners.
//! Chip timing and existing documented accuracy limits are unchanged.
//!
//! # The Atari 7800 ProSystem
//!
//! Released in 1986 (designed in 1984 but delayed when Warner sold Atari
//! to Tramiel). Backward-compatible with the 2600 via the same TIA + RIOT
//! pair; native 7800 games drive MARIA instead — a zone-based display
//! processor that DMAs sprite and tile data from RAM each scanline,
//! freeing the 6502C "Sally" CPU from the 2600's race-the-beam model.
//!
//! - **CPU:** MOS 6502C "Sally" — stock 6502 with Atari's HALT pin for
//!   MARIA DMA cycle stealing.
//! - **MARIA:** display processor (zone-based DLL/DL, palette,
//!   320 × 240 framebuffer). See [`emu198x_atari_maria`].
//! - **RIOT:** I/O and timer (P0 / P1 joystick + console switches).
//! - **TIA:** two-channel audio and controller fire inputs in 7800 mode.
//! - **RAM:** 4 KB at `$1800-$27FF`. `$2040-$20FF` also answers as zero page
//!   and `$2140-$21FF` as the stack, and `$2000-$27FF` repeats to `$3FFF`.
//! - **Cart:** up to 144 KB; 16 KB / 32 KB / 48 KB flat, or SuperGame,
//!   Absolute or Activision banking. See [`Cartridge`].
//!
//! # Memory map
//!
//! | Range         | Contents                                         |
//! |---------------|--------------------------------------------------|
//! | `$0000-$001F` | TIA (audio only in 7800 mode)                    |
//! | `$0020-$003F` | MARIA registers                                  |
//! | `$0040-$00FF` | Zero-page RAM (192 B)                            |
//! | `$0100-$011F` | TIA mirror                                       |
//! | `$0120-$013F` | MARIA mirror                                     |
//! | `$0140-$01FF` | Stack RAM (192 B)                                |
//! | `$0280-$02FF` | RIOT I/O + timer                                 |
//! | `$1800-$27FF` | Main RAM (4 KB)                                  |
//! | `$2800-$3FFF` | `$2000-$27FF`, three more times                  |
//! | `$4000-$FFFF` | Cartridge ROM                                    |
//!
//! # Clock model
//!
//! The native oscillator (14.32 MHz NTSC, 14.19 MHz PAL) drives the loop.
//! MARIA advances every oscillator period and derives the variable CPU clock.
//! TIA ticks every fourth period; RIOT follows CPU phase 2. Each raster line
//! takes 908 periods. MARIA fetches and plays pixels through its native stages;
//! Sally samples HALT separately from releasing and reclaiming the shared bus.
//! WSYNC drives RDY without stopping write cycles or the CPU's NMI detector.
//! Physical NMI pulse timing and variable-clock POKEY integration remain open
//! on the staged correction; the NMI seam still samples events once per line.

mod cartridge;
mod cartridge_audio;
mod console_rom;
mod controller_ports;
mod tia_audio;

pub use cartridge::{Cartridge, PokeyLocation};
pub use cartridge_audio::CartridgeAudioMixer;
pub use console_rom::ConsoleRom;
pub use controller_ports::{ControllerPorts, PortDevice};
pub use tia_audio::TiaAudio;

pub use emu198x_atari_maria::{Maria, MariaRegion};
pub use emu198x_atari_pokey::Pokey;
pub use emu198x_mos_6502::M6502;
pub use emu198x_mos_riot_6532::Riot6532;
use serde::{Deserialize, Serialize};
use serde_big_array::BigArray;

const MASTER_CLOCKS_PER_LINE: u16 = 908;

/// Atari 7800 region.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Atari7800Region {
    Ntsc,
    Pal,
}

impl Atari7800Region {
    fn maria_region(self) -> MariaRegion {
        match self {
            Self::Ntsc => MariaRegion::Ntsc,
            Self::Pal => MariaRegion::Pal,
        }
    }

    const fn lines_per_frame(self) -> u16 {
        match self {
            Self::Ntsc => 263,
            Self::Pal => 313,
        }
    }

    /// Native oscillator rate in Hz, using the existing regional clock rounding.
    #[must_use]
    pub const fn master_hz(self) -> u64 {
        match self {
            Self::Ntsc => 14_318_180,
            Self::Pal => 14_187_576,
        }
    }

    /// Native oscillator periods consumed by the current raster per frame.
    #[must_use]
    pub const fn frame_ticks(self) -> u64 {
        self.lines_per_frame() as u64 * MASTER_CLOCKS_PER_LINE as u64
    }
}

/// What is held on one ProLine controller: a joystick and two buttons.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[allow(clippy::struct_excessive_bools)]
pub struct Controller {
    /// Joystick up.
    pub up: bool,
    /// Joystick down.
    pub down: bool,
    /// Joystick left.
    pub left: bool,
    /// Joystick right.
    pub right: bool,
    /// The first button, which is also a 2600 joystick's only one.
    pub button_1: bool,
    /// The second button.
    pub button_2: bool,
}

/// The address this state keeps a RAM byte under, for any address the byte
/// answers at; other addresses are unchanged.
///
/// `$2000-$27FF` repeats at `$2800`, `$3000` and `$3800`. Within it, `$2040`
/// to `$20FF` is also zero page and `$2140` to `$21FF` also the stack (Atari,
/// *7800 Software Guide*, appendix 1). Those two are kept apart from the rest,
/// under their low addresses.
const fn unshadowed(addr: u16) -> u16 {
    if addr & 0xE000 != 0x2000 {
        return addr;
    }
    match addr & 0x07FF {
        low @ (0x0040..=0x00FF | 0x0140..=0x01FF) => low,
        low => 0x2000 | low,
    }
}

/// What a bus address selects while MARIA is disabled and decodes the 2600's
/// map: A12, then A7.
enum Mode2600 {
    Tia,
    Riot,
    Cartridge,
}

impl Mode2600 {
    const fn decode(addr: u16) -> Self {
        if addr & 0x1000 != 0 {
            Self::Cartridge
        } else if addr & 0x0080 != 0 {
            Self::Riot
        } else {
            Self::Tia
        }
    }
}

/// Atari 7800 machine.
#[derive(Serialize, Deserialize)]
pub struct Atari7800State {
    cpu: M6502,
    maria: Maria,
    riot: Riot6532,
    tia_audio: TiaAudio,
    pokey: Option<Pokey>,
    pokey_location: Option<PokeyLocation>,
    /// Saved beside this state, not in it, so that saves from before the mixer
    /// still load. See [`Self::cartridge_audio`].
    #[serde(skip)]
    cartridge_audio: CartridgeAudioMixer,
    /// The console's BIOS, if one is fitted. Without one the machine starts
    /// where the BIOS would have left it, and `INPTCTRL` does nothing. Saved
    /// beside this state for the same reason as the mixer. See
    /// [`Self::console_rom`].
    #[serde(skip)]
    console_rom: Option<ConsoleRom>,
    /// What is in the two controller ports. Saved beside this state for the
    /// same reason as the mixer. See [`Self::controller_ports`].
    #[serde(skip)]
    ports: ControllerPorts,
    cart: Cartridge,
    #[serde(with = "BigArray")]
    ram_zp: [u8; 192],
    #[serde(with = "BigArray")]
    ram_stack: [u8; 192],
    #[serde(with = "BigArray")]
    ram_main: [u8; 4096],
    region: Atari7800Region,
    master_clock: u64,
    clocks_per_frame: u64,
    frame_count: u64,
    /// Sally's phase-1 HALT sample and the following bus-release stage.
    cpu_halted: bool,
    cpu_bus_released: bool,
    /// The shared bus retains its address while neither chip drives it.
    bus_address: u16,
}

impl Atari7800State {
    /// Build a console around a cartridge image. An empty image is an empty
    /// slot, which reads as `$FF`.
    ///
    /// # Errors
    ///
    /// The image is not a cartridge this crate can model.
    pub fn new(rom: Vec<u8>, region: Atari7800Region) -> Result<Self, String> {
        let cart = Cartridge::from_rom(&rom)?;
        Ok(Self::from_cartridge(cart, region))
    }

    /// Cold-boot with the installed cartridge and a selected region.
    /// ROM/configuration survive; cartridge banks and RAM return to power-on state.
    /// The BIOS stays too, unless the region changes: each has its own. So does
    /// whatever is in the controller ports, with nothing held on it.
    #[must_use]
    pub fn cold_boot(&self, region: Atari7800Region) -> Self {
        let mut fresh = Self::from_cartridge(self.cart.cold_boot(), region);
        if region == self.region {
            fresh.console_rom = self.console_rom.as_ref().map(ConsoleRom::cold_boot);
        }
        fresh.ports = self.ports.cold_boot();
        fresh.release_controller(1);
        fresh.release_controller(2);
        fresh
    }

    /// Fit the console's own BIOS and switch the machine on.
    ///
    /// The BIOS then decides what runs. It checks the cartridge's signature
    /// itself and either starts it or locks the console in 2600 mode.
    ///
    /// # Errors
    ///
    /// The BIOS is not 4 KB or 16 KB. The machine is then unchanged.
    pub fn power_on_with_bios(&mut self, bios: Vec<u8>) -> Result<(), String> {
        let console_rom = ConsoleRom::new(bios)?;
        *self = self.cold_boot(self.region);
        self.console_rom = Some(console_rom);
        Ok(())
    }

    /// The console's BIOS and its mapping, if one is fitted. Serializing this
    /// state leaves it out, so save it alongside.
    #[must_use]
    pub const fn console_rom(&self) -> Option<&ConsoleRom> {
        self.console_rom.as_ref()
    }

    /// Put back what [`Self::console_rom`] returned.
    ///
    /// # Errors
    ///
    /// The BIOS is not 4 KB or 16 KB. The machine is then unchanged.
    pub fn restore_console_rom(&mut self, console_rom: Option<ConsoleRom>) -> Result<(), String> {
        if let Some(console_rom) = &console_rom {
            console_rom.validate()?;
        }
        self.console_rom = console_rom;
        Ok(())
    }

    /// Whether anything is in the cartridge slot.
    #[must_use]
    pub fn has_cartridge(&self) -> bool {
        !self.cart.is_blank()
    }

    fn from_cartridge(cart: Cartridge, region: Atari7800Region) -> Self {
        let pokey_location = cart.pokey_location();
        let pokey = pokey_location.map(|_| Pokey::new(region.master_hz() as u32));
        let mut cpu = M6502::new();
        cpu.reset();
        let mut riot = Riot6532::new();
        riot.input_a = 0xFF;
        riot.input_b = 0xFF;
        let clocks_per_frame = region.frame_ticks();
        Self {
            cpu,
            maria: Maria::new(region.maria_region()),
            riot,
            tia_audio: TiaAudio::new(),
            pokey,
            pokey_location,
            cartridge_audio: CartridgeAudioMixer::default(),
            console_rom: None,
            ports: ControllerPorts::default(),
            cart,
            ram_zp: [0; 192],
            ram_stack: [0; 192],
            ram_main: [0; 4096],
            region,
            master_clock: 0,
            clocks_per_frame,
            frame_count: 0,
            cpu_halted: false,
            cpu_bus_released: false,
            bus_address: 0,
        }
    }

    /// Run one frame and return elapsed native oscillator periods.
    /// Advance to the existing raster counter's next completed field.
    pub fn run_native_frame(&mut self) -> (u64, bool) {
        let start = self.master_clock;
        let frame = self.frame_count;
        while self.frame_count == frame {
            self.tick_master_clock();
        }
        (self.master_clock - start, true)
    }

    pub fn run_frame(&mut self) -> u64 {
        let start = self.master_clock;
        let target = start + self.clocks_per_frame;
        while self.master_clock < target {
            self.tick_master_clock();
        }
        self.master_clock - start
    }

    fn tick_master_clock(&mut self) {
        self.master_clock += 1;
        let old_halt = self.maria.halt;
        let old_cpu_halted = self.cpu_halted;
        let old_scanline = self.maria.scan_line();
        self.resolve_bus_address();
        if self.maria_enabled() {
            self.maria.address_in = self.bus_address;
            self.maria.write_in = !self.cpu_bus_released && !self.cpu.rw;
            self.maria.write_data_in = self.cpu.data;
            if self.maria.dma_read_pending() {
                self.maria.dma_data_in = self.mem_read(self.bus_address);
            }
            self.maria.tick_dma();
        } else {
            self.tick_disabled_maria();
        }
        if self.ports.has_light_gun() {
            let new_line = self.maria.scan_line() != old_scanline;
            self.ports.watch_beam(
                self.master_clock,
                new_line,
                &self.maria,
                self.region.maria_region(),
            );
        }
        self.cpu.nmi = self.maria.nmi;
        self.cpu_bus_released = old_cpu_halted;
        if self.master_clock.is_multiple_of(4) {
            self.tia_audio.tick();
            if self.pokey.is_some()
                && let Some(&level) = self.tia_audio.take_samples().last()
            {
                self.cartridge_audio.set_tia_level(level);
            }
        }

        if self.maria.phi1 {
            self.cpu_halted = old_halt
                && self
                    .console_rom
                    .as_ref()
                    .is_none_or(ConsoleRom::halt_connected);
            // Sally's execution enable sees the previous HALT sample. On bus
            // return this leaves a complete phase-2 read before CPU advancement.
            if !old_cpu_halted {
                self.cpu.rdy = !self.maria.wsync_halt();
                self.cpu.tick();
            }
        }
        self.resolve_bus_address();
        if self.maria.phi2 {
            self.riot.tick();
            if let Some(pokey) = &mut self.pokey {
                // The cartridge receives phase 2 even while Sally releases
                // the bus. Clock before applying CPU writes on this edge.
                pokey.tick_chip();
            }
            if !self.cpu_bus_released {
                if self.cpu.rw {
                    self.cpu.data_in = self.mem_read(self.bus_address);
                } else {
                    self.mem_write(self.bus_address, self.cpu.data);
                }
            }
        }
        if !self.maria_enabled() {
            self.count_field_without_maria();
        } else if self.maria.scan_line() != old_scanline && self.maria.scan_line() == 0 {
            self.frame_count += 1;
        }
        if let Some(pokey) = &mut self.pokey {
            let finished = pokey.buffer_len();
            pokey.sample_tick();
            self.cartridge_audio.tick();
            if pokey.buffer_len() > finished {
                self.cartridge_audio.end_sample();
            }
        }
    }

    fn maria_enabled(&self) -> bool {
        self.console_rom
            .as_ref()
            .is_none_or(ConsoleRom::maria_enabled)
    }

    /// With `MEN` low MARIA is held in reset and has no video, but still
    /// clocks the CPU, at the slow rate for every address (GCC, *GCC1702B
    /// Maria Chip Acceptance Specification*, the `MEN` and `PCLKO` pins).
    fn tick_disabled_maria(&mut self) {
        self.maria.address_in = 0; // An address that is always slow.
        self.maria.tick_clock();
    }

    /// The console makes no MARIA fields in this state, and the TIA's picture
    /// isn't modelled. Count the time so a host still gets its (black) frames.
    fn count_field_without_maria(&mut self) {
        if let Some(console_rom) = &mut self.console_rom {
            console_rom.idle_ticks += 1;
            if console_rom.idle_ticks >= self.clocks_per_frame {
                console_rom.idle_ticks = 0;
                self.frame_count += 1;
            }
        }
    }

    /// A CPU write with the TIA selected also clocks the `INPTCTRL` latch.
    /// Losing `MEN` resets MARIA.
    fn write_console_latch(&mut self, value: u8) {
        let was_enabled = self.maria_enabled();
        let Some(console_rom) = &mut self.console_rom else {
            return;
        };
        console_rom.clock_latch(value);
        if was_enabled && !console_rom.maria_enabled() {
            console_rom.idle_ticks = 0;
            self.maria = Maria::new(self.region.maria_region());
            // The CPU clock carries on. This write is at the start of phase 2
            // of a slow cycle, so leave the new divider there as well.
            self.maria.address_in = 0;
            while !self.maria.phi2 {
                self.maria.tick_clock();
            }
        }
    }

    /// The console's ROM, while it or the 2600's memory map is in place.
    fn console_mapping(&self) -> Option<&ConsoleRom> {
        self.console_rom
            .as_ref()
            .filter(|console_rom| !console_rom.stands_aside())
    }

    /// What answers above `$3FFF`, or where a 2600 cartridge would be.
    fn read_rom_space(&self, console_rom: &ConsoleRom, addr: u16) -> u8 {
        if !console_rom.mapped() {
            self.cart.read(addr)
        } else if addr >= 0x8000 {
            console_rom.read(addr)
        } else {
            0xFF
        }
    }

    fn resolve_bus_address(&mut self) {
        self.bus_address = match (self.cpu_bus_released, self.maria.dma_drive) {
            (false, false) => self.cpu.addr,
            (false, true) => self.cpu.addr & self.maria.dma_address,
            (true, true) => self.maria.dma_address,
            (true, false) => self.bus_address,
        };
    }

    fn mem_read(&mut self, addr: u16) -> u8 {
        if let Some(console_rom) = self.console_mapping() {
            if !console_rom.maria_enabled() {
                return match Mode2600::decode(addr) {
                    Mode2600::Tia => self.read_tia((addr & 0x1F) as u8),
                    Mode2600::Riot => self.riot.read(addr),
                    Mode2600::Cartridge => self.read_rom_space(console_rom, addr),
                };
            }
            if addr >= 0x4000 {
                return self.read_rom_space(console_rom, addr);
            }
        }
        if let (Some(pokey), Some(location)) = (&self.pokey, self.pokey_location) {
            let base = location.base();
            if (base..base + 16).contains(&addr) {
                return pokey.read((addr - base) as u8);
            }
        }
        let addr = unshadowed(addr);
        match addr {
            0x0000..=0x001F => self.read_tia(addr as u8),
            0x0020..=0x003F => self.maria.read(addr as u8 - 0x20),
            0x0040..=0x00FF | 0x2040..=0x20FF => self.ram_zp[((addr & 0xFF) - 0x40) as usize],
            0x0100..=0x011F => self.read_tia((addr & 0x1F) as u8),
            0x0120..=0x013F => self.maria.read((addr & 0x1F) as u8),
            0x0140..=0x01FF | 0x2140..=0x21FF => self.ram_stack[((addr & 0xFF) - 0x40) as usize],
            0x0200..=0x027F => {
                if addr & 0x20 != 0 {
                    self.maria.read((addr & 0x1F) as u8)
                } else {
                    self.read_tia((addr & 0x1F) as u8)
                }
            }
            0x0280..=0x02FF => self.riot.read(addr),
            0x0300..=0x03FF => {
                if addr & 0x80 != 0 {
                    self.riot.read(addr)
                } else if addr & 0x20 != 0 {
                    self.maria.read((addr & 0x1F) as u8)
                } else {
                    self.read_tia((addr & 0x1F) as u8)
                }
            }
            0x0400..=0x047F => {
                if addr & 0x20 != 0 {
                    self.maria.read((addr & 0x1F) as u8)
                } else {
                    self.read_tia((addr & 0x1F) as u8)
                }
            }
            0x0480..=0x04FF => self.riot.read(addr),
            0x0500..=0x17FF => 0xFF,
            0x1800..=0x27FF => self.ram_main[(addr - 0x1800) as usize],
            0x2800..=0xFFFF => self.cart.read(addr),
        }
    }

    fn read_tia(&self, register: u8) -> u8 {
        self.ports
            .read(register, self.master_clock)
            .unwrap_or_else(|| self.tia_audio.read(register))
    }

    fn write_tia(&mut self, register: u8, value: u8) {
        if register == 0x01 {
            self.ports.write_vblank(value, self.master_clock);
        }
        self.tia_audio.write(register, value);
    }

    fn mem_write(&mut self, addr: u16, value: u8) {
        if let Some(console_rom) = self.console_mapping() {
            if !console_rom.maria_enabled() {
                let cartridge = !console_rom.mapped();
                match Mode2600::decode(addr) {
                    Mode2600::Tia => {
                        // $20 and up are the 2600's motion registers.
                        if addr & 0x20 == 0 {
                            self.write_tia((addr & 0x1F) as u8, value);
                        }
                        self.write_console_latch(value);
                    }
                    Mode2600::Riot => self.riot.write(addr, value),
                    Mode2600::Cartridge if cartridge => self.cart.write(addr, value),
                    Mode2600::Cartridge => {}
                }
                return;
            }
            if addr >= 0x4000 {
                return;
            }
        }
        if let (Some(pokey), Some(location)) = (&mut self.pokey, self.pokey_location) {
            let base = location.base();
            if (base..base + 16).contains(&addr) {
                pokey.write((addr - base) as u8, value);
                return;
            }
        }
        if addr & 0xFCE0 == 0 {
            self.write_console_latch(value);
        }
        let addr = unshadowed(addr);
        match addr {
            0x0000..=0x001F => self.write_tia(addr as u8, value),
            0x0020..=0x003F => {} // MARIA observes native bus pins.
            0x0040..=0x00FF | 0x2040..=0x20FF => {
                self.ram_zp[((addr & 0xFF) - 0x40) as usize] = value;
            }
            0x0100..=0x011F => self.write_tia((addr & 0x1F) as u8, value),
            0x0120..=0x013F => {}
            0x0140..=0x01FF | 0x2140..=0x21FF => {
                self.ram_stack[((addr & 0xFF) - 0x40) as usize] = value;
            }
            0x0200..=0x027F => {
                if addr & 0x20 != 0 {
                    // MARIA observes native bus pins.
                } else {
                    self.write_tia((addr & 0x1F) as u8, value);
                }
            }
            0x0280..=0x02FF => self.riot.write(addr, value),
            0x0300..=0x03FF => {
                if addr & 0x80 != 0 {
                    self.riot.write(addr, value);
                } else if addr & 0x20 != 0 {
                    // MARIA observes native bus pins.
                } else {
                    self.write_tia((addr & 0x1F) as u8, value);
                }
            }
            0x0400..=0x047F => {
                if addr & 0x20 != 0 {
                    // MARIA observes native bus pins.
                } else {
                    self.write_tia((addr & 0x1F) as u8, value);
                }
            }
            0x0480..=0x04FF => self.riot.write(addr, value),
            0x0500..=0x17FF => {}
            0x1800..=0x27FF => self.ram_main[(addr - 0x1800) as usize] = value,
            0x2800..=0xFFFF => self.cart.write(addr, value),
        }
    }

    #[must_use]
    pub fn framebuffer(&self) -> &[u32] {
        self.maria.framebuffer()
    }

    #[must_use]
    pub fn framebuffer_width(&self) -> u32 {
        self.maria.framebuffer_width()
    }

    #[must_use]
    pub fn framebuffer_height(&self) -> u32 {
        self.maria.framebuffer_height()
    }

    /// Drain the console's mono audio produced since the previous call: the
    /// TIA, mixed with the POKEY if the cartridge has one. The rate is
    /// [`Self::audio_sample_rate`].
    pub fn take_audio_samples(&mut self) -> Vec<f32> {
        let Some(pokey) = &mut self.pokey else {
            return self.tia_audio.take_samples();
        };
        pokey.take_channel_buffers();
        self.cartridge_audio.mix(self.region, pokey.take_buffer())
    }

    /// Drain an optional cartridge POKEY on its own, at 48 kHz.
    /// [`Self::take_audio_samples`] already includes it: samples taken here are
    /// gone from the mix.
    pub fn take_pokey_audio_samples(&mut self) -> Vec<f32> {
        self.cartridge_audio.discard();
        self.pokey.as_mut().map_or_else(Vec::new, |pokey| {
            pokey.take_channel_buffers();
            pokey.take_buffer()
        })
    }

    /// The part-finished TIA sample that is mixed with a cartridge's POKEY.
    /// Serializing this state leaves it out, so save it alongside.
    #[must_use]
    pub const fn cartridge_audio(&self) -> &CartridgeAudioMixer {
        &self.cartridge_audio
    }

    /// Put back what [`Self::cartridge_audio`] returned.
    pub fn restore_cartridge_audio(&mut self, mixer: CartridgeAudioMixer) {
        self.cartridge_audio = mixer;
    }

    /// Rate of [`Self::take_audio_samples`]: 48 kHz with a cartridge POKEY.
    /// Without one it is the TIA's mean rate, two samples per 228 TIA colour
    /// clocks, with four oscillator periods per colour clock. MARIA has a
    /// separate raster.
    #[must_use]
    pub fn audio_sample_rate(&self) -> u32 {
        if self.pokey.is_some() {
            return 48_000;
        }
        ((self.region.master_hz() + 228) / 456) as u32
    }

    /// Set player 1's joystick direction. See
    /// [`set_controller`](Self::set_controller) for either player.
    #[allow(clippy::fn_params_excessive_bools)]
    pub fn set_joystick(&mut self, up: bool, down: bool, left: bool, right: bool) {
        self.set_directions(1, [up, down, left, right]);
    }

    /// Set everything held on the controller in `port`: 1 is the left socket,
    /// player 1, and 2 the right. Any other port is ignored.
    ///
    /// Directions are active-low on RIOT port A, player 1 in bits 4-7 and
    /// player 2 in bits 0-3, each in the order up, down, left, right (Atari,
    /// *Stella Programmer's Guide*, 1979, the table for reading `SWCHA`). The
    /// buttons are read through the TIA.
    ///
    /// A light gun has only its trigger, which is `button_1`. A pair of paddles
    /// has two buttons: the first paddle's is `right` and the second's `left`.
    /// The controls that the device in the port lacks are ignored.
    pub fn set_controller(&mut self, port: u8, held: Controller) {
        if !matches!(port, 1 | 2) {
            return;
        }
        if self.ports.device(port) == Some(PortDevice::LightGun) {
            self.drive_directions(port, [!held.button_1, false, false, false]);
            return;
        }
        self.set_directions(port, [held.up, held.down, held.left, held.right]);
        self.tia_audio.set_button(port, 1, held.button_1);
        self.tia_audio.set_button(port, 2, held.button_2);
    }

    /// Put `device` in `port` (1, the left socket, or 2) in place of what is
    /// there. Both start with a ProLine controller. Any other port is ignored.
    pub fn set_port_device(&mut self, port: u8, device: PortDevice) {
        self.ports.fit(port, device);
        self.release_controller(port);
    }

    /// What is in `port`, or `None` if there is no such port.
    #[must_use]
    pub fn port_device(&self, port: u8) -> Option<PortDevice> {
        self.ports.device(port)
    }

    /// Turn a paddle of the pair in `port`. `position` is 0 at the clockwise
    /// end, which moves a paddle right, and 255 at the other. Ignored unless
    /// the port holds paddles.
    pub fn set_paddle(&mut self, port: u8, second: bool, position: u8) {
        self.ports.turn_paddle(port, second, position);
    }

    /// Point the light gun in `port` at a pixel of [`Self::framebuffer`], or
    /// away from the screen. Ignored unless the port holds a gun.
    pub fn set_light_gun_aim(&mut self, port: u8, at: Option<(u16, u16)>) {
        self.ports.aim(port, at);
    }

    /// Both controller ports. Serializing this state leaves them out, so save
    /// them alongside.
    #[must_use]
    pub const fn controller_ports(&self) -> &ControllerPorts {
        &self.ports
    }

    /// Put back what [`Self::controller_ports`] returned.
    pub fn restore_controller_ports(&mut self, ports: ControllerPorts) {
        self.ports = ports;
    }

    fn release_controller(&mut self, port: u8) {
        self.set_controller(port, Controller::default());
    }

    /// Set the directions held on `port`, of those its device has.
    fn set_directions(&mut self, port: u8, held: [bool; 4]) {
        let [_, _, left, right] = held;
        match self.ports.device(port) {
            Some(PortDevice::Controller) => self.drive_directions(port, held),
            Some(PortDevice::Paddles) => self.drive_directions(port, [false, false, left, right]),
            Some(PortDevice::LightGun) | None => {}
        }
    }

    /// Pull one port's four direction lines low, or let them go, leaving the
    /// other port's alone.
    fn drive_directions(&mut self, port: u8, low: [bool; 4]) {
        let shift = if port == 1 { 4 } else { 0 };
        let mut val = self.riot.input_a | (0x0F << shift);
        for (bit, low) in low.into_iter().enumerate() {
            if low {
                val &= !(1 << (shift + bit));
            }
        }
        self.riot.input_a = val;
    }

    /// Set console switch state (active-low on RIOT port B).
    /// Bit 0 = Reset, bit 1 = Select, bit 3 = Pause.
    pub fn set_console(&mut self, reset: bool, select: bool, pause: bool) {
        let mut val = 0xFFu8;
        if reset {
            val &= !0x01;
        }
        if select {
            val &= !0x02;
        }
        if pause {
            val &= !0x08;
        }
        self.riot.input_b = val;
    }

    /// Set player 1's primary fire button (proline button 1), read through the
    /// TIA's `INPT1`/`INPT4` registers.
    pub fn set_fire(&mut self, pressed: bool) {
        self.tia_audio.set_button(1, 1, pressed);
    }

    /// Set player 1's second fire button (proline button 2), read through the
    /// TIA's `INPT0`/`INPT4` registers.
    pub fn set_fire2(&mut self, pressed: bool) {
        self.tia_audio.set_button(1, 2, pressed);
    }

    #[must_use]
    pub fn cpu(&self) -> &M6502 {
        &self.cpu
    }
    pub fn cpu_mut(&mut self) -> &mut M6502 {
        &mut self.cpu
    }
    #[must_use]
    pub fn maria(&self) -> &Maria {
        &self.maria
    }
    #[must_use]
    pub fn region(&self) -> Atari7800Region {
        self.region
    }
    /// Elapsed native oscillator periods since cold boot.
    #[must_use]
    pub fn master_clock(&self) -> u64 {
        self.master_clock
    }
    #[must_use]
    pub fn frame_count(&self) -> u64 {
        self.frame_count
    }
}

impl Atari7800State {
    /// Read one byte with no side effects: zero-page / stack / main RAM
    /// and cartridge ROM; `$FF` for TIA / MARIA / RIOT (read side effects).
    #[must_use]
    pub fn peek(&self, addr: u16) -> u8 {
        if let Some(console_rom) = self.console_mapping() {
            if !console_rom.maria_enabled() {
                return match Mode2600::decode(addr) {
                    Mode2600::Riot if addr & 0x0200 == 0 => {
                        self.riot.ram()[usize::from(addr & 0x7F)]
                    }
                    Mode2600::Cartridge => self.read_rom_space(console_rom, addr),
                    _ => 0xFF,
                };
            }
            if addr >= 0x4000 {
                return self.read_rom_space(console_rom, addr);
            }
        }
        let addr = unshadowed(addr);
        match addr {
            0x0040..=0x00FF => self.ram_zp[(addr - 0x40) as usize],
            0x0140..=0x01FF => self.ram_stack[(addr - 0x140) as usize],
            0x1800..=0x27FF => self.ram_main[(addr - 0x1800) as usize],
            0x2800..=0xFFFF => self.cart.read(addr),
            _ => 0xFF,
        }
    }

    /// Debug write without advancing time. MARIA registers commit immediately;
    /// emulated CPU writes instead pass through the native pin stages.
    pub fn poke(&mut self, addr: u16, value: u8) {
        if addr & 0xfce0 == 0x0020 {
            self.maria.write((addr & 0x1f) as u8, value);
        } else {
            self.mem_write(addr, value);
        }
    }

    /// Run exactly one whole 6502C instruction, returning the native oscillator periods
    /// it consumed. A safety cap prevents an unbounded spin.
    pub fn step_instruction(&mut self) -> u64 {
        let mut ticks = 0u64;
        while self.cpu.instruction_complete() && ticks < 16_384 {
            self.tick_master_clock();
            ticks += 1;
        }
        while !self.cpu.instruction_complete() && ticks < 16_384 {
            self.tick_master_clock();
            ticks += 1;
        }
        ticks
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn native_frame_finishes_the_current_raster_after_partial_steps() {
        for region in [Atari7800Region::Ntsc, Atari7800Region::Pal] {
            let mut machine = Atari7800State::new(trap_rom_32k(), region).expect("machine");
            for _ in 0..37 {
                machine.tick_master_clock();
            }
            let before = machine.master_clock;
            let frames = machine.frame_count();
            let (ticks, completed) = machine.run_native_frame();
            assert!(completed);
            assert_eq!(
                ticks,
                machine.clocks_per_frame - before % machine.clocks_per_frame
            );
            assert_eq!(machine.master_clock % machine.clocks_per_frame, 0);
            assert_eq!(machine.frame_count(), frames + 1);
        }
    }

    /// Atari, *7800 Software Guide*, appendix 1, entries 5 to 7.
    #[test]
    fn each_ram_byte_answers_at_every_address_the_guide_gives_it() {
        let mut machine =
            Atari7800State::new(trap_rom_32k(), Atari7800Region::Ntsc).expect("machine");
        for low in 0..0x0800_u16 {
            let mut addresses = vec![0x2000 | low, 0x2800 | low, 0x3000 | low, 0x3800 | low];
            if matches!(low, 0x0040..=0x00FF | 0x0140..=0x01FF) {
                addresses.push(low);
            }
            for (value, &written) in (1..).zip(&addresses) {
                machine.mem_write(written, value);
                for &read in &addresses {
                    assert_eq!(machine.mem_read(read), value, "{written:04x} at {read:04x}");
                    assert_eq!(machine.peek(read), value, "{written:04x} at {read:04x}");
                }
            }
        }
        // The other half of the RAM answers once.
        machine.mem_write(0x1840, 0x5A);
        machine.mem_write(0x2840, 0xA5);
        assert_eq!(machine.mem_read(0x1840), 0x5A);
    }

    fn trap_rom_32k() -> Vec<u8> {
        let mut rom = vec![0xEAu8; 32768];
        rom[0x0000] = 0x4C;
        rom[0x0001] = 0x00;
        rom[0x0002] = 0x80;
        rom[0x7FFA] = 0x00;
        rom[0x7FFB] = 0x80;
        rom[0x7FFC] = 0x00;
        rom[0x7FFD] = 0x80;
        rom[0x7FFE] = 0x00;
        rom[0x7FFF] = 0x80;
        rom
    }

    fn a78_with_pokey_0440() -> Vec<u8> {
        let rom = trap_rom_32k();
        let mut image = vec![0; 128];
        image[0] = 4;
        image[1..10].copy_from_slice(b"ATARI7800");
        image[49..53].copy_from_slice(&(rom.len() as u32).to_be_bytes());
        image[67] = 1;
        image.extend_from_slice(&rom);
        image
    }

    fn native_dma_guest(region: Atari7800Region, slow: bool) -> Atari7800State {
        let mut rom = trap_rom_32k();
        // Set DPP/palette/normal DMA through executed 6502 writes; then count
        // progress in zero page while MARIA takes the shared bus.
        let mut code = vec![
            0x78, 0xa9, 0x18, 0x85, 0x2c, 0xa9, 0x00, 0x85, 0x30, 0xa9, 0x4e, 0x85, 0x21, 0xa9,
            0xce, 0x85, 0x23, 0xa9, 0x40, 0x85, 0x3c,
        ];
        if slow {
            code.extend_from_slice(&[0xad, 0x80, 0x02]); // RIOT access each loop.
        }
        code.extend_from_slice(&[0xe6, 0x40, 0x4c, 0x15, 0x80]);
        rom[..code.len()].copy_from_slice(&code);
        let mut sys = Atari7800State::new(rom, region).expect("native DMA guest");
        for zone in 0..256 {
            sys.poke(0x1800 + zone * 3, 0);
            sys.poke(0x1801 + zone * 3, 0x1c);
            sys.poke(0x1802 + zone * 3, 0);
        }
        for (i, byte) in [0, 0x1e, 0x1d, 0, 0, 0].into_iter().enumerate() {
            sys.poke(0x1c00 + i as u16, byte);
        }
        sys.poke(0x1d00, 0xff);
        sys.poke(0x1d01, 0xff);
        sys
    }

    #[test]
    fn native_machine_fetches_live_bytes_before_pixel_playback() {
        for region in [Atari7800Region::Ntsc, Atari7800Region::Pal] {
            let mut sys = native_dma_guest(region, false);
            let mut changed = false;
            let mut driven_ticks = 0;
            let mut reads = 0;
            for _ in 0..908 * 20 {
                let read = sys.maria.dma_read_pending();
                let address = sys.maria.dma_address;
                sys.tick_master_clock();
                driven_ticks += usize::from(sys.maria.dma_drive);
                reads += usize::from(read);
                if read && address == 0x1d00 && !changed {
                    // This byte was already consumed; the next one must still
                    // see the live RAM update between the two fetch slots.
                    sys.poke(0x1d01, 0x55);
                    changed = true;
                }
            }
            assert!(driven_ticks > 0 && reads > 10, "native DMA never ran");
            assert!(changed, "the actual graphics latch must execute");
            assert!(sys.cpu.total_cycles > 1000, "CPU must also make progress");
            let mr = region.maria_region();
            let row = mr.border_top() as usize + 2; // First buffered output: raster 18.
            let start = row * mr.framebuffer_width() as usize + mr.border_left() as usize;
            let palette = match region {
                Atari7800Region::Ntsc => &emu198x_atari_maria::NTSC_PALETTE,
                Atari7800Region::Pal => &emu198x_atari_maria::PAL_PALETTE,
            };
            assert_eq!(&sys.framebuffer()[start..start + 8], &[palette[0xce]; 8]);
            assert_eq!(
                &sys.framebuffer()[start + 8..start + 16],
                &[palette[0x4e]; 8]
            );
        }
    }

    #[test]
    fn native_machine_dma_preserves_cpu_rmw_and_riot_progress() {
        for region in [Atari7800Region::Ntsc, Atari7800Region::Pal] {
            for slow in [false, true] {
                for objects in [1, 128] {
                    let mut sys = native_dma_guest(region, slow);
                    for object in 1..objects {
                        for (offset, byte) in [0, 0x1e, 0x1d, 0].into_iter().enumerate() {
                            sys.poke(0x1c00 + object * 4 + offset as u16, byte);
                        }
                    }
                    let mut timer = Riot6532::new();
                    sys.riot.write(0x0294, 200);
                    timer.write(0x0294, 200);
                    let mut writes = 0_u32;
                    let mut held = 0;
                    let mut retained_reads = 0;
                    let mut handoffs = 0;
                    for _ in 0..908 * 24 {
                        let previous_halt = sys.cpu_halted;
                        let previous_released = sys.cpu_bus_released;
                        let cycles = sys.cpu.total_cycles;
                        retained_reads += usize::from(
                            sys.maria.dma_read_pending()
                                && !sys.maria.dma_drive
                                && sys.cpu_bus_released,
                        );
                        sys.tick_master_clock();
                        assert!(
                            !sys.maria.dma_drive || sys.cpu_bus_released,
                            "both chips driving"
                        );
                        handoffs += usize::from(previous_released != sys.cpu_bus_released);
                        if sys.maria.phi1 {
                            assert_eq!(sys.cpu.total_cycles - cycles, u64::from(!previous_halt));
                            held += usize::from(previous_halt);
                        } else {
                            assert_eq!(sys.cpu.total_cycles, cycles);
                        }
                        if sys.maria.phi2 {
                            timer.tick();
                            if !sys.cpu_bus_released && sys.cpu.addr == 0x40 && !sys.cpu.rw {
                                assert_eq!(
                                    sys.cpu.data,
                                    writes.div_ceil(2) as u8,
                                    "RMW sequence corrupted at write {writes}"
                                );
                                assert_eq!(sys.peek(0x40), sys.cpu.data);
                                writes += 1;
                            }
                        }
                        assert_eq!(sys.riot.timer_value(), timer.timer_value());
                    }
                    assert!(
                        writes > 100 && held > 10 && handoffs >= 12 && retained_reads >= 6,
                        "guest and each ownership stage must execute: {writes} {held} {handoffs} {retained_reads}"
                    );
                }
            }
        }
    }

    #[test]
    fn native_machine_snapshots_resume_shared_bus_and_live_output() {
        for region in [Atari7800Region::Ntsc, Atari7800Region::Pal] {
            for slow in [false, true] {
                let mut sys = native_dma_guest(region, slow);
                let mut stages = std::collections::BTreeSet::new();
                let mut undriven = 0;
                for _ in 0..908 * 20 {
                    sys.tick_master_clock();
                    if sys.master_clock < 14500 {
                        continue;
                    }
                    let key = (
                        sys.cpu_halted,
                        sys.cpu_bus_released,
                        sys.maria.dma_drive,
                        sys.maria.halt,
                        sys.maria.dma_read_pending(),
                        sys.cpu.rw,
                        sys.master_clock % 12,
                    );
                    if !stages.insert(key) {
                        continue;
                    }
                    undriven += usize::from(
                        sys.cpu_bus_released
                            && !sys.maria.dma_drive
                            && sys.maria.dma_read_pending(),
                    );
                    sys.take_audio_samples();
                    let saved = postcard::to_allocvec(&sys).expect("save native handoff");
                    let mut restored: Atari7800State =
                        postcard::from_bytes(&saved).expect("restore native handoff");
                    assert_eq!(
                        (
                            restored.bus_address,
                            restored.cpu_halted,
                            restored.cpu_bus_released
                        ),
                        (sys.bus_address, sys.cpu_halted, sys.cpu_bus_released)
                    );
                    // A post-save graphics write must be observed at later
                    // live fetches by both machines, through both line banks.
                    sys.poke(0x1d01, 0x55);
                    restored.poke(0x1d01, 0x55);
                    for _ in 0..2048 {
                        sys.tick_master_clock();
                        restored.tick_master_clock();
                        assert_eq!(
                            (
                                restored.bus_address,
                                restored.cpu.addr,
                                restored.cpu.data_in,
                                restored.cpu.data,
                                restored.cpu.rw,
                                restored.cpu.total_cycles
                            ),
                            (
                                sys.bus_address,
                                sys.cpu.addr,
                                sys.cpu.data_in,
                                sys.cpu.data,
                                sys.cpu.rw,
                                sys.cpu.total_cycles
                            )
                        );
                        assert_eq!(restored.maria.wsync_halt(), sys.maria.wsync_halt());
                        assert_eq!(restored.riot.timer_value(), sys.riot.timer_value());
                    }
                    assert_eq!(restored.framebuffer(), sys.framebuffer());
                    assert_eq!(restored.take_audio_samples(), sys.take_audio_samples());
                    assert_eq!(
                        postcard::to_allocvec(&restored).expect("restored state"),
                        postcard::to_allocvec(&sys).expect("continued state")
                    );
                    sys = postcard::from_bytes(&saved).expect("rewind fixture");
                }
                assert!(
                    stages.len() > 60 && undriven > 0,
                    "pending ownership stages missing"
                );
            }
        }
    }

    #[test]
    fn native_machine_and_chip_share_complete_frame_boundaries() {
        for region in [Atari7800Region::Ntsc, Atari7800Region::Pal] {
            let mut sys = Atari7800State::new(trap_rom_32k(), region).expect("raster fixture");
            let budget = 908 * u64::from(region.lines_per_frame());
            assert_eq!(
                region.frame_ticks(),
                budget,
                "frame budget must use qualified raster"
            );
            for tick in 1..=budget * 2 {
                sys.tick_master_clock();
                assert_eq!(
                    sys.maria.scan_line(),
                    ((tick / 908) % u64::from(region.lines_per_frame())) as u16
                );
                assert_eq!(sys.maria.take_frame_complete(), tick % budget == 0);
                assert_eq!(sys.frame_count(), tick / budget);
            }
            let instruction_ticks = sys.step_instruction();
            assert!(instruction_ticks > 0 && instruction_ticks < budget);
            assert_eq!(sys.run_frame(), budget);
            assert_eq!(sys.master_clock, budget * 3 + instruction_ticks);
            assert_eq!(sys.frame_count(), 3);
        }
    }

    #[test]
    fn cpu_wsync_colour_bars_extend_into_live_maria_borders() {
        let mut rom = trap_rom_32k();
        // BC on, DMA off. Alternate BACKGRND once per WSYNC from real CPU writes.
        rom[..16].copy_from_slice(&[
            0x78, 0xa9, 0x08, 0x85, 0x3c, 0xa9, 0x4e, 0x85, 0x20, 0x85, 0x24, 0x49, 0xc0, 0x4c,
            0x07, 0x80,
        ]);
        for region in [Atari7800Region::Ntsc, Atari7800Region::Pal] {
            let mut sys = Atari7800State::new(rom.clone(), region).expect("colour-bar cartridge");
            let mut background_writes = Vec::new();
            for _ in 0..region.frame_ticks() {
                sys.tick_master_clock();
                if sys.maria.phi2 && sys.cpu.addr == 0x20 && !sys.cpu.rw {
                    // The qualified register stage commits one tick after
                    // phase 2; playback on that edge still sees the old value.
                    background_writes.push((sys.master_clock + 1, sys.cpu.data));
                }
            }
            assert!(background_writes.len() > 240, "guest writes must execute");
            let maria_region = region.maria_region();
            let width = maria_region.framebuffer_width() as usize;
            let top = maria_region.border_top() as usize;
            let palette = match region {
                Atari7800Region::Ntsc => &emu198x_atari_maria::NTSC_PALETTE,
                Atari7800Region::Pal => &emu198x_atari_maria::PAL_PALETTE,
            };
            let mut previous = None;
            for y in top..top + emu198x_atari_maria::ACTIVE_HEIGHT as usize {
                let row = &sys.maria.framebuffer()[y * width..(y + 1) * width];
                let active = row[width / 2];
                assert!([palette[0x4e], palette[0x8e]].contains(&active));
                assert_ne!(
                    previous,
                    Some(active),
                    "WSYNC must produce alternating lines"
                );
                for (x, pixel) in row.iter().enumerate() {
                    let raster_row = y - top + 16;
                    let column = x + 93 - maria_region.border_left() as usize;
                    let sample_tick = (raster_row * 908 + column * 2 + 1) as u64;
                    let colour = background_writes
                        .iter()
                        .rev()
                        .find(|&&(tick, _)| tick < sample_tick)
                        .expect("earlier background write")
                        .1;
                    assert_eq!(
                        *pixel,
                        palette[usize::from(colour)],
                        "live background at row {y}, x {x}"
                    );
                }
                previous = Some(active);
            }
        }
    }

    #[test]
    fn cpu_bus_writes_wait_for_phase_two() {
        let mut rom = trap_rom_32k();
        rom[..7].copy_from_slice(&[0xa9, 0x5a, 0x85, 0x40, 0x4c, 0x04, 0x80]);
        let mut sys = Atari7800State::new(rom, Atari7800Region::Ntsc).expect("write guest");
        let mut saw_address = false;
        let mut saw_write = false;
        for _ in 0..256 {
            sys.tick_master_clock();
            if sys.cpu.addr == 0x0040 && !sys.cpu.rw {
                if sys.maria.phi1 {
                    saw_address = true;
                    assert_eq!(sys.peek(0x40), 0, "write happened in address phase");
                }
                if sys.maria.phi2 {
                    saw_write = true;
                    assert_eq!(sys.peek(0x40), 0x5a, "phase 2 commits the write");
                    break;
                }
            }
        }
        assert!(saw_address && saw_write, "both bus phases must execute");
    }

    #[test]
    fn cpu_bus_reads_sample_memory_in_phase_two() {
        let mut rom = trap_rom_32k();
        rom[..7].copy_from_slice(&[0xa5, 0x40, 0x85, 0x41, 0x4c, 0x04, 0x80]);
        let mut sys = Atari7800State::new(rom, Atari7800Region::Ntsc).expect("read guest");
        sys.poke(0x40, 0x11);
        let mut changed = false;
        let mut stored = false;
        for _ in 0..256 {
            sys.tick_master_clock();
            if sys.maria.phi1 && sys.cpu.rw && sys.cpu.addr == 0x0040 {
                // An external change after address presentation must reach the
                // later data sample. Sampling immediately at phi1 loses it.
                sys.poke(0x40, 0x77);
                changed = true;
            }
            if sys.peek(0x41) != 0 {
                stored = true;
                assert_eq!(sys.peek(0x41), 0x77);
                break;
            }
        }
        assert!(
            changed && stored,
            "the complete read/store path must execute"
        );
    }

    #[test]
    fn cpu_bus_wsync_allows_both_read_modify_write_cycles() {
        let mut rom = trap_rom_32k();
        rom[..5].copy_from_slice(&[0xe6, 0x24, 0x4c, 0x02, 0x80]); // INC WSYNC
        let mut sys = Atari7800State::new(rom, Atari7800Region::Ntsc).expect("RMW guest");
        let mut writes = Vec::new();
        for tick in 1..=2048 {
            sys.tick_master_clock();
            if sys.maria.phi2
                && sys.cpu.addr == 0x0024
                && !sys.cpu.rw
                && writes.last().is_none_or(|&(_, data)| data != sys.cpu.data)
            {
                writes.push((tick, sys.cpu.data));
                if writes.len() == 2 {
                    break;
                }
            }
        }
        assert_eq!(writes.len(), 2, "dummy and final writes must both execute");
        assert_eq!((writes[0].1, writes[1].1), (0, 1));
        assert_eq!(
            writes[1].0 - writes[0].0,
            8,
            "RDY cannot stall NMOS write cycles"
        );
    }

    #[test]
    fn cpu_bus_pending_writes_resume_at_the_same_memory_phase() {
        for region in [Atari7800Region::Ntsc, Atari7800Region::Pal] {
            for address in [0x0040u16, 0x0280] {
                for offset in 0..4 {
                    let mut rom = trap_rom_32k();
                    let [low, high] = address.to_le_bytes();
                    rom[..8].copy_from_slice(&[0xa9, 0x5a, 0x8d, low, high, 0x4c, 0x05, 0x80]);
                    let mut sys = Atari7800State::new(rom, region).expect("write snapshot guest");
                    sys.poke(0x0281, 0xff);
                    sys.poke(0x0280, 0);
                    let mut presented = false;
                    for _ in 0..256 {
                        sys.tick_master_clock();
                        if sys.maria.phi1 && sys.cpu.addr == address && !sys.cpu.rw {
                            presented = true;
                            break;
                        }
                    }
                    assert!(presented);
                    for _ in 0..offset {
                        sys.tick_master_clock();
                    }
                    let saved = postcard::to_allocvec(&sys).expect("save pending write");
                    let mut restored: Atari7800State =
                        postcard::from_bytes(&saved).expect("restore pending write");
                    for tick in 1..=12 {
                        sys.tick_master_clock();
                        restored.tick_master_clock();
                        let observed = if address == 0x0040 {
                            sys.peek(address)
                        } else {
                            sys.riot.port_a_drive()
                        };
                        let resumed = if address == 0x0040 {
                            restored.peek(address)
                        } else {
                            restored.riot.port_a_drive()
                        };
                        assert_eq!(
                            observed,
                            if offset + tick < 4 { 0 } else { 0x5a },
                            "{region:?}, address {address:04x}, offset {offset}, tick {tick}"
                        );
                        assert_eq!(resumed, observed);
                    }
                    assert_eq!(
                        postcard::to_allocvec(&restored).expect("resumed state"),
                        postcard::to_allocvec(&sys).expect("original state")
                    );
                }
            }
        }
    }

    #[test]
    fn cpu_bus_pending_reads_resume_with_live_memory_and_peripheral_inputs() {
        for region in [Atari7800Region::Ntsc, Atari7800Region::Pal] {
            for address in [0x0040u16, 0x0280] {
                for offset in 0..4 {
                    let mut rom = trap_rom_32k();
                    let [low, high] = address.to_le_bytes();
                    rom[..8].copy_from_slice(&[0xad, low, high, 0x85, 0x41, 0x4c, 0x05, 0x80]);
                    let mut sys = Atari7800State::new(rom, region).expect("read snapshot guest");
                    sys.poke(0x40, 0x11);
                    sys.riot.input_a = 0x11;
                    let mut presented = false;
                    for _ in 0..256 {
                        sys.tick_master_clock();
                        if sys.maria.phi1 && sys.cpu.addr == address && sys.cpu.rw {
                            presented = true;
                            break;
                        }
                    }
                    assert!(presented);
                    for _ in 0..offset {
                        sys.tick_master_clock();
                    }
                    let saved = postcard::to_allocvec(&sys).expect("save pending read");
                    let mut restored: Atari7800State =
                        postcard::from_bytes(&saved).expect("restore pending read");
                    for machine in [&mut sys, &mut restored] {
                        machine.poke(0x40, 0x77);
                        machine.riot.input_a = 0x77;
                    }
                    let mut stored = false;
                    for _ in 0..128 {
                        sys.tick_master_clock();
                        restored.tick_master_clock();
                        assert_eq!(restored.cpu.data_in, sys.cpu.data_in);
                        assert_eq!(restored.peek(0x41), sys.peek(0x41));
                        if sys.peek(0x41) != 0 {
                            stored = true;
                            assert_eq!(sys.peek(0x41), 0x77);
                            break;
                        }
                    }
                    assert!(stored, "the restored read must reach its store");
                }
            }
        }
    }

    #[test]
    fn slow_peripheral_reads_extend_the_cpu_clock_and_following_phase() {
        for region in [Atari7800Region::Ntsc, Atari7800Region::Pal] {
            for (address, expected) in [
                (0x0000u16, 60),
                (0x0280, 60),
                (0x0020, 56),
                (0x0040, 56),
                (0x9000, 56),
            ] {
                let mut rom = trap_rom_32k();
                let [low, high] = address.to_le_bytes();
                // LDA absolute (4 cycles), JMP $8000 (3). One slow access
                // extends phase 2 and the following phase 1 by two ticks each.
                rom[..6].copy_from_slice(&[0xad, low, high, 0x4c, 0x00, 0x80]);
                let mut sys = Atari7800State::new(rom, region).expect("clock guest");
                for _ in 0..8 {
                    sys.step_instruction();
                }
                for _ in 0..16 {
                    let before = sys.cpu.total_cycles;
                    let ticks = sys.step_instruction() + sys.step_instruction();
                    assert_eq!(sys.cpu.total_cycles - before, 7);
                    assert_eq!(ticks, expected, "{region:?} address {address:04x}");
                }
            }
        }
    }

    #[test]
    fn pokey_random_follows_phase_two_while_cpu_execution_is_held() {
        let mut mismatches = Vec::new();
        let mut observations = 0;
        for region in [Atari7800Region::Ntsc, Atari7800Region::Pal] {
            for address in [0x8000, 0x0280, 0x0000] {
                let mut sys =
                    Atari7800State::new(a78_with_pokey_0440(), region).expect("POKEY cart");
                let mut reference = Pokey::new((region.master_hz() / 8) as u32);
                sys.pokey.as_mut().expect("POKEY").write(0x0f, 3);
                reference.write(0x0f, 3);
                sys.cpu.addr = address;
                sys.maria.write(0x04, 0);
                let mut first_difference = None;
                for tick in 1..=120 {
                    sys.tick_master_clock();
                    if sys.maria.phi2 {
                        reference.tick();
                    }
                    let actual = sys.pokey.as_ref().expect("POKEY").read(0x0a);
                    let expected = reference.read(0x0a);
                    if actual != expected && first_difference.is_none() {
                        first_difference = Some((region, address, tick, actual, expected));
                    }
                    observations += 1;
                }
                assert_eq!(sys.cpu.total_cycles, 0, "WSYNC must hold execution");
                mismatches.extend(first_difference);
            }
        }
        assert_eq!(observations, 720);
        assert!(
            mismatches.is_empty(),
            "RANDOM clock mismatches: {mismatches:?}"
        );
    }

    #[test]
    fn pokey_clock_and_host_audio_continue_through_live_dma_and_slow_accesses() {
        for region in [Atari7800Region::Ntsc, Atari7800Region::Pal] {
            for slow in [false, true] {
                let mut sys = native_dma_guest(region, slow);
                sys.pokey = Some(Pokey::new(region.master_hz() as u32));
                sys.pokey_location = Some(PokeyLocation::Addr0440);
                let mut reference = Pokey::new((region.master_hz() / 8) as u32);
                for chip in [sys.pokey.as_mut().expect("POKEY"), &mut reference] {
                    chip.write(0x0f, 3);
                    chip.write(1, 0x1f);
                }
                let mut halted_clocks = 0;
                let mut stretched_intervals = 0;
                let mut last_phase_two = 0;
                let mut samples = 0;
                for _ in 0..region.frame_ticks() {
                    sys.tick_master_clock();
                    if sys.maria.phi2 {
                        reference.tick_chip();
                        halted_clocks += usize::from(sys.cpu_bus_released);
                        if sys.master_clock - last_phase_two > 8 {
                            stretched_intervals += 1;
                        }
                        last_phase_two = sys.master_clock;
                    }
                    assert_eq!(
                        sys.pokey.as_ref().expect("POKEY").read(0x0a),
                        reference.read(0x0a),
                        "{region:?}, slow {slow}, tick {}",
                        sys.master_clock
                    );
                    let audio = sys.take_pokey_audio_samples();
                    assert!(audio.iter().all(|sample| sample.is_finite()));
                    samples += audio.len() as u64;
                    assert_eq!(
                        samples,
                        sys.master_clock * 48_000 / region.master_hz(),
                        "48 kHz output deadline: {region:?}, slow {slow}, tick {}",
                        sys.master_clock
                    );
                }
                assert!(halted_clocks > 100, "POKEY must run during real MARIA DMA");
                assert_eq!(stretched_intervals > 0, slow);
                assert!(sys.cpu.total_cycles > 1000, "the guest must execute");
                assert!(samples > 700);
            }
        }
    }

    #[test]
    fn pokey_restore_preserves_future_audio_across_partial_sample_phases() {
        let mut mismatches = Vec::new();
        let mut cases = 0;
        for frequency in [1_789_772, 1_773_447] {
            for phase in 0..40 {
                let mut chip = Pokey::new(frequency);
                chip.write(1, 0x1f);
                chip.write(3, 0x18);
                for _ in 0..128 + phase {
                    chip.tick();
                }
                assert!(chip.take_buffer().iter().any(|&value| value != 0.0));
                chip.take_channel_buffers();
                let saved = postcard::to_allocvec(&chip).expect("POKEY snapshot");
                let mut restored: Pokey = postcard::from_bytes(&saved).expect("POKEY restore");
                assert!(restored.take_buffer().is_empty());
                assert!(restored.take_channel_buffers().iter().all(Vec::is_empty));
                let mut first_difference = None;
                for tick in 0..96 {
                    chip.tick();
                    restored.tick();
                    let mixed = chip.take_buffer();
                    let channels = chip.take_channel_buffers();
                    let resumed_mixed = restored.take_buffer();
                    let resumed_channels = restored.take_channel_buffers();
                    if (mixed != resumed_mixed || channels != resumed_channels)
                        && first_difference.is_none()
                    {
                        first_difference = Some((frequency, phase, tick));
                    }
                }
                mismatches.extend(first_difference);
                cases += 1;
            }
        }
        assert_eq!(cases, 80);
        assert!(
            mismatches.is_empty(),
            "audio restore mismatches: {mismatches:?}"
        );
    }

    #[test]
    fn pokey_native_audio_resumes_through_dma_and_partial_samples() {
        let mut cases = 0;
        let mut halted = 0;
        for region in [Atari7800Region::Ntsc, Atari7800Region::Pal] {
            for slow in [false, true] {
                let mut sys = native_dma_guest(region, slow);
                sys.pokey = Some(Pokey::new(region.master_hz() as u32));
                sys.pokey_location = Some(PokeyLocation::Addr0440);
                sys.poke(0x044f, 3);
                sys.poke(0x0441, 0x1f);
                for _ in 0..14500 {
                    sys.tick_master_clock();
                }
                assert!(sys.take_pokey_audio_samples().iter().any(|&v| v != 0.0));
                // Cover more than one complete host-sample window, spanning
                // native DMA ownership and fast/stretched phase boundaries.
                for phase in 0..320 {
                    sys.tick_master_clock();
                    halted += usize::from(sys.cpu_bus_released);
                    if phase % 2 == 0 {
                        sys.take_pokey_audio_samples();
                        sys.pokey.as_mut().expect("POKEY").take_channel_buffers();
                    }
                    let saved = postcard::to_allocvec(&sys).expect("native audio save");
                    let mut restored: Atari7800State =
                        postcard::from_bytes(&saved).expect("native audio restore");
                    assert!(restored.take_pokey_audio_samples().is_empty());
                    assert!(
                        restored
                            .pokey
                            .as_mut()
                            .expect("POKEY")
                            .take_channel_buffers()
                            .iter()
                            .all(Vec::is_empty)
                    );
                    // Already delivered samples are external output. Discard
                    // the original queue only after saving in the odd cases.
                    sys.take_pokey_audio_samples();
                    sys.pokey.as_mut().expect("POKEY").take_channel_buffers();
                    let mut samples = 0;
                    for tick in 0..640 {
                        if tick == 117 {
                            sys.poke(0x0441, 0x18);
                            restored.poke(0x0441, 0x18);
                        }
                        sys.tick_master_clock();
                        restored.tick_master_clock();
                        let original = sys.take_pokey_audio_samples();
                        samples += original.len();
                        assert_eq!(
                            restored.take_pokey_audio_samples(),
                            original,
                            "{region:?} slow={slow} phase={phase} tick={tick}"
                        );
                        assert_eq!(
                            restored
                                .pokey
                                .as_mut()
                                .expect("POKEY")
                                .take_channel_buffers(),
                            sys.pokey.as_mut().expect("POKEY").take_channel_buffers()
                        );
                    }
                    assert!(samples >= 2);
                    assert_eq!(restored.cpu.total_cycles, sys.cpu.total_cycles);
                    assert_eq!(restored.framebuffer(), sys.framebuffer());
                    assert_eq!(
                        postcard::to_allocvec(&restored).expect("resumed state"),
                        postcard::to_allocvec(&sys).expect("continuous state")
                    );
                    sys = postcard::from_bytes(&saved).expect("rewind original fixture");
                    cases += 1;
                }
            }
        }
        assert_eq!(cases, 1280);
        assert!(halted > 100, "must save during DMA ownership");
    }

    #[test]
    fn riot_follows_phase_two_while_cpu_execution_is_held() {
        for region in [Atari7800Region::Ntsc, Atari7800Region::Pal] {
            for (address, period) in [(0x8000, 8u16), (0x0280, 12), (0x0000, 12)] {
                let mut sys = Atari7800State::new(trap_rom_32k(), region).expect("timer fixture");
                sys.cpu.addr = address;
                sys.maria.write(0x04, 0); // WSYNC drives the machine's RDY input.
                sys.riot.write(0x0294, 200);
                for tick in 1..=120 {
                    sys.tick_master_clock();
                    // First phase 2 is at native tick 4; subsequent periods
                    // follow the independently measured fast/slow clock.
                    let elapsed = if tick < 4 { 0 } else { 1 + (tick - 4) / period };
                    assert_eq!(
                        sys.riot.timer_value(),
                        200 - elapsed as u8,
                        "{region:?}, address {address:04x}, tick {tick}"
                    );
                }
                assert_eq!(sys.cpu.total_cycles, 0, "RDY holds execution, not RIOT");
            }
        }
    }

    #[test]
    fn restored_slow_accesses_preserve_clock_bus_timer_and_audio() {
        let mut rom = trap_rom_32k();
        rom[..6].copy_from_slice(&[0xad, 0x80, 0x02, 0x4c, 0x00, 0x80]);
        for region in [Atari7800Region::Ntsc, Atari7800Region::Pal] {
            // The measured loop is 60 native ticks. Visit every point in it,
            // including the divider-selection and held-access boundaries.
            for phase in 0..60 {
                let mut sys = Atari7800State::new(rom.clone(), region).expect("slow guest");
                sys.poke(0x15, 0x04);
                sys.poke(0x19, 0x0f);
                sys.poke(0x0294, 0xc8);
                for _ in 0..1024 + phase {
                    sys.tick_master_clock();
                }
                sys.take_audio_samples();
                let saved = postcard::to_allocvec(&sys).expect("save slow phase");
                let mut restored: Atari7800State =
                    postcard::from_bytes(&saved).expect("restore slow phase");
                let before = sys.cpu.total_cycles;
                for _ in 0..600 {
                    sys.tick_master_clock();
                    restored.tick_master_clock();
                    assert_eq!(
                        (
                            restored.cpu.addr,
                            restored.cpu.data_in,
                            restored.cpu.rw,
                            restored.cpu.total_cycles
                        ),
                        (
                            sys.cpu.addr,
                            sys.cpu.data_in,
                            sys.cpu.rw,
                            sys.cpu.total_cycles
                        )
                    );
                    assert_eq!(
                        (restored.maria.phi1, restored.maria.phi2),
                        (sys.maria.phi1, sys.maria.phi2)
                    );
                    assert_eq!(restored.riot.timer_value(), sys.riot.timer_value());
                    assert_eq!(restored.take_audio_samples(), sys.take_audio_samples());
                }
                assert_eq!(sys.cpu.total_cycles - before, 70, "ten complete loops");
                assert_eq!(
                    postcard::to_allocvec(&restored).expect("restored continuation"),
                    postcard::to_allocvec(&sys).expect("original continuation")
                );
            }
        }
    }

    #[test]
    fn instruction_ticks_are_native_oscillator_periods() {
        for region in [Atari7800Region::Ntsc, Atari7800Region::Pal] {
            let mut sys = Atari7800State::new(trap_rom_32k(), region).expect("init");
            sys.step_instruction(); // Finish reset before measuring a complete instruction.
            for _ in 0..32 {
                let before = sys.cpu.total_cycles;
                let ticks = sys.step_instruction();
                let cycles = sys.cpu.total_cycles - before;
                assert!(cycles > 0);
                assert_eq!(ticks, cycles * 8, "{region:?}");
            }
        }
    }

    #[test]
    fn native_clock_preserves_tia_sample_stream() {
        for region in [Atari7800Region::Ntsc, Atari7800Region::Pal] {
            let mut sys = Atari7800State::new(trap_rom_32k(), region).expect("init");
            let mut sound = TiaAudio::new();
            for (register, value) in [(0x15, 0x04), (0x17, 0x03), (0x19, 0x0f)] {
                sys.poke(u16::from(register), value);
                sound.write(register, value);
            }
            for colour_clock in 0..1024 {
                // Writes on non-aligned native phases must reach the next sound tick.
                for phase in 0..4 {
                    if phase == 1 && colour_clock % 113 == 0 {
                        let frequency = ((colour_clock / 113) & 0x1f) as u8;
                        sys.poke(0x17, frequency);
                        sound.write(0x17, frequency);
                    }
                    sys.tick_master_clock();
                    if phase == 3 {
                        sound.tick();
                    }
                    assert_eq!(sys.take_audio_samples(), sound.take_samples());
                }
            }
        }
    }

    #[test]
    fn restored_native_phases_preserve_bus_timer_and_audio() {
        for region in [Atari7800Region::Ntsc, Atari7800Region::Pal] {
            for phase in 0..8 {
                let mut sys = Atari7800State::new(trap_rom_32k(), region).expect("init");
                sys.poke(0x15, 0x04);
                sys.poke(0x19, 0x0f);
                sys.poke(0x0294, 0x71); // RIOT divide-by-one timer.
                for _ in 0..(1024 + phase) {
                    sys.tick_master_clock();
                }
                // Output already delivered to the host is deliberately not saved.
                sys.take_audio_samples();
                let saved = postcard::to_allocvec(&sys).expect("save phase");
                let mut restored: Atari7800State =
                    postcard::from_bytes(&saved).expect("restore phase");
                let cycles = sys.cpu.total_cycles;
                for _ in 0..2048 {
                    sys.tick_master_clock();
                    restored.tick_master_clock();
                    assert_eq!(
                        (
                            sys.cpu.addr,
                            sys.cpu.data,
                            sys.cpu.rw,
                            sys.cpu.nmi,
                            sys.cpu.total_cycles
                        ),
                        (
                            restored.cpu.addr,
                            restored.cpu.data,
                            restored.cpu.rw,
                            restored.cpu.nmi,
                            restored.cpu.total_cycles
                        ),
                        "{region:?} phase {phase}"
                    );
                    assert_eq!(sys.riot.timer_value(), restored.riot.timer_value());
                    assert_eq!(sys.take_audio_samples(), restored.take_audio_samples());
                }
                assert!(sys.cpu.total_cycles > cycles);
                assert_eq!(
                    postcard::to_allocvec(&sys).expect("continued state"),
                    postcard::to_allocvec(&restored).expect("restored state")
                );
            }
        }
    }

    #[test]
    fn frame_advances_master_clock_and_count() {
        let mut sys = Atari7800State::new(trap_rom_32k(), Atari7800Region::Ntsc).expect("init");
        let clocks = sys.run_frame();
        assert!(clocks > 0);
        assert_eq!(sys.frame_count(), 1);
    }

    #[test]
    fn pal_runs_more_clocks_than_ntsc() {
        let mut ntsc = Atari7800State::new(trap_rom_32k(), Atari7800Region::Ntsc).expect("init");
        let mut pal = Atari7800State::new(trap_rom_32k(), Atari7800Region::Pal).expect("init");
        assert!(pal.run_frame() > ntsc.run_frame());
    }

    #[test]
    fn frame_produces_tia_audio_at_native_rate() {
        for region in [Atari7800Region::Ntsc, Atari7800Region::Pal] {
            let mut sys = Atari7800State::new(trap_rom_32k(), region).expect("init");
            let mut sound = TiaAudio::new();
            for (register, value) in [(0x15, 0x04), (0x17, 0), (0x19, 0x0f)] {
                sys.poke(register, value);
                sound.write(register as u8, value);
            }
            let mut sample_count = 0;
            for _ in 0..6 {
                let elapsed = sys.run_frame();
                for _ in 0..elapsed / 4 {
                    sound.tick();
                }
                let samples = sys.take_audio_samples();
                assert_eq!(
                    samples,
                    sound.take_samples(),
                    "TIA must run across MARIA lines"
                );
                assert!(samples.iter().any(|sample| *sample > 0.0));
                sample_count += samples.len() as u64;
            }
            // Packet rate and measured sample production must agree to within
            // the one partially accumulated sample at the window boundaries.
            let predicted = u64::from(sys.audio_sample_rate()) * sys.master_clock;
            let observed = sample_count * region.master_hz();
            assert!(
                predicted.abs_diff(observed) < region.master_hz(),
                "{region:?}: metadata disagrees with actual TIA clock"
            );
        }
    }

    #[test]
    fn a78_pokey_feature_installs_and_routes_the_chip() {
        let mut sys = Atari7800State::new(a78_with_pokey_0440(), Atari7800Region::Ntsc)
            .expect("POKEY cartridge");
        assert!(sys.pokey.is_some());
        assert_eq!(sys.pokey_location, Some(PokeyLocation::Addr0440));
        sys.mem_write(0x0441, 0x1F);
        sys.run_frame();
        assert!(
            sys.take_pokey_audio_samples()
                .iter()
                .any(|sample| *sample != 0.0)
        );
    }

    #[test]
    fn memory_map_routes_ram_and_cart() {
        let mut sys = Atari7800State::new(trap_rom_32k(), Atari7800Region::Ntsc).expect("init");
        sys.mem_write(0x0040, 0x55);
        assert_eq!(sys.mem_read(0x0040), 0x55);
        sys.mem_write(0x1800, 0x66);
        sys.mem_write(0x2000, 0x77);
        assert_eq!(sys.mem_read(0x1800), 0x66);
        assert_eq!(sys.mem_read(0x2800), 0x77);
        assert_eq!(sys.mem_read(0x8000), 0x4C);
    }

    #[test]
    fn maria_register_route() {
        let mut sys = Atari7800State::new(trap_rom_32k(), Atari7800Region::Ntsc).expect("init");
        sys.mem_write(0x0020, 0x94);
        // BACKGRND is write-only — read returns 0 from MSTAT mirror at this addr.
        // Just verify no panic.
        let _ = sys.mem_read(0x0020);
    }

    #[test]
    fn joystick_drives_riot_port_a() {
        let mut sys = Atari7800State::new(trap_rom_32k(), Atari7800Region::Ntsc).expect("init");
        sys.set_joystick(true, false, false, false);
        assert_eq!(sys.riot.input_a & 0x10, 0);
        sys.set_joystick(false, false, false, false);
        assert_eq!(sys.riot.input_a & 0xF0, 0xF0);
    }

    #[test]
    fn the_guest_reads_two_controllers_independently() {
        let up_and_1 = Controller {
            up: true,
            button_1: true,
            ..Controller::default()
        };
        let right_and_2 = Controller {
            right: true,
            button_2: true,
            ..Controller::default()
        };
        let mut sys = Atari7800State::new(trap_rom_32k(), Atari7800Region::Ntsc).expect("init");
        // SWCHA, then INPT0 to INPT5.
        let read = |sys: &mut Atari7800State| {
            [0x280, 0x08, 0x09, 0x0A, 0x0B, 0x0C, 0x0D].map(|address| {
                let value = sys.mem_read(address);
                if address == 0x280 {
                    value
                } else {
                    value & 0x80
                }
            })
        };
        assert_eq!(read(&mut sys), [0xFF, 0, 0, 0, 0, 0x80, 0x80]);

        sys.set_controller(2, right_and_2);
        assert_eq!(read(&mut sys), [0xF7, 0, 0, 0x80, 0, 0x80, 0]);
        sys.set_controller(1, up_and_1);
        assert_eq!(read(&mut sys), [0xE7, 0, 0x80, 0x80, 0, 0, 0]);

        // Player 1's older setters leave player 2 alone.
        sys.set_joystick(false, false, false, false);
        sys.set_fire(false);
        assert_eq!(read(&mut sys), [0xF7, 0, 0, 0x80, 0, 0x80, 0]);
        // There is no third socket.
        sys.set_controller(3, up_and_1);
        assert_eq!(read(&mut sys), [0xF7, 0, 0, 0x80, 0, 0x80, 0]);
        sys.set_controller(2, Controller::default());
        assert_eq!(read(&mut sys), [0xFF, 0, 0, 0, 0, 0x80, 0x80]);
    }

    #[test]
    fn every_direction_has_its_own_line_on_each_port() {
        let mut sys = Atari7800State::new(trap_rom_32k(), Atari7800Region::Ntsc).expect("init");
        for (port, first_bit) in [(1, 4), (2, 0)] {
            for direction in 0..4 {
                let held = |n| n == direction;
                sys.set_controller(
                    port,
                    Controller {
                        up: held(0),
                        down: held(1),
                        left: held(2),
                        right: held(3),
                        ..Controller::default()
                    },
                );
                assert_eq!(sys.mem_read(0x280), !(1 << (first_bit + direction)));
            }
            sys.set_controller(port, Controller::default());
        }
    }

    #[test]
    fn console_switches_drive_riot_port_b() {
        let mut sys = Atari7800State::new(trap_rom_32k(), Atari7800Region::Ntsc).expect("init");
        sys.set_console(true, false, false);
        assert_eq!(sys.riot.input_b & 0x01, 0);
        sys.set_console(false, true, false);
        assert_eq!(sys.riot.input_b & 0x02, 0);
        sys.set_console(false, false, true);
        assert_eq!(sys.riot.input_b & 0x08, 0);
    }

    #[test]
    fn rejects_oversized_rom() {
        assert!(Atari7800State::new(vec![0u8; 256_000], Atari7800Region::Ntsc).is_err());
    }

    /// Save-state must capture LIVE machine state (6502C + MARIA + RIOT + TIA
    /// audio + cart), not cold-boot from the ROM. Serialise, advance (so the
    /// state differs), then deserialise the first snapshot and confirm
    /// re-serialising it is byte-identical — every stateful field across the
    /// CPU, MARIA, RIOT, TIA, and cartridge round-trips, and a poked RAM byte
    /// survives.
    #[test]
    fn snapshot_round_trips_live_state() {
        let mut sys = Atari7800State::new(trap_rom_32k(), Atari7800Region::Ntsc).expect("init");
        sys.run_frame();
        sys.poke(0x0040, 0xA5); // a zero-page RAM byte to carry across the snapshot
        sys.run_frame();
        let s1 = postcard::to_allocvec(&sys).expect("encode snapshot");

        sys.run_frame(); // advance past the snapshot point
        let s2 = postcard::to_allocvec(&sys).expect("encode again");
        assert_ne!(s1, s2, "running a frame should change the serialised state");

        let restored: Atari7800State = postcard::from_bytes(&s1).expect("decode snapshot");
        assert_eq!(
            restored.peek(0x0040),
            0xA5,
            "poked RAM byte survives the round-trip"
        );
        let s3 = postcard::to_allocvec(&restored).expect("re-encode restored");
        assert_eq!(
            s1, s3,
            "restore should reproduce the snapshot state exactly"
        );
    }
}

#[cfg(test)]
mod dli_raster_tests;
#[cfg(test)]
mod native_dli_tests;

mod board;
pub use board::{Atari7800Board, Atari7800Core};
