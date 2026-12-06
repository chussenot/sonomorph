# Guitar stand-ins on the analog-style synth: a distorted power chord, a
# palm mute, a clean electric and a funk stab. The synth has no sampled
# guitar; these are the nearest it comes. The power chord and the palm
# mute are plucked strings (wave=pluck) through an amp and a 4x12 (the
# bus's amp= and cab=), so
# play them as chords: root, fifth and octave, which the amp distorts
# together. Include after desk.inc (they send to its spaces).

bus guitars gain=-2 hpf=80 peak=2200:0.7:1.5
bus guitars_amp gain=-4 amp=0.85 cab=4x12 hpf=90

# Power chords: two plucked strings (a doubled part), panned wide, into the amp.
inst gtr_power synth bus=guitars_amp gain=-2 send=room:-16 wave=pluck stack=2 detune=8 spread=0.9 pluck_decay=7 pluck_bright=0.5 pluck_pos=0.15 pickup=0.08 pick=0.2 pick_time=0.004 attack=0.001 decay=1 sustain=1 release=0.06
# Palm mute: the same strings damped by the hand: short and dark, so it chugs.
inst gtr_mute  synth bus=guitars_amp gain=-1 wave=pluck stack=2 detune=8 spread=0.9 pluck_decay=0.35 pluck_bright=0.15 pluck_pos=0.2 pickup=0.08 pick=0.15 pick_time=0.003 attack=0.001 decay=1 sustain=1 release=0.03
# A clean electric: an undriven triangle with a soft pick attack and a room.
inst gtr_clean synth bus=guitars gain=-14 pan=0.1 send=room:-16 wave=triangle stack=2 detune=3 spread=0.3 filter=lp cutoff=2000 keytrack=0.4 fenv=2 fattack=0.002 fdecay=0.25 fsustain=0.3 frelease=0.1 velcutoff=1.0 attack=0.002 decay=0.4 sustain=0.5 release=0.1
# Funk: a short, bright, clavinet-like pulse on the offbeats, panned left.
inst gtr_funk  synth bus=guitars gain=-13 pan=-0.2 send=room:-18 wave=pulse pw=0.17 filter=bp cutoff=1150 res=0.36 keytrack=0.7 fenv=1.8 fattack=0.001 fdecay=0.09 fsustain=0.2 frelease=0.05 velcutoff=1.0 drive=0.3 attack=0.001 decay=0.2 sustain=0.15 release=0.03
