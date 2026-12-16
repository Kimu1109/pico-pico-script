# CLAUDE.md

マイコン向けの軽量スクリプト言語（仮称 tinyscript）のリポジトリです。PCでコンパイルし、マイコン上の小さなスタックVMで実行します。

## 最初に読むもの

1. `docs/DESIGN.md` — 目標、言語仕様、API、実装フェーズ
2. `spec/bytecode.md` — バイトコードとモジュール形式の仕様
3. `vm/include/ts_opcodes.h` — opcode 定義（X-macro）

## 守ること

- **仕様が正です。** 実装の都合で仕様と違う動作にしたくなったら、先に `spec/bytecode.md` か `docs/DESIGN.md` を直す変更を提案し、ユーザーの了承を得てからコードを書いてください。
- **opcode を増やす・番号を変えるときは**、`ts_opcodes.h` と `spec/bytecode.md` を同じコミットで直してください。opcode の表を手で別に書かないこと（逆アセンブラやコンパイラの表も X-macro から生成する）。
- **VM（`vm/`）の制約**：C99、`malloc`/`printf` 禁止、未定義動作を書かない、`-Wall -Wextra -Wpedantic -Werror` で通すこと（詳細は DESIGN.md §7）。
- **DESIGN.md §9 の未決事項**（コンパイラの実装言語、言語名）は、勝手に決めずにユーザーに確認してください。
- **フェーズ順に進めてください**（DESIGN.md §8）。各フェーズの完了条件を満たしてから次へ進みます。VM のテストは、コンパイラを待たずに `tsasm` で書いたアセンブリで行います。
- テストを通すために仕様の意味を変えたり、テストを削ったりしないこと。仕様が間違っていると思ったら、そう報告してください。
- Flash・RAM の使用量は目標値（DESIGN.md §1）に影響するので、大きな変更の後は posix ビルドのサイズ（`size` コマンド）を確認し、増え方が大きければ報告してください。

## コマンド（P0 で整備する）

```sh
cmake -S . -B build -DTS_ENABLE_F32=ON
cmake --build build
ctest --test-dir build --output-on-failure
```
