#!/usr/bin/env python3
"""Fermata-0.2B-v1 -> Sonomorph .score

Two stages, so the slow one (sampling on CPU) runs once:

  generate  sample a token stream from the model (transformers, CPU)
  convert   decode the bar-major REMI+ tokens and print a .score

The model ships no codec. The grammar below was read off the vocabulary
and the model's own output:

  <BOS> GENRE ENSEMBLE TEMPO KEY METER <PLAN> {<TRACK_gm>|<DRUM_TRACK>}* <PLAN_END>
  ( <BAR> ( <TRK_i> ( <BEAT_q> <SUBPOS_t> {<PITCH_p>|<DRUM_NOTE_k>} <DURATION_t> <VELOCITY_v> )* )* )* <EOS>

BEAT is a quarter note inside the bar, SUBPOS and DURATION are ticks at
24 per quarter, VELOCITY is one of 16 bins, TRK_i indexes the plan.
"""
import argparse
import glob
import json
import os
import re
import sys

TPQ = 24

# ---------------------------------------------------------------- generate


def generate(a):
    import torch
    from transformers import AutoModelForCausalLM, StoppingCriteria

    vocab = json.load(open(f"{a.model}/tokenizer/vocab.json"))
    inv = {i: t for t, i in vocab.items()}
    plan = " ".join("<DRUM_TRACK>" if t == "drums" else f"<TRACK_{int(t)}>" for t in a.tracks.split(","))
    # The prompt ends on <BAR> <TRK_0>: left to itself after <PLAN_END> the
    # model sometimes opens mid-bar, with no <BAR> and no <TRK>.
    prompt = (f"<BOS> <GENRE_{a.genre}> <ENSEMBLE_{a.ensemble}> <TEMPO_{a.tempo}> <KEY_{a.key}> "
              f"<METER_{a.meter}> <PLAN> {plan} <PLAN_END> <BAR> <TRK_0>").split()
    missing = [t for t in prompt if t not in vocab]
    if missing:
        sys.exit(f"not in the vocabulary: {missing}")

    # The <BPE_n> ids were never trained (model card, known issues), and the
    # task tokens have no place in a plain generation.
    banned = [i for t, i in vocab.items()
              if t.startswith("<BPE_") or t in ("<PAD>", "<BOS>", "<MASK>", "<INFILL>", "<CONTINUE>")]
    bar = vocab["<BAR>"]

    class Bars(StoppingCriteria):
        """Stop on the <BAR> that would open bar a.bars + 1."""
        def __call__(self, ids, scores, **kw):
            return bool((ids[0] == bar).sum() > a.bars)

    torch.set_num_threads(a.threads)
    torch.manual_seed(a.seed)
    model = AutoModelForCausalLM.from_pretrained(a.model, dtype=torch.float32).eval()
    ids = torch.tensor([[vocab[t] for t in prompt]])
    room = model.config.max_position_embeddings - ids.shape[1]
    out = model.generate(
        ids, max_new_tokens=min(a.max_tokens, room), do_sample=True,
        temperature=a.temperature, top_k=a.top_k, repetition_penalty=a.repetition_penalty,
        suppress_tokens=banned, stopping_criteria=[Bars()], pad_token_id=vocab["<PAD>"],
        eos_token_id=vocab["<EOS>"])
    tokens = [inv[i] for i in out[0].tolist()]
    open(a.out, "w").write(" ".join(tokens) + "\n")
    print(f"{len(tokens)} tokens, {tokens.count('<BAR>')} <BAR>, "
          f"{'EOS' if tokens[-1] == '<EOS>' else 'no EOS'} -> {a.out}", file=sys.stderr)


# ------------------------------------------------------------------ decode


