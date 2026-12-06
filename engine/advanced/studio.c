/*
 * studio.c: the .score parser, scheduler, mixer and render (BRYX
 * addition; see studio.h and docs/design/orchestral-score.md).
 *
 * A .score is line-oriented text. `#` at the start of a line or after a
 * space starts a comment (inside a word it is a sharp: F#3). Times are in
 * beats; the tempo map turns them into seconds.
 *
 *   score 1
 *   title <words>
 *   rate 48000                    render rate (optional)
 *   tempo <beat> <bpm>            tempo map: a new tempo from <beat> on
 *   length <beats>                the loop or the piece
 *   loop on                       render warm-up passes, keep the last: the
 *                                 seam carries the end's tails (reverb,
 *                                 delay, releases) into the start
 *   tail <seconds>                extra render after the end (no loop)
 *   seed <n>                      seed for every voice's randomness
 *   include <path> [at=<beat>] [transpose=<semitones>]
 *                                 another file: an instrument library, or
 *                                 (SONOMORPH) a pattern placed at <beat>,
 *                                 its notes moved by <semitones>
 *
 *   aux <name> reverb preset=<room|stage|hall|long> [rt60= predelay=
 *       size= damping= lowcut= width= mod=] [gain=<dB>]
 *   aux <name> delay time=<beats> [time_r=<beats>] feedback= [pingpong=1]
 *       [lowcut=<Hz>] [highcut=<Hz>] [gain=<dB>]
 *   bus <name> [gain=<dB>] [hpf=<Hz>] [lowshelf=<Hz>:<dB>]
 *       [highshelf=<Hz>:<dB>] [peak=<Hz>:<q>:<dB>] [lpf=<Hz>]
 *       [amp=<drive 0..1>] [cab=4x12|1x12] [cab_ir=<file.flac>]
 *       [comp=<threshold dB>:<ratio>:<attack s>:<release s>[:<makeup dB>]]
 *       [key=<instrument>] [send=<aux>:<dB>]...
 *   master [gain=<dB>] [comp=...] [limit=<ceiling dB> | limit_tp=<ceiling dBTP>]
 *
 *   inst <name> sfz=<path> | synth   [bus=<name>] [gain=<dB>] [pan=-1..1]
 *       [send=<aux>:<dB>]... [poly=<voices>] then patch keys:
 *     sampler: attack= decay= sustain= release= velcurve= offset= tune=
 *              stack= stack_detune= stack_delay= spread=
 *     synth:   wave=saw|square|pulse|triangle|sine|noise|pluck pw= stack=
 *              detune= spread= sub= noise= attack= decay= sustain=
 *              release= filter=none|lp|hp|bp|ladder cutoff= res=
 *              keytrack= fenv=<octaves> fattack= fdecay= fsustain=
 *              frelease= velcutoff= drive= pitchenv=<semitones>
 *              pitchtime= glide= mono=1
 *              pick=<0..1> pick_time=<s>: a burst of noise at the start
 *              of a note (a pick, a hammer, a breath), any wave
 *              wave=pluck is a plucked string (at most two in a stack):
 *              pluck_decay=<s to -60 dB> pluck_bright=<0..1>
 *              pluck_pos=<0..0.5, the pick along the string>
 *              pickup=<0..0.5, the pickup along the string; 0 = none>
 *              lfo1=<shape>:<rate Hz>:<delay s> lfo1_pitch=<cents>
 *              lfo1_cutoff=<oct> lfo1_amp= lfo1_pan= lfo1_pw= (lfo2_* too)
 *
 *   note <beat> <beats> <inst> <pitch> <velocity 1..127> [legato]
 *       pitch: a MIDI number (may be fractional) or a name (E4, F#3, Bb2)
 *   ramp <target>.<param> <beat0> <beat1> <from> <to> [lin|smooth]
 *       target: an instrument, a bus, an aux or `master`
 *       params: gain (dB, all), cutoff (octaves, instruments),
 *               pitch (cents, instruments)
 *       A lane holds its last value after a ramp ends.
 *
 * The signal path: voices -> instrument (gain, pan, sends) -> group bus
 * (EQ, compressor, gain, sends) -> master; aux returns (reverb, delay) take
 * the sends and feed the master; master gain, compressor and limiter.
 */
#include <ctype.h>
#include <limits.h>
#include <math.h>
#include <stddef.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#include "studio.h"
#include "studio_fx.h"
#include "studio_sampler.h"
#include "../vendor/dr_flac.h"
#include "studio_synth.h"

/* SONOMORPH: the views over a parsed score (sonomorph_score.h). */
#include "sonomorph_score.h"
#include "sonomorph_studio.h"

/* SONOMORPH: 48 instruments and 8 buses once; a full arrangement (M
 * Studio's Filament: 46 and 8) ran out. The tables these size live in
 * one heap block, so raising them changes no render. */
#define MAX_INST 64
#define MAX_BUS 12
#define MAX_AUX 6
#define MAX_SENDS 4
#define MAX_EQ 4
#define MAX_TEMPO 64
#define MAX_VOICES 256
/* Seconds of warm-up a loop renders before the pass it keeps. */
#define LOOP_WARMUP_SECS 10.0
/* Seconds of a loop's seam crossfade (at most a quarter of the loop). */
#define LOOP_SEAM_SECS 0.1
#define MAX_DEPTH 4
#define MAX_SUBST 16    /* SONOMORPH: instrument substitutions in force at once */
#define MAX_SWING 64    /* SONOMORPH: swing changes in a score */
#define DEFAULT_POLY 24

enum { KIND_SYNTH = 0, KIND_SAMPLER = 1 };
enum { T_INST = 0, T_BUS, T_AUX, T_MASTER };
enum { P_GAIN = 0, P_CUTOFF, P_PITCH, P_COUNT };
/* SONOMORPH: live-only parameters (ST_PARAM_PAN .. ST_PARAM_GLIDE). */
#define X_COUNT 24

typedef struct { int aux; float gain; } Send;

typedef struct {
    char name[32];
    int kind;
    StSynthPatch synth;
    StSamplerPatch samp;
    StSampleSet *set;
    int set_borrowed;       /* SONOMORPH: lent by a set source, not ours to free */
    char sfz[512];
    int bus;
    float gain_db, pan;
    Send sends[MAX_SENDS];
    int nsend;
    int poly;
    unsigned rr;
} Inst;

typedef struct {
    int type;                /* 0 hpf, 1 lpf, 2 lowshelf, 3 highshelf, 4 peak */
    float hz, a, b;
} EqSpec;

typedef struct {
    char name[32];
    float gain_db;
    EqSpec eqspec[MAX_EQ];   /* built at render time, at the render's rate */
    StBiquad eq[MAX_EQ];
    int neq;
    int has_comp;
    StCompParams compp;
    StComp comp;
    int has_amp;             /* SONOMORPH: an amp stage, drive in amp */
    float amp;
    StAmp ampst;
    int cab;                 /* SONOMORPH: a cabinet after it, ST_CAB_* or 0 */
    StCab cabst;
    char cab_ir[512];        /* SONOMORPH: a recorded cabinet (FLAC), or "" */
    int has_conv;            /* its convolver is set up */
    StConv conv;
    int key;                 /* instrument index keying the compressor, -1 none */
    Send sends[MAX_SENDS];
    int nsend;
} Bus;

typedef struct {
    char name[32];
    int kind;                /* 0 reverb, 1 delay */
    StReverbParams rp;
    StDelayParams dp;
    double time_beats_l, time_beats_r;
    float gain_db;
    StReverb rv;
    StDelay dl;
    int ready;
} Aux;

typedef struct {
    double beat, dur;
    int inst;
    float pitch;
    int vel;
    int legato;
    unsigned rr;   /* round robin: this note's place among its instrument's */
} Note;

typedef struct {
    int tkind, index, param;
    double b0, b1;
    float v0, v1;
    int smooth;
} Ramp;

typedef struct {
    long frame;
    int on;                  /* 1 note-on, 0 note-off */
    int note;                /* index into notes */
    int pass;
} Event;

typedef struct {
    int active;
    int inst, note, pass;
    int released;
    long started;
    int fade_left;          /* > 0: a stolen voice fading out over FADE frames */
    int live;               /* SONOMORPH: started by st_studio_note_on, not the score */
    float key;              /* the pitch a live voice answers to in note_off */
    StSynthVoice syn;
    StSamplerVoice smp;
} Voice;

typedef struct {
    int rate;
    double length;
    int loop;
    double tail;
    uint32_t seed;
    double tempo_beat[MAX_TEMPO], tempo_bpm[MAX_TEMPO];
    int ntempo;
    Inst inst[MAX_INST]; int ninst;
    Bus bus[MAX_BUS]; int nbus;
    Aux aux[MAX_AUX]; int naux;
    float master_gain_db;
    int master_has_comp;
    StCompParams master_compp;
    StComp master_comp;
    float limit_db;
    int has_limit;
    int limit_tp;           /* SONOMORPH: 1 = limit_tp, a true-peak ceiling */
    Note *notes; int nnotes, capnotes;
    /* SONOMORPH: `swing <beat> <ratio> [<grid>]`, in force from its beat
     * to the next; applied to the notes once the whole score is read. */
    double swing_beat[MAX_SWING], swing_ratio[MAX_SWING], swing_grid[MAX_SWING];
    int nswing;
    Ramp *ramps; int nramps, capramps;
    char *err; size_t errlen;
    /* SONOMORPH: where a path written @library/... resolves (empty: such
     * a path is read as written, and fails to open). */
    char library[512];
    /* SONOMORPH: where files and sample maps come from (sonomorph_studio.h);
     * NULL for the file system and a load per studio. */
    StFileSource files;
    void *files_ctx;
    SonoSetSource sets;
    void *sets_ctx;
    /* SONOMORPH: where the file being read is placed (`include ... at=
     * transpose=`): added to every beat and every pitch it writes. Zero
     * outside such an include, so a score without them reads as before. */
    double at;
    float transpose;
    /* SONOMORPH: what an include substitutes (`inst=<from>:<to>`, looked up
     * last entry first, so an inner include's mapping wins) and adds to
     * every velocity it writes (`vel=`). Empty and zero outside one. */
    struct { char from[32], to[32]; } subst[MAX_SUBST];
    int nsubst;
    int vel;
    /* SONOMORPH: what the parse read, for sonomorph_score.h: `title`, and
     * every file it opened or an instrument named, once each. Neither is
     * read by the render. */
    char title[128];
    struct { char *path; int kind; } *inputs;
    int ninputs, capinputs;
} Score;

static int fail(Score *s, const char *file, int line, const char *msg, const char *arg)
{
    snprintf(s->err, s->errlen, "%s:%d: %s%s%s", file, line, msg, arg ? " " : "", arg ? arg : "");
    return -1;
}

/* ------------------------------------------------------------------ */
/* Parsing helpers                                                      */

static int find_inst(const Score *s, const char *n)
{
    for (int i = 0; i < s->ninst; i++)
        if (!strcmp(s->inst[i].name, n)) return i;
    return -1;
}
static int find_bus(const Score *s, const char *n)
{
    for (int i = 0; i < s->nbus; i++)
        if (!strcmp(s->bus[i].name, n)) return i;
    return -1;
}
/* SONOMORPH: the instrument an include's `inst=<from>:<to>` sends a name
 * to; the name itself outside one. The last mapping made wins. */
static const char *subst_inst(const Score *s, const char *n)
{
    for (int i = s->nsubst - 1; i >= 0; i--)
        if (!strcmp(s->subst[i].from, n)) return s->subst[i].to;
    return n;
}

static int find_aux(const Score *s, const char *n)
{
    for (int i = 0; i < s->naux; i++)
        if (!strcmp(s->aux[i].name, n)) return i;
    return -1;
}

/* "E4" -> 64, "F#3" -> 54, "Bb2" -> 46, "61.5" -> 61.5; -1000 on error. */
static float parse_pitch(const char *t)
{
    static const int base[7] = {9, 11, 0, 2, 4, 5, 7}; /* A B C D E F G */
    char c = (char)toupper((unsigned char)t[0]);
    if (c >= 'A' && c <= 'G') {
        int pc = base[c - 'A'];
        const char *p = t + 1;
        while (*p == '#' || *p == 'b') {
            pc += *p == '#' ? 1 : -1;
            p++;
        }
        char *end;
        long oct = strtol(p, &end, 10);
        if (end == p || *end) return -1000.0f;
        return (float)(12 * (oct + 1) + pc);
    }
    char *end;
    double v = strtod(t, &end);
    return (end == t || *end) ? -1000.0f : (float)v;
}

