# Writes examples/guitar/solo.score: a 16-bar rock solo in A minor over
# Am F C G, to work on the guitar sound against.
#
# Played, not quantised: every part is placed by a seeded generator, so the
# score is the same on every run. The lead sits a little behind the beat
# and wanders around it; strummed chords spread their strings; bends rise
# late and land a little flat before they settle; held notes get a vibrato
# that grows, at a rate that drifts; some phrases slide in from below.
# Pitch movement is written as ramps on the lead's pitch lane (cents).
import os
import random

TEMPO = 104
BEAT_S = 60 / TEMPO
rng = random.Random(7)


def ms(x):
    """Milliseconds as beats."""
    return x / 1000 / BEAT_S


def gauss_ms(sd, limit):
    return ms(max(-limit, min(limit, rng.gauss(0, sd))))


def vel(v, sd):
    return max(1, min(127, round(v + rng.gauss(0, sd))))


L = []      # notes
R = []      # pitch ramps on the lead


def n(b, d, i, p, v, leg=False):
    L.append((b, f"note {max(0, b):.4f} {d:.4f} {i} {p} {v}" + (" legato" if leg else "")))


def ramp(b0, b1, a, z, shape="smooth"):
    if b1 - b0 > 1e-4:
        R.append((b0, f"ramp gtr_lead.pitch {b0:.4f} {b1:.4f} {a:.0f} {z:.0f} {shape}"))


# The band: palm-muted eighths, the downbeat of each chord let ring.
roots = [45, 41, 48, 43]                      # A2 F2 C3 G2
for bar in range(16):
    r = roots[bar % 4]
    b0 = bar * 4
    last = bar == 15
    for e in range(8 if not last else 1):    # palm-muted eighths; the last bar rings
        t = b0 + e * 0.5
        ring = last or e == 0 and bar % 4 == 0
        inst, d = ("gtr_power", 4) if ring else ("gtr_mute", 0.45)
        base = 100 if ring else (94 if e % 4 == 0 else 90 if e % 2 == 0 else 84)
        # A hand a little behind on the offbeats; a downstroke crosses the
        # strings low to high, wider when the chord is let ring.
        at = t + gauss_ms(3, 8) + (ms(3) if e % 2 else 0)
        v = vel(base, 3)
        spread = ms(rng.uniform(6, 10) if ring else rng.uniform(1.5, 3))
        for k, (up, s) in enumerate(((0, 1), (7, .85), (12, .7))):
            n(at + k * spread, d - k * spread, inst, r + up, round(v * s))
        n(t + gauss_ms(4, 10), (4 if last else 0.45) + gauss_ms(5, 10) * (not last),
          "band_bass", r - 12, vel(96 if e % 2 == 0 else 84, 3))
    # drums: kick 1 and 3 (and the and of 3), snare 2 and 4, eighth hats
    if not last:
        for k in (0, 2, 2.5):
            n(b0 + k + gauss_ms(2, 5), 0.4, "kit_kick", "A1", vel(110, 3))
        for s in (1, 3):
            t, v = b0 + s + gauss_ms(2, 5) + ms(4), vel(104, 3)   # the backbeat laid back
            n(t, 0.3, "kit_snare", "G3", v)
            n(t, 0.3, "kit_snare_wires", 60, v)
        for e in range(8):
            n(b0 + e * 0.5 + gauss_ms(3, 8), 0.15, "kit_hat", 60, vel(90 if e % 2 == 0 else 68, 5))
    else:
        n(b0, 0.4, "kit_kick", "A1", 115)
        n(b0, 1.5, "kit_hat_open", 60, 100)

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


