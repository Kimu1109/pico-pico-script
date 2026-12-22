#!/bin/sh
# まとめたコマンド pps（DESIGN.md §5.1）のテスト（CTest の tools.pps_cli）
#   pps_cli.sh PPS PPSC PPS_RUN WORK SRC_DIR
# - pps build：-o の既定、// with: の読み込み、ppsc と同じ .ppb・.ppd、型エラーで 1
# - pps check：何も書かない、型エラーで 1
# - 複数のエラー（DESIGN.md §5）：見つけた順にすべて、--max-errors N で止める、エラーがあれば何も書かない
# - pps run：.pico（// with: とバックトレース）、.ppb、--export、-- の後ろのオプション、終了コード、pps_run が見つからないとき
# - pps dis・asm・bind・使い方の誤り
set -eu
PPS=$1; PPSC=$2; PPS_RUN=$3; W=$4; SRC=$5
rm -rf "$W" && mkdir -p "$W"
fail() { echo "FAIL: $*" >&2; exit 1; }
E2E=$SRC/tests/e2e
cd "$E2E"

# build：// with: で inc/backtrace_lib.pico を足し、-o を省くと入力の隣（ここでは作業ディレクトリへコピーして試す）
# （// with: ../../std/std.pico も同じ相対パスで見つかるように、$W/std と $W/t/e に置く）
T=$W/t/e
mkdir -p "$T/inc" "$W/std" && cp trap_backtrace.pico "$T/" && cp inc/backtrace_lib.pico "$T/inc/" && cp "$SRC/std/std.pico" "$W/std/"
(cd "$T" && "$PPS" build trap_backtrace.pico -g) || fail "pps build"
[ -f "$T/trap_backtrace.ppb" ] && [ -f "$T/trap_backtrace.ppd" ] || fail "pps build: default output"
(cd "$T" && "$PPSC" trap_backtrace.pico inc/backtrace_lib.pico ../../std/std.pico -o "$W/ref.ppb" -g)
cmp "$T/trap_backtrace.ppb" "$W/ref.ppb" || fail "pps build differs from ppsc"
cmp "$T/trap_backtrace.ppd" "$W/ref.ppd" || fail "pps build: .ppd differs from ppsc"
# 入力に同じファイルを書いても2回は足さない
"$PPS" build trap_backtrace.pico inc/backtrace_lib.pico -o "$W/c.ppb" || fail "duplicate with"
cmp "$W/c.ppb" "$W/ref.ppb" || fail "duplicate with: differs"
"$PPS" build std.pico -o "$W/s.ppb" --disasm | grep -q 'write_i32' || fail "--disasm"

# 型エラー
printf 'export fn main() {\n    var x: i32 = true\n}\n' > "$W/bad.pico"
"$PPS" check "$W/bad.pico" 2> "$W/err.txt" && fail "check should fail"
grep -q 'bad.pico:2:' "$W/err.txt" || fail "check: error position: $(cat "$W/err.txt")"
"$PPS" build "$W/bad.pico" 2>/dev/null && fail "build should fail"
[ ! -f "$W/bad.ppb" ] || fail "build wrote a module on error"

# 複数のエラー：3 つ（4 行目は x を使うので重ねて出さない）。--max-errors 2 で 2 つと止めた旨、0 は上限なし
printf 'fn f() {\n    var x: bool = 1\n    var y: i32 = true\n    var z = x + 1\n}\nexport fn main() {\n    f(1)\n}\n' > "$W/bad3.pico"
"$PPS" check "$W/bad3.pico" 2> "$W/err.txt" && fail "check should fail (multi)"
[ "$(grep -c ': error: ' "$W/err.txt")" = 3 ] || fail "multi: want 3 errors: $(cat "$W/err.txt")"
grep -q 'bad3.pico:2:' "$W/err.txt" && grep -q 'bad3.pico:3:' "$W/err.txt" && grep -q 'bad3.pico:7:' "$W/err.txt" \
    || fail "multi: positions: $(cat "$W/err.txt")"
"$PPS" build "$W/bad3.pico" -g --max-errors 2 2> "$W/err.txt" && fail "build should fail (multi)"
[ "$(grep -c ': error: ' "$W/err.txt")" = 2 ] && grep -q 'stopped after 2 errors' "$W/err.txt" \
    || fail "--max-errors 2: $(cat "$W/err.txt")"
[ ! -f "$W/bad3.ppb" ] && [ ! -f "$W/bad3.ppd" ] || fail "build wrote a module on errors"
"$PPSC" "$W/bad3.pico" -o "$W/bad3.ppb" --max-errors 0 2> "$W/err.txt" && fail "ppsc should fail (multi)"
[ "$(grep -c ': error: ' "$W/err.txt")" = 3 ] || fail "ppsc --max-errors 0: $(cat "$W/err.txt")"
"$PPS" check "$W/bad3.pico" --max-errors x 2>/dev/null && fail "--max-errors x should be a usage error"

# check は何も書かない
"$PPS" check std.pico || fail "check"
[ ! -f std.ppb ] || fail "check wrote std.ppb"

