#ifndef SONOMORPH_SCORE_H
#define SONOMORPH_SCORE_H

/*
 * sonomorph_score.h: a parsed .score, read through views that Sonomorph
 * owns. SONOMORPH: the file is new.
 *
 * The parser's Score is private to studio.c, and its fields and limits
 * change with the engine. These functions parse a score without opening
 * it (no sample is decoded, no effect built, no note scheduled) and copy
 * what a reader needs into small, stable view structs. Their layout is
 * fixed here; the Rust side mirrors them in the same crate and a test
 * compares the sizes. The bodies live at the end of studio.c, where the
 * Score is visible.
 */

#include <stddef.h>

#include "studio.h"

/* What an input is: the score itself, a file it includes, or a sample
 * map an instrument names. The samples a map names are not listed: they
 * are the library's, read when the score is opened. */
enum { SONO_INPUT_SCORE = 0, SONO_INPUT_INCLUDE = 1, SONO_INPUT_SAMPLE_MAP = 2,
       SONO_INPUT_IMPULSE = 3 /* a bus's cab_ir= */ };

typedef struct {
    char title[128];        /* `title <words>`, or empty */
    int rate;               /* the score's `rate`, or the default */
    int loop;               /* `loop on` */
    double length;          /* beats; 0 where the score has none */
    double tail;            /* seconds */
    int tempo_count;        /* at least 1: the default tempo where none is written */
    int instrument_count;
    int bus_count;          /* at least 1: the default bus where none is declared */
    int aux_count;
    int note_count;
    int ramp_count;
    int input_count;
    int has_limit;
    float limit_db;
    int limit_true_peak;    /* limit_db is a true-peak ceiling (limit_tp=) */
    float master_gain_db;
} SonoScoreInfo;

typedef struct {
    double beat;
    double bpm;
} SonoTempoInfo;

typedef struct {
    char name[32];
    int kind;               /* 0 synth, 1 sampler */
    int bus;                /* index into the buses */
    float gain_db;
    float pan;
    int polyphony;
    int send_count;
    char sample_map[512];   /* the resolved sfz= path, for a sampler */
} SonoScoreInstrumentInfo;

typedef struct {
    char name[32];
    float gain_db;
    int eq_count;
    int has_comp;
    int key;                /* the instrument keying the compressor, -1 none */
    int send_count;
} SonoScoreBusInfo;

typedef struct {
    char name[32];
    int kind;               /* 0 reverb, 1 delay */
    float gain_db;
} SonoScoreAuxInfo;

/* Parses the .score at `path` as st_studio_open would, with `library`
 * (or NULL) resolving @library/ paths, and stops there. NULL on failure,
 * with err filled. Close it with st_studio_close. The studio it returns
 * renders nothing: st_studio_block answers 0. */
StStudio *sono_score_parse(const char *path, const char *library, char *err, size_t errlen);

void sono_score_info(const StStudio *st, SonoScoreInfo *out);
/* Each returns 0 and fills `out`, or -1 for an index out of range. */
int sono_score_tempo(const StStudio *st, int index, SonoTempoInfo *out);
int sono_score_instrument(const StStudio *st, int index, SonoScoreInstrumentInfo *out);
int sono_score_bus(const StStudio *st, int index, SonoScoreBusInfo *out);
int sono_score_aux(const StStudio *st, int index, SonoScoreAuxInfo *out);
/* The `index`th file the parse read, in the order it first met them, and
 * what it is (SONO_INPUT_*); NULL out of range. Valid as long as `st` is.
 * The score is first; an include or a map is listed once however many
 * times it is named. */
const char *sono_score_input(const StStudio *st, int index, int *kind);

/* sizeof of each view, in the order they are declared above, for the Rust
 * side's layout test. -1 past the last. */
long sono_score_view_size(int which);

#endif
