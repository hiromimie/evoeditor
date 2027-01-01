# evoeditor 仕様書

[English](en/README.md) | 日本語

evoeditor (無償・公開予定) と evoeditor-pro (有償・非公開) の仕様書です。evoeditor-pro の仕様のうち、公開してよい範囲 (境界と拡張点) だけをここに書き、有償版だけの機能の詳細は evoeditor-pro のリポジトリに置きます。

## 状態

ドキュメントファーストで進めています。コードを書く前に、この仕様書で決めることを決めます。

- 各文書の項目には状態を付けます: **確定** (ユーザーが決めた)、**仮確定** (ユーザーが決めたが、試作の実測で見直す)、**提案** (まだ決まっていない)、**未着手**。
- 目次の「状態」は文書全体の進み具合です: **骨組み** (見出しと要点だけ)、**初稿** (一通り書いてあり、見直しを待つ)。
- 決定はすべて [03-decisions.md](03-decisions.md) に記録し、ほかの文書からはその番号で参照します。

## 目次

| 文書 | 内容 | 状態 |
|---|---|---|
| [01-requirements.md](01-requirements.md) | 目的、対象の利用者、機能要件、非機能要件 (安全性・速度・メモリ・セキュリティ・アクセシビリティ・設定)、版ごとの範囲 | 初稿 |
| [02-architecture.md](02-architecture.md) | クレートの構成、コアと画面の境界、依存の規則、無償版と有償版の分け方 | 初稿 |
| [03-decisions.md](03-decisions.md) | 決定記録 (ADR) と未決事項の一覧 | 初稿 |
| [04-core-design.md](04-core-design.md) | テキストの持ち方、undo / redo、読み込みと保存、スワップ、検索、起動・開く・終了 | 初稿 |
| [05-ui-boundary.md](05-ui-boundary.md) | 境界型: 入力、表示モデル、装飾、効果、シェル、能力の宣言 | 初稿 |
| [06-platform.md](06-platform.md) | evo-platform の trait と Windows の実装 (ファイル、端末、クリップボード、置き場所、配布) | 初稿 |
| [07-licensing.md](07-licensing.md) | ライセンス、依存の許可リストと検査、同梱物の台帳、名前の使用規則、AI 生成コード、公開前チェック | 初稿 |
| [08-roadmap.md](08-roadmap.md) | 段階ごとの到達点、v0.1 までの実装の順序、v0.2 以降と有償版の進め方 | 初稿 |
| [09-testing.md](09-testing.md) | 試験の種類、性質テスト、保存の失敗注入、fuzz、CI、ベンチマーク、手での確認 | 初稿 |

## 用語

| 用語 | 意味 |
|---|---|
| コア | 文書の状態とコマンドを持つ部分。I/O もループも持たない (evo-core など) |
| フロントエンド | コアを動かして画面に描く部分。TUI (evo-tui) と GUI (evo-gui、有償版) |
| 境界型 | コアとフロントエンドの間でやり取りする型 (evo-ui) |
| 表示モデル | コアが出す「何を表示するか」。論理的な行、テキストの区間、スタイル、装飾、論理位置からなり、セル座標を含まない |
| 無償版 | evoeditor。公開予定のリポジトリ hiromimie/evoeditor から配布する TUI 版 |
| 有償版 | evoeditor-pro。非公開リポジトリ hiromimie/evoeditor-pro で開発し、販売サイトから配布する GUI 版 |
| Host | evo-ui に置く、フロントエンドから見た窓口の trait (`handle`、`view`、`shell`)。evo-app が実装する。evo-tui と evo-gui は evo-core と evo-app に依存せず、Host のほかは evo-layout、evo-platform、evo-i18n だけを使う (ADR-0035) |
| evo-api | 有償版、evo-ai、evo-automation が使ってよい公開 API を再公開する窓口のクレート。これらは evo-api だけに依存する (v0.7.0 から。ADR-0045、ADR-0116) |
| Notice / Waker の notify / シェルの通知 | Notice は利用者への表示。`Waker` の notify は Core を起こす合図。シェルの通知は、頼んでいない外部の変化 (LSP の診断、ファイルの監視など) を Core に渡すもの。05 §3.2 では型を仮に `ShellEvent` と呼ぶ (ADR-0045) |
| インストール版 | インストーラーで利用者ごとに入れる配布の形。設定を `%APPDATA%\evoeditor\` に置く。v0.6.28 から (ADR-0038、ADR-0110) |
| ポータブル版 | zip を好きな場所に展開して使う配布の形。実行ファイルの隣の `evoeditor-config\` に設定を置き、設定ごと持ち運べる (ADR-0041) |
| 設定の場所 / PC ごとの場所 | 設定の場所は、ポータブル版は実行ファイルの隣の `evoeditor-config\`、インストール版は `%APPDATA%\evoeditor\`。PC ごとの場所 (`%LOCALAPPDATA%\evoeditor\`) はスワップ、保存中の印、ログ、キャッシュを置き、持ち運ばない (ADR-0038) |
| スワップ | 未保存の変更を異常終了から復元するために書く、本文の全体の写し (ADR-0027、ADR-0030) |
| コマンドの文脈 | キー割り当てが効く先。`editor`、`input`、`confirm`、`menu` の4つ。`keymap.toml` の `when` で指定する (05 §3.5、ADR-0046) |
| キーのないコマンド | 既定のキーを割り当てていないコマンド (`file.reopen_with_encoding` など)。パレットとメニューから使える (05 §3.3、ADR-0046) |
