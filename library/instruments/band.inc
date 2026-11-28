# The band: a rhythm section's bass and keyboards on the analog-style
# synth. The library has no sampled piano, electric bass or clavinet;
# these are the nearest the synth comes, and say so in their names'
# comments. Include after desk.inc (they send to its spaces).

bus bass gain=-4 hpf=30 comp=-12:3:0.006:0.1:1.5
bus keys gain=0 hpf=110 peak=2600:0.8:1.5

# A fingered-bass stand-in: a mono pulse over a sub, with a short glide.
# Overlap two notes and the second slides in; leave a gap and it plucks.
inst band_bass       synth bus=bass gain=-6 wave=pulse pw=0.42 sub=0.45 filter=lp cutoff=260 res=0.18 keytrack=0.45 fenv=2.2 fattack=0.002 fdecay=0.2 fsustain=0.2 frelease=0.1 velcutoff=1.0 drive=0.2 attack=0.003 decay=0.3 sustain=0.75 release=0.06 mono=1 glide=0.025
# "Piano": a struck triangle body, and a sine tine to layer an octave above
# its top notes. An electric-piano colour, not a grand. Velocity opens it.
inst band_piano      synth bus=keys gain=-8 pan=-0.12 send=stage:-11 send=hall:-16 wave=triangle stack=2 detune=3 spread=0.3 filter=lp cutoff=1000 res=0.05 keytrack=0.6 fenv=2.4 fattack=0.001 fdecay=0.45 fsustain=0.1 frelease=0.2 velcutoff=1.5 attack=0.002 decay=1.5 sustain=0 release=0.22
inst band_piano_tine synth bus=keys gain=-17 pan=-0.12 send=stage:-10 send=hall:-14 wave=sine attack=0.001 decay=0.4 sustain=0 release=0.2
# Clavinet-like: a narrow pulse through a resonant band-pass, very short.
# Sixteenths with ghost notes (velocity under 70) are what it is for.
inst band_clav       synth bus=keys gain=-9 pan=0.32 send=room:-13 wave=pulse pw=0.17 filter=bp cutoff=1150 res=0.36 keytrack=0.7 fenv=1.8 fattack=0.001 fdecay=0.09 fsustain=0.2 frelease=0.05 velcutoff=1.0 drive=0.3 attack=0.001 decay=0.2 sustain=0.15 release=0.03
# Synth-brass stabs: short chords, three or four notes around C5.
inst band_stab       synth bus=keys gain=-12 pan=-0.3 send=room:-10 send=echo:-18 wave=saw stack=3 detune=11 spread=0.6 filter=lp cutoff=1300 res=0.15 keytrack=0.4 fenv=2.0 fattack=0.002 fdecay=0.13 fsustain=0.3 frelease=0.08 velcutoff=0.8 attack=0.003 decay=0.2 sustain=0.55 release=0.09
