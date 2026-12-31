//! A cartridge's POKEY reaches the host, mixed with the TIA in the proportion
//! each console's own schematic gives. The guests program both chips with real
//! CPU writes.

use emu198x_runtime_atari_7800::{Atari7800Runtime, Model};
use emu198x_shell::{
    AudioPacket, AudioSink, HostIo, MachineCore, MachineError, MachineTime, NullFrameSink,
    NullTraceSink,
};

/// Header selector and address of each place a cartridge can put its POKEY.
const LOCATIONS: [(u8, u16); 4] = [(1, 0x0440), (2, 0x0450), (4, 0x0800), (5, 0x4000)];

#[derive(Default)]
struct Sink {
    samples: Vec<f32>,
    rate: Option<u32>,
}

impl AudioSink for Sink {
    fn push_audio(&mut self, packet: AudioPacket<'_>) -> Result<(), MachineError> {
        assert_eq!(packet.channels, 1);
        assert!(!packet.samples.is_empty());
        assert!(packet.samples.iter().all(|sample| sample.abs() <= 1.0));
        assert_eq!(
            *self.rate.get_or_insert(packet.sample_rate),
            packet.sample_rate
        );
        self.samples.extend_from_slice(packet.samples);
        Ok(())
    }
}

fn cartridge(version: u8, selector: u8, base: u16, tia: bool, pokey: bool) -> Vec<u8> {
    let mut program = vec![0x78]; // SEI, then real CPU writes to both chips.
    for (address, value) in [
        (base + 15, 3),
        (base + 8, 0),
        (base, 7),
        (base + 1, if pokey { 0xaf } else { 0xa0 }),
        (base + 9, 0),
        (0x15, 4),
        (0x17, 15),
        (0x19, if tia { 8 } else { 0 }),
        (0x1800, 0x5a),
    ] {
        program.extend_from_slice(&[0xa9, value, 0x8d, address as u8, (address >> 8) as u8]);
    }
    let loop_address = 0x8000 + program.len() as u16;
    program.extend_from_slice(&[0x4c, loop_address as u8, (loop_address >> 8) as u8]);
    let mut rom = vec![0xea; 32768];
    rom[..program.len()].copy_from_slice(&program);
    for vector in [0x7ffa, 0x7ffc, 0x7ffe] {
        rom[vector..vector + 2].copy_from_slice(&[0x00, 0x80]);
    }
    let mut image = vec![0; 128];
    image[0] = version;
    image[1..10].copy_from_slice(b"ATARI7800");
    image[49..53].copy_from_slice(&(rom.len() as u32).to_be_bytes());
    if version == 4 {
        image[67] = selector;
    } else {
        let flags: u16 = match selector {
            0 => 0,
            1 => 0x0400,
            2 => 0x0040,
            4 => 0x8000,
            5 => 0x0001,
            _ => panic!("unsupported test selector"),
        };
        image[53..55].copy_from_slice(&flags.to_be_bytes());
    }
    image.extend_from_slice(&rom);
    image
}

fn run(runtime: &mut Atari7800Runtime, frames: u64) -> Sink {
    let mut sink = Sink::default();
    let target = runtime.time().get() + runtime.model().frame_ticks() * frames;
    runtime
        .run_until(
            MachineTime::new(target),
            &mut HostIo {
                input_events: &[],
                frame_sink: &mut NullFrameSink,
                audio_sink: &mut sink,
                trace_sink: &mut NullTraceSink,
            },
        )
        .expect("frames");
    sink
}

fn play(model: Model, image: Vec<u8>) -> Sink {
    let mut runtime = Atari7800Runtime::new(model, image).expect("cartridge");
    let sink = run(&mut runtime, 4);
    let machine = runtime.machine_mut().expect("machine");
    assert_eq!(machine.peek(0x1800), 0x5a, "the guest wrote every register");
    assert!(
        machine.take_pokey_audio_samples().is_empty(),
        "queue drained"
    );
    assert!(machine.take_audio_samples().is_empty(), "queue drained");
    sink
}

#[test]
fn a_cartridge_pokey_is_added_to_the_tia() {
    for model in Model::ALL {
        for version in [3, 4] {
            for (selector, base) in LOCATIONS {
                let [silent, tia, pokey, both] =
                    [(false, false), (true, false), (false, true), (true, true)].map(
                        |(tia, pokey)| play(model, cartridge(version, selector, base, tia, pokey)),
                    );
                assert_eq!(both.rate, Some(48_000));
                assert!(silent.samples.iter().all(|&sample| sample == 0.0));
                assert!(tia.samples.iter().any(|&sample| sample != 0.0));
                assert!(pokey.samples.iter().any(|&sample| sample != 0.0));
                assert_eq!(both.samples.len(), tia.samples.len());
                assert_eq!(both.samples.len(), pokey.samples.len());
                for ((both, tia), pokey) in
                    both.samples.iter().zip(&tia.samples).zip(&pokey.samples)
                {
                    assert!((both - (tia + pokey)).abs() < 1e-6, "{model:?} {base:04x}");
                }
            }
        }
    }
}

#[test]
fn the_tia_is_quieter_by_each_boards_resistors() {
    let peak = |sink: Sink| sink.samples.into_iter().fold(0.0, f32::max);
    // The TIA's part of a passive joint is R5 / (R5 + R6).
    for (model, share) in [
        (Model::A7800Ntsc, 6.8 / (6.8 + 18.0)),
        (Model::A7800Pal, 6.8 / (6.8 + 6.8)),
    ] {
        let alone = play_without_pokey(model);
        let joined = peak(play(model, cartridge(4, 1, 0x0440, true, false)));
        assert!(
            (joined / alone - share).abs() < 1e-5,
            "{model:?}: {}",
            joined / alone
        );
    }
}

fn play_without_pokey(model: Model) -> f32 {
    let mut runtime =
        Atari7800Runtime::new(model, cartridge(4, 0, 0x0440, true, false)).expect("cartridge");
    let sink = run(&mut runtime, 4);
    assert_ne!(
        sink.rate,
        Some(48_000),
        "a TIA-only cartridge keeps its own rate"
    );
    sink.samples.into_iter().fold(0.0, f32::max)
}

#[test]
fn a_restored_state_makes_the_same_sound() {
    for model in Model::ALL {
        let mut original =
            Atari7800Runtime::new(model, cartridge(4, 1, 0x0440, true, true)).expect("cartridge");
        for _ in 0..12 {
            run(&mut original, 1);
            let saved = original.snapshot().expect("save");
            let mut restored = Atari7800Runtime::blank(model);
            restored.restore(&saved).expect("load");
            let expected = run(&mut original, 1).samples;
            assert_eq!(run(&mut restored, 1).samples, expected, "{model:?}");
        }
    }
}
