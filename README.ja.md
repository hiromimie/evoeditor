<div align="center">

<img src=".github/icon.svg" alt="evoeditor のアイコン" width="128">

# evoeditor

**もう、文字化けで手を止めない。**

[ホームページ](https://evoeditor.evoref.com/) ・
[ダウンロード](https://evoeditor.evoref.com/download.html) ・
[機能一覧](https://evoeditor.evoref.com/features.html) ・
[インストール](https://evoeditor.evoref.com/install.html) ・
[キー一覧](https://evoeditor.evoref.com/keys.html) ・
[よくある質問](https://evoeditor.evoref.com/faq.html)

[English](README.md) | 日本語

</div>

evoeditor は、日本語の編集品質を重視した、端末で動くテキストエディタです。Rust で作り、無償・オープンソースで公開しています。保存は Ctrl+S、元に戻すは Ctrl+Z で、特別なモードはありません。Windows、Linux、Apple シリコンの Mac (試験版) で動きます。

## 特長

- **[日本語と文字コード](https://evoeditor.evoref.com/features.html#japanese)**: Shift_JIS、EUC-JP、UTF-16 などを自動で見分け、編集していない所は元のバイト列のまま保存します。CSV は列のそろった表で開けます。
- **[編集とファイル](https://evoeditor.evoref.com/features.html#editing)**: 壊さない保存と復元、ローカルの履歴、フォルダ全体の置換、複数カーソル、ファイルツリー。
- **[差分と Git](https://evoeditor.evoref.com/features.html#git)**: 左右に並べてそのまま書き込める差分と、ステージ、コミット、push、履歴、blame、競合の解決、rebase。
- **[コードと端末](https://evoeditor.evoref.com/features.html#code)**: 言語サーバーによる補完とエラーの表示、26言語の色付け、タスクの実行、ログの追跡。

機能ごとの画面と使い方は、[ホームページ](https://evoeditor.evoref.com/features.html)で1つずつ紹介しています。

## インストール

[ダウンロードのページ](https://evoeditor.evoref.com/download.html)か [GitHub Releases](https://github.com/hiromimie/evoeditor/releases/latest) から、お使いの OS のファイルを落とし、手順に進んでください。

| OS | ファイル | 手順 |
|---|---|---|
| Windows 11 (x86_64)、Windows Terminal | インストーラー (`-setup.exe`) か zip | [Windows](https://evoeditor.evoref.com/install.html#windows) |
| Linux (x86_64) | deb、rpm、tar.gz | [Linux](https://evoeditor.evoref.com/install.html#linux) |
| Apple シリコンの Mac、macOS 14 以降 (**試験版**) | tar.gz | [Mac](https://evoeditor.evoref.com/install.html#mac) |

実行ファイルとインストーラーにはコード署名がないので、初めての起動を Windows や macOS が止めることがあります。先に、落としたファイルの SHA256 を `SHA256SUMS` と比べて確かめてから、次のようにしてください。

- **Windows**: 「Windows によって PC が保護されました」と出たら、「詳細情報」から「実行」を選びます。
- **Mac**: 実行ファイルに `xattr -d com.apple.quarantine` を実行し、落としたファイルに macOS が付ける印を外します。

更新は、「ヘルプ」メニューの「更新を確かめる」か、`evoeditor --update` で行います。deb と rpm では、代わりに新しい版を入れるコマンドを示します。

## 最初の操作

```sh
evoeditor file.txt    # ファイルを開く (Windows の zip で展開したフォルダからは .\evoeditor.exe file.txt)
evoeditor .           # フォルダをファイルツリーで開く
evoeditor --help      # すべての引数を見る
```

- **F1** で操作を名前から探せます。メニューは **F10** か **Ctrl+K M**、すべてのキーの一覧は Ctrl+K H です。
- **Ctrl+K G** のように書いたキーは、Ctrl+K を押して離し、次のキーを押します。日本語入力はオフにしてから押してください。
- Mac では、F キーを Fn と一緒に押します。Ctrl+Space と Ctrl+矢印 はシステムが使うので、補完は Ctrl+K Space、移動は Ctrl+K と矢印を使ってください。

キーの変え方も、[キー一覧](https://evoeditor.evoref.com/keys.html)にあります。

## 設定

設定 (`config.toml`、`keymap.toml` など) は、初めて起動したときに説明付きで書き出します。

| OS | 設定 | 復元用のファイルとログ (`--log`) |
|---|---|---|
| Windows (インストーラー) | `%APPDATA%\evoeditor\` | `%LOCALAPPDATA%\evoeditor\` |
| Windows (zip) | 実行ファイルの隣の `evoeditor-config\` | `%LOCALAPPDATA%\evoeditor\` |
| Linux、Mac | `~/.config/evoeditor/` | `~/.local/state/evoeditor/` |

Linux と Mac では、`$XDG_CONFIG_HOME` と `$XDG_STATE_HOME` にも従います。実行ファイルの隣に `evoeditor-config/` フォルダがあれば、設定はそこに置きます (ポータブル)。

## Mac の試験版について

自動の試験は macOS 15 と 26 で全部通っていますが、端末ごとの画面の見え方、日本語入力、Finder とのやり取りは、本物の Mac で人が確かめていません。うまく動かないときは[知らせてください](https://evoeditor.evoref.com/report.html)。

- 消したファイルはごみ箱に入りますが、Finder の「戻す」は使えないことがあります。
- 更新の後、GitHub のトークンを置いたキーチェーンを使ってよいか、macOS が尋ねることがあります。「常に許可」を選んでください。
- Git の機能には git (2.30 以降) が要ります。入っていなければ `xcode-select --install` で入れてください。

## 開発に参加する

不具合の報告と要望は、[Issue](https://github.com/hiromimie/evoeditor/issues) に日本語か英語で書いてください。寄稿の方法は [CONTRIBUTING.ja.md](CONTRIBUTING.ja.md)、脆弱性の報告は [SECURITY.ja.md](SECURITY.ja.md) にあります。仕様と設計の記録は [docs/](docs/README.md) にあります。

## ライセンス

[MIT](LICENSE-MIT) OR [Apache-2.0](LICENSE-APACHE) のデュアルライセンスです。利用者はどちらかを選べます。依存するクレートのライセンスは、配布物の `THIRD-PARTY-NOTICES` にまとめています。

名前とアイコンは、このライセンスの対象ではありません。[TRADEMARKS.md](TRADEMARKS.md) を見てください。有償の GUI 版 (evoeditor-pro) は、別に提供する予定です。

Copyright (c) 2026 hiromimie
