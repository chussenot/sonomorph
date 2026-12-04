---
title: Target architecture
description: Where the refactoring takes the crate: the layers, the directory structure, the feature strategy, what stays compatible and how, and the risks.
---

# Target architecture

The proposal the phases of the [Roadmap](roadmap.md) implement. It is
written against the [Audit](audit.md) and changes as little as the audit's
debt requires: Sonomorph stays one crate with two engines; the public paths,
the feature names and the C tree stay; what moves is internal, and what is
added is additive.

## Principles

1. **Two engines, by design.** `chip8` is an 8-bit integer synthesizer with
   bit-exact goldens and an upstream (Electric Pulse). `advanced` is a float
   studio with a sample library. Nothing is gained by making them share a
   voice model; the sound would change and the goldens would fail. They share
   what they genuinely have in common: the mixer's state machine, the device,
   the codecs, the CLI.
2. **A render never changes without a reason.** Every step is checked by
   the existing goldens, and the mixers get goldens of their own before they
   are touched. A checksum is never updated to make a test pass.
3. **Additive before anything else.** Consumers get new interfaces behind
   the feature names they already use. No public item is removed in this
   refactoring; renames keep the old path as a re-export.
4. **Compile cost follows features, not crates.** The audit shows the five
   features already separate rendering from output and chip8 from the
   studio. A workspace would add version coordination for four consumers
   and three dependency forms, and buy nothing the features do not give.
5. **The C tree is an interface.** Electric Pulse compiles
   `engine/chip8/*.c` by file name. The file names, headers and exported
   functions of both engines are kept, and CI checks the chip8 list the way
   Electric Pulse uses it.

## Layers

```mermaid
flowchart TB
    subgraph c["C engines (build time; render, render-advanced)"]
        chip8c["engine/chip8"]
        studioc["engine/advanced<br/>+ sonomorph_score.c (new)"]
        vendor["engine/vendor"]
    end
    subgraph ffi["Safe wrappers"]
        r8["chip8: render_file, Song,<br/>JamSession, export_midi"]
        rA["advanced: render_score, Studio,<br/>score (new), live"]
    end
    subgraph core["Shared core (always compiled, crate-private)"]
        mix["mix: Command, MixerConfig,<br/>the voice and loop state machine"]
        codecs["chip8::mulaw, advanced::qoa"]
    end
    subgraph engines["Engine mixers (public, unchanged paths)"]
        m8["chip8::Mixer: mu-law"]
        mA["advanced::Mixer: mu-law + QOA"]
    end
    subgraph out["output feature"]
        mixt["output::Mix (public, new)"]
        devc["Device: one cpal stream"]
        outs["chip8::Output, advanced::Output,<br/>advanced::LiveOutput, open_mix (new)"]
    end
    cli["sonomorph-render"]

    chip8c --> r8
    studioc --> rA
    vendor --> studioc
    mix --> m8
    mix --> mA
    codecs --> m8
    codecs --> mA
    m8 --> mixt
    mA --> mixt
    rA -- "LivePlayer" --> mixt
    mixt --> devc
    devc --> outs
    r8 --> cli
    rA --> cli
```

What is new is marked. Everything else exists today and keeps its path.

| Layer | Today | Target | Why |
|---|---|---|---|
| C engines | two trees, two shims | the same, plus `engine/advanced/sonomorph_score.c` | the `.score` view ([Formats](formats.md)) |
| Wrappers | `chip8::{render, song, jam, midi}`, `advanced::{render, studio, live}` | the same, plus `advanced::score` | same |
| Shared core | `Command`, `MixerConfig`, `pan_gains` defined in `chip8::mixer`; the state machine written twice | `src/mix/`: the definitions and one state machine generic over a sample source; both mixers instantiate it | one place to fix, no namespace lie; output unchanged by fingerprint |
| Engine mixers | `chip8::Mixer<S>`, `advanced::Mixer<S>` | the same types, same methods, same output | consumers' code and sound unchanged |
| Device | `device.rs`, private `Mix` and `Device` | `src/output/`: a public `Mix` trait, `Device` still private, `Output::open_mix` on both engines | Megablast's own stream goes away; one limiter, one clock |
| Live | `Studio::open_live` plays once | the same, plus an opt-in that loops | Megablast's seams without a second studio |
| CLI | render only | plus `--measure` | the consumers' preview scripts |

## Directory structure

Proposed, not yet implemented. Paths that do not move are shown so the
whole is visible; the right column says what changes.