def decode(tokens):
    """Tokens -> (header, plan, notes, bars). A note is
    (start in quarters, length in quarters, track, pitch, velocity bin)."""
    head = {"tempo": 120, "meter": "4/4", "key": "0:none", "genre": "unknown", "ensemble": "other"}
    plan, notes = [], []
    i = 0
    while i < len(tokens) and tokens[i] != "<PLAN_END>":
        t = tokens[i][1:-1]
        if t.startswith("TRACK_"):
            plan.append(int(t[6:]))
        elif t == "DRUM_TRACK":
            plan.append("drums")
        else:
            for k in ("TEMPO", "METER", "KEY", "GENRE", "ENSEMBLE"):
                if t.startswith(k + "_"):
                    head[k.lower()] = t[len(k) + 1:]
        i += 1
    num, den = head["meter"].split("/")
    bar_len = sum(int(n) for n in num.split("+")) * 4.0 / int(den)

    bar, trk, beat, sub, pitch, dur = -1, 0, 0, 0, None, None
    for t in tokens[i + 1:]:
        m = re.fullmatch(r"<([A-Z_]+?)_?(-?\d+)?>", t)
        if not m:
            continue
        kind, n = m.group(1), int(m.group(2)) if m.group(2) else None
        if kind == "BAR":
            bar, trk, beat, sub = bar + 1, 0, 0, 0
        elif kind == "EOS":
            break
        elif kind == "TRK":
            trk, beat, sub = n, 0, 0
        elif kind == "BEAT":
            beat, sub = n, 0
        elif kind == "SUBPOS":
            sub = n
        elif kind in ("PITCH", "DRUM_NOTE"):
            pitch = n
        elif kind == "DURATION":
            dur = n
        elif kind == "VELOCITY" and pitch is not None and dur and trk < len(plan):
            start = max(bar, 0) * bar_len + beat + sub / TPQ
            notes.append((start, dur / TPQ, trk, pitch, n))
            pitch = dur = None
    return head, plan, notes, bar + 1, bar_len


# --------------------------------------------------- General MIDI -> library

# (low, high) the instrument sounds in; a note outside is moved by octaves.
RANGES = {
    "strings_high": (52, 89), "strings_mid": (45, 89), "strings_low": (33, 80), "strings_bass": (25, 62),
    "strings_high_pizz": (52, 89), "strings_low_pizz": (33, 80), "strings_mid_trem": (45, 89),
    "brass_horns": (30, 80), "brass_trumpets": (50, 87), "brass_trombones": (31, 68), "brass_low": (26, 65),
    "timpani": (39, 57),
    "gtr_power": (40, 76), "gtr_mute": (40, 70), "gtr_clean": (40, 88), "gtr_funk": (45, 84),
    "voice_ooh": (43, 81), "voice_aah": (43, 81), "voice_air": (48, 84),
}
INCLUDE = {"strings": "orchestra", "brass": "orchestra", "timpani": "orchestra", "synth": "electronic",
           "electronic": "electronic", "kit": "drumkit", "band": "band", "gtr": "guitars", "voice": "voices"}

# The sampled palettes of the sonosamples repository, used with --sonosamples:
# GM program -> instrument. Ranges and palettes are read from the checkout.
SAMPLED = {
    0: "piano", 1: "piano", 2: "piano", 3: "piano_upright", 4: "fm_piano", 5: "fm_piano",
    6: "harpsichord", 7: "fm_clav", 8: "glockenspiel", 9: "glockenspiel", 10: "glockenspiel",
    11: "vibraphone", 12: "marimba", 13: "xylophone", 14: "tubular_bells", 15: "dan_tranh",
    16: "organ", 17: "organ", 18: "organ", 19: "organ", 20: "organ_soft", 21: "harmonica",
    22: "harmonica", 23: "organ_soft", 40: "violin_solo", 46: "harp", 59: "trumpet_muted",
    64: "saxello", 65: "saxello", 66: "sax_tenor", 67: "sax_tenor", 68: "oboe", 69: "oboe",
    70: "bassoon", 71: "clarinet", 72: "piccolo", 73: "flute", 74: "recorder", 75: "flute",
    76: "ocarina", 77: "flute", 78: "ocarina", 79: "ocarina", 107: "dan_tranh", 108: "kalimba",
    112: "glockenspiel",
}
# Filled by load_sonosamples: instrument -> palette file, for the includes.
SAMPLED_INC = {}


def load_sonosamples(root):
    """Read each palette's instruments and the key range its map covers."""
    for inc in sorted(glob.glob(os.path.join(root, "instruments", "*.inc"))):
        for line in open(inc):
            w = line.split()
            if len(w) < 3 or w[0] != "inst":
                continue
            SAMPLED_INC[w[1]] = inc
            sfz = next((x[4:] for x in w if x.startswith("sfz=")), None)
            if sfz:
                text = open(os.path.join(os.path.dirname(inc), sfz)).read()
                lo = [int(k) for k in re.findall(r"lokey=(\d+)", text)]
                hi = [int(k) for k in re.findall(r"hikey=(\d+)", text)]
                if lo and hi:
                    RANGES.setdefault(w[1], (min(lo), max(hi)))


