# 02. アーキテクチャ

[English](en/02-architecture.md) | 日本語

コアはループを持たない状態機械とし、TUI と GUI を最初から対等な2つのフロントエンドとして扱う (ADR-0006)。コアと画面の境界はセルではなく論理的な表示モデルで定義する。フロントエンドはコアを直接呼ばず、evo-ui の窓口 `Host` だけを通す (ADR-0035)。

状態の凡例: **確定** / **提案** / **未着手**。

## 1. リポジトリとクレートの構成

最初に作るクレートは evo-text、evo-ui、evo-core、evo-tui、evo-platform、evo-testkit に evo-app を加えた7個に絞り、残りは必要になった時点で切り出す (ADR-0035、ADR-0045、確定)。evo-app は M1 から独立したクレートにする。evo-platform を最初から別のクレートにするのは、crossterm と windows-sys を evo-platform に閉じ込める規則 (06 §2) を初日から守るため。

```
hiromimie/evoeditor (公開予定、MIT OR Apache-2.0)
  crates/
    evo-text       ロープ、位置の変換、書記素、変更セット、選択範囲               
    evo-ui         境界型 (入力、表示モデル、フロントエンド向けの効果、能力、IME の未確定文字列、
                   差分の装飾) と、フロントエンドから見た窓口の trait `Host`
    evo-core       Core (ワークスペース全体)、Document と View (ID で持つ)、入力のフォーカス、
                   undo / redo、複数カーソル、検索、コマンドの登録簿、キーマップ、設定のモデル、
                   `Env` と `LayoutQuery` の trait、サービス向けの効果とイベント (ジョブとその結果)
    evo-tui        端末のフロントエンド (セルのバッファ、差分の書き出し、端末へ出す前の文字の検査)
    evo-platform   保存、監視、クリップボード、端末、プロセスの起動 (OS 依存はここだけ)
    evo-testkit    ヘッドレスのフロントエンド、偽のファイルシステムと時計、固定幅の計測
    evo-app        `Host` の実装、ジョブとスワップのスレッド、`LayoutQuery` の実装、
                   拡張点 (コマンド、ビュー、ジョブ、シェルの区画、外部からの入力の元、装飾の提供者)。
                   ループは持たない
    evo-layout     折り返しと表示桁 (計測 trait 経由)、折り返しの目印               ← 以下は必要になったら
    evo-diff       差分の計算 (I/O なし)
    evo-encoding   文字コードの判定と変換 (I/O なし)
    evo-i18n       Fluent による文言の解決。文言のファイルもここに置く (v0.6.27。ADR-0109)
    evo-theme      テーマの組み立て、組み込みのテーマ、色の型 (v0.6.27。ADR-0109)
    evo-front      どのフロントエンドでも同じ画面の決まり (v0.6.31。ADR-0114)
    evo-workspace  プロジェクト、ファイルツリー
    evo-syntax     tree-sitter
    evo-lsp        LSP クライアント
    evo-vcs        Git (v0.5 から PC の git。ADR-0069) と GitHub の通信
    evo-api        有償版、evo-ai、evo-automation が使ってよい公開 API の窓口 (v0.7.0。ADR-0045、ADR-0116)。
                   画面を作る側の `front` と、組み立てに使う `app` に分けて再公開する。拡張点、evo-text の
                   変更セット、evo-diff、evo-vcs は、拡張点を作るときに足す
  bins/evoeditor   TUI 版の実行ファイル。プラットフォーム、evo-app、evo-tui を組み立てる。

hiromimie/evoeditor-pro (非公開)
  crates/
    evo-gui        GUI のフロントエンド (GPUI。ADR-0115)。`Host` だけを使う
    evo-pro-*      有償版だけの機能 (3方向マージ、PR レビュー、Issue など)。evo-api だけに依存し、evo-app の拡張点に登録する
    evo-ai         (候補) AI の接続先と補完・生成の調停。evo-api だけに依存する (ADR-0102)
    evo-automation (候補) 外部からの操作の窓口、権限、JSON-RPC。evo-api だけに依存する (ADR-0102)
  bins/evoeditor-pro  有償版の実行ファイル。組み立てと拡張の登録を行う
                      `--headless` のときの繰り返し (ループ) もここに置く (画面は使わない。ADR-0102)
```

### 1.1 各クレートの役割

