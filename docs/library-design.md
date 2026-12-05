---
title: Design: a shared library and a packed rig
description: How studios share decoded samples and open without files (Megablast P13 and P14), and why it is built the way it is.
---

# Design: a shared library and a packed rig

**Status: implemented** (`sono-jle`, December 2026), as decided below,
with the names the implementation settled on: `advanced::Library`
(`open`, `open_at`, `open_from`, `open_from_at`, `warm`, `bytes`,
`maps`), `advanced::Files`, `Studio::open_in`, `open_live_in` and
`open_live_looping_in`, `Score::samples`; in C, `sonomorph_studio.h`
(`sono_studio_open_ex`, `SonoSetSource`, `SonoSources`) and
`studio_sampler.h` (`StFileSource`, `st_sfz_load_from`,
`st_sfz_samples`, `st_sampleset_bytes`). The byte source (R1) covers the
score and its includes as well as the maps and samples, through one
`Files`, and nothing falls back to the file system. `docs/advanced.md`
("Sharing the orchestra, and playing without files") is the user's
page; this one keeps the reasoning. It was written as the deliverable of
`sono-0ia.4`, before a line of it existed.

## The two needs

Both come from Megablast's music production notes (P13 and P14), and
both are about the sampled orchestra.

| | Today | The cost |
|---|---|---|
| **P14, shared samples** | Every `Studio` decodes the sample maps its score names: `st_sfz_load` reads the FLAC files under `@library/` into mono `f32` buffers owned by that studio's `StSampleSet`s, and `st_studio_close` frees them. Two studios of the same cue hold two copies. | The whole library decodes to about 114 MB of `f32` (27 MB of FLAC); a cue that uses the orchestra decodes most of it. Megablast keeps a playing rig and a spare, so the orchestra is in memory twice, and every open pays the decode again (hundreds of milliseconds on a loader thread). |
| **P13, embedded rigs** | A live studio opens files by path: the score, its includes, the `.sfz` maps and the samples. The paths are build-time (`CARGO_MANIFEST_DIR`, `sonomorph::advanced::LIBRARY`). | A shipped binary on another machine has none of those files, so Megablast falls back to its pre-rendered QOA loops and loses the live mix. |

With the looping live studio (`sono-0ia.2`) a cue no longer needs a
second studio per seam, so P14's "spare" is now the *next* cue, warmed
ahead: the sharing is between different cues that use the same
instruments, which is nearly all of them.

## What the engine already guarantees

The design leans on three properties of the C sampler that hold today
(`engine/advanced/studio_sampler.h`):

1. **A sample set is immutable once voices play it.** No region may be
   added after that, and a voice keeps raw pointers into the set, so the
   set must outlive every voice started on it.
2. **A set is already shared inside one score.** `studio_open` gives two
   instruments naming the same `.sfz` the same `StSampleSet*`, and
   `free_score` frees each set once. Sharing across studios is the same
   rule with a wider scope.
3. **All allocation and file I/O happen at load time.** The audio path
   reads `const float*` and nothing else. A set that lives elsewhere
   changes nothing on that path.

## The memory model

```mermaid
flowchart LR
    subgraph Library["Library (Arc, opened once)"]
        direction TB
        K["key: resolved .sfz path"]
        S1["StSampleSet (immutable f32)"]
        S2["StSampleSet"]
        K --> S1
        K --> S2
    end
    A["Studio: cue A"] -- "borrows" --> S1
    B["Studio: cue B"] -- "borrows" --> S1
    B -- "borrows" --> S2
    A -. "Arc clone" .-> Library
    B -. "Arc clone" .-> Library
```

- A **`Library`** is a map from a resolved `.sfz` path to an immutable
  `StSampleSet`, plus the directory `@library/` resolves against. It is
  opened once, on any thread, and shared by `Arc`.
- A **`Studio`** opened with a library clones the `Arc` and borrows the
  sets it needs. Its instruments point at the library's sets; its own
  `free_score` must not free them.
- The **library decodes on demand**: a set is loaded the first time a
  studio asks for it, under a mutex that only `open` takes (never the
  audio thread). An eager `Library::load_all` exists for a program that
  wants the cost paid at start-up.