def score_path(path, score):
    """A path as the score at `score` should write it: an absolute one as
    given, a relative one (to the working directory) made relative to the
    score's own directory, where the renderer resolves it."""
    if os.path.isabs(path):
        return path
    return os.path.relpath(path, os.path.dirname(os.path.abspath(score)))


# Played as power chords (root, fifth, octave): the amp distorts them together.
POWER = {"gtr_power", "gtr_mute"}


def by_register(pitch, table):
    for floor, name in table:
        if pitch >= floor:
            return name
    return table[-1][1]


STRINGS = [(60, "strings_high"), (48, "strings_mid"), (36, "strings_low"), (0, "strings_bass")]
BRASS = [(64, "brass_trumpets"), (50, "brass_horns"), (38, "brass_trombones"), (0, "brass_low")]
PIZZ = [(55, "strings_high_pizz"), (0, "strings_low_pizz")]


def instrument(program, pitch):
    """The library instrument nearest a GM program. The library is an
    orchestra and a synth: a guitar, a piano or a flute is a stand-in."""
    p = program
    if SAMPLED_INC and SAMPLED.get(p) in SAMPLED_INC:
        return SAMPLED[p]
    if p <= 7:   return "band_piano"
    if p <= 15:  return "synth_glass"          # chromatic percussion
    if p <= 23:  return "synth_pad"            # organs
    if p == 28:  return "gtr_mute"             # muted
    if p <= 27 or p == 31: return "gtr_clean"  # nylon, steel, jazz, clean; harmonics
    if p <= 30:  return "gtr_power"            # overdrive, distortion
    if p <= 37:  return "band_bass"
    if p <= 39:  return "synth_bass"
    if p == 40:  return "strings_high"
    if p == 41:  return "strings_mid"
    if p == 42:  return "strings_low"
    if p == 43:  return "strings_bass"
    if p == 44:  return "strings_mid_trem"
    if p == 45:  return by_register(pitch, PIZZ)
    if p == 46:  return "synth_glass"          # harp
    if p == 47:  return "timpani"
    if p <= 51:  return by_register(pitch, STRINGS)
    if p == 52:  return "voice_aah"
    if p == 53:  return "voice_ooh"
    if p == 54:  return "voice_air"
    if p == 55:  return "synth_pad"            # orchestra hit
    if p in (56, 59): return "brass_trumpets"
    if p == 57:  return "brass_trombones"
    if p == 58:  return "brass_low"
    if p == 60:  return "brass_horns"
    if p <= 63:  return by_register(pitch, BRASS)
    if p <= 87:  return "synth_lead"           # reeds, pipes, synth leads
    if p <= 95:  return "synth_pad"
    if p <= 103: return "synth_glass"
    return "synth_sequence"


# GM percussion key -> [(instrument, pitch, length in beats, velocity scale)]
def drum(key):
    if "ac_kit" in SAMPLED_INC:               # the sampled kits play GM keys as they are
        if key in (35, 36):  return [("ac_kick", "A1", 0.4, 1.0)]
        if key in (37, 38, 40, 42, 44, 45, 46, 47, 49, 51): return [("ac_kit", str(key), 1.0, 1.0)]
        if key in (41, 43): return [("ac_kit", "45", 1.0, 1.0)]
        if key in (48, 50): return [("ac_kit", "47", 1.0, 1.0)]
        if key in (52, 55, 57): return [("ac_kit", "49", 1.5, 0.9)]
        if key in (53, 59): return [("ac_kit", "51", 1.0, 0.8)]
        if key == 39:    return [("kit_clap", "60", 0.3, 1.0)]
        if key in (54, 56, 60, 61, 62, 63, 64, 70, 73, 74, 75, 76, 81, 83, 84):
            return [("hand_percussion", str(key), 1.0, 1.0)]
        return [("hand_percussion", "70", 0.5, 0.8)]
    if key in (35, 36):      return [("kit_kick", "A1", 0.4, 1.0)]
    if key in (38, 40):      return [("kit_snare", "G3", 0.3, 1.0), ("kit_snare_wires", "60", 0.3, 1.0)]
    if key == 37:            return [("kit_snare_wires", "60", 0.12, 0.7)]       # side stick
    if key == 39:            return [("kit_clap", "60", 0.3, 1.0)]
    if key in (42, 44):      return [("kit_hat", "60", 0.15, 1.0)]
    if key == 46:            return [("kit_hat_open", "60", 0.4, 1.0)]
    if key in (41, 43, 45, 47, 48, 50):                                           # toms, low to high
        return [("kit_tom", str({41: 41, 43: 45, 45: 48, 47: 52, 48: 55, 50: 59}[key]), 0.35, 1.0)]
    if key in (49, 52, 55, 57): return [("kit_hat_open", "60", 1.5, 0.9)]         # crashes
    if key in (51, 53, 59):  return [("kit_hat", "60", 0.25, 0.8)]                # rides
    return [("kit_shaker", "60", 0.2, 0.8)]                                       # everything else


