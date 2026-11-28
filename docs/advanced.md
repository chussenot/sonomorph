# The advanced engine

> In development, on the `advanced` branch. What is here renders and plays
> BRYX's orchestral score byte for byte (on one machine, against BRYX's own
> renderer); its API may still change.

The studio renders `.score` files: timed notes on named instruments (a
sampled orchestra, an analog-style synth), through group buses, aux
reverbs and delays, and a master with a limiter, in 32-bit float stereo at
48 kHz. A game stores music and stingers as QOA and decodes them as they
play; effects go the chip8 way, as mono mu-law pitched by playback rate.

## The pipeline

| Step | Call | Output | Guarantee |
|---|---|---|---|
| Render (build time, `render-advanced`) | `advanced::render_score(path, rate)` | `Render`: float stereo | Deterministic on a machine: every voice's randomness comes from the score's `seed`. Across machines the last bits of a float can differ (libm is chosen per CPU), so cache renders per machine, as a build's `OUT_DIR` does. Reentrant: render on as many threads as there are scores. |
| Render a block at a time (`render-advanced`) | `advanced::Studio::open(path, rate)`, then `next_block()` | Left and right, up to 32 frames | The same samples as `render_score`, bit for bit, as they are made. After `open`, no allocation, no lock, no file: callable from an audio callback. |
| Play it live (`render-advanced`) | `advanced::Studio::open_live(path, rate)`, `advanced::live(studio, capacity)` | A `LiveControl` to send notes and parameters, a `LivePlayer` to render | Notes start within a block (under a millisecond). No allocation while playing. The same performance renders the same samples. |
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

```rust,ignore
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

## Playing it

A score opened with `Studio::open_live` is a rig: its instruments, buses
and effects, waiting to be played. It needs no `length` and never ends.
If it holds notes, they play once from the start, as a backing.

```rust,ignore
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

