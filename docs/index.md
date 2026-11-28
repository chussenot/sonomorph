---
title: Overview
description: What Sonomorph is, why it is split in two halves, and where to read next.
---

# Sonomorph

Sonomorph is game audio for Rust, split where a game needs it split:

- **At build time**, a synthesis engine renders scores to samples.
- **At run time**, a small mixer plays the samples the binary embeds.

```mermaid
flowchart LR
    subgraph build["Build time (build.rs)"]
        score["Score<br/>.abc or .score"] --> engine["Engine (C)"]
        engine --> codec["Codec<br/>mu-law or QOA"]
    end
    subgraph run["Run time (the game)"]
        mixer["Mixer (Rust)"] --> device["Audio device"]
    end
    codec -- "include_bytes!" --> mixer
```

## Why this shape

| Property | How |
|---|---|
| No synthesis in the game | The engines are C and run once per build. The game needs no C compiler, no engine and no audio files. |
| Deterministic | The same score at the same rate renders the same samples. A score is source code: diff it, review it, rebuild it. |
| Safe on the audio thread | The mixers never allocate, lock or block in the callback. A test counts allocator calls. |
| Small | Effects are one byte a sample (mu-law). Music is about 3.2 bits a sample (QOA). |

## Two engines

| Module | Sound | Score | Stored as |
|---|---|---|---|
| `sonomorph::chip8` | 8-bit style: square, pulse, triangle and noise voices, FX buses, a small reverb | ABC notation (`.abc`) | mu-law, mono |
| `sonomorph::advanced` | A sampled orchestra and an analog-style synth, through buses, reverbs and a limiter | `.score` files | QOA, stereo (music); mu-law (effects) |

The advanced engine is in development: its API may still change.

## Where to read next

| You want to | Read |
|---|---|
| Add sound to a game | [Getting started](getting-started.md) |
| Write chiptune scores and play them | [The chip8 engine](chip8.md) |
| Render orchestral scores, or play the studio live | [The advanced engine](advanced.md) |
| Look up a `.score` line or a library instrument | [The .score language](score-language.md) |
| Understand how the crate is built | [Architecture](architecture.md) |
| Change an engine or a mixer | [Inside chip8](chip8-internals.md), [Inside the studio](studio-internals.md) |
| Run the tests or build these pages | [Development](development.md) |

Sonomorph was extracted from [BRYX](https://github.com/chussenot/bryx), a
brick-breaker, whose score and effects it renders.