| クレート | 役割 | 根拠 |
|---|---|---|
| evo-ui | 境界型と `Host` trait (`handle`、`view`、`shell`)。フロントエンド向けの効果 (再描画、クリップボード、Notice、終了) もここ。コマンドの引数のための、JSON に似た値の型もここに置く (serde_json に依存しない)。外部のクレートに依存しない | ADR-0035、05 §2、§6 |
| evo-core | Core はワークスペース全体を1つ持つ。`Document` (本文、undo、保存の状態、版番号) と `View` (選択、スクロールの基準、sticky column) を分けて ID で持ち、入力のフォーカスも持つ。`Env` と `LayoutQuery` の trait (計測の型は evo-layout) と、サービス向けの効果 (ジョブとその結果) を定める。I/O とスレッドは持たない | ADR-0006、ADR-0028、ADR-0035 |
| evo-app | `Host` を実装する。Core を持ち、`Env` を組み立てて Core を呼ぶ。サービス向けの効果をスレッドで実行し、結果とシェルの通知を Core に戻す。evo-app の拡張点 (trait の一覧) を持ち、拡張が登録したコマンド ID の実行を引き受ける (登録簿は Core に一つ。§5)。ループは持たない。起動の手順のうち、画面の作りによらない部分も持つ (v0.6.27。04 §8.2)。表示の言語、テーマ、文字の幅の決め方と、設定を読み直したときの当て直しも持つ (v0.6.31)。起動の引数の読み取り、画面を出さない呼び出し、バージョン情報の本文も持つ (v0.7.0) | ADR-0035、ADR-0040、ADR-0109、ADR-0114、ADR-0116 |
| evo-i18n、evo-theme | 文言とテーマ。どのフロントエンドからも使う。描き方 (端末の色の番号への置き換えの書き出し、フォント) は持たない (v0.6.27) | ADR-0012、ADR-0109 |
| evo-front | 端末にも GUI にも要る画面の決まり: 1回のループの効果の処理、分割した区画の置き方と大きさの知らせ、スクロールバーのつまみの計算、行の途中のスクロールの端数、画面の位置と本文の位置の変換、状態表示とタブの名前の文。描かず、端末にもフォントにも触れない。長さは計測の単位で受け取るので、桁でも画素でも使える (v0.6.31) | ADR-0114 |
| evo-tui、evo-gui | ループを持ち、入力を集めて `Host` に渡し、表示モデルを描く。evo-core と evo-app を知らない | ADR-0035 |
| evo-platform | OS に依存する処理の trait とその実装 (06 §2)。外部からの接続を待ち受ける trait (名前付きパイプ、stdio) もここに置く | ADR-0009、ADR-0019、ADR-0045 |
| evo-api | 有償版、evo-ai、evo-automation が使ってよい公開 API を再公開する窓口。これらのクレートは evo-api だけに依存する。`front` (画面を作る側) と `app` (実行ファイルの組み立て) に分ける。互換の検査は、再公開する元のクレートを対象にする (§5。提案) (v0.7.0) | ADR-0045、ADR-0040、ADR-0115、ADR-0116 |
| bins | 組み立てだけを行う: 製品の情報 (名前、版、更新の確認先など。v0.6.27、ADR-0109)、プラットフォームの実装、フロントエンドの計測と能力、evo-app、拡張点への登録をつないでループを始める。`--headless` のときの繰り返しは bins/evoeditor-pro に置く (evo-tui は使わない) | ADR-0035、ADR-0045 |
| evo-testkit | 試験だけで使う。ヘッドレスのフロントエンド、偽の evo-platform の実装、固定幅の計測 | 09 §2 |

### 1.2 切り出す前の置き場所

まだ切り出していないクレートは、次の場所のモジュールとして始める (提案)。evo-app は M1 から独立したクレートにするので、この表には置かない (ADR-0045)。依存の向き (§4) を守れる場所を選んでいる。

