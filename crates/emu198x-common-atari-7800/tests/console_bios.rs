//! Atari's own BIOS, unmodified, with real cartridges.
//!
//! Neither can be shipped, so these tests are `#[ignore]`d. Set
//! `EMU198X_A7800_BIOS` and `EMU198X_A7800_PAL_BIOS` to the two dumps, and
//! `EMU198X_ATARI_7800_CART` to a signed NTSC cartridge. To keep the pictures,
//! set `EMU198X_A7800_PICTURES` to a folder.

use std::collections::HashSet;
use std::path::PathBuf;

use emu198x_common_atari_7800::{Atari7800Region, Atari7800State};

fn supplied(var: &str) -> Vec<u8> {
    let path = std::env::var_os(var).unwrap_or_else(|| panic!("set {var} to a file"));
    std::fs::read(&path).unwrap_or_else(|error| panic!("{var}: {error}"))
}

fn console(region: Atari7800Region, bios: &str, cartridge: Vec<u8>) -> Atari7800State {
    let mut machine = Atari7800State::new(cartridge, region).expect("cartridge");
    machine.power_on_with_bios(supplied(bios)).expect("BIOS");
    machine
}

/// Run to this frame and return its picture.
fn picture(machine: &mut Atari7800State, frame: u64, name: &str) -> Vec<u32> {
    while machine.frame_count() < frame {
        machine.run_native_frame();
    }
    if let Some(dir) = std::env::var_os("EMU198X_A7800_PICTURES") {
        let (width, height) = (machine.framebuffer_width(), machine.framebuffer_height());
        let mut ppm = format!("P6 {width} {height} 255\n").into_bytes();
        for pixel in machine.framebuffer() {
            ppm.extend_from_slice(&pixel.to_be_bytes()[1..]);
        }
        std::fs::write(PathBuf::from(dir).join(format!("{name}.ppm")), ppm).expect("picture");
    }
    machine.framebuffer().to_vec()
}

fn colours(picture: &[u32]) -> usize {
    picture.iter().collect::<HashSet<_>>().len()
}

#[test]
#[ignore = "FIXTURE: needs the NTSC BIOS and a signed cartridge"]
fn the_ntsc_bios_shows_its_logo_and_then_starts_a_signed_cartridge() {
    let cartridge = supplied("EMU198X_ATARI_7800_CART");
    let mut signed = console(
        Atari7800Region::Ntsc,
        "EMU198X_A7800_BIOS",
        cartridge.clone(),
    );
    let mut altered = cartridge;
    // The first byte of the signature itself.
    let signature = altered.len() - 0x80;
    altered[signature] ^= 0x01;
    let mut altered = console(Atari7800Region::Ntsc, "EMU198X_A7800_BIOS", altered);

    // The logo is the BIOS's own, so both consoles show it.
    let logo = picture(&mut signed, 60, "ntsc-logo");
    assert!(colours(&logo) > 8, "{} colours", colours(&logo));
    assert!(logo == picture(&mut altered, 60, "ntsc-altered-logo"));
    assert!(signed.console_rom().expect("BIOS").mapped());

    // The signed game replaces it with a picture of its own.
    let game = picture(&mut signed, 1200, "ntsc-game");
    assert!(colours(&game) > 2, "{} colours", colours(&game));
    assert!(game != logo);
    assert!(!signed.console_rom().expect("BIOS").mapped());
    assert!(!signed.console_rom().expect("BIOS").in_2600_mode());

    // The other fails the BIOS's check: 2600 mode, and no picture here.
    let refused = picture(&mut altered, 1200, "ntsc-refused");
    assert!(altered.console_rom().expect("BIOS").in_2600_mode());
    assert_eq!(colours(&refused), 1);
}

#[test]
#[ignore = "FIXTURE: needs the PAL BIOS"]
fn the_pal_bios_starts_its_built_in_game() {
    let mut machine = console(Atari7800Region::Pal, "EMU198X_A7800_PAL_BIOS", Vec::new());
    let title = picture(&mut machine, 60, "pal-title");
    assert!(colours(&title) > 2, "{} colours", colours(&title));
    let game = picture(&mut machine, 1200, "pal-game");
    assert!(colours(&game) > 2, "{} colours", colours(&game));
    assert!(game != title);
    let bios = machine.console_rom().expect("BIOS");
    assert!(bios.mapped() && bios.maria_enabled() && bios.locked());
}
