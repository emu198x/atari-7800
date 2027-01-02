//! Light guns and paddles, from host events to what a program reads.

use emu198x_runtime_atari_7800::{Atari7800Runtime, Model, PortDevice};
use emu198x_shell::{
    FamilyRuntime, FirmwareSet, HostIo, InputEvent, MachineCore, NullAudioSink, NullFrameSink,
    NullTraceSink, ResetKind, aim_from_pixels,
};

fn image(size: usize, origin: u16, program: &[u8]) -> Vec<u8> {
    let mut rom = vec![0xEA; size];
    rom[..program.len()].copy_from_slice(program);
    for vector in [size - 6, size - 4, size - 2] {
        rom[vector..vector + 2].copy_from_slice(&origin.to_le_bytes());
    }
    rom
}

/// Turns the screen white, then counts in $1800 and $1801 how often it finds
/// each port's button line low, and copies the joystick lines to $1802.
fn light_counter() -> Vec<u8> {
    let program = [
        0xA9, 0x0E, 0x85, 0x20, // LDA #$0E : STA BACKGRND
        0x24, 0x0C, 0x30, 0x03, 0xEE, 0x00, 0x18, // BIT INPT4 : BMI +3 : INC $1800
        0x24, 0x0D, 0x30, 0x03, 0xEE, 0x01, 0x18, // BIT INPT5 : BMI +3 : INC $1801
        0xAD, 0x80, 0x02, 0x8D, 0x02, 0x18, // LDA SWCHA : STA $1802
        0x4C, 0x04, 0x80, // JMP loop
    ];
    image(0x8000, 0x8000, &program)
}

/// Empties the paddle capacitors, lets them charge while Y counts to 255, and
/// notes the last count at which each line was still low. Zero page $80-$83
/// holds the results of the last whole count.
/// Every address in it means the same in 7800 and 2600 mode.
fn paddle_timer(size: usize, origin: u16) -> Vec<u8> {
    let mut program = Vec::new();
    for line in 0..4 {
        program.extend([0xA5, 0x84 + line, 0x85, 0x80 + line]); // LDA $84+n : STA $80+n
    }
    program.extend([
        0xA9, 0x80, 0x85, 0x01, // LDA #$80 : STA VBLANK
        0xA2, 0x00, 0xCA, 0xD0, 0xFD, // LDX #0 : DEX : BNE -3, to let them empty
        0xA0, 0x00, 0x84, 0x01, // LDY #0 : STY VBLANK
    ]);
    let count = origin + program.len() as u16;
    program.push(0xC8); // count: INY
    for line in 0..4 {
        // BIT INPTn : BMI +2 : STY $84+n
        program.extend([0x24, 0x08 + line, 0x30, 0x02, 0x84, 0x84 + line]);
    }
    program.extend([0xA2, 0x12, 0xCA, 0xD0, 0xFD]); // LDX #18 : DEX : BNE -3
    program.extend([0xC0, 0xFF, 0xD0, 0x03]); // CPY #$FF : BNE +3
    program.push(0x4C);
    program.extend(origin.to_le_bytes());
    program.push(0x4C);
    program.extend(count.to_le_bytes());
    image(size, origin, &program)
}

fn run(runtime: &mut Atari7800Runtime, frames: u32, mut input_events: &[InputEvent]) {
    for _ in 0..frames {
        runtime
            .run_frame(&mut HostIo {
                input_events,
                frame_sink: &mut NullFrameSink,
                audio_sink: &mut NullAudioSink,
                trace_sink: &mut NullTraceSink,
            })
            .expect("runs");
        input_events = &[];
    }
}

fn peek<const N: usize>(runtime: &Atari7800Runtime, from: u16) -> [u8; N] {
    let machine = runtime.machine().expect("machine");
    std::array::from_fn(|n| machine.peek(from + n as u16))
}

fn axis(port: u8, name: &'static str, value: i16) -> InputEvent {
    InputEvent::Axis {
        port,
        name: name.into(),
        value,
    }
}

/// The joystick lines as the program sees them a frame after `events`.
fn joystick_lines(runtime: &mut Atari7800Runtime, events: &[InputEvent]) -> u8 {
    run(runtime, 1, events);
    peek::<1>(runtime, 0x1802)[0]
}

