---
title: The .score language
description: Reference for .score files and the instrument library the studio plays.
---

# The .score language

A `.score` file is what the [advanced engine](advanced.md) renders: timed
notes on named instruments, through buses, aux returns and a master.
This page is the reference: the instrument library, every line a score
can hold, patterns and limits.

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
trim strings_high gain=-3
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
| `include <path> [at=<beat>] [transpose=<semitones>] [times=<n> every=<beats>] [inst=<from>:<to>]... [vel=<±n>]` | Another file: an instrument library, or a pattern placed in time, once or `times` times `every` beats apart, on other instruments or at another velocity (see Patterns). |
| `aux <name> reverb preset=room\|stage\|hall\|long [rt60= predelay= size= damping= lowcut= width= mod=] [gain=<dB>]` | A reverb return. |
| `aux <name> delay time=<beats> [time_r=<beats>] feedback= [pingpong=1] [lowcut=<Hz>] [highcut=<Hz>] [gain=<dB>]` | A delay return. |
| `bus <name> [gain=<dB>] [hpf=<Hz>] [lowshelf=<Hz>:<dB>] [highshelf=<Hz>:<dB>] [peak=<Hz>:<q>:<dB>] [amp=<drive 0..1>] [cab=4x12\|1x12] [cab_ir=<file.flac>] [comp=<threshold dB>:<ratio>:<attack s>:<release s>[:<makeup dB>]] [key=<instrument>] [send=<aux>:<dB>]...` | A group bus: an amp, EQ, a compressor (keyed by an instrument's notes for sidechain ducking), sends. `amp=` distorts the summed bus before its EQ (which then acts as the cabinet): a 110 Hz tightening high-pass, an asymmetric tanh driven +6 to +40 dB at twice the rate, a DC block. Chords played into it distort together, as through a guitar amp. `cab=` follows it with a guitar cabinet as a close microphone hears it: a resonant low cut, a low-mid dip, a presence peak and a fourth-order fall above it (4x12: closed back, darker; 1x12: open back, lighter). `cab_ir=` convolves the bus with a recorded cabinet instead: an impulse response in a FLAC file (a path resolved like `sfz=`; channels averaged, brought to the render's rate, cut at 8192 samples, scaled to unit energy), by partitioned FFT convolution set up when the score opens, 64 samples (1.3 ms at 48 kHz) late. The file is listed among the score's inputs. A bus declared again under the same name is declared anew, in place: nothing of the first declaration is kept, and the instruments already routed to it follow, so a palette included after a library can re-voice the library's bus (a recorded cabinet in place of the modelled one) without redeclaring its instruments. |
| `master [gain=<dB>] [comp=...] [limit=<ceiling dBFS> \| limit_tp=<ceiling dBTP>]` | The master: gain, compressor, limiter. `limit=` holds the sample peaks under the ceiling; `limit_tp=` holds the true peaks too, the ones a converter draws between samples (measured on a 4x oversampled copy, as ITU-R BS.1770 does), for a file that must meet a dBTP ceiling. One or the other: the last written wins, so a score's `master` overrides the desk's. The true-peak limiter's latency is 5.5 ms (the sample-peak one's 5 ms). |
| `inst <name> sfz=<path> \| synth [bus=<name>] [gain=<dB>] [pan=-1..1] [send=<aux>:<dB>]... [poly=<voices>]`, then patch keys | An instrument (see below). |
| `note <beat> <beats> <inst> <pitch> <velocity 1..127> [legato]` | A note. Pitch is a MIDI number (may be fractional) or a name (`E4`, `F#3`, `Bb2`). |
| `swing <beat> <ratio> [<grid beats>]` | From `<beat>` on, each pair of grid steps (eighths, `0.5`, unless given) plays with its first step `<ratio>` of the pair long and its second the rest: `0.67` is a triplet feel, `0.5` straight again. Notes written straight swing, start and length; ramps and tempo changes do not move. |
| `trim <target> gain=<dB>` | Adds to the declared gain of an instrument, a bus, an aux or `master`: a level set where the target is used, not where it is declared. Trims add up. |
| `ramp <target>.<param> <beat0> <beat1> <from> <to> [lin\|smooth]` | Automation. Target: an instrument, a bus, an aux or `master`. Params: `gain` (dB, all), `cutoff` (octaves, instruments), `pitch` (cents, instruments). A lane holds its last value after a ramp. |

