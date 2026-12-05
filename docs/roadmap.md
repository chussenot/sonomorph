---
title: Roadmap
description: The refactoring in phases: what each delivers, which beads track it, in what order it lands, and what each consumer does when it bumps.
---

# Roadmap

The phases of the refactoring described in [Target architecture](target-architecture.md).
Work is tracked with `bd` (beads) in this repository: `bd ready` lists what
can start, `bd show <id>` the details, `bd list --status=closed` what
landed. Every change lands on a branch, through a pull request, with CI
green; nothing merges on red.

## Phases

| Phase | Epic | Delivers | Lands as | Status |
|---|---|---|---|---|
| 1. Audit | `sono-69s` | [Audit](audit.md): dependencies, layers, boundary, features, API, consumers, debt; the green baseline | docs | done |
| 2. Proposal | `sono-bli` | [Formats](formats.md), [Target architecture](target-architecture.md), this page | docs | done |
| 3. Low-risk refactoring | `sono-sx1` | mixer goldens; `Command`/`MixerConfig` into `src/mix`; one mixer state machine; CI guards | small PRs, each green on the goldens | next |
| 4. Formats | `sono-pdd` | `advanced::score`, the read-only `.score` view; `sonomorph-render --measure` | additive PRs | after 3 |
| 5. Modularisation and live | `sono-0ia` | public `Mix` + `Device`; opt-in looping live studio; `open_or_silent`; `Command::Volume`, `Sound::priority`; the library/packed-rig design | additive PRs; one design review | after 3 |
| 6. Consumer validation | `sono-hm8` | `scripts/check-consumers.sh`; each consumer built and tested against HEAD, read-only; migration instructions | a script, a manual workflow, this page | with 3 to 5 |
| 7. Stabilisation | `sono-1st` | CHANGELOG, docs, the 0.2.0 bump | one PR | last |

### Phase 3 in order

| Step | Bead | Change | Checked by |
|---|---|---|---|
| 3.1 | `sono-sx1.1` | `tests/mixer_golden.rs`: a fixed command script over fixed clips, through `chip8::Mixer` and `advanced::Mixer`; FNV-1a over the rendered f32 bytes. Written against the current code and never edited to pass | itself: it must be green before 3.2 starts |
| 3.2 | `sono-sx1.2` | `Command`, `MixerConfig`, `pan_gains` defined in `src/mix/mod.rs`; `chip8` and `advanced` re-export them. A pure move | the goldens, `cargo doc -D warnings` (links), the consumers' imports unchanged |
| 3.3 | `sono-sx1.3` | the voice/loop/duck/hold state machine in `src/mix/engine.rs`, generic over a sample source; both `Mixer` types become instantiations. **Dropped if it is not simpler than the duplication** | the goldens bit for bit, `no_alloc` |
| 3.4 | `sono-sx1.4` | CI: `cargo tree --features output` has no `cc`; the chip8 C files compile as Electric Pulse's Makefile lists them | CI itself |
| 3.5 | `sono-sx1.5` | `architecture.md` and the CHANGELOG say where things are now | `mkdocs build --strict` |

### Phases 4 and 5: additive, in any order

| Bead | Adds | Consumer it serves |
|---|---|---|
| `sono-pdd.1` | `advanced::score::Score::open(path)`: title, rate, loop, length, tempo map (`bpm_at`, `seconds_at`), instruments with kinds and maps, buses, auxes, every input read (`inputs`); `sonomorph_score.h` with a size test, `tests/score_view.rs` | M Studio (tempo), Megablast (cache key) |
| `sono-pdd.3` | `sonomorph-render --measure`: frames, peak and RMS dBFS, full-scale samples, audible length, loop flag, seam jump and level step, RMS per quarter second; `tests/render_cli.rs` | Megablast, Polyfall previews |
| `sono-0ia.1` | `output::Mix` (public) and `output::Device::open(impl Mix)`; both `Output`s unchanged on top; `tests/output.rs` | Megablast (one stream, one limiter) |
| `sono-0ia.2` | `Studio::open_live_looping` (`_with`): a `loop on` score replays its pass without end, effects running on across the seam, bit for bit the render's kept pass; `open_live` unchanged; `tests/studio_live.rs`, `tests/no_alloc.rs` | Megablast (seams) |
| `sono-0ia.3` | `Output::open_or_silent()` on both engines | every consumer that owns a device |
| `sono-0ia.5` | `Command::Volume(f32)`, eased, before the limiter; `Sound::priority()` (default 0: the oldest goes, a sound that holds the music last); the exact goldens unchanged | Megablast |
| `sono-0ia.4` | [a design](library-design.md), for review before any code: a `Library` shared by `Arc` with the sets borrowed through a C hook, and a byte source for a rig without files | Megablast (memory, shipped binaries) |

### Phase 6: what is run, and how

