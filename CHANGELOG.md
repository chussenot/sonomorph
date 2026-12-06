# Changelog

All notable changes to this project are documented here. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and the project
adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html); in
0.x, a minor release may break the API.

## [Unreleased]

### Added

- `examples/guitar/solo.score` is played, not quantised: `compose_solo.py` places
  each part off the grid (the lead behind the beat, strums spread across the
  strings), bends late and a little flat before they settle, and writes the
  lead's vibrato as pitch ramps that grow and drift, in place of a fixed LFO.

- `fermata2score.py convert --cabinets DIR`: the guitars through sonosamples'
  recorded cabinets; `examples/fermata/rock_cabinets.score` is the rock piece so.
  `--sonosamples` now writes a relative checkout path relative to the score.

- A bus declared again is declared anew, in place, and the instruments already
  on it follow (`tests/bus_redeclare.rs`); before, the second declaration took a
  new bus that nothing could reach. `examples/guitar/solo_ir.score` plays the
  solo through recorded 4x12 cabinets from sonosamples this way.

- A plucked string, `wave=pluck` (extended Karplus-Strong: `pluck_decay=`,
  `pluck_bright=`, `pluck_pos=`, `pickup=`), that bends with glide, pitch
  ramps and vibrato; a pick burst on any synth (`pick=`, `pick_time=`);
  a guitar cabinet after a bus's amp (`cab=4x12|1x12`), or a recorded
  one (`cab_ir=<file.flac>`, partitioned FFT convolution, 64 samples late;
  `InputKind::ImpulseResponse` lists the file; `tests/cab_ir.rs`). Patches without
  them render as before (`tests/pluck.rs`). The guitars in `guitars.inc`
  are now plucked strings through an amp and a 4x12, and
  `examples/guitar/solo.score` is a 16-bar solo to hear them.
- A bus amp, `amp=<drive 0..1>`: the summed bus is distorted before its
  EQ, so chords distort together as through a guitar amp
  (`tests/bus_amp.rs`). Buses without it render as before.
  `guitars.inc` plays `gtr_power` and `gtr_mute` through one, as saws,
  and `fermata2score.py` voices them as power chords (root, fifth,
  octave); `examples/fermata/rock.score` is regenerated.
- Five synth palettes in the library, 39 instruments, no samples:
  `sfx.inc` (game effects), `chip.inc` (8-bit voices), `beats.inc`
  (electronic genre voices), `guitars.inc` and `voices.inc` (stand-ins
  until CC0 samples exist). `tests/synth_palettes.rs` renders every
  instrument and checks it sounds and does not clip. Existing renders are
  unchanged (docs/instrument-palettes.md, epic sono-baj).