static int parse_send(Score *s, const char *v, Send *out)
{
    char name[32];
    const char *colon = strchr(v, ':');
    size_t n = colon ? (size_t)(colon - v) : strlen(v);
    if (n >= sizeof name) return -1;
    memcpy(name, v, n);
    name[n] = 0;
    out->aux = find_aux(s, name);
    out->gain = st_db_to_gain(colon ? (float)atof(colon + 1) : 0.0f);
    return out->aux < 0 ? -1 : 0;
}

static int parse_comp(const char *v, StCompParams *c)
{
    float t = -18, r = 2, a = 0.01f, rel = 0.2f, mk = 0;
    int n = sscanf(v, "%f:%f:%f:%f:%f", &t, &r, &a, &rel, &mk);
    if (n < 2) return -1;
    c->threshold_db = t;
    c->ratio = r;
    c->attack = a;
    c->release = rel;
    c->knee_db = 6.0f;
    c->makeup_db = mk;
    return 0;
}

static StWave parse_wave(const char *v)
{
    if (!strcmp(v, "square")) return ST_WAVE_SQUARE;
    if (!strcmp(v, "pulse")) return ST_WAVE_PULSE;
    if (!strcmp(v, "triangle")) return ST_WAVE_TRIANGLE;
    if (!strcmp(v, "sine")) return ST_WAVE_SINE;
    if (!strcmp(v, "noise")) return ST_WAVE_NOISE;
    if (!strcmp(v, "pluck")) return ST_WAVE_PLUCK;
    return ST_WAVE_SAW;
}

static StFilterMode parse_filter(const char *v)
{
    if (!strcmp(v, "lp")) return ST_FILTER_LP;
    if (!strcmp(v, "hp")) return ST_FILTER_HP;
    if (!strcmp(v, "bp")) return ST_FILTER_BP;
    if (!strcmp(v, "ladder")) return ST_FILTER_LADDER;
    return ST_FILTER_NONE;
}

static StLfoShape parse_lfo_shape(const char *v)
{
    if (!strncmp(v, "tri", 3)) return ST_LFO_TRIANGLE;
    if (!strncmp(v, "square", 6)) return ST_LFO_SQUARE;
    if (!strncmp(v, "sh", 2) || !strncmp(v, "sample", 6)) return ST_LFO_SAMPLE_HOLD;
    return ST_LFO_SINE;
}

/* One key=value of a synth patch; 1 if the key was a synth key. */
static int synth_key(StSynthPatch *p, const char *k, const char *v)
{
    float f = (float)atof(v);
    if (!strcmp(k, "wave")) p->wave = parse_wave(v);
    else if (!strcmp(k, "pw")) p->pulse_width = f;
    else if (!strcmp(k, "stack")) p->stack = atoi(v);
    else if (!strcmp(k, "detune")) p->detune_cents = f;
    else if (!strcmp(k, "spread")) p->stereo_spread = f;
    else if (!strcmp(k, "sub")) p->sub_level = f;
    else if (!strcmp(k, "noise")) p->noise_level = f;
    else if (!strcmp(k, "attack")) p->amp.attack = f;
    else if (!strcmp(k, "decay")) p->amp.decay = f;
    else if (!strcmp(k, "sustain")) p->amp.sustain = f;
    else if (!strcmp(k, "release")) p->amp.release = f;
    else if (!strcmp(k, "filter")) p->filter = parse_filter(v);
    else if (!strcmp(k, "cutoff")) p->cutoff_hz = f;
    else if (!strcmp(k, "res")) p->resonance = f;
    else if (!strcmp(k, "keytrack")) p->key_track = f;
    else if (!strcmp(k, "fenv")) p->env_amount_oct = f;
    else if (!strcmp(k, "fattack")) p->filter_env.attack = f;
    else if (!strcmp(k, "fdecay")) p->filter_env.decay = f;
    else if (!strcmp(k, "fsustain")) p->filter_env.sustain = f;
    else if (!strcmp(k, "frelease")) p->filter_env.release = f;
    else if (!strcmp(k, "velcutoff")) p->velocity_to_cutoff_oct = f;
    else if (!strcmp(k, "drive")) p->drive = f;
    else if (!strcmp(k, "pitchenv")) p->pitch_env_semis = f;
    else if (!strcmp(k, "pitchtime")) p->pitch_env_time = f;
    else if (!strcmp(k, "glide")) p->glide_time = f;
    else if (!strcmp(k, "mono")) p->mono = atoi(v);
    else if (!strcmp(k, "pick")) p->pick_level = f;
    else if (!strcmp(k, "pick_time")) p->pick_time = f;
    else if (!strcmp(k, "pluck_decay")) p->pluck_decay = f;
    else if (!strcmp(k, "pluck_bright")) p->pluck_bright = f;
    else if (!strcmp(k, "pluck_pos")) p->pluck_pos = f;
    else if (!strcmp(k, "pickup")) p->pickup_pos = f;
    else if (!strncmp(k, "lfo", 3) && (k[3] == '1' || k[3] == '2')) {
        StLfo *l = &p->lfo[k[3] - '1'];
        const char *sub = k + 4;
        if (!*sub) {
            char shape[16] = {0};
            float rate = l->rate_hz, delay = 0;
            sscanf(v, "%15[^:]:%f:%f", shape, &rate, &delay);
            l->shape = parse_lfo_shape(shape);
            l->rate_hz = rate;
            l->delay = delay;
        } else if (!strcmp(sub, "_pitch")) l->to_pitch_cents = f;
        else if (!strcmp(sub, "_cutoff")) l->to_cutoff_oct = f;
        else if (!strcmp(sub, "_amp")) l->to_amp = f;
        else if (!strcmp(sub, "_pan")) l->to_pan = f;
        else if (!strcmp(sub, "_pw")) l->to_pulse_width = f;
        else return 0;
    } else return 0;
    return 1;
}

static int sampler_key(StSamplerPatch *p, const char *k, const char *v)
{
    float f = (float)atof(v);
    if (!strcmp(k, "attack")) p->amp.attack = f;
    else if (!strcmp(k, "decay")) p->amp.decay = f;
    else if (!strcmp(k, "sustain")) p->amp.sustain = f;
    else if (!strcmp(k, "release")) p->amp.release = f;
    else if (!strcmp(k, "velcurve")) p->velocity_curve = f;
    else if (!strcmp(k, "offset")) p->start_offset = f;
    else if (!strcmp(k, "tune")) p->tune_cents = f;
    else if (!strcmp(k, "stack")) p->stack = atoi(v);
    else if (!strcmp(k, "stack_detune")) p->stack_detune_cents = f;
    else if (!strcmp(k, "stack_delay")) p->stack_delay = f;
    else if (!strcmp(k, "spread")) p->stereo_spread = f;
    else return 0;
    return 1;
}

/* SONOMORPH: a Windows path separates with '\' as well, and a path a
 * program joined there has both; the last of either ends the directory
 * (as the sampler reads a map's). */
static int is_sep(char c)
{
    return c == '/' || c == '\\';
}

/* SONOMORPH: absolute on Windows too: "C:\..." and "\\server\...". */
static int is_absolute(const char *path)
{
    return is_sep(path[0])
        || (((path[0] >= 'A' && path[0] <= 'Z') || (path[0] >= 'a' && path[0] <= 'z'))
            && path[1] == ':' && is_sep(path[2]));
}

static void dir_of(const char *path, char *out, size_t n)
{
    const char *slash = NULL;
    const char *c;
    for (c = path; *c; c++)
        if (is_sep(*c)) slash = c;
    size_t len = slash ? (size_t)(slash - path) : 0;
    if (len >= n) len = n - 1;
    if (len) memcpy(out, path, len);
    out[len] = 0;
}

/* SONOMORPH: strtok's splitting without its hidden static pointer, so two
 * renders on two threads cannot cut each other's lines. Skips leading
 * delimiters, ends the token with a NUL, and leaves *save after it. */
static char *next_token(char **save, const char *delims)
{
    char *start = *save;
    char *end;
    if (!start) return NULL;
    start += strspn(start, delims);
    if (!*start) {
        *save = NULL;
        return NULL;
    }
    end = start + strcspn(start, delims);
    if (*end) {
        *end = 0;
        *save = end + 1;
    } else {
        *save = NULL;
    }
    return start;
}

/* SONOMORPH: a path written @library/... is the instrument library's,
 * wherever the file that names it lives. */
#define LIBRARY_PREFIX "@library/"

static void join(const Score *s, const char *dir, const char *rel, char *out, size_t n)
{
    if (s->library[0] && !strncmp(rel, LIBRARY_PREFIX, strlen(LIBRARY_PREFIX)))
        snprintf(out, n, "%s/%s", s->library, rel + strlen(LIBRARY_PREFIX));
    else if (is_absolute(rel) || !dir[0]) snprintf(out, n, "%s", rel);
    else snprintf(out, n, "%s/%s", dir, rel);
}

static int parse_file(Score *s, const char *path, int depth);

static int add_note(Score *s, Note n)
{
    if (s->nnotes == s->capnotes) {
        int cap = s->capnotes ? s->capnotes * 2 : 1024;
        Note *p = realloc(s->notes, (size_t)cap * sizeof *p);
        if (!p) return -1;
        s->notes = p;
        s->capnotes = cap;
    }
    s->notes[s->nnotes++] = n;
    return 0;
}

static int add_ramp(Score *s, Ramp r)
{
    if (s->nramps == s->capramps) {
        int cap = s->capramps ? s->capramps * 2 : 256;
        Ramp *p = realloc(s->ramps, (size_t)cap * sizeof *p);
        if (!p) return -1;
        s->ramps = p;
        s->capramps = cap;
    }
    s->ramps[s->nramps++] = r;
    return 0;
}

/* SONOMORPH: remember a file the score reads, once per path and kind. */
static int add_input(Score *s, const char *path, int kind)
{
    for (int i = 0; i < s->ninputs; i++)
        if (s->inputs[i].kind == kind && !strcmp(s->inputs[i].path, path)) return 0;
    if (s->ninputs == s->capinputs) {
        int cap = s->capinputs ? s->capinputs * 2 : 16;
        void *p = realloc(s->inputs, (size_t)cap * sizeof *s->inputs);
        if (!p) return -1;
        s->inputs = p;
        s->capinputs = cap;
    }
    char *copy = malloc(strlen(path) + 1);
    if (!copy) return -1;
    strcpy(copy, path);
    s->inputs[s->ninputs].path = copy;
    s->inputs[s->ninputs].kind = kind;
    s->ninputs++;
    return 0;
}

