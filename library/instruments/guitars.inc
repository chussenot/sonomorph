# Guitar stand-ins on the analog-style synth: a distorted power chord, a
# palm mute, a clean electric and a funk stab. The synth has no sampled
# guitar; these are the nearest it comes. Include after desk.inc (they
# send to its spaces).

bus guitars gain=-2 hpf=80 peak=2200:0.7:1.5

# Power chords: a driven pair of pulses, a fifth's width of detune.
inst gtr_power synth bus=guitars gain=-16 send=room:-14 wave=pulse pw=0.5 stack=2 detune=8 spread=0.6 drive=0.85 filter=lp cutoff=1700 res=0.25 keytrack=0.2 fenv=1.5 fattack=0.001 fdecay=0.06 fsustain=0.3 attack=0.001 decay=0.09 sustain=0.45 release=0.03
# Palm mute: the same drive, closed in 50 ms, so the chord chugs.
inst gtr_mute  synth bus=guitars gain=-15 wave=pulse pw=0.5 stack=2 detune=8 spread=0.6 drive=0.85 filter=lp cutoff=1100 res=0.2 keytrack=0.2 fenv=1.2 fattack=0.001 fdecay=0.03 fsustain=0 attack=0.001 decay=0.05 sustain=0.2 release=0.02
# A clean electric: an undriven triangle with a soft pick attack and a room.
inst gtr_clean synth bus=guitars gain=-14 pan=0.1 send=room:-16 wave=triangle stack=2 detune=3 spread=0.3 filter=lp cutoff=2000 keytrack=0.4 fenv=2 fattack=0.002 fdecay=0.25 fsustain=0.3 frelease=0.1 velcutoff=1.0 attack=0.002 decay=0.4 sustain=0.5 release=0.1
# Funk: a short, bright, clavinet-like pulse on the offbeats, panned left.
inst gtr_funk  synth bus=guitars gain=-13 pan=-0.2 send=room:-18 wave=pulse pw=0.17 filter=bp cutoff=1150 res=0.36 keytrack=0.7 fenv=1.8 fattack=0.001 fdecay=0.09 fsustain=0.2 frelease=0.05 velcutoff=1.0 drive=0.3 attack=0.001 decay=0.2 sustain=0.15 release=0.03
