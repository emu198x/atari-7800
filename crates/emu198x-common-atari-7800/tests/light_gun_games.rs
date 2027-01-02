//! Where *Barnyard Blaster* (Atari, 1988) thinks a light gun is pointing.
//!
//! The game times the sensor's pulse itself and leaves the column of the shot,
//! in pairs of framebuffer pixels from the left of the picture, and its line in
//! zero page. It draws the bullet hole there.

use emu198x_common_atari_7800::{Atari7800Region, Atari7800State, Controller, PortDevice};

const SHOT_COLUMN: u16 = 0x68;
const SHOT_LINE: u16 = 0x6A;
/// The picture's left edge in the framebuffer, and the line of the middle of a
/// bullet hole whose shot is at line 0.
const LEFT: i32 = 27;
const HOLE_LINE: i32 = 23;

fn run(console: &mut Atari7800State, frames: u32) {
    for _ in 0..frames {
        console.run_native_frame();
    }
}

fn shoot(console: &mut Atari7800State, x: u16, y: u16) -> (i32, i32) {
    console.set_light_gun_aim(1, Some((x, y)));
    run(console, 20);
    let pulled = Controller {
        button_1: true,
        ..Controller::default()
    };
    console.set_controller(1, pulled);
    run(console, 6);
    console.set_controller(1, Controller::default());
    run(console, 10);
    (
        LEFT + 2 * i32::from(console.peek(SHOT_COLUMN)),
        HOLE_LINE + i32::from(console.peek(SHOT_LINE)),
    )
}

#[test]
#[ignore = "FIXTURE: needs the NTSC Barnyard Blaster as an A78 file"]
fn barnyard_blaster_finds_the_spot_the_gun_points_at() {
    let path = std::env::var("EMU198X_BARNYARD_BLASTER").expect("set EMU198X_BARNYARD_BLASTER");
    let rom = std::fs::read(path).expect("read cart");
    let mut console = Atari7800State::new(rom, Atari7800Region::Ntsc).expect("cartridge");
    console.set_port_device(1, PortDevice::LightGun);
    run(&mut console, 600);
    for x in [60, 120, 187, 250, 300] {
        for y in [60, 100, 150, 200] {
            let (shot_x, shot_y) = shoot(&mut console, x, y);
            assert!(
                shot_x.abs_diff(i32::from(x)) <= 16 && shot_y.abs_diff(i32::from(y)) <= 4,
                "a shot at ({x}, {y}) landed at ({shot_x}, {shot_y})"
            );
        }
    }
}
