# Changelog

## Unreleased

- Reskinned the desktop UI with crug's skeuomorphic controls: machined modules, a backlit transport readout, skinned performance pads with strike-height velocity, a colour-coded drum grid, meter-faders in the mixer, and EQ/dynamics/tone modules with a compressor curve in Channel FX.
- Kit tab: a playable overhead picture of the kit (`assets/kit/overhead.png`) with clickable zones mapped onto it (default view, pads one click away). Snare rim and shell, hi-hat edge/middle/bell and pedal, and ride bell have their own articulations; pieces light up on hits and during playback. Quick trackpad taps on the kit and pads now always register.
- Updated eframe to 0.38 (required by crug). crug is a path dependency at `../crug`.

## 0.1.0 — 2026-11-21

First native Rust/Soniclaw edition: original factory content and groove library, sample playback, native pads/editor/song/mixer, MIDI input/overdub, portable projects, custom recording imports and shared-engine WAV/MIDI exports. This standalone edition is separate from the JUCE version. See [release notes](docs/releases/v0.1.0.md) for compatibility and validation scope.