static int parse_line(Score *s, const char *file, int ln, const char *dir, char *line, int depth)
{
    char *tok[64];
    int nt = 0;
    /* `#` opens a comment at the start of a line or after a space; inside
     * a word it is a sharp (F#3). */
    for (char *h = line; *h; h++) {
        if (*h == '#' && (h == line || isspace((unsigned char)h[-1]))) {
            *h = 0;
            break;
        }
    }
    char *rest = line;
    for (char *t = next_token(&rest, " \t\r\n"); t && nt < 64; t = next_token(&rest, " \t\r\n"))
        tok[nt++] = t;
    if (!nt) return 0;
    const char *cmd = tok[0];

    if (!strcmp(cmd, "score")) return 0;
    if (!strcmp(cmd, "title")) {
        /* SONOMORPH: kept for the views; the render never reads it. */
        s->title[0] = 0;
        for (int i = 1; i < nt; i++) {
            size_t len = strlen(s->title);
            snprintf(s->title + len, sizeof s->title - len, "%s%s", i > 1 ? " " : "", tok[i]);
        }
        return 0;
    }
    if (!strcmp(cmd, "rate") && nt > 1) { s->rate = atoi(tok[1]); return 0; }
    if (!strcmp(cmd, "length") && nt > 1) { s->length = atof(tok[1]); return 0; }
    if (!strcmp(cmd, "loop") && nt > 1) { s->loop = !strcmp(tok[1], "on"); return 0; }
    if (!strcmp(cmd, "tail") && nt > 1) { s->tail = atof(tok[1]); return 0; }
    if (!strcmp(cmd, "seed") && nt > 1) { s->seed = (uint32_t)strtoul(tok[1], NULL, 10); return 0; }
    if (!strcmp(cmd, "tempo") && nt > 2) {
        if (s->ntempo == MAX_TEMPO) return fail(s, file, ln, "too many tempo changes", NULL);
        s->tempo_beat[s->ntempo] = atof(tok[1]) + s->at;
        s->tempo_bpm[s->ntempo] = atof(tok[2]);
        if (s->tempo_bpm[s->ntempo] <= 0) return fail(s, file, ln, "bad tempo", tok[2]);
        s->ntempo++;
        return 0;
    }
    if (!strcmp(cmd, "include") && nt > 1) {
        char p[1024];
        if (depth >= MAX_DEPTH) return fail(s, file, ln, "include nested too deep", tok[1]);
        join(s, dir, tok[1], p, sizeof p);
        /* SONOMORPH: a pattern is a file of notes written from beat 0;
         * `at=` and `transpose=` place it. They add up through nested
         * includes and end with the file. `times=<n> every=<beats>` reads
         * the file n times, the k-th placed `every` beats later than the
         * one before: a bar repeated without a file per repeat. */
        double at = s->at;
        float transpose = s->transpose;
        int nsubst = s->nsubst, vel = s->vel;
        double placed = at, every = 0;
        int times = 1;
        for (int i = 2; i < nt; i++) {
            char *eq = strchr(tok[i], '=');
            char *end;
            if (!eq) return fail(s, file, ln, "expected key=value", tok[i]);
            *eq = 0;
            /* `inst=<from>:<to>`: the file's notes, ramps and trims on
             * <from> go to <to>, declared already. Several may stack. */
            if (!strcmp(tok[i], "inst")) {
                char *colon = strchr(eq + 1, ':');
                if (!colon || colon == eq + 1 || !colon[1]) return fail(s, file, ln, "inst needs <from>:<to>", eq + 1);
                *colon = 0;
                if (find_inst(s, colon + 1) < 0) return fail(s, file, ln, "inst: unknown instrument (declare it first)", colon + 1);
                if (s->nsubst == MAX_SUBST) return fail(s, file, ln, "too many instrument substitutions", eq + 1);
                snprintf(s->subst[s->nsubst].from, sizeof s->subst[0].from, "%s", eq + 1);
                snprintf(s->subst[s->nsubst].to, sizeof s->subst[0].to, "%s", colon + 1);
                s->nsubst++;
                continue;
            }
            double v = strtod(eq + 1, &end);
            if (end == eq + 1 || *end) return fail(s, file, ln, "bad number", eq + 1);
            if (!strcmp(tok[i], "at")) placed = at + v;
            else if (!strcmp(tok[i], "vel")) {
                if ((double)(int)v != v) return fail(s, file, ln, "vel needs a whole number", eq + 1);
                s->vel = vel + (int)v;
            }
            else if (!strcmp(tok[i], "transpose")) s->transpose = transpose + (float)v;
            else if (!strcmp(tok[i], "times")) {
                times = (int)v;
                if (times < 1 || (double)times != v) return fail(s, file, ln, "times needs a count of 1 or more", eq + 1);
            } else if (!strcmp(tok[i], "every")) {
                every = v;
                if (every <= 0) return fail(s, file, ln, "every needs beats above 0", eq + 1);
            } else return fail(s, file, ln, "unknown include key", tok[i]);
        }
        if (times > 1 && every <= 0) return fail(s, file, ln, "times needs every=<beats>", NULL);
        int rc = 0;
        for (int k = 0; k < times && !rc; k++) {
            s->at = placed + k * every;
            rc = parse_file(s, p, depth + 1);
        }
        s->at = at;
        s->transpose = transpose;
        s->nsubst = nsubst;
        s->vel = vel;
        return rc;
    }

    if (!strcmp(cmd, "aux") && nt > 2) {
        if (s->naux == MAX_AUX) return fail(s, file, ln, "too many aux returns", NULL);
        Aux *a = &s->aux[s->naux];
        memset(a, 0, sizeof *a);
        snprintf(a->name, sizeof a->name, "%s", tok[1]);
        if (!strcmp(tok[2], "reverb")) {
            a->kind = 0;
            st_reverb_preset("hall", &a->rp);
        } else if (!strcmp(tok[2], "delay")) {
            a->kind = 1;
            a->time_beats_l = a->time_beats_r = 0.75;
            a->dp.feedback = 0.3f;
            a->dp.low_cut_hz = 150;
            a->dp.high_cut_hz = 9000;
        } else return fail(s, file, ln, "unknown aux kind", tok[2]);
        for (int i = 3; i < nt; i++) {
            char *eq = strchr(tok[i], '=');
            if (!eq) return fail(s, file, ln, "expected key=value", tok[i]);
            *eq = 0;
            const char *k = tok[i], *v = eq + 1;
            float f = (float)atof(v);
            if (!strcmp(k, "gain")) a->gain_db = f;
            else if (a->kind == 0 && !strcmp(k, "preset")) {
                if (!st_reverb_preset(v, &a->rp)) return fail(s, file, ln, "unknown reverb preset", v);
            } else if (a->kind == 0 && !strcmp(k, "rt60")) a->rp.rt60 = f;
            else if (a->kind == 0 && !strcmp(k, "predelay")) a->rp.predelay = f;
            else if (a->kind == 0 && !strcmp(k, "size")) a->rp.size = f;
            else if (a->kind == 0 && !strcmp(k, "damping")) a->rp.damping_hz = f;
            else if (a->kind == 0 && !strcmp(k, "lowcut")) a->rp.low_cut_hz = f;
            else if (a->kind == 0 && !strcmp(k, "width")) a->rp.width = f;
            else if (a->kind == 0 && !strcmp(k, "mod")) a->rp.mod_depth = f;
            else if (a->kind == 1 && !strcmp(k, "time")) a->time_beats_l = a->time_beats_r = atof(v);
            else if (a->kind == 1 && !strcmp(k, "time_r")) a->time_beats_r = atof(v);
            else if (a->kind == 1 && !strcmp(k, "feedback")) a->dp.feedback = f;
            else if (a->kind == 1 && !strcmp(k, "pingpong")) a->dp.ping_pong = atoi(v);
            else if (a->kind == 1 && !strcmp(k, "lowcut")) a->dp.low_cut_hz = f;
            else if (a->kind == 1 && !strcmp(k, "highcut")) a->dp.high_cut_hz = f;
            else return fail(s, file, ln, "unknown aux key", k);
        }
        s->naux++;
        return 0;
    }

    if (!strcmp(cmd, "bus") || !strcmp(cmd, "master")) {
        int master = !strcmp(cmd, "master");
        Bus *b = NULL;
        int first = 1, redeclared = 0;
        if (!master) {
            if (nt < 2) return fail(s, file, ln, "bus needs a name", NULL);
            /* SONOMORPH: a bus declared again is declared anew, in place:
             * the instruments already routed to it stay routed to it and
             * hear the new settings, as a score's master line overrides
             * the desk's. A palette can so re-voice a library bus. */
            int at = find_bus(s, tok[1]);
            if (at < 0 && s->nbus == MAX_BUS) return fail(s, file, ln, "too many buses", NULL);
            redeclared = at >= 0;
            b = &s->bus[redeclared ? at : s->nbus];
            memset(b, 0, sizeof *b);
            b->key = -1;
            snprintf(b->name, sizeof b->name, "%s", tok[1]);
            first = 2;
        }
        for (int i = first; i < nt; i++) {
            char *eq = strchr(tok[i], '=');
            if (!eq) return fail(s, file, ln, "expected key=value", tok[i]);
            *eq = 0;
            const char *k = tok[i], *v = eq + 1;
            if (master) {
                if (!strcmp(k, "gain")) s->master_gain_db = (float)atof(v);
                else if (!strcmp(k, "comp")) {
                    if (parse_comp(v, &s->master_compp)) return fail(s, file, ln, "bad comp", v);
                    s->master_has_comp = 1;
                } else if (!strcmp(k, "limit") || !strcmp(k, "limit_tp")) {
                    /* SONOMORPH: limit_tp= is the same limiter with a
                     * true-peak detector. A master has one or the other:
                     * the last written wins, as a score's own master line
                     * overrides the desk's. */
                    s->limit_db = (float)atof(v);
                    s->has_limit = 1;
                    s->limit_tp = k[5] != 0;
                } else return fail(s, file, ln, "unknown master key", k);
                continue;
            }
            float a1 = 0, a2 = 0, a3 = 0;
            if (!strcmp(k, "gain")) b->gain_db = (float)atof(v);
            else if (!strcmp(k, "hpf") || !strcmp(k, "lpf") || !strcmp(k, "lowshelf") ||
                     !strcmp(k, "highshelf") || !strcmp(k, "peak")) {
                if (b->neq == MAX_EQ) return fail(s, file, ln, "too many EQ bands", k);
                EqSpec *q = &b->eqspec[b->neq++];
                int n = sscanf(v, "%f:%f:%f", &a1, &a2, &a3);
                q->hz = a1;
                q->a = a2;
                q->b = a3;
                q->type = !strcmp(k, "hpf") ? 0 : !strcmp(k, "lpf") ? 1 : !strcmp(k, "lowshelf") ? 2
                        : !strcmp(k, "highshelf") ? 3 : 4;
                if (q->type == 4 && n != 3) return fail(s, file, ln, "peak needs Hz:q:dB", v);
            } else if (!strcmp(k, "comp")) {
                if (parse_comp(v, &b->compp)) return fail(s, file, ln, "bad comp", v);
                b->has_comp = 1;
            } else if (!strcmp(k, "amp") && !master) {
                b->amp = (float)atof(v);
                b->has_amp = 1;
                if (b->amp < 0.0f || b->amp > 1.0f) return fail(s, file, ln, "amp is 0..1", v);
            } else if (!strcmp(k, "cab") && !master) {
                b->cab = !strcmp(v, "4x12") ? ST_CAB_4X12 : !strcmp(v, "1x12") ? ST_CAB_1X12 : 0;
                if (!b->cab) return fail(s, file, ln, "cab is 4x12 or 1x12", v);
            } else if (!strcmp(k, "cab_ir") && !master) {
                join(s, dir, v, b->cab_ir, sizeof b->cab_ir);
                if (add_input(s, b->cab_ir, SONO_INPUT_IMPULSE)) return fail(s, file, ln, "out of memory", NULL);
            } else if (!strcmp(k, "key")) {
                b->key = find_inst(s, v);
                if (b->key < 0) return fail(s, file, ln, "key: unknown instrument (declare it first)", v);
            } else if (!strcmp(k, "send")) {
                if (b->nsend == MAX_SENDS || parse_send(s, v, &b->sends[b->nsend]))
                    return fail(s, file, ln, "bad send (declare the aux first)", v);
                b->nsend++;
            } else return fail(s, file, ln, "unknown bus key", k);
        }
        if (!master && !redeclared) s->nbus++;
        return 0;
    }

    if (!strcmp(cmd, "inst") && nt > 2) {
        if (s->ninst == MAX_INST) return fail(s, file, ln, "too many instruments", NULL);
        if (find_inst(s, tok[1]) >= 0) return fail(s, file, ln, "instrument declared twice", tok[1]);
        Inst *in = &s->inst[s->ninst];
        memset(in, 0, sizeof *in);
        snprintf(in->name, sizeof in->name, "%s", tok[1]);
        in->bus = -1;
        in->poly = DEFAULT_POLY;
        st_synth_patch_default(&in->synth);
        st_sampler_patch_default(&in->samp);
        for (int i = 2; i < nt; i++) {
            if (!strcmp(tok[i], "synth")) { in->kind = KIND_SYNTH; continue; }
            char *eq = strchr(tok[i], '=');
            if (!eq) return fail(s, file, ln, "expected key=value", tok[i]);
            *eq = 0;
            const char *k = tok[i], *v = eq + 1;
            if (!strcmp(k, "sfz")) {
                in->kind = KIND_SAMPLER;
                join(s, dir, v, in->sfz, sizeof in->sfz);
                if (add_input(s, in->sfz, SONO_INPUT_SAMPLE_MAP)) return fail(s, file, ln, "out of memory", NULL);
            } else if (!strcmp(k, "bus")) {
                in->bus = find_bus(s, v);
                if (in->bus < 0) return fail(s, file, ln, "unknown bus (declare it first)", v);
            } else if (!strcmp(k, "gain")) in->gain_db = (float)atof(v);
            else if (!strcmp(k, "pan")) in->pan = (float)atof(v);
            else if (!strcmp(k, "poly")) in->poly = atoi(v);
            else if (!strcmp(k, "send")) {
                if (in->nsend == MAX_SENDS || parse_send(s, v, &in->sends[in->nsend]))
                    return fail(s, file, ln, "bad send (declare the aux first)", v);
                in->nsend++;
            } else if (in->kind == KIND_SAMPLER ? !sampler_key(&in->samp, k, v)
                                                : !synth_key(&in->synth, k, v))
                return fail(s, file, ln, "unknown instrument key", k);
        }
        s->ninst++;
        return 0;
    }

    if (!strcmp(cmd, "note")) {
        if (nt < 6) return fail(s, file, ln, "note <beat> <beats> <inst> <pitch> <velocity>", NULL);
        Note n = {0};
        n.beat = atof(tok[1]);
        n.dur = atof(tok[2]);
        n.inst = find_inst(s, subst_inst(s, tok[3]));
        n.pitch = parse_pitch(tok[4]);
        n.vel = atoi(tok[5]);
        n.legato = nt > 6 && !strcmp(tok[6], "legato");
        if (n.inst < 0) return fail(s, file, ln, "unknown instrument", tok[3]);
        if (n.pitch < 0) return fail(s, file, ln, "bad pitch", tok[4]);
        if (n.vel < 1 || n.vel > 127 || n.dur <= 0) return fail(s, file, ln, "bad velocity or length", NULL);
        n.beat += s->at;            /* SONOMORPH: the include's placement */
        n.vel += s->vel;            /* SONOMORPH: the include's vel=, kept in 1..127 */
        if (n.vel < 1) n.vel = 1;
        if (n.vel > 127) n.vel = 127;
        n.pitch += s->transpose;
        if (n.beat < 0 || n.pitch < 0) return fail(s, file, ln, "note placed before beat 0 or below pitch 0", NULL);
        return add_note(s, n);
    }

    if (!strcmp(cmd, "ramp")) {
        if (nt < 6) return fail(s, file, ln, "ramp <target>.<param> <beat0> <beat1> <from> <to>", NULL);
        Ramp r = {0};
        char *dot = strrchr(tok[1], '.');
        if (!dot) return fail(s, file, ln, "ramp target needs .param", tok[1]);
        *dot = 0;
        const char *param = dot + 1;
        if (!strcmp(tok[1], "master")) { r.tkind = T_MASTER; r.index = 0; }
        else if ((r.index = find_inst(s, subst_inst(s, tok[1]))) >= 0) r.tkind = T_INST;
        else if ((r.index = find_bus(s, tok[1])) >= 0) r.tkind = T_BUS;
        else if ((r.index = find_aux(s, tok[1])) >= 0) r.tkind = T_AUX;
        else return fail(s, file, ln, "unknown ramp target", tok[1]);
        if (!strcmp(param, "gain")) r.param = P_GAIN;
        else if (!strcmp(param, "cutoff") && r.tkind == T_INST) r.param = P_CUTOFF;
        else if (!strcmp(param, "pitch") && r.tkind == T_INST) r.param = P_PITCH;
        else return fail(s, file, ln, "unknown ramp parameter", param);
        r.b0 = atof(tok[2]) + s->at;
        r.b1 = atof(tok[3]) + s->at;
        r.v0 = (float)atof(tok[4]);
        r.v1 = (float)atof(tok[5]);
        r.smooth = nt > 6 && !strcmp(tok[6], "smooth");
        if (r.b1 < r.b0) return fail(s, file, ln, "ramp ends before it starts", NULL);
        return add_ramp(s, r);
    }

    /* SONOMORPH: `swing <beat> <ratio> [<grid beats>]`: from <beat> on,
     * each pair of grid steps (eighths by default) is played with the
     * first step <ratio> of the pair long and the second the rest, so a
     * pattern written straight swings; 0.5 is straight again. Applied to
     * the notes after the parse, see apply_swing. */
    if (!strcmp(cmd, "swing")) {
        if (nt < 3) return fail(s, file, ln, "swing <beat> <ratio> [<grid beats>]", NULL);
        if (s->nswing == MAX_SWING) return fail(s, file, ln, "too many swing changes", NULL);
        double ratio = atof(tok[2]), grid = nt > 3 ? atof(tok[3]) : 0.5;
        if (ratio <= 0 || ratio >= 1) return fail(s, file, ln, "swing ratio must be between 0 and 1", tok[2]);
        if (grid <= 0) return fail(s, file, ln, "swing grid must be above 0 beats", tok[3]);
        s->swing_beat[s->nswing] = atof(tok[1]) + s->at;
        s->swing_ratio[s->nswing] = ratio;
        s->swing_grid[s->nswing] = grid;
        s->nswing++;
        return 0;
    }

    /* SONOMORPH: `trim <target> gain=<dB>` adds to the static gain of an
     * instrument, a bus, an aux or the master declared earlier, so a cue
     * can set a level a shared file declared without a held ramp or a
     * second declaration. Several trims add up. Parse time only: the
     * render reads the summed gain as it always has. */
    if (!strcmp(cmd, "trim")) {
        if (nt < 3) return fail(s, file, ln, "trim <target> gain=<dB>", NULL);
        float *gain_db;
        int index;
        if (!strcmp(tok[1], "master")) gain_db = &s->master_gain_db;
        else if ((index = find_inst(s, subst_inst(s, tok[1]))) >= 0) gain_db = &s->inst[index].gain_db;
        else if ((index = find_bus(s, tok[1])) >= 0) gain_db = &s->bus[index].gain_db;
        else if ((index = find_aux(s, tok[1])) >= 0) gain_db = &s->aux[index].gain_db;
        else return fail(s, file, ln, "unknown trim target (declare it first)", tok[1]);
        for (int i = 2; i < nt; i++) {
            char *eq = strchr(tok[i], '=');
            if (!eq) return fail(s, file, ln, "expected key=value", tok[i]);
            *eq = 0;
            const char *k = tok[i], *v = eq + 1;
            if (!strcmp(k, "gain")) *gain_db += (float)atof(v);
            else return fail(s, file, ln, "unknown trim key", k);
        }
        return 0;
    }
    return fail(s, file, ln, "unknown line", cmd);
}