**Sampler patch keys:** `attack=`, `decay=`, `sustain=`, `release=`,
`velcurve=`, `offset=`, `tune=`, `stack=`, `stack_detune=`,
`stack_delay=`, `spread=`.

**Synth patch keys:** `wave=saw|square|pulse|triangle|sine|noise|pluck`, `pw=`,
`stack=`, `detune=`, `spread=`, `sub=`, `noise=`, the amplitude envelope
(`attack=`, `decay=`, `sustain=`, `release=`), the filter
(`filter=none|lp|hp|bp|ladder`, `cutoff=`, `res=`, `keytrack=`,
`fenv=<octaves>`, `fattack=`, `fdecay=`, `fsustain=`, `frelease=`,
`velcutoff=`), `drive=`, `pitchenv=<semitones>`, `pitchtime=`, `glide=`,
`mono=1`, and two LFOs (`lfo1=<shape>:<rate Hz>:<delay s>`, `lfo1_pitch=`,
`lfo1_cutoff=`, `lfo1_amp=`, `lfo1_pan=`, `lfo1_pw=`, and `lfo2_*`).

`wave=pluck` is a plucked string (extended Karplus-Strong): a delay line
one period long, closed through a loss filter, whose length follows the
pitch every sample, so glide, `ramp <inst>.pitch` bends and vibrato bend
the string. `pluck_decay=<s>` is how long the fundamental takes to fall
60 dB, `pluck_bright=<0..1>` how long the upper partials ring (0: they
die in well under a second), `pluck_pos=<0..0.5>` where it is picked along
the string (near the bridge is thinner), `pickup=<0..0.5>` where a pickup
hears it (0: none). A stack of up to two strings doubles the part.
`pick=<0..1>` with `pick_time=<s>` adds a burst of noise at the start of
a note, on any wave (on a string it goes into the string); a legato note
gets half of it, like a hammer-on.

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

A bar that repeats is included once with `times=` and `every=`: the file
is read `times` times, each placed `every` beats after the one before,
starting at `at=`. `include drums_bar.inc times=8 every=4` is eight bars
of the pattern. A file read this way holds notes and ramps, not
declarations: an instrument it declared would be declared twice.

A pattern names its instrument, and a motif that passes from the lead
to the horns to the trumpets would be three files. `inst=<from>:<to>`
plays the file's notes on `<from>`, and its ramps and trims of it, on
`<to>`, which the score declares first; several `inst=` keys stack, and
a nested include's mapping wins over its parent's. `vel=<±n>` adds to
every velocity the file writes, kept within 1 to 127, and adds up
through nested includes.

```text
include motif.inc at=0  inst=synth_lead:brass_horns
include motif.inc at=8  inst=synth_lead:brass_trumpets vel=-12
```

A pattern written straight swings under a `swing` line in the score
that places it: `swing 0 0.67` from the top, `swing 32 0.5` to play
straight from bar 9. The line may come anywhere; it is applied once the
whole score is read, to every note from its beat to the next `swing`.
A pattern that is itself written swung should stay under `0.5`.

An instrument without `bus=` plays on the first bus declared, or on
`main` when the score declares none.

A score longer than a few patterns is better written by a program that
prints it: the format is plain enough that this takes no library.

### Limits

64 instruments, 12 buses, 6 aux returns, 64 tempo changes, 256 voices at
once (24 for one instrument unless its `poly=` says otherwise). The whole
library included at once is 47 instruments, so it fits with room for a
score's own palette; still, include the palettes a score plays. The desk uses 3 buses and 5 aux returns; `drumkit.inc` adds one
bus and `band.inc` two.

The signal path: voices, then the instrument (gain, pan, sends), then its
group bus (EQ, compressor, gain, sends), then the master. The aux returns
take the sends and feed the master. [Inside the studio](studio-internals.md)
draws it.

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
| `@library/samples/*.sfz` | The sample maps, for an instrument of your own: `inst cello sfz=@library/samples/celli_sus.sfz`. |

