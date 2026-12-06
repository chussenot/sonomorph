---
title: Framing: new instrument palettes for the library
description: Which .inc palettes the library should offer next, from what the consumers ask for and what CC0 samples exist, ranked, with their costs and the decisions they need.
---

# Framing: new instrument palettes for the library

**Status: proposed** (December 2026). This document frames the work; it
builds nothing. The epic is `sono-baj`: each palette below is a child
bead, and each decision in [Decisions](#decisions) is a bead of type
`decision` that the palettes needing it depend on.

A palette is a `.inc` file in `library/instruments/` that a score
includes: a set of instruments balanced against the desk, synthesized
(free in bytes) or sampled (an SFZ map over curated FLAC files in
`library/samples/`). This document asks which palettes to add, in what
order, and at what cost.

## Where the library is

Five palettes, 47 instruments, 26 MB of samples (295 FLAC files):

| Palette | Kind | Instruments |
|---|---|---|
| `desk.inc` | mixing | 4 reverbs, an echo, the group buses |
| `orchestra.inc` | sampled (VSCO 2 CE) | 24: string sections (sustain, spiccato, tremolo, pizzicato), solo brass (sustain, staccato), timpani, an orchestral kit |
| `electronic.inc` | synth | 9: bass, sequence, pad, lead, glass, drone, air, pulse, metal |
| `drumkit.inc` | synth | 9: a drum machine |
| `band.inc` | synth | 5: bass, an electric-piano colour, a clavinet colour, synth brass |

What a curated sample costs, measured on the library as it is: about
35 KB for a short note (spiccato, staccato, pizzicato), 120 KB for a
looped sustain, 200 KB for a long decay that cannot loop (the kit's
cymbals). An articulation keeps 10 to 26 notes. Those three numbers are
the basis of every size estimate below.

## What the consumers ask for

The evidence, strongest first. A palette with no line here is a guess.

- **The model's stand-ins.** [`fermata2score.py`](fermata.md) maps the
  128 General MIDI programs onto the library. Pianos play on
  `band_piano`; chromatic percussion and the harp on `synth_glass`;
  organs and voices on `synth_pad`; clean guitars on `band_clav`;
  distorted guitars, reeds and pipes on `synth_lead`. That is about 60
  programs on six stand-ins, and every piece the model writes for an
  ensemble with a piano, a flute or a guitar reaches one.
- **M Studio's *Filament*** lists what it had to do without (its
  `NOTES.md`): no piano, no electric bass, no clavinet; no woodwinds, no
  harp, no choir; one violin section, so no divisi; no sampled drum kit,
  only the orchestral one.
- **Game effects are written twice.** BRYX defines 35 effect
  instruments (`audio/instruments/sfx.inc`: blip, zap, bell, rise, fall,
  rumble, click, tick, whoosh-like air and hiss...) and Megablast 9
  (`fx_*`: blip, zap, boom, sweep, bell, air, noise, pew, tone). Most are
  synth patches doing the same job.
- **Genre bands are written per score.** Polyfall's punk and French
  themes each declare their own pulse leads, a distorted pulse "guitar",
  a triangle bass and a synth kit inline; M Studio keeps its own plucks,
  leads and pads in `palette.inc`. Across the consumers' scores the most
  played instruments are sequences, plucks, glassy keys and hats.

## Where samples can come from

The library's rule so far is CC0 only: anyone can ship a render without
a condition. Sources checked (December 2026):

