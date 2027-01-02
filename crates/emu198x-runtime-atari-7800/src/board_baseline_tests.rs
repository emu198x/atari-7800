//! Freeze original runtime state and complete native output before owner extraction.
use crate::{Atari7800Runtime, Model};
use emu198x_shell::{
    AudioPacket, AudioSink, CapturedFrame, FramePacket, FrameSink, HostIo, MachineCore,
    MachineError, MachineTime, NullAudioSink, NullFrameSink, NullTraceSink, StopReason,
};
use std::{
    error::Error,
    path::{Path, PathBuf},
};
#[derive(Default)]
struct Frames(Vec<CapturedFrame>);
impl FrameSink for Frames {
    fn push_frame(&mut self, p: FramePacket<'_>) -> Result<(), MachineError> {
        self.0.push(CapturedFrame::from_packet(p));
        Ok(())
    }
}
#[derive(Default)]
struct Audio {
    bytes: Vec<u8>,
    samples: usize,
    nonzero: usize,
}
impl AudioSink for Audio {
    fn push_audio(&mut self, p: AudioPacket<'_>) -> Result<(), MachineError> {
        self.samples += p.samples.len();
        self.nonzero += p.samples.iter().filter(|&&s| s != 0.0).count();
        let bits: Vec<u32> = p.samples.iter().map(|s| s.to_bits()).collect();
        self.bytes.extend(
            postcard::to_allocvec(&(p.timestamp.get(), p.sample_rate, p.channels, bits))
                .expect("test packet encoding"),
        );
        Ok(())
    }
}
type Output = (Vec<u8>, Vec<u8>, Vec<u8>);
/// The POKEY's own samples over three fields, before the runtime mixes them.
fn pokey_alone(r: &Atari7800Runtime) -> Result<Vec<f32>, Box<dyn Error>> {
    let mut twin = Atari7800Runtime::blank(r.model());
    twin.restore(&r.snapshot()?)?;
    let machine = twin.machine_mut().expect("machine");
    for _ in 0..3 {
        machine.run_native_frame();
    }
    Ok(machine.take_pokey_audio_samples())
}
/// The recording predates the mixer, so it holds the TIA's packets and then the
/// POKEY's samples. Check today's POKEY samples against it bit for bit, then
/// take them out of the mix and check that the recorded TIA is what is left.
fn assert_audio_matches(
    model: Model,
    current: &[u8],
    recorded: &[u8],
) -> Result<(), Box<dyn Error>> {
    type Packet = (u64, u32, u16, Vec<u32>);
    let floats = |bits: Vec<u32>| bits.into_iter().map(f32::from_bits);
    let (mut current, mut recorded) = (current, recorded);
    let (mut mixed, mut tia) = (Vec::new(), Vec::new());
    let mut tia_rate = 0;
    for _ in 0..3 {
        let (now, rest) = postcard::take_from_bytes::<Packet>(current)?;
        current = rest;
        let (then, rest) = postcard::take_from_bytes::<Packet>(recorded)?;
        recorded = rest;
        assert_eq!((now.0, now.2), (then.0, then.2), "packet time and channels");
        assert_eq!(now.1, 48_000);
        tia_rate = then.1;
        mixed.extend(floats(now.3));
        tia.extend(floats(then.3));
    }
    assert!(current == recorded, "the POKEY's own samples");
    let pokey: Vec<f32> = floats(postcard::from_bytes(recorded)?).collect();
    assert_eq!(mixed.len(), pokey.len());
    let tia_share = match model {
        Model::A7800Ntsc => 6.8 / (6.8 + 18.0),
        Model::A7800Pal => 0.5,
    };
    // Until the TIA's first audio clock, the mix holds a level from before the
    // recording starts.
    let first = (48_000 / tia_rate + 1) as usize;
    for (index, (mixed, pokey)) in mixed.iter().zip(&pokey).enumerate().skip(first) {
        let left = (mixed - (1.0 - tia_share) * pokey) / tia_share;
        // The rates differ, so allow the recorded samples on either side.
        let near = index * tia_rate as usize / 48_000;
        let near = &tia[near.saturating_sub(2)..(near + 3).min(tia.len())];
        let low = near.iter().copied().fold(f32::INFINITY, f32::min);
        let high = near.iter().copied().fold(f32::NEG_INFINITY, f32::max);
        assert!(
            (low - 1e-5..=high + 1e-5).contains(&left),
            "sample {index}: {left} is outside {low}..={high}"
        );
    }
    Ok(())
}
/// Set aside what versions 8, 10 and 11 added, so that the rest can be compared with
/// the version 6 recording. Returns the rest and the part-finished sample.
fn without_cartridge_audio(r: &Atari7800Runtime) -> Result<(Vec<u8>, Vec<u8>), Box<dyn Error>> {
    let mut state = r.snapshot()?;
    assert_eq!(state[0], 11);
    let ports = postcard::to_allocvec(&r.machine().map(|m| m.controller_ports()))?;
    assert!(state.ends_with(&ports));
    state.truncate(state.len() - ports.len());
    assert_eq!(state.pop(), Some(0), "no BIOS");
    state[0] = 9;
    let mixer = postcard::to_allocvec(&r.machine().map(|m| m.cartridge_audio()))?;
    assert!(state.ends_with(&mixer));
    state.truncate(state.len() - mixer.len());
    Ok((state, mixer))
}
fn continued(r: &mut Atari7800Runtime) -> Result<Output, Box<dyn Error>> {
    let pokey = pokey_alone(r)?;
    let mut frames = Frames::default();
    let mut audio = Audio::default();
    for _ in 0..3 {
        let result = r.run_frame(&mut HostIo {
            input_events: &[],
            frame_sink: &mut frames,
            audio_sink: &mut audio,
            trace_sink: &mut NullTraceSink,
        })?;
        assert_eq!(
            result.stop_reason,
            StopReason::ReachedTarget,
            "a real completed native boundary"
        );
    }
    assert_eq!(frames.0.len(), 3);
    assert!(audio.samples > 0);
    assert!(audio.nonzero > 0, "active TIA audio");
    for frame in &frames.0 {
        assert!(frame.width > 0 && frame.height > 0 && frame.pixels.len() >= 4);
        assert!(
            frame
                .pixels
                .as_chunks::<4>()
                .0
                .iter()
                .any(|p| p != &frame.pixels[..4]),
            "guest-drawn content"
        );
    }
    assert_eq!(r.time().get(), r.machine().expect("machine").master_clock());
    let machine = r.machine_mut().expect("machine");
    assert!(machine.take_pokey_audio_samples().is_empty(), "drained");
    assert!(
        !pokey.is_empty() && pokey.iter().any(|&v| v != 0.0),
        "active cartridge POKEY"
    );
    audio.bytes.extend(postcard::to_allocvec(
        &pokey.iter().map(|v| v.to_bits()).collect::<Vec<_>>(),
    )?);
    Ok((
        without_cartridge_audio(r)?.0,
        postcard::to_allocvec(&frames.0)?,
        audio.bytes,
    ))
}
fn warmup(r: &mut Atari7800Runtime) {
    for _ in 0..3 {
        assert_eq!(
            r.run_frame(&mut HostIo {
                input_events: &[],
                frame_sink: &mut NullFrameSink,
                audio_sink: &mut NullAudioSink,
                trace_sink: &mut NullTraceSink
            })
            .expect("warmup")
            .stop_reason,
            StopReason::ReachedTarget
        );
    }
}

