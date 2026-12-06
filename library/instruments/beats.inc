# The dance palette: acid bass, a reese, an 808 sub, supersaws, plucks,
# a wobble, an arpeggio and a pumped pad, all on the analog-style synth.
# Include after desk.inc (it sends to room, stage, hall, long and echo).
#
# The 808 and the reese want the low end: keep their notes below C3.
# The wobble's cutoff moves on its LFO: hold a note for the full sweep.

bus beats gain=-1 hpf=28

# A squelchy mono acid line: a ladder saw with a resonant, plucked filter.
# Overlap two notes and the second glides in (the 303's slide).
inst acid_bass   synth bus=beats gain=-8 wave=saw filter=ladder cutoff=180 res=0.6 keytrack=0.4 fenv=3 fattack=0.001 fdecay=0.18 fsustain=0.1 frelease=0.08 velcutoff=1.0 drive=0.35 attack=0.002 decay=0.2 sustain=0.6 release=0.05 glide=0.04 mono=1
# A reese: three detuned saws and a sub, moving slowly under a low filter.
inst reese_bass  synth bus=beats gain=-9 send=room:-20 wave=saw stack=3 detune=14 spread=0.2 sub=0.4 filter=lp cutoff=500 res=0.2 keytrack=0.3 attack=0.01 decay=0.3 sustain=0.9 release=0.15
# An 808: a sine that drops out of its attack, long and round.
inst bass_808    synth bus=beats gain=-6 wave=sine pitchenv=14 pitchtime=0.06 drive=0.2 attack=0.001 decay=0.9 sustain=0 release=0.1
# A supersaw lead: five saws spread wide, with a hall and echo tail.
inst supersaw    synth bus=beats gain=-14 send=hall:-10 send=echo:-16 wave=saw stack=5 detune=18 spread=0.9 filter=lp cutoff=2400 res=0.1 keytrack=0.4 attack=0.02 decay=0.5 sustain=0.7 release=0.4
# A short plucked pulse, doubled and detuned, with a filter pluck.
inst pluck       synth bus=beats gain=-11 pan=0.18 send=echo:-9 send=stage:-13 wave=pulse pw=0.3 stack=2 detune=5 spread=0.45 filter=lp cutoff=650 res=0.4 keytrack=0.55 fenv=2.4 fattack=0.001 fdecay=0.1 fsustain=0 frelease=0.05 velcutoff=0.9 attack=0.001 decay=0.17 sustain=0.15 release=0.05
# A wobble bass: a resonant saw whose cutoff swings at 4 Hz.
inst wobble      synth bus=beats gain=-12 wave=saw filter=lp cutoff=700 res=0.5 keytrack=0.3 attack=0.005 decay=0.3 sustain=0.8 release=0.1 lfo1=sine:4:0 lfo1_cutoff=0.8
# A fast saw arpeggio: its filter opens on each note.
inst arp         synth bus=beats gain=-14 send=echo:-12 wave=saw filter=lp cutoff=2200 res=0.15 keytrack=0.5 fenv=2.4 fattack=0.001 fdecay=0.08 fsustain=0.1 frelease=0.04 velcutoff=0.9 attack=0.001 decay=0.1 sustain=0.1 release=0.05
# A pad that breathes: a saw pad with a slow triangle LFO on its amplitude.
inst pad_pumped  synth bus=beats gain=-13 send=hall:-7 send=long:-14 wave=saw stack=5 detune=13 spread=0.85 filter=lp cutoff=950 res=0.1 keytrack=0.3 attack=0.5 decay=0.8 sustain=0.85 release=1.2 lfo1=triangle:0.25:0 lfo1_amp=0.5