`scripts/check-consumers.sh` builds and tests each consumer against the
working tree **without editing the consumer**: every build runs in a copy
(its `target/`, `.git` and own copy of Sonomorph left behind) whose
Sonomorph dependency is pointed here: a symlink in place of the
submodule, Cargo's `--config` `[patch]` for a git dependency with the
copy's lock updated onto it, and the CLI built from here and run on the
consumer's scores. It prints one line per step and never writes into a
consumer. `docs/development.md` says how to run it.

Run on this branch's HEAD, before 0.2.0, with the consumers at their
pins at the time (Electric Pulse `d13a522`, Megablast `c644547`, M Studio the
sibling checkout; Polyfall named no revision):

| Consumer | Step | Result |
|---|---|---|
| Electric Pulse | `make test-abc`, `render-demos`, `export-midi`, `mcp` with `vendor/sonomorph` replaced by this checkout | ok: its nine chip8 C files compile under its `-Werror` flags and its ABC goldens pass |
| Electric Pulse | `cargo test` of its gui (`sonomorph` with `jam,midi` through the submodule path) | ok, 46 tests |
| Megablast | `cargo test` with `audio` (its `build.rs` renders every cue with the studio; its `Band`, `Director` and `audiocap` tests render live studios) | ok, 193 unit tests and its integration tests; no deprecation warning |
| Megablast | `cargo build --no-default-features` | ok: no audio, no C compiler |
| M Studio | `cargo test` and `cargo clippy -D warnings` of `studio/` | ok, 13 tests, clippy clean |
| Polyfall | `sonomorph-render --measure` on its 6 music scores and 17 effects at 44100 Hz | ok: every music render has the committed asset's duration to the sample; 16 of the 17 effects are bit-identical to the committed WAVs, and `logo.wav` differs by one LSB in places (the committed file was rendered on another machine: `tanh` differs by an ulp between C libraries, as `tests/mixer_golden.rs` documents) |

Nothing a consumer compiles against changed shape. The one addition that
could have been felt, the `Command::Volume` variant, was not: no consumer
matches on `Command` exhaustively.

### Each release's run

The script runs before every release, and each run is recorded here.

