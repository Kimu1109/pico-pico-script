#!/bin/sh
# コンパイラのファジングの種（tests/fuzz/README.md）：リポジトリの .pico を corpus/<ターゲット>/ に写す。
# 使い方：sh compiler/fuzz/seed.sh   （どこから実行してもよい）
set -e
here=$(cd "$(dirname "$0")" && pwd)
root=$(cd "$here/../.." && pwd)
for t in compile compile_multi lsp; do
    mkdir -p "$here/corpus/$t"
    for f in "$root"/tests/compiler/*.pico "$root"/tests/compiler/errors/*.pico "$root"/tests/compiler/multi/*.pico \
             "$root"/tests/e2e/*.pico "$root"/examples/*.pico "$root"/std/*.pico; do
        [ -f "$f" ] || continue
        d=$(basename "$(dirname "$f")")
        cp "$f" "$here/corpus/$t/$d-$(basename "$f")"
    done
done
echo "seeded $(ls "$here/corpus/compile" | wc -l) files per target"
