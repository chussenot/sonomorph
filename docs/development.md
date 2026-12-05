---
title: Development
description: Run the checks, find the right test, change an engine safely, and build these pages.
---

# Development

## Checks

```sh
cargo fmt --check
cargo clippy --all-targets --all-features -- -D warnings
cargo clippy --all-targets -- -D warnings        # no features: pure Rust only
cargo test --all-features
```

You need a C compiler, and on Linux the ALSA headers (`libasound2-dev`).
The minimum supported Rust version is 1.97.

CI (`.github/workflows/ci.yml`) runs these on Linux, plus:

- clippy with each feature on its own, because a consumer enables one half
  without the other;
- the tests again on the minimum Rust version;
- `cargo doc` with warnings as errors;
- clippy and the tests with every feature on macOS (clang, CoreAudio) and
  on Windows (MSVC, WASAPI), so the portability `build.rs` is written for
  is checked rather than assumed. The goldens run there too: a render is
  the same bytes on every platform.

Two scripts check what the consumers rely on:

```sh
sh scripts/check-contracts.sh    # `output` links no C compiler; the chip8 C tree compiles as Electric Pulse's Makefile compiles it
sh scripts/check-consumers.sh    # builds and tests each consumer against this checkout, in a copy, without touching it
```

The first runs in CI. The second needs the consumers' checkouts (next to
this one, under `$SONOMORPH_CONSUMERS`, or named with `--electric-pulse`,
`--megablast`, `--mstudio`, `--polyfall` and `--bryx`), a C compiler and
the ALSA headers, and some minutes: Megablast's and BRYX's build scripts
render their soundtracks with the studio. BRYX's dependencies need a
newer rustc than this crate's 1.97; when the default toolchain is older,
run the script with `RUSTUP_TOOLCHAIN=stable`. It is the check to run
before a release, and its report is what the
[roadmap](roadmap.md#phase-6-what-is-run-and-how) records.

## Which test checks what

| Test | Checks |
|---|---|
| `tests/probes.rs` | One small ABC score per chip8 feature (`tests/probes/`), each measured on what it renders |
| `tests/render.rs` | The chip8 render contract: the length and checksum of every probe, as BRYX rendered it |
| `tests/engine.rs` | The chip8 engine's own C tests (`engine/chip8/tests/`) |
| `tests/song.rs`, `tests/jam.rs`, `tests/midi.rs` | What an editor reads and plays; reentrancy |
| `tests/studio_probes.rs`, `tests/studio_render.rs` | The studio's probes and its golden fingerprints |
| `tests/studio_blocks.rs` | `Studio` blocks against `render_score`, bit for bit |
| `tests/studio_live.rs` | The studio played live; no allocation while playing |
| `tests/no_alloc.rs` | Neither mixer allocates on the callback's path |
| `tests/docs.rs` | Every `abc` and `score` block in `docs/*.md` renders, and is not silence |
| Unit tests in `src/` | The mixers, the codecs, the effect fold |

`SONOMORPH_C_SANITIZE=1` runs the chip8 C tests under ASan and UBSan, as
CI does.

The studio's C modules have their own checks, run from `engine/advanced/`:

```sh
cc -std=c99 -O2 -Wall -Wextra -Werror -o t tests/test_synth.c studio_synth.c studio_common.c -lm && ./t
cc -std=c99 -O2 -Wall -Wextra -Werror -o t tests/test_fx.c studio_fx.c studio_common.c -lm && ./t
cc -std=c99 -O2 -Wall -Wextra -Werror -o t tests/test_sampler.c studio_sampler.c studio_common.c -lm && ./t
```

## Changing an engine

Every program that uses an engine has scores that must keep sounding the
same. Three rules follow:

1. **Mark the change** `SONOMORPH` in the C source. Older changes stay
   marked `BRYX`.
2. **Keep it opt-in.** A change to how an existing score renders goes
   behind a new directive or key.
3. **Never update a checksum or a fingerprint to make a test pass.** If
   `tests/render.rs` or `tests/studio_render.rs` fails, an existing score
   renders differently. That needs a reason and a CHANGELOG entry.

Then add a probe for the new feature. Each engine's `PROVENANCE.md`
("Changing it") has the details:
[chip8](https://github.com/chussenot/sonomorph/blob/main/engine/chip8/PROVENANCE.md),
[advanced](https://github.com/chussenot/sonomorph/blob/main/engine/advanced/PROVENANCE.md).

Do not edit the vendored headers in `engine/vendor/` or the samples in
`library/samples/`. Copy a newer upstream file, or rerun `curate.py`.

## These pages

The documentation is a [MkDocs](https://www.mkdocs.org) site with the
Material theme. `mkdocs.yml` holds the navigation.

```sh
uvx --with mkdocs-material mkdocs serve    # preview on http://127.0.0.1:8000
uvx --with mkdocs-material mkdocs build --strict
```

Rules for a page:

- **Keep pages flat in `docs/`.** `tests/docs.rs` reads `docs/*.md` only.
- **Start with front matter**: a `title` and a one-line `description`.
- **Fence a score as `abc` or `score`** only if it is a whole score that
  renders. The test renders each one. Use `text` for a fragment.
- **Draw with Mermaid** (a `mermaid` fence). Keep a diagram to one idea.
- **Link to files outside `docs/`** with their GitHub URL.

## Commits

Commits follow [Conventional Commits](https://www.conventionalcommits.org),
with the subsystem as scope: `feat(advanced): ...`, `fix(chip8): ...`.

## Releases

A release is a tag on `main` whose name is the version in `Cargo.toml`
and the heading of a section in `CHANGELOG.md`. `cog bump` (cocogitto,
in `mise.toml`) keeps the three together: its hooks in `cog.toml` set
the manifest's version, refresh the lock, stamp the CHANGELOG's
Unreleased section with the version and the date, and run
`scripts/check-release.sh` before cog commits and tags.

```sh
sh scripts/check-consumers.sh     # every consumer against the candidate; record the run in the roadmap
cog bump --minor                  # or --patch; --auto reads the commits
git push --follow-tags
```

CI's `release` job runs the check again on the tag, and refuses a tag
whose commit is not on `main`. Without cog, do the same by hand: set the
version in `Cargo.toml`, `cargo update --workspace`, turn the Unreleased
heading into `## [X.Y.Z] - <date>` and open a new Unreleased above it,
commit as `chore(version): X.Y.Z`, tag, and run
`sh scripts/check-release.sh` before pushing. [Compatibility](compatibility.md)
says what a minor and a patch release may change.
