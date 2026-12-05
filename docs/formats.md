---
title: Formats
description: ABC and .score side by side, what a shared musical model would have to carry, and why Sonomorph keeps two formats and adds a way to read the second one.
---

# Formats

Sonomorph has two score formats because it has two engines, and each format
is the surface of its engine: what the parser accepts is exactly what the
synthesizer can do. This page answers the question the refactoring brief
asks: should one musical representation sit under both?

The short answer: **no shared model now**. The two formats overlap only at
the level of "a note at a time on an instrument", and everything that makes
either of them worth having lives above or below that level. What the
consumers have actually asked for is a way to **read** a parsed `.score`
from Rust, as `chip8::song::Song` already reads an ABC score. That is
additive, engine-local, and loses nothing.

## The two formats

| | ABC (chip8) | `.score` (advanced) |
|---|---|---|
| Lineage | Standard ABC notation with Electric Pulse's `%%` directives, extended by BRYX | Written for BRYX's studio |
| Parser | `engine/chip8/abc.c` (1 515 lines of C), one pass into `AbcMusic`; `abc_build_seq_song` turns it into `SeqSong`, a step grid | `engine/advanced/studio.c` `parse_line` (one line, one statement) into `Score`: instruments, buses, auxes, notes, ramps, a tempo map |
| Model of time | A grid: `bpm` and `step_ms` give the step; `swing` in percent; a voice is one frequency per step (0 is a rest); patterns are step counts | Events: a note starts at a beat and lasts a number of beats; `tempo <beat> <bpm>` changes the tempo from a beat on; seconds for tails and the lead-in |
| Pitch | Note names in a key signature, resolved to frequencies at parse time (`Voice::steps: Vec<f64>`); glide between steps | MIDI note numbers as floats, so cents and glissandi are plain numbers |
| Dynamics | Per voice: amplitude, ADSR, gate percent, staccato decorations | Per note: velocity; per instrument: the patch's envelope; `ramp` lines automate gain, cutoff and pitch over beats |
| Instruments | Up to 12 voices of four waveforms (square, pulse, triangle, noise) with duty, vibrato, glide, an FX bus | Up to 64 named instruments: analog-style synth patches or SFZ sample sets with velocity layers, from `.inc` files and the library |
| Mix | Four FX buses: delay, drive, lowpass, sidechain, ladder filter; a reverb | Eight buses with compressors, six aux returns (reverbs, delays), sends, a master with glue compression and a limiter |
| Structure | `%%pattern`, `%%arrangement`; the jam generator varies an arrangement by seed | `include file at=<beat> transpose=<n>`; no sections, repeats or variations |
| Rate and width | 22 050 Hz mono by design (an 8-bit style) | 48 kHz stereo by default; any rate |
| Determinism | Integer DSP: bit-exact across machines (FNV checksums) | Float DSP: deterministic on one platform, fingerprints with 0.1 % tolerance across |
| Rust view | `chip8::song::Song`: title, tempo, instruments, patterns, arrangement, buses, voices with their steps | none |
| Export | `chip8::export_midi` | none |
| Who writes them | Electric Pulse's editor (ABC text), humans | Python generators (M Studio's `compose.py`, Polyfall's `compose.py`, `french.py`, `punk.py`, `sfx.py`), humans (Megablast's cues) |

## What a shared model would have to carry

A shared representation is worth having only if it keeps every bit of
information each format carries, so that a score could go in, come out, and
render the same. Concept by concept:

| Concept | In ABC | In `.score` | One representation that loses nothing |
|---|---|---|---|
| Tempo | one `bpm`, a step length, swing | a tempo map over beats | A tempo map with a swing field ABC fills and `.score` leaves empty: fine |
| Where a note is | a step index | a beat as a float | Beats, with ABC's step as a beat fraction: fine, but every ABC note then carries a grid it did not have |
| How long a note is | a gate percent of the step, or staccato | an explicit length in beats | Two fields where each format uses one |
| Pitch | a frequency per step (already resolved, glide implied by adjacent steps) | a float MIDI note; a `pitch` ramp | A float note, with ABC's glide as a flag: fine |
| Loudness | per voice (amplitude), per decoration | per note (velocity), per ramp | A per-note velocity that ABC does not have, filled from the voice |
| Instrument | waveform, duty, ADSR, vibrato, glide, FX bus | a patch (dozens of synth parameters) or a sample set | **No overlap.** An `enum { Chip(..), Patch(..), Sampled(..) }`: two schemas under one name |
| Effects and routing | 4 FX buses with their own parameters | 8 buses, 6 auxes, sends, master chain | **No overlap**, as above |
| Structure | patterns, an arrangement, jam seeds | includes placed at beats | Different ideas of a piece: a pattern language and a placement language |

