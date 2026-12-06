# Guitar stand-ins on the analog-style synth: a distorted power chord, a
# palm mute, a clean electric and a funk stab. The synth has no sampled
# guitar; these are the nearest it comes. The power chord and the palm
# mute go through an amp (the bus's amp=, then its EQ as the cabinet), so
# play them as chords: root, fifth and octave, which the amp distorts
# together. Include after desk.inc (they send to its spaces).

bus guitars gain=-2 hpf=80 peak=2200:0.7:1.5
bus guitars_amp gain=-4 amp=0.85 hpf=90 peak=700:0.7:-2 peak=1900:0.9:4 lpf=4600

# Power chords: two detuned saws, double-tracked wide, into the amp.
inst gtr_power synth bus=guitars_amp gain=-6 send=room:-16 wave=saw stack=2 detune=12 spread=0.9 filter=lp cutoff=6000 attack=0.001 decay=0.4 sustain=0.75 release=0.05
# Palm mute: the same into the amp, closed in 80 ms and darker, so it chugs.
inst gtr_mute  synth bus=guitars_amp gain=-6 wave=saw stack=2 detune=12 spread=0.9 filter=lp cutoff=1400 attack=0.001 decay=0.08 sustain=0.1 release=0.03
# A clean electric: an undriven triangle with a soft pick attack and a room.
inst gtr_clean synth bus=guitars gain=-14 pan=0.1 send=room:-16 wave=triangle stack=2 detune=3 spread=0.3 filter=lp cutoff=2000 keytrack=0.4 fenv=2 fattack=0.002 fdecay=0.25 fsustain=0.3 frelease=0.1 velcutoff=1.0 attack=0.002 decay=0.4 sustain=0.5 release=0.1
# Funk: a short, bright, clavinet-like pulse on the offbeats, panned left.
inst gtr_funk  synth bus=guitars gain=-13 pan=-0.2 send=room:-18 wave=pulse pw=0.17 filter=bp cutoff=1150 res=0.36 keytrack=0.7 fenv=1.8 fattack=0.001 fdecay=0.09 fsustain=0.2 frelease=0.05 velcutoff=1.0 drive=0.3 attack=0.001 decay=0.2 sustain=0.15 release=0.03
