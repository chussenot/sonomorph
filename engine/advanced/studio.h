/*
 * studio.h: BRYX's float stereo renderer (BRYX addition to the Electric
 * Pulse fork; see PROVENANCE.md and docs/design/orchestral-score.md).
 *
 * The ABC path (abc.c, audio_mix.c) renders the existing cues and stays
 * as it is. The studio renders `.score` files: timed notes in beats on
 * named instruments (sampled orchestra or analog-style synth), group
 * buses, aux returns (reverb, delay) and a master with a limiter, in
 * 32-bit float stereo at 48 kHz.
 *
 * Modules, one owner each:
 *   studio_synth.{h,c}   StSynthVoice: the analog-style voice
 *   studio_sampler.{h,c} StSampleSet, StSamplerVoice: SFZ-subset sampler
 *   studio_fx.{h,c}      StReverb, StDelay, StBiquad, StComp, StLimiter
 *   studio.c             the .score parser, scheduler, mixer and render
 *
 * Rules for every module:
 *   - Deterministic: the same input renders the same bytes. Randomness
 *     only from st_rand (a seeded xorshift), never rand() or time.
 *   - Build-time only: allocation is fine in *_init / *_load, never per
 *     sample.
 *   - Frequencies and times in Hz and seconds, gains linear unless a name
 *     says _db, so nothing depends on the sample rate implicitly.
 *   - Voices and effects ADD into the buffers they are given; the caller
 *     zeroes them.
 */
#ifndef BRYX_STUDIO_H
#define BRYX_STUDIO_H

#include <stddef.h>
#include <stdint.h>

#define ST_DEFAULT_RATE 48000
/* Frames per processing block: modulation (automation, swells) is given
 * per block and interpolated linearly across it. */
#define ST_BLOCK 32

/* ------------------------------------------------------------------ */
/* Shared helpers (studio_common.c defines them).                      */

/* xorshift32; *state must start non-zero. Returns 0..2^32-1. */
uint32_t st_rand(uint32_t *state);
/* Uniform in [-1, 1). */
float st_randf(uint32_t *state);
float st_db_to_gain(float db);
float st_midi_to_hz(float note);

/* An ADSR in seconds; sustain is a level 0..1. Exponential segments:
 * attack rises toward 1.0 with an RC curve aimed slightly above it,
 * decay and release fall exponentially toward their target (time = the
 * time to cover ~99% of the way). */
typedef struct {
    float attack, decay, sustain, release;
} StAdsr;

typedef struct {
    int stage;     /* 0 idle, 1 attack, 2 decay, 3 sustain, 4 release */
    float level;
} StEnv;

void st_env_on(StEnv *e);
void st_env_off(StEnv *e);
/* One sample; returns the level. Reaching ~0 in release ends it (stage 0). */
float st_env_next(StEnv *e, const StAdsr *a, float rate);

/* Per-block modulation from the mixer (automation lanes, expression).
 * gain0 -> gain1 ramps linearly over the block; the rest are constant
 * for the block. */
typedef struct {
    float gain0, gain1;    /* linear */
    float cutoff_oct;      /* added to the filter cutoff, octaves */
    float pitch_cents;     /* added to the pitch */
} StVoiceMod;

/* ------------------------------------------------------------------ */
/* Synth patch (filled by the .score parser, played by studio_synth).  */

typedef enum {
    ST_WAVE_SAW = 0, ST_WAVE_SQUARE, ST_WAVE_PULSE, ST_WAVE_TRIANGLE,
    ST_WAVE_SINE, ST_WAVE_NOISE,
    ST_WAVE_PLUCK             /* a plucked string (studio_synth.h) */
} StWave;

typedef enum {
    ST_FILTER_NONE = 0, ST_FILTER_LP, ST_FILTER_HP, ST_FILTER_BP,
    ST_FILTER_LADDER          /* 4-pole resonant low-pass */
} StFilterMode;

