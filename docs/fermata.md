---
title: Scores from a model
description: Sample a multi-track piece from the Fermata symbolic-music model on a CPU and write it as a .score on the library's instruments.
---

# Scores from a model

A `.score` is a list of notes, and [the language's page](score-language.md)
says a long one is better written by a program. `scripts/fermata2score.py`
is such a program with a model in front of it: it samples a piece from
[Fermata-0.2B-v1](https://huggingface.co/haster/Fermata-0.2B-v1), a
0.2-billion-parameter symbolic-music model (Apache-2.0), and writes it on
the library's instruments.

It is a script beside the crate, not part of it: no feature, no
dependency and no build step of Sonomorph knows about it.

```mermaid
flowchart LR
    prompt["genre, ensemble, tempo,<br/>key, meter, tracks"] --> generate["generate<br/>(PyTorch, CPU)"]
    generate --> tokens[".tokens"]
    tokens --> convert["convert<br/>(plain Python)"]
    convert --> score[".score"]
    score --> render["sonomorph-render"]
```

## Two pieces

`examples/fermata/` holds two pieces made this way, with the token streams
they were decoded from. `tests/fermata_examples.rs` renders both.

| Score | Prompt | Result |
|---|---|---|
| `orchestral.score` | soundtrack, orchestral, three flats minor, 96 bpm; strings, cello, horn, trumpet, timpani | 21 bars, 629 notes, 93 % in key |
| `rock.score` | popular, band, A minor, 130 bpm; two guitars, bass, drums | 24 bars, 343 notes, all in key |
| `rock_cabinets.score` | the same notes, `--cabinets ../sonosamples`: the guitars through a recorded 4x12 | needs sonosamples next to this repository |

```sh
cargo build --release --features render,render-advanced --bin sonomorph-render
target/release/sonomorph-render examples/fermata/orchestral.score orchestral.wav
```

## Making one

The model is a Llama-layout checkpoint, so `transformers` loads it; its
tokenizer is its own, which is why the script reads `tokenizer/vocab.json`
itself. Fetch `config.json`, `model.safetensors` and `tokenizer/` from the
model's page into one directory (400 MB), then:

```sh
uv venv venv
uv pip install -p venv/bin/python --index-url https://download.pytorch.org/whl/cpu torch
uv pip install -p venv/bin/python transformers safetensors

venv/bin/python scripts/fermata2score.py generate --model <directory> --out piece.tokens \
    --genre soundtrack --ensemble orchestral --tempo 96 --key=-3:minor \
    --tracks 48,42,60,56,47 --bars 24 --seed 12
python3 scripts/fermata2score.py convert piece.tokens piece.score --title "A piece"
```

`generate` is the slow half: about 22 tokens a second on four cores, so
one to three minutes for a piece. `convert` needs only Python, and can be
run again on the same tokens when the mapping changes.

| Option | Values |
|---|---|
| `--genre` | `classical`, `popular`, `jazz`, `folk`, `electronic`, `soundtrack`, `world`, `religious`, `unknown` |
| `--ensemble` | `solo`, `duo`, `band`, `chamber`, `orchestral`, `choir`, `other` |
| `--key` | `<k>:<mode>`: `k` sharps (positive) or flats (negative), -7 to 7; `major`, `minor`, `dorian`, `phrygian`, `lydian`, `mixolydian`, `none`. Write `--key=-3:minor`, with the `=`, for a key in flats. |
| `--tracks` | General MIDI programs (0 to 127) and `drums`, in the order the model plays them |
| `--bars` | Where to stop if the model has not ended the piece. It often ends sooner: sample a few seeds and keep one. |
| `--temperature`, `--top-k`, `--repetition-penalty` | The model card's defaults: 0.7, 24, 1.12 |

## What the conversion does

The model publishes no decoder. The grammar in the script's first lines
was read from the vocabulary and from what the model writes: bars, then
tracks inside a bar, then notes as a quarter-note beat, a position and a
length in 24ths of a quarter, a pitch and one of 16 velocities.

- **Instruments.** A General MIDI program becomes the nearest instrument
  of the library. Strings, brass and timpani are the sampled orchestra,
  and a string or brass ensemble is split by register across its
  sections. Guitars play the synth guitars (`guitars.inc`) and choir
  programs the synth voices (`voices.inc`). The library has no sampled
  piano or woodwind: those play on the band's and the synth's stand-ins
  (`band_piano`, `synth_glass`, `synth_lead`). A drum track plays the
  drum machine.
- **`--sonosamples DIR`** points at a checkout of
  [sonosamples](https://github.com/chussenot/sonosamples): pianos,
  harpsichord, organs, mallets, harp, solo violin, muted trumpet, saxes,
  woodwinds and a few world instruments then play its sampled palettes,
  and a drum track plays its acoustic kit and hand percussion on their
  General MIDI keys. The score includes those palettes by the path given:
  an absolute one as written, a relative one made relative to the score,
  so it plays only where that checkout is.
- **`--cabinets DIR`** (a sonosamples checkout too) plays the power chords
  and palm mutes through its recorded 4x12 (`guitar_cabinets.inc`, which
  re-voices `guitars.inc`'s amp bus) in place of the modelled cabinet.
  It changes nothing for a piece without them.
- **Drum keys are lowered by one.** This checkpoint writes them one too
  high (its card's known issues). Lowered, a track reads as a kit: kick,
  snare, closed hat.
- **Transposing instruments are brought to concert pitch.** The model
  learned written pitch: a B flat trumpet doubling the strings comes out
  a tone above them. A track is moved by a usual transposition (2, 7 or 9
  semitones down) only when that puts at least 20 points more of its
  notes in the key; the score's header says which tracks moved.
  `--written-pitch` leaves them.
- **Notes outside an instrument's samples are moved by octaves** into
  its range.
- **The prompt ends on the first bar and track.** Left to open the piece
  itself, the model sometimes starts in the middle of a bar.

## Limits

- The decoder is inferred, not checked against the model author's. Key,
  kit and ranges agree with it on the pieces sampled; meters other than
  4/4 were not tried.
- A piece is one context window: 35 bars at most, and often fewer. The
  model's CONTINUE task, which would chain windows, is not used.
- The model doubles parts a great deal. It gives material to arrange,
  not an arrangement.
- Sampling is not reproducible across PyTorch versions; the `.tokens`
  file is the source to keep, and `convert` is deterministic.