/* SONOMORPH: the file being parsed, on disk or in the program's bytes. */
typedef struct {
    FILE *f;
    const unsigned char *mem;
    size_t left;
} Reader;

/* One line, as fgets reads it: at most n-1 characters, through the
 * newline; 0 at the end. */
static int read_line(Reader *r, char *line, size_t n)
{
    if (r->f) return fgets(line, (int)n, r->f) != NULL;
    if (!r->left) return 0;
    size_t i = 0;
    while (i + 1 < n && r->left) {
        char c = (char)*r->mem++;
        r->left--;
        line[i++] = c;
        if (c == '\n') break;
    }
    line[i] = 0;
    return 1;
}

static int parse_file(Score *s, const char *path, int depth)
{
    Reader r = { NULL, NULL, 0 };
    if (s->files) {
        r.mem = s->files(s->files_ctx, path, &r.left);
        if (!r.mem) return fail(s, path, 0, "not among the program's files", NULL);
    } else {
        r.f = fopen(path, "r");
        if (!r.f) return fail(s, path, 0, "cannot open", NULL);
    }
    if (add_input(s, path, depth ? SONO_INPUT_INCLUDE : SONO_INPUT_SCORE)) {
        if (r.f) fclose(r.f);
        return fail(s, path, 0, "out of memory", NULL);
    }
    char dir[512];
    dir_of(path, dir, sizeof dir);
    char line[4096];
    int ln = 0, rc = 0;
    while (!rc && read_line(&r, line, sizeof line)) {
        ln++;
        rc = parse_line(s, path, ln, dir, line, depth);
    }
    if (r.f) fclose(r.f);
    return rc;
}

/* ------------------------------------------------------------------ */
/* Time                                                                 */

static int cmp_tempo(const Score *s, int a, int b) { return s->tempo_beat[a] > s->tempo_beat[b]; }

/* SONOMORPH: where a straight beat lands once swung, under the swing in
 * force at `from` (its beat and the grid pair starting there). Within each
 * pair of grid steps the first step stretches to `ratio` of the pair and
 * the second shrinks to the rest, linearly, so a note's start and end both
 * move and its length follows. */
static double swung(const Score *s, int w, double b)
{
    const double pair = 2 * s->swing_grid[w], g = s->swing_grid[w];
    const double x = b - s->swing_beat[w];
    const double k = floor(x / pair), rem = x - k * pair;
    double moved = rem < g ? rem / g * (pair * s->swing_ratio[w])
                           : pair * s->swing_ratio[w] + (rem - g) / g * (pair * (1 - s->swing_ratio[w]));
    return s->swing_beat[w] + k * pair + moved;
}

static void apply_swing(Score *s)
{
    if (!s->nswing) return;
    /* In the order of their beats; a later line at the same beat wins. */
    for (int i = 1; i < s->nswing; i++)
        for (int j = i; j > 0 && s->swing_beat[j] < s->swing_beat[j - 1]; j--) {
            double t;
            t = s->swing_beat[j]; s->swing_beat[j] = s->swing_beat[j - 1]; s->swing_beat[j - 1] = t;
            t = s->swing_ratio[j]; s->swing_ratio[j] = s->swing_ratio[j - 1]; s->swing_ratio[j - 1] = t;
            t = s->swing_grid[j]; s->swing_grid[j] = s->swing_grid[j - 1]; s->swing_grid[j - 1] = t;
        }
    for (int i = 0; i < s->nnotes; i++) {
        Note *n = &s->notes[i];
        int w = -1;
        for (int j = 0; j < s->nswing && s->swing_beat[j] <= n->beat; j++) w = j;
        if (w < 0) continue;
        double start = swung(s, w, n->beat), end = swung(s, w, n->beat + n->dur);
        n->beat = start;
        n->dur = end - start;
    }
}

static void sort_tempo(Score *s)
{
    for (int i = 1; i < s->ntempo; i++)
        for (int j = i; j > 0 && cmp_tempo(s, j - 1, j); j--) {
            double tb = s->tempo_beat[j], tp = s->tempo_bpm[j];
            s->tempo_beat[j] = s->tempo_beat[j - 1];
            s->tempo_bpm[j] = s->tempo_bpm[j - 1];
            s->tempo_beat[j - 1] = tb;
            s->tempo_bpm[j - 1] = tp;
        }
}

/* Seconds from beat 0 to `beat` through the tempo map. */
static double beat_secs(const Score *s, double beat)
{
    double t = 0, from = 0, bpm = s->ntempo ? s->tempo_bpm[0] : 120.0;
    for (int i = 0; i < s->ntempo; i++) {
        double b = s->tempo_beat[i];
        if (b <= from) { bpm = s->tempo_bpm[i]; continue; }
        if (beat <= b) break;
        t += (b - from) * 60.0 / bpm;
        from = b;
        bpm = s->tempo_bpm[i];
    }
    return t + (beat - from) * 60.0 / bpm;
}

/* Value of a lane at `beat`: the last ramp started at or before it. */
static float lane(const Score *s, int tkind, int index, int param, double beat, float dflt)
{
    const Ramp *cur = NULL;
    for (int i = 0; i < s->nramps; i++) {
        const Ramp *r = &s->ramps[i];
        if (r->tkind != tkind || r->index != index || r->param != param || r->b0 > beat) continue;
        if (!cur || r->b0 >= cur->b0) cur = r;
    }
    if (!cur) return dflt;
    if (beat >= cur->b1 || cur->b1 <= cur->b0) return cur->v1;
    double x = (beat - cur->b0) / (cur->b1 - cur->b0);
    if (cur->smooth) x = x * x * (3 - 2 * x);
    return (float)(cur->v0 + (cur->v1 - cur->v0) * x);
}

/* ------------------------------------------------------------------ */
/* Render                                                               */

static int cmp_event(const void *a, const void *b)
{
    const Event *x = a, *y = b;
    if (x->frame != y->frame) return x->frame < y->frame ? -1 : 1;
    if (x->on != y->on) return x->on - y->on;  /* offs before ons */
    if (x->pass != y->pass) return x->pass - y->pass;
    return x->note - y->note;
}

static uint32_t mix_seed(uint32_t a, uint32_t b)
{
    uint32_t h = a * 0x9E3779B1u ^ (b + 0x7F4A7C15u + (a << 6) + (a >> 2));
    return h ? h : 1u;
}

static void pan_gains(float pan, float *gl, float *gr)
{
    if (pan < -1) pan = -1;
    if (pan > 1) pan = 1;
    float th = (pan + 1.0f) * 0.78539816f; /* 0..pi/2 */
    *gl = cosf(th) * 1.41421356f;
    *gr = sinf(th) * 1.41421356f;
}

static void free_score(Score *s)
{
    for (int i = 0; i < s->ninst; i++) {
        /* sets are shared between instruments naming the same map */
        StSampleSet *set = s->inst[i].set;
        int borrowed = s->inst[i].set_borrowed;
        if (!set) continue;
        for (int j = i; j < s->ninst; j++)
            if (s->inst[j].set == set) s->inst[j].set = NULL;
        /* SONOMORPH: a set a source lent is the source's to free */
        if (!borrowed) st_sampleset_free(set);
    }
    for (int i = 0; i < s->nbus; i++)
        if (s->bus[i].has_conv) st_conv_free(&s->bus[i].conv);
    for (int i = 0; i < s->naux; i++) {
        if (!s->aux[i].ready) continue;
        if (s->aux[i].kind == 0) st_reverb_free(&s->aux[i].rv);
        else st_delay_free(&s->aux[i].dl);
    }
    free(s->notes);
    free(s->ramps);
    for (int i = 0; i < s->ninputs; i++) free(s->inputs[i].path);
    free(s->inputs);
}