def vibrato(t0, t1, centre, depth, down=False):
    """Half-cycle ramps from t0 to t1 around `centre` cents: a guitarist's
    vibrato pushes the string up from the note (or, on a bend, lets it
    down from the bent pitch), growing over the first cycles, at a rate
    that drifts. Ends back on `centre`."""
    rate = rng.uniform(5.2, 6.0)
    t, k, prev = t0, 0, centre
    while True:
        half = ms(500 / rate)
        if t + 2 * half > t1:
            break
        grow = min(1.0, 0.45 + 0.2 * k)
        peak = centre + (-1 if down else 1) * depth * grow * rng.uniform(0.85, 1.1)
        ramp(t, t + half, prev, peak)
        ramp(t + half, t + 2 * half, peak, centre)
        prev = centre
        t += 2 * half
        k += 1
        rate = max(4.8, min(6.4, rate + rng.gauss(0, 0.15)))


starts = []
for i, (b, d, p, v, bend, leg) in enumerate(lead):
    # Behind the beat, wandering; fast legato runs are held tighter.
    shift = ms(6) + (gauss_ms(3, 6) if leg and d <= .25 else gauss_ms(7, 16))
    starts.append(b + shift)

for i, (b, d, p, v, bend, leg) in enumerate(lead):
    t0 = starts[i]
    nxt = starts[i + 1] if i + 1 < len(lead) else t0 + d
    t1 = min(t0 + d, nxt)                     # the pitch lane is free until the next note
    n(t0, d, "gtr_lead", p, vel(v, 4), bool(leg))
    rest_before = i == 0 or lead[i - 1][0] + lead[i - 1][1] < b - 0.25
    if bend:
        # The string is picked, then pushed: late, not instant, landing a
        # touch flat and pulled up to pitch; held, it is shaken by
        # letting the bend down a little; let go just before the next note.
        target = bend * 100
        b0 = t0 + ms(rng.uniform(40, 90))
        b1 = b0 + ms(rng.uniform(110, 190))
        land = target - rng.uniform(8, 22)
        ramp(b0, b1, 0, land)
        s1 = b1 + ms(rng.uniform(60, 100))
        ramp(b1, s1, land, target - 3)
        rel = max(s1, t1 - ms(rng.uniform(50, 80)))
        if rel - s1 > ms(350):
            ramp(s1, s1 + ms(120), target - 3, target - 3, "lin")
            vibrato(s1 + ms(120), rel, target - 3, rng.uniform(30, 45), down=True)
        ramp(rel, t1, target - 3, 0)
    elif d >= .75:
        if rest_before and rng.random() < 0.5:
            # Slid into from a tone or so below.
            s = t0 + ms(rng.uniform(45, 75))
            ramp(t0, s, -rng.uniform(150, 220), 0)
        start = t0 + ms(rng.uniform(170, 280))
        vibrato(start, t1 - ms(20), 0, rng.uniform(22, 38) * (1.3 if d >= 2 else 1.0))
    elif rest_before and d >= .5 and rng.random() < 0.4:
        ramp(t0, t0 + ms(rng.uniform(40, 60)), -rng.uniform(100, 180), 0)

head = """score 1
title Solo in A minor
# A 16-bar rock solo over Am F C G, written to work on the guitar sound:
# a lead with bends, slides and vibrato over palm-muted power chords.
# Generated by compose_solo.py, which places every note as played.
tempo 0 104
length 64
tail 3
seed 1
include @library/instruments/desk.inc
include @library/instruments/drumkit.inc
include @library/instruments/band.inc
include @library/instruments/guitars.inc

# The lead: one string at a time (mono), sliding between legato notes,
# through its own hotter amp. Its bends and vibrato are the ramps below.
bus lead_amp gain=-6 amp=0.95 cab=4x12 hpf=110 send=echo:-14 send=hall:-18
inst gtr_lead synth bus=lead_amp gain=-2 pan=0.05 wave=pluck pluck_decay=9 pluck_bright=0.55 pluck_pos=0.12 pickup=0.08 pick=0.25 pick_time=0.004 mono=1 glide=0.04 attack=0.001 decay=1 sustain=1 release=0.08
"""
body = [line for _, line in sorted(R, key=lambda x: x[0])] + [line for _, line in sorted(L, key=lambda x: x[0])]
with open(os.path.join(os.path.dirname(os.path.abspath(__file__)), "solo.score"), "w") as f:
    f.write(head + "\n".join(body) + "\n")
