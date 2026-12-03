# Sonomorph

Sonomorph is a synthesis engine: a sampled orchestra and analog-style
synths, through buses, reverbs, delays and a limiter. It renders scores to
audio, and it can be played live, note by note and knob by knob. What it
does not have is hands.

```mermaid
flowchart LR
    score["Score<br/>.abc or .score"] --> engine["Engine (C)"]
    engine --> file["Audio file<br/>(sonomorph-render)"]
    engine --> embed["Samples embedded in a program,<br/>played by a mixer (Rust)"]
    hands["Notes and knobs<br/>(a controller, a program)"] --> live["Live output"] --> device["Audio device"]
    engine -. "the same engine" .- live
```

## Three ways to use it

- **Render.** `sonomorph-render` turns a score into audio, to hear it or
  to ship it.
- **Embed.** A program renders its scores at build time and embeds the
  samples; a small mixer plays them at run time, with no synthesis, no C
  compiler and no audio files in the binary. A game is one such program.
- **Play live.** The studio runs on the audio device and takes notes and
  parameter changes as they come: notes start within a millisecond.

Sonomorph brings no hands of its own: a program plays it.
[MStudio](https://github.com/chussenot/MStudio) is one: it turns a MIDI
controller into an instrument for the engine, for live synthesis, and
writes music for the same sound.

## Why

- **Deterministic.** The same score renders the same samples. A score is
  source code: diff it, review it, rebuild it.
- **Safe on the audio thread.** The mixers and the live output do not
  allocate, lock or block in the callback. A test counts allocator calls.
- **Small.** One byte a sample for effects (mu-law), about 3.2 bits a
  sample for music (QOA).

## Features

- **Two engines.**
  - `chip8`: 8-bit-style synthesis from ABC notation. Square, pulse,
    triangle and noise voices, FX buses, a small reverb, seamless loops.
  - `advanced` (in development): a studio that renders `.score` files
    with a sampled orchestra and an analog-style synth, through buses,
    reverbs and a limiter.
- **A mixer for embedded sound.** One-shot effects with gain, pan and pitch; stingers
  that duck the music; one music loop, crossfaded on change.
- **Live play.** The studio as an instrument on the audio device: notes
  start within a millisecond, and every parameter can move as it plays.
- **Tools for editors.** Read what a score declares, export it as MIDI,
  generate endless seeded variations.
- **A command-line renderer**, `sonomorph-render`, to hear a score without
  writing a program.
- **Pay for what you use.** Nothing is on by default. Rendering and
  playback are separate Cargo features.

## Quick start

```toml
[dependencies]
sonomorph = { git = "https://github.com/chussenot/sonomorph", features = ["output"] }

[build-dependencies]
sonomorph = { git = "https://github.com/chussenot/sonomorph", features = ["render"] }
```

Render in `build.rs`, play in the program:
[Getting started](docs/getting-started.md) has both halves.

## Documentation

| Page | For |
|---|---|
| [Getting started](docs/getting-started.md) | Features, a build script, playing sounds, the CLI |
| [The chip8 engine](docs/chip8.md) | Writing ABC scores; the mixer's commands |
| [The advanced engine](docs/advanced.md) | Rendering `.score` files; playing the studio live |
| [The .score language](docs/score-language.md) | Every line of a `.score`; the instrument library |
| [Architecture](docs/architecture.md) | How the crate is layered and what it guarantees |
| [Inside chip8](docs/chip8-internals.md), [Inside the studio](docs/studio-internals.md) | How the engines and mixers work |
| [Development](docs/development.md) | Tests, CI, changing an engine, building the docs |

To browse them as a site: `uvx --with mkdocs-material mkdocs serve`.

## License

MIT, see [LICENSE](LICENSE). The orchestral samples are CC0; the vendored
C headers are MIT and public domain. Details:
[`library/README.md`](library/README.md),
[`engine/vendor/README.md`](engine/vendor/README.md), and each engine's
`PROVENANCE.md`.
