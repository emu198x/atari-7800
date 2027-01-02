# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.0.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

## [0.48.7](https://github.com/emu198x/atari-7800/compare/emu198x-runtime-atari-7800-v0.48.6...emu198x-runtime-atari-7800-v0.48.7) - 2027-01-02

### Added

- *(runtime-atari-7800)* aim a light gun and turn paddles from host input
- *(common-atari-7800)* plug a light gun or a pair of paddles into either port

### Fixed

- *(atari-7800)* run the SuperGame cartridges that came up black or garbled
- *(runtime-atari-7800)* change region without reading a BIOS that isn't wanted

## [0.48.6](https://github.com/emu198x/atari-7800/compare/emu198x-runtime-atari-7800-v0.48.5...emu198x-runtime-atari-7800-v0.48.6) - 2027-01-02

### Added

- *(runtime-atari-7800)* accept the console's BIOS as optional firmware
- *(common-atari-7800)* start the console from its own BIOS

### Fixed

- *(atari-7800)* answer RAM at all of its shadow addresses

## [0.48.5](https://github.com/emu198x/atari-7800/compare/emu198x-runtime-atari-7800-v0.48.4...emu198x-runtime-atari-7800-v0.48.5) - 2027-01-02

### Fixed

- *(atari-7800)* play POKEY's short noise at the right length

## [0.48.4](https://github.com/emu198x/atari-7800/compare/emu198x-runtime-atari-7800-v0.48.3...emu198x-runtime-atari-7800-v0.48.4) - 2026-12-31

### Added

- load Atari 7800 cartridges on the Absolute and Activision boards

## [0.48.3](https://github.com/emu198x/atari-7800/compare/emu198x-runtime-atari-7800-v0.48.2...emu198x-runtime-atari-7800-v0.48.3) - 2026-12-31

### Fixed

- play a cartridge's POKEY through the console's sound

## [0.48.2](https://github.com/emu198x/atari-7800/compare/emu198x-runtime-atari-7800-v0.48.1...emu198x-runtime-atari-7800-v0.48.2) - 2026-12-30

### Performance

- run the Atari 7800 with 4% less processor time

## [0.48.1](https://github.com/emu198x/atari-7800/compare/emu198x-runtime-atari-7800-v0.48.0...emu198x-runtime-atari-7800-v0.48.1) - 2026-12-23

### Added

- plug in the second controller

### Fixed

- ignore input for ports the 7800 does not have

## [0.48.0](https://github.com/emu198x/atari-7800/compare/emu198x-runtime-atari-7800-v0.47.0...emu198x-runtime-atari-7800-v0.48.0) - 2026-12-22

### Added

- [**breaking**] move the runtime to shell 0.45

## [0.47.0](https://github.com/emu198x/atari-7800/compare/emu198x-runtime-atari-7800-v0.46.2...emu198x-runtime-atari-7800-v0.47.0) - 2026-12-18

### Added

- [**breaking**] show the Atari 7800 in all 256 of MARIA's colours

## [0.2.0](https://github.com/emu198x/emu198x/releases/tag/runtime-atari-7800-v0.2.0) - 2026-06-04

### Added

- 6502 group on the shared debug tools (8 machines + Atari 800XL)
- *(parity)* Atari 5200 / 7800 / 800XL operational parity

### Other

- *(release)* independent per-machine versioning, baseline 0.2.0
- rustfmt the workspace clean
