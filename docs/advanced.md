---
title: The advanced engine
description: Render .score files with the studio, store them as QOA, and play them, offline or live.
---

# The advanced engine

> M Studio, Megablast and BRYX ship this engine. What they name is
> stable ([Compatibility](compatibility.md)), and a score renders the
> same bytes on every release: BRYX's orchestral score renders as its own
> renderer did, and the fingerprint tests hold every probe since.

The studio renders `.score` files: timed notes on named instruments (a
sampled orchestra, an analog-style synth), through group buses, aux
reverbs and delays, and a master with a limiter, in 32-bit float stereo at
48 kHz. A program that embeds its sound stores music and stingers as QOA and decodes them as they
play; effects go the chip8 way, as mono mu-law pitched by playback rate.

```mermaid
flowchart LR
    score[".score"] --> studio["Studio"]
    studio -- "music, stingers" --> qoa["QOA"]
    studio -- "effects" --> mulaw["fold to mono, mu-law"]
    qoa --> mixer["advanced::Mixer"]
    mulaw --> mixer
    studio -. "live" .-> device["Audio device"]
    mixer --> device
```

How to write a score is in [The .score language](score-language.md). How
the studio works inside is in [Inside the studio](studio-internals.md).

## The pipeline

| Step | Call | Output | Guarantee |
|---|---|---|---|
| Render (build time, `render-advanced`) | `advanced::render_score(path, rate)` | `Render`: float stereo | Deterministic on a machine: every voice's randomness comes from the score's `seed`. Across machines the last bits of a float can differ (libm is chosen per CPU), so cache renders per machine, as a build's `OUT_DIR` does. Reentrant: render on as many threads as there are scores. |
| Render a block at a time (`render-advanced`) | `advanced::Studio::open(path, rate)`, then `next_block()` | Left and right, up to 32 frames | The same samples as `render_score`, bit for bit, as they are made. After `open`, no allocation, no lock, no file: callable from an audio callback. |
| Play it live (`render-advanced`) | `advanced::Studio::open_live(path, rate)` (or `open_live_looping`, for a `loop on` score that plays its notes every pass), `advanced::live(studio, capacity)` | A `LiveControl` to send notes and parameters, a `LivePlayer` to render | Notes start within a block (under a millisecond). No allocation while playing. The same performance renders the same samples; a looping live studio renders the offline loop's samples. |
| Store music | `Render::to_qoa()` | QOA bytes | 16-bit TPDF dither from a fixed seed, then QOA (about 3.2 bits a sample). A loop's predictor is warmed on its own end, so the wrap does not click. |
| Store an effect | `render_score(path, Some(44_100))`, `Render::to_s16()`, `advanced::fold_effect`, `chip8::mulaw::encode` | mu-law bytes at 22,050 Hz | Rendered at twice the effect rate, folded to mono behind a 63-tap anti-alias filter. |
| Play (run time) | `advanced::Mixer`, `advanced::Output` (`output`) | interleaved `f32` frames | QOA decoded a slice at a time and resampled with a cubic. No allocation and no lock on the callback's path. |

A render takes seconds where a chip8 cue takes milliseconds. A build
script that renders many scores should render them on threads, and cache
each render under a hash of what it reads: the score, the library and this
crate's version.

## A block at a time

`render_score` opens a score, renders every block and keeps the piece.
`advanced::Studio` is the first two steps without the third:

```rust
use sonomorph::advanced::Studio;

let mut studio = Studio::open("theme.score", None)?; // the slow part
while let Some((left, right)) = studio.next_block() {
    // 1 to 32 frames of each channel, ready now
}
```

`open` reads the files, decodes the samples, builds the effects and
schedules the notes. `next_block` then only computes. A block is cut
short where a note starts or ends, so notes stay sample-accurate.

What `render_score` does with the blocks, a caller of `Studio` does for
itself:

| | Frames | `render_score` |
|---|---|---|
| `lead_in()` | The master limiter's latency (5 ms) and, for a loop, about ten seconds of warm-up passes | drops them |
| `length()` | The piece and its `tail`, or one pass of a loop | keeps them |
| after that | A loop's seam: a tenth of a second | crossfades it into the start |

## Playing it live

A score opened with `Studio::open_live` is a rig: its instruments, buses
and effects, waiting to be played. It needs no `length` and never ends.
If it holds notes, they play once from the start, as a backing.
`Studio::open_live_looping` is the same rig, but a `loop on` score plays
its notes again every pass, with its effects running on across the seam:
the backing is the rendered loop, played live and played over.

