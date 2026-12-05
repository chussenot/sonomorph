#!/bin/sh
# Builds and tests each consumer against THIS checkout of Sonomorph, without
# touching the consumer: every build runs in a copy (target/ and .git left
# behind) whose Sonomorph dependency is pointed here. Phase 6 of the
# architecture work (docs/roadmap.md), and the check to run before a
# release: what a consumer would see when it bumps its pin.
#
#   scripts/check-consumers.sh [--electric-pulse DIR] [--megablast DIR]
#                              [--mstudio DIR] [--polyfall DIR] [--bryx DIR]
#                              [--keep]
#
# Without a flag, a consumer is looked for under $SONOMORPH_CONSUMERS, then
# next to this checkout, by its repository name (mstudio: `mstudio`). A
# consumer that is not found is reported as skipped, not as a failure.
# --keep leaves the work directory (printed at the end) for a look.
#
# What runs, per consumer (each step is one line of the final report):
#   electric-pulse  make test-abc, render-demos, export-midi and mcp with
#                   vendor/sonomorph replaced by this checkout (its chip8
#                   C files under its own CFLAGS); cargo test of its gui.
#   megablast       cargo test with the audio feature (build.rs renders the
#                   soundtrack with the studio, the audio tests run) and
#                   cargo build --no-default-features (no audio, no C), the
#                   git dependency patched to this checkout: Cargo's
#                   --config [patch], and `cargo update -p sonomorph` on
#                   the copy's lock first, because a patch whose version
#                   differs from the locked one is silently not used and
#                   the pin would be tested instead. Any step whose log
#                   says a patch was not used fails.
#   bryx            the same two steps: cargo test with its audio feature
#                   (build.rs renders the orchestral soundtrack with the
#                   studio and the 8-bit one with chip8; its `rendered`
#                   matches Command exhaustively, so a new variant fails
#                   here first) and cargo build --no-default-features.
#                   Its dependencies need a newer rustc than this crate's
#                   1.97 (cargo names them, before compiling anything);
#                   when the default toolchain is too old, set
#                   RUSTUP_TOOLCHAIN (e.g. RUSTUP_TOOLCHAIN=stable), which
#                   every cargo call here honours.
#   mstudio         cargo test and clippy of its studio crate, its git
#                   dependency patched and relocked like Megablast's.
#   polyfall        this checkout's sonomorph-render renders every score
#                   under audio/ at 44100 Hz, as its `mise run audio` does,
#                   and --measure reports each.
set -u

here=$(cd "$(dirname "$0")/.." && pwd)
keep=0
ep=; mb=; ms=; pf=; bx=
while [ $# -gt 0 ]; do
    case $1 in
        --electric-pulse) ep=$2; shift ;;
        --megablast) mb=$2; shift ;;
        --mstudio) ms=$2; shift ;;
        --polyfall) pf=$2; shift ;;
        --bryx) bx=$2; shift ;;
        --keep) keep=1 ;;
        -h|--help) sed -n '2,/^$/p' "$0"; exit 0 ;;
        *) echo "unknown argument: $1" >&2; exit 2 ;;
    esac
    shift
done

find_consumer() {
    # $1: the name. Prints the directory, or nothing.
    for base in "${SONOMORPH_CONSUMERS:-}" "$(dirname "$here")" "$(dirname "$here")/chussenot"; do
        [ -n "$base" ] && [ -d "$base/$1" ] && { echo "$base/$1"; return; }
    done
}
[ -n "$ep" ] || ep=$(find_consumer electric-pulse)
[ -n "$mb" ] || mb=$(find_consumer megablast)
[ -n "$ms" ] || ms=$(find_consumer mstudio)
[ -n "$pf" ] || pf=$(find_consumer polyfall)
[ -n "$bx" ] || bx=$(find_consumer bryx)

work=$(mktemp -d "${TMPDIR:-/tmp}/sonomorph-consumers.XXXXXX")
target=$work/target
report=$work/report.txt
: > "$report"
failed=0

# A copy of $1 at $2 without its build outputs, its history and its own
# copy of Sonomorph.
copy() {
    mkdir -p "$2"
    (cd "$1" && tar --exclude=./target --exclude=./.git --exclude=./vendor/sonomorph \
        --exclude=./bin --exclude=./.cache -cf - .) | (cd "$2" && tar -xf -)
}

# step <consumer> <name> <log> <command...>: runs the command, records the
# outcome, shows the log's tail on failure. A command that succeeds but
# built the consumer against its pin instead of this checkout (cargo says
# "patch ... was not used in the crate graph") has checked nothing, and
# fails.
step() {
    consumer=$1; name=$2; log=$3; shift 3
    printf '== %s: %s\n' "$consumer" "$name"
    if "$@" >"$log" 2>&1 && ! grep -q 'was not used in the crate graph' "$log"; then
        printf '%-15s %-28s ok\n' "$consumer" "$name" >> "$report"
    else
        printf '%-15s %-28s FAILED (%s)\n' "$consumer" "$name" "$log" >> "$report"
        tail -n 30 "$log"
        failed=1
    fi
}