- **Dropping a studio** releases nothing but its own state and one `Arc`
  count. The sets stay for the next cue. The library's memory is freed
  when the last `Arc` goes, which a program controls by holding one.

This keeps the engine's invariant 1 by construction: a set lives at least
as long as any studio that borrowed it, because the studio holds the
`Arc`.

### Ownership across threads

| Object | Lives on | Touched by the audio thread | Rule |
|---|---|---|---|
| `Library` | any thread, behind `Arc<Library>` | never (the `Arc` is cloned at open, on the opening thread) | `Send + Sync`: the sets are immutable; the on-demand loader's mutex is taken only by `open` |
| `StSampleSet` (C) | the library | read only (`const float*`) | immutable after load, as today |
| `Studio` | the opening thread, then moved to the callback | yes, exclusively | `Send`, not `Sync`, as today; its `Drop` must stay off the callback (Megablast's loader thread does this already) |

Nothing new is locked or allocated on the audio path; `tests/no_alloc.rs`
keeps proving it.

## The C API change

The C studio does not know the library; it knows a hook that supplies
sets by path. The studio keeps `in->set` as today and adds one bit, who
owns it:

```c
/* sonomorph_studio.h (a Sonomorph-owned header, like sonomorph_score.h) */

/* A source of sample sets: asked for the resolved .sfz path (after
 * @library/ expansion), it answers with a set that stays valid for as
 * long as the studio lives, or NULL with `err` filled. The studio does
 * not free what it is given. */
typedef const StSampleSet *(*SonoSetSource)(void *ctx, const char *sfz_path,
                                            char *err, size_t errlen);

StStudio *sono_studio_open_ex(const char *path, int rate, const char *library,
                              int live, int looping,
                              SonoSetSource sets, void *sets_ctx,
                              char *err, size_t errlen);
```

In `studio_open`, where `st_sfz_load` is called today:

```c
if (sets) { in->set = (StSampleSet *)sets(sets_ctx, in->sfz, e, sizeof e); in->set_borrowed = 1; }
else      { in->set = st_sfz_load(in->sfz, e, sizeof e); }
```

and `free_score` skips a borrowed set. `st_studio_open`,
`st_studio_open_live` and `st_studio_open_live_loop` stay as they are,
calling `sono_studio_open_ex` with `sets = NULL`. That is the whole
change to `studio.c`: one field, one branch, one skip. The existing
Rust-side `is_live`/`is_loop` reporting is unchanged.

`StRegion::data` is `const float*` already, so a borrowed set is read
through the same pointers; the sampler does not change.

## The Rust API

```rust
pub struct Library { /* dir: PathBuf, sets: Mutex<HashMap<PathBuf, SampleSet>> */ }

impl Library {
    /// The crate's own library (`LIBRARY`), decoding on demand.
    pub fn open() -> Arc<Library>;
    pub fn open_at(dir: impl AsRef<Path>) -> Arc<Library>;
    /// Decodes every map a score names, now, off the audio thread.
    pub fn warm(&self, score: &Path) -> Result<(), RenderError>;
    /// Bytes held, so a program can budget.
    pub fn bytes(&self) -> usize;
}

impl Studio {
    pub fn open_live_in(path, rate, library: &Arc<Library>) -> Result<Studio, RenderError>;
    pub fn open_live_looping_in(path, rate, library: &Arc<Library>) -> Result<Studio, RenderError>;
}
```

The `SonoSetSource` callback is a Rust function that looks the map up
under the library's lock, decodes it with `st_sfz_load_from` if absent
with the lock released, and inserts it under the lock again (the first
of two racing decodes stays), and returns its pointer. The
`Studio` keeps the `Arc<Library>` as a field, so the pointers it handed
to C are valid for its whole life. A `Studio` without a library behaves
exactly as today.

The names are a proposal. `open_live_in` keeps the pattern of
`open_live`/`open_live_with` (the library replaces the `library: Option<&Path>`
argument, since the `Library` knows its directory).

## The packed rig (P13)

A packed rig is the same `Library` with a different source of bytes.
The on-demand loader reads an `.sfz` and its FLAC files from somewhere;
today that is the file system. Two choices:

| Option | What it is | Cost | Fits |
|---|---|---|---|
| **R1. A byte source** | `Library::open_from(impl Fn(&Path) -> Option<&'static [u8]>)`: the program hands over the bytes of every file by its library-relative path (`include_bytes!` from a build script, or any archive). `st_sfz_load` gains a `_from_memory` twin that parses the `.sfz` text and decodes FLAC from bytes (`dr_flac` has `drflac_open_memory`). The score and its includes need the same: `parse_file` reads through a reader. | A reader indirection in `parse_file` and `st_sfz_load` (both load-time, both already file-bound). No new format. | A program that embeds its own cues and the maps they use. |
| **R2. A packed file** | A build script writes one archive (score, includes, maps, FLAC) that `include_bytes!` embeds, with an index; R1 reads from it. | R1 plus a format (and its versioning) to own. | A program that wants one artifact per cue. |
| **R3. Decoded, packed** | Like R2 but with the samples already decoded to `f32`. | 4x the bytes of FLAC (114 MB for the whole library, against 27 MB) in the binary; saves the decode at start-up. | Nothing today: the decode is a one-off on a loader thread, and the binary size is the wrong trade. |

R1 is the enabling change and is enough for Megablast: its build script
already walks the cue's score for the files it depends on (that is what
`advanced::score::Score::inputs` reports since `sono-pdd.1`), so it can
`include_bytes!` exactly those. R2 is a convenience on top that a
consumer can write for itself; Sonomorph should not own a format until
two consumers want the same one.