| クレート | 切り出すまでの置き場所 | 理由 |
|---|---|---|
| evo-layout | evo-text の `layout` モジュール | evo-core と evo-tui の両方が使う。evo-tui は evo-core に依存できないので、両者より下に置く |
| evo-diff、evo-encoding | evo-core のモジュール | I/O を持たず、v0.1 で使うのは主に evo-core と evo-app |
| evo-i18n、evo-theme | v0.6.26 までは evo-tui のモジュール。v0.6.27 で切り出した (ADR-0109) | 翻訳と配色はフロントエンドが行う (ADR-0012)。端末と GUI で同じものを使う |
| (設定と引数の解析) | 型と既定値、キーの文字列の解析は evo-core。TOML の読み込みと警告、雛形の書き出しは evo-app。コマンドラインは bins (lexopt)。v0.7.0 から evo-app の `cli` (ADR-0116) | 新しいクレートは作らない (確定、ADR-0048) |
| (文言の置き場所) | evo-i18n の `locales/ja/*.ftl` と `locales/en/*.ftl` | 実行ファイルに埋め込む。文言 ID は `領域-項目-詳細`。見つからなければ英語に戻る。言語は bins が決めて (設定の `ui.language`、`auto` なら `Locale` の OS の言語) evo-tui に渡す。`--help` は OS の言語で出す。日本語と英語のキーの一致は CI で調べる (09 §4、ADR-0046) |
| evo-workspace、evo-syntax、evo-lsp、evo-vcs | 始めから別のクレートにする。evo-syntax と evo-workspace は v0.3 (ADR-0054)、evo-vcs は v0.4、evo-lsp は v0.5 (ADR-0056) | v0.1 の範囲外 (ADR-0020) |
| evo-api、evo-ai、evo-automation | 有償版や AI 連携を始める前に作る。始めから別のクレートにする。evo-api は v0.7.0 で作った (ADR-0116) | v0.1 の範囲外 (ADR-0043、ADR-0045) |

## 2. 設計の柱

| # | 柱 | 状態 |
|---|---|---|
| 1 | コアは `handle(event) -> Vec<Effect>` の状態機械。I/O とスレッドはコアの外に置く | 確定 |
| 2 | 境界は論理的な表示モデル。コアはセル座標を出さない。表示モデルは見えている範囲だけを要求に応じて渡す | 確定 |
| 3 | 折り返しと表示桁は evo-layout が計測 trait (TUI はセル幅、GUI はフォントの実測) を使って計算する。試験は固定幅の計測で決定的にする | 確定 |
| 4 | IME の未確定文字列を最初から境界型に入れる | 確定 |
| 5 | シェル (ツリー、タブ、分割、パレット、ステータス) は「何を表示するか」の木として渡し、描き方はフロントエンドが決める | 確定 |
| 6 | サービス (構文解析、LSP、Git、監視) はコアが定義する trait の裏に置く。C の依存 (tree-sitter) はそのクレートに閉じる | 確定 |
| 7 | 非同期処理は tokio を使わず、スレッドとチャネルで行う。ジョブは evo-app のスレッドで実行し、フロントエンドは `Waker` だけを提供する (ADR-0035)。`Waker` の合図は `notify` と呼ぶ (ADR-0045) | 確定 |
| 8 | 境界型は serde で直列化でき (任意の feature)、契約の版番号を持つ。`Env` と `LayoutQuery` は直列化の対象にしない | 確定 (ADR-0035) |
| 9 | 有償版の機能は evo-app の拡張点に登録する (evo-api だけに依存する)。コアに有償版向けの分岐を入れない | 確定 |
| 10 | フロントエンドは evo-ui の `Host` だけを通してコアを動かす。組み立ては bins で行う | 確定 (ADR-0035) |
| 11 | ジョブとスワップには本文の不変な写し (ropey の O(1) の複製) を渡し、結果は元にした版番号で照合する | 確定 (ADR-0035) |
| 12 | メモリは速度の目標を守れる範囲で最小にし、キャッシュには必ず上限を付ける | 確定 (ADR-0039) |

## 3. データの流れ

**確定** (ADR-0035)。細目のうち「提案」と書いたものは実装の前に詰める。

### 3.1 全体の図

```
[フロントエンド (evo-tui / evo-gui)]  ループを持つ
   端末・窓 ──入力──▶ 入力の待ち行列
   (1) たまった入力をすべて取り出し、Host::handle(events) を1回呼ぶ
   (5) 返った効果 (Clipboard、Notice、Quit) を実行する
   (6) Redraw があれば Host::view と Host::shell で求めて描く (1フレームに1回)
        │ Host::handle / view / shell         ▲ Vec<Effect> (フロントエンド向けだけ)
        ▼                                     │ Waker::notify (結果が届いた)
[evo-app (Host の実装)]  ループを持たない
   (2) 結果の待ち行列を先に Core へ入れる
   (3) 入力を届いた順に Core::handle(event, &env) へ入れる
   (4) 効果を分ける: サービス向け → ジョブを起動 / フロントエンド向け → まとめて返す
        │ Core::handle / view / shell        ▲ ジョブの結果、シェルの通知
        │ (Env を毎回渡す)                   │ (どれも元にした版番号つき)
        │                       結果の待ち行列 ◀── ジョブのスレッド (読み込み、保存、検索 …)
        │                                      ◀── スワップ用のスレッド
        │                                      ◀── シェルの通知の源 (LSP、監視、Git、途中経過)
        ▼
[evo-core (Core)]  I/O とスレッドを持たない
   Workspace: Document (本文、undo、保存の状態、版番号) × n
              View (選択、スクロールの基準、sticky column) × n
              フォーカス、コマンドの登録簿、キーマップ、設定
```

