---
title: Getting started
description: Add Sonomorph to a program, render scores in build.rs, and play them.
---

# Getting started

A program that embeds its sound uses Sonomorph twice: once in its build
script, to render, and once in its code, to play. To play the engine live
instead, see [the advanced engine](advanced.md).

## 1. Choose the features

Nothing is on by default. Ask for each half where it is needed.

| Feature | Adds | Needs | Goes in |
|---|---|---|---|
| `render` | `chip8::render_file`, `chip8::render_file_u8`, `chip8::Song` | a C compiler | `[build-dependencies]` |
| `render-advanced` | `advanced::render_score`, `advanced::Studio`, the instrument library | a C compiler | `[build-dependencies]` |
| `output` | `chip8::Output`, `advanced::Output`: a mixer on the default audio device | ALSA headers on Linux (`libasound2-dev`) | `[dependencies]` |
| `jam` | `chip8::JamSession`: endless seeded variations on a score | as `render` | where the variations play |
| `midi` | `chip8::export_midi`: a score as a Standard MIDI File | as `render` | where the export runs |
| `render-advanced` + `output` | `advanced::LiveOutput`: the studio played live on the device | both | `[dependencies]` |
| (always) | `chip8::Mixer`, `chip8::mulaw`, `advanced::Mixer`, `advanced::qoa`, `advanced::fold_effect` | nothing | either |

```toml
[dependencies]
sonomorph = { git = "https://github.com/chussenot/sonomorph", features = ["output"] }

[build-dependencies]
sonomorph = { git = "https://github.com/chussenot/sonomorph", features = ["render"] }
```

With Cargo's feature resolver (edition 2021 and later), the build
dependency's `render` never reaches the program's binary.

Depend on the crate by git. With its orchestral samples it is too large
for crates.io.

## 2. Render in `build.rs`

```rust
use sonomorph::chip8::{mulaw, render_file};

fn main() {
    let out = std::path::PathBuf::from(std::env::var("OUT_DIR").unwrap());
    println!("cargo:rerun-if-changed=audio");
    for name in ["jump", "fanfare", "theme"] {
        let samples = render_file(format!("audio/{name}.abc"), 22_050).unwrap();
        let bytes: Vec<u8> = samples.into_iter().map(mulaw::encode).collect();
        std::fs::write(out.join(format!("{name}.ulaw")), bytes).unwrap();
    }
}
```

Render at 22,050 Hz: it is the rate the mixer expects by default
(`MixerConfig::sample_rate`).

## 3. Name the sounds and play them

```rust
use sonomorph::chip8::{Command, Output, Sound};

#[derive(Clone, Copy, PartialEq)]
enum Cue { Jump, Fanfare, Theme }

impl Sound for Cue {
    fn pcm(self) -> &'static [u8] {
        match self {
            Cue::Jump => include_bytes!(concat!(env!("OUT_DIR"), "/jump.ulaw")),
            Cue::Fanfare => include_bytes!(concat!(env!("OUT_DIR"), "/fanfare.ulaw")),
            Cue::Theme => include_bytes!(concat!(env!("OUT_DIR"), "/theme.ulaw")),
        }
    }
    // New music waits for the fanfare to finish.
    fn holds_music(self) -> bool { self == Cue::Fanfare }
}

let audio = Output::<Cue>::open(); // Err on a headless machine: play silent
if let Ok(audio) = &audio {
    audio.send(Command::Music(Some(Cue::Theme)));
    audio.send(Command::Play { sound: Cue::Jump, gain: 1.0, pan: -0.3, pitch: 1.0, duck: 0.0 });
}
```

`Output` plays until it is dropped. `send` never blocks.

[The chip8 engine](chip8.md) lists every command and what the mixer
guarantees.

## The advanced engine

The shape is the same; the calls differ.

```rust
// build.rs, with the `render-advanced` feature
let render = sonomorph::advanced::render_score("audio/theme.score", None).unwrap();
std::fs::write(out.join("theme.qoa"), render.to_qoa()).unwrap();
```

In the program, implement `advanced::Sound` and return
`Clip::Qoa(include_bytes!(...))`. See [The advanced engine](advanced.md).

## Hear a score without writing a program

`sonomorph-render` renders a score to a file:

```sh
cargo install --git https://github.com/chussenot/sonomorph \
    --features render,render-advanced sonomorph-render

sonomorph-render tests/probes/chord.abc chord.wav      # chip8, mono
sonomorph-render theme.score theme.wav                 # studio, stereo
```

| Input | Output extensions | Default rate |
|---|---|---|
| `.abc` | `.wav` (16-bit), anything else: raw signed 16-bit little-endian | 22,050 Hz |
| `.score` | `.wav`, `.qoa`, `.f32` (raw float), anything else: raw 16-bit | the score's own (48,000 Hz) |

A third argument sets the sample rate.

### Measure a render from a script

`--measure` prints what a preview script would otherwise compute from the
file, one `key value` a line on stdout, from the render itself before any
quantization. The output file is optional with it.

```sh
sonomorph-render --measure theme.score            # print only
sonomorph-render --measure theme.score theme.wav  # and write the file
```

| Key | What it is |
|---|---|
| `frames`, `channels`, `rate`, `seconds` | The render's size |
| `peak_dbfs` | The sample peak; above 0, a 16-bit file clips |
| `rms_dbfs` | The integrated RMS |
| `full_scale` | How many samples reach full scale |
| `sounding_secs` | Until the last sample above -60 dBFS: a one-shot's audible length |
| `loop` | `1` for `loop on`, `0` otherwise; only for a `.score` |
| `seam_jump` | The wrap, last frame to first: the largest jump on a channel against the 99.9th percentile of the piece's own frame-to-frame steps. Around 1 is a step the piece takes anyway; far above it, a click |
| `seam_level_db` | The level of the first second against the last, in dB |
| `rms_dbfs_quarters` | The RMS of every quarter second, comma-separated |

Two examples run the whole pipeline in one process:

```sh
# Render an ABC score and play it.
cargo run --example play --features render,output -- tests/probes/chord.abc

# Play the studio live: eight bars, every note sent as it is due.
cargo run --release --example live --features render-advanced,output
```