typedef enum {
    ST_LFO_SINE = 0, ST_LFO_TRIANGLE, ST_LFO_SQUARE, ST_LFO_SAMPLE_HOLD
} StLfoShape;

typedef struct {
    StLfoShape shape;
    float rate_hz;
    float delay;           /* seconds before it fades in (over the same time) */
    float to_pitch_cents;
    float to_cutoff_oct;
    float to_amp;          /* 0..1: depth of amplitude dip */
    float to_pan;          /* 0..1 */
    float to_pulse_width;  /* 0..0.45 */
} StLfo;

typedef struct {
    StWave wave;
    float pulse_width;     /* 0.05..0.95, for ST_WAVE_PULSE */
    int stack;             /* 1..7 detuned copies */
    float detune_cents;    /* spread between the outermost copies */
    float stereo_spread;   /* 0..1: copies panned across the field */
    float sub_level;       /* 0..1: a sine one octave down */
    float noise_level;     /* 0..1: white noise added */
    StAdsr amp;
    StFilterMode filter;
    float cutoff_hz;
    float resonance;       /* 0..1 (1 = self-oscillation edge) */
    float key_track;       /* 0..1: cutoff follows the note */
    float env_amount_oct;  /* filter envelope depth, octaves (may be < 0) */
    StAdsr filter_env;
    float velocity_to_cutoff_oct; /* extra cutoff at full velocity */
    float drive;           /* 0..1: soft saturation before the filter */
    float pitch_env_semis; /* a note starts this far off and sweeps home */
    float pitch_env_time;  /* seconds */
    float glide_time;      /* seconds; legato glide when > 0 */
    int mono;              /* 1: one voice per instrument, legato */
    StLfo lfo[2];
    /* A pick: a burst of noise at the start of a note (0 = none), dying
     * away over pick_time seconds. Any wave; a plucked string takes it
     * into the string instead of beside it. */
    float pick_level;      /* 0..1 */
    float pick_time;       /* seconds to -40 dB */
    /* ST_WAVE_PLUCK only. */
    float pluck_decay;     /* seconds for the fundamental to fall 60 dB */
    float pluck_bright;    /* 0..1: how long the high partials ring */
    float pluck_pos;       /* 0..0.5: where the pick is along the string */
    float pickup_pos;      /* 0..0.5: where the pickup is; 0 = none */
} StSynthPatch;

void st_synth_patch_default(StSynthPatch *p);

/* ------------------------------------------------------------------ */
/* Sampler patch (instrument-level settings on top of the SFZ map).    */

typedef struct {
    StAdsr amp;            /* attack/decay/sustain/release over the sample */
    float velocity_curve;  /* gain = (velocity/127)^curve; 0 -> 1.7 */
    float start_offset;    /* seconds skipped at the start (softer attacks) */
    float tune_cents;
    int stack;             /* 1..4 copies (a solo player -> a section) */
    float stack_detune_cents;
    float stack_delay;     /* seconds of spread between the copies' onsets */
    float stereo_spread;   /* 0..1 for stacked copies */
} StSamplerPatch;

void st_sampler_patch_default(StSamplerPatch *p);

/* ------------------------------------------------------------------ */
/* Effects parameter blocks (studio_fx).                               */

typedef struct {
    float rt60;            /* seconds of decay to -60 dB */
    float predelay;        /* seconds */
    float size;            /* 0..1: delay-line lengths (room scale) */
    float damping_hz;      /* high-frequency loss in the tail */
    float low_cut_hz;      /* high-pass on the input */
    float width;           /* 0..1 stereo width of the return */
    float mod_depth;       /* 0..1 gentle delay-line modulation */
} StReverbParams;

/* room, stage, hall, long (the four spaces of the design). */
int st_reverb_preset(const char *name, StReverbParams *out);