### 3.2 1回のループ

| 順 | 処理 | 行うところ | 根拠 |
|---|---|---|---|
| 1 | 入力 (キー、貼り付け、IME、マウス、大きさの変更) か、evo-app からの `Waker::notify` を待つ。来たら、その時点でたまっている入力をすべて取り出す | フロントエンド | ADR-0035 |
| 2 | 取り出した入力の列を `Host::handle` に1回で渡す。起こされただけで入力がなければ空の列を渡す | フロントエンド | ADR-0035 |
| 3 | 結果の待ち行列 (ジョブの結果、シェルの通知) を先に Core へ入れ、次に入力を届いた順に Core へ入れる。呼ぶたびに `Env` (計測と現在時刻) を組み立てて渡す | evo-app | ADR-0028、ADR-0035、ADR-0040 |
| 4 | Core が返した効果を分ける。サービス向け (ジョブ、取り消し、タイマー) は evo-app が実行し、フロントエンド向けだけを返す。`Redraw` は1つにまとめる | evo-app | ADR-0035 |
| 5 | クリップボード、Notice (利用者への表示)、終了を実行する。クリップボードの読み出しの結果は `Paste` の入力として次のループで戻す | フロントエンド | 05 §6 |
| 6 | `Redraw` があれば、見えている範囲の表示モデルを `Host::view` で、シェルを `Host::shell` で求めて描く。再描画は1フレームに1回まで。TUI は差分だけを、同期出力で1回に書き出す | フロントエンド | ADR-0035、ADR-0040 |

- TUI は自前のループで上の順に回す。端末の入力は evo-platform の `Terminal` の入力スレッドから待ち行列に入る。
- GUI はフレームワークのイベントループの中で同じことを行う。`Waker` は GPUI の仕組みでループに処理を投げる。
- 16ms の内訳の目安 (案): コア 4ms、折り返し 3ms、差分と書き出し 5ms (ADR-0040)。

### 3.3 ジョブと版番号

| 項目 | 内容 | 根拠 |
|---|---|---|
| 版番号 | 文書は単調に増える版番号を持つ。編集のたびに増え、undo と redo でも増える (元の番号には戻らない)。保存の状態は undo の履歴の位置で別に持つ (04 §3) | ADR-0035 |
| 本文の写し | ジョブには、その時点の本文の不変な写し (ropey の O(1) の複製。木を共有する) と版番号を渡す。全文のコピーは作らない | ADR-0035、ADR-0039 |
| 結果 | 結果には元にした版番号を付ける | ADR-0035 |
| 古い結果 | 結果の版番号が今の版番号より古ければ、Core はその間の変更セットで位置を写すか、結果を捨てる。位置だけを持つ結果 (検索の一致、構文の区間、診断) は写す。本文を変える結果 (変更セット) は版番号が一致したときだけ当て、違えば捨てて作り直す (提案) | ADR-0035 |
| すべて置換 | 変更セットは検索のジョブで作る。Core はそれを1回のトランザクションとして当てるだけにする | ADR-0035、04 §7 |
| 取り消し | ジョブには番号を付け、Core は不要になったジョブを取り消せる (05 §6) | 05 §6 |
| 結果の戻り方 | 結果はチャネルで evo-app の結果の待ち行列に入り、`Waker` でフロントエンドのループを起こす。Core に入るのは次の `Host::handle` の中 | ADR-0035 |

### 3.4 スワップ