```text
sonomorph/
├── Cargo.toml                  features unchanged: render, render-advanced, jam, midi, output
├── build.rs                    unchanged, plus sonomorph_score.c in the studio's list
├── engine/
│   ├── chip8/                  unchanged (an interface: see Principles 5)
│   ├── advanced/               + sonomorph_score.c, the view shim
│   └── vendor/                 unchanged
├── library/                    unchanged
├── src/
│   ├── lib.rs                  pub mod chip8; pub mod advanced; pub mod output (feature); mod mix
│   ├── mix/                    NEW, crate-private
│   │   ├── mod.rs              Command, MixerConfig, pan_gains (moved, not changed)
│   │   └── engine.rs           the voice/loop/duck/hold state machine, generic over a Source
│   ├── output/                 RENAMED from device.rs (feature output)
│   │   ├── mod.rs              pub trait Mix; OutputError; pub(crate) Device
│   │   └── (nothing else)
│   ├── chip8/
│   │   ├── mod.rs              pub use crate::mix::{Command, MixerConfig, pan_gains}; the rest as today
│   │   ├── mixer.rs            Mixer<S> over mix::engine with a mu-law source
│   │   ├── output.rs           Output<S>, + open_mix
│   │   └── mulaw.rs, render.rs, song.rs, jam.rs, midi.rs   unchanged
│   ├── advanced/
│   │   ├── mod.rs              pub use crate::mix::{Command, MixerConfig}; + pub mod score
│   │   ├── mixer.rs            Mixer<S> over mix::engine with mu-law and QOA sources
│   │   ├── score.rs            NEW: the read-only view (render-advanced)
│   │   ├── output.rs           Output<S>, + open_mix
│   │   └── qoa.rs, stream.rs, effect.rs, render.rs, studio.rs, live.rs, live_output.rs   unchanged
│   └── bin/sonomorph-render.rs + --measure
├── tests/
│   ├── mixer_golden.rs         NEW: fingerprints of both mixers (before any mixer change)
│   ├── score_view.rs           NEW: the view against the probes, and the size test
│   └── (the rest unchanged)
├── scripts/
│   └── check-consumers.sh      NEW: builds each consumer against this checkout
└── docs/                       + audit, formats, target-architecture, roadmap
```

Two renames are the only moves that touch a path consumers could see, and
both keep the old one:

- `crate::device` becomes `crate::output`. It was private, so no consumer
  named it; `chip8::OutputError` and `advanced::OutputError` stay as
  re-exports.
- `Command` and `MixerConfig` move to `crate::mix`. `chip8::Command`,
  `chip8::MixerConfig`, `chip8::pan_gains`, `advanced::Command` and
  `advanced::MixerConfig` stay as re-exports; rustdoc shows them where they
  are used.

## Feature and crate strategy

### Features: keep the five

| Feature | Stays | Change |
|---|---|---|
| `render` | yes | none |
| `render-advanced` | yes | also builds `sonomorph_score.c`; gates `advanced::score` |
| `jam`, `midi` | yes | none |
| `output` | yes | also exposes `output::Mix` and `open_mix`; `LiveOutput` as today |
| `default = []` | yes | none |

No feature is added. The candidates were weighed and refused:

| Candidate | Why not |
|---|---|
| `score-view` for the `.score` view | It needs the parser, which `render-advanced` compiles; a separate feature would gate a few hundred lines of safe Rust and one C file behind a second name consumers must learn |
| `live` for the studio's live API | Same engine, same C; it is already a part of `render-advanced` that three tests cover |
| `mixer-qoa` to keep QOA out of chip8-only programs | The decoder is 313 lines with no dependency; the cost is nothing, the name would be one more |
| `cli` for `sonomorph-render` | `[[bin]] required-features = ["render"]` already keeps it out of library builds |

### Crates: stay single

| Option | Compile isolation | Versioning | Consumer impact | Verdict |
|---|---|---|---|---|
| **One crate, five features** (today) | By feature: proven in CI per feature | One version, one CHANGELOG, one tag | None | **keep** |
| Workspace: `sonomorph-chip8`, `sonomorph-advanced`, `sonomorph-output`, facade `sonomorph` | The same as features give | Four versions to bump together; `[patch]` entries multiply for Megablast; the submodule path Electric Pulse compiles moves | Every consumer touches its manifest for no new capability | no |
| Two crates: `sonomorph` and `sonomorph-engine-sys` | Lets the C build be a `-sys` crate | Two versions | Electric Pulse's `vendor/sonomorph/engine/chip8` path would move | no: the C tree is an interface |

The one thing a workspace would make easier, publishing to crates.io, is
closed anyway: the crate is 27 MB of samples, and the studio needs them at
`LIBRARY` at run time. Sonomorph is distributed by git revision, path and
submodule, and the compatibility rules below are written for that.

## Compatibility and migration

### What is stable

