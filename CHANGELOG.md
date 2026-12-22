# 変更の記録

版の付け方は [セマンティック バージョニング](https://semver.org/lang/ja/)です。互換の約束は [README](README.md#版と互換性) にあります。

## 1.0.0

最初の版です。

- 言語：静的型付け、ヒープなし・GC なし。配列・構造体・参照とスライス・`str`・`enum`・`match`・関数の値、ジェネリクス、`Result<T, E>` と `?`、タスク（`task`・`yield`）
- VM：C99、`malloc`・`printf` なし。ロード時の検証、トラップとバックトレース、止める要求。モジュールの形式は version 3
- 標準のライブラリ：数学、文字列、ビット、CRC、時間（`Time64`）、入力、`Vec`・`Map`、ボードの入出力、割り込み・イベント
- 道具：`pps`（build・check・fmt・run・upload・dis・asm・bind・lsp・keygen・sign）、VS Code の拡張、ブラウザのプレイグラウンド
- ポート：posix（PC）、NuttX（RP2350）、移植の雛形。C・C++・Rust のバインド
- 署名つきのモジュール `.ppbs`（Ed25519、任意の部品）

まだ実機で確かめていないことと、未対応のこと：

- Windows での `pps upload`、SPI・UART・I2C の配線、PWM の波形、Ctrl-C での停止、割り込み・イベント、署名の検証、Cortex-M0+
- NuttX の `pps` コマンドとプレイグラウンドは `task` に未対応
