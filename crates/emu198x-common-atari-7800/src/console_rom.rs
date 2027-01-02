//! The console's own ROM and the latch that maps it: `INPTCTRL`.
//!
//! Both boards use the same circuit (Atari, *Schematic Diagram 7800*,
//! C025231-001 revision A, 1984; Atari Japan, *Schematic Diagram 7800 PAL*,
//! C070854 revision 2, 1986). U11, a 74LS174, holds six bits:
//!
//! | Flip-flop | Input | Output |
//! |---|---|---|
//! | 1 | D0 | lock: holds off the latch's own clock |
//! | 2 | D1 | MARIA's `MEN` pin |
//! | 3 | D3 | pulls up the TIA's video outputs |
//! | 4 | D2 | `EXT`: the cartridge instead of the console's ROM |
//! | 6, 5 | high, then 6 | connects `HALT` to the CPU after two clocks |
//!
//! Its clock is any CPU write that selects the TIA, so until the lock is set a
//! write to any TIA register changes the mapping, not only one to `$01`. Its
//! clear is the reset that also resets the CPU and the 6532, so power-on
//! starts with everything off: the console's ROM in place and MARIA disabled.
//!
//! The ROM, U7, is selected by `EXT` low and A15 high, which is
//! `$8000-$FFFF`. A 4 KB part has no A12-A14 and repeats eight times; a 16 KB
//! one repeats twice. `EXT` low also holds the cartridge connector's A12, A14
//! and A15 low, so a cartridge can't answer above `$3FFF`.

use serde::{Deserialize, Serialize};

const LOCK: u8 = 0x01;
const MARIA: u8 = 0x02;
const CARTRIDGE: u8 = 0x04;

/// The console's ROM, usually called its BIOS, with the state of the latch.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ConsoleRom {
    rom: Vec<u8>,
    /// D0-D3 of the last write the latch took.
    latch: u8,
    /// Writes the latch has taken, counting no further than two.
    clocks: u8,
    /// Oscillator periods since MARIA was disabled or the last field ended.
    pub(crate) idle_ticks: u64,
}

impl ConsoleRom {
    /// Fit a ROM dump, as it is at power-on.
    ///
    /// # Errors
    ///
    /// The dump is not 4 KB or 16 KB, the two sizes Atari fitted.
    pub fn new(rom: Vec<u8>) -> Result<Self, String> {
        let console = Self {
            rom,
            latch: 0,
            clocks: 0,
            idle_ticks: 0,
        };
        console.validate()?;
        Ok(console)
    }

    pub(crate) fn validate(&self) -> Result<(), String> {
        if matches!(self.rom.len(), 0x1000 | 0x4000) {
            Ok(())
        } else {
            Err(format!(
                "an Atari 7800 BIOS is 4096 or 16384 bytes, got {}",
                self.rom.len()
            ))
        }
    }

    pub(crate) fn cold_boot(&self) -> Self {
        Self {
            rom: self.rom.clone(),
            latch: 0,
            clocks: 0,
            idle_ticks: 0,
        }
    }

    /// The dump itself.
    #[must_use]
    pub fn bytes(&self) -> &[u8] {
        &self.rom
    }

    /// Whether the ROM is at `$8000-$FFFF`, instead of the cartridge.
    #[must_use]
    pub const fn mapped(&self) -> bool {
        self.latch & CARTRIDGE == 0
    }

    /// Whether MARIA is enabled. Disabled, it makes no picture and decodes
    /// the Atari 2600's memory map.
    #[must_use]
    pub const fn maria_enabled(&self) -> bool {
        self.latch & MARIA != 0
    }

    /// Whether the mapping is fixed until the console is next switched on.
    #[must_use]
    pub const fn locked(&self) -> bool {
        self.latch & LOCK != 0
    }