```rust
use sonomorph::advanced::{live, LiveEvent, Param, Studio, Target, TargetKind};

let studio = Studio::open_live("rig.score", Some(device_rate))?;
let bass = studio.find(TargetKind::Instrument, "band_bass").unwrap();
let Target::Instrument(bass_index) = bass else { unreachable!() };
let (control, mut player) = live(studio, 1024);

// On the audio thread, for every buffer the device asks for:
player.render(&mut buffer, channels);

// On any other thread, whenever something is played:
control.send(LiveEvent::NoteOn { instrument: bass_index, pitch: 33.0, velocity: 110 })?;
control.send(LiveEvent::Set { target: bass, param: Param::Cutoff, value: 1.5 })?;
control.send(LiveEvent::NoteOff { instrument: bass_index, pitch: 33.0 })?;
```

| | |
|---|---|
| Notes | `NoteOn` and `NoteOff` by instrument and pitch (a MIDI number, fractional if wanted), velocity 1 to 127. Polyphony, voice stealing and `mono=1` legato are the score's. A mono instrument answers to the pitch it was last given. |
| Parameters | Offsets added to what the score wrote, each arriving over about 8 ms so that a turned knob does not step. See the table below. |
| Sends | `SetSend` adds dB to a send the score declared, from an instrument or a bus to an aux. A send the score lacks cannot be made: a rig declares it low (`send=hall:-60`) to open it later. |
| Timing | Events are taken before each block of at most 32 frames, whatever the device's buffer size. |
| The queue | Bounded, allocated once. `send` never blocks: a full queue returns `QueueFull` and the event is not delivered. |
| Mistakes | An event the studio cannot honour (no such instrument, a value out of range) is dropped and counted in `LivePlayer::refused`. |
| Determinism | The same events at the same block positions render the same samples. |

What can be moved (`advanced::Param`), always as an offset in the unit of
the patch key it belongs to, held to that key's range:

| Parameter | Unit | Has it |
|---|---|---|
| `Gain` | dB | instruments, buses, aux returns, the master |
| `Cutoff`, `Pitch` | octaves, cents | instruments |
| `Pan` | -1 to 1 | instruments |
| `Attack`, `Decay`, `Sustain`, `Release` | seconds; sustain 0 to 1 | instruments |
| `Resonance`, `FilterEnv`, `FilterAttack`, `FilterDecay`, `FilterSustain`, `FilterRelease` | `res`, `fenv` (octaves), `fattack`… | synths |
| `Drive`, `Sub`, `Noise`, `PulseWidth` | 0 to 1; `pw` 0.05 to 0.95 | synths |
| `Lfo1Rate`, `Lfo1Pitch`, `Lfo1Cutoff`, `Lfo1Amp`, and `Lfo2…` | Hz, cents, octaves, 0 to 1 | synths |
| `Glide` | seconds | synths |

A synth's voices read their patch as they sound: a move is heard on the
notes already held. A sampled instrument takes its envelope when a note
starts: a move is heard from the next note. Not movable: the waveform,
the filter type, `stack`, `detune` and `spread` (fixed when a note
starts), and anything about a bus's EQ or compressor.

### On the audio device

With the `output` feature as well, `LiveOutput` does the audio side: it
opens the default device, opens the rig at the device's rate, and runs the
player in the device's callback.

```rust
use sonomorph::advanced::{LiveEvent, LiveOutput, Target, TargetKind};

let rig = LiveOutput::open("rig.score", 1024)?;      // sounding from here on
let Some(Target::Instrument(kick)) = rig.find(TargetKind::Instrument, "kit_kick") else { todo!() };
rig.send(LiveEvent::NoteOn { instrument: kick, pitch: 33.0, velocity: 120 })?;
let from_midi_thread = rig.control();                // a clone, for another thread
```

`examples/live.rs` plays eight bars this way, every note sent as it is
due, with a filter opening, its resonance rising and the sequence drifting
from side to side:

```sh
cargo run --release --example live --features render-advanced,output
cargo run --release --example live --features render-advanced,output -- --record take.wav
cargo run --release --example live_offline --features render-advanced -- groove.wav
```

`--record` also writes what the studio rendered (`LiveOutput::open_tapped`
and its `LiveTap`): the engine's output, not the sound card's, so a
dropout the device made is not in it.

Which device, and what buffer: `LiveOutput::open_on` (and
`open_tapped_on`) take an `output::DeviceConfig`, whose `device` is a
part of the device's name as the host lists it (`output::device_names`)
and whose `buffer_frames` is asked of the device; a wired interface
over the Bluetooth default, a small buffer for a played instrument.
`OutputError::NoSuchDevice` names a device nothing matched, and a device
that will not take the buffer refuses the stream as any refusal is, so
the program falls back to the default itself. The same configuration
opens `output::Device::open_configured` and the mixers'
`Output::open_on`.