| Checkout | Consumers | Result |
|---|---|---|
| before 0.2.0 | at their pins of the time | the table above |
| the 0.3.0 tag (`a0f7183`) | the four at their 0.3.0 pins; BRYX not yet in the script | every step ok: [the review, §7](review-0.3.0.md#7-validation) |
| `a1d426a`, after the review's F1 to F6 | all five at their 0.3.0 pins | every step ok. Electric Pulse: its four `make` targets and 46 gui tests. Megablast: 235 tests with `audio`, builds without. BRYX: 789 tests with `audio` (8 ignored: its live API runs), builds without. M Studio: 14 tests, clippy clean. Polyfall: 24 renders. |

The third run is the first with BRYX, and the first the script could
not have passed against a pin by mistake. Cargo ignores a `[patch]`
whose version differs from the one in the lock, with a warning and a
green build; the manifest here has said 0.3.0 since the tag, whose own
manifest said 0.2.0, which is what every pin locks. The copy's lock is
now updated onto the patch first, and a step whose log carries the
warning fails. M Studio is patched the same way: the script used to
rewrite a path dependency it no longer has. The two earlier runs were on
the code the pins name, so they tested what they said either way.

## Consumer migration

What each consumer does to take 0.2.0, and what it may take up after. The
required steps are a pin bump each; everything else is optional and
independent, and none of it is needed to stay green.

### Electric Pulse

1. `git -C vendor/sonomorph checkout 0.2.0` and commit the submodule bump,
   as ADR-0004 prescribes.
2. Nothing in `src/chip8.rs` changes: `chip8::{render_file_u8, Song,
   JamSession, export_midi, RenderStats, MidiExportStats, JamSection}` and
   `chip8::song::{FxBus, Waveform}` are as they were.
3. The Makefile's `ENGINE_SRC` list is still the same files; they compile
   under its `-Werror` flags, and CI here checks that they keep doing so
   (`scripts/check-contracts.sh`).
4. `make test-engine` runs Sonomorph's own tests with `jam,midi`; they are
   green on the tag.

### Megablast

Done on 2026-12-04 ([chussenot/megablast#7](https://github.com/chussenot/megablast/pull/7)):
the pin, then P7/P8, P11, P12 and P9 as separate commits, each behind
its tests; a 300 s `audiocap` capture loops a theme across its seam in
one studio at the same render load as before. P13 and P14 followed on
2026-12-05 ([chussenot/megablast#9](https://github.com/chussenot/megablast/pull/9)),
on [the library](library-design.md) as built ([chussenot/sonomorph#16](https://github.com/chussenot/sonomorph/pull/16)):
one `Library` for the four themes, warmed on the loader thread, and the
rigs' files embedded by `build.rs` from `Score::inputs` and
`Score::samples`. A 300 s capture is byte-identical; a theme change is
a 1.5 ms parse where it was a 0.4 s decode.

1. `rev = "<0.2.0 commit>"` in both `[dependencies.sonomorph]` and
   `[build-dependencies.sonomorph]`; `cargo update -p sonomorph`.
2. Nothing else is required: `render_score`, `fold_effect`, `LIBRARY`,
   `Clip`, `Command`, `Mixer`, `MixerConfig`, `Sound`, `Studio`, `Param`,
   `Target`, `TargetKind`, `BLOCK_FRAMES`, `QoaStream` and `mulaw::encode`
   are unchanged. `Command` has a new variant, `Volume`; `Msg::Command`
   forwards it without matching, so nothing to add.
3. Then, each on its own, in the order that pays first:
    - **P7, P8**: send `Command::Volume(level)` from the VOLUME setting
      instead of scaling each `Play`'s gain, and give `Cue::priority` to the
      stinger and `megablast_fired` (or leave it: a sound that
      `holds_music` is already stolen last).
    - **P11**: open each theme with `Studio::open_live_looping` and keep it
      across seams; the pass-per-seam logic and the spare studio per seam
      go. `Studio::length` is one pass and `lead_in` where the first starts,
      which is what the seam timing needs.
    - **P12**: replace the `device` module in `src/audio/mod.rs` with
      `output::Device::open(band)` where `Band` implements `output::Mix`
      (one stream, one clock, the mixer's own limiter over the live
      passes), and `Device::open_or_silent` for the machine without a
      device.
    - **P9**: key the render cache on `advanced::score::Score::open(score)?.inputs()`
      instead of hashing every `.inc` in sight.
    - **P13, P14**: [the library](library-design.md): `Library::open_from`
      on the files `build.rs` embeds, `Studio::open_live_looping_in`,
      `Library::warm` for the themes not yet asked for.

### BRYX

The engine's origin ([chussenot/bryx](https://github.com/chussenot/bryx))
tracked the `advanced` branch at 3c2eaf0. The pin to 0.2.0 is
[chussenot/bryx#43](https://github.com/chussenot/bryx/pull/43):

1. `rev` to the 0.2.0 commit in both dependency tables; `cargo update -p
   sonomorph`. Its `audio` feature is `sonomorph/output` and its build
   script takes `render-advanced` and `render`: all three names are as
   they were, and both soundtracks render unchanged.
2. `rendered` in `src/audio/mod.rs` matches `Command` exhaustively to
   retag a cue with its soundtrack, so it needs one arm for `Volume`,
   passed through like `MusicLevel`. Nothing else.
3. Then, optionally: `Output::open_or_silent` in place of `Audio::new`'s
   wrapper (P10), `Sound::priority` for the stingers and `Logo` (P8),
   `Score::inputs` for the render cache's key (P9).

### M Studio

Done on 2026-12-04 ([chussenot/MStudio#11](https://github.com/chussenot/MStudio/pull/11)),
the three steps in one commit:

1. `SONOMORPH_REV` in `mise.toml` to the 0.2.0 commit. Filament renders
   byte-identical (QOA and WAV) with the old pin and with 0.2.0.
2. The live engine is a git dependency at the same `rev` in
   `studio/Cargo.toml`, library included, in place of the sibling
   checkout; a test of the studio fails when the two pins differ. The
   known limit in `docs/internals/studio.md` is closed and the docs no
   longer ask for a checkout beside the repository.
3. The rig's tempo is `Score::open(rig)?.bpm_at(0.0)`, so a tempo set in
   an included file is seen; a scan of the rig's own text was the old way.

Nothing remains on the roadmap for M Studio. The repository has no CI:
its gates are `cargo fmt --check`, `cargo clippy -D warnings` and `cargo
test` of both crates, and `mkdocs build --strict`.

### Polyfall

Done on 2026-12-04 ([chussenot/polyfall#25](https://github.com/chussenot/polyfall/pull/25)):
no code changes. `audio/README.md` now installs the renderer at tag
`0.2.0` and says that a newer engine comes with its own commit
re-rendering every asset after `mise run sound-check`; the 0.2.0 renders
of the committed assets were checked again (16 of 17 effects
bit-identical, `logo.wav` one LSB apart in places as noted above, every
music render the committed length). `sonomorph-render --measure` is
documented there as the equivalent of the measurement half of
`tools/sound/bench.py`, but not wired into CI: `bench.py check` has to
run there without the renderer built.

## Working agreements

- A bead before a change; a lease (pact) on the files while it is made; the
  bead closed with the PR.
- Commits follow Conventional Commits with the subsystem as scope
  (`refactor(mix): ...`, `feat(advanced): ...`, `ci: ...`).
- Golden checksums and fingerprints are never updated to make a test pass.
- No consumer repository is edited; validation is read-only.