fn prepared(model: Model) -> Atari7800Runtime {
    let rom = std::fs::read(
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../test-data/synthetic-cartridges/atari-7800-logo.bin"),
    )
    .expect("project cartridge");
    let mut image = vec![0; 128];
    image[0] = 4;
    image[1..10].copy_from_slice(b"ATARI7800");
    image[49..53].copy_from_slice(&(rom.len() as u32).to_be_bytes());
    image[66..68].copy_from_slice(&5_u16.to_be_bytes());
    image.extend(rom);
    let mut r = Atari7800Runtime::new(model, image).expect("POKEY cartridge");
    warmup(&mut r);
    let m = r.machine_mut().expect("machine");
    m.set_joystick(true, false, true, false);
    m.set_console(false, true, false);
    m.set_fire(true);
    m.set_fire2(true);
    m.poke(0x1800, 0xA5);
    assert_eq!(m.peek(0x1800), 0xA5);
    for (a, v) in [
        (0x15, 4),
        (0x17, 7),
        (0x19, 15),
        (0x400F, 3),
        (0x4000, 17),
        (0x4001, 0xAF),
    ] {
        m.poke(a, v);
    }
    for _ in 0..37 {
        m.step_instruction();
    }
    m.take_audio_samples();
    m.take_pokey_audio_samples();
    let clock = m.master_clock();
    assert_ne!(clock % model.frame_ticks(), 0, "partial MARIA field");
    r.set_time(MachineTime::new(clock));
    r
}

