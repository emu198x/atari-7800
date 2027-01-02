# atari-7800

The Atari 7800 ProSystem as Rust crates you can use on their own: its shared
wiring, the NTSC and PAL boards, and a headless runtime.

| Crate | What it is | Registry |
|---|---|---|
| [`emu198x-common-atari-7800`](https://github.com/emu198x/atari-7800/tree/main/crates/emu198x-common-atari-7800) | The shared wiring and state: 6502C, MARIA, RIOT, TIA audio, RAM and cartridge | [crates.io](https://crates.io/crates/emu198x-common-atari-7800) |
| [`emu198x-machine-atari-7800`](https://github.com/emu198x/atari-7800/tree/main/crates/emu198x-machine-atari-7800) | The fixed NTSC board over the common crate | [crates.io](https://crates.io/crates/emu198x-machine-atari-7800) |
| [`emu198x-machine-atari-7800-pal`](https://github.com/emu198x/atari-7800/tree/main/crates/emu198x-machine-atari-7800-pal) | The fixed PAL board over the common crate | [crates.io](https://crates.io/crates/emu198x-machine-atari-7800-pal) |
| [`emu198x-runtime-atari-7800`](https://github.com/emu198x/atari-7800/tree/main/crates/emu198x-runtime-atari-7800) | Family profiles, input mapping, snapshots and the headless runtime | [crates.io](https://crates.io/crates/emu198x-runtime-atari-7800) |

Part of [Emu198x](https://emu198x.github.io/), a family of cycle-accurate
retro-computing emulators. The Atari 7800 binary and the browser fleet use
these crates.

## What it models

This repository is a whole machine, not a chip. The chips come from their own
crates: [MARIA](https://github.com/emu198x/atari-maria),
[TIA](https://github.com/emu198x/atari-tia),
[POKEY](https://github.com/emu198x/atari-pokey), the
[6502](https://github.com/emu198x/mos-6502) and the
[RIOT](https://github.com/emu198x/mos-riot-6532). Their accuracy is
described in their own repositories. This repository adds the wiring.

- **`emu198x-common-atari-7800`:** the memory map (4 KB of RAM at
  `$1800-$27FF` with its shadows in zero page, the stack and up to `$3FFF`,
  TIA, MARIA and RIOT registers, cartridge from `$4000`), the clock, the cartridge and the
  controller inputs. The native oscillator (14.32 MHz NTSC, 14.19 MHz PAL)
  drives the loop. MARIA advances every period and gives the CPU its variable
  clock, the TIA ticks every fourth period and the RIOT follows CPU phase 2.
  A raster line is 908 periods. WSYNC drives RDY, and the CPU samples HALT
  separately from releasing and reclaiming the shared bus.
- **TIA in 7800 mode:** audio, the controller buttons, the light gun's sensor
  and the paddles. MARIA does all the video.
- **Cartridges:** A78 images are configured from their header: flat ROM,
  SuperGame banking with its RAM and ExROM options and its nine-bank board
  (*Alien Brigade* and *Crossbow*), the Absolute board (*F-18
  Hornet*), the Activision board (*Double Dragon* and *Rampage*), and a POKEY
  on the cartridge at `$0440`, `$0450`, `$0800` or `$4000`. Headerless dumps
  fall back on size, for flat ROM and the original SuperGame mapper.
- **Two orders of Activision image:** A78 files usually swap the two 8 KB
  halves of each bank compared with the cartridge's own ROM chip. The crate
  reads both. It looks for the signature the console's BIOS checks at
  `$FFF8-$FFF9` to tell them apart, and assumes the usual file order if that
  doesn't settle it.
- **`emu198x-machine-atari-7800` and `-pal`:** one fixed board each. A board
  refuses a state saved from the other.
- **`emu198x-runtime-atari-7800`:** the two profiles, input mapping for two
  two-button controllers and the console switches, a snapshot format and a runtime that produces frames
  and audio packets for a host.

The two boards are the NTSC and PAL machines. The source makes no distinction
between revisions of the 7800 or its chips, and I have not checked whether
any revision behaves differently.

## Light guns and paddles

Both controller ports start with a ProLine controller. `set_port_device` puts
an XG-1 light gun or a pair of paddles in one instead, and the choice outlasts
resets, cartridges and region changes. Nothing else plugs one in, so a mouse or
an analogue stick changes nothing until a host asks for it.

- **Light gun:** the sensor watches each pixel as MARIA draws it and pulls the
  port's button line low for 8.9 us, 7.8 us later. The trigger is on the
  joystick's up line, which reads as held until the trigger is pulled. I have
  shot targets with it in *Alien Brigade*, *Barnyard Blaster*, *Crossbow*,
  *Meltdown* and *Sentinel*.
- **Paddles:** the four lines charge as they do in Emu198x's 2600, in 7800
  mode and in 2600 mode. With a joystick plugged in they never charge.

## Starting from the console's own BIOS

The machine starts a cartridge directly unless you give it a BIOS dump. With
one, `power_on_with_bios` in the board crates or the optional firmware
`atari-7800-bios` in the runtime starts it as the console does: at the BIOS's
reset vector, with MARIA off, the BIOS at `$8000-$FFFF` and `INPTCTRL`
unlocked. No dump is included.

| Region | Size | SHA-1 | What it does |
|---|---|---|---|
| NTSC | 4 KB | `d9d134bb6b36907c615a594cc7688f7bfcef5b43` | Shows the Atari logo while it checks the cartridge's signature |
| NTSC | 16 KB | `14584b1eafe9721804782d4b1ac3a4a7313e455f` | As the PAL one below. MAME marks it as a prototype, with a question mark |
| PAL | 16 KB | `5a140136a16d1d83e4ff32a19409ca376a8df874` | Starts a 7800 cartridge at once, and its built-in *Asteroids* with an empty slot |

The BIOS makes its own decisions: nothing here checks a signature or keeps a
list of games. It puts the console in 2600 mode for a 2600 cartridge, for one
that fails its check and, on NTSC, for an empty slot. The CPU and the sound
then carry on with the 2600's memory map, but **the screen is black**, because
this machine has no 2600 picture. The runtime's `console.mode` query then says
`2600`.

The mapping comes from the consoles' schematics (Atari, C025231-001 revision
A, 1984; Atari Japan, C070854 revision 2, 1986):

- `INPTCTRL` is a six-bit latch. D0 locks it, D1 enables MARIA, D2 selects the
  cartridge instead of the BIOS and D3 is for the TIA's picture.
- A write to any TIA register reaches it, not only one to `$01`.
- The BIOS is selected by A15 alone, so a 4 KB part repeats eight times.
- Two of its bits keep `HALT` from the CPU until the second write.
- Only the power switch clears it. The console's Reset switch is an input the
  game reads, so the emulator's reset is a power cycle.

GCC's *GCC1702B Maria Chip Acceptance Specification* gives the rest: with its
enable pin low, MARIA is held in reset without video, runs the CPU at 1.19 MHz
and decodes the 2600's memory map.

## Using it

```rust
use emu198x_machine_atari_7800::Atari7800;

// A 32 KB cartridge of NOPs whose vectors point at $8000.
let mut rom = vec![0xEA; 32768];
rom[..3].copy_from_slice(&[0x4C, 0x00, 0x80]);
for vector in [0x7FFA, 0x7FFC, 0x7FFE] {
    rom[vector..vector + 2].copy_from_slice(&[0x00, 0x80]);
}

let mut machine = Atari7800::new(rom).expect("a valid cartridge");
for _ in 0..3 {
    machine.run_native_frame();
}
println!(
    "{} x {} pixels",
    machine.framebuffer_width(),
    machine.framebuffer_height()
);
```

The API documentation is on docs.rs for
[the common crate](https://docs.rs/emu198x-common-atari-7800),
[the NTSC board](https://docs.rs/emu198x-machine-atari-7800),
[the PAL board](https://docs.rs/emu198x-machine-atari-7800-pal) and
[the runtime](https://docs.rs/emu198x-runtime-atari-7800).

## How it is checked

The tests are in each crate's `tests/` folder and source files. The machine
crates have only a few tests, which boot the board and check its state. The tests name no
hardware source of their own, so most rows say what the test does.

| Area | Crate | What it checks |
|---|---|---|
| Boots, reads its reset vector, walks a display list list over DMA and draws a frame, on project-owned synthetic cartridges | common, runtime, both boards | The tests' own expectations. They need no firmware or commercial cartridge |
| Boot of a real cartridge | common | The test is `#[ignore]`d and needs a cartridge you supply; it checks that the frame shows several colours, as a sign the display list is walked |
| The BIOS's mapping, lock, memory maps and hand-over, with saves, resets and region changes | common, runtime | The schematics and GCC's specification, on a BIOS written for the tests |
| Atari's own BIOS: the logo, a signed cartridge, one with a changed signature, and PAL *Asteroids* | common | The tests are `#[ignore]`d and need the dumps and a cartridge. They check the pictures' colours and the mode the BIOS chose |
| Display list interrupts reach an executed handler and the pixels | common | The tests' own expectations |
| Frozen state and output of the original engine (frames, audio samples, state) for both regions | runtime | Captures taken from the engine before this repository was split out, at commit `056bf9b7f`. This guards against change; it is not a comparison with hardware |
| Absolute and Activision banking: every window through every bank, which writes switch, and a program that switches banks on both consoles, with save, restore and reset | common, runtime | The tests' own expectations, on synthetic images whose every 8 KB block holds its own number |
| Host audio packet rate against native sample production | runtime | The test's own arithmetic |
| Snapshot round trips and restore across regions | runtime, boards | The tests' own expectations |
| TIA audio and fire-button reads | common | The code says it is ported from MAME's `a7800` |

No test here compares the machine with a recording from a real 7800.

## Known accuracy bugs

Every Emu198x chip shares one issue tracker, in the
[emulator's repository](https://github.com/emu198x/emu198x/issues?q=is%3Aissue%20is%3Aopen%20label%3Achip%3Aatari-7800),
where this repository's issues carry the `chip:atari-7800` label. This list
was last checked against it on 10 December 2026.

- **A zip file is loaded as the cartridge.** Given a `.zip` holding one
  cartridge, the 7800 treats the zip's own bytes as the cartridge, exits 0 and
  shows striped garbage. Other machines open the archive or refuse it.
  ([emu198x#2639](https://github.com/emu198x/emu198x/issues/2639))

## Uncertainties

These are places where I don't know that the machine is right.

- **How loud a cartridge's POKEY is.** Each board joins the cartridge's audio
  pin to the TIA through resistors, and the mix follows them: the cartridge gets
  73% on NTSC (6.8 k against 18 k, Atari drawing C025231-001 revision A, 1984)
  and 50% on PAL (6.8 k each, Atari Japan drawing C070854 revision 2, 1986). I
  found no source for how far the POKEY swings its pin, so the crate assumes the
  same swing as the TIA. The small bass loss in the coupling capacitors is left
  out.

- **What a plain SuperGame cartridge has at `$4000`.** When the header names
  nothing there, the last 16 KB bank but one answers. I found no published
  drawing of the board, but the games need it. With nothing there, *Basketbrawl*,
  *Meltdown*, *Midnight Mutants*, *Scrapyard Dog* and *Xenophobe* show a black
  screen, and others draw blocks for their lettering and figures.
- **The Absolute and Activision boards.** I found no published hardware
  document for either, and no game for them has been run here. The windows and
  bank numbers are where every independent implementation I compared agrees.
  They differ on which other writes switch banks. The crate takes only the
  writes they share: 1 or 2 to `$8000` on the Absolute board, and any value to
  `$FF80-$FF8F` on the Activision board. The Activision board may answer
  anywhere from `$E000` up. Bank 0 at power-on is also an assumption.
- **How an XG-1 sees.** I found no measurement of one. Its trigger and sensor
  lines are documented, but the delay, and how much of the screen it sees, come
  from where Atari's own games put their shots. They disagree by up to 24
  framebuffer pixels across and 25 lines down, so a shot can land a little off
  the aim: about 14 lines high in the NTSC *Sentinel* prototype, and within 11
  in the other games. The pulse length is a light pen's.
  ([emu198x#438](https://github.com/emu198x/emu198x/issues/438))
- **Input latches.** `INPT4` and `INPT5` always show the line as it is. The
  TIA can hold a low reading when `VBLANK` bit 6 is set, and that isn't
  modelled.
- **MARIA timing.** DMA timing has been compared with another implementation,
  not with a hardware-qualified timing ROM, and NMI timing has not been
  measured across production revisions. The machine inherits both, and
  there is no independent per-line comparison of its output.
  ([emu198x#196](https://github.com/emu198x/emu198x/issues/196),
  [emu198x#197](https://github.com/emu198x/emu198x/issues/197),
  [emu198x#431](https://github.com/emu198x/emu198x/issues/431))
- **Where the PAL picture sits vertically.** The PAL offset in MARIA uses an
  estimate and has not been measured on PAL hardware.
  ([emu198x#2533](https://github.com/emu198x/emu198x/issues/2533))
- **NMI delivery.** A comment in the common crate says physical NMI pulse
  timing and variable-clock POKEY integration "remain open" and that the NMI
  seam "still samples events once per line". I have not confirmed that this
  is still true.
- **The frozen captures.** They fix what the engine did before the split. They
  say nothing on whether that was right.

## Not modelled

- **Other cartridge boards.** A78 images that ask for these are refused, with
  an error that names what is missing: Souper, bankset ROM, banked, mirrored
  or HALT-banked RAM, SuperGame ROMs over 128 KB apart from the nine-bank
  board, EXRAM, RAM on an unbanked cartridge, two POKEYs, and the version 4
  header's ADPCM, COVOX and YM2151 audio. An older header's YM2151 bit is
  ignored, so that game runs without the chip's sound.
- **A second controller, keypad and console accessories.** Only the first
  controller is exposed.
  ([emu198x#434](https://github.com/emu198x/emu198x/issues/434))
- **The few cycles around MARIA being switched on.** The CPU carries on at
  once. I found no measurement of the real delay.
- **`WSYNC` while MARIA is off.** The TIA's own one doesn't stop the CPU, so a
  program in 2600 mode runs without line timing.
- **The High Score Cartridge.**
  ([emu198x#437](https://github.com/emu198x/emu198x/issues/437))
- **The 7800's Atari 2600 picture.** The BIOS can choose 2600 mode, but the
  screen is then black. Emu198x has a separate 2600 emulator.
  ([emu198x#2533](https://github.com/emu198x/emu198x/issues/2533))

## Reporting a difference from real hardware

Open an issue on
[emu198x/emu198x](https://github.com/emu198x/emu198x/issues/new/choose),
whether you use these crates on their own or inside the emulator. This
repository takes pull requests but not issues, so that every report is in
one place and nobody has to know which chip is at fault before filing.

The most useful reports name the 7800 model and its region, include the
cartridge or program, and say what real hardware does and how you know: a
manual page, a recording, or a test from a suite.

## Contributing

See the [contributing guide](https://github.com/emu198x/.github/blob/main/CONTRIBUTING.md).
A fix should cite the hardware source it follows and come with a test that
fails without it.

## Releases and licence

Each crate is versioned on its own and bumps only when it changes; see the
changelogs in the
[machine](https://github.com/emu198x/atari-7800/blob/main/crates/emu198x-machine-atari-7800/CHANGELOG.md)
and
[runtime](https://github.com/emu198x/atari-7800/blob/main/crates/emu198x-runtime-atari-7800/CHANGELOG.md)
crate folders. Releases go through release-plz: merging its release pull
request tags each changed crate and publishes it.

Licensed GPL-2.0-or-later.
