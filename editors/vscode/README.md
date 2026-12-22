# pico-pico-script for VS Code

`.pico`（pico-pico-script）の色付けと、言語サーバー `pps lsp` につなぐ拡張です（DESIGN.md §5.1）。

- 色付け（TextMate 文法 `syntaxes/pico.tmLanguage.json`）：言語サーバーがなくても効きます。
- 言語サーバー：エラーの表示（複数。既定で 20 件まで）、ホバー（名前の種類と型）、定義へ移動、補完、引数の説明（シグネチャ）、参照の検索、名前の変更（F2。ほかのファイルも書き換える）、アウトライン（文書のシンボル）、整形（「ドキュメントのフォーマット」。`pps fmt` と同じ）。
  ファイルの行頭の `// with: パス` で、一緒にコンパイルするファイルを指定します。

## 入れ方

1. `pps` を入れます（リポジトリのルートで `cargo install --path compiler`）。`PATH` にない場合は、設定 `pps.path` に場所を書きます。
2. 拡張の `.vsix` を入れます。CI（GitHub Actions の `ci` ワークフロー）の成果物 `pico-pico-script-vsix` にあるものを使うか、
   ここで作ります：

```sh
cd editors/vscode
npm ci
npm test            # 文法のテスト
npm run package     # pico-pico-script.vsix
code --install-extension pico-pico-script.vsix
```

## 設定

| 設定 | 既定 | 内容 |
| --- | --- | --- |
| `pps.path` | `pps` | `pps` コマンドの場所（`pps lsp` として起動する） |
| `pps.trace.server` | `off` | 言語サーバーとのやりとりを出力パネルに出す（`messages`・`verbose`） |
