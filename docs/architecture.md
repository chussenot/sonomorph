---
title: Architecture
description: How the crate is layered, what each feature compiles, and how audio reaches the device.
---

# Architecture

Sonomorph is three layers. Each one can be used without the one above it.

```mermaid
flowchart TB
    subgraph c["C engines (build time only)"]
        chip8c["engine/chip8<br/>ABC synthesizer"]
        studioc["engine/advanced<br/>the studio"]
        vendor["engine/vendor<br/>dr_flac, qoa"]
    end
    subgraph ffi["Safe wrappers (Rust, FFI)"]
        render8["chip8: render_file, Song,<br/>JamSession, export_midi"]
        renderA["advanced: render_score, Studio"]
    end
    subgraph pure["Pure Rust (always compiled)"]
        mix8["chip8::Mixer, mulaw"]
        mixA["advanced::Mixer, qoa, fold_effect"]
    end
    dev["device.rs<br/>one cpal output stream"]

    chip8c --> render8
    studioc --> renderA
    vendor --> studioc
    render8 -- "samples" --> mix8
    renderA -- "samples" --> mixA
    mix8 --> dev
    mixA --> dev
    renderA -- "LivePlayer" --> dev
```

| Layer | Language | Runs | Compiled when |
|---|---|---|---|
| Engines | C99 | In a build script, or in a tool | `render`, `render-advanced` |
| Wrappers | Rust over FFI | Same | Same |
| Mixers and codecs | Rust, no dependency | In the program's audio callback | Always |
| Device | Rust over `cpal` | In the program | `output` |

## Repository map

| Path | Holds |
|---|---|
| `build.rs` | Compiles the C engines into static libraries with `cc` |
| `engine/chip8/` | The chip8 engine (Electric Pulse, as BRYX forked it) |
| `engine/advanced/` | The studio: `.score` parser, synth, sampler, effects |
| `engine/vendor/` | `dr_flac.h` (decodes the samples), `qoa.h` (encodes renders) |
| `library/` | The instrument library: `.inc` palettes, SFZ maps, FLAC samples |
| `src/chip8/` | chip8's wrappers, mu-law codec, mixer and output |
| `src/advanced/` | The studio's wrappers, QOA decoder, mixer, live player and outputs |
| `src/device.rs` | The audio device both engines share |
| `src/bin/sonomorph-render.rs` | The command-line renderer |
| `tests/` | Integration tests, and `tests/probes/`: one small score per engine feature |

## What each feature compiles

`build.rs` builds one static library per engine. Each `mod` in `src/` is
gated on the feature that needs it.

| Feature | C built by `build.rs` | Rust modules it turns on |
|---|---|---|
| (none) | nothing | `chip8::{mixer, mulaw}`, `advanced::{mixer, stream, qoa, effect}` |
| `render` | `libsonomorph_chip8.a` from `engine/chip8/` | `chip8::{render, song}` |
| `jam` | adds `audio_jam.c` | `chip8::jam` |
| `midi` | adds `midi_export.c` | `chip8::midi` |
| `render-advanced` | `libsonomorph_studio.a` from `engine/advanced/` | `advanced::{render, studio, live}` |
| `output` | nothing (links `cpal`) | `device`, `chip8::output`, `advanced::output` |
| `render-advanced` + `output` | both of the above | `advanced::live_output` |

Both libraries are built as ISO C99 with `_DEFAULT_SOURCE` and
`_XOPEN_SOURCE=600`, at `-O2` whatever the Cargo profile. These are the
flags BRYX built with, so a score renders the same samples here. A build
dependency is unoptimized by default; the fixed `-O2` keeps renders fast
anyway.

## From a score to the speaker

```mermaid
sequenceDiagram
    participant B as build.rs
    participant E as Engine (C)
    participant G as Program thread
    participant C as Audio callback

    B->>E: render_file / render_score
    E-->>B: samples
    B->>B: encode, write to OUT_DIR
    Note over B,G: include_bytes! embeds the result
    G->>C: Command (channel, never blocks)
    loop every device buffer
        C->>C: drain commands
        C->>C: mixer.render
    end
```

Rendering crosses the FFI boundary once per score. The wrapper copies the
engine's `malloc`ed buffer into a `Vec` and frees it. Nothing C-owned
outlives the call, except a `Studio` or a `JamSession`, which close their
handle on drop.

## The audio device

`src/device.rs` is the only code that touches `cpal`. It opens the default
output device and runs anything that implements its `Mix` trait:

| `Mix` implementor | Commands arrive by |
|---|---|
| `chip8::Mixer` | the device's channel, drained once a buffer |
| `advanced::Mixer` | the same |
| `advanced::LivePlayer` | its own bounded queue, drained before each block of 32 frames |

Opening goes in this order:

1. Find the default device and its default configuration.
2. Build the mixer **for the device's sample rate**. The mixers resample
   as they play, so a program never resamples.
3. Build the stream for the device's sample format (`f32`, `i16`, `u16` or
   `i32`). The mixer always writes `f32`; the callback converts.
4. Start playback. Dropping the handle stops the sound.

The callback does three things: drain the command channel with
`try_recv`, render into a scratch buffer, convert into the device's
buffer. The scratch buffer grows once, to the device's buffer size.

A missing device is an ordinary error (`OutputError::NoDevice`). A program is
expected to carry on silent.

## Threads

| Thread | Owns | May block |
|---|---|---|
| Build script (any number) | Each render's own heap state | Yes |
| Program | The `Output` handle, a `Sender` of commands | Yes; `send` itself does not |
| Audio callback | The mixer, or the `LivePlayer` and its `Studio` | Never |

The program never shares memory with the callback. Commands move over a
channel, so there is no lock for the callback to wait on.

## What is guaranteed, and what checks it

| Guarantee | Mechanism | Test |
|---|---|---|
| chip8 renders are identical on every machine | Integer, fixed-point synthesis; per-render seeds | `tests/render.rs` holds a checksum per probe |
| Studio renders are identical on one machine | A seeded xorshift is the only randomness | `tests/studio_render.rs` holds fingerprints (RMS per quarter second, within 0.1%) |
| Renders are reentrant | No global state in either engine; no `strtok` | Tests render on several threads |
| The callback never allocates | Voices and music slots are reserved at construction | `tests/no_alloc.rs` counts allocator calls |
| Rust and C agree on struct layouts | Small view structs owned by this crate | A unit test compares sizes on both sides |
| The documentation's scores are valid | Every `abc` and `score` block in `docs/` is rendered | `tests/docs.rs` |

Studio renders can differ in their last bits between machines: the studio
computes in float and calls libm, which glibc picks per CPU. That is why
its golden test compares fingerprints and not checksums.

## Storage formats

| Format | Used for | Size | Decoded |
|---|---|---|---|
| G.711 mu-law, mono | chip8 renders; advanced effects | 8 bits a sample, about 13 bits of range | Per sample, from a table, read in place |
| QOA, mono or stereo | Advanced music and stingers | About 3.2 bits a sample | One slice (20 samples a channel) at a time, in the callback |

Both are read straight from the bytes the binary embeds. Nothing is
decoded ahead of time and nothing is copied.
