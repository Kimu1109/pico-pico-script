#!/bin/sh
# 偽の NSH（pps upload のテスト用）：プロンプト "nsh> " を出し、1 行ずつ読んで pps のコマンドを実行する。
#   fake_nsh.sh PPS_NUTTX_HOST [WORKDIR]
# PPS_NUTTX_HOST は NuttX のアプリ（vm/port/nuttx/pps_main.c）を PC でビルドしたもの。
# PPS_FAKE_ECHO=1 なら、端末のように受け取った行をそのまま返す（エコーがあっても困らないことを試す）。
pps=$1
[ -n "${2:-}" ] && cd "$2"
while :; do
    printf 'nsh> '
    IFS= read -r line || exit 0
    [ "${PPS_FAKE_ECHO:-0}" = 1 ] && printf '%s\n' "$line"
    set -- $line
    case "${1:-}" in
    "") ;;
    pps) shift; "$pps" "$@" ;;
    *) echo "nsh: $1: command not found" ;;
    esac
done
