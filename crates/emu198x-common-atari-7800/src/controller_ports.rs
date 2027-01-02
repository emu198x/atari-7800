//! What is plugged into the two controller ports, where it is more than a
//! ProLine controller: a light gun or a pair of paddles.
//!
//! The console's own wiring is in its schematics (Atari, C025231-001 revision
//! A, 1984; Atari Japan, C070854 revision 2, 1986). A port's pins 1 to 4 are
//! four `SWCHA` bits, pin 6 is `INPT4` or `INPT5`, and pins 5 and 9 each go
//! through 1.8 k to a 0.068 uF capacitor on one of `INPT0` to `INPT3`.
//!
//! # Light gun
//!
//! The trigger is on the joystick's up line. It reads as up held until it is
//! pulled: "Whenever the light gun is plugged into any port, that port's
//! joystick reading will be 14 instead of 15. Whenever the gun's trigger button
//! is pressed, the joystick reading for that port goes to 15" (M. Ratcliff,
//! "XG-1 Light Gun Finder", *Antic* 7:8, December 1988, p. 31). The light
//! sensor is on the joystick's button line and pulls it low for a moment each
//! time the beam crosses what the gun sees.
//!
//! A game finds the spot by blanking the picture to white and polling that line
//! as the beam comes down. All of Atari's gun games carry the same routine. It
//! takes the first line with a pulse and then follows the pulse's leading edge
//! for eight more, so the gun has to see at least nine lines.
//!
//! I found no measurement of an XG-1. [`SENSE_DELAY`], [`PULSE`] and
//! [`FIELD_LINES`] explain where their figures come from.
//!
//! # Paddles
//!
//! A paddle is a 1 megohm pot that charges its line's capacitor. Setting
//! `VBLANK` bit 7 empties all four and holds them there; clearing it lets them
//! charge, and `INPT0` to `INPT3` each read high once full (Atari, *Stella
//! Programmer's Guide*, 1979, sections 12.1 and 12.2). A joystick leaves the
//! capacitors nothing to charge from, so those lines then show only the
//! ProLine controller's buttons. The paddles' own buttons are the joystick's
//! right line, for the first of the pair, and its left line.

use serde::{Deserialize, Serialize};

use crate::{Maria, MariaRegion};

/// What a controller port holds.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum PortDevice {
    /// A ProLine controller, or nothing.
    #[default]
    Controller,
    /// An XG-1 light gun.
    LightGun,
    /// A pair of paddles.
    Paddles,
}

/// The scan line MARIA draws on its first picture row, and the column of its
/// first picture pixel, counting pairs of oscillator periods from the start of
/// a line. The chip crate keeps both private, and a test checks them.
const FIRST_LINE: u32 = 16;
const FIRST_COLUMN: u32 = 93;

/// From the beam lighting a spot to the sensor's line going low, in native
/// oscillator periods: 7.8 us.
///
/// This comes from where Atari's games put their shots. Each turns the time of
/// the pulse into a column with its own correction. With this delay *Sentinel*
/// and *Crossbow* mark a shot 8 framebuffer pixels right of the aim, *Barnyard
/// Blaster* 2 to its left and *Meltdown* 15 to its left.
const SENSE_DELAY: u64 = 112;

/// How long the sensor's line stays low after the last light it sees, in native
/// oscillator periods: 8.9 us. Atari's CX-75 light pen gives a pulse of about 32 to
/// 35 colour clocks (A. Lee, *Altirra Hardware Reference Manual*, the chapter on
/// the light pen), and the XG-1 is assumed to be like it.
const PULSE: u64 = 128;

/// How far above and below the aim the gun sees, in lines.
///
/// The games take the first line they get a pulse on, which is the top of what
/// the gun sees, and mark the shot lower to allow for it. The allowance is 15
/// to 18 lines in the NTSC *Barnyard Blaster*, *Crossbow* and *Meltdown*, and
/// 23 to 27 in the PAL *Barnyard Blaster* and *Sentinel*. It is 2 in the NTSC
/// *Sentinel* prototype.
const FIELD_LINES: u32 = 16;

/// How far to the left and right of the aim the gun sees, in framebuffer
/// pixels. The real field is round. A straight edge keeps the games' own search
/// for it exact.
const FIELD_COLUMNS: u32 = 3;

/// The dimmest light that sets the sensor off, as luma out of 255. The games'
/// flash is close to white.
const MIN_LUMA: u32 = 85;