```rust
use sonomorph::advanced::LiveOutput;
use sonomorph::output::DeviceConfig;

let mut config = DeviceConfig::default();
config.device = Some("Scarlett".into());
config.buffer_frames = Some(128);
let rig = LiveOutput::open_on("rig.score", 1024, &config)?;
``` `live_offline` plays the same
events into a file with no device and no clock: the same music with
every note on the grid, and the same file every time.

Latency is the device's buffer plus, where the rig has a master limiter
(the desk does), its 5 ms lookahead (`LiveOutput::latency_frames`; 5.5 ms
for a `limit_tp=` master).

What a block costs. `Studio::active_voices` is the voices sounding now,
releases included, out of the studio's 256; a block's cost is close to
linear in it, so a program reads it to see the load coming and hold a
cue or lower its polyphony before a block overruns. The measurement
`tests/studio_live.rs::how_long_a_block_takes` (24 notes of a pad and strings
on the limiter probe, 32 voices sounding, release build, 6,000 blocks)
prints
what the studio takes per 32 frames, which at 48 kHz are 667 µs of
audio; CI runs it on every push, as a step that prints and never gates.
Its first run on the CI runner, and three runs on the shared
development container it was written on:

| per 32 frames | CI runner | development container |
|---|---|---|
| median | 57 µs | 39 µs |
| 99th percentile | 90 µs | 70 to 130 µs between runs |
| worst of 6,000 | 230 µs (35 % of real time) | 2 to 3.4 ms between runs |

The median and the 99th percentile are the engine; a worst block of
milliseconds on a shared container is one preemption of the thread. The
number to trust is the one measured on the target machine, with the
program's own rig: the step's log on every push is where to read it. Use a release build: a debug build of the studio is several times
slower.

To play without threads, call `Studio::note_on`, `note_off` and `set`
between calls to `next_block`.

### Sharing the orchestra, and playing without files

A studio opened on its own decodes every sample map its score names and
frees them when it closes. A program that keeps several studios (one
theme playing, the next one warm) opens them in a `Library` instead:
each map is decoded the first time any studio asks for it and held, once,
for as long as the library lives.

```rust
use sonomorph::advanced::{Library, Studio};

let library = Library::open();                       // the crate's library, decoding on demand
library.warm("sector2.score")?;                      // off the audio thread, ahead of time
let a = Studio::open_live_looping_in("sector1.score", Some(48_000), &library)?;
let b = Studio::open_live_looping_in("sector2.score", Some(48_000), &library)?;
assert!(library.bytes() > 0);                        // one copy of what both play
```

A studio holds an `Arc` of its library, so a set it reads cannot go away
under it; dropping the studio frees its own state and nothing of the
library's. The library's lock is taken only when a studio opens, to look
a map up and to put its decoded set in, never across the decode itself
and never on the block path, which reads the sets through the same
pointers as ever: a studio in a library renders the plain studio's
samples, bit for bit. Two threads warming decode at the same time, and
`bytes` and `maps` answer while a decode runs.

The same library can read everything from bytes the program hands it. A
build script asks `Score::inputs` and `Score::samples` for every file a
rig reads, under the paths the engine resolves, and embeds them; the
program opens `Library::open_from` on that table, and a studio opened in
it touches no file:

```rust
use sonomorph::advanced::{Library, Studio};
use std::path::Path;

// Written by the build script: (path as the engine asks for it, bytes).
static FILES: &[(&str, &[u8])] = &[/* ... */];

let library = Library::open_from(|path: &Path| {
    FILES.iter().find(|(p, _)| Path::new(p) == path).map(|(_, b)| *b)
});
let rig = Studio::open_live_looping_in("/the/build/machine/sector1.score", Some(48_000), &library)?;
```

Nothing falls back to the file system: a file the source does not have
fails the open, naming the path, so a table that misses one is found on
the first run. `docs/library-design.md` has the memory model and the
rules across threads.

## Playing embedded sound

A program's sounds implement `advanced::Sound`, returning a `Clip`:
`Clip::Qoa(bytes)` for music and stingers, `Clip::MuLaw(bytes)` for
effects. The commands are chip8's (`advanced::Command` is
`chip8::Command`), with one difference in how music sounds: the advanced
mixer crossfades on an equal-power curve, so two unrelated tracks keep
their loudness through the change. A QOA clip carries its own rate. The
mixer resamples it to the device's, and a stinger's `pitch` scales that.