- Nine sampled palettes, 42 instruments, in the separate
  [sonosamples](https://github.com/chussenot/sonosamples) repository
  (CC0, Git LFS, 57 MB): keys, mallets, woodwinds, drums,
  hand_percussion, soloists, electric_keys, reeds, world. Scores include
  them after `desk.inc` by path. `tests/sonosamples_palettes.rs` renders
  every instrument when `SONOSAMPLES` names a checkout, and skips
  otherwise.
- `scripts/fermata2score.py` maps guitar programs to `guitars.inc` and
  choir programs to `voices.inc`, and with `--sonosamples DIR` plays
  the sampled palettes and acoustic kits. `examples/fermata/rock.score`
  is regenerated with the guitars.
- `scripts/fermata2score.py`: samples a multi-track piece from the
  [Fermata-0.2B-v1](https://huggingface.co/haster/Fermata-0.2B-v1)
  symbolic-music model on a CPU and writes it as a `.score` on the
  library's instruments. Two pieces made with it are under
  `examples/fermata/`, and a test renders them. See
  [Scores from a model](docs/fermata.md). Nothing in the crate changes.

## [0.4.1] - 2026-12-05

### Fixed

- chip8: the key of a score (`K:`) is read as ABC writes it. A flat
  tonic counted for one fifth and a sharp one, other than F sharp, for
  none, so that `K:Bb` gave four sharps and `K:C#` no accidental; and
  any `m` in the field made the key minor, `K:Amix` and `K:Gmaj`
  included. The tonic's accidental and the mode (`maj`, `min` or `m`,
  `mix`, `dor`, `phr`, `lyd`, `loc`, `ion`, `aeo`) are now read. Scores
  in C, G, D, A, E, B, F and F sharp major, and in the minors written
  with a plain `m` on a natural tonic, render as before; every score in
  this repository is in C.

## [0.4.0] - 2026-12-05

A minor version, 0.4.0, not a patch: the `non_exhaustive` attributes
below are a compile-time change for a program that matches one of those
enums without a wildcard arm (no consumer does), and in 0.x that is what
a minor release may do.

### Changed

- `chip8::RenderError`, `advanced::RenderError`, `output::OutputError`,
  `advanced::LiveOutputError` and `advanced::LiveEvent` are
  `#[non_exhaustive]`: a minor release may add a variant, and a `match`
  on one outside this crate needs a wildcard arm. `Command` and
  `advanced::Clip` stay exhaustive on purpose: BRYX matches `Command`
  and both BRYX and Megablast match `Clip`, and want the compiler to say
  when a variant is added. The compatibility page has the tiers.
- The rustdoc, the README and the docs no longer call the advanced
  engine "in development": three programs ship it, and what they name
  is stable.

- `advanced::Library` decodes a map outside its lock: the lock is taken
  to look a map up and to insert the decoded set, not across the decode
  (hundreds of milliseconds a map). Two threads that warm decode at the
  same time, and `bytes` and `maps` answer while a decode runs; two
  threads decoding one map at once both finish and the first set in is
  kept, so studios still share one copy. Nothing visible changes for a
  program on one thread.
- `output::Device` (and so `chip8::Output`, `advanced::Output` and
  `advanced::LiveOutput`) keeps its commands in a bounded queue of
  `output::COMMAND_QUEUE` (1,024) places instead of an unbounded channel.
  Measured, the unbounded channel freed a block on the audio thread every
  31 commands; the bounded one never touches the heap on either side, and
  the callback's scratch buffer is reserved when the device opens rather
  than grown in the first callback. The one change in behaviour: a
  program that sends more than 1,024 commands between two buffers loses
  the overflow, where before it queued without limit. `send` keeps its
  signature and never blocks. No consumer sends at that rate.

### Added

- `master limit_tp=<ceiling dBTP>` in a `.score`: the master limiter
  with a true-peak detector, which holds the peaks a converter draws
  between samples under the ceiling too, measured on a 4x oversampled
  copy as ITU-R BS.1770 does (the review's P1 for Megablast). `limit=`
  keeps its sample-peak meaning and every render with it stays as it
  was; the two are one or the other, the last written wins. The
  true-peak limiter's latency is 5.5 ms against 5 ms. `Score::
  limit_true_peak` says which a score has. The probe
  `tests/studio_probes/studio_limiter_tp.score` holds -1 dBTP under hats
  and a high lead pushed 24 dB too hot, where `limit=-1` lets +0.1 dBTP
  through.
- A score may declare 64 instruments (was 48) and 12 buses (was 8). M
  Studio's Filament used 46 and 8. A score within the old limits renders
  as before.

- `swing <beat> <ratio> [<grid beats>]` in a `.score`: from `<beat>` on,
  each pair of grid steps (eighths unless given) plays with its first
  step `<ratio>` of the pair long and the second the rest, so a pattern
  written straight swings and `0.5` straightens it again (Megablast's
  P5). Applied to the notes once the score is read; ramps and tempo
  changes do not move. A score without the line renders as before. The
  probe `tests/studio_probes/studio_swing.score` renders the same as
  `studio_swing_hand.score`, the same music written swung by hand.
- `include <file> inst=<from>:<to> vel=<±n>` in a `.score`: the file's
  notes, ramps and trims on `<from>` play on `<to>`, and `n` is added to
  every velocity it writes (kept in 1 to 127), so one motif file serves
  the lead, the horns and the trumpets (Megablast's P3). Several `inst=`
  keys stack; a nested include's mapping wins. A score without the keys
  reads as before. The probe is `tests/studio_probes/studio_subst.score`.
- `include <file> times=<n> every=<beats>` in a `.score`: the file is
  read `n` times, each placed `every` beats after the one before, from
  `at=`; a bar that repeats no longer needs a file per repeat
  (Megablast's P4). A score without the keys reads as before. The probe
  is `tests/studio_probes/studio_repeat.score`.
- `trim <target> gain=<dB>` in a `.score`: adds to the declared gain of
  an instrument, a bus, an aux or `master`, so a cue sets a level that a
  shared file declared without a held `ramp` or a second declaration
  (Megablast's P2). Trims add up; the render reads the summed gain as
  before, so a score without the line renders as it did. The probe is
  `tests/studio_probes/studio_trim.score`.
- `docs/compatibility.md`: what a program may rely on at 0.x (the
  stable, open, exhaustive and internal tiers, on the Rust and the C
  side), that a score renders the same bytes on every release, what a
  minor and a patch release may change, and what a release is.
- `scripts/check-release.sh` and CI's `release` job: a tag's name is
  `Cargo.toml`'s version and a CHANGELOG section, and its commit is on
  `main`. `cog bump` now sets the manifest and the lock and runs the
  check before it tags; tag 0.3.0 points at a commit whose manifest
  says 0.2.0, which is what every consumer's lock records for it.
- `scripts/check-consumers.sh` covers BRYX (`--bryx`, or the checkout
  found next to this one): `cargo test` with its `audio` feature and
  `cargo build` without, the git dependency patched to the checkout, as
  for Megablast. BRYX is the one consumer that matches `Command`
  exhaustively, so a new variant now fails here before it reaches its
  pin. Its dependencies need a newer rustc than 1.97; the header says to
  set `RUSTUP_TOOLCHAIN` when the default is older. The roadmap records
  each release's run.

- CI builds and tests the crate with every feature on macOS and Windows
  as well as Linux, goldens included. The one GCC-only construct in the
  C engines, an `__attribute__((unused))` in `engine/chip8/abc.c`, is
  guarded for MSVC (marked `SONOMORPH`); no render changes.
- A choice of output device and buffer: `output::DeviceConfig` (a part
  of the device's name as the host lists it, and the frames a buffer;
  `#[non_exhaustive]`, with `Default`), `output::device_names`,
  `output::Device::{open_configured, try_open_configured}`,
  `advanced::LiveOutput::{open_on, open_tapped_on}`, and `open_on` on
  `chip8::Output` and `advanced::Output`. `OutputError::NoSuchDevice`
  names a device nothing matched. `open` and `try_open` are the default
  configuration; the silent fallback is as it was.
- `advanced::Studio::active_voices`: the voices sounding now, releases
  included, out of the studio's 256, counted over a fixed array with no
  allocation, so a program sees the load of the next block coming
  (Megablast P15). `st_studio_active_voices` in `studio.h` beside it.
  The block-cost measurement `how_long_a_block_takes` now runs in CI in
  release as a step that prints and never gates, and `docs/advanced.md`
  quotes what it measured (on the CI runner: median 57 µs, 99th
  percentile 90 µs, worst 230 µs per 32 frames of 667 µs).
- `output::Device::try_send`, which hands a refused command back to the
  caller, `output::Device::dropped`, the count of commands a full queue
  refused, and `output::COMMAND_QUEUE`.
- `docs/review-0.3.0.md`: the architecture review of 0.3.0 against its
  five consumers, with the findings (the device's command channel frees
  on the audio thread; the library decodes under its lock; no measured
  worst block; no choice of device or buffer; CI on one platform; BRYX
  outside the consumer script), the compatibility tiers, and the
  roadmap that follows (epic `sono-3o1`). Documentation only.

### Fixed

- `scripts/check-consumers.sh` could pass a git-dependency consumer
  against its pin instead of the checkout: Cargo ignores a `[patch]`
  whose version differs from the locked one, with a warning and a green
  build, and this manifest has said 0.3.0 since the tag whose manifest
  said 0.2.0. Each copy's lock is now updated onto the patch first, any
  step whose log reports an unused patch fails, and M Studio's git
  dependency is patched like Megablast's instead of a path rewrite that
  no longer matched anything.

## [0.3.0] - 2026-12-05

Additive: every public path, feature name and render of 0.2.0 is as it
was.

### Added

- `advanced::Library` (`render-advanced`): sample maps decoded once and
  shared by every studio opened in it (`Studio::open_in`, `open_live_in`,
  `open_live_looping_in`), for as long as the library lives, with
  `warm` to decode a score's maps ahead and `bytes` to budget. A studio
  holds an `Arc` of its library; dropping it frees nothing of the
  library's, so a theme change costs a parse, not a decode, and two
  studios of one orchestra hold one copy (Megablast P14). The block path
  is unchanged: a studio in a library renders the plain studio's samples
  bit for bit, and `tests/no_alloc.rs` crosses a seam on one without an
  allocator call.
- `advanced::Files` and `Library::open_from`: the same library reading
  every file (the score, its includes, the maps and their samples) from
  bytes the program supplies, keyed by the paths the engine resolves, so
  a shipped binary opens a rig that exists in no file (Megablast P13). A
  file the source lacks fails the open naming it; nothing falls back to
  the file system. `Score::samples` lists the samples a score's maps
  name, resolved, so a build script can embed exactly what a rig reads
  (`inputs` plus `samples`).
- In C: `sonomorph_studio.h` (`sono_studio_open_ex` with a set source and
  a file source) and, in `studio_sampler.h`, `st_sfz_load_from`,
  `st_sfz_samples` and `st_sampleset_bytes`. The existing opens and
  `st_sfz_load` are unchanged.

## [0.2.0] - 2026-12-04

Additive: every public path, feature name and render of 0.1.0 is as it
was; the consumers bump a pin (`docs/roadmap.md`, "Consumer migration").
The minimum supported Rust version is unchanged.

### Changed

- Internal only, nothing a program sees: the two mixers run one shared
  state machine (`src/mix/engine.rs`) over each engine's own sources and
  crossfade law. `Command`, `MixerConfig` and `pan_gains` are defined in
  the private `mix` module and re-exported where they were
  (`chip8::Command` and `advanced::Command` were and are the same type).
  Their output is unchanged bit for bit: `tests/mixer_golden.rs` holds a
  checksum of each mixer over a scripted session, taken before the move.
- CI runs `scripts/check-contracts.sh`: `output` alone pulls in no C
  compiler, and the chip8 engine's C files compile the way Electric
  Pulse's Makefile compiles them.
- `scripts/check-consumers.sh`: builds and tests Electric Pulse, Megablast,
  M Studio and Polyfall against the checkout, each in a copy that points
  at it, without touching them; `docs/roadmap.md` records the run that
  every consumer passed before this release, and the migration steps each
  one has (a pin bump) and may take (the additions above).

### Added

- `sonomorph::output` (`output` feature): the device layer, public. The
  `Mix` trait is what the device's callback runs (`apply` a command,
  `render` a buffer) and `Device::open` runs any implementation of it on
  the default output device, with the program's own command type. A
  program that mixes a studio under the effects mixer in one callback
  implements `Mix` once instead of carrying a `cpal` stream of its own.
  `chip8::Output`, `advanced::Output` and `advanced::LiveOutput` are
  unchanged, and are now this on top; `OutputError` is the same type at
  its old paths.
- `Output::open_or_silent` on both engines, and `output::Device::open_or_silent`:
  where there is no device or it refuses, a silent output whose commands
  are accepted and dropped, with one line on stderr, so a program that
  must run anywhere stops writing that wrapper itself. `is_silent` says
  which it got.
- `advanced::score` (`render-advanced`): a `.score` parsed and not
  rendered. `Score::open` reads the score and its includes and stops
  there, and says what the render would use: the title, rate, loop flag,
  length and tail, the tempo map with the includes' `at=` applied
  (`bpm_at`, `seconds_at`), the instruments with their kinds and sample
  maps, the buses and aux returns in the studio's order, and every file
  the parse read (`inputs`: the score, each include, each sample map,
  once), resolved as the render resolves them. A player gets the tempo
  without reading the text; a build keys a render cache on exactly the
  files a score depends on. In C: `sonomorph_score.h`.
- `sonomorph-render --measure <in> [<out>] [rate]` prints, one `key
  value` a line, what a preview script computes from the written file:
  frames, rate, length, sample peak and integrated RMS in dBFS, samples at
  full scale, the audible length, whether a `.score` loops, the loop seam
  (the jump across the wrap against the piece's own steps, and the level
  step), and the RMS of every quarter second. Measured on the render
  itself, before quantization; the output file is optional with it.
- `Studio::open_live_looping` and `open_live_looping_with`
  (`render-advanced`): a live studio that keeps a `loop on` score's loop.
  Every pass plays the score's notes again, with the same seeds and round
  robins as the offline render's passes, and the effects run on across
  the seam, so from the pass the render keeps on the live loop's blocks
  are the render's, sample for sample. A program that loops a score live
  no longer opens a second studio before every seam. `open_live` is
  unchanged: a score's notes play once. In C: `st_studio_open_live_loop`.
- `Command::Volume(level)` on both mixers: the player's volume, the whole
  mix before the soft limiter, eased like `MusicLevel` so a slider does
  not step. A program no longer scales each `Play`'s gain and leaves the
  effects already sounding at the old level. A `match` on `Command` that
  lists every variant needs an arm for it.
- `Sound::priority` on both engines' `Sound` traits (default 0): past
  `MixerConfig::voices`, the mixer steals the lowest-ranked voice, the
  oldest among equals, and a sound that `holds_music` ranks above any that
  does not, so a burst of shots no longer takes the stinger's voice. A
  sound outranked by every voice is not played. With the defaults the
  oldest voice goes, as before, unless it holds the music and another does
  not; the mixer goldens are unchanged.
- `docs/library-design.md`: the design, for review and not implemented,
  of a sample `Library` shared by studios and a rig that opens without
  files (Megablast's P13 and P14): the memory model, the ownership rules
  across threads and the C hook it needs.
- The documentation gains an *Evolution* section: the audit of the crate
  and its four consumers (`docs/audit.md`), the assessment of ABC and
  `.score` and the decision against a shared musical model
  (`docs/formats.md`), the target architecture with its compatibility
  rules and risks (`docs/target-architecture.md`), and the phased roadmap
  tracked with `bd` (`docs/roadmap.md`).

## [0.1.0] - 2026-12-04

### Changed

- The documentation is a MkDocs site (`mkdocs.yml`, `docs/`): the README
  keeps the why and the features, and its guides moved to
  `docs/getting-started.md` and `docs/development.md`. New pages describe
  the internals (`architecture.md`, `chip8-internals.md`,
  `studio-internals.md`); the `.score` reference moved from
  `docs/advanced.md` to `docs/score-language.md`.

### Added

- More of a live studio can be moved: an instrument's pan; a synth's
  resonance, both envelopes, filter envelope depth, drive, sub, noise,
  pulse width, both LFOs and glide; a sampled instrument's envelope; and
  the level of any send the score declared (`Studio::set_send`,
  `LiveEvent::SetSend`). `Param` grows from 3 to 27 and is now
  `#[non_exhaustive]`. In C: the `ST_PARAM_*` list and
  `st_studio_set_send`. Offline renders are unchanged, byte for byte.
- `LivePlayer::tap` and `LiveOutput::open_tapped`: a `LiveTap` that
  receives every block the studio renders, to record a performance.
  `examples/live.rs` takes `--record <out.wav>`; `examples/live_offline.rs`
  plays the same eight bars into a file with no audio device.
- `advanced::LiveOutput` (`render-advanced` and `output` together): a rig
  playing on the default audio device, with `send`, `control`, `find` and
  `latency_frames`. `examples/live.rs` plays eight bars with it, every
  note live, on `examples/rig.score`.
- The studio can be played. `Studio::open_live` opens a score as a rig
  that never ends; `note_on`, `note_off`, `all_notes_off` and `set` play
  it between blocks, and `advanced::live` splits it into a `LiveControl`
  (a bounded queue of `LiveEvent`s, from any thread) and a `LivePlayer`
  (fills any buffer, for an audio callback). Live parameters are the
  three a `ramp` automates (gain, cutoff, pitch), smoothed over about
  8 ms. In C: `st_studio_open_live`, `st_studio_note_on`,
  `st_studio_note_off`, `st_studio_all_off`, `st_studio_set` and the
  name lookups. Playing does not allocate (`tests/studio_live.rs`), and
  offline renders are unchanged, byte for byte.
- `advanced::Studio`: the studio a block at a time. `open` does everything
  that allocates or reads a file; `next_block` then returns up to 32 frames
  of each channel without allocating, locking or blocking, so a score can
  be rendered as it plays. In C: `st_studio_open`, `st_studio_block`,
  `st_studio_close`. `render_score` is now these run to the end, and its
  output is unchanged: all 10 probes and an 8:50 orchestral piece render
  byte for byte as before, and `tests/studio_blocks.rs` holds the blocks
  to the render bit for bit.
- Patterns in a `.score`: `include <path> at=<beat> transpose=<semitones>`
  places a file of notes in time and moves its pitches, so a part that
  repeats is written once. A score without those keys reads as before, and
  every probe's fingerprint is unchanged.
- `library/instruments/drumkit.inc` (a drum machine on the synth) and
  `library/instruments/band.inc` (bass, "piano", clavinet-like and stab
  voices), from MStudio's *Filament*; two probes measure them and the
  pattern include (`tests/studio_probes.rs`).
- `docs/advanced.md`: patterns, the two palettes, and the studio's limits.
- `sonomorph::advanced` (in development), extracted from BRYX's
  orchestral-score branch (`709ca61`):
  - the studio (`engine/advanced/`), behind `render_score` and the
    `render-advanced` feature, made reentrant (its state moved from
    statics to the heap, its tokenizer off `strtok`) and given the
    `@library/` path prefix;
  - the instrument library (`library/`): the desk, orchestra and synth
    palettes, and the curated VSCO 2 CE samples (CC0);
  - `Render::to_qoa` and `Render::to_s16`, BRYX's dither and seamless QOA
    encode; `fold_effect`, its effect fold-down; the QOA decoder
    (`advanced::qoa`);
  - the advanced mixer (`Mixer`, `Sound`, `Clip`): QOA streamed and
    resampled with a cubic, mu-law effects, equal-power music crossfades;
    and its `Output`.
- The studio probes and a golden render test (each probe's length and
  quarter-second RMS within 0.1%: the studio's floats can differ in their
  last bits between CPUs); at extraction, BRYX's 39 scores, 17 effects and
  8 probes rendered here byte for byte as BRYX's renderer did on the same
  machine (64 identical, on eight threads at once).
- `sonomorph-render` renders a `.score` too (with `render-advanced`): to
  WAV, QOA, raw float or raw 16-bit, as BRYX's old tool did.
- `tests/no_alloc.rs`: neither mixer allocates on the callback's path.
- `docs/advanced.md`: the `.score` language, the library, the pipeline.
- `sonomorph::chip8`, extracted from BRYX (`chussenot/bryx` at
  `a995311`):
  - the Electric Pulse engine as BRYX forked it (`engine/chip8/`),
    behind `render_file` and the `render` feature, with one change:
    `%%arrangement` is split without `strtok`, so renders on several
    threads at once cannot cross (`tests/render.rs` holds it);
  - G.711 mu-law (`chip8::mulaw`), as BRYX stored its cues;
  - the mixer (`Mixer`, `Command`, `MixerConfig`), generic over a game's
    `Sound` instead of BRYX's own cue list, with BRYX's levels as its
    defaults;
  - the device stream (`Output`, the `output` feature) through cpal.
- The engine probes, one score per feature with a measurement each
  (`tests/probes.rs`).
- A golden test: every probe renders to the same length and checksum as
  BRYX's renderer did (`tests/render.rs`). At extraction, all 56 of BRYX's
  cues and 15 probes were also compared sample for sample (71 identical),
  and the mu-law encoder over every 16-bit value (identical).
- `sonomorph-render` (with `render`): a score to WAV or raw 16-bit, the
  interface of BRYX's old renderer tool; `examples/play.rs`;
  `docs/chip8.md`.
- What Electric Pulse's editor needs, so it can use the engine from here
  instead of its own copy (`docs/chip8.md`, "Working on scores"):
  - `render_file_u8` and `RenderStats` (`render`): the engine's 8-bit
    output and its statistics;
  - `Song` (`render`): a parsed score, read through views Sonomorph owns
    (`engine/chip8/sonomorph_song.[ch]`) rather than the parser's layout;
  - `JamSession` (`jam`) and `export_midi` (`midi`): Electric Pulse's jam
    generator and MIDI exporter, from its commit `06c79fe`, with their
    large structures moved off the stack;
  - `RenderError::Parse`, for a file the engine reads but cannot use;
  - the engine's C tests from Electric Pulse (`engine/chip8/tests/`), run
    by `cargo test` and, in CI, under ASan and UBSan. Their built-in song
    checksums are re-recorded for the fork's 16-bit mix (each of the first
    16 bytes within two steps of the original), and the drive clamp is
    checked at the fork's scale.

### Changed

- `device.rs`: a mixer that can fail to be built (a score that does not
  parse) can now open a device (`Device::try_open`); `chip8::Output` and
  `advanced::Output` open as before.
- The device stream behind `chip8::Output` is shared with
  `advanced::Output`; `chip8::OutputError` is the same type as
  `advanced::OutputError`.