GM_KEYS = [0, 2, 4, 5, 7, 9, 11]
MODES = {"major": 0, "lydian": 3, "mixolydian": 4, "dorian": 1, "minor": 5, "phrygian": 2}


def in_key_ratio(head, plan, notes):
    k, mode = head["key"].split(":")
    if mode not in MODES:
        return None
    tonic = (int(k) * 7) % 12                       # the major key with k sharps
    scale = {(tonic + s) % 12 for s in GM_KEYS}
    pitched = [n for n in notes if plan[n[2]] != "drums"]
    return sum((n[3] % 12) in scale for n in pitched) / len(pitched) if pitched else None


def concert_shift(head, plan, notes):
    """Semitones to add to each track to reach concert pitch. The model
    learned from MusicXML, where a transposing instrument keeps its written
    pitch: a B flat trumpet comes out a tone above the strings it doubles.
    Nothing in the tokens says so, so a track is moved by a usual
    transposition only where that puts clearly more of its notes in the key."""
    k, mode = head["key"].split(":")
    shifts = {}
    if mode not in MODES:
        return shifts
    scale = {((int(k) * 7) % 12 + s) % 12 for s in GM_KEYS}
    for trk, prog in enumerate(plan):
        ns = [n[3] for n in notes if n[2] == trk]
        if prog == "drums" or len(ns) < 8:
            continue
        fit = {sh: sum((p + sh) % 12 in scale for p in ns) / len(ns) for sh in (0, -2, -7, -9)}
        best = max(fit, key=fit.get)
        if fit[best] - fit[0] >= 0.2:
            shifts[trk] = best
    return shifts


def fold(pitch, name):
    lo, hi = RANGES.get(name, (0, 127))
    while pitch < lo:
        pitch += 12
    while pitch > hi:
        pitch -= 12
    return pitch


def beats(x):
    return f"{x:.4f}".rstrip("0").rstrip(".") or "0"


