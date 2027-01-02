# Changelog

All notable changes to this project are documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [0.2.1](https://crates.io/crates/braid-mvg/0.2.1) - 2027-01-02

### Fixed
- *(braid-mvg)* restore docs.rs builds and check them in CI (Codex GPT-6)

## [0.2.0](https://github.com/strawlab/strand-braid/compare/braid-mvg/0.1.0...braid-mvg/0.2.0) - 2027-01-01

### Added
- *(deps)* [**breaking**] update workspace to nalgebra 0.35
- *(braid-mvg)* flag skewed calibrations and warn about them (Claude Opus 5.5)

### Changed
- adopt opencv-ros-camera 0.18 (Claude Opus 5.5)

### Dependencies
- *(deps)* update rerun to 0.45
- *(deps)* replace serde_yaml with serde-saphyr (Claude Fable 5.2)

### Fixed
- fix descriptions from copilot
- fix rustc/cargo 1.100 warnings (Claude Opus 5.5)
- [**breaking**] refuse distortion models a format cannot hold (Claude Opus 5.5)

### Other
- update to nalgebra 0.34
- annotate mini-arena images
- update rerun to 0.28
- make rerun optional
- automated clippy fixes
- cargo fmt
- run 'cargo fix --workspace --edition'
- migrate to edition 2024
- run cargo clippy --fix
- update Cargo.toml to include rust-version
- remove 'allow' attributes
- cargo fmt
- add description to all 71 workspace packages that were missing one
- remove MSRV bounds
- port of MultiCamSelfCal to rust
- Fix clippy warnings across workspace [claude-opus-4-8]
- Relicense to MIT OR Apache-2.0 and enforce SPDX headers in CI [Claude Opus 4.8]
- adopt std APIs stabilized in Rust 1.91 through 1.100 (Claude Fable 5.2)
- remove leftover extern crate declarations (Claude Fable 5.2)
- expect lints rather than allowing them, and drop four stale allows (Claude Fable 5.2)
- serialize a calibration before creating its file (Claude Fable 5.2)
- Use eyre directly throughout the workspace (Codex GPT-6)
- propagate errors from camera and calibration tests (Codex GPT-6)
- propagate camera fixture errors in projection tests (Codex GPT-6)
