# Sonomorph

Game audio for Rust. Scores are **rendered at build time**, embedded in
the binary, and **mixed at run time** by a callback that never allocates
or blocks.

```mermaid
flowchart LR
    subgraph build["Build time (build.rs)"]
        score["Score"] --> engine["Engine (C)"] --> samples["Samples"]
    end
    subgraph run["Run time (the game)"]
        mixer["Mixer (Rust)"] --> device["Audio device"]
    end
    samples -- "include_bytes!" --> mixer
```

## Why

A game wants music it can change like code, and an audio thread it never
has to worry about. Most audio stacks give one or the other: a synthesizer
running live in the game, or audio files nobody can diff.

Sonomorph splits the work where a game needs it split:

- **No synthesis in the game.** The engine runs once per build. The game
  ships samples and a small mixer: no C compiler, no engine, no audio
  files.
- **Deterministic.** The same score renders the same samples. A score is
  source code: diff it, review it, rebuild it.
- **Safe on the audio thread.** The mixer does not allocate, lock or
  block. A test counts allocator calls.
- **Small.** One byte a sample for effects (mu-law), about 3.2 bits a
  sample for music (QOA).

## Features

- **Two engines.**
  - `chip8`: 8-bit-style synthesis from ABC notation. Square, pulse,
    triangle and noise voices, FX buses, a small reverb, seamless loops.
  - `advanced` (in development): a studio that renders `.score` files
    with a sampled orchestra and an analog-style synth, through buses,
    reverbs and a limiter.
- **A game mixer.** One-shot effects with gain, pan and pitch; stingers
  that duck the music; one music loop, crossfaded on change.
- **Live play.** The studio as an instrument on the audio device: notes
  start within a millisecond.
- **Tools for editors.** Read what a score declares, export it as MIDI,
  generate endless seeded variations.
- **A command-line renderer**, `sonomorph-render`, to hear a score without
  a game.
- **Pay for what you use.** Nothing is on by default. Rendering and
  playback are separate Cargo features.

## Quick start

```toml
[dependencies]
sonomorph = { git = "https://github.com/chussenot/sonomorph", features = ["output"] }

[build-dependencies]
sonomorph = { git = "https://github.com/chussenot/sonomorph", features = ["render"] }
```

Render in `build.rs`, play in the game:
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
