# Writes examples/guitar/solo.score: a 16-bar rock solo in A minor over
# Am F C G, to work on the guitar sound against.
L = []
def n(b, d, i, p, v, leg=False): L.append(f"note {b:g} {d:g} {i} {p} {v}" + (" legato" if leg else ""))
roots = [45, 41, 48, 43]                      # A2 F2 C3 G2
for bar in range(16):
    r = roots[bar % 4]; b0 = bar * 4
    last = bar == 15
    for e in range(8 if not last else 1):    # palm-muted eighths; the last bar rings
        t = b0 + e * 0.5
        inst, d, v = ("gtr_power", 4, 100) if last or e == 0 and bar % 4 == 0 else ("gtr_mute", 0.45, 92 - 6 * (e % 2))
        for up, s in ((0, 1), (7, .85), (12, .7)):
            n(t, d, inst, r + up, round(v * s))
        n(t, 4 if last else 0.45, "band_bass", r - 12, 96 if e % 2 == 0 else 84)
    # drums: kick 1 and 3 (and the and of 3), snare 2 and 4, eighth hats
    if not last:
        for k in (0, 2, 2.5): n(b0 + k, 0.4, "kit_kick", "A1", 110)
        for s in (1, 3): n(b0 + s, 0.3, "kit_snare", "G3", 104); n(b0 + s, 0.3, "kit_snare_wires", 60, 104)
        for e in range(8): n(b0 + e * 0.5, 0.15, "kit_hat", 60, 90 if e % 2 == 0 else 70)
    else:
        n(b0, 0.4, "kit_kick", "A1", 115); n(b0, 1.5, "kit_hat_open", 60, 100)

# The lead: (beat, beats, MIDI, velocity, bend semitones or 0, legato)
A4, C5, D5, E5, G5, A5, C6, D6, E6 = 69, 72, 74, 76, 79, 81, 84, 86, 88
G4, E4, D4 = 67, 64, 62
lead = [
 # bars 2-3: an opening phrase, the bend to E
 (8, 1, E5, 100, 0, 0), (9, .5, G5, 96, 0, 0), (9.5, .5, A5, 100, 0, 1), (10, 1.5, D5, 104, 2, 0),
 (11.5, .5, C5, 94, 0, 0), (12, .5, A4, 96, 0, 1), (12.5, .5, C5, 96, 0, 1), (13, 3, A4, 104, 0, 0),
 # bars 4-5: an answer, higher
 (16, .5, A5, 100, 0, 0), (16.5, .5, G5, 96, 0, 1), (17, .5, E5, 96, 0, 1), (17.5, .5, D5, 96, 0, 1),
 (18, 1, E5, 104, 2, 0), (19, 1, D5, 96, 0, 0), (20, .5, C5, 96, 0, 0), (20.5, .5, D5, 96, 0, 1),
 (21, 3, E5, 106, 0, 0),
 # bars 6-7: a repeated lick climbing
 *[(24 + i * .75, .5, p, 100, 0, 0) for i, p in enumerate([C6, A5, G5, C6, A5, G5, A5, E5])],
 (30, 2, A5, 110, 2, 0),
 # bars 8-9: the climax, bent and held
 (32, .5, C6, 104, 0, 0), (32.5, .5, D6, 104, 0, 1), (33, 2, E6, 112, 0, 0), (35, 1, D6, 104, 2, 0),
 (36, .5, C6, 100, 0, 0), (36.5, .5, A5, 100, 0, 1), (37, .5, G5, 100, 0, 1), (37.5, .5, A5, 100, 0, 1),
 (38, 2, C6, 108, 2, 0),
 # bars 10-11: sixteenth descents
 *[(40 + i * .25, .25, p, 96 + (8 if i % 4 == 0 else 0), 0, 1) for i, p in enumerate([E6, D6, C6, A5, D6, C6, A5, G5, C6, A5, G5, E5, A5, G5, E5, D5])],
 (44, 1, E5, 104, 2, 0), (45, 1, D5, 100, 0, 0), (46, 2, A4, 106, 0, 0),
 # bars 12-13: call back to the opening
 (48, 1, E5, 100, 0, 0), (49, .5, G5, 96, 0, 0), (49.5, .5, A5, 100, 0, 1), (50, 1.5, D5, 104, 2, 0),
 (51.5, .5, C5, 96, 0, 0), (52, 1, D5, 100, 0, 0), (53, 1, E5, 104, 0, 0), (54, 2, G5, 106, 2, 0),
 # bars 14-15: the last bend, resolved onto A
 (56, .5, A5, 104, 0, 0), (56.5, .5, C6, 104, 0, 1), (57, 1, D6, 110, 2, 0), (58, 1, C6, 104, 0, 0),
 (59, 1, A5, 104, 0, 0), (60, 4, A5, 110, 0, 0),
]
bends = []
for b, d, p, v, bend, leg in lead:
    n(b, d, "gtr_lead", p, v, bool(leg))
    if bend:   # pick the note, push the string up a tone over a quarter, hold, release at the end
        bends.append(f"ramp gtr_lead.pitch {b + .08:g} {b + .4:g} 0 {bend * 100} smooth")
        bends.append(f"ramp gtr_lead.pitch {b + d - .02:g} {b + d:g} {bend * 100} 0")

head = """score 1
title Solo in A minor
# A 16-bar rock solo over Am F C G, written to work on the guitar sound:
# a lead with bends, slides and vibrato over palm-muted power chords.
tempo 0 104
length 64
tail 3
seed 1
include @library/instruments/desk.inc
include @library/instruments/drumkit.inc
include @library/instruments/band.inc
include @library/instruments/guitars.inc

# The lead: one string at a time (mono), sliding between legato notes,
# vibrato after a quarter second, through its own hotter amp.
bus lead_amp gain=-6 amp=0.95 cab=4x12 hpf=110 send=echo:-14 send=hall:-18
inst gtr_lead synth bus=lead_amp gain=-2 pan=0.05 wave=pluck pluck_decay=9 pluck_bright=0.55 pluck_pos=0.12 pickup=0.08 pick=0.25 pick_time=0.004 mono=1 glide=0.04 attack=0.001 decay=1 sustain=1 release=0.08 lfo1=sine:5.6:0.3 lfo1_pitch=22
"""
open(__import__("os").path.join(__import__("os").path.dirname(__file__), "solo.score"), "w").write(head + "\n".join(bends + L) + "\n")
