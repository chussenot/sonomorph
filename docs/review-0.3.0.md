---
title: Review of 0.3.0
description: An evidence-based assessment of Sonomorph 0.3.0 as the audio foundation of M Studio, Electric Pulse, Megablast, Polyfall and BRYX, and the small improvements it recommends, each with its design, its tests and its consumer.
---

# Review of 0.3.0

Taken on 2026-12-05 from tag `0.3.0` (`a0f7183`), with every consumer at
that pin: Megablast `0dac8b8`, BRYX (`chussenot/bryx#44`), M Studio
(`chussenot/MStudio#12`), Polyfall (`chussenot/polyfall#26`), Electric
Pulse (`chussenot/electric-pulse#3`). Everything below was measured on the
checkout or read from the repositories; the numbers are from one Linux
machine (a shared cloud VM, rustc 1.100.1, gcc) and are given for their
order of magnitude.

The question the review answers: is 0.3.0 a dependable foundation that
five programs can reuse without bending to each other? The answer is yes,
with a short list of places where the guarantees the documentation makes
are not quite the ones the code gives, and a longer list of additive
improvements each consumer has asked for. Nothing here restarts the
architecture. The decisions of the [audit](audit.md), the
[target architecture](target-architecture.md) and the
[library design](library-design.md) hold; this page checks them against
what shipped and says what comes next. The work is tracked under the
epic `sono-3o1`.

## 1. The architecture as it is

### What 0.3.0 is

| | Lines | Role |
|---|---|---|
| `src/` | 6 525 | Two engine facades, one private mixer state machine, the device, the CLI |
| `tests/` | 4 373 | 20 test binaries, 176 tests, one ignored measurement; 30 s with every feature |
| `engine/chip8/` | 5 521 | The ABC synthesizer, integer DSP, bit-exact goldens |
| `engine/advanced/` | 5 439 | The studio: `.score` parser, synth, sampler, effects, the live and library APIs |
| `engine/*/tests/` | 3 185 | Each C module's own checks; the chip8 ones run under ASan and UBSan in CI |
| `engine/vendor/` | 14 200 | `dr_flac.h`, `qoa.h`, unmodified |
| `library/` | 27 MB | 5 `.inc` palettes, 24 SFZ maps, 295 FLAC files (CC0); about 114 MB decoded |
| `docs/` | 2 671 | 14 pages, every `abc` and `score` fence rendered by a test |

The three layers of [Architecture](architecture.md) are what the code
does. Checked on the tag:

- **The split of rendering from playback holds.** `cargo tree` with
  `output` alone lists `cpal` and its ALSA bindings and no `cc`; with
  `render` or `render-advanced` alone it lists `cc` and no `cpal`; with
  none it lists nothing. `scripts/check-contracts.sh` keeps it so in CI.
- **The two engines stay apart.** `render` compiles eight chip8 files
  (ten with `jam` and `midi`); `render-advanced` compiles six studio
  files and the two vendored headers; neither includes the other's
  headers. A clean release build of both engines and the device takes 8 s
  here (1.6 s when only Rust changed, 6.4 s when `studio.c` changed);
  the rlib is 2.5 MB.
- **The shared mixer is one state machine.** `src/mix/engine.rs` (346
  lines) runs voice stealing, the duck, the hold, the crossfade and the
  soft limit for both `chip8::Mixer` and `advanced::Mixer`;
  `tests/mixer_golden.rs` pins each one's output bit for bit.
- **The goldens are the asset.** chip8 checksums (`tests/render.rs`),
  studio fingerprints (`tests/studio_render.rs`), blocks against renders
  (`tests/studio_blocks.rs`), the live loop against the offline loop
  (`tests/studio_live.rs`), the mixers (`tests/mixer_golden.rs`), and no
  allocation on the callback (`tests/no_alloc.rs`). None was edited to
  pass in 0.2.0 or 0.3.0.

### What the consumers use

Read from each repository's imports at its 0.3.0 pin:

| Consumer | Form | Features | What it names |
|---|---|---|---|
| Electric Pulse | submodule, path dependency; `engine/chip8/*.c` by file name in its Makefile | `jam`, `midi` | `chip8::{render_file_u8, Song, song::{FxBus, Waveform}, JamSession, JamSection, export_midi, MidiExportStats, RenderStats}` |
| Megablast | git `rev`, in `[dependencies]` and `[build-dependencies]` | `render-advanced` (build), `output` (run) | `advanced::{Command, Clip, Sound, Mixer, MixerConfig, Studio, Library, Files, Param, Target, TargetKind, BLOCK_FRAMES, RenderError, render_score, fold_effect, Score, LIBRARY, qoa::QoaStream}`, `output::{Device, Mix}`, `chip8::mulaw` |
| BRYX | git `rev`, both tables | `render`, `render-advanced` (build), `output` (run) | `advanced::{Command, Clip, Sound, Output, MixerConfig, render_score, fold_effect, LIBRARY, qoa::QoaStream}`, `chip8::{render_file, mulaw}` |
| M Studio | git `rev` (live), the CLI at `SONOMORPH_REV` (renders) | `render-advanced`, `output` | `advanced::{LiveOutput, LiveEvent, Param, Score, Target, TargetKind}` |
| Polyfall | the CLI only | `render`, `render-advanced` | `sonomorph-render` |

