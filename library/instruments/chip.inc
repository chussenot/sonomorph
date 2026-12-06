# The 8-bit chip: pulse leads, a triangle bass and a noise kit, the sound
# of a console's sound chip. Pulse width is the timbre: 12.5% is thin and
# nasal, 50% is a square. Include after desk.inc (it sends to room and
# echo).

bus chip gain=0

# Three pulse leads: the thinnest, the reedy quarter, and the square.
inst chip_lead_12 synth bus=chip gain=-12 send=echo:-14 wave=pulse pw=0.125 drive=0.4 filter=lp cutoff=4500 keytrack=0.3 attack=0.002 decay=0.1 sustain=0.6 release=0.04
inst chip_lead_25 synth bus=chip gain=-13 send=room:-16 wave=pulse pw=0.25 drive=0.55 filter=lp cutoff=3800 res=0.15 keytrack=0.3 attack=0.002 decay=0.12 sustain=0.7 release=0.05
inst chip_lead_50 synth bus=chip gain=-14 send=room:-18 wave=pulse pw=0.5 drive=0.4 filter=lp cutoff=4000 keytrack=0.3 attack=0.002 decay=0.12 sustain=0.6 release=0.05
# The triangle bass: round, with no harmonics to fight the lead.
inst chip_bass    synth bus=chip gain=-7 wave=triangle drive=0.3 filter=lp cutoff=900 keytrack=0.2 attack=0.001 decay=0.1 sustain=0.8 release=0.03
# A narrow, quiet pulse for fast arpeggios: it sits behind the lead.
inst chip_arp     synth bus=chip gain=-18 pan=-0.3 send=room:-16 wave=pulse pw=0.125 filter=hp cutoff=600 attack=0.001 decay=0.07 sustain=0 release=0.04
# The kit: a pitch-dropped sine kick, a noise snare, and a noise hat.
inst chip_kick    synth bus=chip gain=-7 wave=sine pitchenv=20 pitchtime=0.03 drive=0.5 attack=0.0005 decay=0.13 sustain=0 release=0.03
inst chip_snare   synth bus=chip gain=-12 send=room:-12 wave=noise filter=bp cutoff=2200 res=0.2 keytrack=0 drive=0.4 attack=0.0005 decay=0.09 sustain=0 release=0.05
inst chip_hat     synth bus=chip gain=-16 pan=0.2 wave=noise filter=hp cutoff=8000 keytrack=0 attack=0.0003 decay=0.025 sustain=0 release=0.015
