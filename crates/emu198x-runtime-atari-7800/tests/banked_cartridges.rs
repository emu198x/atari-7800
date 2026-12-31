//! Cartridges on the Absolute and Activision boards, run on both consoles.
//!
//! Every 8 KB block of a test ROM holds its own number. A short program at
//! `$E000` switches banks and copies what it reads at each window to RAM.

use emu198x_runtime_atari_7800::{Atari7800Runtime, Model};
use emu198x_shell::{FamilyRuntime, FirmwareSet, MachineCore, ResetKind};

/// An A78 image whose program and vectors sit in the 8 KB block that the board
/// puts at `$E000`.
fn a78(cart_type: u16, len: usize, top_block: usize, program: &[u8]) -> Vec<u8> {
    let mut rom: Vec<u8> = (0..len).map(|offset| (offset >> 13) as u8).collect();
    let top = top_block * 0x2000;
    rom[top..top + program.len()].copy_from_slice(program);
    for vector in [0x1FFA, 0x1FFC, 0x1FFE] {
        rom[top + vector..top + vector + 2].copy_from_slice(&[0x00, 0xE0]);
    }
    let mut image = vec![0; 128];
    image[0] = 3;
    image[1..10].copy_from_slice(b"ATARI7800");
    image[49..53].copy_from_slice(&(len as u32).to_be_bytes());
    image[53..55].copy_from_slice(&cart_type.to_be_bytes());
    image.extend(rom);
    image
}

fn activision() -> Vec<u8> {
    let program = [
        0xAD, 0x00, 0xA0, 0x8D, 0x13, 0x18, // LDA $A000 : STA $1813, before any switch
        0xA2, 0x07, // LDX #7
        0x9D, 0x80, 0xFF, // loop: STA $FF80,X
        0xAD, 0x00, 0xA0, 0x9D, 0x00, 0x18, // LDA $A000 : STA $1800,X
        0xAD, 0x00, 0xC0, 0x9D, 0x08, 0x18, // LDA $C000 : STA $1808,X
        0xCA, 0x10, 0xEE, // DEX : BPL loop
        0xAD, 0x00, 0x40, 0x8D, 0x10, 0x18, // LDA $4000 : STA $1810
        0xAD, 0x00, 0x60, 0x8D, 0x11, 0x18, // LDA $6000 : STA $1811
        0xAD, 0x00, 0x80, 0x8D, 0x12, 0x18, // LDA $8000 : STA $1812
        0x8D, 0x85, 0xFF, // STA $FF85
        0x4C, 0x2F, 0xE0, // JMP to itself
    ];
    a78(0x0100, 131_072, 14, &program)
}

fn absolute() -> Vec<u8> {
    let program = [
        0xAD, 0x00, 0x40, 0x8D, 0x00, 0x18, // LDA $4000 : STA $1800, before any switch
        0xA9, 0x02, 0x8D, 0x00, 0x80, // LDA #2 : STA $8000
        0xAD, 0x00, 0x40, 0x8D, 0x01, 0x18, // LDA $4000 : STA $1801
        0xAD, 0x00, 0x60, 0x8D, 0x02, 0x18, // LDA $6000 : STA $1802
        0xA9, 0x01, 0x8D, 0x00, 0x80, // LDA #1 : STA $8000
        0xAD, 0x00, 0x60, 0x8D, 0x03, 0x18, // LDA $6000 : STA $1803
        0xAD, 0x00, 0x80, 0x8D, 0x04, 0x18, // LDA $8000 : STA $1804
        0xAD, 0x00, 0xC0, 0x8D, 0x05, 0x18, // LDA $C000 : STA $1805
        0xA9, 0x02, 0x8D, 0x00, 0x80, // LDA #2 : STA $8000
        0x4C, 0x33, 0xE0, // JMP to itself
    ];
    a78(0x0200, 65_536, 7, &program)
}

fn peek(runtime: &Atari7800Runtime, from: u16, count: u16) -> Vec<u8> {
    let machine = runtime.machine().expect("machine");
    (from..from + count)
        .map(|addr| machine.peek(addr))
        .collect()
}

/// Run `image` on each console, then save, restore, reset and swap console
/// while the program holds a bank other than the first.
fn check(image: &[u8], seen: &[u8], window: u16, first: u8, selected: u8) {
    for model in Model::ALL {
        let mut source = Atari7800Runtime::new(model, image.to_vec()).expect("cartridge");
        assert_eq!(peek(&source, window, 1), [first], "{model:?} cold start");
        source.machine_mut().expect("machine").run_frame();
        assert_eq!(peek(&source, 0x1800, seen.len() as u16), seen, "{model:?}");
        assert_eq!(peek(&source, window, 1), [selected], "{model:?}");

        let saved = source.snapshot().expect("save");
        let mut restored = Atari7800Runtime::blank(model);
        restored.restore(&saved).expect("restore");
        assert_eq!(peek(&restored, window, 1), [selected], "{model:?} restored");
        assert_eq!(restored.snapshot().expect("save"), saved);
        for runtime in [&mut source, &mut restored] {
            runtime.machine_mut().expect("machine").run_frame();
        }
        assert_eq!(
            restored.snapshot().expect("save"),
            source.snapshot().expect("save")
        );

        for target in Model::ALL {
            let mut swapped = restored
                .replacement(target, &FirmwareSet::new())
                .expect("other console");
            assert_eq!(peek(&swapped, window, 1), [first]);
            swapped.machine_mut().expect("machine").run_frame();
            assert_eq!(peek(&swapped, 0x1800, seen.len() as u16), seen);
        }
        restored.reset(ResetKind::Hard);
        assert_eq!(peek(&restored, window, 1), [first], "{model:?} reset");
        restored.machine_mut().expect("machine").run_frame();
        assert_eq!(peek(&restored, 0x1800, seen.len() as u16), seen);
    }
}

#[test]
fn an_activision_cartridge_runs_on_both_consoles() {
    let mut image = activision();
    // Bank 7's first half is also the block at $E000, so there $A000 reads the
    // program's first byte.
    let expected = [
        0, 2, 4, 6, 8, 10, 12, 0xAD, // $A000 in each bank
        1, 3, 5, 7, 9, 11, 13, 15, // $C000 in each bank
        13, 12, 15, 0, // $4000, $6000, $8000, and $A000 at power-on
    ];
    check(&image, &expected, 0xC000, 1, 11);

    // The same cartridge in the order of its ROM chip, with a signature.
    for (offset, byte) in [(0x1FF8, 0xFF), (0x1FF9, 0x47)] {
        image[128 + 14 * 0x2000 + offset] = byte;
    }
    let (_, rom) = image.split_at_mut(128);
    for bank in rom.as_chunks_mut::<0x4000>().0 {
        let (first, second) = bank.split_at_mut(0x2000);
        first.swap_with_slice(second);
    }
    check(&image, &expected, 0xC000, 1, 11);
}

#[test]
fn an_absolute_cartridge_runs_on_both_consoles() {
    check(&absolute(), &[0, 2, 3, 1, 4, 6], 0x4000, 0, 2);
}