fn all(root: &Path, capture: bool) -> Result<(), Box<dyn Error>> {
    assert_eq!(Model::ALL.len(), 2);
    for model in Model::ALL {
        let id = model.variant_id();
        let file = |suffix: &str| root.join(format!("{id}.{suffix}"));
        let mut r = prepared(model);
        let initial = r.snapshot()?;
        let (state, mixer) = without_cartridge_audio(&r)?;
        let (after, frames, audio) = continued(&mut r)?;
        let mut restored = Atari7800Runtime::blank(model);
        restored.restore(&initial)?;
        assert_eq!(restored.snapshot()?, initial);
        assert!(
            continued(&mut restored)? == (after.clone(), frames.clone(), audio.clone()),
            "restored {id}"
        );
        if capture {
            std::fs::write(file("state"), state)?;
            std::fs::write(file("after.state"), after)?;
            std::fs::write(file("frames"), frames)?;
            std::fs::write(file("audio"), audio)?;
            continue;
        }

        // A machine built today differs from the recorded one only in its
        // POKEY's noise and idle paddle inputs.
        let recorded = std::fs::read(file("state"))?;
        let save = legacy::with_unattached_scanner(&recorded, &state, 7);
        let (mut now, then) = (legacy::split(&state), legacy::split(&save));
        assert!(
            legacy::same_but_for_noise(&now, &then),
            "original {id}.state"
        );
        legacy::assert_other_changes_are_refused(&mut now, &then);
        assert!(!now.old_noise && then.old_noise);
        assert_eq!(now.pots.targets, [228; 8]);
        assert_eq!(then.pots.targets, [0; 8]);
        let recorded_frames = std::fs::read(file("frames"))?;
        assert!(frames == recorded_frames, "original {id}.frames");

        // The recorded machine, as versions 7 and 8 saved it, carries its noise
        // tables along, so it must still give the recorded sound.
        let mut version_8 = [&save[..], &mixer].concat();
        version_8[0] = 8;
        for save in [save, version_8] {
            let version = save[0];
            let mut old = Atari7800Runtime::blank(model);
            old.restore(&save)?;
            let (after, frames, audio) = continued(&mut old)?;
            assert!(frames == recorded_frames, "version {version} {id}.frames");
            assert_audio_matches(model, &audio, &std::fs::read(file("audio"))?)?;
            let recorded = std::fs::read(file("after.state"))?;
            let recorded = legacy::with_unattached_scanner(&recorded, &after, 7);
            let (now, then) = (legacy::split(&after), legacy::split(&recorded));
            assert!(
                now.rest[1..] == then.rest[1..],
                "version {version} {id}.after.state"
            );
            assert_eq!(now.pots.targets, [228; 8]);
            assert_eq!(now.pots.latches, then.pots.latches);
            assert_eq!(now.pots.scanning, then.pots.scanning);
        }
    }
    Ok(())
}
#[test]
fn original_version_6_states_and_native_output_continue_identically() {
    all(
        &Path::new(env!("CARGO_MANIFEST_DIR")).join("../../test-data/atari-7800/board-split-v6"),
        false,
    )
    .expect("original complete states and output");
}
#[test]
#[ignore = "DIAGNOSTIC: capture original board states into an explicit empty directory"]
fn capture_original_board_states() {
    let path = PathBuf::from(
        std::env::var_os("EMU198X_ATARI_BOARD_CAPTURE").expect("explicit output directory"),
    );
    std::fs::create_dir(&path).expect("new output directory");
    all(&path, true).expect("capture and immediate restored replay");
}

#[path = "../../../test-data/atari-pokey/legacy-envelope-comparison.rs"]
mod legacy;
