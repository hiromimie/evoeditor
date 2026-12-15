# evoeditor

日本語の編集品質を重視した、Rust 製のテキストエディタです。Windows の端末 (Windows Terminal) で動く端末版 (TUI) を、無償・オープンソースで提供します。GUI 版 (evoeditor-pro) は有償で提供する予定です。

## 特長 (v0.1)

- 日本語の入力と表示: IME での入力、幅の広い文字や結合文字の表示、曖昧幅の設定。
- 文字コード: UTF-8 (BOM の有無)、UTF-16、Shift_JIS、EUC-JP、ISO-2022-JP などを判定して開き、何も変えずに保存すれば元と同じバイト列に戻します。戻せない文字があるファイルは読み取り専用で開きます。
- 壊さない保存: 一時ファイルに書いてから置き換えます。保存の途中で失敗しても、元のファイルがどうなったかを知らせます。編集中の内容はスワップに書き、異常終了の後に復元できます。
- 検索と置換 (正規表現)、保存済みの内容やほかのファイルとの差分の表示。
- 本文に含まれる制御文字 (ESC、双方向テキストの制御文字など) は記号で見せ、端末にそのまま送りません。
- 日本語と英語の表示 (OS の言語で選び、設定で変えられます)。

## 動く環境

- Windows 11 (x86_64) と Windows Terminal。Windows 10 でも動くはずですが、確かめる範囲を絞っています。
- 従来のコンソール (conhost) では、表示や入力の一部が正しく動かないため、起動時に警告を出します。

## 入手と起動

GitHub Releases から zip を落として、好きな場所に展開します。インストールは要りません。

```powershell
.\evoeditor.exe ファイル名.txt
```

| 引数 | 動き |
|---|---|
| (なし) | 新しい空の文書で起動します |
| `<ファイル>` | そのファイルを開きます (1つだけ) |
| `--encoding <名前>` | 判定をせず、その文字コードで開きます (`shift_jis`、`euc-jp`、`utf-16le` など) |
| `--log` | ログを書きます (本文は書きません) |
| `--version`、`--help` | 版、使い方、設定の場所を出します |

zip の SHA256 は、同じリリースの `SHA256SUMS` と比べて確かめられます。

```powershell
Get-FileHash -Algorithm SHA256 .\evoeditor-v0.1.0-x86_64-pc-windows-msvc.zip
```

### Windows の SmartScreen の警告について

実行ファイルにはコード署名をしていないため、初めて起動するときに「Windows によって PC が保護されました」と出ることがあります。上の手順でハッシュを確かめたうえで、「詳細情報」から「実行」を選ぶと起動できます。zip のプロパティで「許可する」(ブロックの解除) にチェックを入れてから展開しても、警告を減らせます。

## 使い方

主なキーは次のとおりです。F1 ですべてのキーの一覧を、F10 (または Alt キーを押して離す) でメニューを開けます。

| キー | 動き |
|---|---|
| Ctrl+O / Ctrl+S / Ctrl+Shift+S | 開く / 保存 / 名前を付けて保存 |
| Ctrl+Z / Ctrl+Y | 元に戻す / やり直す |
| Ctrl+C / Ctrl+X / Ctrl+V | コピー / 切り取り / 貼り付け |
| Ctrl+F / Ctrl+H | 検索 / 置換 |
| F3 / Shift+F3 | 次を検索 / 前を検索 |
| Ctrl+Q | 終了 |

## 設定

設定は、実行ファイルの隣の `evoeditor-config\` に置きます (`config.toml` と `keymap.toml`)。初めて起動したときに、説明付きの既定の設定を書き出します。書き込めない場所に置いたときは、警告を出して設定を保存せずに動きます。

スワップ (復元用のファイル)、保存中の印、ログは `%LOCALAPPDATA%\evoeditor\` に置きます。

## ライセンス

MIT OR Apache-2.0 のデュアルライセンスです。利用者はどちらかを選べます。

- [LICENSE-MIT](LICENSE-MIT)
- [LICENSE-APACHE](LICENSE-APACHE)

依存するクレートのライセンスは、配布物の `THIRD-PARTY-NOTICES` にまとめています。

Copyright (c) 2026 hiromimie

## 開発

仕様と設計の記録は [docs/](docs/README.md) にあります。寄稿の方法は [CONTRIBUTING.md](CONTRIBUTING.md)、脆弱性の報告は [SECURITY.md](SECURITY.md)、名前とロゴの扱いは [TRADEMARKS.md](TRADEMARKS.md) を見てください。