/* SONOMORPH: a score opened for rendering, a block at a time: everything
 * one render works in, and where it has got to. One heap block per score
 * instead of function-level statics, so renders can run on several threads
 * at once (same sizes, same zeroed start, same arithmetic as BRYX's), and
 * so that something other than st_render_score can ask for the blocks. */
struct StStudio {
    Score s;
    Voice voices[MAX_VOICES];
    float ibuf[MAX_INST][2][ST_BLOCK];
    float bbuf[MAX_BUS][2][ST_BLOCK];
    float abuf_in[MAX_AUX][2][ST_BLOCK], abuf_out[MAX_AUX][2][ST_BLOCK];
    float mbuf[2][ST_BLOCK];
    StLimiter lim;
    int have_lim;
    float R;               /* the rate, as the arithmetic uses it */
    int fade;              /* frames a stolen voice fades over */
    Event *ev;             /* note-ons and note-offs of every pass, sorted */
    int nev, ei;           /* how many, and the next one due */
    double len_secs;       /* one pass of the score */
    long pos;              /* the next frame to render */
    long total;            /* frames to render in all */
    long keep_from;        /* frames before the score proper: a loop's
                            * warm-up passes and the limiter's latency */
    long keep_frames;      /* the piece and its tail, or the loop */
    long overlap;          /* a loop's seam, rendered past its end */
    /* SONOMORPH: played from outside (st_studio_open_live). Offsets added
     * to the lanes, by target kind, index and parameter: where each is
     * now, and where it was last told to go. They move there over a few
     * milliseconds, so a turned knob does not step. */
    int live;
    uint32_t live_notes;   /* how many live notes so far: their seeds */
    /* SONOMORPH: a live studio that loops (st_studio_open_live_loop). `ev`
     * holds one pass of events, played again every pass_frames. A pass's
     * events can outlast it (a note held past the loop's end is released
     * in the next pass, or later), so a ring of cursors follows the passes
     * that still have events to fire: slot s is at ev[ring_cur[s]] of pass
     * ring_pass[s], and once a pass is spent its slot takes the pass
     * ring_n further on. ring_n is 0 on every other studio. */
    int ring_n;
    int *ring_cur;
    long *ring_pass;
    long pass_frames;
    /* SONOMORPH: parsed and not opened (sonomorph_score_parse): the score
     * is read, nothing is built, and st_studio_block renders nothing. */
    int parsed_only;
    float live_now[4][MAX_INST][P_COUNT];
    float live_next[4][MAX_INST][P_COUNT];
    float live_goal[4][MAX_INST][P_COUNT];
    /* The rest of what can be moved: an instrument's pan and patch (X_*),
     * as offsets from the patch the score wrote (kept here, untouched),
     * and send levels, in dB, instruments first and then buses. */
    float x_now[MAX_INST][X_COUNT], x_next[MAX_INST][X_COUNT], x_goal[MAX_INST][X_COUNT];
    int x_moved[MAX_INST];
    StSynthPatch synth0[MAX_INST];
    StSamplerPatch samp0[MAX_INST];
    float send_now[MAX_INST + MAX_BUS][MAX_SENDS];
    float send_next[MAX_INST + MAX_BUS][MAX_SENDS];
    float send_goal[MAX_INST + MAX_BUS][MAX_SENDS];
};

/* SONOMORPH: the patch values a live studio can move. One row per public
 * ST_PARAM_* from ST_PARAM_PAN on, in that order: where the value lives in
 * a synth patch and in a sampler patch (-1: that kind has none), and the
 * range it is held to, so that no offset can take the DSP somewhere it
 * was not written for. Row 0, pan, belongs to the instrument itself. */
#define SY(f) ((int)offsetof(StSynthPatch, f))
#define SM(f) ((int)offsetof(StSamplerPatch, f))
static const struct { int synth, sampler; float lo, hi; } x_table[X_COUNT] = {
    { -1, -1, -1.0f, 1.0f },                               /* pan */
    { SY(resonance), -1, 0.0f, 1.0f },
    { SY(amp.attack), SM(amp.attack), 0.0f, 20.0f },
    { SY(amp.decay), SM(amp.decay), 0.0f, 20.0f },
    { SY(amp.sustain), SM(amp.sustain), 0.0f, 1.0f },
    { SY(amp.release), SM(amp.release), 0.0f, 20.0f },
    { SY(env_amount_oct), -1, -8.0f, 8.0f },
    { SY(filter_env.attack), -1, 0.0f, 20.0f },
    { SY(filter_env.decay), -1, 0.0f, 20.0f },
    { SY(filter_env.sustain), -1, 0.0f, 1.0f },
    { SY(filter_env.release), -1, 0.0f, 20.0f },
    { SY(drive), -1, 0.0f, 1.0f },
    { SY(sub_level), -1, 0.0f, 1.0f },
    { SY(noise_level), -1, 0.0f, 1.0f },
    { SY(pulse_width), -1, 0.05f, 0.95f },
    { SY(lfo[0].rate_hz), -1, 0.0f, 200.0f },
    { SY(lfo[0].to_pitch_cents), -1, -2400.0f, 2400.0f },
    { SY(lfo[0].to_cutoff_oct), -1, -8.0f, 8.0f },
    { SY(lfo[0].to_amp), -1, 0.0f, 1.0f },
    { SY(lfo[1].rate_hz), -1, 0.0f, 200.0f },
    { SY(lfo[1].to_pitch_cents), -1, -2400.0f, 2400.0f },
    { SY(lfo[1].to_cutoff_oct), -1, -8.0f, 8.0f },
    { SY(lfo[1].to_amp), -1, 0.0f, 1.0f },
    { SY(glide_time), -1, 0.0f, 10.0f },
};
#undef SY
#undef SM

static float clampx(float v, float lo, float hi) { return v < lo ? lo : v > hi ? hi : v; }

/* A lane's value with the live offset: at the block's start (end = 0) or
 * its end. Not live: the lane alone, as it always was. */
static float lane_live(const StStudio *st, int tkind, int index, int param, double beat, int end)
{
    float v = lane(&st->s, tkind, index, param, beat, 0.0f);
    if (!st->live) return v;
    return v + (end ? st->live_next : st->live_now)[tkind][index][param];
}

/* Start a note on an instrument: the score's, or a live one. */
static void voice_on(StStudio *st, int inst, float pitch, int vel, unsigned rr, uint32_t seed,
                     int note, int pass, int live)
{
    Score *const sp = &st->s;
    Voice *const voices = st->voices;
    Inst *in = &sp->inst[inst];
    const float R = st->R;
    const int fade = st->fade;
    /* A mono synth glides into a held note instead of starting one. */
    if (in->kind == KIND_SYNTH && in->synth.mono) {
        Voice *held = NULL;
        for (int v = 0; v < MAX_VOICES; v++)
            if (voices[v].active && voices[v].inst == inst && !voices[v].released) held = &voices[v];
        if (held) {
            st_synth_legato(&held->syn, pitch, vel / 127.0f);
            held->note = note;
            held->pass = pass;
            held->live = live;
            held->key = pitch;
            return;
        }
    }
    /* Polyphony: past the instrument's limit its oldest voice
     * (released ones first) is stolen. A stolen voice fades out over
     * FADE frames in its own slot while the new note takes a free
     * one, so stealing never clicks; only with no free slot left is
     * a voice cut outright (the oldest of all). */
    int count = 0, oldest = -1, oldest_rel = -1, slot = -1;
    for (int v = 0; v < MAX_VOICES; v++) {
        Voice *vc = &voices[v];
        if (!vc->active) { if (slot < 0) slot = v; continue; }
        if (vc->inst != inst || vc->fade_left > 0) continue;
        count++;
        if (oldest < 0 || vc->started < voices[oldest].started) oldest = v;
        if (vc->released && (oldest_rel < 0 || vc->started < voices[oldest_rel].started)) oldest_rel = v;
    }
    if (count >= in->poly) {
        int victim = oldest_rel >= 0 ? oldest_rel : oldest;
        if (slot >= 0) {
            voices[victim].released = 1;
            voices[victim].fade_left = fade;
        } else {
            slot = victim;
        }
    }
    if (slot < 0) {
        for (int v = 0; v < MAX_VOICES; v++)
            if (slot < 0 || voices[v].started < voices[slot].started) slot = v;
    }
    Voice *vc = &voices[slot];
    memset(vc, 0, sizeof *vc);
    vc->inst = inst;
    vc->note = note;
    vc->pass = pass;
    vc->live = live;
    vc->key = pitch;
    vc->started = st->pos;
    if (in->kind == KIND_SYNTH) {
        st_synth_start(&vc->syn, &in->synth, R, pitch, vel / 127.0f, seed);
        vc->active = 1;
    } else {
        vc->active = st_sampler_start(&vc->smp, in->set, &in->samp, R, pitch, vel, rr, seed);
    }
}

void st_studio_close(StStudio *st)
{
    if (!st) return;
    if (st->have_lim) st_limiter_free(&st->lim);
    free(st->ev);
    free(st->ring_cur);
    free(st->ring_pass);
    free_score(&st->s);
    free(st);
}

/* SONOMORPH: a bus's recorded cabinet. The FLAC file is read (through
 * the program's files where it gave them), its channels averaged,
 * brought to the render's rate (linear interpolation: a cabinet has
 * little above 8 kHz to alias), cut at ST_CONV_MAX samples, and scaled
 * to unit energy, so white noise keeps its level through it and only
 * the cabinet's colour is heard. Not real-time: at open only. */
static int load_impulse(Score *sp, Bus *bs, int rate, char *err, size_t errlen)
{
    unsigned int channels = 0, sr = 0;
    drflac_uint64 total = 0;
    float *pcm = NULL;
    if (sp->files) {
        size_t len = 0;
        const unsigned char *bytes = sp->files(sp->files_ctx, bs->cab_ir, &len);
        if (!bytes) { snprintf(err, errlen, "cab_ir: not among the program's files:"); return -1; }
        pcm = drflac_open_memory_and_read_pcm_frames_f32(bytes, len, &channels, &sr, &total, NULL);
    } else {
        pcm = drflac_open_file_and_read_pcm_frames_f32(bs->cab_ir, &channels, &sr, &total, NULL);
    }
    if (!pcm || !channels || !sr || !total) {
        if (pcm) drflac_free(pcm, NULL);
        snprintf(err, errlen, "cab_ir: cannot read the FLAC file");
        return -1;
    }
    double step = (double)sr / (double)rate;
    long n = (long)((double)total / step);
    if (n > ST_CONV_MAX) n = ST_CONV_MAX;
    if (n < 1) n = 1;
    float *ir = malloc(sizeof(float) * (size_t)n);
    if (!ir) { drflac_free(pcm, NULL); snprintf(err, errlen, "cab_ir: out of memory"); return -1; }
    double energy = 0.0;
    for (long i = 0; i < n; i++) {
        double at = (double)i * step;
        drflac_uint64 a = (drflac_uint64)at;
        double f = at - (double)a;
        double x0 = 0.0, x1 = 0.0;
        for (unsigned int c = 0; c < channels; c++) {
            x0 += pcm[a * channels + c];
            x1 += a + 1 < total ? pcm[(a + 1) * channels + c] : 0.0f;
        }
        double y = (x0 + f * (x1 - x0)) / (double)channels;
        ir[i] = (float)y;
        energy += y * y;
    }
    drflac_free(pcm, NULL);
    if (energy <= 0.0) { free(ir); snprintf(err, errlen, "cab_ir: the response is silent"); return -1; }
    float g = (float)(1.0 / sqrt(energy));
    for (long i = 0; i < n; i++) ir[i] *= g;
    int rc = st_conv_init(&bs->conv, ir, (int)n);
    free(ir);
    if (rc) { snprintf(err, errlen, "cab_ir: out of memory"); return -1; }
    bs->has_conv = 1;
    return 0;
}

/* studio_open's `live`. */
enum { OPEN_RENDER = 0, OPEN_LIVE = 1, OPEN_LIVE_LOOP = 2 };