skip() {
    printf '%-15s %-28s skipped: %s\n' "$1" "$2" "$3" >> "$report"
}

# ---------------------------------------------------------------- Electric Pulse
if [ -n "$ep" ]; then
    d=$work/electric-pulse
    copy "$ep" "$d"
    mkdir -p "$d/vendor"
    ln -s "$here" "$d/vendor/sonomorph"
    for t in test-abc render-demos export-midi mcp; do
        step electric-pulse "make $t" "$work/ep-$t.log" make -C "$d" "$t"
    done
    step electric-pulse "cargo test (gui)" "$work/ep-cargo.log" \
        cargo test --manifest-path "$d/Cargo.toml" --target-dir "$target"
else
    skip electric-pulse "all" "not found (--electric-pulse DIR)"
fi

# ---------------------------------------------------------------- Megablast
if [ -n "$mb" ]; then
    d=$work/megablast
    copy "$mb" "$d"
    patch="patch.\"https://github.com/chussenot/sonomorph.git\".sonomorph.path=\"$here\""
    step megablast "lock onto this checkout" "$work/mb-lock.log" \
        cargo update --manifest-path "$d/Cargo.toml" -p sonomorph --config "$patch"
    step megablast "cargo test (audio)" "$work/mb-test.log" \
        cargo test --manifest-path "$d/Cargo.toml" --target-dir "$target" --config "$patch"
    step megablast "cargo build (no audio)" "$work/mb-silent.log" \
        cargo build --manifest-path "$d/Cargo.toml" --target-dir "$target" --config "$patch" \
            --no-default-features
else
    skip megablast "all" "not found (--megablast DIR)"
fi

# ---------------------------------------------------------------- BRYX
if [ -n "$bx" ]; then
    d=$work/bryx
    copy "$bx" "$d"
    # BRYX names the repository without `.git`; a patch key must match.
    patch="patch.\"https://github.com/chussenot/sonomorph\".sonomorph.path=\"$here\""
    step bryx "lock onto this checkout" "$work/bx-lock.log" \
        cargo update --manifest-path "$d/Cargo.toml" -p sonomorph --config "$patch"
    step bryx "cargo test (audio)" "$work/bx-test.log" \
        cargo test --manifest-path "$d/Cargo.toml" --target-dir "$target" --config "$patch"
    step bryx "cargo build (no audio)" "$work/bx-silent.log" \
        cargo build --manifest-path "$d/Cargo.toml" --target-dir "$target" --config "$patch" \
            --no-default-features
else
    skip bryx "all" "not found (--bryx DIR)"
fi

# ---------------------------------------------------------------- M Studio
if [ -n "$ms" ]; then
    d=$work/mstudio
    copy "$ms" "$d"
    patch="patch.\"https://github.com/chussenot/sonomorph\".sonomorph.path=\"$here\""
    step mstudio "lock onto this checkout" "$work/ms-lock.log" \
        cargo update --manifest-path "$d/studio/Cargo.toml" -p sonomorph --config "$patch"
    step mstudio "cargo test (studio)" "$work/ms-test.log" \
        cargo test --manifest-path "$d/studio/Cargo.toml" --target-dir "$target" --config "$patch"
    step mstudio "cargo clippy (studio)" "$work/ms-clippy.log" \
        cargo clippy --manifest-path "$d/studio/Cargo.toml" --target-dir "$target" \
            --config "$patch" --all-targets -- -D warnings
else
    skip mstudio "all" "not found (--mstudio DIR)"
fi

# ---------------------------------------------------------------- Polyfall
if [ -n "$pf" ]; then
    render=$here/target/release/sonomorph-render
    step polyfall "build sonomorph-render" "$work/pf-build.log" \
        cargo build --manifest-path "$here/Cargo.toml" --release \
            --features render,render-advanced --bin sonomorph-render
    if [ -x "$render" ]; then
        mkdir -p "$work/polyfall"
        for score in "$pf"/audio/*.score "$pf"/audio/sfx/*.score; do
            [ -f "$score" ] || continue
            name=$(basename "$score" .score)
            wav=$work/polyfall/$name.wav
            step polyfall "render $name" "$work/pf-$name.log" \
                "$render" --measure "$score" "$wav" 44100
            [ -f "$wav" ] && grep -E '^(seconds|peak_dbfs|rms_dbfs|loop) ' "$work/pf-$name.log" \
                | tr '\n' ' ' | sed "s|^|   $name: |; s| $|\n|"
        done
    fi
else
    skip polyfall "all" "not found (--polyfall DIR)"
fi

echo
echo "== consumers against $(git -C "$here" rev-parse --short HEAD 2>/dev/null || echo "$here")"
cat "$report"
if [ $keep -eq 1 ]; then
    echo "kept: $work"
else
    rm -rf "$work"
fi
exit $failed
