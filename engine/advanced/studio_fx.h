/*
 * studio_fx.h: the studio's effects (BRYX addition; see studio.h).
 *
 *   StReverb   stereo 8-line feedback delay network (the four spaces)
 *   StDelay    stereo / ping-pong delay with filtered feedback
 *   StBiquad   RBJ-cookbook biquads (low/high-pass, peak, shelves)
 *   StComp     feed-forward compressor, stereo-linked, keyable
 *   StLimiter  lookahead peak limiter (the master's last stage)
 *
 * Conventions (studio.h): parameters in Hz, seconds and dB so behaviour
 * does not depend on the sample rate; *_init may allocate, *_process
 * never does; same input, same output bytes.
 *
 * Effects that make a NEW signal (reverb, delay) ADD it into the output
 * buffers they are given, like the voices. Effects that change a signal
 * (biquad, compressor, limiter) work in place.
 */
#ifndef BRYX_STUDIO_FX_H
#define BRYX_STUDIO_FX_H

#include "studio.h"

/* ------------------------------------------------------------------ */
/* Biquad (Robert Bristow-Johnson, "Cookbook formulae for audio EQ     */
/* biquad filter coefficients"). Stereo state, transposed direct form  */
/* II in double precision (low corner frequencies at 48 kHz are        */
/* ill-conditioned in float).                                          */

typedef struct {
    double b0, b1, b2, a1, a2; /* normalised: a0 = 1 */
    double z1[2], z2[2];       /* per-channel state */
} StBiquad;

/* The design functions set the coefficients and leave the state alone,
 * so a filter can be retuned between blocks without a click. A new
 * filter needs st_biquad_reset (or a zeroed struct) once. Frequencies
 * are clamped into (1 Hz, 0.49 * rate). */
void st_biquad_lowpass(StBiquad *b, float rate, float hz, float q);
void st_biquad_highpass(StBiquad *b, float rate, float hz, float q);
void st_biquad_peak(StBiquad *b, float rate, float hz, float q, float gain_db);
/* Shelves with RBJ slope S = 1; `hz` is the midpoint, where the gain is
 * gain_db / 2. */
void st_biquad_lowshelf(StBiquad *b, float rate, float hz, float gain_db);
void st_biquad_highshelf(StBiquad *b, float rate, float hz, float gain_db);
/* A pass-through (b0 = 1): what a disabled band is set to. */
void st_biquad_identity(StBiquad *b);
void st_biquad_reset(StBiquad *b);
/* In place; r may be NULL for a mono signal (channel 0's state). */
void st_biquad_process(StBiquad *b, float *l, float *r, int n);

/* ------------------------------------------------------------------ */
/* Reverb: an 8-line FDN (see studio_fx.c for the design and sources). */

#define ST_FDN_LINES 8
#define ST_ER_TAPS 6
#define ST_FDN_LFOS 4

typedef struct {
    float rate;
    StReverbParams p;
    /* input: high-pass, then a stereo pre-delay line the early
     * reflections tap */
    StBiquad low_cut;
    float *pre_l, *pre_r;
    int pre_cap, pre_w, pre_delay;
    int er_tap_l[ST_ER_TAPS], er_tap_r[ST_ER_TAPS]; /* frames after pre_delay */
    float er_gain[ST_ER_TAPS];
    /* the network */
    float *line[ST_FDN_LINES];
    int line_cap[ST_FDN_LINES], line_len[ST_FDN_LINES], line_w[ST_FDN_LINES];
    float fb_gain[ST_FDN_LINES];  /* g_i: decay per pass at low frequency */
    float damp_a[ST_FDN_LINES];   /* one-pole low-pass pole per line */
    float damp_b[ST_FDN_LINES];   /* g_i * (1 - a_i) */
    float damp_z[ST_FDN_LINES];   /* its state */
    /* slow sine LFOs on the four longest lines (rotating phasors) */
    double lfo_c[ST_FDN_LFOS], lfo_s[ST_FDN_LFOS];
    double lfo_rc[ST_FDN_LFOS], lfo_rs[ST_FDN_LFOS];
    float mod_samples;            /* peak excursion, frames */
    float out_gain;               /* late-tail normalisation */
    float width;
    float *mem;                   /* one allocation behind every buffer */
} StReverb;

