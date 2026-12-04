#!/usr/bin/env sh
# The two contracts a consumer relies on without the crate's own tests
# seeing them. Run from the repository root; CI runs it on every push.
#
# 1. `output` alone links no C compiler: a program that only plays
#    pre-rendered sound (Electric Pulse's GUI, a game shipping embedded
#    audio) must build without `cc` in its dependency tree.
# 2. The chip8 engine's C tree is an interface: Electric Pulse's Makefile
#    compiles these files by name, with these flags, against a pinned copy
#    of this repository. Moving or renaming one, or breaking its build
#    under C99 with warnings as errors, breaks that consumer at its next
#    pin bump, so every file is compiled here the way that Makefile does.
set -eu

cd "$(dirname "$0")/.."

echo "== output alone depends on no C compiler"
for features in "" "output"; do
    if cargo tree --no-default-features --features "$features" -e normal,build 2>/dev/null | grep -q '^.*cc v'; then
        echo "FAIL: features '$features' pull in the cc crate" >&2
        exit 1
    fi
    echo "ok: features '$features' have no cc"
done

echo "== the chip8 C tree compiles as Electric Pulse's Makefile compiles it"
CC="${CC:-cc}"
CFLAGS="-Wall -Wextra -O2 -std=c99 -D_DEFAULT_SOURCE -D_XOPEN_SOURCE=600"
ENGINE_DIR=engine/chip8
# ENGINE_SRC in that Makefile, then the files its jam and MIDI tools add.
ENGINE_SRC="abc.c audio_mix.c audio_seq.c audio_dsp.c audio_fx.c audio_song_builtin.c audio_engine.c"
EXTRA_SRC="midi_export.c audio_jam.c"
out="$(mktemp -d)"
trap 'rm -rf "$out"' EXIT
for src in $ENGINE_SRC $EXTRA_SRC; do
    if [ ! -f "$ENGINE_DIR/$src" ]; then
        echo "FAIL: $ENGINE_DIR/$src is gone; Electric Pulse's Makefile names it" >&2
        exit 1
    fi
    # shellcheck disable=SC2086
    $CC $CFLAGS -Werror -I"$ENGINE_DIR" -c "$ENGINE_DIR/$src" -o "$out/${src%.c}.o"
done
echo "ok: $(echo $ENGINE_SRC $EXTRA_SRC | wc -w | tr -d ' ') files compile under C99 -Wall -Wextra -Werror"
