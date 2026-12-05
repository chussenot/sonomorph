# The advanced engine (the studio): where it comes from

The studio was written for [BRYX](https://github.com/chussenot/bryx)'s
orchestral score, on its `claude/orchestral-score` branch. Nothing in it
comes from Electric Pulse or from any other project's code; the two
single-header libraries it uses are vendored in `engine/vendor/`.

It came to Sonomorph from BRYX commit
`709ca61866330fd042bb732b6daa3c1d9a14cbaf`, with the changes below, each
marked `SONOMORPH` in the source. At the move, all 39 of BRYX's scores
(QOA), its 17 effects (16-bit) and the 8 probes (float) were rendered here
and by BRYX's renderer on the same machine and compared byte for byte: 64
identical, rendered eight at a time on threads. `tests/studio_render.rs`
keeps every probe's frame count and the RMS of each quarter second of it,
as BRYX rendered it, within 0.1%.

| File | Role |
|---|---|
| `studio.h` | The contract every module shares: helpers, envelopes, patches, effect parameters, `st_render_score` and `st_render_score_lib` |
| `studio.c` | The `.score` format, the scheduler, the mixer (instruments, buses, aux returns, master), the loop seam; the block-at-a-time API (`st_studio_*`) |
| `studio_common.c` | Seeded RNG, dB and MIDI helpers, the exponential ADSR, patch defaults |
| `studio_synth.[ch]` | The analog-style voice: band-limited oscillators, stacks, SVF and ladder filters, envelopes, LFOs, glide |
| `studio_sampler.[ch]` | The SFZ-subset loader and the sampler voice: zones, velocity layers, loops, stacks |
| `studio_fx.[ch]` | FDN reverb, ping-pong delay, biquads, compressor, lookahead limiter |
| `sonomorph_studio.c` | The 16-bit dither and the seamless QOA encode, as BRYX's `audio/render.c` did them, as library calls |
| `sonomorph_score.h` | A score parsed and not opened, read through fixed view structs (`sono_score_*`); the bodies end `studio.c`, where `Score` is visible |
| `tests/test_*.c` | Each module's own checks |

## What changed in the move

- **Reentrant.** `st_render_score` kept the score, the voices and the mix
  buffers in function-level `static`s, which was safe while every render
  was its own process. It now keeps them in one heap block per call, so
  a build script can render on several threads. Same sizes, same zeroed
  start, same arithmetic: the byte-for-byte comparison above was run
  eight renders at a time.
- **No strtok.** The `.score` tokenizer split each line with `strtok`,
  whose hidden static pointer every thread shares; it now splits with a
  local `next_token` that cuts the same tokens.
- **The library.** A path written `@library/...`, in an `include` or an
  `sfz=`, resolves against the instrument library's directory, which
  `st_render_score_lib` takes (Rust: `advanced::LIBRARY`). A score
  outside this repository reaches the shared instruments that way.
  `st_render_score` is unchanged, with no library.
- **The C tests** read the samples from `library/samples/`.

## What changed since

- **A block at a time.** `st_render_score_lib` was one function: parse,
  set up, loop over blocks, keep the piece. It is now `st_studio_open`
  (parse and set up), `st_studio_block` (one turn of the loop, its body
  moved unchanged) and `st_studio_close`, with `st_render_score_lib`
  calling them and doing what only an offline render does (dropping the
  lead-in, a loop's seam). The render's state moved from `RenderState` to
  `StStudio`, which also holds what were the loop's locals. No arithmetic
  changed: every probe and BRYX-sized scores were compared byte for byte
  with the function before the split.
- **Played from outside.** `st_studio_open_live` opens a score with no
  end; `st_studio_note_on` / `_note_off` start and release voices between
  blocks, and `st_studio_set` moves an offset that is added to a lane's
  value. Starting a note moved out of the event loop into `voice_on`,
  shared by the score's notes and live ones; lanes are read through
  `lane_live`, which is the lane alone unless the studio is live. A studio
  that is not live takes none of the new paths: every probe and an 8:50
  score still render byte for byte as before.
- **More to move.** A live studio keeps each instrument's patch as the
  score wrote it and, every block, writes the patch its voices read as
  that plus an offset, held to the key's range (`x_table`); pan and send
  levels are interpolated across the block. Not live, pan and sends are
  the constants they were; the instrument loop's gain keeps BRYX's
  order of operations, `(g1 - g0) * k / n`, which a dense score's bytes
  depend on (the probes alone do not show it).
- **Patterns.** `include <path> at=<beat> transpose=<semitones>` adds an
  offset to every beat and every pitch the included file writes, through
  nested includes. Without those keys both offsets are zero and a score
  parses exactly as it did: `tests/studio_render.rs` passes unchanged.
- **A live studio that loops.** `st_studio_open_live_loop` keeps a
  `loop on` score's loop where `st_studio_open_live` clears it. The event
  list holds one pass, and `st_studio_block` replays it through a ring of
  per-pass cursors (`ring_first`, sized at open from the longest-held
  note) in `cmp_event`'s order, so the passes are the render's warm-up
  passes exactly, with the effects running on across the seam. The event
  firing moved into `fire_event`, called by both paths unchanged; the
  render goldens hold.
- **Parsed and not opened.** `sono_score_parse` runs the parser and the
  defaults `studio_open` applies before it builds anything (the tempo,
  the `main` bus), and stops: no sample is decoded, no effect built, no
  note scheduled, and `st_studio_block` on it renders nothing. The
  `sono_score_*` views copy what the score declares into fixed structs
  (`sonomorph_score.h`). For them the parser now keeps two things it
  used to drop: `title`, and the path of every file it opens or an
  `sfz=` names, once each (`Score.inputs`). The render reads neither;
  every probe's fingerprint is unchanged.

- **Opened with what the program supplies.** `sono_studio_open_ex`
  (`sonomorph_studio.h`) is `studio_open` with two optional sources: a
  set source answers a resolved `.sfz` path with a sample set the caller
  owns (the instrument keeps the pointer with `set_borrowed`, and
  `free_score` leaves it alone), and a file source answers a path with
  bytes, which `parse_file` reads through a small `Reader` in place of
  `fgets` and the SFZ loader (`st_sfz_load_from`) reads in place of
  `fopen` and `drflac_open_file`. With neither, `st_studio_open` and its
  live variants are exactly what they were. `st_sfz_samples` runs the
  SFZ parser in a listing mode that names each region's sample instead
  of decoding it, and `st_sampleset_bytes` counts what a set holds. The
  render goldens hold; the sampler test loads a map from memory and from
  disk and compares the sets bit for bit.
- **A static trim.** `trim <target> gain=<dB>` adds to the declared
  `gain_db` of an instrument, a bus, an aux or the master, at parse time;
  the render reads the summed gain as it always has, so a score without
  the line renders as before and the goldens hold. The probe is
  `studio_trim.score`.
- **A repeated include.** `include <file> times=<n> every=<beats>` reads
  the file `n` times, the k-th placed `k * every` beats after `at=`. The
  placement is the one `at=` already makes; a score without the keys
  reads once as before. The probe is `studio_repeat.score`.
- **A substituted include.** `include <file> inst=<from>:<to> vel=<n>`:
  the file's notes, ramps and trims on `<from>` go to `<to>` (a table on
  the include's scope, last mapping first), and `n` is added to every
  velocity it writes, kept in 1..127. Both end with the file. A score
  without the keys reads as before. The probe is `studio_subst.score`.
- **Swing.** `swing <beat> <ratio> [<grid>]` is a map like the tempo's;
  `apply_swing`, after the parse, moves every note's start and end under
  the entry in force at its beat: within each pair of grid steps the
  first stretches to `ratio` of the pair and the second shrinks to the
  rest. Ramps and tempo changes stay. A score without the line is not
  touched. The probe is `studio_swing.score`, rendered against
  `studio_swing_hand.score`, the same written by hand.
- **True-peak limiter.** `master limit_tp=<dBTP>` is the lookahead limiter
  with a true-peak detector (`st_limiter_init_tp`, `tp_design`, `tp_peak`
  in `studio_fx.c`): each frame's required gain is read off the frame
  and the three points a 4x windowed-sinc interpolator (49 taps a phase)
  draws after it, as ITU-R BS.1770-4 measures true peak, and the audio
  is delayed the interpolator's 24 frames more so the proof in the
  limiter's comment holds unchanged. The detector aims 0.1 dB under the
  ceiling: the gain moves within the lookahead and the points between
  frames ride a hair over. `limit=` is untouched: the same code with the
  detector off, the same bytes. `tests/test_fx.c` has the cases; the
  probes are `studio_limiter_tp.score` and, the same material through
  `limit=`, `studio_limiter_tp_sample.score`.
- **Limits.** `MAX_INST` is 64 (was 48) and `MAX_BUS` 12 (was 8): the
  tables they size are fields of the one `StStudio` heap block and the
  per-block work buffers, so a score within the old limits renders
  byte for byte as before (the fingerprints prove it) and a fuller one
  now opens.

## Rules

- Deterministic: the same input renders the same bytes on a machine.
  Randomness only from `st_rand` (a seeded xorshift), never `rand()` or
  time. Across machines the last bits can differ: the studio computes in
  float and calls libm, and glibc picks its implementations per CPU (one
  probe renders a different checksum on GitHub's runners). That is why the
  golden test compares fingerprints, not checksums.
- Build-time only: allocation is fine in `*_init` and `*_load`, never per
  sample.
- Frequencies and times in Hz and seconds, gains linear unless a name says
  `_db`.

## Changing it

Edit, mark the change `SONOMORPH`, and run:

```sh
# Each module's own checks, from engine/advanced/:
cc -std=c99 -O2 -Wall -Wextra -Werror -o t tests/test_synth.c studio_synth.c studio_common.c -lm && ./t
cc -std=c99 -O2 -Wall -Wextra -Werror -o t tests/test_fx.c studio_fx.c studio_common.c -lm && ./t
cc -std=c99 -O2 -Wall -Wextra -Werror -o t tests/test_sampler.c studio_sampler.c studio_common.c -lm && ./t
# And what it renders:
cargo test --all-features
```

`tests/studio_render.rs` must still pass unchanged: if a fingerprint
moves, every program's score sounds different, which needs a reason and a
CHANGELOG entry, never a silently updated table. CI runs all of the above.