/* 0 ok, -1 on bad arguments or allocation failure. */
int st_reverb_init(StReverb *r, float rate, const StReverbParams *p);
void st_reverb_free(StReverb *r);
/* ADDS the wet signal into out_l/out_r; in and out must not alias. */
void st_reverb_process(StReverb *r, const float *in_l, const float *in_r,
                       float *out_l, float *out_r, int n);
/* st_reverb_preset is declared in studio.h. */

/* ------------------------------------------------------------------ */
/* Delay: stereo or ping-pong, filtered feedback, fractional times.    */

typedef struct {
    float rate;
    StDelayParams p;
    float *buf_l, *buf_r;
    int cap, w;
    double cur_l, cur_r;          /* delay in frames, gliding toward... */
    double tgt_l, tgt_r;          /* ...these (st_delay_set_params) */
    double glide;                 /* one-pole coefficient for the glide */
    StBiquad low_cut, high_cut;   /* in the feedback loop */
    float *mem;
} StDelay;

/* max_seconds bounds every later time (allocated here). 0 ok, -1 error. */
int st_delay_init(StDelay *d, float rate, const StDelayParams *p, float max_seconds);
void st_delay_free(StDelay *d);
/* New times / feedback / filters (a tempo ramp). Times glide to the new
 * values over ~20 ms, so changing them per block does not click. */
void st_delay_set_params(StDelay *d, const StDelayParams *p);
/* ADDS the repeats (no dry signal) into out_l/out_r; in and out must not
 * alias. The first repeat is at time_l (and time_r) at unity gain; each
 * later one is `feedback` times the previous, through the loop filters. */
void st_delay_process(StDelay *d, const float *in_l, const float *in_r,
                      float *out_l, float *out_r, int n);

/* ------------------------------------------------------------------ */
/* Compressor: feed-forward, log-domain smooth decoupled peak detector */
/* (Giannoulis, Massberg & Reiss 2012), stereo-linked.                 */

typedef struct {
    float rate;
    StCompParams p;
    double att_coef, rel_coef;
    double hold_db;               /* peak-held gain reduction, dB */
    double gr_db;                 /* smoothed gain reduction, dB >= 0 */
} StComp;

void st_comp_init(StComp *c, float rate, const StCompParams *p);
/* In place. key_l/key_r: an external sidechain, or NULL to key on l/r
 * themselves (key_r NULL with key_l set keys on key_l alone). The level
 * is the sample peak max(|key_l|, |key_r|), so a steady sine at -10 dBFS
 * (peak) reads -10 dB. */
void st_comp_process(StComp *c, float *l, float *r, const float *key_l,
                     const float *key_r, int n);
/* Current gain reduction in dB, as a positive number (makeup excluded). */
float st_comp_gain_reduction_db(const StComp *c);

/* ------------------------------------------------------------------ */
/* Lookahead limiter.                                                  */

/* SONOMORPH: the true-peak detector's polyphase interpolator: ST_TP_OVER
 * phases of up to ST_TP_TAPS taps (odd) from a prototype of
 * ST_TP_OVER * (ST_TP_TAPS - 1) + 1 taps; its delay is ST_TP_DELAY
 * frames. */
#define ST_TP_OVER 4
#define ST_TP_TAPS 49
#define ST_TP_DELAY ((ST_TP_TAPS - 1) / 2)

typedef struct {
    float rate;
    float ceiling;                /* linear */
    int look;                     /* lookahead, frames: the detector's window */
    int delay;                    /* audio delay = latency: look, plus
                                   * ST_TP_DELAY for a true-peak detector */
    int tp;                       /* SONOMORPH: 1 = true-peak detector */
    double rel_coef;
    /* audio delay line (delay frames, per channel) */
    float *dl_l, *dl_r;
    int dl_pos;
    /* SONOMORPH: true-peak detector: the last ST_TP_TAPS input frames and
     * the interpolating phases (phase 0 has ST_TP_TAPS taps, the others
     * one fewer) */
    float *tp_l, *tp_r;
    int tp_pos;
    float fir[ST_TP_OVER][ST_TP_TAPS];
    int ntap[ST_TP_OVER];
    /* sliding minimum of the required gain over look + 1 frames: a
     * monotonic deque in a ring of look + 1 slots */
    long long *dq_idx;
    float *dq_val;
    int dq_head, dq_count;
    long long t;                  /* frames processed */
    /* release-smoothed gain, then a box average over look + 1 frames */
    double env;
    double *box;
    double box_sum;
    int box_pos;
    long long clamps;             /* last-resort clamps (should stay 0) */
    void *mem;
} StLimiter;

