//! Postcard-encoded snapshot envelope for the Atari 7800 runtime.
//!
//! Serialises the **live machine** (6502C "Sally", MARIA, RIOT, TIA audio, and
//! cartridge) so a restore resumes exactly, rather than the old bootstrap
//! envelope that cold-booted from the cart ROM. A borrowing envelope for encode
//! (no clone), an owning envelope for decode.

use crate::machine::Atari7800Machine as Atari7800;
use emu198x_common_atari_7800::{CartridgeAudioMixer, ConsoleRom, ControllerPorts};
use emu198x_shell::{MachineCore, MachineError, MachineTime};
use serde::{Deserialize, Serialize};

use crate::runtime::Atari7800Runtime;

/// Bumped to 3 when the framebuffer became region-sized. A snapshot carries
/// the live chip, framebuffer included, so a version-2 NTSC snapshot holds a
/// 288-line buffer that a version-3 NTSC machine would never allocate.
/// Restoring it would resume into a geometry the machine disagrees with, and
/// silently — so the version check rejects it instead.
/// Version 5 adds POKEY RANDOM initialisation and restart phase.
/// Version 6 stores native oscillator time, MARIA clock/fetch stages and the
/// pending CPU phase-2 bus transaction and POKEY partial audio/filter state.
/// Version 7 preserves the physical POKEY keyboard scan stage.
/// Version 8 adds the TIA half of a part-finished cartridge audio sample after
/// the machine.
/// Version 9 stores a cartridge POKEY's paddle scan as one counter and its
/// charge.
/// Version 10 adds the console's BIOS, if it has one, and its mapping.
/// Version 11 ends with what is in the controller ports.
const SNAPSHOT_VERSION: u16 = 11;
/// Still loads: every console had a ProLine controller in both ports.
const WITHOUT_PORT_DEVICES_VERSION: u16 = 10;
/// Still loads: no console had a BIOS.
const WITHOUT_BIOS_VERSION: u16 = 9;
/// Still loads: POKEY converts the eight paddle counters it used to save.
const EIGHT_PADDLE_COUNTERS_VERSION: u16 = 8;
/// Still loads, like version 8 and without the mixer's half sample, which is at most 21 us long.
const WITHOUT_CARTRIDGE_AUDIO_VERSION: u16 = 7;

/// Borrowing envelope used during encode — avoids cloning the live machine.
#[derive(Serialize)]
struct Atari7800RuntimeSnapshotRefV2<'a> {
    version: u16,
    time: u64,
    model_id: &'a str,
    machine: Option<&'a Atari7800>,
    cartridge_audio: Option<&'a CartridgeAudioMixer>,
    console_rom: Option<&'a ConsoleRom>,
    controller_ports: Option<&'a ControllerPorts>,
}

/// Owning envelope used during decode.
#[derive(Deserialize)]
struct Atari7800RuntimeSnapshotV2 {
    version: u16,
    time: u64,
    model_id: String,
    machine: Option<emu198x_common_atari_7800::Atari7800State>,
}

pub(crate) fn encode(runtime: &Atari7800Runtime) -> Result<Vec<u8>, MachineError> {
    let snapshot = Atari7800RuntimeSnapshotRefV2 {
        version: SNAPSHOT_VERSION,
        time: runtime.time().get(),
        model_id: runtime.model().model_id(),
        machine: runtime.machine(),
        cartridge_audio: runtime.machine().map(Atari7800::cartridge_audio),
        console_rom: runtime.machine().and_then(Atari7800::console_rom),
        controller_ports: runtime.machine().map(Atari7800::controller_ports),
    };
    postcard::to_allocvec(&snapshot).map_err(|reason| MachineError::InvalidSnapshot {
        reason: format!("encode failed: {reason}"),
    })
}