static StStudio *studio_open(const char *path, int rate, const char *library, int live,
                             const SonoSources *src, char *err, size_t errlen)
{
    StStudio *st = calloc(1, sizeof *st);
    if (!st) {
        if (err && errlen) snprintf(err, errlen, "%s: out of memory", path);
        return NULL;
    }
    Score *const sp = &st->s;
    if (library) snprintf(sp->library, sizeof sp->library, "%s", library);
    if (src) {
        sp->files = src->files;
        sp->files_ctx = src->files_ctx;
        sp->sets = src->sets;
        sp->sets_ctx = src->sets_ctx;
    }

    sp->err = err;
    sp->errlen = errlen;
    sp->rate = rate > 0 ? rate : ST_DEFAULT_RATE;
    sp->seed = 1;
    if (parse_file(sp, path, 0)) goto fail;
    apply_swing(sp);
    if (rate > 0) sp->rate = rate;
    if (!sp->ntempo) { sp->tempo_beat[0] = 0; sp->tempo_bpm[0] = 120; sp->ntempo = 1; }
    sort_tempo(sp);
    /* SONOMORPH: played live, a score has no end and does not loop; what
     * notes it holds play once, from the start, under the player's. Opened
     * to loop (OPEN_LIVE_LOOP), a `loop on` score plays them again every
     * pass instead, and needs its length for that. */
    st->live = live != OPEN_RENDER;
    if (live == OPEN_LIVE_LOOP && sp->loop) {
        if (sp->length <= 0) { fail(sp, path, 0, "missing length (a looping live score needs one)", NULL); goto fail; }
    } else if (live) { sp->loop = 0; if (sp->length < 0) sp->length = 0; }
    else if (sp->length <= 0) { fail(sp, path, 0, "missing length", NULL); goto fail; }
    const float R = (float)sp->rate;
    st->R = R;

    /* Instruments: default bus, sample maps (shared by path). */
    if (!sp->nbus) {
        memset(&sp->bus[0], 0, sizeof sp->bus[0]);
        snprintf(sp->bus[0].name, sizeof sp->bus[0].name, "main");
        sp->bus[0].key = -1;
        sp->nbus = 1;
    }
    for (int i = 0; i < sp->ninst; i++) {
        Inst *in = &sp->inst[i];
        if (in->bus < 0) in->bus = 0;
        if (in->poly < 1) in->poly = 1;
        if (in->kind != KIND_SAMPLER) continue;
        for (int j = 0; j < i; j++)
            if (sp->inst[j].kind == KIND_SAMPLER && !strcmp(sp->inst[j].sfz, in->sfz)) {
                in->set = sp->inst[j].set;
                in->set_borrowed = sp->inst[j].set_borrowed;
            }
        if (!in->set) {
            char e[256];
            e[0] = 0;
            /* SONOMORPH: a set source lends the set; else it is ours, read
             * from the file source if there is one. */
            if (sp->sets) {
                in->set = (StSampleSet *)sp->sets(sp->sets_ctx, in->sfz, e, sizeof e);
                in->set_borrowed = 1;
            } else {
                in->set = st_sfz_load_from(in->sfz, sp->files, sp->files_ctx, e, sizeof e);
            }
            if (!in->set) { fail(sp, path, 0, "cannot load sample map:", e[0] ? e : in->sfz); goto fail; }
        }
    }
    /* Buses (EQ was set at parse time at the score's rate) and effects. */
    for (int b = 0; b < sp->nbus; b++) {
        Bus *bs = &sp->bus[b];
        for (int q = 0; q < bs->neq; q++) {
            const EqSpec *e = &bs->eqspec[q];
            StBiquad *bq = &bs->eq[q];
            if (e->type == 0) st_biquad_highpass(bq, R, e->hz, 0.7071f);
            else if (e->type == 1) st_biquad_lowpass(bq, R, e->hz, 0.7071f);
            else if (e->type == 2) st_biquad_lowshelf(bq, R, e->hz, e->a);
            else if (e->type == 3) st_biquad_highshelf(bq, R, e->hz, e->a);
            else st_biquad_peak(bq, R, e->hz, e->a, e->b);
        }
        if (bs->has_comp) st_comp_init(&bs->comp, R, &bs->compp);
        if (bs->has_amp) st_amp_init(&bs->ampst, R, bs->amp);
        if (bs->cab) st_cab_init(&bs->cabst, R, bs->cab);
        if (bs->cab_ir[0]) {
            char e[512] = "";
            if (load_impulse(sp, bs, R, e, sizeof e)) { fail(sp, path, 0, e, bs->cab_ir); goto fail; }
        }
    }
    if (sp->master_has_comp) st_comp_init(&sp->master_comp, R, &sp->master_compp);
    double spb0 = 60.0 / sp->tempo_bpm[0];
    for (int a = 0; a < sp->naux; a++) {
        Aux *x = &sp->aux[a];
        if (x->kind == 0) {
            if (st_reverb_init(&x->rv, R, &x->rp)) { fail(sp, path, 0, "reverb init failed", x->name); goto fail; }
        } else {
            x->dp.time_l = (float)(x->time_beats_l * spb0);
            x->dp.time_r = (float)(x->time_beats_r * spb0);
            float mx = (x->dp.time_l > x->dp.time_r ? x->dp.time_l : x->dp.time_r) * 2.0f + 0.1f;
            if (st_delay_init(&x->dl, R, &x->dp, mx)) { fail(sp, path, 0, "delay init failed", x->name); goto fail; }
        }
        x->ready = 1;
    }
    if (sp->has_limit) {
        if (st_limiter_init_tp(&st->lim, R, sp->limit_db, 0.005f, 0.08f, sp->limit_tp)) { fail(sp, path, 0, "limiter init failed", NULL); goto fail; }
        st->have_lim = 1;
    }
    int latency = st->have_lim ? st_limiter_latency(&st->lim) : 0;
    st->fade = (int)(0.005 * R) > 1 ? (int)(0.005 * R) : 1; /* a stolen voice's fade */

    /* The span to render: for a loop, warm-up passes and then the pass
     * that is kept, or the piece and its tail; plus the limiter's latency.
     * Every pass plays the same voices (same seeds, same round robins), so
     * once the tails have settled, a pass ends exactly where the next one
     * begins: the kept pass loops without a seam. Warming up for
     * LOOP_WARMUP_SECS lets the longest reverb (about 5 s to -60 dB) and
     * the echoes reach that steady state even in a short loop. */
    double len_secs = beat_secs(sp, sp->length);
    long pass_frames = (long)llround(len_secs * R);
    int passes = 1;
    if (sp->loop && !live) {
        double warm = ceil(LOOP_WARMUP_SECS / (len_secs > 0.0 ? len_secs : 1.0));
        passes = 1 + (warm < 1.0 ? 1 : warm > 64.0 ? 64 : (int)warm);
    }
    long keep_from = (long)(passes - 1) * pass_frames + latency;
    long keep_frames = sp->loop ? pass_frames : pass_frames + (long)llround(sp->tail * R);
    /* A loop also renders the first moments of the pass after the kept one:
     * what truly follows its last frame. Crossfaded into the kept pass's
     * start, it makes the seam exact even where an effect's state is not
     * periodic (a reverb's free-running modulation never repeats in step
     * with the loop). */
    long overlap = 0;
    if (sp->loop && !live) {
        overlap = (long)llround(LOOP_SEAM_SECS * R);
        if (overlap > pass_frames / 4) overlap = pass_frames / 4;
    }
    long total = keep_from + keep_frames + overlap;
    int ev_passes = passes + (overlap > 0 ? 1 : 0);

    /* Events (note-on and note-off) for every pass, sorted. */
    int nev = 0;
    Event *ev = malloc(sizeof *ev * (size_t)(sp->nnotes * 2 * ev_passes + 1));
    st->ev = ev;
    if (!ev) { fail(sp, path, 0, "out of memory", NULL); goto fail; }
    for (int p = 0; p < ev_passes; p++)
        for (int i = 0; i < sp->nnotes; i++) {
            const Note *n = &sp->notes[i];
            long on = (long)llround((beat_secs(sp, n->beat) ) * R) + p * pass_frames;
            long off = (long)llround(beat_secs(sp, n->beat + n->dur) * R) + p * pass_frames;
            if (off <= on) off = on + 1;
            ev[nev++] = (Event){on, 1, i, p};
            ev[nev++] = (Event){off, 0, i, p};
        }
    qsort(ev, (size_t)nev, sizeof *ev, cmp_event);
    /* Round robins in the order a pass plays its notes, the same in every
     * pass. */
    for (int i = 0; i < sp->ninst; i++) sp->inst[i].rr = 0;
    for (int i = 0; i < nev; i++)
        if (ev[i].on && ev[i].pass == 0) sp->notes[ev[i].note].rr = sp->inst[sp->notes[ev[i].note].inst].rr++;


    if (live) {
        for (int i = 0; i < sp->ninst; i++) {
            st->synth0[i] = sp->inst[i].synth;
            st->samp0[i] = sp->inst[i].samp;
        }
        total = LONG_MAX;
        keep_frames = sp->loop ? pass_frames : total - keep_from;
    }
    if (live && sp->loop && nev > 0) {
        /* One pass of events, replayed: the ring needs a slot for every
         * pass still firing when a pass starts, which is how many passes
         * the longest-held note spans, plus the pass itself. */
        if (pass_frames < 1) { fail(sp, path, 0, "length too short to loop", NULL); goto fail; }
        long last = 0;
        for (int i = 0; i < nev; i++) if (ev[i].frame > last) last = ev[i].frame;
        long slots = last / pass_frames + 1;
        if (slots > INT_MAX / 2) { fail(sp, path, 0, "a note held too long for a loop", NULL); goto fail; }
        st->ring_n = (int)slots;
        st->ring_cur = calloc((size_t)slots, sizeof *st->ring_cur);
        st->ring_pass = calloc((size_t)slots, sizeof *st->ring_pass);
        if (!st->ring_cur || !st->ring_pass) { fail(sp, path, 0, "out of memory", NULL); goto fail; }
        for (long s = 0; s < slots; s++) st->ring_pass[s] = s;
        st->pass_frames = pass_frames;
    }
    st->nev = nev;
    st->len_secs = len_secs;
    st->total = total;
    st->keep_from = keep_from;
    st->keep_frames = keep_frames;
    st->overlap = overlap;
    /* The error buffer is the caller's, and only for the open. */
    sp->err = NULL;
    sp->errlen = 0;
    return st;
fail:
    st_studio_close(st);
    return NULL;
}

StStudio *st_studio_open(const char *path, int rate, const char *library, char *err, size_t errlen)
{
    return studio_open(path, rate, library, OPEN_RENDER, NULL, err, errlen);
}

StStudio *st_studio_open_live(const char *path, int rate, const char *library, char *err, size_t errlen)
{
    return studio_open(path, rate, library, OPEN_LIVE, NULL, err, errlen);
}

StStudio *st_studio_open_live_loop(const char *path, int rate, const char *library, char *err, size_t errlen)
{
    return studio_open(path, rate, library, OPEN_LIVE_LOOP, NULL, err, errlen);
}

/* SONOMORPH: sonomorph_studio.h. */
StStudio *sono_studio_open_ex(const char *path, int rate, const char *library, int how,
                              const SonoSources *sources, char *err, size_t errlen)
{
    int live = how == SONO_OPEN_LIVE ? OPEN_LIVE : how == SONO_OPEN_LIVE_LOOP ? OPEN_LIVE_LOOP : OPEN_RENDER;
    return studio_open(path, rate, library, live, sources, err, errlen);
}

int st_studio_count(const StStudio *st, int target)
{
    switch (target) {
    case T_INST: return st->s.ninst;
    case T_BUS: return st->s.nbus;
    case T_AUX: return st->s.naux;
    case T_MASTER: return 1;
    default: return 0;
    }
}

/* SONOMORPH */
int st_studio_active_voices(const StStudio *st)
{
    int n = 0;
    for (int v = 0; v < MAX_VOICES; v++) n += st->voices[v].active != 0;
    return n;
}

const char *st_studio_name(const StStudio *st, int target, int index)
{
    if (index < 0 || index >= st_studio_count(st, target)) return NULL;
    switch (target) {
    case T_INST: return st->s.inst[index].name;
    case T_BUS: return st->s.bus[index].name;
    case T_AUX: return st->s.aux[index].name;
    default: return "master";
    }
}

int st_studio_find(const StStudio *st, int target, const char *name)
{
    for (int i = 0; i < st_studio_count(st, target); i++)
        if (!strcmp(st_studio_name(st, target, i), name)) return i;
    return -1;
}

int st_studio_note_on(StStudio *st, int inst, float pitch, int velocity)
{
    if (!st->live || inst < 0 || inst >= st->s.ninst) return -1;
    if (!(pitch >= 0.0f && pitch <= 127.0f) || velocity < 1 || velocity > 127) return -1;
    Inst *in = &st->s.inst[inst];
    /* Live notes continue the instrument's round robin and take seeds of
     * their own, in the order played: the same performance, the same sound. */
    uint32_t seed = mix_seed(st->s.seed, 0x80000000u + st->live_notes++);
    voice_on(st, inst, pitch, velocity, in->rr++, seed, -1, 0, 1);
    return 0;
}