## Alternatives considered and rejected

- **A process-wide cache in C (a static map inside `studio_sampler.c`).**
  Simplest to call, but a hidden global: no way to free it, no way to
  have two libraries, and it would break the "reentrant, no shared
  statics" property that makes `Studio: Send` sound.
- **Reference counting inside `StSampleSet`.** Would let C studios share
  sets without a library object, but every `st_studio_close` would then
  touch a shared count, and the lifetime of the library's memory would be
  an emergent property of which studios happen to be open rather than
  something the program holds. The `Arc` says the same thing in the
  language that already has it.
- **A `Library` that decodes everything eagerly.** 114 MB and a second
  of decode at start-up for a program that may play two instruments. On
  demand, with `warm` for the programs that want it, is the better
  default.

## Risks

| Risk | Mitigation |
|---|---|
| A studio outlives its library's pointers | Impossible by construction: the `Studio` holds the `Arc`. A debug assertion in `Drop` checks the count is still positive. |
| The on-demand mutex is taken on the audio thread | It is taken only in `open*`, which is already documented as "never on the audio thread"; `tests/no_alloc.rs` counts allocations across a seam with a library-backed studio. |
| Two libraries, one set | Each library resolves its own paths; a set is never shared across libraries. A program that opens two libraries decodes twice, as it does today. |
| `parse_file` and `st_sfz_load` grow a reader | Both are load-time and file-bound today; the reader is a function pointer and a context, the file reader is the default, and the render goldens prove nothing else moved. |
| Memory never freed | The library frees when its last `Arc` drops; `bytes()` tells a program what it holds. |

## What it is worth, and to whom

| Consumer | Gain |
|---|---|
| Megablast | One copy of the orchestra instead of two; a seam or a cue change costs a parse, not a decode; a shipped binary plays the live mix (R1). |
| M Studio | Nothing it needs today (one studio, one library on disk); `warm` would shorten its start-up. |
| Electric Pulse, Polyfall | Nothing: neither opens a studio. |

## Decision

Recommended, in this order, each a reviewable step with the goldens and
`no_alloc` green between them:

1. `sono_studio_open_ex` with the `SonoSetSource` hook and the borrowed
   bit (C, additive, the existing opens unchanged).
2. `Library` (on demand, `Arc`) and `Studio::open_live_in` /
   `open_live_looping_in` (Rust, additive).
3. The byte source (R1): a reader in `parse_file` and
   `st_sfz_load_from_memory`; `Library::open_from`.

Not before Megablast has adopted the looping live studio and measured
what a cue change costs then: the second studio per seam was most of the
memory problem, and this page should be re-read against that number.