# run
PPS_RUN=$PPS_RUN "$PPS" run std.pico > "$W/out.txt" || fail "run std.pico"
printf -- '-5\n4000000000\nhello\n0 7 10 4294967295 -2147483648 2147483647\nab-1\ntrue\n' | cmp - "$W/out.txt" || fail "run output: $(cat "$W/out.txt")"
set +e
PPS_RUN=$PPS_RUN "$PPS" run trap_backtrace.pico > /dev/null 2> "$W/bt.txt"; rc=$?
set -e
[ "$rc" -ne 0 ] || fail "run: trap should give a non-zero exit"
grep -q '^  at get (inc/backtrace_lib.pico:5:5)$' "$W/bt.txt" || fail "run: backtrace: $(cat "$W/bt.txt")"
grep -q '^  called from main (trap_backtrace.pico:26:9)$' "$W/bt.txt" || fail "run: backtrace main"
PPS_RUN=$PPS_RUN "$PPS" run "$W/s.ppb" | cmp - "$W/out.txt" || fail "run .ppb"
# タスク：--task・--rounds を -- の後ろに書かずに渡せる（main がなくてもよい）
cat > "$W/tk.pico" <<EOT
// with: $SRC/std/std.pico
export task a() {
    for i in 0..2 {
        println("a ", i)
        yield
    }
}
export task b() {
    println("b")
}
EOT
got=$(PPS_RUN=$PPS_RUN "$PPS" run "$W/tk.pico" --task a --task b) || fail "run --task"
[ "$got" = "$(printf 'a 0\nb\na 1')" ] || fail "run --task: $got"
# 警告：使われない変数と到達しない文は標準エラーに出すが、成功する（終了コード 0）
cat > "$W/warn.pico" <<EOT
export fn main() {
    var unused = 1
    return
    var after = 2
}
EOT
"$PPS" check "$W/warn.pico" 2> "$W/warn.txt" || fail "check with warnings must succeed"
grep -q "warn.pico:2:9: warning: unused variable 'unused'" "$W/warn.txt" || fail "warning: unused: $(cat "$W/warn.txt")"
grep -q "warn.pico:4:5: warning: unreachable code" "$W/warn.txt" || fail "warning: unreachable: $(cat "$W/warn.txt")"
# fmt：字下げと空白を直す。--check は直さず 1 で終わる。コンパイル結果は変わらない
cat > "$W/fm.pico" <<EOT
export fn main(){
 var x=1
      if x==1{
x+=2
}
}
EOT
"$PPS" fmt --check "$W/fm.pico" 2>/dev/null && fail "fmt --check must fail for unformatted input"
"$PPS" build "$W/fm.pico" -o "$W/fm1.ppb" || fail "fmt: build before"
"$PPS" fmt "$W/fm.pico" || fail "pps fmt"
"$PPS" fmt --check "$W/fm.pico" || fail "fmt --check after fmt"
grep -qx '    if x == 1 {' "$W/fm.pico" || fail "fmt: indent: $(cat "$W/fm.pico")"
"$PPS" build "$W/fm.pico" -o "$W/fm2.ppb" || fail "fmt: build after"
cmp "$W/fm1.ppb" "$W/fm2.ppb" || fail "fmt changed the program"
got=$(printf 'fn f( ){}\n' | "$PPS" fmt -) || fail "fmt -"
[ "$got" = 'fn f( ) {}' ] || fail "fmt -: $got"
# match r { Ok(v) => ... } の v・e は、使わなくても警告しない
cat > "$W/bind.pico" <<EOT
fn f(a: i32) -> Result<i32, u8> {
    if a < 0 { return Err(1) }
    return Ok(a)
}
export fn main() {
    match f(1) {
        Ok(v) => {}
        Err(e) => {}
    }
}
EOT
"$PPS" check "$W/bind.pico" 2> "$W/bind.txt" || fail "check match binders"
[ ! -s "$W/bind.txt" ] || fail "match binders must not warn: $(cat "$W/bind.txt")"
sed -i 's/unused/_unused/' "$W/warn.pico"; "$PPS" check "$W/warn.pico" 2>&1 | grep -q "unused variable '_unused'" && fail "underscore must silence the warning"
PPS_RUN=$PPS_RUN "$PPS" run export_var.pico -- --set speed=7 --set gain=-3 --set table=1000 --get speed | tail -1 \
    | grep -q '^speed: 08 00 00 00$' || fail "run -- options"
printf 'export fn other() {\n    println(42)\n}\n// with: %s\n' "$SRC/std/std.pico" > "$W/exp.pico"
[ "$(PPS_RUN=$PPS_RUN "$PPS" run "$W/exp.pico" --export other)" = 42 ] || fail "run --export"
# pps_run が見つからない（PATH にもカレントの build/vm にもない）
set +e
(cd "$W" && PPS_RUN= PATH=/nonexistent "$PPS" run "$E2E/std.pico" > /dev/null 2> "$W/nf.txt"); rc=$?
set -e
[ "$rc" -eq 2 ] && grep -q 'pps_run not found' "$W/nf.txt" || fail "pps_run not found: rc=$rc $(cat "$W/nf.txt")"

# dis・asm・bind
"$PPS" dis "$T/trap_backtrace.ppb" | grep -q '; trap_backtrace.pico:26:9' || fail "dis (with .ppd)"
"$PPS" asm "$SRC/tests/vm/calli.ppsa" -o "$W/calli.ppb" || fail "asm"
"$PPS" dis "$W/calli.ppb" | grep -q 'CALLI' || fail "asm/dis"
"$PPS" bind "$SRC/std/std.pico" -o "$W/b.c" --table t --header "$W/b.h" || fail "bind"
grep -q 'write_str' "$W/b.c" || fail "bind output"

# 使い方の誤り
set +e
"$PPS" > /dev/null 2>&1; [ $? -eq 2 ] || fail "no command"
"$PPS" frobnicate > /dev/null 2>&1; [ $? -eq 2 ] || fail "unknown command"
"$PPS" build > /dev/null 2>&1; [ $? -eq 2 ] || fail "build without inputs"
"$PPS" asm x.ppsa 2>&1 | grep -q '^usage: pps asm' || fail "asm usage"
set -e
"$PPS" --help | grep -q '^usage: pps' || fail "--help"
echo "OK"
