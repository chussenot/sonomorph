---
title: Audit
description: Where Sonomorph stands at 0.1.0 and how its four consumers use it: dependencies, layers, the C boundary, features, the public API, and the debt. The baseline for the refactoring.
---

# Audit

The state of the crate and of its consumers before any refactoring, taken on
2026-12-04 from these checkouts:

| Repository | Revision audited | Depends on Sonomorph at |
|---|---|---|
| [sonomorph](https://github.com/chussenot/sonomorph) | `7432300` (0.1.0 plus tooling files) | — |
| [electric-pulse](https://github.com/chussenot/electric-pulse) | `df001ae` | submodule `vendor/sonomorph` at `d13a522` |
| [megablast](https://github.com/chussenot/megablast) | `0e72f76` | git `rev = c644547` |
| [MStudio](https://github.com/chussenot/MStudio) | `2785638` | path `../../sonomorph` (live), `SONOMORPH_REV=4406271` (renders) |
| [polyfall](https://github.com/chussenot/polyfall) | `727c056` | no crate dependency: `sonomorph-render` as a tool |

Everything here was read from the repositories; nothing was changed in a
consumer. The later pages build on it: [Formats](formats.md),
[Target architecture](target-architecture.md), [Roadmap](roadmap.md).

## Dependency graph

```mermaid
flowchart LR
    subgraph consumers["Consumers"]
        ep["Electric Pulse<br/>egui editor, C tools"]
        mb["Megablast<br/>game"]
        ms["M Studio<br/>live rig, compositions"]
        pf["Polyfall<br/>game"]
    end
    subgraph sono["sonomorph 0.1.0 (one crate)"]
        direction TB
        chip8["chip8<br/>ABC → mu-law"]
        adv["advanced<br/>.score → QOA, live"]
        dev["device (output)"]
        bin["sonomorph-render"]
    end
    cc["cc (build)"]
    cpal["cpal 0.17.3"]
    alsa["libasound2-dev (Linux)"]
    ccomp["a C compiler"]
    vendor["engine/vendor: dr_flac.h, qoa.h"]

    ep -- "submodule @d13a522<br/>features jam, midi<br/>+ engine/chip8/*.c by path" --> chip8
    mb -- "git @c644547<br/>render-advanced<br/>(deps and build-deps)" --> adv
    ms -- "path (unpinned)<br/>render-advanced, output" --> adv
    ms -- "@4406271, built with mise" --> bin
    pf -- "mise run audio" --> bin
    sono -. "render, render-advanced" .-> cc
    cc --> ccomp
    sono -. "output" .-> cpal
    cpal --> alsa
    adv --> vendor
    ep --> cpal
    mb --> cpal
```

Sonomorph has two optional dependencies and no mandatory one:

| Dependency | Kind | Feature | Purpose |
|---|---|---|---|
| `cc` 1.1 | build | `render`, `render-advanced` | Compiles `engine/chip8` and `engine/advanced` into static libraries |
| `cpal` 0.17.3 | normal | `output` | One output stream; its callback runs a mixer or a live player |
| `dr_flac.h`, `qoa.h` | vendored C | `render-advanced` | FLAC decoding of the library's samples; QOA encoding of renders |
| libm | system | `render`, `render-advanced` | `sin`, `pow`, `tanh` in the engines |

With `output` alone, `cargo tree` shows no `cc`: a program that only plays
embedded audio needs no C compiler. Verified on the audited revision.

### What each consumer pins, and how far it is from HEAD

| Consumer | Pin | Commits behind `7432300` | What changed in what it uses |
|---|---|---|---|
| Electric Pulse | `d13a522` | the whole `advanced` merge, the live studio, 0.1.0 | In `chip8`: rustdoc wording ("program" for "game"); `OutputError` is now defined in `src/device.rs` and re-exported at `chip8::OutputError`. `engine/chip8/` differs only in `PROVENANCE.md`: the seven C files the Makefile compiles are byte-identical. |
| Megablast | `c644547` | 0.1.0's version stamp, bd and pact files | Nothing in `src/`, `engine/`, `library/` |
| M Studio (renders) | `4406271` | the block API, live play, `LiveOutput`, the tap, 0.1.0 | `sonomorph-render` is unchanged in behaviour (`src/bin/sonomorph-render.rs`: 4 lines of wording). The studio API it does not use for renders |
| M Studio (live) | sibling checkout | unpinned | Whatever the sibling holds: a reproducibility gap the repository itself lists as a known limit |

## Architecture map

The crate's three layers are drawn in [Architecture](architecture.md). This
is the module map under them, with what gates each file and how big it is
(lines, on the audited revision).

### Rust

| File | Lines | Gate | Role |
|---|---|---|---|
| `src/lib.rs` | 16 | — | `pub mod advanced; pub mod chip8;` and the private `device` under `output` |
| `src/device.rs` | 135 | `output` | `OutputError`, the crate-private `Mix` trait and `Device<C>`: one cpal stream, an mpsc of commands drained with `try_recv`, a scratch buffer grown once |
| `src/chip8/mod.rs` | 55 | — | The chip8 facade and its re-exports |
| `src/chip8/mulaw.rs` | 109 | — | G.711 mu-law `encode`, `decode`, `sample`, `SILENCE` |
| `src/chip8/mixer.rs` | 686 | — | `Sound`, `Command`, `MixerConfig`, `Mixer`, `pan_gains`: mu-law voices, one music loop, ducking, holds, crossfade |
| `src/chip8/output.rs` | 57 | `output` | `Output<S>`: a `Mixer` on the device |
| `src/chip8/render.rs` | 247 | `render` | `render_file`, `render_file_u8`, `RenderError`, `RenderStats`; the C path helpers |
| `src/chip8/song.rs` | 476 | `render` | `Song` and its parts: a read-only view of a parsed ABC score through `sonomorph_song.c` |
| `src/chip8/jam.rs` | 172 | `jam` | `JamSession`, `JamSection`, `MAX_SECTION_SECONDS` |
| `src/chip8/midi.rs` | 67 | `midi` | `export_midi`, `MidiExportStats` |
| `src/advanced/mod.rs` | 60 | — | The advanced facade; re-exports `chip8::{Command, MixerConfig}` |
| `src/advanced/qoa.rs` | 313 | — | `QoaStream`, `QoaError`, `MAX_CHANNELS`: the streaming decoder, bit-exact against the reference |
| `src/advanced/stream.rs` | 174 | — | `QoaPlayer` (crate-private): a QOA stream resampled with Catmull-Rom |
| `src/advanced/mixer.rs` | 614 | — | `Clip`, `Sound`, `Mixer`: the chip8 mixer's state machine over mu-law and QOA sources, equal-power crossfade |
| `src/advanced/effect.rs` | 106 | — | `fold_effect`: a 2× stereo render folded to mono with a 63-tap sinc |
| `src/advanced/output.rs` | 60 | `output` | `Output<S>`: the advanced `Mixer` on the device |
| `src/advanced/render.rs` | 239 | `render-advanced` | `render_score`, `render_score_with`, `Render`, `RenderError`, `LIBRARY` |
| `src/advanced/studio.rs` | 590 | `render-advanced` | `Studio`, `Target`, `TargetKind`, `Param`, `Refused`, `BLOCK_FRAMES`: the block API over `st_studio_*` |
| `src/advanced/live.rs` | 264 | `render-advanced` | `live`, `LiveControl`, `LivePlayer`, `LiveEvent`, `LiveTap`, `QueueFull`: a bounded queue of events into a studio |
| `src/advanced/live_output.rs` | 205 | `render-advanced` + `output` | `LiveOutput`, `LiveOutputError`: a `LivePlayer` on the device |
| `src/bin/sonomorph-render.rs` | 133 | `render` (bin) | The CLI: `.abc` with chip8, `.score` with the studio when `render-advanced` is on |
| `build.rs` | 99 | `render`, `render-advanced` | Two `cc::Build`s: C99, `-O2`, `_DEFAULT_SOURCE`, `_XOPEN_SOURCE=600`, link `m` |

Always compiled, whatever the features: both mixers, the codecs
(`mulaw`, `qoa`, `stream`) and `fold_effect`. That is the run-time half a
program embeds; it has no dependency.

### C

| Tree | Files | Lines | Owner marks |
|---|---|---|---|
| `engine/chip8/` | `abc.c` (1515), `audio_dsp.c`, `audio_engine.c`, `audio_fx.c`, `audio_mix.c`, `audio_seq.c`, `audio_song_builtin.c`, `audio_jam.c` (jam), `midi_export.c` (midi), `sonomorph_song.c`, headers, `tests/`, `PROVENANCE.md` | ~5 000 | `BRYX` for the fork's changes, `SONOMORPH` for changes made here |
| `engine/advanced/` | `studio.c` (1535), `studio_fx.c`, `studio_synth.c`, `studio_sampler.c`, `studio_common.c`, `sonomorph_studio.c`, headers, `tests/`, `PROVENANCE.md` | ~5 400 | Same convention |
| `engine/vendor/` | `dr_flac.h` (~13 000), `qoa.h` | — | Upstream, unmodified |
| `library/` | `instruments/{desk,orchestra,electronic,drumkit,band}.inc`, `samples/` (SFZ maps and FLAC, VSCO 2 CE) | 27 MB | CC0 samples |

The two C files Sonomorph wrote itself, `sonomorph_song.c` and
`sonomorph_studio.c`, are the shims between the engines' internal structs and
fixed, versioned view structs for Rust. Everything else in `engine/` is the
upstream code with marked changes.

## The C/Rust boundary

Every FFI entry point, by wrapper:

| Rust | C | Handle and memory |
|---|---|---|
| `chip8::render_file` | `audio_engine_render_abc_file_s16`, `audio_engine_free_s16` | C allocates the buffer; Rust copies into a `Vec<i16>` and frees it |
| `chip8::render_file_u8` | `audio_engine_render_abc_file`, `audio_engine_free_buffer` | Same, plus an `AudioRenderStats` out-struct (`#[repr(C)]`) |
| `chip8::Song::load` | `sono_song_load`, `sono_song_free`, `sono_song_info`, `sono_song_instrument`, `sono_song_pattern`, `sono_song_fx_bus`, `sono_song_voice`, `sono_song_arrangement`, `sono_song_voice_steps`, `sono_song_view_size` (tests) | Opaque `AbcMusic`; fixed view structs copied out; a test checks each view's `sizeof` on both sides |
| `chip8::JamSession` | `audio_jam_session_open`, `_render_next`, `_iteration`, `_arrangement_offset`, `_slots_per_section`, `_close` | Opaque handle in `NonNull`, freed in `Drop`; `unsafe impl Send` |
| `chip8::export_midi` | `midi_export_abc_file` | Writes to a temporary path, renamed on success |
| `advanced::render_score(_with)` | `st_render_score_lib`, `st_render_free` | `StRender` out-struct; frames copied to a `Vec<f32>` then freed |
| `advanced::Render::to_s16`, `to_qoa` | `sono_studio_to_s16`, `sono_studio_to_qoa`, `sono_free` | The dither and the seamless QOA encode stay in C so a build script and the CLI write the same bytes |
| `advanced::Studio` | `st_studio_open`, `_open_live`, `_close`, `_count`, `_name`, `_find`, `_note_on`, `_note_off`, `_all_off`, `_set`, `_set_send`, `_block`, `_rate`, `_is_loop`, `_total`, `_position`, `_lead_in`, `_length` | Opaque `StStudio` in `NonNull`, freed in `Drop`; `unsafe impl Send`; `next_block` borrows the studio's own buffers for one block |

Conventions the boundary follows, all of them worth keeping:

- **Errors cross as text in a caller-provided buffer** (`char err[]`,
  `errlen`), turned into `RenderError::Score(String)` or
  `RenderError::Parse(path)`. No `errno`, no globals.
- **No mutable statics in either engine.** A grep of `static` finds constant
  tables only (`note_semitones`, `x_table`). Two studios or two renders on two
  threads do not share state, which is what makes `unsafe impl Send` sound
  and lets Megablast open studios on a loader thread.
- **Allocation happens at open and parse time, not in the block path.**
  `studio.c` reallocates note and ramp arrays while parsing, the sampler
  decodes FLAC at open; `st_studio_block` and the mixers allocate nothing.
  `tests/no_alloc.rs` and `tests/studio_live.rs::playing_never_allocates`
  count allocator calls to prove it.
- **Paths go through `CString`** with the interior-NUL check in one helper
  (`chip8::render::c_path`); the studio's `@library/` prefix resolves in C
  against the library path Rust passes.
- **Compiler flags are BRYX's**: C99, `-O2`, the POSIX feature macros. The
  golden checksums in `tests/render.rs` depend on them; changing a flag is a
  change to the rendered samples.

One contract is not visible from Rust: **Electric Pulse compiles
`engine/chip8/*.c` directly**, by file name, with `-Iengine/chip8`, for its
C tests (`tests/test_abc.c`), its jam tool and its MCP server. The file
names, the headers' names and the public C functions of the chip8 tree are
therefore an interface, not an implementation detail.

## Feature matrix

| Feature | Implies | Compiles | Needs | Meant for |
|---|---|---|---|---|
| (none) | — | Both mixers, the codecs, `fold_effect` | nothing | A program that embeds pre-rendered audio and runs its own device |
| `render` | `cc` | `engine/chip8` into `libsonomorph_chip8.a`; `render_file`, `Song`; the `sonomorph-render` binary | a C compiler | A build script, an editor, a tool |
| `render-advanced` | `cc` | `engine/advanced` and `engine/vendor` into `libsonomorph_studio.a`; `render_score`, `Studio`, `live`, `LivePlayer` | a C compiler | A build script; a program that plays the studio live |
| `jam` | `render` | `audio_jam.c` into the chip8 library; `JamSession` | as `render` | Electric Pulse |
| `midi` | `render` | `midi_export.c`; `export_midi` | as `render` | Electric Pulse |
| `output` | `cpal` | `device`, `chip8::Output`, `advanced::Output`; with `render-advanced`, `LiveOutput` | ALSA headers on Linux | A program that lets Sonomorph own the device |

What the matrix guarantees today, checked by CI (clippy on each feature
alone and on all of them, `-D warnings`):

- rendering and output are independent: every combination builds;
- `output` without `render*` links no C;
- `render` (chip8) never compiles `engine/advanced`, and `render-advanced`
  never compiles `engine/chip8`.

There is no `default` feature: a consumer always names what it needs.

Tests and what they need (`[[test]] required-features`):

| Test | Needs | Checks |
|---|---|---|
| unit tests, `no_alloc` | none | Mixers, codecs, `fold_effect`; no allocation on the callback path |
| `probes`, `render`, `song`, `engine`, `docs` | `render` | One ABC per engine feature; **FNV-1a checksums** of BRYX's renders; the song view; the engine's own C tests under ASan/UBSan; every `abc` block in `docs/` |
| `jam`, `midi` | `jam`, `midi` | Sections and MIDI files |
| `studio_probes`, `studio_render`, `studio_blocks`, `studio_live` | `render-advanced` | One `.score` per feature; **RMS fingerprints per quarter second** (0.1 %); blocks equal the render bit for bit; live play, parameters, the queue, no allocation |

## Public API inventory

Every path a consumer can name on 0.1.0. A change to any of these is a
breaking change for the consumer listed next to it.

### `sonomorph::chip8`

| Item | Gate | Used by |
|---|---|---|
| `mulaw::{encode, decode, sample, SILENCE}` | — | Megablast (`encode` in `build.rs`) |
| `trait Sound { fn pcm(self) -> &'static [u8]; fn holds_music(self) -> bool }` | — | Electric Pulse's player (indirectly), examples |
| `enum Command<S> { Play { sound, gain, pan, pitch, duck }, Music(Option<S>), MusicLevel(f32), Enable { effects, music }, CutHeld }` | — | Megablast (via `advanced`) |
| `struct MixerConfig { sample_rate: f32, voices, music_gain, duck_level, crossfade_secs, duck_release_secs, master, cut_secs }` + `Default` (22 050 Hz, 32 voices) | — | Megablast (via `advanced`, `voices: 48`) |
| `struct Mixer<S>`: `new(rate)`, `with_config(config, rate)`, `config()`, `apply(Command)`, `render(&mut [f32], channels)`, `voice_count()`, `music_track()` | — | — |
| `fn pan_gains(pan) -> (f32, f32)` | — | — |
| `struct Output<S>`: `open()`, `open_with(config)`, `send(Command)`, `sample_rate()`; `OutputError { NoDevice, UnsupportedFormat(String), Device(String) }` | `output` | examples |
| `fn render_file(path, rate) -> Result<Vec<i16>, RenderError>` | `render` | `sonomorph-render` |
| `fn render_file_u8(path, rate) -> Result<(Vec<u8>, RenderStats), RenderError>` | `render` | Electric Pulse |
| `enum RenderError { SampleRate(u32), Path(PathBuf), Io { .. }, Engine(PathBuf), Parse(PathBuf) }` | `render` | Electric Pulse (as text) |
| `struct RenderStats { sample_count, duration_ms, min_sample, max_sample, peak, clipping_count, checksum, render_time_ms }` | `render` | Electric Pulse (re-exported as `AudioRenderStats`) |
| `song::{Song, Instrument, Pattern, FxBus, Voice, Waveform}`; `Song::load(path)` | `render` | Electric Pulse (browser and editor views) |
| `JamSession::open(path, seed, section_seconds)`, `render_next(rate) -> JamSection`, `iteration()`, `arrangement_offset()`, `slots_per_section()`; `JamSection { samples, iteration, arrangement_offset, slots_per_section }`; `MAX_SECTION_SECONDS` | `jam` | Electric Pulse |
| `fn export_midi(abc, out) -> Result<MidiExportStats, RenderError>`; `MidiExportStats { track_count, note_count, ticks_per_quarter, tempo_bpm }` | `midi` | Electric Pulse |

### `sonomorph::advanced`

| Item | Gate | Used by |
|---|---|---|
| `Command`, `MixerConfig` (re-exports of chip8's) | — | Megablast |
| `enum Clip { MuLaw(&'static [u8]), Qoa(&'static [u8]) }`; `trait Sound { fn clip(self) -> Clip; fn holds_music(self) -> bool }` | — | Megablast |
| `struct Mixer<S>` (same methods as chip8's) | — | Megablast (`with_config`, `apply`, `render`) |
| `qoa::{QoaStream, QoaError, MAX_CHANNELS}`; `QoaStream::new(bytes)`, `channels()`, `sample_rate()`, `len()`, `position()`, `rewind()`, `next_frame()` | — | Megablast (lengths of its loops) |
| `fn fold_effect(&[i16]) -> Vec<i16>` | — | Megablast (`build.rs`) |
| `struct Output<S>` (as chip8's), `OutputError` | `output` | — |
| `const LIBRARY: &str` (`CARGO_MANIFEST_DIR/library`) | `render-advanced` | Megablast (`build.rs` cache key) |
| `fn render_score(path, Option<rate>) -> Result<Render, RenderError>`; `render_score_with(path, rate, Option<library>)` | `render-advanced` | Megablast, `sonomorph-render` |
| `struct Render`: `frames()`, `frame_count()`, `sample_rate()`, `is_loop()`, `to_s16()`, `to_qoa()` | `render-advanced` | Megablast, `sonomorph-render` |
| `enum RenderError { SampleRate(u32), Path(PathBuf), Score(String) }` | `render-advanced` | Megablast (as text) |
| `struct Studio`: `open`, `open_with`, `open_live`, `open_live_with`, `next_block`, `names`, `find`, `note_on`, `note_off`, `all_notes_off`, `set`, `set_send`, `sample_rate`, `is_live`, `is_loop`, `total`, `position`, `lead_in`, `length`; `BLOCK_FRAMES = 32` | `render-advanced` | Megablast (live passes) |
| `enum Target { Instrument(u8), Bus(u8), Aux(u8), Master }`, `enum TargetKind { Instrument, Bus, Aux }` | `render-advanced` | Megablast, M Studio |
| `#[non_exhaustive] enum Param` (27 variants: `Gain`, `Cutoff`, `Pitch`, `Pan`, `Resonance`, the amp and filter envelopes, `FilterEnv`, `Drive`, `Sub`, `Noise`, `PulseWidth`, `Glide`, LFO 1 and 2 rate/pitch/cutoff/amp) | `render-advanced` | Megablast (4), M Studio (all 27, by name) |
| `struct Refused` | `render-advanced` | both (ignored) |
| `fn live(studio, capacity) -> (LiveControl, LivePlayer)`; `LiveControl::send(LiveEvent)`; `LivePlayer::{render, tap, studio, refused}`; `LiveTap::{drain, dropped}`; `enum LiveEvent { NoteOn, NoteOff, AllNotesOff, Set, SetSend }`; `QueueFull` | `render-advanced` | M Studio (`LiveEvent`) |
| `struct LiveOutput`: `open(path, capacity)`, `open_with`, `open_tapped(path, capacity, blocks)`, `send`, `control`, `names`, `find`, `sample_rate`, `latency_frames`; `LiveOutputError { Output, Score }` | `render-advanced` + `output` | M Studio |

### Binaries and examples

| Item | Gate | Used by |
|---|---|---|
| `sonomorph-render <in.abc\|in.score> <out.wav\|qoa\|f32\|s16> [rate]` | `render` (+ `render-advanced` for `.score`) | M Studio (`mise run render`), Polyfall (`mise run audio`), Megablast's scripts |
| examples `play`, `live`, `live_offline`, `examples/rig.score`, `examples/shared/groove.rs` | per example | documentation |

## Format architecture

Two text formats, two parsers, no conversion between them:

| | ABC (chip8) | `.score` (advanced) |
|---|---|---|
| Parsed by | `engine/chip8/abc.c` into `AbcMusic`, then `SeqSong` (steps) | `engine/advanced/studio.c` into `Score` (notes, ramps, includes) |
| Time | Steps of `step_ms` at `bpm`, swing in percent | Beats at a tempo map (`tempo <beat> <bpm>`), seconds for tails |
| Pitch | Note names; stored as one frequency per step (`Voice::steps: Vec<f64>`) | MIDI note numbers as `f32` (cents allowed) |
| Instruments | Up to 12 voices: waveform, duty, ADSR, vibrato, glide, FX bus | Up to 48 named instruments: synth patches or SFZ sample sets, from `include` files |
| Structure | `%%pattern`, `%%arrangement`, jam variations | `include x.inc at=<beat> transpose=<n>`; no sections or repeats |
| Mix | 4 FX buses (delay, drive, lowpass, sidechain, ladder) | 8 buses, 6 aux returns, master; sends; `ramp` automation on gain, cutoff, pitch |
| Rust view | `chip8::song::Song` (read-only) | none |
| Export | MIDI (`export_midi`) | none |

[Formats](formats.md) assesses whether one representation should sit under
both and recommends what to do.

## Consumer integration matrix

| | Electric Pulse | Megablast | M Studio | Polyfall |
|---|---|---|---|---|
| Form | git submodule, `path = "vendor/sonomorph"` | git dependency, `rev` pinned | `path = "../../sonomorph"` (studio crate); a mise task clones and builds the CLI at `SONOMORPH_REV` | none: the CLI, built by mise |
| Features | `jam`, `midi` (so `render`) | `render-advanced` in `[dependencies]` and `[build-dependencies]` | `render-advanced`, `output` | `render`, `render-advanced` (the CLI) |
| Engine | chip8 | advanced (and `chip8::mulaw`) | advanced | advanced (offline) |
| Build-time render | its own tools (Makefile) | `build.rs`: 10 music cues to QOA at 48 kHz, 51 effects to mu-law at 22 050 Hz via `fold_effect`; cached in `OUT_DIR` by a hash of score, includes, library and version; on threads | no | `mise run audio`: `.score` → WAV/OGG in `assets/` |
| Run-time engine | `render_file_u8` for previews, `Song` for the browser and editor, `JamSession` on a worker thread, `export_midi` | `Studio::open_live` per theme pass at the device's rate, on a loader thread; `Param::{Cutoff, Gain, Drive, Pitch}` from the game's mood | `LiveOutput::open_tapped`, every `Param` by name from a MIDI controller | no (macroquad plays the files) |
| Audio device | its own `cpal` stream | its own `cpal` stream, summing `advanced::Mixer` and the live passes under one `tanh` | Sonomorph's (`LiveOutput`) | macroquad's |
| Also compiles | `engine/chip8/*.c` by path: `test_abc`, `bench_audio`, `export_midi`, the jam tool, the MCP server | — | — | — |
| Golden tests of its own | `tests/test_abc.c`, showcase checksums | audio tests on `Band` and `Director` | control-crate tests | desk tests (no audio) |
| Reproducible against | the submodule pin | the git rev | the CLI pin only; the live engine is whatever sits beside the repository | the CLI pin |

What each consumer has asked of Sonomorph, in its own documents:

| Source | Ask | Where it lands |
|---|---|---|
| Megablast `MUSIC_PRODUCTION.md` §6 P1 | a true-peak limiter | backlog (engine DSP) |
| P2, P3, P4, P5 | `trim`, instrument substitution and repetition in `include`, a `swing` line | `.score` language, backlog |
| P6 | `sonomorph-render --measure` | `sono-pdd.3` |
| P7, P8 | `Command::Volume`, `Sound::priority` | `sono-0ia.5` |
| P9 | `advanced::score_inputs(path)` for an exact cache key | `sono-pdd.1` |
| P10 | `Output::open_or_silent` | `sono-0ia.3` |
| P11 | a live studio that loops | `sono-0ia.2` |
| P12 | one device for the mixer and a live studio (a public `Mix`) | `sono-0ia.1` |
| P13, P14 | embedded rigs, a shared decoded library | `sono-0ia.4` (design) |
| P15 | a measured worst case per block | `tests/studio_live.rs::how_long_a_block_takes` exists; publish it |
| M Studio `docs/internals/studio.md` | the tempo is read from the rig's own file, not its includes | `sono-pdd.1` |
| M Studio `studio.md` | the live engine is not the pinned one | migration instructions, `sono-hm8.6` |
| M Studio `NOTES.md` limits 1, 6, 7 | sections and repeats; automation of sends, pan, resonance; the echo follows the first tempo only | `.score` language, backlog |
| Electric Pulse ADR-0004 | engine changes go through a Sonomorph PR, then a submodule bump; no `repr(C)` mirrors in the GUI | the compatibility rules in [Target architecture](target-architecture.md) |

## Technical debt

Ordered by how much it costs the consumers today. Each item names its bead.

1. **Two mixers with one state machine.** `src/chip8/mixer.rs` and
   `src/advanced/mixer.rs` carry the same ducking, held-music, pending-track,
   voice-stealing and `Enable` logic; they differ in the sample source (mu-law
   only, or mu-law and QOA) and the crossfade curve (linear, equal-power). A
   fix in one is a fix to remember in the other. The shared vocabulary
   (`Command`, `MixerConfig`, `pan_gains`) is defined in chip8 and re-exported
   by advanced, so a consumer of the advanced engine reads chip8's rustdoc
   for it. `sono-sx1.1` to `sono-sx1.3`.
2. **The device layer is private.** `device::Mix` and `Device` are
   `pub(crate)`, so a program that must sum a mixer and a live studio in one
   callback (Megablast) reimplements the stream and re-applies the limiter
   with `tanh(atanh(y) + x)`. `sono-0ia.1`.
3. **A live studio cannot loop.** `studio.c` forces `loop = 0` when live
   (line 988), so a looping theme is a sequence of studios opened ahead of
   each seam, 120 MB and half a second each. `sono-0ia.2`.
4. **No way to read a parsed `.score`.** chip8 has `Song`; the studio has
   nothing, so M Studio reads the tempo with its own text scan and Megablast
   hashes every `.inc` it can find. `sono-pdd.1`.
5. **`LIBRARY` is a source-tree path.** It is right for a build script and
   for a checkout, wrong for a binary moved to another machine, and it makes
   the crate 27 MB: above crates.io's limit, so Sonomorph is distributed by
   git, path and submodule only. Documented as a constraint; a packed library
   is `sono-0ia.4`.
6. **No consumer build in CI.** A change that breaks a consumer is found when
   the consumer bumps its pin. `sono-hm8.1`.
7. **M Studio's live engine is unpinned.** Not Sonomorph's debt, but the
   reason its migration instructions start with a pin. `sono-hm8.6`.
8. **The advanced module says "in development" in its rustdoc** while 0.1.0
   ships it to three consumers. Decide what is stable and say so.
   `sono-1st.1`.
9. **The CLI's `.score` path depends on a feature of the binary**, not of
   the input: `sonomorph-render` built with `render` alone refuses a
   `.score` at run time. Acceptable, but the error should say which feature
   to build with (it does) and the install line in its docs should always
   name both (it does). No action.
10. **Docs are flat by test design.** `tests/docs.rs` reads `docs/*.md`
    only, which keeps every page at the top level; the navigation groups
    them. No action: the constraint is cheap and documented.

Not debt, and worth saying so: the golden tests (checksums, fingerprints,
blocks equal to renders, no allocation, sanitizers on the C tests) are the
asset the refactoring stands on. They are never updated to make a change
pass.