Five programs, five shapes of dependency, and every one of them names
only what its engine exports at the path it always had. No consumer
reaches into `mix`, `stream` or the C beyond `engine/chip8/` (which is an
interface by [principle 5](target-architecture.md#principles)).

### Findings

Each is a gap between a guarantee the documentation makes and what the
code does, or a cost a consumer pays today. They are small; that is the
point.

**F1. The device's callback frees memory.** `output::Device` hands
commands to its callback over `std::sync::mpsc::channel`, the unbounded
one, and the callback drains it with `try_recv`. Measured with a counting
allocator: draining 1 000 messages makes 32 allocator calls on the
receiving side, one every 31 messages (the channel frees a block as the
reader leaves it). The same program on `sync_channel` makes none. The
callback's scratch buffer is also grown on the first callback
(`scratch.resize`). `tests/no_alloc.rs` tests the mixers, not the
device, so nothing catches it. `LivePlayer` already uses the bounded
channel and is clean. Every consumer that lets Sonomorph own the device
is on this path: BRYX (`advanced::Output`), M Studio (`LiveOutput`),
Megablast (`Device`). A free every 31 commands is not audible on a desktop
allocator, and it is not the contract: "neither may block, and neither
should allocate or free" is what the `Mix` rustdoc asks of the
program's own mix. Fix: `sono-8tt`, §5.1.

**F2. The library decodes under its lock.** `Library::set` holds the
`sets` mutex across `st_sfz_load_from`, which decodes a map's FLAC
(hundreds of milliseconds for the strings). Two threads warming different
scores serialize completely, and `bytes()` or `maps()` called from the
program's thread waits for a decode in flight. Megablast warms on one
loader thread and reads `bytes()` nowhere yet, so it costs nothing
today; it is a lock that a program will find the first time it uses two
threads. Fix: `sono-bn7`, §5.2.

**F3. The worst block is unmeasured in the open.** `docs/advanced.md`
says it: "there is no measurement of the worst case on an audio thread".
`tests/studio_live.rs::how_long_a_block_takes` exists and is ignored.
Run here in release, 24 voices (12 synth pad, 12 sampled strings) on the
limiter probe, 6 000 blocks:

| Per 32 frames (667 µs of audio) | |
|---|---|
| median | 39 µs |
| 99th percentile | 61 µs |
| worst | 2 167 µs (block 5 919 of 6 000; one outlier on a shared VM, the kind a game's callback must survive) |

So the studio spends under a tenth of real time at 24 voices, and the
outlier is the scheduler's, not the engine's. Megablast measures its own
callback and falls back to pre-rendered loops past a 60 % load
(`src/audio/mod.rs`, `Guarded`); it asked for a way to budget before
the overload (P15). Fix: `sono-c25`, §5.3.

**F4. There is no choice of device or buffer.** `Device::try_open` takes
the default device at its default configuration; `cpal`'s
`BufferSize::Fixed` is never asked for. M Studio warns its player when
the sink is Bluetooth and can do nothing else. Latency for a played
instrument is the device buffer plus the limiter's 5 ms, and the first
term is the one a program cannot set. Fix: `sono-ax0`, §5.4.

**F5. CI is one platform.** `ci.yml` runs on `ubuntu-latest` only.
`build.rs` has MSVC branches and `cc` finds any compiler, but no build
has run them. One line in `engine/chip8/abc.c` (`__attribute__((unused))`
on `validate_fx_bus`) does not compile under MSVC. Electric Pulse is an
`eframe` editor meant to run anywhere; M Studio's player plays on
whatever has a MIDI port. Fix: `sono-de4`, §5.5.

**F6. One consumer is outside the validation script.**
`scripts/check-consumers.sh` builds Electric Pulse, Megablast, M Studio
and Polyfall against the checkout. BRYX, where both engines come from
and the one consumer that matches `Command` exhaustively (its
`rendered` retags every variant), is not in it. The pin to 0.3.0 was
verified by hand (789 tests). Fix: `sono-d1b`, §5.6.

**F7. The tag and the manifest disagree.** Tag `0.3.0` points at a
commit whose `Cargo.toml` says `version = "0.2.0"`; every consumer's
lockfile reads `sonomorph v0.2.0` at the 0.3.0 commit.
`chussenot/sonomorph#19` bumps it; the choice of retagging is the
maintainer's. A check on tag pushes keeps it from happening again:
`sono-mmm`.

**F8. The rustdoc says "in development" of what three consumers ship.**
`advanced`'s module docs and `docs/advanced.md` still carry the
0.1.0 warning. The audit listed it (debt 8); 0.2.0 and 0.3.0 were both
additive and said so. What is stable deserves to be said: `sono-nez`, §3.

**F9. A consumer is at the studio's limits.** M Studio's *Filament* uses
46 of `MAX_INST` 48 instruments and 8 of `MAX_BUS` 8 buses
(`compositions/filament/NOTES.md`, limit 8). Both are constants of one
heap-allocated block; raising them changes no render. `sono-4i7`.

Not findings, and worth saying: the C boundary is as the audit described
it, with 98 `unsafe` sites in eight files and four `unsafe impl Send`
(`Studio`, `JamSession`, `SampleSet` twice), each with its invariant
written next to it; the engines have no mutable static (a grep of
`engine/advanced/*.c` finds none); the library's callbacks into Rust are
wrapped in `catch_unwind`; the view structs have a size test on both
sides; and the `Param` enum's order is pinned to `ST_PARAM_*` by
`Param::ALL.len() == 27`. Nothing in the FFI needs a rewrite.

## 2. Dependencies and features

### The dependency tree, by feature

```text
(none)            sonomorph                       nothing
render            sonomorph -> cc 1.11 (build)    a C compiler, libm
render-advanced   sonomorph -> cc 1.11 (build)    a C compiler, libm
jam, midi         as render                       (add one C file each)
output            sonomorph -> cpal 0.17.3        -> alsa 0.11 -> alsa-sys, libc, pkg-config (Linux)
                                                  -> dasp_sample, bitflags, cfg-if
```

Two optional dependencies, no mandatory one, and the run-time half (the
mixers, the codecs, `fold_effect`) has none at all. This is the right
shape and the review proposes no new dependency. In particular:

| Considered | Decision | Why |
|---|---|---|
| A MIDI input dependency (`midir`) for a controller API | No | M Studio owns its MIDI stack (`control` crate: parsing, framing, a device profile, a mapping) and nothing in it belongs to the engine. A second consumer with a controller would reopen this; none has one. |
| An SPSC ring crate for the device queue | No | `std::sync::mpsc::sync_channel` is already the queue `LivePlayer` uses and is allocation-free on both sides (measured); F1 is fixed with it. |
| A workspace: `sonomorph-core`, `sonomorph-chip8`, `sonomorph-studio` | No, as the target architecture said | Five consumers in three dependency forms would coordinate three versions for what five features already separate. Build cost follows features: `output` alone compiles in seconds with no C. |
| Splitting the library into its own crate | No | 27 MB over crates.io's limit either way; a separate repository would split the provenance (`curate.py`, the SFZ maps, the `.inc` palettes) from the engine that reads them, and `Library::open_from` already lets a program ship any subset. See §1 of the investigation below. |

### The feature set

The five features are orthogonal where they should be and nested where
they must be (`jam` and `midi` imply `render`). Three observations:

1. **No feature is a trap.** Each builds alone under clippy
   `-D warnings` in CI, and the pairs a consumer uses (`render-advanced`
   with `output`, `jam` with `midi`) are the ones the examples and tests
   exercise.
2. **`LIBRARY` is still a source-tree path** (audit, debt 5). At 0.3.0
   this is right for what it is used for: a build script, the CLI, and
   the key a packed rig's files are embedded under. A binary that moves
   machines uses `Library::open_from`. The constant should stay and its
   rustdoc should say exactly that.
3. **A `library` feature is not needed.** The library is data; nothing
   compiles against it. A consumer that does not want it clones without
   it, or embeds the subset `Score::samples` lists.

## 3. Public API and compatibility

### Tiers

What every consumer names (§1) is the floor: none of it changes shape in
0.x without a migration line in the CHANGELOG and a pin bump each
consumer can take at its own pace. Above that floor:

| Tier | Items | Rule |
|---|---|---|
| **Stable** | `chip8::{render_file, render_file_u8, RenderError, RenderStats, Song, song::*, JamSession, JamSection, export_midi, MidiExportStats, mulaw, Mixer, Sound, Command, MixerConfig, pan_gains, Output}`; `advanced::{render_score, render_score_with, Render, RenderError, LIBRARY, Mixer, Sound, Clip, Command, MixerConfig, Output, fold_effect, qoa::*, Studio, Target, TargetKind, Param, Refused, BLOCK_FRAMES, Score, Library, Files, live, LiveControl, LivePlayer, LiveEvent, LiveTap, QueueFull, LiveOutput, LiveOutputError}`; `output::{Mix, Device, OutputError}`; the five feature names; the `sonomorph-render` command line | Additive only. A rename keeps the old path. A removal is a major version. |
| **Open to growth** | `Param` (already `#[non_exhaustive]`), `LiveEvent`, `Clip`, the three error enums | Variants may be added in a minor. At 0.4.0 these gain `#[non_exhaustive]` (`sono-nez`): no consumer matches any of them exhaustively (checked: M Studio and Megablast construct `LiveEvent` and read errors as text). |
| **Deliberately exhaustive** | `Command` | BRYX's `rendered` matches every variant to retag a cue with its soundtrack, and wants the compiler to say so when one is added, as it did for `Volume`. Keep it exhaustive; a new variant is a one-arm migration for BRYX, noted in the CHANGELOG. |
| **Internal** | `mix` (the state machine, `Backend`), `advanced::stream` (`QoaPlayer`), the `ffi` modules, the `sources` plumbing, `engine/advanced/studio.c`'s `Score` and `StStudio` layouts | May change at will. Guarded by the goldens, not by consumers. |
| **An interface by file name** | `engine/chip8/*.c` and `.h` as Electric Pulse's Makefile lists them | Kept by `check-contracts.sh` in CI. |

*Correction, on doing `sono-nez`: `Clip` is matched exhaustively, by
Megablast (`cue.rs`, `live.rs`) and by BRYX (`cues.rs`), so it belongs
with `Command` in the deliberately exhaustive tier and did not gain
`#[non_exhaustive]`. The other items of the growth tier did; the
[compatibility page](compatibility.md) is the statement as published.*

The C side has the same tiers: `sonomorph_song.h`, `sonomorph_score.h`
and `sonomorph_studio.h` are Sonomorph's and fixed (view structs with size
tests, opaque handles, errors in a caller's buffer); `studio.h`'s
`st_studio_*` and `st_sfz_*` are the engine's public entry points and
stable; everything `static` in a `.c` is internal.

### What the rule costs and what it buys

Three consumers pin by git `rev`, one by submodule, one by the CLI's
tag. A breaking change costs five pull requests and a day; an additive
one costs a pin bump, which this week took the same five pull requests
and an afternoon, all green on the first run. The rule is cheap because
the goldens make it cheap: a change that is not heard passes them, and a
change that is heard is a release note.

### The ABI

`#[repr(C)]` crosses the boundary in four places: the view structs
(sizes tested on both sides), `Sources` (two function pointers and two
contexts), `AudioRenderStats` and `StRender`. Enum discriminants cross as
`c_int` by `as` casts in three places (`Param`, `TargetKind`, `Open`),
each pinned by a test or a C `enum` with the same order. `c_long` is the
one type whose width differs by platform: a live studio's `total` is
`LONG_MAX`, which on Windows is 2³¹ frames, twelve hours at 48 kHz, after
which `next_block` returns silence. Worth a line in the rustdoc, not a
change.

## 4. The areas of investigation

### 4.1 The instrument library and assets

| Question | Answer | Evidence |
|---|---|---|
| How is it packaged and loaded? | In the repository, read by path at build and run time; decoded per studio, or once per `Library`; or from bytes a program supplies. | `library/README.md`; `Library::{open, open_at, open_from}`; Megablast embeds 108 MB once and opens a theme in 1.5 ms where a decode took 0.4 s. |
| Selective packaging? | Already possible and in use: `Score::inputs` plus `Score::samples` list exactly the files a rig reads; a build script embeds those. Nothing more is needed in the crate. | Megablast's `build.rs` and `rigs::file`. |
| External libraries? | `Library::open_at(dir)` and `Score::open_with(path, Some(dir))` resolve `@library/` against any directory; a game's own instruments live with the game. | BRYX's gameplay effects do this. |
| An independent subsystem? | No. The library is one module (`src/advanced/library.rs`, 419 lines) over three C entry points, and its only consumer is the studio. A crate or a service would add a version to coordinate and move the SFZ loader away from the sampler that plays it. | §2 above. |
| SFZ compatibility and provenance? | Preserved: the loader's subset is documented in `studio_sampler.h`; every `<region>` names its VSCO file; `curate.py` regenerates the set. The byte source reads the same maps. | `library/samples/README.md`, `tests/studio_library.rs`. |

What the library needs is F2 (the lock), and nothing else until a second
consumer ships a packed rig: the R2 archive format of the
[library design](library-design.md) stays theirs to write.

### 4.2 Engine and format boundaries

[Formats](formats.md) decided two formats, two parsers, in C, with a
read-only view of each, and 0.3.0 has both views (`chip8::song::Song`,
`advanced::Score`). The review found no reason to revisit it. The only
reusable abstraction between the engines is the one that exists (the
mixer's state machine), and the criteria that would reopen a shared
model (a consumer converting between formats, or two wanting a Rust-side
composition API) are still unmet: every generator is Python, and every
consumer writes one format.

The score APIs checked against what the consumers do with them:

| API | Consumer | Fit |
|---|---|---|
| `Score::open`, `bpm_at`, `seconds_at`, `tempo()` | M Studio (tempo for the arpeggiator) | Right: includes' tempos are seen. |
| `Score::inputs`, `samples` | Megablast (cache key, embedding) | Right: each once, resolved as the engine resolves them. |
| `Score::instruments`, `buses`, `auxes`, counts | nobody yet | Right for a lint: M Studio hit the limits (F9) and would have seen them here. |
| `Score` validation beyond parsing | nobody asks | The parser's error names the line; the view's counts are the lint. Megablast's `lint.py` (the frequency lane) is a production rule, not an engine one. |
| `Song::load` and its parts | Electric Pulse (browser, editor) | Unchanged since the move. |

What the format needs is what Megablast asked for in its production
notes, as `.score` lines, each additive and engine-local: a static trim
(P2), repetition and substitution in `include` (P4, P3), a swing line
(P5). They are scheduled in that order (`sono-3s7`, `sono-ble`,
`sono-6iz`, `sono-agn`), each behind a new key, each with a probe, each
proven not to touch an existing render by `tests/studio_render.rs`.

### 4.3 Live audio

| Guarantee | Holds? | Where it is checked |
|---|---|---|
| The audio callback never allocates, locks or blocks | Mixers and `LivePlayer`: yes. `Device`: no (F1). The studio's C block path: yes by construction (every `malloc` in `studio.c` is in `open`, `parse` or `close`; the Rust counter does not see C's allocator, so this is read, not measured). | `tests/no_alloc.rs`, `tests/studio_live.rs::playing_never_allocates`; a grep of `engine/advanced/*.c` |
| An event starts within a block | Yes: events are taken before each block of at most 32 frames, 667 µs at 48 kHz. | `tests/studio_live.rs::the_player_fills_any_buffer_with_what_the_studio_renders` |
| Parameters move without steps | Yes: every offset eases over 8 ms. | `a_parameter_gets_there_smoothly_not_in_one_step` |
| A full queue never blocks the sender | Yes: `try_send`, `QueueFull`. | `events_cross_threads_through_a_queue_that_never_blocks` |
| The same performance renders the same samples | Yes, on one machine. | `the_same_performance_sounds_the_same` |
| A looping live studio renders the offline loop | Yes, from the kept pass on. | `a_looping_live_studio_plays_the_pass_the_render_keeps` |
| Latency is known | Partly: the limiter's 5 ms is reported; the device's buffer is whatever the default is (F4). | `LiveOutput::latency_frames` |

**Scheduling.** Events apply at block boundaries, not at a sample offset
within a block. For a played instrument this is right: a human's timing
jitter is milliseconds and the device buffer is 5 to 20 ms, so a
sample-accurate offset would be invisible. A sequencer in the program
(M Studio's arpeggiator runs in the hardware; Megablast's mood is once a
tick) has not asked for it either. Not proposed.

**Automation.** `Param` covers an instrument's patch, pan, and every
target's gain; `SetSend` the sends; `ramp` lines the score's own lanes.
M Studio's limit 6 (automating sends, pan, resonance) is closed by the
live API. What is not reachable live: a tempo change, a transport
(start, stop, seek of the backing), and per-note expression (M Studio
drops polyphonic pressure: "does nothing yet"). None has a consumer
behind it today; the first to ask gets a `LiveEvent` variant, which is
why `LiveEvent` goes `#[non_exhaustive]`.

**MIDI and controllers.** The engine's contract with a controller is
`LiveEvent`, and M Studio shows it is enough: 27 parameters by name, a
sustain pedal, pitch bend and modulation as `Param::Pitch` and
`Param::Cutoff`, a kit on the pads, all in the program. What the engine
owes a controller is the two things it cannot do for itself: a device
and buffer of its choosing (F4) and a known cost per block (F3). Both
are on the roadmap. A MIDI decoder in the crate is not: M Studio's is
200 lines, dependency-free and tested, and belongs with its profiles.

### 4.4 C and Rust

| Property | State |
|---|---|
| Ownership | Every C allocation is freed by the wrapper that made it, in `Drop`, once. `Studio` holds its `Arc<Library>` so a lent set outlives it. Render buffers are copied into a `Vec` and freed in the call. |
| Errors | Text in the caller's buffer, turned into `RenderError::Score(String)`; `-1` for an index out of range; no `errno`, no globals. |
| Panics | Callbacks from C into Rust (`set_source`, `file_source`) are wrapped in `catch_unwind` and report as errors. `samples_of`'s `each` is not wrapped; a panic there (an allocation failure) aborts the process, as any panic across `extern "C"` does since Rust 1.81. Harmless; worth the same wrapper for symmetry when the file is next touched. |
| Thread safety | No mutable statics in either engine; `Send` on the handles, never `Sync`; the library's mutex is taken at open only. Megablast opens studios on a loader thread and plays them in the callback. |
| ABI | §3. |
| Build portability | C99, `-O2`, the POSIX feature macros on non-MSVC; libm linked on non-Windows; `cc` picks the compiler. Unverified on macOS and Windows (F5). One GCC-only attribute in `abc.c`. |
| Rewriting the C engines in Rust | No. The studio's and chip8's value is their goldens: 64 BRYX renders compared byte for byte at the move, every probe pinned since. A rewrite would spend months to reach "no difference", and the one measurable benefit (no C compiler for consumers that render) is already had by the feature split: three of five consumers build no C at run time. |

### 4.5 Public API and Cargo

§2 and §3. The one API addition the review makes on its own evidence,
rather than a consumer's request, is F1's: the device's queue becomes
bounded and `Device` gains `try_send` and a count of what was dropped.
Everything else is a consumer's ask.

### 4.6 Consumer integration

`scripts/check-consumers.sh` was run on the tag against every consumer
at its 0.3.0 pin; the report is in §6. Each consumer also ran its own
gates on its pin pull request this week (§6). No migration is required by
anything on the roadmap; what each item asks of a consumer is in its row
in §5, and it is at most a pin bump.

## 5. Roadmap

Ranked by what the consumers gain against what the change risks. Each is
a pull request on its own, green on every golden, with the tests named
in its design. The first four are the review's own findings; the rest
are the consumers' asks, in the order that pays first.

| # | Bead | Change | For | Risk | Size |
|---|---|---|---|---|---|
| 1 | `sono-8tt` | The device's command path off the heap (F1) | BRYX, M Studio, Megablast: every program on a Sonomorph device | Low: no API removed; a full queue now drops | S |
| 2 | `sono-bn7` | The library decodes outside its lock (F2) | Megablast, M Studio | Low: internal | S |
| 3 | `sono-ax0` | A choice of output device and buffer (F4) | M Studio | Low: additive | S |
| 4 | `sono-c25` | `Studio::active_voices`; the block cost published (F3, P15) | Megablast, M Studio | None | S |
| 5 | `sono-de4` | CI on macOS and Windows (F5) | Electric Pulse, M Studio | Low: a guarded attribute in C, no render change | S |
| 6 | `sono-d1b` | BRYX in `check-consumers.sh` (F6) | BRYX | None | S |
| 7 | `sono-nez` | The compatibility statement; `non_exhaustive` on the growth tier (F8) | every consumer | Low at 0.4.0: no consumer matches those enums | S |
| 8 | `sono-mmm` | A tag's version matches the manifest (F7) | every consumer | None | XS |
| 9 | `sono-3s7` | `.score`: `trim <target> gain=<dB>` (P2) | Megablast | Low: a new line | S |
| 10 | `sono-4i7` | 64 instruments, 12 buses (F9) | M Studio | Low: constants; fingerprints unchanged | XS |
| 11 | `sono-ble` | `.score`: `include ... times= every=` (P4) | Megablast | Low: new keys | M |
| 12 | `sono-6iz` | `.score`: `include ... inst=from:to vel=` (P3) | Megablast | Low: new keys | M |
| 13 | `sono-agn` | `.score`: `swing <beat> <ratio>` (P5) | Megablast | Medium: touches event timing, behind a new line | M |
| 14 | `sono-8b5` | A true-peak limiter, opt-in (P1) | Megablast | Medium: DSP, behind a new key | L |

Considered and not scheduled, with the criterion that would schedule
each:

| Idea | Why not now | Would be scheduled by |
|---|---|---|
| `sonomorph-render --inputs`: the files a score reads, for a non-Rust build | Polyfall and M Studio re-render everything and have not asked for a cache | A consumer's build taking long enough to want one |
| `Score::open_in(&Library)`: the view over embedded bytes | A packed program inspects its scores at build time, from files | A program that needs the view at run time |
| Timestamped `LiveEvent`s | A played instrument cannot hear a sub-block offset | A sequencer in a consumer |
| `LiveEvent` for tempo, transport, per-note expression | No consumer asks | M Studio's first use of pressure, or a backing that must stop and seek |
| A packed-rig file format (R2 of the library design) | Megablast's `build.rs` embeds the files itself in 40 lines | Two consumers writing the same packer |
| A MIDI decoder in the crate | M Studio's is small and its own | A second consumer with a controller |
| A Rust rewrite of either engine | §4.4 | Nothing foreseeable |

## 6. Designs

### 6.1 The device's command path off the heap (`sono-8tt`)

**Limitation.** F1: `Device`'s callback frees a channel block every 31
commands and grows its scratch buffer on the first callback.

**Who gains.** Every program that opens `chip8::Output`,
`advanced::Output`, `advanced::LiveOutput` or `output::Device`: BRYX,
M Studio, Megablast.

**Design.**

```text
output.rs
  Device<C> {
      commands: SyncSender<C>,      // was Sender<C>
      dropped: Arc<AtomicU64>,      // commands a full queue refused
      ...
  }
  pub const COMMAND_QUEUE: usize = 1024;   // a few seconds of any program's traffic

  pub fn send(&self, command: C)                       // unchanged signature:
      try_send; on Full, count it and drop it          //   never blocks, as documented
  pub fn try_send(&self, command: C) -> Result<(), C>  // new: the caller keeps a refused command
  pub fn dropped(&self) -> u64                         // new: what was refused so far

  /// The callback's work, with no device around it: drain, render, convert.
  struct Callback<M: Mix> { mix: M, inbox: Receiver<M::Command>, scratch: Vec<f32>, channels: usize }
  impl Callback { fn run<T: FromSample<f32>>(&mut self, data: &mut [T]) }

  try_open: the scratch is reserved before the stream starts, to the
  device's maximum buffer (`supported.buffer_size()`, `Range { max }`)
  times its channels, or 16 384 frames where the range is unknown; `run`
  still resizes past that, so an unexpected buffer is a late allocation
  and not a truncated one.
```

`Callback` is private; it exists so the audio thread's step can be run
in a test without a device.

**Benefit.** The callback keeps the contract the `Mix` rustdoc states.
A program that floods the queue learns it from `dropped()` instead of
from a growing heap.

**Compatibility.** `Device::send`, `Output::send` and every `open` keep
their signatures and their never-blocking promise. The one behaviour
change: a program that sends more than 1 024 commands between two
callbacks loses the overflow. Megablast sends a handful a tick at 60 Hz
against callbacks at 50 to 100 Hz; BRYX fewer. The CHANGELOG says it.

**Tests.** `tests/no_alloc.rs`: build a `Callback` over `chip8::Mixer`,
send 2 000 commands, run it over 100 buffers under the counting
allocator, expect zero calls. `tests/output.rs`: `dropped()` is zero
after a normal session, and counts when the queue is overfilled before
the stream is opened (the silent device, so it runs on CI). The mixer
goldens and `the_band_renders_both_engines_without_a_device` unchanged.

### 6.2 The library decodes outside its lock (`sono-bn7`)

**Limitation.** F2.

**Who gains.** Megablast (a loader that could warm on two threads; a
game thread that reads `bytes()`); M Studio's start-up when it warms.

**Design.** In `Library::set`:

```text
lock; if present, return it; unlock
decode with st_sfz_load_from (no lock held)
lock; if another thread inserted meanwhile, free ours and return theirs;
      else insert ours; unlock
```

The set a studio receives is the one in the map, so two studios of one
map still share one copy. A failed decode holds no lock while it
fails. Nothing on the audio path changes: it never took the lock.

**Benefit.** Warming is parallel across threads; `bytes()` and `maps()`
answer at once.

**Compatibility.** None visible.

**Tests.** `tests/studio_library.rs`: a `Files` source that, on its first
sample, signals a channel and then waits on a second one; the test calls
`maps()` after the first signal with a watchdog thread that fails the
test if `maps()` has not returned in a second, then releases the source.
A second test warms two scores on two threads through a source that
counts concurrent reads and asserts it saw two. The existing
`a_studio_in_a_library_crosses_its_seam_without_touching_the_heap`
unchanged.

### 6.3 A known cost per block (`sono-c25`)

**Limitation.** F3, Megablast P15.

**Who gains.** Megablast (budget before overload, not after); M Studio
(a number to put in its page).

**Design.** `Studio::active_voices(&self) -> usize`: the voices sounding
now, counted over the studio's fixed array (256 entries, no allocation),
through a new `st_studio_active_voices` next to `st_studio_count`. The
cost of a block is close to linear in it (the per-voice work dominates;
the buses and auxes are a constant). `how_long_a_block_takes` stays a
measurement, is run in CI in release as a non-gating step that prints
its three numbers, and its result is written into `docs/advanced.md` in
place of "not there yet".

**Benefit.** A program sees the load coming and can hold a theme change
or lower its polyphony; the documentation gives a number.

**Compatibility.** Additive.

**Tests.** `tests/studio_live.rs`: `active_voices` is 0 on a silent rig,
rises by one per `note_on`, falls to 0 a release after `all_notes_off`,
and never allocates (under the counting allocator). `tests/no_alloc.rs`
unchanged.

### 6.4 A choice of device and buffer (`sono-ax0`)

**Limitation.** F4.

**Who gains.** M Studio.

**Design.**

```text
output.rs
  #[derive(Default, Clone)] #[non_exhaustive]
  pub struct DeviceConfig {
      /// A part of the device's name, as the host lists it; None: the default device.
      pub device: Option<String>,
      /// Frames a buffer, asked of the device; None: its default.
      pub buffer_frames: Option<u32>,
  }
  impl Device<C> {
      pub fn open_configured<M>(config: &DeviceConfig, make) -> Result<Self, OutputError>
      pub fn try_open_configured<M, E>(config: &DeviceConfig, make) -> Result<Self, E>
  }
  impl LiveOutput {
      pub fn open_on(path, capacity, config: &DeviceConfig) -> Result<Self, LiveOutputError>
  }
  OutputError::NoSuchDevice(String)   // the name asked for matched nothing
```

`open` and `try_open` become `open_configured(&DeviceConfig::default(), ..)`.
A buffer the device refuses is `OutputError::Device` as any refusal is;
the program falls back to the default itself, or to `open_or_silent`.
The silent device reports the rate it always did.

**Benefit.** A played instrument gets the buffer the player asks for,
and the output they choose.

**Compatibility.** Additive; `OutputError` gains a variant (it is on the
growth tier).

**Tests.** `tests/output.rs`: a config naming a device that does not
exist is `NoSuchDevice`; a config with `buffer_frames` opens or says
why not, like the existing device tests; the silent path ignores the
config. Documentation in `docs/advanced.md` under "On the audio
device".

### 6.5 CI on macOS and Windows (`sono-de4`)

**Limitation.** F5.

**Who gains.** Electric Pulse, M Studio; every consumer that ships on
more than Linux.

**Design.** Two jobs in `ci.yml`: `macos-latest` runs clippy and the
tests with `render,render-advanced,output` (CoreAudio needs no package);
`windows-latest` builds `render,render-advanced` with MSVC and runs the
tests that need no device. `engine/chip8/abc.c`'s attribute goes behind
`#if defined(__GNUC__)`, marked `SONOMORPH`; `check-contracts.sh` still
compiles the file under Electric Pulse's flags. If Windows turns up more,
each fix is its own small commit and the job is `continue-on-error`
until it is green, then required.

**Benefit.** The portability `build.rs` was written for is checked, not
assumed.

**Compatibility.** No render changes: the chip8 checksums run on both
new platforms and must hold (they are integer); the studio fingerprints
run with their 0.1 % tolerance.

**Tests.** CI itself.

### 6.6 BRYX in the validation script (`sono-d1b`)

**Limitation.** F6.

**Design.** A `bryx` stanza in `check-consumers.sh` like Megablast's:
`cargo test` with its `audio` feature and `cargo build` without, the git
dependency patched to the checkout through `--config`. BRYX needs rustc
1.100 where the others accept 1.97; the script passes the toolchain
through `RUSTUP_TOOLCHAIN` if set and says so in its header.

**Tests.** The script's own report; the roadmap records each release's
run.

### 6.7 The `.score` additions (`sono-3s7`, `sono-ble`, `sono-6iz`, `sono-agn`)

One rule for all four, from `engine/advanced/PROVENANCE.md`: a new line
or key, never a changed meaning; a probe under `tests/studio_probes/`
with its fingerprint; `tests/studio_render.rs` unchanged. `trim` is first
because it is a parse-time change only (an offset on a declared gain);
`times=`/`every=` next (the include placer runs `times` times with
`at + k * every`); `inst=`/`vel=` after (a substitution table on the
include's scope); `swing` last, because it moves event frames and needs
its probe compared against a hand-written swung score to the sample.
Megablast's `MUSIC_PRODUCTION.md` §6 is the specification for each.

## 7. Validation

### What was run for this review

| Check | Result |
|---|---|
| `cargo test --all-features` on the tag | 176 passed, 0 failed, 1 ignored, 30 s |
| `how_long_a_block_takes` in release | §1, F3 |
| The counting-allocator probe of `channel` and `sync_channel` | §1, F1 |
| `scripts/check-consumers.sh` on the tag, consumers at their 0.3.0 pins | see the table below |
| Each consumer's own gates, on its pin pull request | Megablast: fmt, clippy, 229 tests, CI. BRYX: fmt, clippy, 789 tests, CI. M Studio: fmt, clippy, tests of both crates, `mkdocs --strict`. Polyfall: 16 of 17 effects byte-identical at 0.3.0, `logo.wav` within the documented LSB, CI. Electric Pulse: `make test-engine` (99), `test-abc`, `bench-audio`, `mcp`, `jam`, `gui-check`, `gui-test` (46), CI. |

The consumer script's report on the tag (`== consumers against a0f7183`). The Polyfall lines come from a second run of the script with only `--polyfall`: in the first run its build step failed because the shell that launched the script exported an empty `CARGO_TARGET_DIR`, an error in the environment and not in the engine, and the renders that followed used a binary built earlier from the same tag. The second run, in a clean environment, built and rendered everything:

```text
electric-pulse  make test-abc                ok
electric-pulse  make render-demos            ok
electric-pulse  make export-midi             ok
electric-pulse  make mcp                     ok
electric-pulse  cargo test (gui)             ok
megablast       cargo test (audio)           ok
megablast       cargo build (no audio)       ok
mstudio         cargo test (studio)          ok
mstudio         cargo clippy (studio)        ok
polyfall        build sonomorph-render       ok
polyfall        render game_over             ok
polyfall        render level_up              ok
polyfall        render theme                 ok
polyfall        render theme_french          ok
polyfall        render theme_punk            ok
polyfall        render title                 ok
polyfall        render blocked               ok
polyfall        render clear_1               ok
polyfall        render clear_2               ok
polyfall        render clear_3               ok
polyfall        render clear_4               ok
polyfall        render clear_5               ok
polyfall        render hard_drop             ok
polyfall        render lock                  ok
polyfall        render logo                  ok
polyfall        render move_left             ok
polyfall        render move_right            ok
polyfall        render new_game              ok
polyfall        render pause                 ok
polyfall        render resume                ok
polyfall        render rotate                ok
polyfall        render soft_drop             ok
polyfall        render touch                 ok
```

### The plan for every roadmap item

Every pull request runs, in CI: fmt, clippy per feature and all, the
contracts script, the tests with sanitizers on the C, the studio C
tests, `cargo doc -D warnings`, the MSRV job. Before a release,
`scripts/check-consumers.sh` with every consumer at its current pin,
and the report pasted into the [roadmap](roadmap.md).

| Item | The goldens that must not move | The tests it adds | Consumer check |
|---|---|---|---|
| 6.1 device queue | `mixer_golden`, `no_alloc` | `Callback` under the allocator; `dropped()` | BRYX and Megablast through the script; M Studio plays a rig |
| 6.2 library lock | `studio_library`, `no_alloc` (the library seam) | the parked source; two warms at once | Megablast through the script (its loader warms four themes) |
| 6.3 active voices | all | `active_voices` rises and falls, allocates nothing | none needed |
| 6.4 device config | `output` | `NoSuchDevice`; a buffer asked for | M Studio opens its rig with a buffer |
| 6.5 platforms | `render` checksums on three platforms; `studio_render` fingerprints | CI | Electric Pulse's editor builds on macOS |
| 6.6 BRYX | none | the script | BRYX |
| 6.7 `.score` lines | `studio_render` untouched | one probe and fingerprint each | Megablast rewrites a cue with the new line and compares its render to the hand-written one |
| 0.4.0 `non_exhaustive` | all | compile | every consumer builds through the script (none matches the enums) |

### What a consumer does

Nothing, for any item above, until it wants the item: each is a pin
bump, and the CHANGELOG line names what it may then take up. The one
line every consumer should read is 6.1's: a device queue that drops
past 1 024 pending commands.
