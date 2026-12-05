---
title: Inside the studio
description: How the advanced engine renders a .score block by block, plays live, and streams QOA.
---

# Inside the studio

This page is for someone who changes the studio or the advanced mixer. To
use them, read [The advanced engine](advanced.md).

## The modules

| File (`engine/advanced/`) | Role |
|---|---|
| `studio.h` | The contract every module shares, and the public C API |
| `studio.c` | The `.score` parser, the scheduler, the mix, the loop seam, the block API (`st_studio_*`) |
| `studio_synth.[ch]` | The analog-style voice: band-limited oscillators, filters, envelopes, LFOs, glide |
| `studio_sampler.[ch]` | The SFZ-subset loader and the sampler voice |
| `studio_fx.[ch]` | Reverb (8-line feedback delay network), delay, biquads, compressor, lookahead limiter (sample-peak or true-peak detector) |
| `studio_common.c` | Seeded RNG, dB and MIDI helpers, the ADSR, patch defaults |
| `sonomorph_studio.c` | 16-bit dither and the seamless QOA encode |
| `sonomorph_score.h` | The views over a parsed score (`advanced::score`); their bodies end `studio.c` |
| `sonomorph_studio.h` | Opening with what the program supplies: a set source (decoded maps shared by studios, `advanced::Library`) and a file source (bytes in place of files, `advanced::Files`) |

Every module follows three rules:

- **Deterministic.** Randomness comes only from `st_rand`, a seeded
  xorshift. Never `rand()`, never the clock.
- **Allocate at load, never per sample.** `*_init` and `*_load` may
  allocate; `*_process` and `*_render` never do.
- **Add, do not overwrite.** Voices and effects that make a new signal add
  into the buffers they are given.