int st_studio_note_off(StStudio *st, int inst, float pitch)
{
    if (!st->live || inst < 0 || inst >= st->s.ninst) return -1;
    int kind = st->s.inst[inst].kind, found = 0;
    for (int v = 0; v < MAX_VOICES; v++) {
        Voice *vc = &st->voices[v];
        if (!vc->active || vc->released || !vc->live || vc->inst != inst || vc->key != pitch) continue;
        vc->released = 1;
        if (kind == KIND_SYNTH) st_synth_release(&vc->syn);
        else st_sampler_release(&vc->smp);
        found++;
    }
    return found;
}

void st_studio_all_off(StStudio *st)
{
    for (int v = 0; v < MAX_VOICES; v++) {
        Voice *vc = &st->voices[v];
        if (!vc->active || vc->released || !vc->live) continue;
        vc->released = 1;
        if (st->s.inst[vc->inst].kind == KIND_SYNTH) st_synth_release(&vc->syn);
        else st_sampler_release(&vc->smp);
    }
}

int st_studio_set(StStudio *st, int target, int index, int param, float value)
{
    if (!st->live || index < 0 || index >= st_studio_count(st, target)) return -1;
    if (!(value >= -1e6f && value <= 1e6f)) return -1;   /* and not NaN */
    if (param >= P_COUNT && param < P_COUNT + X_COUNT) {
        /* Pan and the patch: an instrument's, and of its kind. */
        const int x = param - P_COUNT;
        if (target != T_INST) return -1;
        const Inst *in = &st->s.inst[index];
        if (x > 0 && (in->kind == KIND_SYNTH ? x_table[x].synth : x_table[x].sampler) < 0) return -1;
        st->x_goal[index][x] = value;
        st->x_moved[index] = 1;
        return 0;
    }
    if (param < 0 || param >= P_COUNT || (param != P_GAIN && target != T_INST)) return -1;
    st->live_goal[target][index][param] = value;
    return 0;
}

int st_studio_set_send(StStudio *st, int target, int index, int aux, float db)
{
    if (!st->live || (target != T_INST && target != T_BUS)) return -1;
    if (index < 0 || index >= st_studio_count(st, target)) return -1;
    if (!(db >= -1e6f && db <= 1e6f)) return -1;
    const Send *sends = target == T_INST ? st->s.inst[index].sends : st->s.bus[index].sends;
    const int nsend = target == T_INST ? st->s.inst[index].nsend : st->s.bus[index].nsend;
    for (int sd = 0; sd < nsend; sd++)
        if (sends[sd].aux == aux) {
            st->send_goal[(target == T_INST ? 0 : MAX_INST) + index][sd] = db;
            return 0;
        }
    return -1;   /* the score sends nothing from there to that aux */
}

int st_studio_rate(const StStudio *st) { return st->s.rate; }
int st_studio_is_loop(const StStudio *st) { return st->s.loop; }
long st_studio_total(const StStudio *st) { return st->total; }
long st_studio_position(const StStudio *st) { return st->pos; }
long st_studio_lead_in(const StStudio *st) { return st->keep_from; }
long st_studio_length(const StStudio *st) { return st->keep_frames; }

/* A note-on or note-off of pass `pass`, now. */
static void fire_event(StStudio *st, const Event *e, int pass)
{
    Score *const sp = &st->s;
    const Note *n = &sp->notes[e->note];
    Inst *in = &sp->inst[n->inst];
    if (!e->on) {
        for (int v = 0; v < MAX_VOICES; v++) {
            Voice *vc = &st->voices[v];
            if (!vc->active || vc->released || vc->live || vc->note != e->note || vc->pass != pass) continue;
            vc->released = 1;
            if (in->kind == KIND_SYNTH) st_synth_release(&vc->syn);
            else st_sampler_release(&vc->smp);
        }
        return;
    }
    /* the same seed in every pass */
    voice_on(st, n->inst, n->pitch, n->vel, n->rr, mix_seed(sp->seed, (uint32_t)e->note), e->note, pass, 0);
}

/* SONOMORPH: the ring's slot whose event is due first, in cmp_event's
 * order across passes (frame, offs before ons, the earlier pass, the
 * earlier note); *frame is that event's absolute frame. Only on a studio
 * with ring_n > 0. */
static int ring_first(const StStudio *st, long *frame)
{
    int best = 0;
    long best_frame = 0;
    const Event *be = NULL;
    for (int s = 0; s < st->ring_n; s++) {
        const Event *e = &st->ev[st->ring_cur[s]];
        long f = e->frame + st->ring_pass[s] * st->pass_frames;
        int earlier;
        if (!be) earlier = 1;
        else if (f != best_frame) earlier = f < best_frame;
        else if (e->on != be->on) earlier = e->on < be->on;
        else if (st->ring_pass[s] != st->ring_pass[best]) earlier = st->ring_pass[s] < st->ring_pass[best];
        else earlier = e->note < be->note;
        if (!earlier) continue;
        best = s;
        best_frame = f;
        be = e;
    }
    *frame = best_frame;
    return best;
}

int st_studio_block(StStudio *st, const float **left, const float **right)
{
    if (st->parsed_only) return 0;
    /* The names the render loop has always used. */
    Score *const sp = &st->s;
    StStudio *const rs = st;
    Voice *const voices = st->voices;
    float (*const ibuf)[2][ST_BLOCK] = st->ibuf;
    float (*const bbuf)[2][ST_BLOCK] = st->bbuf;
    float (*const abuf_in)[2][ST_BLOCK] = st->abuf_in;
    float (*const abuf_out)[2][ST_BLOCK] = st->abuf_out;
    float (*const mbuf)[ST_BLOCK] = st->mbuf;
    const Event *const ev = st->ev;
    const float R = st->R;
    const int fade = st->fade;
    const int nev = st->nev;
    const int have_lim = st->have_lim;
    const double len_secs = st->len_secs;
    const long total = st->total;
    const long pos = st->pos;
    int ei = st->ei;

    *left = mbuf[0];
    *right = mbuf[1];
    if (pos >= total) return 0;

    /* Events due now. */
    long next;
    if (st->ring_n) {
        /* SONOMORPH: a looping live studio replays the one pass of events
         * it holds; the ring says which pass each cursor is in. */
        for (;;) {
            int s = ring_first(st, &next);
            if (next > pos) break;
            fire_event(st, &ev[st->ring_cur[s]], (int)st->ring_pass[s]);
            if (++st->ring_cur[s] == nev) {
                st->ring_cur[s] = 0;
                st->ring_pass[s] += st->ring_n;
            }
        }
    } else {
        while (ei < nev && ev[ei].frame <= pos) {
            const Event *e = &ev[ei++];
            fire_event(st, e, e->pass);
        }
        next = ei < nev ? ev[ei].frame : total;
    }
    int n = (int)((next - pos) < ST_BLOCK ? (next - pos) : ST_BLOCK);
    if (n <= 0) n = 1;
    if (pos + n > total) n = (int)(total - pos);

    /* Beats at the block's start and end (passes repeat the score). */
    double t0 = (double)pos / R, t1 = (double)(pos + n) / R;
    double pass0 = sp->loop && len_secs > 0.0 ? floor(t0 / len_secs) * len_secs : 0.0;
    /* seconds -> beats by inverting the tempo map numerically (bisection) */
    double b0, b1;
    {
        double lo = 0, hi = sp->length * 2 + 1e6;
        double target = t0 - pass0;
        for (int it = 0; it < 60; it++) { double mid = (lo + hi) / 2; if (beat_secs(sp, mid) < target) lo = mid; else hi = mid; }
        b0 = lo;
        lo = 0; hi = sp->length * 2 + 1e6; target = t1 - pass0;
        for (int it = 0; it < 60; it++) { double mid = (lo + hi) / 2; if (beat_secs(sp, mid) < target) lo = mid; else hi = mid; }
        b1 = lo;
    }

    if (st->live) {
        /* The live offsets close 1 - 1/e of their distance every 8 ms. */
        const float c = 1.0f - expf(-(float)n / (0.008f * R));
        for (int t = 0; t < 4; t++)
            for (int i = 0; i < MAX_INST; i++)
                for (int q = 0; q < P_COUNT; q++) {
                    float now = st->live_now[t][i][q], goal = st->live_goal[t][i][q];
                    float nx = now + (goal - now) * c;
                    if (fabsf(goal - nx) < 1e-4f) nx = goal;
                    st->live_next[t][i][q] = nx;
                }
        for (int i = 0; i < sp->ninst; i++) {
            if (!st->x_moved[i]) continue;
            Inst *in = &sp->inst[i];
            for (int x = 0; x < X_COUNT; x++) {
                float now = st->x_now[i][x], goal = st->x_goal[i][x];
                float nx = now + (goal - now) * c;
                if (fabsf(goal - nx) < 1e-5f) nx = goal;
                st->x_next[i][x] = nx;
                /* The patch its voices read: the score's, plus the offset. */
                int off = in->kind == KIND_SYNTH ? x_table[x].synth : x_table[x].sampler;
                if (off < 0) continue;
                const char *base = in->kind == KIND_SYNTH ? (const char *)&st->synth0[i] : (const char *)&st->samp0[i];
                char *dst = in->kind == KIND_SYNTH ? (char *)&in->synth : (char *)&in->samp;
                float v0;
                memcpy(&v0, base + off, sizeof v0);
                v0 = clampx(v0 + nx, x_table[x].lo, x_table[x].hi);
                memcpy(dst + off, &v0, sizeof v0);
            }
        }
        for (int i = 0; i < MAX_INST + MAX_BUS; i++)
            for (int sd = 0; sd < MAX_SENDS; sd++) {
                float now = st->send_now[i][sd], goal = st->send_goal[i][sd];
                float nx = now + (goal - now) * c;
                if (fabsf(goal - nx) < 1e-4f) nx = goal;
                st->send_next[i][sd] = nx;
            }
    }

    memset(rs->ibuf, 0, sizeof rs->ibuf);
    memset(rs->bbuf, 0, sizeof rs->bbuf);
    memset(rs->abuf_in, 0, sizeof rs->abuf_in);
    memset(rs->abuf_out, 0, sizeof rs->abuf_out);
    memset(rs->mbuf, 0, sizeof rs->mbuf);

    /* Voices into their instrument. */
    for (int v = 0; v < MAX_VOICES; v++) {
        Voice *vc = &voices[v];
        if (!vc->active) continue;
        StVoiceMod mod = {1.0f, 1.0f,
                          lane_live(st, T_INST, vc->inst, P_CUTOFF, b0, 1),
                          lane_live(st, T_INST, vc->inst, P_PITCH, b0, 1)};
        if (vc->fade_left > 0) {
            int left = vc->fade_left - n;
            mod.gain0 = (float)vc->fade_left / (float)fade;
            mod.gain1 = left > 0 ? (float)left / (float)fade : 0.0f;
            vc->fade_left = left > 0 ? left : 0;
            if (left <= 0) vc->active = 0; /* this block is its last */
        }
        int alive = sp->inst[vc->inst].kind == KIND_SYNTH
            ? st_synth_render(&vc->syn, &mod, ibuf[vc->inst][0], ibuf[vc->inst][1], n)
            : st_sampler_render(&vc->smp, &mod, ibuf[vc->inst][0], ibuf[vc->inst][1], n);
        if (!alive || !vc->active) {
            vc->active = 0;
            vc->fade_left = 0;
        }
    }
    /* Instruments: gain (with its lane), pan, into the bus and sends. */
    for (int i = 0; i < sp->ninst; i++) {
        Inst *in = &sp->inst[i];
        float g0 = st_db_to_gain(in->gain_db + lane_live(st, T_INST, i, P_GAIN, b0, 0));
        float g1 = st_db_to_gain(in->gain_db + lane_live(st, T_INST, i, P_GAIN, b1, 1));
        /* Pan and send levels: the score's, constant over the block, or
         * (live) on their way to where they were last told to go. */
        float pl, pr, pl1, pr1;
        float s0[MAX_SENDS], s1[MAX_SENDS];
        pan_gains(in->pan, &pl, &pr);
        pl1 = pl;
        pr1 = pr;
        for (int sd = 0; sd < in->nsend; sd++) s0[sd] = s1[sd] = 1.0f;
        if (st->live) {
            pan_gains(in->pan + st->x_now[i][0], &pl, &pr);
            pan_gains(in->pan + st->x_next[i][0], &pl1, &pr1);
            for (int sd = 0; sd < in->nsend; sd++) {
                s0[sd] = st_db_to_gain(st->send_now[i][sd]);
                s1[sd] = st_db_to_gain(st->send_next[i][sd]);
            }
        }
        for (int k = 0; k < n; k++) {
            const float w = (float)k / (float)n;
            float g = g0 + (g1 - g0) * (float)k / (float)n;   /* this order: BRYX's rounding */
            float l = ibuf[i][0][k] * g * (pl + (pl1 - pl) * w), r = ibuf[i][1][k] * g * (pr + (pr1 - pr) * w);
            ibuf[i][0][k] = l;
            ibuf[i][1][k] = r;
            bbuf[in->bus][0][k] += l;
            bbuf[in->bus][1][k] += r;
            for (int sd = 0; sd < in->nsend; sd++) {
                const float sg = in->sends[sd].gain * (s0[sd] + (s1[sd] - s0[sd]) * w);
                abuf_in[in->sends[sd].aux][0][k] += l * sg;
                abuf_in[in->sends[sd].aux][1][k] += r * sg;
            }
        }
    }
    /* Buses: EQ, compressor (optionally keyed), gain, sends, master. */
    for (int b = 0; b < sp->nbus; b++) {
        Bus *bs = &sp->bus[b];
        if (bs->has_amp) st_amp_process(&bs->ampst, bbuf[b][0], bbuf[b][1], n);
        if (bs->cab) st_cab_process(&bs->cabst, bbuf[b][0], bbuf[b][1], n);
        if (bs->has_conv) st_conv_process(&bs->conv, bbuf[b][0], bbuf[b][1], n);
        for (int q = 0; q < bs->neq; q++) st_biquad_process(&bs->eq[q], bbuf[b][0], bbuf[b][1], n);
        if (bs->has_comp)
            st_comp_process(&bs->comp, bbuf[b][0], bbuf[b][1],
                            bs->key >= 0 ? ibuf[bs->key][0] : NULL,
                            bs->key >= 0 ? ibuf[bs->key][1] : NULL, n);
        float bs0[MAX_SENDS], bs1[MAX_SENDS];   /* live send levels, start and end */
        for (int sd = 0; sd < bs->nsend && st->live; sd++) {
            bs0[sd] = st_db_to_gain(st->send_now[MAX_INST + b][sd]);
            bs1[sd] = st_db_to_gain(st->send_next[MAX_INST + b][sd]);
        }
        float g0 = st_db_to_gain(bs->gain_db + lane_live(st, T_BUS, b, P_GAIN, b0, 0));
        float g1 = st_db_to_gain(bs->gain_db + lane_live(st, T_BUS, b, P_GAIN, b1, 1));
        for (int k = 0; k < n; k++) {
            float g = g0 + (g1 - g0) * (float)k / (float)n;
            float l = bbuf[b][0][k] * g, r = bbuf[b][1][k] * g;
            mbuf[0][k] += l;
            mbuf[1][k] += r;
            for (int sd = 0; sd < bs->nsend; sd++) {
                float sg = bs->sends[sd].gain;
                if (st->live) sg *= bs0[sd] + (bs1[sd] - bs0[sd]) * (float)k / (float)n;
                abuf_in[bs->sends[sd].aux][0][k] += l * sg;
                abuf_in[bs->sends[sd].aux][1][k] += r * sg;
            }
        }
    }
    /* Aux returns into the master. */
    for (int a = 0; a < sp->naux; a++) {
        Aux *x = &sp->aux[a];
        if (x->kind == 0) st_reverb_process(&x->rv, abuf_in[a][0], abuf_in[a][1], abuf_out[a][0], abuf_out[a][1], n);
        else st_delay_process(&x->dl, abuf_in[a][0], abuf_in[a][1], abuf_out[a][0], abuf_out[a][1], n);
        float g0 = st_db_to_gain(x->gain_db + lane_live(st, T_AUX, a, P_GAIN, b0, 0));
        float g1 = st_db_to_gain(x->gain_db + lane_live(st, T_AUX, a, P_GAIN, b1, 1));
        for (int k = 0; k < n; k++) {
            float g = g0 + (g1 - g0) * (float)k / (float)n;
            mbuf[0][k] += abuf_out[a][0][k] * g;
            mbuf[1][k] += abuf_out[a][1][k] * g;
        }
    }
    /* Master. */
    {
        float g0 = st_db_to_gain(sp->master_gain_db + lane_live(st, T_MASTER, 0, P_GAIN, b0, 0));
        float g1 = st_db_to_gain(sp->master_gain_db + lane_live(st, T_MASTER, 0, P_GAIN, b1, 1));
        for (int k = 0; k < n; k++) {
            float g = g0 + (g1 - g0) * (float)k / (float)n;
            mbuf[0][k] *= g;
            mbuf[1][k] *= g;
        }
        if (sp->master_has_comp) st_comp_process(&sp->master_comp, mbuf[0], mbuf[1], NULL, NULL, n);
        if (have_lim) st_limiter_process(&st->lim, mbuf[0], mbuf[1], n);
    }
    if (st->live) {
        memcpy(st->live_now, st->live_next, sizeof st->live_now);
        memcpy(st->x_now, st->x_next, sizeof st->x_now);
        memcpy(st->send_now, st->send_next, sizeof st->send_now);
    }
    st->ei = ei;
    st->pos = pos + n;
    return n;
}

