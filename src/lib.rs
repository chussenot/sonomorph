//! Sonomorph: a synthesis engine. It renders scores to audio, and it can be
//! played live, note by note and knob by knob.
//!
//! A program can also embed its sound: its scores are rendered to samples
//! **at build time**, embedded in the binary, and mixed **at run time** by
//! a callback that never allocates or blocks. Rendering and playback are
//! separate features, so a build script that renders needs no audio device
//! and a program that plays needs no C compiler.
//!
//! # Engines
//!
//! - [`chip8`]: an 8-bit-style synthesizer (square, pulse, triangle and
//!   noise voices, FX buses, a small reverb) that renders the ABC notation
//!   dialect of the Electric Pulse engine. Its samples are stored as 8-bit
//!   mu-law, one byte a sample.
//!
//! - [`advanced`]: a studio that renders `.score` files
//!   with a sampled orchestra and analog-style synths, through buses,
//!   reverbs, delays and a limiter, in float stereo. It renders offline,
//!   or plays live on the audio device. Its music is stored as QOA and
//!   decoded as it plays.
//!
//! # Features
//!
//! | Feature | Adds | Needs |
//! |---|---|---|
//! | `render` | [`chip8::render_file`], the C engine | a C compiler |
//! | `render-advanced` | `advanced::render_score`, the studio | a C compiler |
//! | `output` | [`chip8::Output`], the mixer on an audio device; [`output::Mix`], a program's own | ALSA headers on Linux |
//!
//! The mixer ([`chip8::Mixer`]) and the codec ([`chip8::mulaw`]) are pure
//! Rust and always available. See `docs/getting-started.md` for a build
//! script that renders a program's cues and the code that plays them.
//!
//! # Compatibility
//!
//! Five programs ship both engines. What they name is stable: additions
//! only in a minor release, a rename keeps the old path, and a render
//! never changes under an existing score. The enums marked
//! `#[non_exhaustive]` may gain variants; `Command` and `advanced::Clip`
//! may not without a migration line. `docs/compatibility.md` has the
//! tiers and the release rules.

#![warn(missing_docs)]

pub mod advanced;
pub mod chip8;
mod mix;
#[cfg(feature = "output")]
pub mod output;
