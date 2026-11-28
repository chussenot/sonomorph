# The drum machine: a kit on the analog-style synth (studio_synth), for a
# score that needs a groove. The sampled kit (samples/kit.sfz, the
# `percussion` instrument) is orchestral: a bass drum, cymbals, a gong.
# Include after desk.inc (it sends to `room`).
#
# Pitches: the kick is tuned by its note (A1 is a good default); the snare
# body likes G3; kit_tom is pitched, so a fill can follow the harmony. The
# noise voices ignore pitch: write any note, 60 by habit.
#
# A clap is three hands and then the clap: three quiet notes 55, 30 and
# 0 ms before the beat read as one. An open hat is choked by its length.

bus drums gain=0 hpf=28 comp=-14:3:0.003:0.09:2

# A sine swept down two octaves in 30 ms, driven: weight and a knock.
inst kit_kick        synth bus=drums gain=-5 wave=sine pitchenv=26 pitchtime=0.028 attack=0.0005 decay=0.22 sustain=0 release=0.05 drive=0.42
# The beater: layer it on the kick (two octaves up) where the kick must cut.
inst kit_kick_top    synth bus=drums gain=-13 wave=triangle pitchenv=30 pitchtime=0.008 filter=hp cutoff=900 keytrack=0 attack=0.0003 decay=0.028 sustain=0 release=0.02
# The snare is two voices: the drum, and its wires. Play both, or the
# wires alone for a ghost note or a roll.
inst kit_snare       synth bus=drums gain=-8 send=room:-12 wave=triangle pitchenv=8 pitchtime=0.02 attack=0.0005 decay=0.1 sustain=0 release=0.05 drive=0.2
inst kit_snare_wires synth bus=drums gain=-9 send=room:-8 wave=noise filter=hp cutoff=1700 res=0.18 keytrack=0 velcutoff=0.6 attack=0.0005 decay=0.15 sustain=0 release=0.08
inst kit_clap        synth bus=drums gain=-11 pan=0.1 send=room:-6 wave=noise filter=bp cutoff=1350 res=0.32 keytrack=0 attack=0.0005 decay=0.1 sustain=0 release=0.09
# Hats: velocity opens the closed one a little.
inst kit_hat         synth bus=drums gain=-17 pan=-0.22 send=room:-16 wave=noise filter=hp cutoff=8200 res=0.22 keytrack=0 velcutoff=0.5 attack=0.0004 decay=0.036 sustain=0 release=0.025
inst kit_hat_open    synth bus=drums gain=-17 pan=-0.22 send=room:-14 wave=noise filter=hp cutoff=7000 res=0.25 keytrack=0 attack=0.0004 decay=0.32 sustain=0 release=0.045
inst kit_shaker      synth bus=drums gain=-22 pan=0.35 send=room:-14 wave=noise filter=bp cutoff=6200 res=0.38 keytrack=0 velcutoff=0.4 attack=0.007 decay=0.05 sustain=0 release=0.03
# A pitched sine tom: electronic percussion that can play the chord.
inst kit_tom         synth bus=drums gain=-10 pan=0.3 send=echo:-12 send=room:-12 wave=sine pitchenv=10 pitchtime=0.035 attack=0.0005 decay=0.13 sustain=0 release=0.06 drive=0.15