```rust,ignore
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
dropout the device made is not in it. `live_offline` plays the same
events into a file with no device and no clock: the same music with
every note on the grid, and the same file every time.

Latency is the device's buffer plus, where the rig has a master limiter
(the desk does), its 5 ms lookahead (`LiveOutput::latency_frames`).

Not there yet: there is no measurement of the worst case on an audio
thread, and no choice of device or buffer size. Use a release build: a
debug build of the studio is several times slower.

To play without threads, call `Studio::note_on`, `note_off` and `set`
between calls to `next_block`.

## The library

`advanced::LIBRARY` is the instrument library in this crate's source
(`library/`): the mixing desk, the orchestra and the synth palette. A
score reaches it with the `@library/` prefix; any other relative path is
relative to the file that names it.

| File | Defines |
|---|---|
| `@library/instruments/desk.inc` | Aux returns `room`, `stage`, `hall`, `long` (reverbs) and `echo` (a delay); buses `orchestra`, `electronic`, `percussion`. Include it first. |
| `@library/instruments/orchestra.inc` | `strings_high`, `strings_mid`, `strings_low`, `strings_bass`, with `_spic`, `_trem` and `_pizz` articulations; `brass_horns`, `brass_trumpets`, `brass_trombones`, `brass_low`, with `_stac`; `timpani`, `timpani_roll`, `percussion`. |
| `@library/instruments/electronic.inc` | `synth_bass`, `synth_sequence`, `synth_pad`, `synth_lead`, `synth_glass`, `electronic_drone`, `electronic_air`, `electronic_pulse`, `electronic_metal`. |
| `@library/instruments/drumkit.inc` | A drum machine on the synth, on its own `drums` bus: `kit_kick`, `kit_kick_top`, `kit_snare`, `kit_snare_wires`, `kit_clap`, `kit_hat`, `kit_hat_open`, `kit_shaker`, `kit_tom`. |
| `@library/instruments/band.inc` | A rhythm section's bass and keyboards on the synth, on `bass` and `keys` buses: `band_bass`, `band_piano`, `band_piano_tine`, `band_clav`, `band_stab`. |
| `@library/samples/*.sfz` | The sample maps, for an instrument of a game's own: `inst cello sfz=@library/samples/celli_sus.sfz`. |

## Writing a score

```score
score 1
title A short cue
tempo 0 96
length 8
tail 2
seed 1
include @library/instruments/desk.inc
include @library/instruments/orchestra.inc
include @library/instruments/electronic.inc

# A string chord under a horn call, a synth pulse at the bottom.
note 0 8 strings_low C3 70
note 0 8 strings_mid G3 64
note 0 8 strings_high E4 60
note 1 1.5 brass_horns G4 90
note 2.5 0.5 brass_horns C5 96
note 3 4 brass_horns E5 100
note 0 0.5 synth_bass C2 100
note 2 0.5 synth_bass C2 90
note 4 0.5 synth_bass G1 100
note 6 0.5 synth_bass C2 90
ramp master.gain 6 8 0 -12 smooth
```

`tests/docs.rs` renders every `score` block on this page, so the examples
here are scores the studio accepts.

A bar of groove on the drum machine and the band (the kit's file says how
its voices are meant to be played):

```score
score 1
tempo 0 114
length 4
tail 1
include @library/instruments/desk.inc
include @library/instruments/drumkit.inc
include @library/instruments/band.inc
note 0 0.4 kit_kick A1 120
note 1 0.4 kit_kick A1 120
note 2 0.4 kit_kick A1 120
note 3 0.4 kit_kick A1 120
note 1 0.3 kit_snare G3 108
note 1 0.3 kit_snare_wires 60 108
note 3 0.3 kit_snare G3 108
note 3 0.3 kit_snare_wires 60 108
note 0.5 0.2 kit_hat_open 60 80
note 1.5 0.2 kit_hat_open 60 80
note 2.5 0.2 kit_hat_open 60 80
note 3.5 0.2 kit_hat_open 60 80
note 0 0.45 band_bass F1 116
note 0.75 0.2 band_bass F2 96
note 1 0.45 band_bass F1 106
note 1.5 0.45 band_bass F2 100
note 2 0.45 band_bass F1 112
note 2.75 0.2 band_bass F2 96
note 3 0.45 band_bass C2 100
note 3.5 0.45 band_bass E2 100
note 0 0.2 band_clav A4 100
note 0 0.2 band_clav C5 100
note 0.75 0.2 band_clav A4 96
note 0.75 0.2 band_clav C5 96
note 1.5 0.2 band_clav A4 100
note 1.5 0.2 band_clav C5 100
note 0 1.2 band_piano F3 90
note 0 1.2 band_piano A3 90
note 0 1.2 band_piano E4 90
note 0 1.2 band_piano_tine E5 84
```

### Lines

Times are in beats; the tempo map turns them into seconds. `#` at the
start of a line or after a space starts a comment (inside a word it is a
sharp: `F#3`).

| Line | Sets |
|---|---|
| `score 1` | The format version. |
| `title <words>` | A name. |
| `rate <Hz>` | The render rate (default 48,000; `render_score`'s `rate` overrides it). |
| `tempo <beat> <bpm>` | A new tempo from `<beat>` on. |
| `length <beats>` | The piece, or the loop. Required. |
| `loop on` | Render warm-up passes and keep the last: the seam carries the end's tails (reverb, delay, releases) into the start. |
| `tail <seconds>` | Extra render after the end (not a loop). |
| `seed <n>` | The seed for every voice's randomness. |
| `include <path> [at=<beat>] [transpose=<semitones>]` | Another file: an instrument library, or a pattern placed in time (see Patterns). |
| `aux <name> reverb preset=room\|stage\|hall\|long [rt60= predelay= size= damping= lowcut= width= mod=] [gain=<dB>]` | A reverb return. |
| `aux <name> delay time=<beats> [time_r=<beats>] feedback= [pingpong=1] [lowcut=<Hz>] [highcut=<Hz>] [gain=<dB>]` | A delay return. |
| `bus <name> [gain=<dB>] [hpf=<Hz>] [lowshelf=<Hz>:<dB>] [highshelf=<Hz>:<dB>] [peak=<Hz>:<q>:<dB>] [comp=<threshold dB>:<ratio>:<attack s>:<release s>[:<makeup dB>]] [key=<instrument>] [send=<aux>:<dB>]...` | A group bus: EQ, a compressor (keyed by an instrument's notes for sidechain ducking), sends. |
| `master [gain=<dB>] [comp=...] [limit=<ceiling dB>]` | The master: gain, compressor, limiter. |
| `inst <name> sfz=<path> \| synth [bus=<name>] [gain=<dB>] [pan=-1..1] [send=<aux>:<dB>]... [poly=<voices>]`, then patch keys | An instrument (see below). |
| `note <beat> <beats> <inst> <pitch> <velocity 1..127> [legato]` | A note. Pitch is a MIDI number (may be fractional) or a name (`E4`, `F#3`, `Bb2`). |
| `ramp <target>.<param> <beat0> <beat1> <from> <to> [lin\|smooth]` | Automation. Target: an instrument, a bus, an aux or `master`. Params: `gain` (dB, all), `cutoff` (octaves, instruments), `pitch` (cents, instruments). A lane holds its last value after a ramp. |

**Sampler patch keys:** `attack=`, `decay=`, `sustain=`, `release=`,
`velcurve=`, `offset=`, `tune=`, `stack=`, `stack_detune=`,
`stack_delay=`, `spread=`.

**Synth patch keys:** `wave=saw|square|pulse|triangle|sine|noise`, `pw=`,
`stack=`, `detune=`, `spread=`, `sub=`, `noise=`, the amplitude envelope
(`attack=`, `decay=`, `sustain=`, `release=`), the filter
(`filter=none|lp|hp|bp|ladder`, `cutoff=`, `res=`, `keytrack=`,
`fenv=<octaves>`, `fattack=`, `fdecay=`, `fsustain=`, `frelease=`,
`velcutoff=`), `drive=`, `pitchenv=<semitones>`, `pitchtime=`, `glide=`,
`mono=1`, and two LFOs (`lfo1=<shape>:<rate Hz>:<delay s>`, `lfo1_pitch=`,
`lfo1_cutoff=`, `lfo1_amp=`, `lfo1_pan=`, `lfo1_pw=`, and `lfo2_*`).

### Patterns

A score is a list of notes: it has no repeats. A part that comes back is
written once, in a file of its own, from beat 0, and placed with
`include`:

```text
# bass_bar.inc: one bar on F
note 0 0.45 band_bass F1 116
note 1 0.45 band_bass F2 100
note 2 0.45 band_bass F1 112
note 3 0.45 band_bass C2 100
```

```text
include bass_bar.inc                      # F
include bass_bar.inc at=4 transpose=-3    # D
include bass_bar.inc at=8 transpose=5     # Bb
include bass_bar.inc at=12 transpose=7    # C
```

`at=` is added to every beat the file writes (its notes, ramps and
tempo changes), and `transpose=` to every pitch. Both add up through
nested includes, so a four-bar phrase built from bar patterns can itself
be placed and transposed. A file is transposed whole: keep drums, whose
notes are not pitches, in a pattern apart from the parts that follow the
harmony. Includes nest four deep.

A score longer than a few patterns is better written by a program that
prints it: the format is plain enough that this takes no library.

### Limits

48 instruments, 8 buses, 6 aux returns, 64 tempo changes, 256 voices at
once (24 for one instrument unless its `poly=` says otherwise). The whole
library included at once is 55 instruments: include the palettes a score
plays. The desk uses 3 buses and 5 aux returns; `drumkit.inc` adds one
bus and `band.inc` two.

The signal path: voices, then the instrument (gain, pan, sends), then its
group bus (EQ, compressor, gain, sends), then the master. The aux returns
take the sends and feed the master.

## Playing

A game's sounds implement `advanced::Sound`, returning a `Clip`:
`Clip::Qoa(bytes)` for music and stingers, `Clip::MuLaw(bytes)` for
effects. The commands are chip8's (`advanced::Command` is
`chip8::Command`), with one difference in how music sounds: the advanced
mixer crossfades on an equal-power curve, so two unrelated tracks keep
their loudness through the change. A QOA clip carries its own rate. The
mixer resamples it to the device's, and a stinger's `pitch` scales that.
