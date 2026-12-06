# Game sound effects on the analog-style synth: UI blips, zaps, booms,
# risers and sweeps. Short, dry and centred, with a little room or echo
# where a sound asks for one. Include after desk.inc (it sends to room,
# echo and hall).

bus sfx gain=0 hpf=40

# A short triangle blip: the default "something happened".
inst sfx_blip    synth bus=sfx gain=-8 send=room:-22 wave=triangle attack=0.001 decay=0.07 sustain=0 release=0.03
# A menu move: a quiet, high pulse tick.
inst sfx_select  synth bus=sfx gain=-10 wave=pulse pw=0.25 pitchenv=4 pitchtime=0.02 attack=0.0005 decay=0.05 sustain=0 release=0.02
# Confirm: a square chirp that rises a fifth-and-a-bit as it sounds.
inst sfx_confirm synth bus=sfx gain=-9 send=room:-20 wave=square pitchenv=-7 pitchtime=0.05 attack=0.0005 decay=0.09 sustain=0 release=0.04
# Error: a low, harsh saw buzz with its top rolled off.
inst sfx_error   synth bus=sfx gain=-9 wave=saw filter=lp cutoff=900 res=0.2 drive=0.5 attack=0 decay=0.2 sustain=0 release=0.05
# Zap: a square dropping two octaves in 60 ms.
inst sfx_zap     synth bus=sfx gain=-8 send=room:-20 wave=square filter=lp cutoff=5200 res=0.2 pitchenv=24 pitchtime=0.06 attack=0.0005 decay=0.07 sustain=0 release=0.03
# Laser: a bandpassed saw that falls for a little longer than the zap.
inst sfx_laser   synth bus=sfx gain=-10 send=room:-18 wave=saw filter=bp cutoff=1800 res=0.3 keytrack=1 pitchenv=30 pitchtime=0.14 attack=0.0005 decay=0.16 sustain=0 release=0.03
# Boom: a driven sine swept down, with a sub under it.
inst sfx_boom    synth bus=sfx gain=-4 send=room:-16 wave=sine sub=0.3 pitchenv=24 pitchtime=0.12 drive=0.45 attack=0.001 decay=0.55 sustain=0 release=0.25
# Impact: a shorter, rounder thump than the boom, for hits on the player.
inst sfx_impact  synth bus=sfx gain=-6 send=room:-16 wave=sine pitchenv=18 pitchtime=0.09 drive=0.45 attack=0.001 decay=0.4 sustain=0 release=0.2
# Rise: a pulse climbing three octaves over 0.4 s, with a slow wobble.
inst sfx_rise    synth bus=sfx gain=-12 send=echo:-12 wave=pulse pw=0.2 pitchenv=-36 pitchtime=0.42 attack=0.01 decay=0.2 sustain=0.7 release=0.2 lfo1=sine:6:0.1 lfo1_pitch=15 drive=0.5
# Fall: a triangle dropping from high, the mirror of the rise.
inst sfx_fall    synth bus=sfx gain=-10 send=room:-18 wave=triangle pitchenv=24 pitchtime=0.35 attack=0 decay=0.35 sustain=0 release=0.1 drive=0.4
# Sweep: a detuned saw whose filter opens and closes.
inst sfx_sweep   synth bus=sfx gain=-12 send=room:-14 wave=saw stack=3 detune=10 spread=0.4 filter=lp cutoff=1600 res=0.35 keytrack=0.6 fenv=2.5 fattack=0.25 fdecay=0.35 fsustain=0.3 frelease=0.1 attack=0.01 decay=0.1 sustain=0.9 release=0.12
# Bell: two detuned sines with a long hall tail, for pickups and rewards.
inst sfx_bell    synth bus=sfx gain=-9 send=hall:-14 wave=sine stack=2 detune=4 attack=0.001 decay=0.55 sustain=0 release=0.35
# Coin: a pulse (an eighth-width) that jumps up a fifth and rings.
inst sfx_coin    synth bus=sfx gain=-10 send=echo:-14 wave=pulse pw=0.125 pitchenv=-12 pitchtime=0.07 attack=0 decay=0.2 sustain=0.2 release=0.05
# Click: a dry, 8 ms high-passed noise tick, the smallest sound here.
inst sfx_click   synth bus=sfx gain=-14 wave=noise filter=hp cutoff=4000 attack=0 decay=0.008 sustain=0 release=0.006
# Tick: a short driven pulse, for timers and counters.
inst sfx_tick    synth bus=sfx gain=-12 wave=pulse pw=0.25 attack=0 decay=0.03 sustain=0.1 release=0.04 drive=0.6
# Whoosh: bandpassed noise whose filter swells in and out.
inst sfx_whoosh  synth bus=sfx gain=-14 send=echo:-6 wave=noise filter=bp cutoff=800 res=0.3 fenv=3 fattack=0.42 fdecay=0.2 fsustain=0.5 attack=0.12 decay=0.2 sustain=0.2 release=0.22
