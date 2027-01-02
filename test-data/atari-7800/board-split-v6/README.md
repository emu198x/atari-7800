# Original atari-7800 version-6 continuations

Captured before owner extraction from the original engine/runtime at
`056bf9b7f`. The Atari 2600 profile-clock correction changes only metadata;
these original state and output files also replay after that correction.
The private test recipe is `emu198x-runtime-atari-7800/src/board_baseline_tests.rs`.
Every cartridge is project-owned synthetic input.

The frames and states were regenerated with `emu198x-atari-maria` 0.2.0,
whose palette has all 256 colours, and with the cartridge's fill colour moved
from `$A2` to `$93` to stay blue under it. Before that, the new code with the
old colours and cartridge reproduced every original file byte for byte.

Each case freezes complete initial/continued state, all pixels, dimensions,
formats, signal metadata and timestamps of three actual native frames, and
host audio packet timestamps/rates/channels plus every float sample bit.
Input/control and RAM state is live; instruction stepping leaves a partial
raster/native audio phase. The host timestamp is aligned to the actual core
clock before capture. Original and restored execution must match the same
whole outputs. Captures refuse an existing output directory; normal replay
fails on missing fixtures.

Both regions include active MARIA display-list DMA, controller/console input,
RAM, TIA audio and a header-selected cartridge POKEY at $4000. The audio file
also records the POKEY native sample bits drained after those three fields;
the runtime did not mix them into its host packets then. It does now, so the
test checks the POKEY samples bit for bit, then takes them out of the mix and
checks that the recorded TIA level is left. The audio files are unchanged.

POKEY 0.1.4 corrected the two short noise tables and 0.1.5 stores the paddle
scan differently, so a machine built today no longer equals these files byte
for byte. The replay makes two comparisons. A new machine must match the
recorded one everywhere but the noise, the sound that follows from it and the
paddle inputs, and must draw the recorded frames. The recorded machine, in the
forms versions 7 and 8 saved it, must load and continue to the recorded
frames, sound and final state. A save carries its noise tables, which is why
the sound still matches. The files are unchanged.

- `atari-7800-ntsc.after.state`: SHA-256 `6a16c023067d1c9b77c9fc60e883947513986545f6948d02f7db6875ba66c85b`
- `atari-7800-ntsc.audio`: SHA-256 `8ba04d5e912f9d191291512dfe3061f2b61e90a62754fa20eb651e4fd918dd74`
- `atari-7800-ntsc.frames`: SHA-256 `732ff83089ab379542bd5044b2cd4cdcd0f08fe54730ebcd7d3ee29df1685685`
- `atari-7800-ntsc.state`: SHA-256 `589388472fa7cab5d76286f998b60db034dae0e1ce1d418ec6a1b5e6b7f86cd7`
- `atari-7800-pal.after.state`: SHA-256 `5ee32d02e7e80e269d0df1cc32b89c6049c35415365929ac4cb88950958566eb`
- `atari-7800-pal.audio`: SHA-256 `8fa165110cf7e2798741f243d2893c562edd93fd38f044dacc23e873863081d4`
- `atari-7800-pal.frames`: SHA-256 `8b7e44426755e5c04626628203e9d3282a4a3899e945d1921d496005673cccb3`
- `atari-7800-pal.state`: SHA-256 `f0adcb401dd4c5ca168cb2550e38f7886af43b5c296d10a6d013476f5c9b6244`