The honest result of the table is a type whose every field is a union of
two unrelated things. Such a type does not simplify either engine, cannot be
rendered by either without being lowered back to its native form first, and
would be a third parser to keep in step with two C parsers that are the
source of truth for what renders. The brief's constraint, that a common
representation must not become a lowest-common-denominator abstraction,
rules out the only version of it that would be small.

There is one level where the two do meet: **a list of note events** (start
beat, length, pitch as a float, velocity, instrument name) plus a tempo map.
ABC already produces exactly that on its way to the synthesizer (`SeqSong`,
and `midi_export.c` writes it out); `.score` stores it directly. It is
information-losing in both directions (no patterns, no patches, no buses),
which makes it unfit as a model but fit as an **export surface**: the
`.score` to MIDI export nobody has asked for yet would be built on it.

## What the consumers need, and what they do not

| Need | Who | Demonstrated | Served by |
|---|---|---|---|
| Read a `.score`'s tempo map from Rust | M Studio (reads the rig's own file by hand; misses tempos in includes) | yes | `advanced::score` view, `sono-pdd.1` |
| Know which files a `.score` reads, for a build cache key | Megablast (hashes every `.inc` it can find) | yes | the same view: resolved includes, `sono-pdd.1` |
| Read an ABC score for an editor | Electric Pulse | yes, already served | `chip8::song::Song` |
| Convert ABC to `.score` or back | nobody | no | nothing |
| Write scores from Rust | nobody (the generators are Python, outside the engine) | no | nothing |
| Export `.score` to MIDI | nobody yet | no | the note-event seam, when asked |

## Decision

1. **Two formats, two parsers, in C.** The parser is part of the engine:
   what it accepts is what renders, and the goldens check both at once. No
   Rust parser duplicates either.
2. **A read-only view for `.score`**, `advanced::score`, built like
   `chip8::song::Song`: a Sonomorph-owned header (`sonomorph_score.h`,
   its bodies at the end of `studio.c`, where the parser's `Score` is
   visible) parses a score without opening it and copies what it declares
   into fixed view structs whose sizes a test checks on both sides. It exposes what the two consumers need (tempo map,
   instruments and their kinds, buses, auxes, the resolved include tree,
   the loop flag, the rate) and nothing that would commit the engine to a
   schema. Gated by `render-advanced`, since it needs the parser.
3. **No shared musical model.** The bead `sono-pdd.2` records the decision
   and the criteria that would reopen it: a consumer needing a conversion,
   or two consumers needing a Rust-side composition API. Until then the
   note-event seam stays a design note, not a type.
4. **Format changes stay with their engine** and follow their engine's
   rules: an ABC change goes behind an opt-in directive (chip8's
   `PROVENANCE.md`), a `.score` change renders the probes the same
   (`studio_render` fingerprints). Megablast's and M Studio's language
   proposals (`trim`, substitution and repetition in `include`, `swing`,
   send and pan automation) are `.score` work, tracked apart from this
   refactoring.

## Trade-offs recorded

| Option | Gains | Costs | Taken |
|---|---|---|---|
| A crate-wide `music` model that both engines lower from | One type for editors and converters | A third schema, a third parser, lossy in both directions, two engines to keep lowering correct, no consumer asking | no |
| A note-event list as a shared export type | `.score` to MIDI for free, a seam for analysis tools | Lossy; a public type to keep stable | not yet: design note only |
| A read-only `.score` view (this decision) | The two demonstrated needs; mirrors a pattern that already works | A C shim and its size test; one more module under `render-advanced` | yes |
| Nothing | No work | Two consumers keep their workarounds | no |