    /// Whether the console has settled in 2600 mode, which it does for a 2600
    /// cartridge, one that fails the signature check, and an empty slot.
    #[must_use]
    pub const fn in_2600_mode(&self) -> bool {
        self.locked() && !self.maria_enabled()
    }

    /// Whether memory reads as it does on a machine with no BIOS.
    pub(crate) const fn stands_aside(&self) -> bool {
        self.latch & (MARIA | CARTRIDGE) == MARIA | CARTRIDGE
    }

    pub(crate) const fn halt_connected(&self) -> bool {
        self.clocks >= 2
    }

    pub(crate) fn read(&self, addr: u16) -> u8 {
        // Both sizes are powers of two, so this is the missing address lines.
        self.rom[usize::from(addr) & (self.rom.len() - 1)]
    }

    /// A CPU write with the TIA selected.
    pub(crate) fn clock_latch(&mut self, value: u8) {
        if !self.locked() {
            self.latch = value & 0x0F;
            self.clocks = (self.clocks + 1).min(2);
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::{Atari7800Region, Atari7800State};

    /// A cartridge whose bytes are all `$C0`, in a console with this BIOS.
    fn console(bios: Vec<u8>) -> Atari7800State {
        let mut machine =
            Atari7800State::new(vec![0xC0; 0x8000], Atari7800Region::Ntsc).expect("cartridge");
        machine.power_on_with_bios(bios).expect("BIOS");
        machine
    }

    /// A BIOS whose 256-byte pages hold their own number, so none reads `$C0`.
    fn numbered(size: usize) -> Vec<u8> {
        (0..size).map(|index| (index >> 8) as u8).collect()
    }

    /// A 4 KB BIOS that runs this code from `$F000`.
    fn program(code: &[u8]) -> Vec<u8> {
        let mut bios = vec![0xEA; 0x1000];
        bios[..code.len()].copy_from_slice(code);
        bios[0xFFC..0xFFE].copy_from_slice(&[0x00, 0xF0]);
        bios
    }

    #[test]
    fn the_bios_covers_the_top_half_and_repeats() {
        for size in [0x1000, 0x4000] {
            let mut machine = console(numbered(size));
            for maria in [0x00, 0x02] {
                machine.mem_write(0x0001, maria);
                // With MARIA off, A12 low selects the TIA and RIOT instead.
                let windows = (0x8000..=0xFFFF_u32)
                    .step_by(0x100)
                    .filter(|addr| maria != 0 || addr & 0x1000 != 0);
                for addr in windows {
                    let expected = ((addr as usize & (size - 1)) >> 8) as u8;
                    assert_eq!(machine.mem_read(addr as u16), expected, "{addr:04x}");
                    assert_eq!(machine.peek(addr as u16), expected, "{addr:04x}");
                }
                // The cartridge is cut off below it too.
                assert_eq!(machine.mem_read(0x5000), 0xFF);
            }
        }
    }

    #[test]
    fn inptctrl_maps_the_cartridge_and_then_locks() {
        let mut machine = console(numbered(0x1000));
        let rom = machine.console_rom().expect("BIOS");
        assert!(rom.mapped() && !rom.maria_enabled() && !rom.locked());

        machine.mem_write(0x0001, 0x06);
        assert_eq!(machine.mem_read(0x8000), 0xC0);
        machine.mem_write(0x0001, 0x02);
        assert_eq!(machine.mem_read(0xFF00), 0x0F);
        // D4-D7 are not connected.
        machine.mem_write(0x0001, 0xF6);
        assert_eq!(machine.mem_read(0x8000), 0xC0);

        machine.mem_write(0x0001, 0x07);
        machine.mem_write(0x0001, 0x00);
        let rom = machine.console_rom().expect("BIOS");
        assert!(!rom.mapped() && rom.maria_enabled() && rom.locked());
        assert!(!rom.in_2600_mode());

        // Only switching the console off and on releases it.
        let machine = machine.cold_boot(Atari7800Region::Ntsc);
        let rom = machine.console_rom().expect("BIOS");
        assert!(rom.mapped() && !rom.maria_enabled() && !rom.locked());
    }

    /// U11's clock is the TIA's select line, not an address decode of its own.
    #[test]
    fn any_tia_write_reaches_the_latch_and_no_other_does() {
        for addr in [0x0000, 0x001F, 0x0115, 0x0201, 0x0301] {
            let mut machine = console(numbered(0x1000));
            machine.mem_write(0x0001, 0x02);
            machine.mem_write(addr, 0x06);
            assert!(!machine.console_rom().expect("BIOS").mapped(), "{addr:04x}");
        }
        for addr in [0x0021, 0x0041, 0x0281, 0x0481, 0x1801, 0x2201, 0x8001] {
            let mut machine = console(numbered(0x1000));
            machine.mem_write(0x0001, 0x02);
            machine.mem_write(addr, 0x06);
            assert!(machine.console_rom().expect("BIOS").mapped(), "{addr:04x}");
        }
        // In the 2600's map the TIA is wherever A12 and A7 are low.
        for (addr, reaches) in [(0x0021, true), (0xE07F, true), (0x0081, false)] {
            let mut machine = console(numbered(0x1000));
            machine.mem_write(addr, 0x06);
            let rom = machine.console_rom().expect("BIOS");
            assert_eq!(rom.maria_enabled(), reaches, "{addr:04x}");
        }
    }

    #[test]
    fn the_2600_map_has_the_riot_ram_and_not_the_consoles() {
        let mut machine = console(numbered(0x1000));
        machine.mem_write(0x0080, 0x5A);
        for addr in [0x0080, 0x0180, 0x0480, 0x2080] {
            assert_eq!(machine.mem_read(addr), 0x5A, "{addr:04x}");
            assert_eq!(machine.peek(addr), 0x5A, "{addr:04x}");
        }
        machine.mem_write(0x0001, 0x02);
        assert_eq!(machine.mem_read(0x0080), 0);
        assert_eq!(machine.mem_read(0x0480), 0x5A);
    }

    #[test]
    fn a_console_without_a_bios_ignores_inptctrl() {
        let mut machine =
            Atari7800State::new(vec![0xC0; 0x8000], Atari7800Region::Ntsc).expect("cartridge");
        machine.mem_write(0x0001, 0x00);
        assert!(machine.console_rom().is_none());
        assert_eq!(machine.mem_read(0x8000), 0xC0);
        machine.mem_write(0x1800, 0x5A);
        assert_eq!(machine.mem_read(0x1800), 0x5A);
    }

    /// The BIOS starts from its own vector, turns MARIA on and hands over to
    /// the cartridge from RAM, as it must: it is about to unmap itself.
    #[test]
    fn a_bios_hands_over_to_the_cartridge() {
        let mut cartridge = vec![0xEA; 0x8000];
        cartridge[..3].copy_from_slice(&[0x4C, 0x00, 0x80]); // JMP $8000
        cartridge[0x7FFC..0x7FFE].copy_from_slice(&[0x00, 0x80]);
        let mut machine = Atari7800State::new(cartridge, Atari7800Region::Ntsc).expect("cartridge");
        machine
            .power_on_with_bios(program(&[
                0xA9, 0x02, 0x85, 0x01, // LDA #$02, STA INPTCTRL
                0xA2, 0x06, // LDX #6
                0xBD, 0x12, 0xF0, 0x9D, 0x00, 0x18, // copy $F012 to $1800
                0xCA, 0x10, 0xF7, // DEX, BPL
                0x4C, 0x00, 0x18, // JMP $1800
                0xA9, 0x07, 0x85, 0x01, // LDA #$07, STA INPTCTRL
                0x6C, 0xFC, 0xFF, // JMP ($FFFC)
            ]))
            .expect("BIOS");
        for _ in 0..200 {
            machine.step_instruction();
        }
        assert!(matches!(machine.cpu().regs.pc, 0x8000..=0x8002));
        let rom = machine.console_rom().expect("BIOS");
        assert!(rom.locked() && rom.maria_enabled() && !rom.mapped());
    }

    /// With MARIA off a host still gets frames: black ones, of full length.
    #[test]
    fn frames_continue_in_2600_mode() {
        for region in [Atari7800Region::Ntsc, Atari7800Region::Pal] {
            let mut machine = Atari7800State::new(vec![0xC0; 0x8000], region).expect("cartridge");
            machine
                .power_on_with_bios(program(&[0x4C, 0x00, 0xF0])) // JMP $F000
                .expect("BIOS");
            machine.mem_write(0x0001, 0x02);
            machine.poke(0x0020, 0x0F); // A white background.
            machine.run_native_frame();
            machine.run_native_frame();
            let black = Atari7800State::new(Vec::new(), region).expect("empty slot");
            assert!(machine.framebuffer() != black.framebuffer());

            machine.mem_write(0x0001, 0x01);
            assert!(machine.console_rom().expect("BIOS").in_2600_mode());
            assert!(machine.framebuffer() == black.framebuffer());
            for _ in 0..3 {
                let (ticks, _) = machine.run_native_frame();
                assert_eq!(ticks, region.frame_ticks());
            }
        }
    }

    /// The CPU stays at 1.19 MHz, twelve oscillator periods a cycle, even
    /// where MARIA would run it faster.
    #[test]
    fn the_cpu_is_slow_while_maria_is_off() {
        let mut machine = console(program(&[0xEA, 0x4C, 0x00, 0xF0])); // NOP, JMP
        for _ in 0..8 {
            machine.step_instruction();
        }
        let pair = machine.step_instruction() + machine.step_instruction();
        assert_eq!(pair, (2 + 3) * 12);
    }

    /// Two latch flip-flops hold `HALT` off until the second TIA write.
    #[test]
    fn maria_cannot_stop_the_cpu_before_the_second_write() {
        for (writes, stops) in [(1, false), (2, true)] {
            let mut machine = console(program(&[0x4C, 0x00, 0xF0])); // JMP $F000
            for _ in 0..writes {
                machine.mem_write(0x0001, 0x02);
            }
            machine.poke(0x003C, 0x40); // CTRL: DMA on
            // Only the first request counts: past it, an unstopped CPU reads
            // what MARIA puts on the bus and goes astray.
            while !machine.maria.halt {
                machine.tick_master_clock();
            }
            let asked = machine.master_clock;
            while !machine.cpu_halted && machine.master_clock < asked + 24 {
                machine.tick_master_clock();
            }
            let stopped = machine.cpu_halted;
            assert_eq!(stopped, stops, "{writes} writes");
        }
    }

    #[test]
    fn a_bios_of_any_other_size_is_refused() {
        let mut machine = console(numbered(0x1000));
        machine.mem_write(0x0001, 0x06);
        for size in [0, 0x0800, 0x2000, 0x8000] {
            assert!(machine.power_on_with_bios(vec![0; size]).is_err());
        }
        assert_eq!(machine.mem_read(0x8000), 0xC0);
    }

    #[test]
    fn a_bios_stays_with_its_console() {
        let machine = console(numbered(0x1000));
        let same = machine.cold_boot(Atari7800Region::Ntsc);
        assert_eq!(same.console_rom(), machine.console_rom());
        let other = machine.cold_boot(Atari7800Region::Pal);
        assert!(other.console_rom().is_none());
    }

    #[test]
    fn an_empty_slot_is_not_a_cartridge() {
        let slot = Atari7800State::new(Vec::new(), Atari7800Region::Ntsc).expect("empty slot");
        assert!(!slot.has_cartridge());
        assert!(console(numbered(0x1000)).has_cartridge());
    }
}
