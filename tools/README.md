# tools — バイトコードの道具（Rust）

Cargo クレート `ppstools` です。ライブラリと 3 つのコマンドからなります。

| コマンド | 用途 |
| --- | --- |
| `ppsasm <in.ppsa> -o <out.ppb>` | アセンブリから `.ppb` を作る |
| `ppsdis <in.ppb> [--name NAME]... [--ppd FILE] [--pc PC]...` | `.ppb` を逆アセンブルする。デバッグ情報（`--ppd`、省略時は隣の `.ppd`）があれば関数名とソースの行をはさむ。`--pc` は pc（10 進、`0x` で 16 進）をソースの位置にする（spec/debug.md） |
| `ppstest run ...` / `ppstest coverage <dir>` | VM テスト（`tests/vm/*.ppsa`）のランナー。CTest から呼ばれる |

ライブラリ（`src/`）はコンパイラ（`compiler/`）からも使います。

| モジュール | 内容 |
| --- | --- |
| `opcodes` | opcode 表。`build.rs` が `vm/include/pps_opcodes.h` の X-macro から生成する（手で書かない） |
| `module` | `.ppb` の読み書き、FNV-1a |
| `decode` | 命令のデコード |
| `stack` | 関数ごとの抽象実行で max_stack を求める（spec §6 手順5・6 と同じ規則） |
| `asm` / `disasm` | アセンブラと逆アセンブラ |

```sh
cargo run -q -p ppstools --bin ppsasm -- tests/vm/call.ppsa -o /tmp/call.ppb
cargo run -q -p ppstools --bin ppsdis -- /tmp/call.ppb
```

## アセンブリ（`.ppsa`）の構文

1 行に 1 つ、ディレクティブか命令を書きます。`;` から行末まではコメントです。オペランドは空白かカンマで区切ります。

```
.native print_i32 1 0          ; ネイティブ関数（名前 引数の数 戻り値の数 [sig]）。宣言順に番号 0, 1, ...
.globals 16                    ; globals_size（バイト、4 の倍数）
.str msg "hi\n"                ; ROM 文字列（本体のバイト列だけ）。str の値は PUSH_ROM msg と長さ（PUSH_I8 3）
.bytes tbl 1 2 0xFF            ; ROM の生バイト列

.func main 0 1 0 export        ; 関数（名前 引数 ローカル(引数を含む) 戻り値 [export]）
    PUSH_I8 3
    STL 0
loop:                          ; コードラベル（関数内で有効）
    LDL0
    CALLN print_i32            ; ネイティブは名前か番号
    INCL 0, -1
    LDL0
    JNZ_S loop                 ; ジャンプ先はラベル（数値なら生の相対値）
    PUSH_ROM msg               ; ROM ラベルか数値
    CALLN print_str
    RET
```

| ディレクティブ | 意味 |
| --- | --- |
| `.flags N` | ヘッダの flags を指定する。省略時は f32 命令を使っていれば bit0 を立てる |
| `.globals N` | globals_size |
| `.version N` | ヘッダの version（省略時 2。古い版を拒否するテスト用） |
| `.gexport NAME OFF SIZE` | グローバルのエクスポート表のエントリ（`export var`。RAM 領域内の位置とバイト数） |
| `.native NAME NARGS NRET [SIG]` | ネイティブ表のエントリ。名前は FNV-1a でハッシュする。SIG は型シグネチャ（spec/bytecode.md §6、省略時 0 = 照合しない）。逆アセンブラは 0 でないときだけ出す |
| `.str LABEL "..."` | ROM 文字列（本体のバイト列だけ。長さ・NUL は置かない。DESIGN.md §4.8）。エスケープは `\n \t \r \\ \" \0 \xHH`。各項目は前の項目のすぐ後ろに置く |
| `.bytes LABEL B...` | ROM の生バイト列 |
| `.func NAME NARGS NLOCALS NRET [export]` | 関数を始める。`export` を付けると同名でエクスポートする |
| `.export NAME [FUNC]` | エクスポート（FUNC を省略すると NAME と同じ関数） |
| `.task` | 直前の `.func` をタスクにする（関数表の reserved の bit 0。引数・戻り値・フレーム領域なし。`YIELD` が使える。spec/bytecode.md §2） |
| `.max_stack N` | 関数の max_stack を指定する（省略時は抽象実行で求め、スタックの誤りはエラーにする） |
| `.byte B...` | コードに生バイトを置く（壊れたモジュールのテスト用。`.max_stack` と組み合わせる） |

- 関数0は `__init` です。`__init` を書かなければ、`RET` だけの `__init` を先頭に補います。書く場合は最初の関数にします。
- 命令名は `pps_opcodes.h` と同じで、大文字小文字は区別しません。
- 整数は `123`、`-5`、`0x7F`、`0b1010`、`1_000`。`PUSH_I32` には `1.5` や `3e9` のような f32 も書けます（ビット列を積む）。
- `CALL` は関数名、`CALLN` はネイティブ名、`PUSH_ROM` は ROM ラベル、ジャンプはコードラベルを受け付けます。どれも数値でも書けます。
- `TSWITCH default, case0, case1, ...`、`INCL idx, delta`、`LDF32 idx, off`。

## VM テストの指示（`tests/vm/*.ppsa`）

テストファイルは普通の `.ppsa` で、行頭の `; キー: 値` を `ppstest` が読みます。

| 指示 | 意味 |
| --- | --- |
| `; requires: f32` / `; requires: !f32` | VM の構成が合わなければスキップ |
| `; entry: NAME` | 新しいケースを始め、エクスポート NAME を呼ぶ（書かなければ `main` を呼ぶ 1 ケース） |
| `; expect: TEXT` | 標準出力の 1 行。順に並べ、出力全体と比べる |
| `; trap: CODE` | `pps_call` が返すべき状態（`TRAP` `DIV0` `MEM` `BOUNDS` `OOM` `STACK` `BADMOD` `STOPPED`） |
| `; trap-at: LABEL` | トラップした命令の位置（コードラベル） |
| `; trap-arg: N` | `TRAP` 命令のオペランド |
| `; backtrace: L1 L2 ...` | トラップしたときの呼び出し元（`CALL`・`CALLI` の位置のラベル、近い方から。空ならなし）。spec/debug.md §2 |
| `; load: CODE` | `pps_load` が返すべき状態 |
| `; patch: EXPR B0 B1 ...` | このケースのモジュールの EXPR の位置にバイト列を上書きする（壊れたモジュールのテスト用） |
| `; truncate: EXPR` | このケースのモジュールを EXPR バイトに切り詰める |
| `; vm-args: ARGS` | このケースで `pps_run` に渡すオプション（`--ram N`、`--verify-buf N`） |

`EXPR` は整数と名前を `+` と `-` でつないだ式です。名前は `hdr` `natives` `exports` `gexports` `funcs` `rom` `code` `size`（各セクションの先頭とモジュールの大きさ）と、コードラベル（`code` からの位置）です。たとえば `funcs+8+5` は関数1の n_locals、`loop+1` はラベル `loop` の命令のオペランドです。

`requires` に使える名前は `pps_run --features` が表示するもの（`f32`、`trusted`）です。検証器に頼るテスト（`bad_code` など）は `; requires: !trusted` を付けます。

`ppstest coverage tests/vm` は、全 opcode と全トラップコードがどこかのテストで使われていることを確かめます（CTest の `vm.coverage`）。
