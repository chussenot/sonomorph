# The instrument library

What a `.score` plays, shared by every game that uses the advanced
engine. A score reaches it through the `@library/` prefix, which
`advanced::render_score` resolves to this directory:

```text
include @library/instruments/desk.inc
include @library/instruments/orchestra.inc
include @library/instruments/electronic.inc
inst cello sfz=@library/samples/celli_sus.sfz attack=0.1 release=0.3
```

| Path | What |
|---|---|
| `instruments/desk.inc` | The mixing desk: four reverb spaces (room, stage, hall, long), a tempo-synced echo, and the group buses. Include it first. |
| `instruments/orchestra.inc` | The orchestra, seated: strings (sustain, spiccato, tremolo, pizzicato), brass (sustain and staccato), timpani, percussion kit. Built on `samples/`. |
| `instruments/electronic.inc` | The analog-style synth palette: bass, sequence, pads, drone, air, glass. |
| `instruments/drumkit.inc` | A drum machine on the synth: kick, snare, clap, hats, shaker, a pitched tom. The sampled kit is orchestral; this one grooves. |
| `instruments/band.inc` | A rhythm section's bass and keyboards on the synth: a mono bass, an electric-piano-like "piano", a clavinet-like comping voice, synth-brass stabs. |
| `instruments/sfx.inc` | Game effects on the synth: blip, select, confirm, error, zap, laser, boom, impact, rise, fall, sweep, bell, coin, click, tick, whoosh. |
| `instruments/chip.inc` | 8-bit voices: pulse leads at three widths, a triangle bass, an arpeggio, a noise kit. |
| `instruments/beats.inc` | Electronic genre voices: acid, reese and 808 basses, supersaw, pluck, wobble, arp, a pumped pad. |
| `instruments/guitars.inc` | Synth guitar stand-ins (no CC0 guitar sample exists yet): power chord, palm mute, clean, funk. |
| `instruments/voices.inc` | Synth voice stand-ins: ooh and aah formant pads, a breathy air voice. |
| *sonosamples* | Sampled palettes kept out of this repository: keys, mallets, woodwinds, drums, hand percussion, soloists, electric keys, reeds, world. See [chussenot/sonosamples](https://github.com/chussenot/sonosamples). |
| `samples/` | About 25 MB of orchestral samples (16-bit mono FLAC, 44.1 kHz) and their SFZ maps. See `samples/README.md`. |

The desk, the orchestra and the electronic palette came from BRYX's
orchestral score (`audio/instruments/` at BRYX `709ca61`), unchanged. The
drum machine and the band came from MStudio's *Filament*, where they were
balanced against the orchestra.

Three of the kit's samples (`percussion`, keys 52 to 54) are cymbal
crescendos. To land one on a downbeat, start it this long before: 1.35 s
(52), 3.55 s (53), 7.2 s (54). A game's own instruments (BRYX's gameplay
effects, for one) live with the game and use the samples through
`@library/samples/...`.

## Licenses

- `samples/`: a curated subset of Versilian Studios'
  [VSCO 2 Community Edition](https://github.com/sgossner/VSCO-2-CE)
  (commit `440300901dfe9275fd84e0b7763af1f8443ae62e`), **CC0 1.0
  Universal**: public domain, no conditions. `samples/curate.py` made the
  subset (mono, trimmed, sustains looped, normalized per instrument,
  dithered to 16 bit, stored as FLAC). Every `<region>` line in
  `samples/*.sfz` names the VSCO file it came from. CC0 asks for no
  credit; this record keeps the source of every sound known.
- `instruments/`: part of Sonomorph, MIT.

## Size

The samples make this crate too large for crates.io (10 MB). Depend on it
by git; a published crate would ship the library separately.
