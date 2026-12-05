---
title: Overview
description: What Sonomorph is, the three ways to use it, and where to read next.
---

# Sonomorph

Sonomorph is a synthesis engine: a sampled orchestra and analog-style
synths, through buses, reverbs, delays and a limiter. It renders scores to
audio, and it can be played live, note by note and knob by knob. What it
does not have is hands.

## Three ways to use it

| Use | How |
|---|---|
| Render | `sonomorph-render` turns a score into audio, to hear it or to ship it |
| Embed | A program renders its scores in `build.rs` and embeds the samples; a small mixer plays them at run time. The program needs no C compiler, no engine and no audio files. A game is one such program |
| Play live | The studio runs on the audio device and takes notes and parameter changes as they come: notes start within a millisecond |

Sonomorph brings no hands of its own: a program plays it.
[MStudio](https://github.com/chussenot/MStudio) is one: it turns a MIDI
controller into an instrument for the engine, for live synthesis, and
writes music for the same sound.

To embed, the work is split in two:

```mermaid
flowchart LR
    subgraph build["Build time (build.rs)"]
        score["Score<br/>.abc or .score"] --> engine["Engine (C)"]
        engine --> codec["Codec<br/>mu-law or QOA"]
    end
    subgraph run["Run time (the program)"]
        mixer["Mixer (Rust)"] --> device["Audio device"]
    end
    codec -- "include_bytes!" --> mixer
```

## What it guarantees

| Property | How |
|---|---|
| Deterministic | The same score at the same rate renders the same samples. A score is source code: diff it, review it, rebuild it. |
| Safe on the audio thread | The mixers and the live output never allocate, lock or block in the callback. A test counts allocator calls. |
| Small | Effects are one byte a sample (mu-law). Music is about 3.2 bits a sample (QOA). |

## Two engines

| Module | Sound | Score | Stored as |
|---|---|---|---|
| `sonomorph::chip8` | 8-bit style: square, pulse, triangle and noise voices, FX buses, a small reverb | ABC notation (`.abc`) | mu-law, mono |
| `sonomorph::advanced` | A sampled orchestra and an analog-style synth, through buses, reverbs and a limiter | `.score` files | QOA, stereo (music); mu-law (effects) |

Both engines are shipped by the programs that drove them; what a
program names is stable ([Compatibility](compatibility.md)).

## Where to read next

| You want to | Read |
|---|---|
| Add sound to a program | [Getting started](getting-started.md) |
| Write chiptune scores and play them | [The chip8 engine](chip8.md) |
| Render orchestral scores, or play the studio live | [The advanced engine](advanced.md) |
| Look up a `.score` line or a library instrument | [The .score language](score-language.md) |
| Understand how the crate is built | [Architecture](architecture.md) |
| Change an engine or a mixer | [Inside chip8](chip8-internals.md), [Inside the studio](studio-internals.md) |
| Run the tests or build these pages | [Development](development.md) |
| See where the crate is going, and why | [Audit](audit.md), [Formats](formats.md), [Target architecture](target-architecture.md), [Roadmap](roadmap.md), [a design for a shared library](library-design.md), [the review of 0.3.0](review-0.3.0.md) |