typedef struct {
    float time_l, time_r;  /* seconds (the parser converts beats) */
    float feedback;        /* 0..0.95 */
    int ping_pong;         /* 1: the repeats alternate sides */
    float low_cut_hz;      /* in the feedback path */
    float high_cut_hz;     /* in the feedback path */
} StDelayParams;

typedef struct {
    float threshold_db;
    float ratio;           /* >= 1 */
    float attack, release; /* seconds */
    float knee_db;
    float makeup_db;
} StCompParams;

/* ------------------------------------------------------------------ */
/* Rendering a .score (studio.c).                                      */

typedef struct {
    float *frames;         /* interleaved stereo, frame_count * 2 floats */
    int frame_count;
    int rate;
    int loop;              /* 1: a loop (its end flows into its start) */
} StRender;

/* Render the .score at `path` at `rate` Hz (0 = the score's own `rate`,
 * else ST_DEFAULT_RATE). Returns 0 on success; on failure fills err. */
int st_render_score(const char *path, int rate, StRender *out, char *err, size_t errlen);
/* SONOMORPH: as st_render_score, and a path written @library/... (in an
 * `include` or an `sfz=`) resolves against `library`, the instrument
 * library's directory. NULL: no library. Reentrant, like st_render_score:
 * each call keeps its state on the heap. */
int st_render_score_lib(const char *path, int rate, const char *library, StRender *out,
                        char *err, size_t errlen);
void st_render_free(StRender *r);

/* ------------------------------------------------------------------ */
/* SONOMORPH: rendering a .score a block at a time (studio.c).          */
/* st_render_score is this, run to its end. A caller that wants the     */
/* audio as it is made (a preview, a player) asks for the blocks.       */

typedef struct StStudio StStudio;

/* Open the .score at `path` as st_render_score_lib would. NULL on failure,
 * with err filled. Everything that allocates or reads a file happens here:
 * the samples are loaded, the effects built, the notes scheduled. */
StStudio *st_studio_open(const char *path, int rate, const char *library, char *err, size_t errlen);
void st_studio_close(StStudio *st);

/* Render the next block: 1 to ST_BLOCK frames, fewer where a note starts
 * or ends inside it, so that every note is sample-accurate. *left and
 * *right point at the block, valid until the next call. Returns the frame
 * count, or 0 once st_studio_total frames have been rendered. Does not
 * allocate, lock or read a file. */
int st_studio_block(StStudio *st, const float **left, const float **right);

/* ------------------------------------------------------------------ */
/* SONOMORPH: playing the studio from outside.                          */

/* What a name or a parameter belongs to, and the parameters there are.
 * The first three are the ones a `ramp` line automates. The rest are an
 * instrument's only: its pan, and values of its patch, each in the unit
 * its patch key is written in (docs/advanced.md) and held to that key's
 * range. A sampled instrument has pan and the four envelope times. */
enum { ST_TARGET_INST = 0, ST_TARGET_BUS, ST_TARGET_AUX, ST_TARGET_MASTER };
enum {
    ST_PARAM_GAIN = 0, ST_PARAM_CUTOFF, ST_PARAM_PITCH,
    ST_PARAM_PAN,
    ST_PARAM_RES,
    ST_PARAM_ATTACK, ST_PARAM_DECAY, ST_PARAM_SUSTAIN, ST_PARAM_RELEASE,
    ST_PARAM_FENV,
    ST_PARAM_FATTACK, ST_PARAM_FDECAY, ST_PARAM_FSUSTAIN, ST_PARAM_FRELEASE,
    ST_PARAM_DRIVE, ST_PARAM_SUB, ST_PARAM_NOISE, ST_PARAM_PW,
    ST_PARAM_LFO1_RATE, ST_PARAM_LFO1_PITCH, ST_PARAM_LFO1_CUTOFF, ST_PARAM_LFO1_AMP,
    ST_PARAM_LFO2_RATE, ST_PARAM_LFO2_PITCH, ST_PARAM_LFO2_CUTOFF, ST_PARAM_LFO2_AMP,
    ST_PARAM_GLIDE,
    ST_PARAM_COUNT
};