| 項目 | 内容 | 根拠 |
|---|---|---|
| 時機 | 編集が止まってから一定時間たったら、Core がスワップのジョブを出す。時間の経過はタイマーの効果で evo-app に頼み、起こされたときの `Env` の時刻で判定する | ADR-0030、NFR-105 |
| 書く処理 | evo-app はスワップ用のスレッドを1本持ち、本文の写しを渡して書かせる。前回書いた版番号から変わっていなければ書かない。スワップを消す処理も同じスレッドに頼み、書き込みと順番をそろえる (書いている最中に消さない、消した後に古い版を書かない)。消すのは、保存した版がスワップの版と同じか新しいときだけ | ADR-0030、ADR-0044 |
| 名前と複数のプロセス | スワップの名前に、プロセスごとの識別子 (プロセス番号と作成時刻) を入れる。生きているプロセスのスワップは、起動時の復元の候補から外す。同じファイルを二つのプロセスで開いたら、後から開いた側は読み取り専用にする (04 §6)。名前のない文書は乱数の名前にする | ADR-0044 |
| 暗号化と書けないとき | 元のファイルが EFS のときは、スワップも EFS で暗号化したファイルとして作る (DPAPI ではない)。書けないときは状態表示で知らせる | ADR-0044 |
| 異常時 | panic やコンソールを閉じたときは、すでにスワップ用のスレッドに渡した写しを書き終えるだけにする。Core の壊れかけの状態は読まない | ADR-0030 |
| 大きなファイル | NFR-205 の上限を超えたら書く間隔を延ばす | ADR-0030、ADR-0033 |

### 3.5 シェルの通知 (頼んでいない外部の変化)

LSP の診断、ファイルの監視、Git の状態の変化、ジョブの途中経過は、Core が頼んだ結果ではなく、外から届くイベントとして Core に渡す (ADR-0040)。届く経路はジョブの結果と同じ (evo-app の結果の待ち行列 → `Waker::notify` → 次の `Host::handle`)。利用者への表示 (Notice)、Core を起こす合図 (`Waker` の notify)、このシェルの通知は別のものとして使い分ける (ADR-0045)。文書の位置を含む通知には元にした版番号を付け、§3.3 と同じ規則で写すか捨てる。v0.1 で使うのはジョブの途中経過 (読み込み、検索) だけ。

### 3.6 入力から表示まで (例: 1文字の入力)

1. 端末からキーが届く。evo-tui はそれを `Event::Key` にして待ち行列に入れる。
2. ループが待ち行列を空にし、`Host::handle(events)` を呼ぶ。
3. evo-app は `Env` を作って `Core::handle` を呼ぶ。Core はフォーカスのあるビューにキーマップを当て、文書を編集し、版番号を上げる。サービス向けの効果 (スワップのタイマーの設定し直し、見えている範囲の検索の更新など) と `Redraw` を返す。
4. evo-app はタイマーを設定し、`Redraw` をフロントエンドに返す。
5. evo-tui は `Host::view` で見えている行の表示モデルを求め、evo-layout で表示行に分け、前のフレームとの差分だけを端末に書く。

## 4. 依存の規則

**確定** (ADR-0035)。クレート間で許す依存の向きを、CI (09 §4。xtask で `cargo metadata` を読む) で検査する。まだ切り出していないクレートへの依存は、そのクレートを切り出した時点から適用する (それまでは §1.2 の置き場所のモジュール間で同じ向きを守る)。

### 4.1 層

依存は下の層へだけ向ける。同じ層のクレートの間には依存を作らない (必要になったらこの表を直す)。

