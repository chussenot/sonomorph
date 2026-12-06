# Synthesised voices: vowel-ish pads and a breathy air, on the analog-style
# synth. Not sung, and not sampled: the filter's band-pass is the vowel.
# Include after desk.inc (they send to its spaces).

bus voices gain=0 hpf=120

# "Ooh": a band-pass saw, low in resonance, with a slow, gentle vibrato.
inst voice_ooh synth bus=voices gain=-13 send=hall:-10 wave=saw stack=2 detune=6 spread=0.3 filter=bp cutoff=600 res=0.25 keytrack=0.2 attack=0.25 decay=0.4 sustain=0.8 release=0.5 lfo1=sine:5.0:0.5 lfo1_pitch=6
# "Aah": the same voice opened higher, with a little more vibrato and a long tail.
inst voice_aah synth bus=voices gain=-13 send=hall:-9 send=long:-14 wave=saw stack=2 detune=8 spread=0.4 filter=bp cutoff=900 res=0.3 keytrack=0.2 attack=0.35 decay=0.5 sustain=0.8 release=0.6 lfo1=sine:5.3:0.6 lfo1_pitch=5
# "Air": band-passed noise, a breath under the voices.
inst voice_air synth bus=voices gain=-18 send=hall:-10 wave=noise filter=bp cutoff=2400 res=0.35 keytrack=0 attack=0.6 decay=0.4 sustain=0.7 release=0.8
