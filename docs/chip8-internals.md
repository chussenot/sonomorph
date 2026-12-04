---
title: Inside chip8
description: How the chip8 engine turns an ABC file into samples, and how its mixer plays them.
---

# Inside chip8

This page is for someone who changes the engine or the mixer. To use them,
read [The chip8 engine](chip8.md).

## The render path

`chip8::render_file` calls one C function,
`audio_engine_render_abc_file_s16`. Inside, a score goes through four
stages:

```mermaid
flowchart LR
    abc[".abc file"] --> parser["Parser<br/>abc.c"]
    parser -- "SeqSong" --> seq["Sequencer<br/>audio_seq.c"]
    seq -- "timeline of steps" --> mix["Mixer<br/>audio_mix.c"]
    mix -- "i16 mono" --> out["Vec&lt;i16&gt;"]
    dsp["Oscillators, envelopes<br/>audio_dsp.c"] --> mix
    fx["FX buses<br/>audio_fx.c"] --> mix
```

| File (`engine/chip8/`) | Role |
|---|---|
| `audio_engine.[ch]` | Entry points; the 8-bit output and its statistics |
| `abc.c`, `electric_pulse.h` | Parses ABC and `%%` directives into an `AbcMusic`, then a `SeqSong` |
| `audio_seq.[ch]` | The step timeline, note events, held notes |
| `audio_mix.[ch]` | Voices, instruments, the mix loop |
| `audio_dsp.[ch]` | Oscillators (square, pulse, triangle, noise) and ADSR envelopes |
| `audio_fx.[ch]` | FX buses |
| `audio_jam.[ch]` | Seeded variations on a song (`jam`) |
| `midi_export.[ch]` | A song as a Standard MIDI File (`midi`) |
| `sonomorph_song.[ch]` | Stable views of a parsed song, for `chip8::Song` |