| 層 | クレート | 依存してよい evo-* | 主な外部のクレート | 依存してはいけないもの |
|---|---|---|---|---|
| 0 | evo-text | なし | ropey、unicode-segmentation | ほかの evo-* すべて |
| 0 | evo-ui | なし | なし (serde は任意) | ほかの evo-* すべて、画面と OS のクレート |
| 0 | evo-platform | なし | windows-sys、crossterm、keyring-core (Linux)、security-framework (macOS)、notify、sys-locale、xxhash-rust | ほかの evo-* すべて (特に evo-core) |
| 1 | evo-layout | evo-text | unicode-segmentation、unicode-width | evo-core、OS と画面のクレート |
| 1 | evo-diff | evo-text | imara-diff | evo-core、I/O |
| 1 | evo-encoding | evo-text | encoding_rs、chardetng | evo-core、I/O |
| 1 | evo-i18n | evo-ui | fluent-bundle、unic-langid | evo-core、OS のクレート (言語の既定値は evo-platform の `Locale` から受け取る) |
| 1 | evo-theme | evo-ui | なし | evo-core、OS と画面のクレート |
| 2 | evo-front | evo-ui、evo-i18n | unicode-segmentation | evo-core、evo-platform、evo-app、画面のクレート |
| 2 | evo-core | evo-text、evo-ui、evo-layout、evo-diff、evo-encoding | regex、regex-cursor | evo-platform、層3以上、OS と画面のクレート |
| 3 | evo-workspace、evo-syntax、evo-lsp、evo-vcs | 層0〜2 (evo-platform は trait だけを使う) | tree-sitter、lsp-types、gix、ureq、rustls | evo-app、フロントエンド |
| 4 | evo-app | 層0〜3 のすべて | serde、toml、toml_edit (設定の読み書き。toml_edit は移行でコメントを残すときだけ)、lexopt (引数。v0.7.0 から)、log | evo-tui、evo-gui、画面のフレームワーク |
| 5 | evo-api | evo-app、および再公開する evo-ui、evo-text、evo-diff、evo-vcs、evo-platform、evo-layout、evo-i18n、evo-theme、evo-front。再公開だけで、実装は持たない | — | evo-core の内部、evo-tui、evo-gui |
| 6 | evo-ai、evo-automation (候補) | evo-api だけ | — | evo-api 以外のすべての evo-*、画面と OS のクレート |
| 7 | evo-tui | evo-ui、evo-layout、evo-platform、evo-i18n、evo-theme、evo-front | なし (crossterm と windows-sys は evo-platform 経由だけ) | evo-core、evo-app、層3 |
| 7 | evo-gui (有償版) | evo-api が再公開するフロントエンド用のクレート (evo-ui、evo-layout、evo-platform、evo-i18n、evo-theme、evo-front) だけ。evo-app の拡張点は使わない | gpui | evo-core、evo-app、層3 |
| 7 | evo-pro-* (有償版) | evo-api だけ (§5) | — | evo-tui、evo-gui、evo-core の内部 |
| 8 | bins/evoeditor | evo-app、evo-tui、evo-platform | log | evo-gui |
| 8 | bins/evoeditor-pro | evo-api (組み立て用の部分も使う。ADR-0115。提案)、evo-gui、evo-pro-*、evo-ai、evo-automation | — | evo-api 以外の公開側のクレート |
| 試験 | evo-testkit | 層0〜4 | proptest、insta | evo-tui、evo-gui。通常の依存 (`[dependencies]`) として使わず、`[dev-dependencies]` だけで使う |

### 4.2 要点

- evo-tui と evo-gui は `Host` (evo-ui) と evo-layout、evo-i18n、evo-theme、evo-front、evo-platform だけを使い、evo-core と evo-app に依存しない。evo-app は evo-tui に依存しない。両者は bins でだけ出会う (ADR-0035)。
- evo-platform は evo-core に依存しない。evo-tui が evo-platform に依存するので、ここに依存があると evo-tui が間接に evo-core に依存してしまう。
- evo-core は evo-platform に依存しない。時刻と計測は `Env` で受け取り (ADR-0028)、I/O はサービス向けの効果として evo-app に頼む。
- evo-i18n をフロントエンドの依存に入れているのは、翻訳をフロントエンドが行うため (ADR-0012、05 §6)。evo-i18n は evo-core に依存しないので、ADR-0035 の「evo-core と evo-app に依存しない」は守られる。
- evo-testkit は最初は Core を直接動かし、サービス向けの効果を偽の evo-platform の実装で同期に実行する (ジョブの結果が届く順序を試験で決められる)。evo-app は M1 から独立したクレートなので、`Host` を通す試験も早い時期から置ける (ADR-0045)。

### 4.3 循環がないことの確認

- 層0のクレートは evo-* に依存せず、ほかの矢印はすべて番号の小さい層へ向き、同じ層の間に矢印がない。よって通常の依存には循環がない。
- 例外は試験だけで、evo-core の `tests/` が evo-testkit を使うと `evo-core → (dev) evo-testkit → evo-core` になる。Cargo は `[dev-dependencies]` のこの形を許す。ただし evo-core のクレート内の単体試験 (`#[cfg(test)]`) では evo-testkit を使わない (evo-core が2つの別の型として見えるため)。xtask の検査は `[dependencies]` だけを対象にし、`[dev-dependencies]` は「evo-testkit 以外の上の層を使わない」ことだけを確かめる。

## 5. 無償版と有償版の境界