def convert(a):
    if a.sonosamples:
        load_sonosamples(os.path.abspath(a.sonosamples))
    tokens = open(a.tokens).read().split()
    head, plan, notes, bars, bar_len = decode(tokens)
    if tokens[-1] != "<EOS>" and not a.keep_last_bar:
        # Cut off by the token budget or by the bar count: the last bar is
        # either unfinished or one too many.
        bars -= 1
    length = bars * bar_len
    notes = [n for n in notes if n[0] < length]

    shifts = {} if a.written_pitch else concert_shift(head, plan, notes)
    notes = [(s, d, t, p + shifts.get(t, 0) if plan[t] != "drums" else p, v) for s, d, t, p, v in notes]

    lines, used, per_track = [], set(), {}
    for start, dur, trk, pitch, vbin in sorted(notes):
        vel = min(127, 7 + vbin * 8)
        if plan[trk] == "drums":
            # Known issue of this checkpoint: drum keys are one too high.
            for name, p, d, scale in drum(pitch - 1):
                lines.append(f"note {beats(start)} {beats(d)} {name} {p} {max(1, round(vel * scale))}")
                used.add(name)
        else:
            name = instrument(plan[trk], pitch)
            dur = min(dur, length - start + bar_len)      # a runaway duration
            root = fold(pitch, name)
            lines.append(f"note {beats(start)} {beats(dur)} {name} {root} {vel}")
            if name in POWER:   # a power chord: the fifth and the octave above, softer
                for up, scale in ((7, 0.85), (12, 0.7)):
                    lines.append(f"note {beats(start)} {beats(dur)} {name} {root + up} {round(vel * scale)}")
            used.add(name)
        per_track[trk] = per_track.get(trk, 0) + 1

    lib = {u for u in used if u not in SAMPLED_INC}
    # Recorded cabinets: sonosamples re-voices guitars.inc's amp bus; the
    # include must follow guitars.inc, so it goes after the palettes.
    cabinets = []
    if a.cabinets and any(INCLUDE[u.split("_")[0]] == "guitars" for u in lib):
        inc = os.path.join(a.cabinets, "instruments", "guitar_cabinets.inc")
        if not os.path.exists(inc):
            sys.exit(f"--cabinets: no {inc}")
        cabinets = [f"include {score_path(inc, a.out)}"]
    includes = ["desk"] + [f for f in ("orchestra", "electronic", "drumkit", "band", "guitars", "voices")
                           if any(INCLUDE[u.split("_")[0]] == f for u in lib)]
    sampled = sorted({SAMPLED_INC[u] for u in used if u in SAMPLED_INC})
    ratio = in_key_ratio(head, plan, notes)
    out = [
        "score 1",
        f"title {a.title}",
        f"# Generated by haster/Fermata-0.2B-v1 (Apache-2.0), decoded by fermata2score.py.",
        f"# Prompt: genre={head['genre']} ensemble={head['ensemble']} key={head['key']} "
        f"meter={head['meter']} plan={','.join(map(str, plan))}",
        f"# {bars} bars, {len(notes)} notes" + (f", {ratio:.0%} in key" if ratio is not None else ""),
    ] + [f"# Track {t} (GM {plan[t]}) moved {sh} semitones to concert pitch" for t, sh in shifts.items()] + [
        f"tempo 0 {head['tempo']}",
        f"length {beats(length)}",
        "tail 3",
        "seed 1",
    ] + [f"include @library/instruments/{f}.inc" for f in includes] + [
        f"include {score_path(f, a.out)}" for f in sampled] + cabinets + lines
    open(a.out, "w").write("\n".join(out) + "\n")
    tracks = ", ".join(f"{plan[t]}:{n}" for t, n in sorted(per_track.items()))
    print(f"{a.out}: {bars} bars, {beats(length)} beats, {len(notes)} notes ({tracks}), "
          f"in key {ratio if ratio is None else round(ratio, 2)}, instruments {sorted(used)}", file=sys.stderr)


def main():
    p = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    s = p.add_subparsers(dest="cmd", required=True)
    g = s.add_parser("generate")
    g.add_argument("--model", required=True, help="directory holding config.json, model.safetensors, tokenizer/")
    g.add_argument("--out", required=True)
    g.add_argument("--genre", default="soundtrack")
    g.add_argument("--ensemble", default="orchestral")
    g.add_argument("--tempo", type=int, default=96)
    g.add_argument("--key", default="-3:minor", help="<sharps (+) or flats (-)>:<mode>")
    g.add_argument("--meter", default="4/4")
    g.add_argument("--tracks", default="48,42,60", help="GM programs and 'drums', comma-separated")
    g.add_argument("--bars", type=int, default=24)
    g.add_argument("--max-tokens", type=int, default=3900)
    g.add_argument("--seed", type=int, default=1)
    g.add_argument("--threads", type=int, default=4)
    g.add_argument("--temperature", type=float, default=0.7)
    g.add_argument("--top-k", type=int, default=24)
    g.add_argument("--repetition-penalty", type=float, default=1.12)
    g.set_defaults(f=generate)
    c = s.add_parser("convert")
    c.add_argument("tokens")
    c.add_argument("out")
    c.add_argument("--title", default="Fermata sketch")
    c.add_argument("--keep-last-bar", action="store_true")
    c.add_argument("--sonosamples", metavar="DIR",
                   help="a sonosamples checkout: play its sampled palettes where they fit a GM program")
    c.add_argument("--cabinets", metavar="DIR",
                   help="a sonosamples checkout: play the guitars through its recorded cabinets "
                        "(instruments/guitar_cabinets.inc) in place of the modelled one")
    c.add_argument("--written-pitch", action="store_true", help="leave transposing instruments as generated")
    c.set_defaults(f=convert)
    a = p.parse_args()
    a.f(a)


if __name__ == "__main__":
    main()
