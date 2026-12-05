#ifndef SONOMORPH_STUDIO_H
#define SONOMORPH_STUDIO_H

/*
 * sonomorph_studio.h: opening a studio with what a program supplies.
 * SONOMORPH: the file is new (docs/library-design.md).
 *
 * st_studio_open and its live variants read every file by path and
 * decode every sample map for the studio alone. A program that keeps
 * several studios, or ships without the files, opens them here instead:
 *
 *   - a set source answers a resolved .sfz path with a sample set the
 *     program owns, so studios share one decoded copy of each map
 *     (Megablast P14). The studio reads the set and never frees it, so
 *     the set must outlive the studio;
 *   - a file source answers a path with its bytes, for the score, its
 *     includes, and (when there is no set source) the maps and their
 *     samples, so a studio opens with no file on disk (Megablast P13).
 *
 * Either may be NULL: with neither, this is st_studio_open.
 */

#include <stddef.h>

#include "studio.h"
#include "studio_sampler.h"

/* Asked for a sample map's resolved path (after @library/ expansion),
 * answers with a set that stays valid for as long as the studio lives,
 * or NULL with `err` filled (when err/errlen allow). The studio does not
 * free what it is given. */
typedef const StSampleSet *(*SonoSetSource)(void *ctx, const char *sfz_path,
                                            char *err, size_t errlen);

typedef struct {
    StFileSource files; /* NULL: the file system */
    void *files_ctx;
    SonoSetSource sets; /* NULL: each studio loads its own maps */
    void *sets_ctx;
} SonoSources;

/* How to open: as st_studio_open, st_studio_open_live or
 * st_studio_open_live_loop. */
enum { SONO_OPEN_RENDER = 0, SONO_OPEN_LIVE = 1, SONO_OPEN_LIVE_LOOP = 2 };

/* As the st_studio_open of `how`, with the sources above (`sources` may
 * be NULL). A set the set source lends is read through the same pointers
 * as one the studio loads; nothing on the block path changes. */
StStudio *sono_studio_open_ex(const char *path, int rate, const char *library, int how,
                              const SonoSources *sources, char *err, size_t errlen);

#endif