| 項目 | 内容 | 状態 |
|---|---|---|
| 依存の形 | evoeditor-pro は公開側のクレートを git のタグ (`vX.Y.Z`) で版を固定して使う。公開側のクレートの版は一括でそろえる (ADR-0002、ADR-0037) | 確定 |
| 使ってよい公開 API | 窓口のクレート evo-api から再公開したものに限る (v0.7.0 の中身は ADR-0116。拡張点などは後で足す)。中身は evo-ui の境界型、evo-app の拡張点、evo-text の変更セット、evo-diff、evo-vcs、evo-platform の trait、evo-layout、evo-i18n、evo-theme、evo-front など。有償版、evo-ai、evo-automation は evo-api だけに依存する。有償版の GUI (evo-gui) は、そのうちフロントエンド用のもの (evo-ui、evo-layout、evo-platform、evo-i18n、evo-theme、evo-front) だけを使う。それ以外の公開の項目は使わない (ADR-0040、ADR-0045) | 確定 |
| 拡張点 | 有償版の機能は evo-app の拡張点 (コマンド、ビュー、ジョブ、シェルの区画、外部からの入力の元、装飾の提供者の trait) に、bins/evoeditor-pro で登録する。外部からの入力の元は、入力 (コマンド) を Core に渡し、結果 (コマンドの結果、問い合わせの結果) を受け取り、`Waker` の notify で Core を起こす。装飾の提供者は、名前つきの装飾、仮想の文字、行の間のブロックを渡す。拡張は、意味の問い合わせ (05 §3.2.1) を呼べる (ADR-0040、ADR-0045) | 確定 |
| コマンドの登録簿 | 登録簿は Core に一つだけ置く。拡張は、登録簿に名前と引数のスキーマを登録するだけにし、拡張が登録した ID の実行は evo-app に任せる。コマンドは出どころと呼び出し元 (キー、パレット、外部、拡張) を持ち、外部から変更セットを適用する `edit.apply` の ID と型は v0.1 で予約する (ADR-0045、05 §3.1) | 確定 |
| 画面の表し方 | 有償版の画面は、公開側の汎用の要素 (名前つきの装飾、パネル、浮かぶ要素、行の間のブロック) だけで表す。有償版の概念 (マージ、PR など) を公開側の型に入れない (ADR-0040、05 §5、§7) | 確定 |
| 名前空間 | 有償版のコマンド ID と設定のキーは `pro.*`。無償版は `pro.*` の設定のキーを警告しない (ADR-0040) | 確定 |
| `pro.*` の設定の値 | evo-app は中身を解釈せず、ユーザーの設定の値だけを呼び出し側へ渡す。無償版は使わない。フォルダの設定の値は渡さない (v0.6.27。ADR-0109、06 §6.4) | 提案 |
| 製品の情報 | 名前、版、更新の確認先と公開鍵、GitHub のサインインに使う名前は、実行ファイルが evo-app に渡す。公開側のクレートには書かない (v0.6.27。ADR-0109) | 確定 |
| 境界の互換 | 契約の版番号 `CONTRACT_VERSION` は major と minor に分け、互換を壊す変更で major、追加で minor を上げる (ADR-0037)。守る対象はフロントエンド向けの境界型だけ (ADR-0035) | 確定 |
| 互換の検査 | 境界の列挙に `#[non_exhaustive]` を付ける。公開側の CI (09 §4) で cargo-semver-checks を回し、有償版の夜間ビルドで破壊を検出する (ADR-0040)。対象は、evo-api ではなく再公開する元のクレート (evo-ui、evo-front、evo-theme、evo-i18n) にし、いちばん新しいリリースのタグと比べる。壊す変更は、製品の minor を上げた版でだけ入れる (v0.7.0。ADR-0115、ADR-0116。提案) | 確定 |
| AI と外部からの操作 | 機能は独立したクレート (候補: evo-ai、evo-automation) にし、evo-app の拡張点から組み込む。これらは evo-api だけに依存する (有償版と同じ)。`--headless` のときの繰り返しは bins/evoeditor-pro に置き、待ち受けの trait は evo-platform、コマンドの引数の値の型は evo-ui に置く (ADR-0045)。どれも有償版だけに入れ、無償版の実行ファイルには組み込まない (ADR-0102)。クレートは evoeditor-pro のリポジトリだけに置く | 確定 |
| 設定の置き場所 | 有償版は実行ファイルの隣の `evoeditor-pro-config\` を使う。インストール版の形は、無償版の形 (ADR-0110) をもとに、有償版を出すときに決める (ADR-0038) | 確定 |
| ライセンスキー | 有償版の実行ファイルだけで確認する。オフラインで検証できる形 | 提案 |

## 6. 主な依存クレート

ライセンスはすべて crates.io の登録情報で確認した (2026-12-13〜15。v0.1 の依存の版は 2026-12-15 に確認し、07 §3.4 に置く)。方針は ADR-0007。

| 領域 | クレート | ライセンス | 置き場所 |
|---|---|---|---|
| ロープ | ropey 1.6 | MIT | evo-text |
| 文字コード | encoding_rs、chardetng | MIT/Apache 系 | evo-encoding |
| 正規表現 | regex、regex-cursor | MIT OR Apache-2.0 | evo-core |
| diff | imara-diff 0.2 | Apache-2.0 | evo-diff |
| 構文解析 | tree-sitter 0.27 と各言語の文法 (04 §9.1) | MIT | evo-syntax |
| LSP | lsp-types と自前の JSON-RPC | MIT | evo-lsp |
| Git | gix (v0.4 まで)。v0.5 から PC の git を子プロセスで呼ぶ (ADR-0069) | MIT OR Apache-2.0 | evo-vcs |
| HTTP と TLS | ureq、rustls (ring)、rustls-platform-verifier (v0.5。ADR-0071) | MIT/Apache 系 (ring は Apache-2.0 AND ISC)。webpki-roots は入れない | evo-platform |
| Win32 API | windows-sys | MIT OR Apache-2.0 | evo-platform |
| 資格情報 | keyring-core、zbus-secret-service-keyring-store (Linux。Windows は windows-sys)、security-framework (macOS) | MIT OR Apache-2.0 | evo-platform |
| ファイル監視 | notify | CC0-1.0 | evo-platform |
| クリップボード (Linux、macOS) | arboard | MIT OR Apache-2.0 | evo-platform |
| 多言語 | fluent-bundle、unic-langid (evo-i18n)、sys-locale (evo-platform の Locale) | Apache-2.0 OR MIT | evo-i18n、evo-platform |
| コマンドラインの引数 | lexopt | MIT | evo-app (v0.6.31 までは bins) |
| ログ | log (出力は自前のファイル出力。`--log` のときだけ) | MIT OR Apache-2.0 | evo-app、bins |
| 設定 | toml、toml_edit (移行でコメントを残すときだけ)、serde | MIT OR Apache-2.0 | evo-app |
| 文字の区切りと幅 | unicode-segmentation、unicode-width | MIT OR Apache-2.0 | evo-text、evo-layout |
| 端末 | crossterm | MIT | evo-platform (Terminal trait の実装) |
| GUI (有償版) | gpui 0.3 (crates.io 版) | Apache-2.0 | evo-gui |
| ハッシュ | xxhash-rust (xxh3) | BSL-1.0 | evo-platform |
| メモリの割り当て器 | 標準のもの (`System`)。mimalloc などは計測で必要と分かったときだけ (ADR-0039) | — | bins |
| ベンチマーク | divan | MIT OR Apache-2.0 | 開発用 |
| 試験 | proptest、insta、cargo-fuzz | MIT OR Apache-2.0 (insta は Apache-2.0) | 開発用 (09 §7) |
| API の互換の検査 | cargo-semver-checks | Apache-2.0 OR MIT | 開発用 (公開側の CI。ADR-0040) |

## 7. 試作で確かめること

1. evo-text、evo-ui、evo-core の最小版と、ヘッドレスのフロントエンドを作る。
2. TUI と GUI の試作を同時に作り、同じ表示モデルを `Host` 越しに両方で描く (GUI は捨てる前提でよい。公開側のワークスペースの外に置く。ADR-0045)。
3. 境界で足りなかった点を直してから、境界型を安定させる。
4. GPUI の安定性、Windows の IME、アクセシビリティを確かめる (OQ-05)。2 の GUI と 4 は v0.1 の後、有償版を始める前に行う (ADR-0048)。2026-12-31 に終え、GPUI に決めた (ADR-0115)。
5. §3 のループで、たまった入力をまとめて処理したときに NFR-202 (16ms) に収まるかを測る (ADR-0026、ADR-0040)。

## 8. 未決事項

| 番号 | 件名 |
|---|---|
| ~~OQ-05~~ | GPUI の安定性、Windows の IME、アクセシビリティを試作で確かめる (§7) → ADR-0115 で GPUI に確定 |
| ~~OQ-21~~ | AI 連携と外部からの操作の分け方 → ADR-0102 で確定 (すべて有償版だけ。§5) |
| ~~OQ-18~~ | rustls のルート証明書 → ADR-0071 で OS の証明書ストア (rustls-platform-verifier) に決めた |