pub(crate) fn decode(runtime: &mut Atari7800Runtime, bytes: &[u8]) -> Result<(), MachineError> {
    let (version, _) = postcard::take_from_bytes::<u16>(bytes).map_err(|reason| {
        MachineError::InvalidSnapshot {
            reason: format!("decode failed: {reason}"),
        }
    })?;
    if !matches!(
        version,
        SNAPSHOT_VERSION
            | WITHOUT_PORT_DEVICES_VERSION
            | WITHOUT_BIOS_VERSION
            | EIGHT_PADDLE_COUNTERS_VERSION
            | WITHOUT_CARTRIDGE_AUDIO_VERSION
    ) {
        return Err(MachineError::InvalidSnapshot {
            reason: format!("unsupported snapshot version {version}; expected {SNAPSHOT_VERSION}"),
        });
    }
    let decode_failed = |reason: postcard::Error| MachineError::InvalidSnapshot {
        reason: format!("decode failed: {reason}"),
    };
    let (snapshot, rest): (Atari7800RuntimeSnapshotV2, _) =
        postcard::take_from_bytes(bytes).map_err(decode_failed)?;
    debug_assert_eq!(snapshot.version, version);
    let (cartridge_audio, rest): (Option<CartridgeAudioMixer>, _) =
        if version != WITHOUT_CARTRIDGE_AUDIO_VERSION {
            postcard::take_from_bytes(rest).map_err(decode_failed)?
        } else {
            (None, rest)
        };
    let (console_rom, rest): (Option<ConsoleRom>, _) = if version > WITHOUT_BIOS_VERSION {
        postcard::take_from_bytes(rest).map_err(decode_failed)?
    } else {
        (None, rest)
    };
    let controller_ports: Option<ControllerPorts> = if version == SNAPSHOT_VERSION {
        postcard::from_bytes(rest).map_err(decode_failed)?
    } else {
        None
    };
    if snapshot.model_id != runtime.model().model_id() {
        return Err(MachineError::InvalidSnapshot {
            reason: format!(
                "snapshot model {} does not match runtime model {}",
                snapshot.model_id,
                runtime.model().model_id()
            ),
        });
    }
    let mut machine = snapshot
        .machine
        .map(|state| Atari7800::from_state(runtime.model(), state))
        .transpose()
        .map_err(|reason| MachineError::InvalidSnapshot { reason })?;
    if let (Some(machine), Some(mixer)) = (&mut machine, cartridge_audio) {
        machine.restore_cartridge_audio(mixer);
    }
    if let (Some(machine), Some(ports)) = (&mut machine, controller_ports) {
        machine.restore_controller_ports(ports);
    }
    if console_rom.is_some() {
        machine
            .as_mut()
            .ok_or_else(|| "a BIOS with no console".to_owned())
            .and_then(|machine| machine.restore_console_rom(console_rom))
            .map_err(|reason| MachineError::InvalidSnapshot { reason })?;
    }
    runtime.set_time(MachineTime::new(snapshot.time));
    runtime.set_machine(machine);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{Atari7800RuntimeSnapshotRefV2, decode};
    use crate::machine::Atari7800Machine as Atari7800;
    use crate::profiles::Model;
    use crate::runtime::Atari7800Runtime;
    use emu198x_common_atari_7800::PortDevice;
    use emu198x_shell::{MachineCore, MachineError};

    #[test]
    fn old_version_is_rejected_before_decoding_machine_fields() {
        let mut runtime = Atari7800Runtime::blank(Model::A7800Ntsc);
        let bytes = postcard::to_allocvec(&6u16).expect("version prefix");
        let err = decode(&mut runtime, &bytes).expect_err("old layout");
        assert!(
            matches!(err, MachineError::InvalidSnapshot { reason } if reason.contains("unsupported snapshot version 6"))
        );
    }

    fn running() -> Atari7800Runtime {
        let rom =
            include_bytes!("../../../test-data/synthetic-cartridges/atari-7800-logo.bin").to_vec();
        let mut runtime = Atari7800Runtime::new(Model::A7800Ntsc, rom).expect("runtime");
        runtime.machine_mut().expect("machine").run_frame();
        runtime
    }

    /// The bytes that versions 10 and 11 add to the end of a save.
    fn endings(runtime: &Atari7800Runtime) -> (usize, usize) {
        let ports = runtime.machine().map(Atari7800::controller_ports);
        let ports = postcard::to_allocvec(&ports).expect("ports").len();
        // One byte for "no BIOS".
        (1, ports)
    }

    /// A version 7 save is a later one without the mixer, the BIOS and the
    /// controller ports at the end.
    #[test]
    fn a_save_from_before_the_cartridge_mixer_still_loads() {
        let runtime = running();
        let current = runtime.snapshot().expect("save");
        let mixer = runtime.machine().map(Atari7800::cartridge_audio);
        let (bios, ports) = endings(&runtime);
        let tail = postcard::to_allocvec(&mixer).expect("mixer").len() + bios + ports;
        let mut old = current[..current.len() - tail].to_vec();
        old[0] = 7;
        let mut restored = Atari7800Runtime::blank(Model::A7800Ntsc);
        restored.restore(&old).expect("version 7 loads");
        assert_eq!(restored.snapshot().expect("save"), current);
    }

    #[test]
    fn a_save_from_before_the_bios_or_the_port_devices_still_loads() {
        let runtime = running();
        let current = runtime.snapshot().expect("save");
        assert_eq!(current[0], 11);
        let (bios, ports) = endings(&runtime);
        for (version, missing) in [(8, bios + ports), (9, bios + ports), (10, ports)] {
            let mut old = current[..current.len() - missing].to_vec();
            old[0] = version;
            let mut restored = Atari7800Runtime::blank(Model::A7800Ntsc);
            restored.fit_bios(vec![0; 0x1000]).expect("BIOS");
            restored.set_port_device(1, PortDevice::LightGun);
            restored.restore(&old).expect("older save loads");
            assert_eq!(restored.snapshot().expect("save"), current);
        }
    }

    /// A future-version envelope is rejected before any state is touched.
    #[test]
    fn decode_rejects_unsupported_version() {
        let mut runtime = Atari7800Runtime::blank(Model::A7800Ntsc);
        let bytes = postcard::to_allocvec(&Atari7800RuntimeSnapshotRefV2 {
            version: 999,
            time: 0,
            model_id: runtime.model().model_id(),
            machine: None,
            cartridge_audio: None,
            console_rom: None,
            controller_ports: None,
        })
        .expect("synthetic envelope should encode");

        let err = decode(&mut runtime, &bytes).expect_err("future version should reject");
        match err {
            MachineError::InvalidSnapshot { reason } => {
                assert!(
                    reason.contains("unsupported snapshot version"),
                    "unexpected reason: {reason}"
                );
            }
            other => panic!("expected InvalidSnapshot, got {other:?}"),
        }
    }
}

#[cfg(test)]
mod board_identity_tests {
    use super::*;
    use crate::profiles::Model;
    #[test]
    fn foreign_payload_under_matching_header_is_rejected_atomically() {
        let rom =
            include_bytes!("../../../test-data/synthetic-cartridges/atari-7800-logo.bin").to_vec();
        for (selected, foreign) in [
            (Model::A7800Ntsc, Model::A7800Pal),
            (Model::A7800Pal, Model::A7800Ntsc),
        ] {
            let mut receiver = Atari7800Runtime::new(selected, rom.clone()).expect("receiver");
            let before = receiver.snapshot().expect("before");
            let donor = Atari7800Runtime::new(foreign, rom.clone()).expect("donor");
            let forged = postcard::to_allocvec(&Atari7800RuntimeSnapshotRefV2 {
                version: SNAPSHOT_VERSION,
                time: 12345,
                model_id: selected.model_id(),
                machine: donor.machine(),
                cartridge_audio: None,
                console_rom: None,
                controller_ports: None,
            })
            .expect("envelope");
            assert!(receiver.restore(&forged).is_err());
            assert_eq!(receiver.snapshot().expect("after"), before);
        }
    }
}
