//! The console's BIOS through the runtime: firmware, cartridges, saves and
//! regions, on a small BIOS written for these tests.

use emu198x_runtime_atari_7800::{
    Atari7800Runtime, Atari7800SessionQueryProvider, BIOS_FIRMWARE_ID, Model,
};
use emu198x_shell::{
    FamilyRuntime, FirmwareImage, FirmwareSet, MachineCore, ResetKind, SessionQueryProvider,
};

/// Turns MARIA on, then counts in RAM for ever with itself still mapped.
fn bios(size: usize) -> Vec<u8> {
    let mut bios = vec![0xEA; size];
    let code = [
        0xA9, 0x02, 0x85, 0x01, // LDA #$02, STA INPTCTRL
        0xEE, 0x00, 0x18, // INC $1800
        0x4C, 0x04, 0xF0, // JMP $F004
    ];
    bios[size - 0x1000..][..code.len()].copy_from_slice(&code);
    bios[size - 4..size - 2].copy_from_slice(&[0x00, 0xF0]);
    bios
}

fn firmware(size: usize) -> FirmwareSet<'static> {
    let mut firmware = FirmwareSet::new();
    firmware.push(FirmwareImage::new(BIOS_FIRMWARE_ID, bios(size).leak()));
    firmware
}

fn bios_bytes(runtime: &Atari7800Runtime) -> Option<usize> {
    Some(runtime.machine()?.console_rom()?.bytes().len())
}

#[test]
fn the_bios_is_optional_firmware() {
    for model in Model::ALL {
        let bare = Atari7800Runtime::from_firmware(model, &FirmwareSet::new()).expect("no BIOS");
        assert!(bare.machine().is_none());

        // With one, the console runs with an empty slot.
        let mut runtime = Atari7800Runtime::from_firmware(model, &firmware(0x1000)).expect("BIOS");
        assert!(!runtime.cartridge_loaded());
        assert_eq!(bios_bytes(&runtime), Some(0x1000));
        runtime.machine_mut().expect("machine").run_frame();
        assert_ne!(runtime.machine().expect("machine").peek(0x1800), 0);

        let error = Atari7800Runtime::from_firmware(model, &firmware(0x2000)).err();
        assert!(format!("{error:?}").contains(BIOS_FIRMWARE_ID), "{error:?}");
    }
}

#[test]
fn the_bios_outlives_cartridges_and_resets() {
    let model = Model::A7800Ntsc;
    let mut runtime = Atari7800Runtime::from_firmware(model, &firmware(0x1000)).expect("BIOS");
    runtime
        .insert_cartridge(vec![0x5A; 0x4000])
        .expect("cartridge");
    assert!(runtime.cartridge_loaded());
    let switched_on = runtime.snapshot().expect("save");
    assert_eq!(bios_bytes(&runtime), Some(0x1000));

    runtime.machine_mut().expect("machine").run_frame();
    assert!(
        runtime
            .machine()
            .expect("machine")
            .console_rom()
            .expect("BIOS")
            .maria_enabled()
    );
    runtime.reset(ResetKind::Hard);
    assert_eq!(runtime.snapshot().expect("save"), switched_on);
}

/// Each region's console has its own BIOS, so the one it is given decides.
#[test]
fn a_region_switch_moves_the_cartridge_and_not_the_bios() {
    let mut runtime =
        Atari7800Runtime::from_firmware(Model::A7800Ntsc, &firmware(0x1000)).expect("BIOS");
    runtime
        .insert_cartridge(vec![0x5A; 0x4000])
        .expect("cartridge");
    let pal = runtime
        .replacement(Model::A7800Pal, &firmware(0x4000))
        .expect("PAL");
    assert_eq!(bios_bytes(&pal), Some(0x4000));
    assert!(pal.cartridge_loaded());
    for model in Model::ALL {
        let bare = runtime
            .replacement(model, &FirmwareSet::new())
            .expect("no BIOS");
        assert_eq!(bios_bytes(&bare), None);
        assert!(bare.cartridge_loaded());
        let fresh = Atari7800Runtime::new(model, vec![0x5A; 0x4000]).expect("fresh");
        assert_eq!(
            bare.snapshot().expect("save"),
            fresh.snapshot().expect("save")
        );
    }
}

#[test]
fn a_console_told_to_skip_the_bios_still_does_after_a_region_switch() {
    let mut runtime = Atari7800Runtime::blank_without_bios(Model::A7800Ntsc);
    runtime
        .insert_cartridge(vec![0x5A; 0x4000])
        .expect("cartridge");
    for model in [Model::A7800Pal, Model::A7800Ntsc] {
        runtime = runtime
            .replacement(model, &firmware(0x1000))
            .expect("switch");
        assert_eq!(bios_bytes(&runtime), None);
        assert!(runtime.cartridge_loaded());
    }
}

#[test]
fn a_save_made_inside_the_bios_carries_on_from_there() {
    let mut runtime =
        Atari7800Runtime::from_firmware(Model::A7800Ntsc, &firmware(0x1000)).expect("BIOS");
    runtime
        .insert_cartridge(vec![0x5A; 0x4000])
        .expect("cartridge");
    let run = |runtime: &mut Atari7800Runtime, ticks| {
        let machine = runtime.machine_mut().expect("machine");
        for _ in 0..ticks {
            machine.step_instruction();
        }
    };
    // Before MARIA is on, between the two latch clocks, and after.
    for instructions in [0, 2, 500] {
        run(&mut runtime, instructions);
        let save = runtime.snapshot().expect("save");
        // Into a console with no BIOS: the save brings its own.
        let mut restored = Atari7800Runtime::blank(Model::A7800Ntsc);
        restored.restore(&save).expect("restore");
        assert_eq!(restored.snapshot().expect("save"), save);
        let mut original = Atari7800Runtime::blank(Model::A7800Ntsc);
        original.restore(&save).expect("restore");
        run(&mut original, 5000);
        run(&mut restored, 5000);
        assert!(original.machine().expect("machine").peek(0x1800) != 0);
        assert_eq!(
            restored.snapshot().expect("save"),
            original.snapshot().expect("save")
        );
        // And back out again, to a console without one.
        let bare = Atari7800Runtime::new(Model::A7800Ntsc, vec![0x5A; 0x4000]).expect("bare");
        restored
            .restore(&bare.snapshot().expect("save"))
            .expect("restore");
        assert_eq!(bios_bytes(&restored), None);
    }
}

#[test]
fn queries_say_what_the_console_is_doing() {
    let query = |runtime: &Atari7800Runtime, path| {
        Atari7800SessionQueryProvider
            .query(runtime, path)
            .expect("query")
            .expect("known path")
            .value
    };
    let bare = Atari7800Runtime::new(Model::A7800Ntsc, vec![0x5A; 0x4000]).expect("bare");
    assert_eq!(query(&bare, "console.bios"), false);
    assert_eq!(query(&bare, "console.mode"), "7800");

    let mut runtime =
        Atari7800Runtime::from_firmware(Model::A7800Ntsc, &firmware(0x1000)).expect("BIOS");
    assert_eq!(query(&runtime, "console.bios"), true);
    for (latch, mode) in [(0x02, "unlocked"), (0x07, "7800"), (0xFD, "2600")] {
        runtime.reset(ResetKind::Hard);
        runtime.machine_mut().expect("machine").poke(0x0001, latch);
        assert_eq!(query(&runtime, "console.mode"), mode);
    }
}
