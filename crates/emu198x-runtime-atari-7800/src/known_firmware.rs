//! The published dumps of the Atari 7800 BIOS, by chip, size and SHA-1.
//!
//! The names and checksums are those of MAME's ROM sets `a7800` and `a7800p`.
//! `emu198x-shell` finds a chip by them whatever its file is called, on its own
//! or in a set's zip.

use emu198x_shell::{DumpPart, KnownFirmware};

use crate::profiles::{BIOS_FIRMWARE_ID, Model};

const NTSC: &[KnownFirmware] = &[
    KnownFirmware::new(
        BIOS_FIRMWARE_ID,
        &[DumpPart::whole(
            "7800.u7",
            0x1000,
            "d9d134bb6b36907c615a594cc7688f7bfcef5b43",
        )],
    ),
    // With *Asteroids* built in. MAME lists it as a prototype, with a query.
    KnownFirmware::new(
        BIOS_FIRMWARE_ID,
        &[DumpPart::whole(
            "c300558-001a.u7",
            0x4000,
            "14584b1eafe9721804782d4b1ac3a4a7313e455f",
        )],
    ),
];
const PAL: &[KnownFirmware] = &[KnownFirmware::new(
    BIOS_FIRMWARE_ID,
    &[DumpPart::whole(
        "c300558-001b.u7",
        0x4000,
        "5a140136a16d1d83e4ff32a19409ca376a8df874",
    )],
)];

pub(crate) const fn known_firmware(model: Model) -> &'static [KnownFirmware] {
    match model {
        Model::A7800Ntsc => NTSC,
        Model::A7800Pal => PAL,
    }
}