The engine's history, and every change BRYX's fork made to it, is in
[`engine/chip8/PROVENANCE.md`](https://github.com/chussenot/sonomorph/blob/main/engine/chip8/PROVENANCE.md).

### The mix loop

Time is counted in steps (sixteenth notes). The mixer walks the timeline
one step at a time:

1. **Move the ramps.** Each `%%ramp` covering this step sets its parameter
   (a bus parameter, a voice's duty) by linear interpolation.
2. **Start the notes.** Each note event takes a voice slot on its track. A
   chord's other notes take the track's other slots. A track has 3 voices,
   or 6 if the song writes a chord anywhere.
3. **Render the step's samples**, one at a time (below).

For each sample:

```mermaid
flowchart LR
    voices["Voices"] -- "dry" --> sum(("+"))
    voices -- "per bus" --> bus["FX bus 0..3"]
    bus -- "wet" --> sum
    sum --> duck["Sidechain duck"]
    duck --> master["%%master gain"]
    master --> clamp["Clamp to 16 bits"]
```

- A voice on an **insert** bus (`mode=insert`) sends no dry signal: the
  bus replaces it.
- An unkeyed sidechain ducks the whole mix. A keyed one
  (`sidechain_key=<voice>`) ducks its own bus only, and fires once, on the
  key's note-on.

Inside a bus, the order is fixed:

```mermaid
flowchart LR
    input["in"] --> drive["Drive"] --> lp["Low-pass"] --> ladder["Ladder"] --> delay["Delay"] --> reverb["Reverb"] --> sc["Sidechain"] --> mixp["Mix %"] --> o["out"]
```

### Seamless loops

A `%%loop on` song is rendered twice and only the second pass is kept.
Voices, delay lines and reverb run on across the passes, so the start of
the kept pass carries the tails of the end. The length is exactly one
pass.

### Why it is deterministic

- **Integer arithmetic.** The engine synthesizes in fixed point. Samples
  carry 8 fractional bits (`DSP_FRAC_BITS`) above the original 8-bit
  scale; filter coefficients are Q15. Products that can outgrow 32 bits
  are taken in 64. No float reaches the output, so every machine gets the
  same bits.
- **No global state.** Each render seeds its own noise and dither
  generators. The parser splits tokens with a local function, not
  `strtok`.
- **Heap, not stack.** The parsed music and the song are megabytes; they
  are allocated per call.

### The 8-bit output

`render_file_u8` returns the engine's original format: unsigned 8-bit, 128
is silence. The 16-bit mix is quantized once, with triangular dither from
a fixed seed. `RenderStats` comes with it: length, range, peak, clipped
samples, and an FNV-1a 64 checksum.

## Reading a song from Rust

`chip8::Song` does not mirror the parser's `AbcMusic`. That structure
changes size with the engine, and a mirrored layout would corrupt memory
the day it changes.

```mermaid
flowchart LR
    abc["AbcMusic<br/>(C, heap, opaque)"] -- "sono_song_*" --> views["View structs<br/>fixed layout"]
    views -- "copy" --> song["chip8::Song<br/>owned Rust values"]
```

`sonomorph_song.h` defines small view structs (`SongInfo`,
`InstrumentInfo`, `PatternInfo`, `FxBusInfo`, `VoiceInfo`). The C side
copies into them; the Rust side copies out into owned values. A unit test
asks C for each view's size (`sono_song_view_size`) and compares it with
Rust's.

## The mu-law codec

`chip8::mulaw` is G.711 mu-law: `encode(i16) -> u8` and
`decode(u8) -> i16`, both `const fn`. The mixer uses `sample(u8) -> f32`,
a table lookup. Silence is `0xFF`.

## The mixer

`chip8::Mixer` is pure arithmetic over embedded bytes. It has two entry
points: `apply(command)` and `render(out, channels)`. Neither allocates:
the voice list and the two music slots are reserved at construction.

### What it holds

| State | Meaning |
|---|---|
| `voices` | One-shot sounds: position, playback step, left and right gains, a fade for `CutHeld` |
| `music` | The playing loop first; at most one loop fading out after it |
| `pending` | A music change waiting for a held sound to finish |
| `duck_secs`, `duck_now` | Time left to duck, and the current duck gain |
| `music_level`, `music_level_now` | The level asked for, and the level reached so far |

### One output frame

1. Sum the voices. Each reads its bytes at a fractional position, with
   linear interpolation, and advances by `rate_ratio × pitch`.
2. Ease the music level toward its target, and the duck gain toward
   `duck_level` (fast) or back to 1 (over `duck_release_secs`).
3. Move each loop's crossfade level toward its target, add its sample, and
   wrap its position at the end.
4. Apply the master gain and a `tanh` soft limiter.
5. Write the frame: stereo as is, mono as the mean, any further channel
   silent.

`rate_ratio` is `MixerConfig::sample_rate / device rate`. Resampling and
pitch are the same operation: reading faster or slower.

After the buffer, finished voices and silent loops are dropped, and a
pending music change starts if nothing holds it any more.

### Music changes

```mermaid
stateDiagram-v2
    [*] --> Silent
    Silent --> Playing: Music(Some), fades in
    Playing --> Playing: Music(Some(other)), crossfade
    Playing --> Silent: Music(None), fades out
    Playing --> Waiting: Music(Some) while a held sound plays
    Silent --> Waiting: Music(Some) while a held sound plays
    Waiting --> Playing: held sound ends, or CutHeld
```

While waiting, the old loop already fades out. The new one starts from
its beginning when the held sound ends.

### Rules worth knowing

| Rule | Value |
|---|---|
| Voice stealing | Past `MixerConfig::voices` (32), the lowest-ranked voice is dropped: by `Sound::priority`, a sound that holds the music above any that does not, the oldest among equals. A sound outranked by every voice is not played. |
| Lowest pitch | 0.05; lower values are raised to it |
| Panning | Equal power (`pan_gains`): a sound keeps its loudness across the field |
| Crossfade | Linear, over `crossfade_secs` (1.2 s) |
| Effects off | Clears every voice at once; music off fades |