History and the changes made since the move from BRYX are in
[`engine/advanced/PROVENANCE.md`](https://github.com/chussenot/sonomorph/blob/main/engine/advanced/PROVENANCE.md).

## Open, then blocks

A studio has two phases. `open` does everything slow; `next_block` only
computes.

```mermaid
flowchart LR
    subgraph open["Studio::open (slow, allocates)"]
        parse["Parse .score<br/>and includes"] --> load["Decode samples<br/>(FLAC)"] --> build["Build effects"] --> sched["Schedule<br/>note events"]
    end
    subgraph block["next_block (no allocation, no lock, no file)"]
        b["Up to 32 frames"] -- "again" --> b
    end
    sched --> b
```

`render_score` is a `Studio` run to its end. It adds what only an offline
render needs:

| Frames | A `Studio` caller gets | `render_score` |
|---|---|---|
| `lead_in()` | The limiter's 5 ms of latency (5.5 ms for `limit_tp=`); for a loop, warm-up passes (at least 10 s) | drops them |
| `length()` | The piece and its tail, or one pass of a loop | keeps them |
| After that | A loop's seam: 0.1 s | crossfades it into the start |

The warm-up exists so that a loop's first kept sample already carries the
reverb and release tails of its end.

The "decode samples" step is the slow one, and the only one that holds
memory worth counting: the whole library is about 114 MB as float. A
studio opened in a `Library` (`sono_studio_open_ex` with a set source)
skips it for every map the library already holds: the studio keeps a
pointer to the library's set, marked borrowed, and `free_score` leaves it
alone. With a file source as well, the parse and the loader read their
bytes from the program instead of `fopen`; the block path is the same
either way.

## One block

`st_studio_block` renders 1 to 32 frames (`ST_BLOCK`). A block is cut
short where the next note starts or ends, so notes are sample-accurate.

1. **Run the events that are due**: note-ons start a voice, note-offs
   release it.
2. **Size the block**: up to the next event, at most 32 frames.
3. **Find the beat** at the block's start and end, by inverting the tempo
   map. Automation lanes (`ramp`) are read at those two beats and
   interpolated across the block.
4. **Mix**, in the order below.

```mermaid
flowchart LR
    voices["Voices<br/>synth or sampler"] --> inst["Instrument<br/>gain, pan"]
    inst --> bus["Group bus<br/>EQ, compressor, gain"]
    bus --> master["Master<br/>gain, compressor, limiter"]
    inst -. "send" .-> aux["Aux return<br/>reverb or delay"]
    bus -. "send" .-> aux
    aux --> master
    master --> out["Left, right"]
```

A bus compressor can be keyed by an instrument (`key=`): it then listens
to that instrument's signal instead of its own. That is sidechain ducking.

### Voices

A voice is a plain struct with no heap. The studio holds 256 of them.

| Voice | Per-sample flow |
|---|---|
| Synth | Stacked oscillators, sub and noise → drive → filter → amplitude envelope → pan |
| Sampler | Several playheads of one note, each on its own region, to turn a solo recording into a section |

The synth computes its modulation (pitch, cutoff, LFOs, envelopes, glide)
at control rate and ramps linearly in between. Its control clock runs
across calls, so how a render is split into blocks does not change the
output.

When an instrument is out of voices, the stolen voice fades over 5 ms.

## Playing live

`Studio::open_live` opens the same rig with no end. Notes and parameters
then come from outside, between blocks.

`Studio::open_live_looping` keeps a `loop on` score's loop. The event
list then holds one pass, and a ring of cursors replays it: one cursor
per pass that still has events to fire (a note held past the loop's end
is released by the pass that started it), sized at open from the
longest-held note, so no pass is ever scheduled on the audio thread.
The passes are the warm-up passes of the offline render, with the same
seeds and round robins and the same block edges, so from the pass the
render keeps on, the live loop's blocks are the render's, sample for
sample (`tests/studio_live.rs`); the difference is that the effects
never stop, so the seam needs no crossfade and no second studio.

```mermaid
sequenceDiagram
    participant T as Any thread
    participant Q as Bounded queue
    participant P as LivePlayer (audio callback)
    participant S as Studio

    T->>Q: LiveControl::send(event)
    Note over T,Q: never blocks, QueueFull if no room
    loop each block of up to 32 frames
        P->>Q: drain (try_recv)
        P->>S: note_on / note_off / set
        P->>S: next_block
        S-->>P: left, right
    end
```

- **`live(studio, capacity)`** splits a studio into a `LiveControl`
  (cloneable, any thread) and a `LivePlayer` (owns the studio). The queue
  is allocated here, once.
- **`LivePlayer::render`** fills a buffer of any size. It keeps the unused
  part of the last block in a small carry array, so events are still taken
  every 32 frames whatever the device's buffer size.
- **Parameters** are offsets added to the score's own value. Each one
  closes most of its distance every 8 ms, so a turned knob does not step.
- **Refused events** (no such instrument, a value out of range) are
  dropped and counted in `LivePlayer::refused`.

`LiveOutput` puts the player on the audio device. It finds the device
first, because the studio is opened at the device's rate. The studio then
lives inside the callback, so `LiveOutput` keeps its own copy of the
instrument, bus and aux names for `find`.

A studio that is not live takes none of these paths: offline renders are
unchanged, byte for byte.

## Storing a render

```mermaid
flowchart LR
    render["Render<br/>f32 stereo"] -- "to_qoa" --> qoa["QOA bytes"]
    render -- "to_s16" --> s16["i16 stereo"]
    s16 -- "fold_effect" --> mono["i16 mono, half rate"]
    mono -- "mulaw::encode" --> ulaw["mu-law bytes"]
```

| Step | What happens |
|---|---|
| `to_s16` | Triangular dither from a fixed seed, so the same render gives the same samples |
| `to_qoa` | The same dither, then the reference QOA encoder. For a loop, the predictor is warmed on the loop's own end, so the wrap does not click |
| `fold_effect` | Averages left and right, low-passes with a 63-tap Blackman-windowed sinc, drops every other sample. Render the effect at twice the mixer's rate |

## Playing a render

### The QOA decoder

`advanced::qoa::QoaStream` is a port of the reference decoder, checked bit
for bit against it. It is written for the audio callback:

- it reads the embedded bytes in place;
- it decodes one slice at a time (20 samples a channel), so the cost per
  frame is bounded;
- it never allocates.

### Resampling

`QoaPlayer` (in `stream.rs`) wraps the decoder. It keeps the last four
source frames and interpolates between the middle two with a Catmull-Rom
cubic. Its step is `clip rate / device rate`, times the pitch for a
one-shot. A loop rewinds at its end; a one-shot goes silent.

### The mixer

`advanced::Mixer` is the [chip8 mixer](chip8-internals.md#the-mixer) with
two differences.

| | chip8 | advanced |
|---|---|---|
| A sound is | mu-law bytes | a `Clip`: `MuLaw` or `Qoa` |
| Music crossfade | Linear | Equal power (a quarter sine), so two unrelated tracks keep their loudness |

Commands, configuration, ducking, held sounds and the music state machine
are shared: `advanced::Command` and `advanced::MixerConfig` are chip8's
types.

A clip that is not valid QOA is not an error at run time. As an effect it
is skipped. As music it plays as silence and still crossfades, so the
state machine stays in step.

## Limits

| What | Limit |
|---|---|
| Instruments | 48 |
| Group buses | 8 |
| Aux returns | 6 |
| Sends per instrument or bus | 4 |
| EQ bands per bus | 4 |
| Tempo changes | 64 |
| Voices at once | 256 |
| Include depth | 4 |
| Block size | 32 frames |