/// A paddle line's charging time at zero resistance, and for each further
/// kilohm, both in units of 10 picoseconds. The TIA crate times the 2600's
/// paddles with these figures.
const CHARGE_BASE: u64 = 6_034_284;
const CHARGE_PER_KOHM: u64 = 4_532_214;
const COLOUR_CLOCK_HZ: u64 = 3_579_545;
/// A pot in the middle of its turn.
const CENTRED: u8 = 0x80;

/// Colour clocks until a paddle line reads high, for a pot at `position`: 0 is
/// fully clockwise and quickest.
fn charge_time(position: u8) -> u64 {
    let time = CHARGE_BASE + u64::from(position) * 4 * CHARGE_PER_KOHM;
    time * COLOUR_CLOCK_HZ / 100_000_000_000
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
struct LightGun {
    /// The framebuffer pixel it points at, or `None` off the picture.
    aim: Option<(u16, u16)>,
    /// When the sensor's line next goes low, and then high again, in native
    /// oscillator periods.
    low_from: u64,
    low_until: u64,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
enum Port {
    #[default]
    Controller,
    LightGun(LightGun),
    Paddles([u8; 2]),
}

/// Both controller ports: what they hold, and the capacitors that time paddles.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ControllerPorts {
    ports: [Port; 2],
    /// When the four capacitors were last let go, in native oscillator
    /// periods, or `None` while `VBLANK` bit 7 holds them empty.
    charging_since: Option<u64>,
    /// When MARIA last started a line, if a gun was there to see it.
    line_started: Option<u64>,
}

impl Default for ControllerPorts {
    fn default() -> Self {
        Self {
            ports: [Port::Controller; 2],
            charging_since: Some(0),
            line_started: None,
        }
    }
}

/// Port 1 is the left socket and 2 the right.
fn index(port: u8) -> Option<usize> {
    matches!(port, 1 | 2).then(|| usize::from(port - 1))
}

impl ControllerPorts {
    /// The same devices, turned and aimed as they are, on a console that has
    /// just been switched on.
    pub(crate) fn cold_boot(&self) -> Self {
        let mut fresh = Self {
            ports: self.ports,
            ..Self::default()
        };
        for port in &mut fresh.ports {
            if let Port::LightGun(gun) = port {
                *gun = LightGun {
                    aim: gun.aim,
                    ..LightGun::default()
                };
            }
        }
        fresh
    }

    pub(crate) fn fit(&mut self, port: u8, device: PortDevice) {
        if let Some(index) = index(port) {
            self.ports[index] = match device {
                PortDevice::Controller => Port::Controller,
                PortDevice::LightGun => Port::LightGun(LightGun::default()),
                PortDevice::Paddles => Port::Paddles([CENTRED; 2]),
            };
        }
    }

    pub(crate) fn device(&self, port: u8) -> Option<PortDevice> {
        Some(match self.ports[index(port)?] {
            Port::Controller => PortDevice::Controller,
            Port::LightGun(_) => PortDevice::LightGun,
            Port::Paddles(_) => PortDevice::Paddles,
        })
    }

    pub(crate) fn turn_paddle(&mut self, port: u8, second: bool, position: u8) {
        if let Some(index) = index(port)
            && let Port::Paddles(positions) = &mut self.ports[index]
        {
            positions[usize::from(second)] = position;
        }
    }

    pub(crate) fn aim(&mut self, port: u8, at: Option<(u16, u16)>) {
        if let Some(index) = index(port)
            && let Port::LightGun(gun) = &mut self.ports[index]
        {
            gun.aim = at;
        }
    }

    /// A write to the TIA's `VBLANK`, which is `INPTCTRL`'s address too.
    pub(crate) fn write_vblank(&mut self, value: u8, now: u64) {
        self.charging_since = if value & 0x80 != 0 {
            None
        } else {
            self.charging_since.or(Some(now))
        };
    }

    pub(crate) fn has_light_gun(&self) -> bool {
        self.ports
            .iter()
            .any(|port| matches!(port, Port::LightGun(_)))
    }

    /// The framebuffer pixel MARIA draws in this oscillator period, if any.
    fn beam(&self, now: u64, maria: &Maria, region: MariaRegion) -> Option<(u32, u32)> {
        let period = now.checked_sub(self.line_started? + 1)?;
        if !period.is_multiple_of(2) {
            return None;
        }
        let column = u32::try_from(period / 2).ok()?;
        let x = (column + region.border_left()).checked_sub(FIRST_COLUMN)?;
        // A PAL border's top rows belong to the last lines of the field before.
        let lines = u32::from(region.lines_per_frame());
        let y = (u32::from(maria.scan_line()) + lines + region.border_top() - FIRST_LINE) % lines;
        let (width, height) = (maria.framebuffer_width(), maria.framebuffer_height());
        (x < width && y < height).then_some((x, y))
    }

    /// Let the guns see the pixel MARIA has just drawn. `new_line` says whether
    /// this oscillator period started a line.
    pub(crate) fn watch_beam(
        &mut self,
        now: u64,
        new_line: bool,
        maria: &Maria,
        region: MariaRegion,
    ) {
        if new_line {
            self.line_started = Some(now);
            return;
        }
        let Some((x, y)) = self.beam(now, maria, region) else {
            return;
        };
        let pixel = maria.framebuffer()[(y * maria.framebuffer_width() + x) as usize];
        if luma(pixel) < MIN_LUMA {
            return;
        }
        for port in &mut self.ports {
            let Port::LightGun(gun) = port else { continue };
            let Some((aim_x, aim_y)) = gun.aim else {
                continue;
            };
            if y.abs_diff(u32::from(aim_y)) > FIELD_LINES
                || x.abs_diff(u32::from(aim_x)) > FIELD_COLUMNS
            {
                continue;
            }
            let from = now + SENSE_DELAY;
            if from > gun.low_until {
                gun.low_from = from;
            }
            gun.low_until = from + PULSE;
        }
    }

    /// What a TIA input register reads, or `None` if the port behind it holds a
    /// ProLine controller.
    pub(crate) fn read(&self, register: u8, now: u64) -> Option<u8> {
        let register = register & 0x0F;
        let index = match register {
            0x08 | 0x09 | 0x0C => 0,
            0x0A | 0x0B | 0x0D => 1,
            _ => return None,
        };
        let high = match self.ports[index] {
            Port::Controller => return None,
            // Nothing in the gun charges the paddle lines.
            Port::LightGun(gun) => {
                register >= 0x0C && !(gun.low_from..gun.low_until).contains(&now)
            }
            // Nothing in a paddle touches the joystick's button line.
            Port::Paddles(_) if register >= 0x0C => true,
            Port::Paddles(positions) => self.charging_since.is_some_and(|since| {
                now / 4 - since / 4 >= charge_time(positions[usize::from(register & 1)])
            }),
        };
        Some(if high { 0x80 } else { 0 })
    }
}

/// Rec. 601 luma of an ARGB pixel.
const fn luma(pixel: u32) -> u32 {
    ((pixel >> 16 & 0xFF) * 299 + (pixel >> 8 & 0xFF) * 587 + (pixel & 0xFF) * 114) / 1000
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Atari7800Region, Atari7800State, Controller};
    use emu198x_atari_tia::{Tia, TiaRegion};

    const REGIONS: [Atari7800Region; 2] = [Atari7800Region::Ntsc, Atari7800Region::Pal];
    const BACKGRND: u16 = 0x20;
    const CTRL: u16 = 0x3C;
    const SWCHA: u16 = 0x280;
    const WHITE: u8 = 0x0E;

    /// A console whose program does nothing but loop.
    fn console(region: Atari7800Region) -> Atari7800State {
        let mut rom = vec![0xEA; 0x4000];
        rom[..3].copy_from_slice(&[0x4C, 0x00, 0xC0]);
        for vector in [0x3FFA, 0x3FFC, 0x3FFE] {
            rom[vector..vector + 2].copy_from_slice(&[0x00, 0xC0]);
        }
        Atari7800State::new(rom, region).expect("cartridge")
    }

    /// The oscillator periods in the next frame at which `register` goes low,
    /// and how long it stays there.
    fn pulses(console: &mut Atari7800State, register: u8) -> Vec<(u64, u64)> {
        let mut pulses: Vec<(u64, u64)> = Vec::new();
        let frame = console.frame_count();
        let mut low = false;
        while console.frame_count() == frame {
            console.tick_master_clock();
            let now_low = console.read_tia(register) == 0;
            if now_low && !low {
                pulses.push((console.master_clock(), 0));
            }
            if let Some(pulse) = pulses.last_mut().filter(|_| now_low) {
                pulse.1 += 1;
            }
            low = now_low;
        }
        pulses
    }

    #[test]
    fn the_beam_is_where_maria_changes_the_framebuffer() {
        for region in REGIONS {
            let mut console = console(region);
            console.set_port_device(1, PortDevice::LightGun);
            console.poke(CTRL, 0x08); // Carry the background into the side border.
            console.run_native_frame();
            let (width, height) = (console.framebuffer_width(), console.framebuffer_height());
            let mut seen = Vec::new();
            let mut colour = 0;
            for _ in 0..console.clocks_per_frame {
                // Every pixel drawn differs from the one there.
                let next = console.master_clock + 1;
                let at = console
                    .ports
                    .beam(next, &console.maria, region.maria_region());
                if let Some((x, y)) = at {
                    let old = console.framebuffer()[(y * width + x) as usize];
                    colour = if luma(old) > 128 { 0 } else { WHITE };
                    console.maria.write(0, colour);
                }
                let before = at.map(|(x, y)| console.framebuffer()[(y * width + x) as usize]);
                console.tick_master_clock();
                if let (Some((x, y)), Some(before)) = (at, before) {
                    let after = console.framebuffer()[(y * width + x) as usize];
                    assert_ne!(after, before, "{region:?} ({x}, {y}) in {colour}");
                    seen.push((x, y));
                }
            }
            seen.sort_unstable();
            seen.dedup();
            assert_eq!(seen.len() as u32, width * height, "{region:?}");
        }
    }

    #[test]
    fn a_gun_pulls_its_button_line_low_as_the_beam_passes_its_aim() {
        for region in REGIONS {
            for (port, register) in [(1, 0x0C), (2, 0x0D)] {
                let mut console = console(region);
                console.set_port_device(port, PortDevice::LightGun);
                console.poke(BACKGRND, WHITE);
                console.run_native_frame();
                assert!(pulses(&mut console, register).is_empty(), "aimed nowhere");

                console.set_light_gun_aim(port, Some((150, 100)));
                let first = pulses(&mut console, register);
                assert_eq!(first.len() as u32, 2 * FIELD_LINES + 1, "{region:?}");
                for (line, &(start, length)) in first.iter().enumerate() {
                    assert_eq!(start, first[0].0 + 908 * line as u64);
                    assert_eq!(length, PULSE + 4 * u64::from(FIELD_COLUMNS));
                }

                // 20 lines down and 10 pixels along, a frame later.
                console.set_light_gun_aim(port, Some((160, 120)));
                let second = pulses(&mut console, register);
                let moved = second[0].0 - first[0].0 - console.clocks_per_frame;
                assert_eq!(moved, 20 * 908 + 10 * 2, "{region:?}");

                console.poke(BACKGRND, 0);
                console.run_native_frame();
                assert!(pulses(&mut console, register).is_empty(), "a black screen");
            }
        }
    }

    #[test]
    fn a_pulse_follows_the_light_by_the_sensors_delay() {
        let mut console = console(Atari7800Region::Ntsc);
        console.set_port_device(1, PortDevice::LightGun);
        console.poke(BACKGRND, WHITE);
        console.run_native_frame();
        console.set_light_gun_aim(1, Some((150, 100)));
        let mut lit = None;
        let give_up = console.frame_count() + 2;
        while console.read_tia(0x0C) != 0 {
            assert!(console.frame_count() < give_up, "no pulse");
            console.tick_master_clock();
            let edge = (150 - FIELD_COLUMNS, 100 - FIELD_LINES);
            if console
                .ports
                .beam(console.master_clock, &console.maria, MariaRegion::Ntsc)
                == Some(edge)
            {
                lit = Some(console.master_clock);
            }
        }
        assert_eq!(console.master_clock - lit.expect("lit"), SENSE_DELAY);
    }

    #[test]
    fn a_guns_trigger_lets_its_up_line_go() {
        let mut console = console(Atari7800Region::Ntsc);
        console.set_port_device(1, PortDevice::LightGun);
        let trigger = Controller {
            button_1: true,
            ..Controller::default()
        };
        // Left port, then right: 14 at rest and 15 with the trigger pulled.
        assert_eq!(console.mem_read(SWCHA), 0xEF);
        console.set_controller(1, trigger);
        assert_eq!(console.mem_read(SWCHA), 0xFF);
        console.set_port_device(2, PortDevice::LightGun);
        assert_eq!(console.mem_read(SWCHA), 0xFE);
        console.set_controller(2, trigger);
        assert_eq!(console.mem_read(SWCHA), 0xFF);
        // The trigger is not on the button lines.
        assert_eq!([8, 9, 12].map(|n| console.read_tia(n)), [0, 0, 0x80]);

        console.set_port_device(1, PortDevice::Controller);
        console.set_port_device(2, PortDevice::Controller);
        assert_eq!(console.mem_read(SWCHA), 0xFF);
    }

    #[test]
    fn paddles_charge_as_the_2600s_do() {
        for position in 0..=255 {
            let mut tia = Tia::new(TiaRegion::Ntsc);
            let mut ports = ControllerPorts::default();
            for port in [1, 2] {
                ports.fit(port, PortDevice::Paddles);
            }
            // Each line in turn, with the other three at the quick end.
            let line = position % 4;
            for n in 0..4 {
                let at = if n == line { position } else { 0 };
                tia.set_paddle(n, at);
                ports.turn_paddle(n / 2 + 1, n % 2 == 1, at);
            }
            tia.write(0x01, 0x80);
            ports.write_vblank(0x80, 0);
            tia.tick();
            assert_eq!(ports.read(0x08 + line, 4_000_000), Some(0), "held empty");
            tia.write(0x01, 0);
            ports.write_vblank(0, 4_000_000);
            for clock in 1..=charge_time(position) + 2 {
                tia.tick();
                let now = 4_000_000 + clock * 4;
                for n in 0x08..0x0C {
                    let expected = tia.read(n) & 0x80;
                    assert_eq!(ports.read(n, now), Some(expected), "{position} at {clock}");
                }
                // Writing the register again without bit 7 changes nothing.
                ports.write_vblank(0x02, now);
            }
        }
    }

    #[test]
    fn a_joystick_never_charges_the_paddle_lines() {
        let mut console = console(Atari7800Region::Ntsc);
        console.poke(0x01, 0x80);
        console.poke(0x01, 0x00);
        for _ in 0..4 {
            console.run_native_frame();
            assert_eq!([8, 9, 10, 11].map(|n| console.read_tia(n)), [0; 4]);
        }
        // The same wait with paddles in port 1, turned to their quick end.
        console.set_port_device(1, PortDevice::Paddles);
        console.set_paddle(1, false, 0);
        console.set_paddle(1, true, 0);
        assert_eq!(
            [8, 9, 10, 11].map(|n| console.read_tia(n)),
            [0x80, 0x80, 0, 0]
        );
    }

    #[test]
    fn paddles_have_only_their_two_buttons() {
        let mut console = console(Atari7800Region::Ntsc);
        console.set_port_device(2, PortDevice::Paddles);
        let everything = Controller {
            up: true,
            down: true,
            left: true,
            right: true,
            button_1: true,
            button_2: true,
        };
        console.set_controller(2, everything);
        assert_eq!(console.mem_read(SWCHA), 0xF3);
        assert_eq!(console.read_tia(0x0D), 0x80);
    }

    #[test]
    fn devices_outlast_a_cold_boot_with_nothing_held() {
        let mut console = console(Atari7800Region::Ntsc);
        console.set_port_device(1, PortDevice::LightGun);
        console.set_light_gun_aim(1, Some((150, 100)));
        console.set_port_device(2, PortDevice::Paddles);
        console.set_paddle(2, true, 7);
        console.poke(BACKGRND, WHITE);
        console.run_native_frame();
        let held = Controller {
            button_1: true,
            left: true,
            ..Controller::default()
        };
        console.set_controller(1, held);
        console.set_controller(2, held);
        console.poke(0x01, 0x80);
        for region in REGIONS {
            let booted = console.cold_boot(region);
            assert_eq!(booted.riot.input_a, 0xEF);
            assert_eq!(
                *booted.controller_ports(),
                ControllerPorts {
                    ports: [
                        Port::LightGun(LightGun {
                            aim: Some((150, 100)),
                            ..LightGun::default()
                        }),
                        Port::Paddles([CENTRED, 7]),
                    ],
                    ..ControllerPorts::default()
                }
            );
        }
    }

    #[test]
    fn there_is_no_port_3() {
        let mut console = console(Atari7800Region::Ntsc);
        console.set_port_device(3, PortDevice::LightGun);
        console.set_port_device(0, PortDevice::Paddles);
        assert_eq!([0, 3].map(|port| console.port_device(port)), [None; 2]);
        assert_eq!(*console.controller_ports(), ControllerPorts::default());
    }
}