| Source | License | What it adds | Verdict |
|---|---|---|---|
| [VSCO 2 Community Edition](https://github.com/sgossner/VSCO-2-CE) | CC0 1.0 | The library's current source. Unused so far: flute, piccolo, oboe, clarinet, bassoon (sustain, staccato); harp; glockenspiel, marimba, xylophone; church organ (loud, quiet); two upright pianos; solo violin; viola and contrabass pizzicato, contrabass tremolo; muted trumpet and horn, an old trombone | Use first: same recording chain as the orchestra, `curate.py` already reads it |
| [VCSL](https://github.com/sgossner/VCSL) | CC0 1.0 | A superset by the same author: grand pianos (Kawai, Steinway B), five harpsichords, pipe and Renaissance organs, concert and folk harp, vibraphone (mallets, bowed), tubular bells, hand chimes; snares, toms, hi-hat, cymbals, concert bass drums; congas, bongos, cajon, tambourines, shakers, claves, woodblock, cowbells, triangle, guiro, sleigh bells, mark trees; tenor sax, saxello, recorders, harmonicas, ocarinas; kalimbas and mbiras, balafon, dan tranh, psaltery, wine glasses, didgeridoo; FM keys sampled from a TX81Z | Use for what CE lacks |
| [Sonatina Symphonic Orchestra](https://github.com/chmaha/DSP-Ports-JSFX) | CC Sampling Plus 1.0 | An orchestra | Excluded: not CC0 |
| [Salamander Grand Piano](https://simplesoundbank.com/guides/best-free-soundfonts/) | CC BY 3.0 | A better piano than VCSL's | Excluded unless the attribution rule changes (decision 1) |
| [FreePats](https://freepats.zenvoid.org/about.html) | mixed; its GM sets are not CC0 | Some CC0 instruments, a classical guitar among them | Per instrument, to verify |
| [Karoryfer Samples](https://sfzinstruments.github.io/strings/) | many CC0 | Basses, a cello, synths | No guitar, choir or rock kit confirmed |

Nothing found in either library: **no choir or voice, no guitar of any
kind, no celesta, no rock kit kick** (VCSL's bass drums are concert
drums). Confidence: high for VSCO 2 CE and VCSL (their file trees were
read), low for the others (search results and listings, not licence
files).

## What constrains the list

- **Size.** The samples are already too big for crates.io, and every
  consumer clones them. A sampled palette costs 1 to 12 MB; the whole
  list below roughly triples the library. See decision 2.
- **The engine's SFZ subset.** Regions with key and velocity ranges,
  tuning and baked loops. No round robins, no release triggers, no
  sustain pedal, no key switches. A piano keeps its release in the
  envelope (`release=`), an articulation stays a separate instrument
  (`strings_high_spic`), and a repeated drum hit is the same sample
  every time.
- **The studio's limits.** 64 instruments in a score. The five palettes
  together are 47, so a new palette is its own file and a score
  includes the ones it plays; none should grow past about 16
  instruments.
- **Synth where it convinces, samples where it does not.** A synth
  palette costs no bytes and covers effects, chip voices and electronic
  genres well. It is a poor piano, harp, flute or acoustic kit: those
  are what samples are for.
- **No render moves.** A palette adds files and instruments; it never
  changes an instrument a score already plays. Adding instruments to
  `orchestra.inc` would not change a render, but it would grow every
  score that includes it, so extensions go in new files.

## The palettes, ranked

Ranked by demand over cost. Sizes are estimates from the per-sample
costs above, curated (mono, trimmed, 10 to 26 notes per articulation).

| # | Bead | Palette | Kind | Instruments | Source | Size | Demand |
|---|---|---|---|---|---|---|---|
| 1 | `sono-baj.6` | `sfx.inc` | synth | ~16 game effects: blip, select, confirm, error, zap, laser, boom, impact, rise, fall, sweep, bell, coin, click, tick, whoosh | BRYX's and Megablast's patches | 0 | Two consumers duplicate it |
| 2 | `sono-baj.7` | `keys.inc` | sampled | piano (grand), piano_upright, harpsichord, organ, organ_soft | VCSL grand piano, CE upright and organ, VCSL harpsichord | ~10 MB | Model stand-ins, *Filament* |
| 3 | `sono-baj.8` | `mallets.inc` | sampled | harp, glockenspiel, marimba, xylophone, vibraphone, tubular_bells | CE harp, glock, marimba, xylo; VCSL vibraphone, bells | ~12 MB | Model stand-ins (harp, chromatic percussion), *Filament* |
| 4 | `sono-baj.9` | `woodwinds.inc` | sampled | flute, flute_stac, piccolo, oboe, clarinet, clarinet_stac, bassoon, bassoon_stac | CE woodwinds | ~8 MB | Model stand-ins (reeds, pipes), *Filament* |
| 5 | `sono-baj.10` | `chip.inc` | synth | pulse 12.5 %, 25 %, 50 % leads, a triangle bass, a noise kit, an arpeggio voice | the chip8 engine's waveforms | 0 | Polyfall's themes write these inline |
| 6 | `sono-baj.11` | `beats.inc` | synth | acid bass, reese bass, 808 bass, supersaw lead, pluck, wobble, arp, pumped pad | M Studio's and Polyfall's patches | 0 | The most played voices in the consumers' scores |
| 7 | `sono-baj.12` | `drums.inc` | hybrid | kick (synth), snare, snare_rim, toms, hi-hat closed and open, crash, ride-like suspended cymbal | VCSL snares, toms, hi-hat, cymbals | ~4 MB | *Filament* (no sampled kit), the model's drum tracks |
| 8 | `sono-baj.13` | `hand_percussion.inc` | sampled, one key map | congas, bongos, cajon, tambourine, shakers, claves, woodblock, cowbell, triangle, guiro, sleigh bells, mark trees | VCSL | ~2 MB | The model's GM percussion keys beyond the kit |
| 9 | `sono-baj.14` | `soloists.inc` | sampled | solo violin (arco, pizzicato, tremolo), viola pizzicato, contrabass pizzicato and tremolo, muted trumpet, muted horn | CE | ~6 MB | *Filament* (no divisi), the orchestra's gaps |
| 10 | `sono-baj.15` | `guitars.inc` | synth (stand-ins) | power chord, palm mute, clean pluck, funk muted | Polyfall's `gtr` and the band's clav | 0 | The model's 8 guitar programs; no CC0 sample found |
| 11 | `sono-baj.16` | `electric_keys.inc` | sampled | FM piano, FM clav | VCSL TX81Z | ~2 MB | `band_piano` and `band_clav` are colours, not instruments |
| 12 | `sono-baj.17` | `reeds.inc` | sampled | tenor sax (vibrato, straight, staccato), saxello | VCSL | ~3 MB | Jazz and funk in the model's genres |
| 13 | `sono-baj.18` | `world.inc` | sampled | kalimba, mbira, balafon, dan tranh, ocarina, recorder, harmonica, wine glasses | VCSL | ~6 MB | Colour; no consumer has asked |
| 14 | `sono-baj.19` | `voices.inc` | synth (stand-ins) | ooh and aah pads (band-pass formants), a breathy air voice | none | 0 | The model's choir ensemble, *Filament*; no CC0 choir found |

Sampled, ranks 2 to 4 and 7 to 9 come to about 42 MB, which takes the
library from 26 to about 68 MB. All of it, about 80 MB.

## Recommendation

1. **Ship `sfx.inc` first.** No bytes, no decision needed, two consumers
   can delete their own copies, and it sets the pattern (one palette,
   one probe, one PR).
2. **Take decisions 1 and 2 before any sampled palette.** The size
   question decides whether the next 40 MB go in this repository.
3. **Then keys, mallets and woodwinds, in that order.** They retire the
   most model stand-ins and fill *Filament*'s gaps, from the source the
   orchestra already uses.
4. **The synth palettes (`chip`, `beats`, `guitars`, `voices`) in any
   order between them.** They cost review time only.
5. **Leave `world.inc` and `reeds.inc` until a score asks.**

## Decisions

The owner's to take; each bead that depends on one says so.

**Taken** (December 2026): CC0 only; the sampled palettes live in
[chussenot/sonosamples](https://github.com/chussenot/sonosamples) with
Git LFS (57 MB for all nine); the grand piano is VCSL's Kawai grand
at two layers, 8 MB. The 26 MB already
in `library/samples/` stays here, so no consumer's include breaks.
The Fermata map (`sono-baj.5`) uses `guitars.inc` and `voices.inc` by
default and the sampled palettes only behind `--sonosamples DIR`, so
`examples/fermata/` keeps playing from this repository alone.

1. **CC0 only, or CC BY too?** (`sono-baj.1`) CC0 keeps every render free of
   conditions. CC BY would admit the Salamander piano, which is better
   than VCSL's, at the price of an attribution line in every game that
   ships it. Recommended: CC0 only.
2. **Where do the samples live once they pass about 50 MB?** (`sono-baj.2`) In this
   repository (simple; every clone pays), with Git LFS (cheap clones; a
   tool to install), or in a separate library repository the crate
   finds (`advanced::Library` already opens a library from a path).
   Recommended: decide before the first sampled palette; a separate
   repository if the full list is the plan.
3. **Piano size.** (`sono-baj.3`) VCSL's Steinway B has 351 files. Curated to one
   note in three and two velocity layers it is about 10 MB; one layer,
   about 5 MB. Recommended: two layers, it is the instrument most
   exposed.
4. **Guitars and voices.** (`sono-baj.4`) Ship synth stand-ins now, or wait for a CC0
   source. Recommended: stand-ins now, named so a sampled one can sit
   beside them later (`gtr_power` now, `guitar_nylon` then).
5. **Fermata's mapping.** (`sono-baj.5`) Each palette that lands retires stand-ins in
   `fermata2score.py`. Recommended: update the map in the same PR as the
   palette, so the examples show the new instruments.

## Definition of done, per palette

- Samples, if any, come through `library/samples/curate.py`, extended
  for a new source with its commit pinned like `VSCO_COMMIT`; every
  `<region>` names the file it came from.
- The `.inc` declares its buses and instruments, includes after
  `desk.inc`, and is balanced against the desk by measurement (level,
  peak), as `drumkit.inc` and `band.inc` were.
- A probe score plays each instrument across its range, and a test
  checks pitch (within 5 cents where pitched) and level; the existing
  fingerprints in `tests/studio_render.rs` do not move.
- `library/README.md`, `library/samples/README.md`, the CHANGELOG and,
  where it applies, the Fermata map are updated.
- The consumer run passes, and someone listens to the probe.