/// How often the program saw each button line low in the next frame.
fn lights(runtime: &mut Atari7800Runtime, at: Option<(i32, i32)>) -> [u8; 2] {
    let (width, height) = {
        let machine = runtime.machine().expect("machine");
        (machine.framebuffer_width(), machine.framebuffer_height())
    };
    let at = at.map(|(x, y)| aim_from_pixels(x, y, width, height).expect("on screen"));
    run(runtime, 2, &[1, 2].map(|port| InputEvent::Aim { port, at }));
    let before: [u8; 2] = peek(runtime, 0x1800);
    run(runtime, 1, &[]);
    let after: [u8; 2] = peek(runtime, 0x1800);
    [0, 1].map(|n| after[n].wrapping_sub(before[n]))
}

#[test]
fn a_gun_shows_a_program_where_it_points() {
    for model in Model::ALL {
        let mut runtime = Atari7800Runtime::new(model, light_counter()).expect("cartridge");
        // Aiming alone plugs nothing in.
        assert_eq!(lights(&mut runtime, Some((150, 100))), [0, 0], "{model:?}");
        for (port, other) in [(1, 2), (2, 1)] {
            runtime.set_port_device(port, PortDevice::LightGun);
            runtime.set_port_device(other, PortDevice::Controller);
            let seen = lights(&mut runtime, Some((150, 100)));
            assert!(seen[usize::from(port - 1)] > 8, "{model:?} {seen:?}");
            assert_eq!(seen[usize::from(other - 1)], 0, "{model:?}");
            assert_eq!(lights(&mut runtime, None), [0, 0], "{model:?}");
        }
    }
}

#[test]
fn fire_is_a_guns_trigger() {
    let mut runtime = Atari7800Runtime::new(Model::A7800Ntsc, light_counter()).expect("cartridge");
    runtime.set_port_device(1, PortDevice::LightGun);
    let fire = |pressed| InputEvent::Button {
        port: 1,
        name: "fire".into(),
        pressed,
    };
    assert_eq!(joystick_lines(&mut runtime, &[]), 0xEF);
    assert_eq!(joystick_lines(&mut runtime, &[fire(true)]), 0xFF);
    assert_eq!(joystick_lines(&mut runtime, &[fire(false)]), 0xEF);
}

/// The counts at which the four lines went high.
fn paddle_counts(runtime: &mut Atari7800Runtime, events: &[InputEvent]) -> [u8; 4] {
    run(runtime, 10, events);
    peek(runtime, 0x80)
}

/// MARIA's DMA moves the program's polls about, by up to one count.
fn close(counts: [u8; 4], expected: [u8; 4]) -> bool {
    counts.iter().zip(expected).all(|(n, e)| n.abs_diff(e) <= 1)
}

#[test]
fn paddles_turn_in_7800_mode_and_in_2600_mode() {
    for model in Model::ALL {
        let mode_7800 = Atari7800Runtime::new(model, paddle_timer(0x8000, 0x8000));
        // A BIOS that never turns MARIA on leaves the console in 2600 mode.
        let mut mode_2600 = Atari7800Runtime::blank(model);
        mode_2600
            .fit_bios(paddle_timer(0x1000, 0xF000))
            .expect("BIOS");
        for mut runtime in [mode_7800.expect("cartridge"), mode_2600] {
            let mode = runtime.console_mode();
            let all = |value| {
                [(1, "x"), (1, "y"), (2, "x"), (2, "y")].map(|(port, name)| axis(port, name, value))
            };
            // Turning a paddle that isn't there does nothing, and a joystick
            // leaves every line low to the end of the count.
            let none = paddle_counts(&mut runtime, &all(i16::MAX));
            assert_eq!(none, [0xFF; 4], "{model:?} {mode}");

            runtime.set_port_device(1, PortDevice::Paddles);
            runtime.set_port_device(2, PortDevice::Paddles);
            let clockwise = paddle_counts(&mut runtime, &all(i16::MAX));
            assert!(clockwise.iter().all(|&n| n < 4), "{mode} {clockwise:?}");
            let middle = paddle_counts(&mut runtime, &all(0));
            assert!(
                middle.iter().all(|n| (20..0xFF).contains(n)),
                "{mode} {middle:?}"
            );
            for (line, event) in all(i16::MAX).into_iter().enumerate() {
                let mut expected = middle;
                expected[line] = clockwise[line];
                let counts = paddle_counts(&mut runtime, &[event]);
                assert!(
                    close(counts, expected),
                    "{model:?} {mode} line {line}: {counts:?} is not {expected:?}"
                );
                paddle_counts(&mut runtime, &all(0));
            }

            // A mouse turns the first paddle, or the second if told to.
            let right = InputEvent::Aim {
                port: 1,
                at: Some((i16::MAX, 0)),
            };
            let turned = paddle_counts(&mut runtime, std::slice::from_ref(&right));
            let expected = [clockwise[0], middle[1], middle[2], middle[3]];
            assert!(close(turned, expected), "{mode} {turned:?}");
            let away = [InputEvent::Aim { port: 1, at: None }];
            let counts = paddle_counts(&mut runtime, &away);
            assert!(close(counts, turned), "{mode} {counts:?}");
            paddle_counts(&mut runtime, &all(0));
            runtime.set_aim_paddle(1, true);
            let turned = paddle_counts(&mut runtime, &[right]);
            let expected = [middle[0], clockwise[1], middle[2], middle[3]];
            assert!(close(turned, expected), "{mode} {turned:?}");
        }
    }
}

