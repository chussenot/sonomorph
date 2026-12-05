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
        mix["mix (private)<br/>Command, MixerConfig,<br/>the state machine"]
    end
    dev["output.rs<br/>one cpal output stream,<br/>pub trait Mix"]

    chip8c --> render8
    studioc --> renderA
    vendor --> studioc
    render8 -- "samples" --> mix8
    renderA -- "samples" --> mixA
    mix8 -. "sources" .-> mix
    mixA -. "sources" .-> mix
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
| `src/advanced/` | The studio's wrappers, the `.score` view, QOA decoder, mixer, live player and outputs |
| `src/mix/` | What both mixers share: the commands, the configuration, the pan law, and the state machine they run (private; see [The mixers](#the-mixers)) |
| `src/output.rs` | The audio device both engines share: `Device`, and the public `Mix` trait a program's own mix implements |
| `scripts/check-contracts.sh` | The checks CI runs for what consumers rely on: `output` links no C compiler; the chip8 C tree compiles as Electric Pulse's Makefile compiles it |
| `scripts/check-consumers.sh` | Builds and tests each consumer against this checkout, in a copy, without touching it: the check before a release ([Development](development.md#checks)) |
| `src/bin/sonomorph-render.rs` | The command-line renderer |
| `tests/` | Integration tests, and `tests/probes/`: one small score per engine feature |

## What each feature compiles

`build.rs` builds one static library per engine. Each `mod` in `src/` is
gated on the feature that needs it.

| Feature | C built by `build.rs` | Rust modules it turns on |
|---|---|---|
| (none) | nothing | `mix`, `chip8::{mixer, mulaw}`, `advanced::{mixer, stream, qoa, effect}` |
| `render` | `libsonomorph_chip8.a` from `engine/chip8/` | `chip8::{render, song}` |
| `jam` | adds `audio_jam.c` | `chip8::jam` |
| `midi` | adds `midi_export.c` | `chip8::midi` |
| `render-advanced` | `libsonomorph_studio.a` from `engine/advanced/` | `advanced::{render, score, studio, live}` |
| `output` | nothing (links `cpal`) | `output`, `chip8::output`, `advanced::output` |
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

## The mixers

The two mixers play the same model: effects as one-shot voices with a
gain, a stereo position and a pitch; stingers that duck the music; one
looping music track, crossfaded on change and held back while a sound
that holds the music (a fanfare) plays. They differ in what a voice reads
and in how the music crossfades:

| | `chip8::Mixer` | `advanced::Mixer` |
|---|---|---|
| An effect reads | mu-law, in place | mu-law in place, or a QOA stream decoded as it plays |
| A track reads | mu-law, looping | the same two, or silence for a clip that does not decode |
| The crossfade | linear | equal-power (a quarter sine) |
| `Sound` gives | `pcm() -> &[u8]` | `clip() -> Clip` |

Everything else runs once, in the private `mix::engine`: voice stealing
(by `Sound::priority`, a sound that holds the music last), the duck, level
and volume envelopes, the hold, the crossfade bookkeeping, the soft limit
and the frame layout. Each engine supplies its two source
types and its gain law through a crate-private `Backend` trait, and its
public `Mixer` wraps the shared one. The `Command` enum, `MixerConfig` and
`pan_gains` are defined in `mix` and re-exported by both engines at the
paths they always had; `chip8::Command` and `advanced::Command` are the
same type.

The split is bit-exact by construction: each backend applies the crossfade
in its own order of multiplication, and `tests/mixer_golden.rs` holds a
checksum of each mixer's output over a scripted session (effects, pans,
pitches, a stinger with a waiting track, cut, mode changes, voice stealing,
a clip that does not decode), in stereo and mono. A change to the engine
that is heard by either mixer fails that test; a change that is not heard
passes it. The checksums are never updated to make the test pass.

## The audio device

`src/output.rs` is the only code that touches `cpal`. It opens the default
output device and runs anything that implements its public `Mix` trait:

| `Mix` implementor | Commands arrive by |
|---|---|
| `chip8::Mixer` | the device's channel, drained once a buffer |
| `advanced::Mixer` | the same |
| `advanced::LivePlayer` | its own bounded queue, drained before each block of 32 frames |
| a program's own (`output::Device::open`) | the device's channel, with the program's own command type |

Opening goes in this order:

1. Find the default device and its default configuration.
2. Build the mixer **for the device's sample rate**. The mixers resample
   as they play, so a program never resamples.
3. Build the stream for the device's sample format (`f32`, `i16`, `u16` or
   `i32`). The mixer always writes `f32`; the callback converts.
4. Start playback. Dropping the handle stops the sound.

The callback does three things: drain the command queue with
`try_recv`, render into a scratch buffer, convert into the device's
buffer. The queue is bounded (`output::COMMAND_QUEUE` places, allocated
at open), so neither `send` nor the drain touches the heap; a program
that fills it between two buffers loses the overflow and
`Device::dropped` counts it. The scratch buffer is reserved at open for
the largest buffer the device reports, so the first buffer allocates
nothing either.

A missing device is an ordinary error (`OutputError::NoDevice`). A program is
expected to carry on silent.

## Threads

| Thread | Owns | May block |
|---|---|---|
| Build script (any number) | Each render's own heap state | Yes |
| Program | The `Output` or `Device` handle, a `Sender` of commands | Yes; `send` itself does not |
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
| The mixers' output does not drift | One shared state machine, each engine's own gain law | `tests/mixer_golden.rs` holds a checksum per mixer and layout |
| `output` alone needs no C compiler | `cc` is a dependency of `render` and `render-advanced` only | `scripts/check-contracts.sh`, in CI |
| The chip8 C files are an interface | Electric Pulse's Makefile compiles them by name | the same script compiles them as that Makefile does |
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

## Further reading

- [Audit](audit.md): the crate and its four consumers as they are, with the
  full public API inventory and what each consumer uses.
- [Formats](formats.md): ABC against `.score`, and why there is no shared
  musical model.
- [Target architecture](target-architecture.md): where the crate is going,
  the feature and crate strategy, the compatibility rules.
- [Roadmap](roadmap.md): the phases, the beads that track them, and the
  migration instructions for each consumer.