/* ceiling_db (e.g. -1), lookahead and release in seconds. 0 ok, -1 error. */
int st_limiter_init(StLimiter *lm, float rate, float ceiling_db, float lookahead,
                    float release);
/* SONOMORPH: the same with a choice of detector. true_peak = 0 is the
 * sample peak, as st_limiter_init; 1 measures the peak between samples
 * too, on an oversampled copy (ITU-R BS.1770's method), so ceiling_db
 * is in dBTP and the latency grows by ST_TP_DELAY frames. */
int st_limiter_init_tp(StLimiter *lm, float rate, float ceiling_db, float lookahead,
                       float release, int true_peak);
void st_limiter_free(StLimiter *lm);
/* In place; the output is the input delayed by st_limiter_latency frames
 * with its sample peaks (true peaks, for a true-peak detector) held at or
 * below the ceiling. */
void st_limiter_process(StLimiter *lm, float *l, float *r, int n);
int st_limiter_latency(const StLimiter *lm);

/* SONOMORPH: an amp. The summed bus is tightened (a one-pole high-pass
 * at 110 Hz, as a guitar amp's input does), driven into an asymmetric
 * tanh at up to +40 dB at twice the rate, and DC-blocked. Chords distort
 * as one signal, so their notes beat against each other as through a
 * real amp. Follow it with the bus EQ, which acts as the cabinet. */
typedef struct {
    float pre, out;          /* drive gain into the shaper; output level */
    float hp_a, hp_x, hp_y[2], hp_xl[2];
    float dc_a, dc_x[2], dc_y[2];
    float prev[2];           /* the last input, for the 2x interpolation */
} StAmp;

void st_amp_init(StAmp *a, float rate, float drive);
void st_amp_process(StAmp *a, float *l, float *r, int n);

/* SONOMORPH: a guitar cabinet, as a close microphone hears it: what
 * follows an amp. A speaker in a box is a band-pass with a character:
 * a resonant high-pass where the cone and the box resonate, a dip in
 * the low mids, a presence peak where the cone breaks up, and above
 * that a fall far steeper than an EQ band's (fourth order here), which
 * is what takes the fizz off a distorted signal. A fixed cascade of
 * ST_CAB_BANDS biquads. Models: ST_CAB_4X12 (closed back: deep, dark)
 * and ST_CAB_1X12 (open back: lighter lows, more upper mids). */
#define ST_CAB_BANDS 6
enum { ST_CAB_4X12 = 1, ST_CAB_1X12 = 2 };
typedef struct {
    StBiquad band[ST_CAB_BANDS];
} StCab;

void st_cab_init(StCab *c, float rate, int model);
void st_cab_process(StCab *c, float *l, float *r, int n);

/* SONOMORPH: convolution with an impulse response (a recorded cabinet):
 * uniformly partitioned overlap-save. The response is cut into
 * ST_CONV_B-sample partitions held as spectra; each block of ST_CONV_B
 * input samples is transformed once (a 2 ST_CONV_B complex FFT) and
 * multiplied against every partition through a frequency-domain delay
 * line. Input is gathered ST_CONV_B samples at a time, so the output is
 * late by exactly ST_CONV_B samples (1.3 ms at 48 kHz) whatever the block
 * sizes it is called with. Everything is allocated in st_conv_init;
 * st_conv_process neither allocates nor locks. One response, mono,
 * applied to both channels. */
#define ST_CONV_B 64
#define ST_CONV_MAX 8192 /* the longest response, in samples */
typedef struct {
    int parts;              /* partitions of the response */
    float *h;               /* parts spectra, 2 * ST_CONV_B complex each */
    float *fdl[2];          /* per channel: parts input spectra, a ring */
    int head;               /* the ring's newest spectrum */
    float in[2][2 * ST_CONV_B];  /* the last two input blocks */
    float out[2][ST_CONV_B];     /* the block being played out */
    int fill;               /* input samples gathered in this block */
    float *tw;              /* FFT twiddles (cos, sin), ST_CONV_B pairs */
    float work[4 * ST_CONV_B], acc[4 * ST_CONV_B]; /* complex scratch */
} StConv;

/* ir: the response at the render's rate, len samples (cut at
 * ST_CONV_MAX). Returns 0, or -1 out of memory. */
int st_conv_init(StConv *c, const float *ir, int len);
void st_conv_free(StConv *c);
void st_conv_process(StConv *c, float *l, float *r, int n);

#endif