int st_render_score(const char *path, int rate, StRender *out, char *err, size_t errlen)
{
    return st_render_score_lib(path, rate, NULL, out, err, errlen);
}

/* SONOMORPH: the offline render is the block render run to its end. What
 * is only an offline matter stays here: dropping the lead-in, keeping the
 * piece, and a loop's seam. */
int st_render_score_lib(const char *path, int rate, const char *library, StRender *out,
                        char *err, size_t errlen)
{
    int rc = -1;
    float *pcm = NULL;
    float *seam = NULL;   /* a loop's overlap past its end */

    memset(out, 0, sizeof *out);
    StStudio *st = st_studio_open(path, rate, library, err, errlen);
    if (!st) return -1;
    const long keep_from = st->keep_from, keep_frames = st->keep_frames, overlap = st->overlap;
    pcm = calloc((size_t)keep_frames * 2, sizeof *pcm);
    seam = calloc((size_t)overlap * 2 + 1, sizeof *seam);
    if (!pcm || !seam) {
        if (err && errlen) snprintf(err, errlen, "%s:0: out of memory", path);
        goto done;
    }
    const float *l, *r;
    for (;;) {
        const long pos = st->pos;
        const int n = st_studio_block(st, &l, &r);
        if (n <= 0) break;
        for (int k = 0; k < n; k++) {
            long f = pos + k - keep_from;
            if (f < 0) continue;
            float *dst = f < keep_frames ? &pcm[f * 2] : &seam[(f - keep_frames) * 2];
            dst[0] = l[k];
            dst[1] = r[k];
        }
    }
    /* The seam: the kept pass's start fades in under the true continuation
     * of its end. Both hold the same notes (every pass plays the same
     * voices), so a linear crossfade keeps their level. */
    for (long i = 0; i < overlap; i++) {
        float w = (float)i / (float)overlap;
        for (int c = 0; c < 2; c++)
            pcm[i * 2 + c] = seam[i * 2 + c] * (1.0f - w) + pcm[i * 2 + c] * w;
    }

    out->frames = pcm;
    out->frame_count = (int)keep_frames;
    out->rate = st->s.rate;
    out->loop = st->s.loop;
    pcm = NULL;
    rc = 0;
done:
    free(pcm);
    free(seam);
    st_studio_close(st);
    return rc;
}

void st_render_free(StRender *r)
{
    free(r->frames);
    r->frames = NULL;
    r->frame_count = 0;
}

/* ------------------------------------------------------------------ */
/* SONOMORPH: a parsed score, through views (sonomorph_score.h).        */

StStudio *sono_score_parse(const char *path, const char *library, char *err, size_t errlen)
{
    StStudio *st = calloc(1, sizeof *st);
    if (!st) {
        if (err && errlen) snprintf(err, errlen, "%s: out of memory", path);
        return NULL;
    }
    Score *const sp = &st->s;
    if (library) snprintf(sp->library, sizeof sp->library, "%s", library);
    sp->err = err;
    sp->errlen = errlen;
    sp->rate = ST_DEFAULT_RATE;
    sp->seed = 1;
    st->parsed_only = 1;
    if (parse_file(sp, path, 0)) {
        st_studio_close(st);
        return NULL;
    }
    apply_swing(sp);
    /* The defaults studio_open applies before it builds anything, so the
     * view says what a render would use. */
    if (!sp->ntempo) { sp->tempo_beat[0] = 0; sp->tempo_bpm[0] = 120; sp->ntempo = 1; }
    sort_tempo(sp);
    if (!sp->nbus) {
        memset(&sp->bus[0], 0, sizeof sp->bus[0]);
        snprintf(sp->bus[0].name, sizeof sp->bus[0].name, "main");
        sp->bus[0].key = -1;
        sp->nbus = 1;
    }
    for (int i = 0; i < sp->ninst; i++) {
        if (sp->inst[i].bus < 0) sp->inst[i].bus = 0;
        if (sp->inst[i].poly < 1) sp->inst[i].poly = 1;
    }
    sp->err = NULL;
    sp->errlen = 0;
    return st;
}

static void sono_copy_name(char *out, size_t n, const char *in)
{
    /* Not strnlen: POSIX 2008, which _XOPEN_SOURCE=600 hides on macOS. */
    const char *end = memchr(in, 0, n - 1);
    size_t len = end ? (size_t)(end - in) : n - 1;
    memcpy(out, in, len);
    out[len] = 0;
}

void sono_score_info(const StStudio *st, SonoScoreInfo *out)
{
    const Score *s = &st->s;
    memset(out, 0, sizeof *out);
    sono_copy_name(out->title, sizeof out->title, s->title);
    out->rate = s->rate;
    out->loop = s->loop;
    out->length = s->length;
    out->tail = s->tail;
    out->tempo_count = s->ntempo;
    out->instrument_count = s->ninst;
    out->bus_count = s->nbus;
    out->aux_count = s->naux;
    out->note_count = s->nnotes;
    out->ramp_count = s->nramps;
    out->input_count = s->ninputs;
    out->has_limit = s->has_limit;
    out->limit_db = s->limit_db;
    out->limit_true_peak = s->limit_tp;
    out->master_gain_db = s->master_gain_db;
}

int sono_score_tempo(const StStudio *st, int index, SonoTempoInfo *out)
{
    const Score *s = &st->s;
    if (index < 0 || index >= s->ntempo) return -1;
    out->beat = s->tempo_beat[index];
    out->bpm = s->tempo_bpm[index];
    return 0;
}

int sono_score_instrument(const StStudio *st, int index, SonoScoreInstrumentInfo *out)
{
    const Score *s = &st->s;
    if (index < 0 || index >= s->ninst) return -1;
    const Inst *in = &s->inst[index];
    memset(out, 0, sizeof *out);
    sono_copy_name(out->name, sizeof out->name, in->name);
    out->kind = in->kind;
    out->bus = in->bus;
    out->gain_db = in->gain_db;
    out->pan = in->pan;
    out->polyphony = in->poly;
    out->send_count = in->nsend;
    if (in->kind == KIND_SAMPLER) sono_copy_name(out->sample_map, sizeof out->sample_map, in->sfz);
    return 0;
}

int sono_score_bus(const StStudio *st, int index, SonoScoreBusInfo *out)
{
    const Score *s = &st->s;
    if (index < 0 || index >= s->nbus) return -1;
    const Bus *b = &s->bus[index];
    memset(out, 0, sizeof *out);
    sono_copy_name(out->name, sizeof out->name, b->name);
    out->gain_db = b->gain_db;
    out->eq_count = b->neq;
    out->has_comp = b->has_comp;
    out->key = b->key;
    out->send_count = b->nsend;
    return 0;
}

int sono_score_aux(const StStudio *st, int index, SonoScoreAuxInfo *out)
{
    const Score *s = &st->s;
    if (index < 0 || index >= s->naux) return -1;
    const Aux *a = &s->aux[index];
    memset(out, 0, sizeof *out);
    sono_copy_name(out->name, sizeof out->name, a->name);
    out->kind = a->kind;
    out->gain_db = a->gain_db;
    return 0;
}

const char *sono_score_input(const StStudio *st, int index, int *kind)
{
    const Score *s = &st->s;
    if (index < 0 || index >= s->ninputs) return NULL;
    if (kind) *kind = s->inputs[index].kind;
    return s->inputs[index].path;
}

long sono_score_view_size(int which)
{
    switch (which) {
    case 0: return (long)sizeof(SonoScoreInfo);
    case 1: return (long)sizeof(SonoTempoInfo);
    case 2: return (long)sizeof(SonoScoreInstrumentInfo);
    case 3: return (long)sizeof(SonoScoreBusInfo);
    case 4: return (long)sizeof(SonoScoreAuxInfo);
    default: return -1;
    }
}
