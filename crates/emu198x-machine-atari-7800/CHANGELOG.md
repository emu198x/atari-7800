# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.0.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

## [0.47.6](https://github.com/emu198x/atari-7800/compare/emu198x-machine-atari-7800-v0.47.5...emu198x-machine-atari-7800-v0.47.6) - 2027-01-02

### Added

- *(common-atari-7800)* plug a light gun or a pair of paddles into either port

### Fixed

- *(atari-7800)* run the SuperGame cartridges that came up black or garbled

## [0.47.5](https://github.com/emu198x/atari-7800/compare/emu198x-machine-atari-7800-v0.47.4...emu198x-machine-atari-7800-v0.47.5) - 2027-01-02

### Added

- *(common-atari-7800)* start the console from its own BIOS

### Fixed

- *(atari-7800)* answer RAM at all of its shadow addresses

## [0.47.4](https://github.com/emu198x/atari-7800/compare/emu198x-machine-atari-7800-v0.47.3...emu198x-machine-atari-7800-v0.47.4) - 2027-01-02

### Dependencies

- updated the following local packages: emu198x-common-atari-7800

## [0.47.3](https://github.com/emu198x/atari-7800/compare/emu198x-machine-atari-7800-v0.47.2...emu198x-machine-atari-7800-v0.47.3) - 2026-12-31

### Added

- load Atari 7800 cartridges on the Absolute and Activision boards

## [0.47.2](https://github.com/emu198x/atari-7800/compare/emu198x-machine-atari-7800-v0.47.1...emu198x-machine-atari-7800-v0.47.2) - 2026-12-31

### Fixed

- play a cartridge's POKEY through the console's sound

## [0.47.1](https://github.com/emu198x/atari-7800/compare/emu198x-machine-atari-7800-v0.47.0...emu198x-machine-atari-7800-v0.47.1) - 2026-12-23

### Added

- plug in the second controller

## [0.47.0](https://github.com/emu198x/atari-7800/compare/emu198x-machine-atari-7800-v0.46.2...emu198x-machine-atari-7800-v0.47.0) - 2026-12-18

### Dependencies

- [**breaking**] updated the following local packages: emu198x-common-atari-7800

### Fixed

- Parse canonical A78 v1-v4 headers and use their mapper, RAM, and POKEY
  declarations instead of guessing solely from ROM size.

## [0.2.0](https://github.com/emu198x/emu198x/releases/tag/machine-atari-7800-v0.2.0) - 2026-06-04

### Added

- 6502 group on the shared debug tools (8 machines + Atari 800XL)
- *(borders)* atari-maria — canonical TV-visible 384x288 frame
- extract Atari 7800 ProSystem from donor codebase

### Fixed

- *(7800)* correct MARIA CTRL bit map — games now boot past the black screen
- *(6502)* move items before the test module (clippy items_after_test_module)

### Other

- *(release)* independent per-machine versioning, baseline 0.2.0
- rustfmt the workspace clean
- workspace clippy autofix sweep
