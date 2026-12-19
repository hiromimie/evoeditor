# evoeditor

日本語の編集品質を重視した、Rust 製のテキストエディタです。Windows の端末 (Windows Terminal) で動く端末版 (TUI) を、無償・オープンソースで提供します。GUI 版 (evoeditor-pro) は有償で提供する予定です。

## 特長

- 日本語の入力と表示: IME での入力、幅の広い文字や結合文字の表示、曖昧幅の設定。
- 文字コード: UTF-8 (BOM の有無)、UTF-16、Shift_JIS、EUC-JP、ISO-2022-JP などを判定して開き、何も変えずに保存すれば元と同じバイト列に戻します。戻せない文字があるファイルは読み取り専用で開きます。
- 壊さない保存: 一時ファイルに書いてから置き換えます。保存の途中で失敗しても、元のファイルがどうなったかを知らせます。編集中の内容はスワップに書き、異常終了の後に復元できます。
- 検索と置換 (正規表現)、保存済みの内容やほかのファイルとの差分の表示。
- 本文に含まれる制御文字 (ESC、双方向テキストの制御文字など) は記号で見せ、端末にそのまま送りません。
- 日本語と英語の表示 (OS の言語で選び、設定で変えられます)。
- タブで複数のファイルを開き、画面を左右や上下に分けて同じ文書を別の位置で見られます (v0.2)。
- 折り返し (日本語の禁則つき)、空白・全角空白・改行の表示、コマンドパレット (v0.2)。
- 差分の左右並びの表示、行内の差分、ハンクごとの移動と取り消し (v0.2)。
- 全角と半角、ひらがなとカタカナを区別しない検索 (v0.2)。
- 開いているファイルがほかのプログラムで変更されたら知らせます。未保存の変更がなければ自動で読み直します (v0.2)。
- 構文の色付け (Rust、C、C++、C#、Python、JavaScript、TypeScript、JSON、TOML、YAML、Markdown、HTML、CSS、XML、Bash、PowerShell) とテーマ (v0.3)。
- ファイルツリー: フォルダを開いて、ファイルを見る、開く、新しく作る、名前を変える (v0.3)。
- Linux (x86_64) の端末で動きます (v0.3)。
- ファイルツリーでの削除 (ごみ箱へ)、移動とコピー、ドライブの一覧。.gitignore に当たるファイルは薄く出します (v0.4)。
- プロジェクト全体の検索 (Ctrl+Shift+F、Alt+Shift+F) (v0.4)。
- 差分のビューの中で直接編集でき、自動で比べ直します。開いている文書同士も比べられます (v0.4)。
- Git: 変更行の印、ブランチ名、ツリーの印、変更の一覧、ファイルとハンク単位のステージ、コミット。外部の git もフックも動かしません (v0.4)。
- フォルダごとの設定 (`.evoeditor\config.toml`) と、フォルダの信頼 (v0.4)。
- 2MB を超え 10MB までのファイルにも、軽い方式で構文の色を付けます。状態表示に「(簡易)」と出ます (v0.4.2)。
- 既定の配色は落ち着いた紫寄りの暗い配色です。端末の16色に従う見た目は `theme = "terminal"` で選べます。編集の区画の右端に縦のスクロールバーを出します (v0.4.3)。
- ファイル名の一部を打って、フォルダの下のファイルを開けます (Ctrl+P) (v0.4.4)。
- 行番号で移動 (Ctrl+G)、コメントの切り替え (Ctrl+/)、行の移動 (Alt+↑ / Alt+↓) と複製 (Alt+Shift+↓ / Alt+Shift+↑) (v0.4.5)。
- ファイルを渡さずに起動すると、前回の終了のときのタブ、分割、カーソルの位置を戻します。未保存の内容は戻しません (終了のときに今までどおり尋ねます)。設定の `[session]` に `restore = false` と書くと戻しません (v0.4.6)。

## 動く環境

- Windows 11 (x86_64) と Windows Terminal。Windows 10 でも動くはずですが、確かめる範囲を絞っています。
- 従来のコンソール (conhost) では、表示や入力の一部が正しく動かないため、起動時に警告を出します。
- Linux (x86_64)。静的にリンクした1つの実行ファイルなので、ディストリビューションを選びません。GNOME Terminal、Konsole、WezTerm、kitty、Alacritty などの端末で使えます。

## 入手と起動

GitHub Releases から zip を落として、好きな場所に展開します。インストールは要りません。

```powershell
.\evoeditor.exe ファイル名.txt
```

| 引数 | 動き |
|---|---|
| (なし) | 新しい空の文書で起動します |
| `<ファイル>...` | そのファイルを開きます (複数ならタブで開きます)。フォルダを渡すと、ファイルツリーで開きます |
| `--encoding <名前>` | 判定をせず、その文字コードで開きます (`shift_jis`、`euc-jp`、`utf-16le` など) |
| `--log` | ログを書きます (本文は書きません) |
| `--version`、`--help` | 版、使い方、設定の場所を出します |

zip の SHA256 は、同じリリースの `SHA256SUMS` と比べて確かめられます。

```powershell
Get-FileHash -Algorithm SHA256 .\evoeditor-v0.4.5-x86_64-pc-windows-msvc.zip
```

Linux では tar.gz を展開し、実行ファイルを `~/.local/bin` などのパスの通った場所に置きます。

```sh
tar -xzf evoeditor-v0.4.5-x86_64-unknown-linux-musl.tar.gz
cp evoeditor-v0.4.5-x86_64-unknown-linux-musl/evoeditor ~/.local/bin/
sha256sum -c --ignore-missing SHA256SUMS
```

### Windows の SmartScreen の警告について

実行ファイルにはコード署名をしていないため、初めて起動するときに「Windows によって PC が保護されました」と出ることがあります。上の手順でハッシュを確かめたうえで、「詳細情報」から「実行」を選ぶと起動できます。zip のプロパティで「許可する」(ブロックの解除) にチェックを入れてから展開しても、警告を減らせます。

## 使い方

主なキーは次のとおりです。F1 ですべてのキーの一覧を、F10 (または Alt キーを押して離す) でメニューを開けます。

| キー | 動き |
|---|---|
| Ctrl+O / Ctrl+S / Ctrl+Shift+S | 開く / 保存 / 名前を付けて保存 |
| Ctrl+P | ファイル名で開く (開いたフォルダか、今のファイルのフォルダの下を探します) |
| Ctrl+Z / Ctrl+Y | 元に戻す / やり直す |
| Ctrl+C / Ctrl+X / Ctrl+V | コピー / 切り取り / 貼り付け |
| Ctrl+F / Ctrl+H | 検索 / 置換 |
| Ctrl+G | 行番号で移動 (`行` か `行:桁`) |
| Ctrl+/ | コメントの切り替え |
| Alt+↑ / Alt+↓ | 行を上へ / 下へ移す |
| Alt+Shift+↓ / Alt+Shift+↑ | 行を下へ / 上へ複製する |
| F3 / Shift+F3 | 次を検索 / 前を検索 |
| Ctrl+N / Ctrl+W | 新しいタブ / タブを閉じる |
| Ctrl+F6 / Ctrl+Shift+F6 | 次のタブ / 前のタブ (Ctrl+PageDown / Ctrl+PageUp、Ctrl+Tab / Ctrl+Shift+Tab でも切り替えますが、Windows Terminal やキーボードによっては届きません) |
| F6 / Shift+F6 | 次の区画 / 前の区画 (画面の分割はメニューから) |
| Alt+Z | 折り返しの切り替え |
| Ctrl+Shift+P / Alt+P | コマンドパレット (Windows Terminal は Ctrl+Shift+P を自分で使うため、Alt+P も使えます) |
| Ctrl+B | ファイルツリーの表示と移動 (フォルダは「ファイル」メニューの「フォルダを開く」か、起動時の引数にフォルダを渡して開きます) |
| (ツリーの中で) Backspace / Alt+↑、Ctrl+O | 1つ上のフォルダへ移る、別のフォルダやドライブ (`D:\` など) を開く |
| F7 / Shift+F7 | 差分のビューで次のハンク / 前のハンク |
| Ctrl+Q | 終了 |

tmux の中では、Ctrl+B は tmux が使うため evoeditor に届きません。メニューの「表示」からファイルツリーを開くか、`keymap.toml` で別のキーを割り当ててください。Linux の多くの端末は Ctrl+Shift+文字 を Ctrl+文字 と区別できません。キーを区別して送る拡張 (kitty の方式) に対応した端末 (kitty、WezTerm など) では区別できます。

## 設定

設定は、実行ファイルの隣の `evoeditor-config\` に置きます (`config.toml` と `keymap.toml`)。初めて起動したときに、説明付きの既定の設定を書き出します。書き込めない場所に置いたときは、警告を出して設定を保存せずに動きます。

スワップ (復元用のファイル)、保存中の印、ログは `%LOCALAPPDATA%\evoeditor\` に置きます。

Linux では、設定を `~/.config/evoeditor/` (`$XDG_CONFIG_HOME/evoeditor/`) に置きます。実行ファイルの隣に `evoeditor-config/` フォルダがあれば、そこを使います (ポータブル)。スワップ、保存中の印、ログは `~/.local/state/evoeditor/` (`$XDG_STATE_HOME/evoeditor/`) に、本人だけが読める権限で置きます。

## ライセンス

MIT OR Apache-2.0 のデュアルライセンスです。利用者はどちらかを選べます。

- [LICENSE-MIT](LICENSE-MIT)
- [LICENSE-APACHE](LICENSE-APACHE)

依存するクレートのライセンスは、配布物の `THIRD-PARTY-NOTICES` にまとめています。

Copyright (c) 2026 hiromimie

## 開発

仕様と設計の記録は [docs/](docs/README.md) にあります。寄稿の方法は [CONTRIBUTING.md](CONTRIBUTING.md)、脆弱性の報告は [SECURITY.md](SECURITY.md)、名前とロゴの扱いは [TRADEMARKS.md](TRADEMARKS.md) を見てください。
