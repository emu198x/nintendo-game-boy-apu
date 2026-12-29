# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.0.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

## [0.1.4](https://github.com/emu198x/nintendo-game-boy-apu/compare/emu198x-nintendo-game-boy-apu-v0.1.3...emu198x-nintendo-game-boy-apu-v0.1.4) - 2026-12-29

### Performance

- run the APU to its next sample or sequencer step

## [0.1.3](https://github.com/emu198x/nintendo-game-boy-apu/compare/emu198x-nintendo-game-boy-apu-v0.1.2...emu198x-nintendo-game-boy-apu-v0.1.3) - 2026-12-23

### Fixed

- start, restart and change the sound channels on the right cycle

## [0.1.2](https://github.com/emu198x/nintendo-game-boy-apu/compare/emu198x-nintendo-game-boy-apu-v0.1.1...emu198x-nintendo-game-boy-apu-v0.1.2) - 2026-12-22

### Added

- report channel levels and miss a step when powered on late

## [0.1.1] - 2026-11-30

### Changed

- Released from its own repository, [emu198x/nintendo-game-boy-apu](https://github.com/emu198x/nintendo-game-boy-apu), with its history. No change to the code.

## 0.1.0

### Added

- First release under the `emu198x-nintendo-game-boy-apu` name. Until now the crate was
  `nintendo-game-boy-apu`, versioned with the Emu198x suite and unpublished; the entries below are from that name.

## [0.2.0](https://github.com/emu198x/emu198x/releases/tag/nintendo-game-boy-apu-v0.2.0) - 2026-06-04

### Other

- *(release)* independent per-machine versioning, baseline 0.2.0
- Open Emu198x for public release
- Apply cargo fmt across in-tree edits + refresh Cargo.lock
- directed-test passes on actionable workspace gaps
- add native apu channel controls
- Add Game Boy skipped boot profiles
- Improve Game Boy mooneye baseline
- Add nintendo-game-boy-apu crate — Phase 1 step 5