#[test]
fn the_ports_outlast_resets_cartridges_and_region_changes() {
    let mut runtime = Atari7800Runtime::blank(Model::A7800Ntsc);
    runtime.set_port_device(1, PortDevice::LightGun);
    runtime.set_port_device(2, PortDevice::Paddles);
    runtime.set_port_device(3, PortDevice::Paddles);
    let check = |runtime: &Atari7800Runtime| {
        let machine = runtime.machine().expect("machine");
        let devices = [0, 1, 2, 3].map(|port| machine.port_device(port));
        let (gun, paddles) = (PortDevice::LightGun, PortDevice::Paddles);
        assert_eq!(devices, [None, Some(gun), Some(paddles), None]);
    };
    runtime
        .insert_cartridge(light_counter())
        .expect("cartridge");
    check(&runtime);
    assert_eq!(joystick_lines(&mut runtime, &[]), 0xEF);
    runtime.reset(ResetKind::Hard);
    check(&runtime);
    assert_eq!(joystick_lines(&mut runtime, &[]), 0xEF);
    runtime.insert_cartridge(light_counter()).expect("another");
    check(&runtime);
    runtime.fit_bios(vec![0xEA; 0x1000]).expect("BIOS");
    check(&runtime);
    let mut pal = runtime
        .replacement(Model::A7800Pal, &FirmwareSet::new())
        .expect("region change");
    check(&pal);
    assert_eq!(joystick_lines(&mut pal, &[]), 0xEF);
}

#[test]
fn a_save_keeps_what_was_plugged_in() {
    let mut runtime = Atari7800Runtime::new(Model::A7800Ntsc, light_counter()).expect("cartridge");
    runtime.set_port_device(1, PortDevice::LightGun);
    runtime.set_port_device(2, PortDevice::Paddles);
    let aim = InputEvent::Aim {
        port: 1,
        at: Some((0, 0)),
    };
    run(&mut runtime, 2, &[aim, axis(2, "y", 1234)]);
    // Part of the way down a frame, as a pulse goes by.
    let machine = runtime.machine_mut().expect("machine");
    for _ in 0..1500 {
        machine.step_instruction();
    }
    let saved = runtime.snapshot().expect("save");
    let mut restored = Atari7800Runtime::blank(Model::A7800Ntsc);
    restored.restore(&saved).expect("restore");
    assert_eq!(restored.snapshot().expect("save"), saved);
    for runtime in [&mut runtime, &mut restored] {
        run(runtime, 3, &[]);
    }
    assert_eq!(
        restored.snapshot().expect("save"),
        runtime.snapshot().expect("save")
    );
    // What the host chose comes back with the next reset.
    restored.reset(ResetKind::Hard);
    let machine = restored.machine().expect("machine");
    assert_eq!(machine.port_device(1), Some(PortDevice::Controller));
}