The whole [public API inventory](audit.md#public-api-inventory) of 0.1.0,
the five feature names, the two score languages as the probes exercise
them, the rendered samples of every probe, and the file layout and exported
functions of `engine/chip8/` and `engine/advanced/`.

### Rules for a change

| Change | Rule |
|---|---|
| Add a public item | Allowed in a minor version. Document it, add it to the inventory |
| Rename or move a public item | Keep the old path as `pub use`; mark it `#[deprecated(since, note)]` only one minor version later, remove never in 0.x without a consumer-by-consumer migration recorded in the CHANGELOG |
| Change a signature or a variant | A breaking change: needs a justification, a CHANGELOG entry under a heading of its own, and a migration note per consumer that uses it. `Param` is `#[non_exhaustive]`: adding a variant is allowed, and M Studio's name table shows what a consumer that matches on it must add |
| Change a rendered sample | Only behind an opt-in directive (ABC) or with a new probe (`.score`) and a CHANGELOG entry saying which scores change and how. The goldens are not updated to pass |
| Change the device callback's behaviour | Covered by `no_alloc` and `studio_live`; no allocation, lock or block is ever added |
| Change a C file name, header or exported function | Not done. An addition is marked `SONOMORPH` and listed in the engine's `PROVENANCE.md` |
| Bump a dependency | `cpal` only with a consumer check (Electric Pulse and Megablast link the same major); `cc` freely |
| Raise the MSRV | With the consumers' toolchains in mind: Electric Pulse is edition 2024, so 1.85 and above is in reach for all; 1.97 is the floor today |

### Versioning

0.1.0 is released. The refactoring lands as **0.2.0**: additive API,
internal moves, no removal, same MSRV. Under Cargo's rules a 0.2 is allowed
to break 0.1, and this one chooses not to; the CHANGELOG says so, and the
consumers' bump is a one-line change each.

### Migration, consumer by consumer

The instructions proper are written after Phase 6 validates each consumer
against the result ([Roadmap](roadmap.md#consumer-migration)). The shape is
known now:

| Consumer | Bumps | Must change | May adopt |
|---|---|---|---|
| Electric Pulse | `vendor/sonomorph` to the 0.2.0 tag | nothing: `chip8` is unchanged in what it uses, the seven C files are identical | nothing it needs |
| Megablast | `rev` to 0.2.0 | nothing | `Output::open_mix` (drop its own stream and the `atanh` trick), the looping live studio (drop the second studio per seam), `advanced::score` inputs (an exact cache key), `open_or_silent` |
| M Studio | `SONOMORPH_REV` to 0.2.0, and a pin for the live engine | nothing | the tempo map from `advanced::score` |
| Polyfall | nothing (the CLI's behaviour is unchanged) | nothing | `--measure` in `tools/sound` |

## Risks

| Risk | Likelihood | Impact | Mitigation |
|---|---|---|---|
| A mixer refactor changes the sound by a rounding | medium | high: every consumer's run-time mix | `tests/mixer_golden.rs` written first, from the current code, FNV over the f32 bits; the unified state machine must reproduce it bit for bit or the unification is dropped (`sono-sx1.3` says so) |
| An allocation or a lock slips into a callback path | low | high | `no_alloc`, `studio_live::playing_never_allocates`; the new `Mix` implementations get the same count |
| The chip8 C tree stops matching Electric Pulse's Makefile | low | high: its C tools and tests break on bump | A CI step compiles the seven files as its Makefile does; `engine/chip8/` is not restructured |
| The looping live studio alters a non-looping live studio | low | medium | Opt-in only; the default path keeps `loop = 0`; `studio_live` tests are extended, not edited |
| Megablast's build takes minutes in a consumer check | certain | low | The consumer script is a manual workflow and a local script, not a gate on every push |
| The `.score` view's structs drift from the parser's | medium | medium | A `sizeof` test on both sides, as `song.rs` has; the shim copies fields by name |
| Scope grows into the `.score` language proposals | medium | medium | They are listed and parked; this refactoring changes no language |
| M Studio's live engine keeps floating | certain unless pinned | low for Sonomorph | The migration instructions ask for a pin; Sonomorph cannot pin it from here |
| `cpal` breaks on a bump | low | medium | Not bumped in this refactoring |
| A change lands without a bead or a lease | low | low | pact leases and `bd` per step; `pact audit` before the merge |

## Decisions, in one table

| # | Decision | Reason | Reopened if |
|---|---|---|---|
| D1 | One crate, five features | compile isolation exists; four consumers, three dependency forms, no publishing | a consumer needs a crate without the library |
| D2 | The engines stay separate | different DSP, different goldens, one has an upstream | never for uniformity's sake |
| D3 | No shared musical model | lossy or union-of-everything; no consumer needs it | a consumer needs a conversion or a Rust composition API |
| D4 | One mixer state machine under `src/mix`, private | the duplication is the largest debt; privacy keeps the public types as they are | — |
| D5 | A public `Mix` and `open_mix` in a public `output` module | Megablast reimplements the device layer today | — |
| D6 | The looping live studio is opt-in | the current behaviour is relied on by Megablast's seams | — |
| D7 | Distribution by git, path and submodule | 27 MB of samples; `LIBRARY` is a path | a packed library exists (`sono-0ia.4`) |
| D8 | 0.2.0, additive, same MSRV | the consumers bump a line each | — |
