---
title: Compatibility
description: What a program may rely on at 0.x, which enums may grow, what a release is, and what every consumer pins.
---

# Compatibility

Five programs ship Sonomorph: M Studio, Megablast and BRYX by git
revision, Electric Pulse by submodule, Polyfall through the
`sonomorph-render` command. This page says what each may rely on and
what a release promises. The [review of 0.3.0](review-0.3.0.md) is where
the tiers were worked out, against what every consumer names.

## Tiers

| Tier | Items | Rule |
|---|---|---|
| **Stable** | `chip8::{render_file, render_file_u8, RenderError, RenderStats, Song, song::*, JamSession, JamSection, export_midi, MidiExportStats, mulaw, Mixer, Sound, Command, MixerConfig, pan_gains, Output}`; `advanced::{render_score, render_score_with, Render, RenderError, LIBRARY, Mixer, Sound, Clip, Command, MixerConfig, Output, fold_effect, qoa::*, Studio, Target, TargetKind, Param, Refused, BLOCK_FRAMES, Score, Library, Files, live, LiveControl, LivePlayer, LiveEvent, LiveTap, QueueFull, LiveOutput, LiveOutputError}`; `output::{Mix, Device, DeviceConfig, OutputError}`; the five feature names; the `sonomorph-render` command line | Additive only. A rename keeps the old path. A removal is a major version. |
| **Open to growth** | `Param`, `LiveEvent`, `chip8::RenderError`, `advanced::RenderError`, `output::OutputError`, `advanced::LiveOutputError`, every `#[non_exhaustive]` struct in `advanced::score` | A minor release may add a variant or a field. Each is `#[non_exhaustive]`, so a `match` outside this crate needs a wildcard arm and the compiler says so. No consumer matches any of them exhaustively. |
| **Deliberately exhaustive** | `Command` (both engines), `advanced::Clip` | A new variant is a compile error in a consumer that matches every one, which is wanted: BRYX's `rendered` retags a cue by its `Command`, Megablast and BRYX read a cue's bytes by its `Clip`. A new variant is a one-arm migration, with a line in the CHANGELOG. |
| **Internal** | `mix` (the state machine, `Backend`), `advanced::stream`, the `ffi` modules, the `sources` plumbing, the C layouts of `Score` and `StStudio` | May change at will. Guarded by the goldens, not by consumers. |
| **An interface by file name** | `engine/chip8/*.c` and `.h` as Electric Pulse's Makefile lists them | Kept by `scripts/check-contracts.sh` in CI. |

The C side has the same tiers: `sonomorph_song.h`, `sonomorph_score.h`
and `sonomorph_studio.h` are fixed (view structs with size tests, opaque
handles, errors in a caller's buffer); `studio.h`'s `st_studio_*` and
`st_sfz_*` are the engine's public entry points and stable; everything
`static` in a `.c` is internal.

## Sound

A score renders the same bytes on every release and every platform. The
chip8 checksums (`tests/render.rs`) are integer; the studio fingerprints
(`tests/studio_render.rs`) hold within 0.1 %, the room `tanh` has
between C libraries. A change to how an existing score renders goes
behind a new directive or key, and a golden is never updated to pass
([Development](development.md#changing-an-engine)).

## Versions

Sonomorph is at 0.x: a minor release may break the API, a patch release
may not. In practice every release so far has been additive, and the
rule above is what keeps the next ones that way. What a minor release
may do is add: a function, a variant to an open enum, a key to a
`.score`. What it may not do without a migration line in the CHANGELOG
is change the shape of anything in the stable tier, or add a variant to
`Command` or `Clip`.

A release is a tag whose name is the version in `Cargo.toml` and the
heading of a section in `CHANGELOG.md`, on `main`. CI's `release` job
checks the three on every tag push, and `cog bump` keeps them together
([Development](development.md#releases)). Tag `0.3.0` points at a commit
whose manifest says `0.2.0`, from before that check; every consumer's
lock records `sonomorph 0.2.0` at that commit, which is harmless to
them and is why the check exists.

## What a consumer does

A consumer pins a revision and bumps it at its own pace. Nothing here
moves a consumer: a release is announced by its CHANGELOG section, whose
`Changed` entries say what a pin bump may need. Before a release,
`scripts/check-consumers.sh` builds and tests every consumer against the
candidate, and the [roadmap](roadmap.md#each-releases-run) records the
run.