/* Open a .score to be played: its instruments, buses and effects are the
 * rig. It needs no `length`, never ends (st_studio_block always returns a
 * block) and does not loop; the notes it holds, if any, play once from the
 * start, as a backing. The functions below then play it.
 *
 * They are not thread-safe: call them from the thread that calls
 * st_studio_block, between blocks. None allocates, locks or reads a file.
 * On a studio opened with st_studio_open they do nothing and return -1. */
StStudio *st_studio_open_live(const char *path, int rate, const char *library, char *err, size_t errlen);

/* SONOMORPH: as st_studio_open_live, but a `loop on` score repeats without
 * end: every pass plays its notes again (the same seeds and round robins,
 * as st_render_score's passes do), and the effects run on across the
 * seam, so a reverb's tail or an echo lands in the next pass exactly as it
 * does in the rendered loop. It needs `length` then; st_studio_length is
 * one pass, and the passes start st_studio_lead_in frames in, one
 * st_studio_length apart. A score without `loop on` plays as
 * st_studio_open_live's. */
StStudio *st_studio_open_live_loop(const char *path, int rate, const char *library, char *err, size_t errlen);

/* The instruments, buses and aux returns, by name. */
int st_studio_count(const StStudio *st, int target);
const char *st_studio_name(const StStudio *st, int target, int index);
int st_studio_find(const StStudio *st, int target, const char *name);   /* -1: none */

/* Start a note now (at the next block): pitch 0..127, may be fractional;
 * velocity 1..127. 0, or -1 for a bad argument. Polyphony, voice stealing
 * and a mono instrument's legato are the score's. */
int st_studio_note_on(StStudio *st, int inst, float pitch, int velocity);
/* Release the live notes of that pitch on that instrument: how many. A
 * mono instrument answers to the pitch it was last given. */
int st_studio_note_off(StStudio *st, int inst, float pitch);
/* Release every live note. */
void st_studio_all_off(StStudio *st);

/* Move a parameter: an offset added to what the score says, as a `ramp`
 * would add it. Gain in dB (any target); cutoff in octaves and pitch in
 * cents (instruments); pan and the patch values as the enum says. It gets
 * there over a few milliseconds. 0, or -1 for a bad argument, which
 * includes a parameter the instrument's kind does not have.
 *
 * A synth's voices read its patch as they sound, so a moved value is
 * heard on the notes already held. A sampled instrument's envelope is
 * taken when a note starts: a move is heard from the next note. */
int st_studio_set(StStudio *st, int target, int index, int param, float value);
/* Move a send's level: dB added to the level the score gave it, from an
 * instrument or a bus to an aux. -1 where the score has no such send: a
 * rig that wants one to open up declares it, however low. */
int st_studio_set_send(StStudio *st, int target, int index, int aux, float db);

int st_studio_rate(const StStudio *st);
int st_studio_is_loop(const StStudio *st);
/* SONOMORPH: the voices sounding now, releases and stolen fades included,
 * out of the MAX_VOICES the studio holds: what the next block's cost is
 * close to linear in. Reads the voice array; allocates nothing. */
int st_studio_active_voices(const StStudio *st);
/* Frames st_studio_block renders in all, and how many it has rendered. */
long st_studio_total(const StStudio *st);
long st_studio_position(const StStudio *st);
/* The frames before the score proper: the master limiter's latency and,
 * for a loop, its warm-up passes. st_render_score drops them. */
long st_studio_lead_in(const StStudio *st);
/* The frames of the piece and its tail, or of one pass of a loop: what
 * st_render_score keeps, starting at st_studio_lead_in. A loop renders a
 * little more after them, for its seam. */
long st_studio_length(const StStudio *st);

#endif
