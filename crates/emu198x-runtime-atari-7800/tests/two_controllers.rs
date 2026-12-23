//! Both controllers reach the guest at once, from host events to the values a
//! program reads.

use emu198x_runtime_atari_7800::{Atari7800Runtime, Model};
use emu198x_shell::{HostIo, InputEvent, MachineCore, NullAudioSink, NullFrameSink, NullTraceSink};

/// Copies SWCHA, then INPT0 to INPT5, to RAM at $1800 for ever.
fn cartridge() -> Vec<u8> {
    let mut rom = vec![0xEA; 32768];
    let mut program = vec![0xAD, 0x80, 0x02, 0x8D, 0x00, 0x18];
    for n in 0..6 {
        program.extend([0xAD, 0x08 + n, 0x00, 0x8D, 0x01 + n, 0x18]);
    }
    program.extend([0x4C, 0x00, 0x80]);
    rom[..program.len()].copy_from_slice(&program);
    for vector in [0x7FFA, 0x7FFC, 0x7FFE] {
        rom[vector..vector + 2].copy_from_slice(&[0x00, 0x80]);
    }
    rom
}

fn button(port: u8, name: &'static str, pressed: bool) -> InputEvent {
    InputEvent::Button {
        port,
        name: name.into(),
        pressed,
    }
}

/// Directions, then bit 7 of each INPT register, as the guest saw them.
fn guest_sees(runtime: &mut Atari7800Runtime, input_events: &[InputEvent]) -> (u8, [bool; 6]) {
    runtime
        .run_frame(&mut HostIo {
            input_events,
            frame_sink: &mut NullFrameSink,
            audio_sink: &mut NullAudioSink,
            trace_sink: &mut NullTraceSink,
        })
        .expect("runs");
    let machine = runtime.machine().expect("machine");
    (
        machine.peek(0x1800),
        std::array::from_fn(|n| machine.peek(0x1801 + n as u16) & 0x80 != 0),
    )
}

#[test]
fn two_players_press_different_things_at_once() {
    for model in Model::ALL {
        let mut runtime = Atari7800Runtime::new(model, cartridge()).expect("cartridge");
        let idle = (0xFF, [false, false, false, false, true, true]);
        assert_eq!(guest_sees(&mut runtime, &[]), idle, "{model:?}");

        let both = guest_sees(
            &mut runtime,
            &[
                button(1, "up", true),
                button(2, "right", true),
                button(1, "fire", true),
                button(2, "fire2", true),
            ],
        );
        let expected = (0xE7, [false, true, true, false, false, false]);
        assert_eq!(both, expected, "{model:?}");

        // A save made with both held carries on the same way.
        let saved = runtime.snapshot().expect("saves");
        let mut restored = Atari7800Runtime::blank(model);
        restored.restore(&saved).expect("restores");
        assert_eq!(guest_sees(&mut restored, &[]), expected, "{model:?}");

        // Player 1 lets go. Player 2 is still holding.
        let player_2 = guest_sees(
            &mut runtime,
            &[button(1, "up", false), button(1, "fire", false)],
        );
        assert_eq!(player_2, (0xF7, [false, false, true, false, true, false]));
        let events = [button(2, "right", false), button(2, "fire2", false)];
        assert_eq!(guest_sees(&mut runtime, &events), idle, "{model:?}");
    }
}

#[test]
fn keys_and_port_0_are_player_1_and_there_is_no_port_3() {
    let mut runtime = Atari7800Runtime::new(Model::A7800Ntsc, cartridge()).expect("cartridge");
    let key = |name: &'static str, pressed| InputEvent::Key {
        name: name.into(),
        pressed,
    };
    assert_eq!(guest_sees(&mut runtime, &[key("arrowleft", true)]).0, 0xBF);
    assert_eq!(guest_sees(&mut runtime, &[key("arrowleft", false)]).0, 0xFF);
    assert_eq!(guest_sees(&mut runtime, &[button(0, "down", true)]).0, 0xDF);
    assert_eq!(guest_sees(&mut runtime, &[button(3, "up", true)]).0, 0xDF);
}
