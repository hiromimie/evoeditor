# 07. ライセンス、依存、名前、AI 生成コード

[English](en/07-licensing.md) | 日本語

公開側は MIT OR Apache-2.0 (ADR-0003)、有償版は独自の EULA とし、依存は寛容ライセンスに限る (ADR-0007)。この文書は、それを守るための具体的な規則と検査を定める。法的助言ではなく、販売開始の前に専門家の確認を一度受ける (ADR-0015)。

状態の凡例: **確定** / **提案** / **未着手**。

## 1. 本体のライセンス

| 項目 | 内容 | 状態 |
|---|---|---|
| 公開側 | MIT OR Apache-2.0。リポジトリ直下に LICENSE-MIT と LICENSE-APACHE を置く (ADR-0003、ADR-0021) | 確定 |
| 著作権者の表記 | `Copyright (c) 2026 hiromimie` (ADR-0021) | 確定 |
| クレートの表記 | 各クレートの `Cargo.toml` は `license = "MIT OR Apache-2.0"` (workspace で一括して指定) | 提案 |
| ソースファイルの SPDX ヘッダ | 付けない (リポジトリ直下のファイルと `Cargo.toml` で足りる) | 提案 |
| NOTICE ファイル | 置かない。Apache-2.0 では任意で、置くと再配布者に保持の義務が生じるため | 提案 |
| 有償版 | 独自の EULA。公開側の LICENSE-MIT・LICENSE-APACHE と第三者ライセンスの一覧を、配布物と About 画面に載せる | 確定 |

## 2. 寄稿

| 項目 | 内容 | 状態 |
|---|---|---|
| 受け方 | 公開側だけで受ける。DCO (`Signed-off-by:`) を求め、CLA は使わない (ADR-0004) | 確定 |
| 寄稿のライセンス | inbound = outbound。寄稿は MIT OR Apache-2.0 で提供されたものとする | 確定 |
| 有償版 | 寄稿を受けない | 確定 |
| 受付の開始 | public にした後、CONTRIBUTING.md をそろえてから | 提案 |
| CI | DCO の確認を、寄稿の受付を始めるときに入れる | 提案 |

## 3. 依存のライセンス

### 3.1 許可リスト

cargo-deny の `[licenses] allow` に入れるもの。`OR` で結ばれた表記は、どれか1つが許可リストにあれば通る。

| ライセンス | 公開側 | 有償版 | 備考 |
|---|---|---|---|
| MIT、Apache-2.0、Apache-2.0 WITH LLVM-exception | 許可 | 許可 | |
| BSD-2-Clause、BSD-3-Clause、ISC、Zlib、0BSD | 許可 | 許可 | |
| Unicode-3.0、Unicode-DFS-2016 | 許可 | 許可 | Unicode のデータ |
| BSL-1.0 | 許可 | 許可 | Boost Software License (Business Source License とは別物)。xxhash-rust が使う (§3.4)。`deny.toml` の `allow` に必ず足す (ADR-0046) |
| CC0-1.0 | 許可 | 許可 | notify など |
| OFL-1.1 | 不可 | 許可 | 有償版に同梱するフォントだけ |
| MPL-2.0、CDLA-Permissive-2.0 など | 個別に承認 | 個別に承認 | 承認したら `exceptions` にクレート名つきで足し、理由を 03 に記録する |
| GPL、LGPL、AGPL (すべての版) | 不可 | 不可 | |
| 非 OSS (利用制限つき、Business Source License など) | 不可 | 不可 | |

### 3.2 検査

| 検査 | 公開側 | 有償版 | 状態 |
|---|---|---|---|
| cargo-deny (licenses、bans、sources、advisories) | CI で毎回 (09 §4) | CI で毎回 (09 §4) | 提案 |
| git 依存の禁止 | `unknown-git = "deny"` | 公開側の hiromimie/evoeditor だけを許す | 提案 |
| ライセンス境界の検査 | — | cargo-deny は `publish = false` のクレートを見落とすので、`cargo metadata` で全依存のライセンスを数え、許可リスト外があれば失敗にする | 提案 |
| GPUI の取り込み元 | — | crates.io 版だけを許す。git 依存は CI で失敗にする (ADR-0007) | 確定 |
| 第三者ライセンスの一覧 | cargo-about で THIRD-PARTY-NOTICES を作り、配布物に同梱する | 同じ。加えてフォントなどの同梱物 | 提案 |

- advisories の例外は、直した版をまだ使えないものだけを、理由と一緒に `deny.toml` に書く。使えるようになったら消す。今の例外はない。v0.6.23 で置いた RUSTSEC-2026-0724 (zbus) の例外 (ADR-0105) は、zbus 5 系に直した版 (5.19.2) が出たので消した (2026-12-30)。

### 3.3 同梱物の台帳

tree-sitter の文法、ハイライトのクエリ、テーマ、フォントなど、クレート以外の同梱物は台帳 (`assets/NOTICES.toml`) に1件ずつ記録する: 出所の URL、版、ライセンス、帰属表示の要否。CI で「台帳にないファイルの同梱」と「許可リスト外のライセンス」を検出する。

| 同梱物 | 規則 |
|---|---|
| tree-sitter の文法 | 1つずつライセンスを確かめる (多くは MIT)。同梱する言語を絞る (ADR-0018) |
| ハイライトのクエリ | 許可リストのライセンスのものか自作。MPL-2.0 は個別承認。GPL は禁止 (ADR-0007) |
| フォント | 有償版だけ。OFL-1.1 のもの (Noto Sans JP など) |
| インストーラーの部品 (v0.6.28、ADR-0110) | Inno Setup 7.1.1 のセットアップとアンインストーラーの部分が、配布するインストーラーに入る。Inno Setup License (寛容。商用にも使え、著作権と URL の表示を消さないことが条件。2026-12-30 に license.txt で確認)。表示は、インストーラーの「バージョン情報」に初めから入っているものを残す。本体の実行ファイルには入らない |

- Inno Setup の作者は、年の売り上げが 5,000 米ドルを超える営利の利用者に、商用ライセンスの購入を求めている (必須ではない。寄付も売り上げに数える。2026-12-30 に購入のページで確認)。無償版は今は当たらない見込み。有償版のインストーラーに使うときは、改めて確かめる。

### 3.4 v0.1 の依存

**確定** (ADR-0046)。2026-12-15 に crates.io で確認した。版は v0.1 の製品に入るものと試験のクレート (02 §6 が領域ごとの一覧)。ベンチマークと fuzz のクレート、CI の道具 (divan、cargo-fuzz、libfuzzer-sys、cargo-deny、cargo-about、cargo-semver-checks) は 09 §7 と 02 §6 に従う。ライセンスの `OR` は、どれか1つが許可リスト (§3.1) にあれば通る。

| 用途 | クレート | 版 | ライセンス |
|---|---|---|---|
| ロープ | ropey | 1.6.1 | MIT |
| 文字コード | encoding_rs | 0.8.44 | (Apache-2.0 OR MIT) AND BSD-3-Clause |
| 文字コードの判定 | chardetng | 1.0.0 | Apache-2.0 OR MIT |
| 端末 | crossterm | 0.29.0 | MIT |
| Win32 API | windows-sys | 0.101.0 | MIT OR Apache-2.0 |
| 引数 | lexopt | 0.3.2 | MIT |
| 設定 | toml | 1.2.3 | MIT OR Apache-2.0 |
| 設定 (移行でコメントを残すとき) | toml_edit | 0.25.22 | MIT OR Apache-2.0 |
| 設定の型 | serde | 1.0.230 | MIT OR Apache-2.0 |
| 文字の区切り | unicode-segmentation | 1.14.0 | MIT OR Apache-2.0 |
| 文字の幅 | unicode-width | 0.2.3 | MIT OR Apache-2.0 |
| 検索 | regex | 1.13.2 | MIT OR Apache-2.0 |
| 検索 (ロープ上) | regex-cursor | 0.1.5 | MIT OR Apache-2.0 |
| 多言語 | fluent-bundle | 0.16.0 | Apache-2.0 OR MIT |
| 言語タグ | unic-langid | 0.9.6 | Apache-2.0 OR MIT |
| OS の言語 | sys-locale | 0.3.2 | Apache-2.0 OR MIT |
| ハッシュ | xxhash-rust | 0.8.21 | BSL-1.0 |
| diff | imara-diff | 0.2.0 | Apache-2.0 |
| ファイルの監視 (v0.2。evo-platform の中だけ) | notify | 9.0.1 | CC0-1.0。macOS は `macos_fsevent` の機能を使い、objc2-core-services (Zlib OR Apache-2.0 OR MIT) を引く。依存の inotify は ISC、walkdir は Unlicense/MIT。v0.2 は MSRV が 1.88 だったので 8.2.2 を使い、v0.3 で MSRV を 1.91 にして 9.0 に上げた (ADR-0054)。windows-sys 0.61 を別に引く (cargo-deny は警告だけ) |
| ログ | log | 0.4.35 | MIT OR Apache-2.0 |
| 構文解析 (v0.3。evo-syntax の中だけ) | tree-sitter | 0.27.3 | MIT。Rust 1.90 以上 (2026-12-18 に crates.io で確認) |
| 文法 (v0.3) | tree-sitter-rust 0.24.2、-c 0.24.2、-cpp 0.23.4、-c-sharp 0.25.0、-python 0.25.0、-javascript 0.25.0、-typescript 0.23.2、-json 0.24.8、-toml-ng 0.7.0、-yaml 0.7.2、-md 0.5.4、-html 0.23.2、-css 0.25.0、-xml 0.7.0、-bash 0.25.1、-powershell 0.26.6 | 左の版 | どれも MIT (2026-12-18 に crates.io で確認)。色付けの規則 (highlights.scm) はクレートに入っているものをそのまま使うので、クレートのライセンスとして cargo-about の一覧に載る。クレートの外から写したファイルはないので、台帳 (§3.3) に足すものはない |
| 文法 (v0.6.13、ADR-0093) | tree-sitter-go 0.25.0、-java 0.23.5、-php 0.26.0 | 左の版 | どれも MIT (2026-12-23 に crates.io で確認)。色付けの規則の扱いは上と同じ |
| 構文解析の補助 (v0.3。evo-syntax の中だけ) | streaming-iterator | 0.1.9 | MIT OR Apache-2.0。tree-sitter の検索の結果を回すのに使う |
| 簡易の色付けの字句解析 (v0.4.2。evo-syntax の中だけ) | logos | 0.16.2 | MIT OR Apache-2.0。Rust 1.80 以上。マクロで字句解析のコードを作る (ビルドのときだけ regex-syntax、regex-automata、syn などを使う。どれも MIT OR Apache-2.0、aho-corasick と memchr は Unlicense OR MIT)。2026-12-18 に crates.io で確認 (ADR-0058) |
| クリップボード (v0.3、Linux。evo-platform の中だけ) | arboard | 3.7.0 | MIT OR Apache-2.0。画像の機能は切り、Wayland の data-control を有効にする。X11 と Wayland の通信は Rust だけで書かれた依存 (x11rb、wayland-client) で、musl の静的なビルドで C のライブラリを要らない |
| シグナル (v0.3、Windows 以外。evo-platform の中だけ) | signal-hook | 0.3.18 | MIT OR Apache-2.0。crossterm が使う版と同じ |
| OS の呼び出し (v0.3、Windows 以外。evo-platform の中だけ) | libc | 0.2.192 | MIT OR Apache-2.0。`statfs` に使う。crossterm と signal-hook が使う版と同じ |
| .gitignore の判定とファイルの一覧 (v0.4。evo-workspace の中だけ) | ignore | 0.4.35 | Unlicense OR MIT。glob の絞り込みも ignore の overrides で行う (依存の globset も同じライセンス) |
| ごみ箱 (v0.4、Linux。evo-platform の中だけ) | trash | 5.4.2 | MIT。FreeDesktop の方式だけを使う (`default-features = false`、`features = ["freedesktop"]`)。Windows は windows-sys の `SHFileOperationW` を直接呼ぶ (06 §6.7)。macOS (v0.6.20) は `NSFileManager` の方式を使う |
| Git (v0.4。evo-vcs の中だけ) | gix | 0.91.0 | MIT OR Apache-2.0。Rust 1.95 以上。機能は `sha1`、`status`、`index` だけ (通信と外部のプロセスの機能は入れない。curl と OpenSSL を引かない)。2026-12-18 に crates.io で確認 |
| ローカルの履歴の時刻 (v0.4.8。evo-app の中だけ) | jiff | 1.1.1 | Unlicense OR MIT。gix (gix-date) が使う版と同じで、新しいクレートは増えない。履歴の版の時刻を PC の時間帯で表示するのに使う (ADR-0065) |
| Git (v0.4。evo-vcs の中だけ) | gix-fs | 1.0.0 | MIT OR Apache-2.0。index を書くときの権限の型 (`SharedPermissions`) だけに使う。gix が使う版と同じ |
| クリップボード (v0.6.20、macOS。evo-platform の中だけ) | arboard | 3.7.0 | Linux と同じ。macOS では objc2、objc2-app-kit、objc2-foundation (MIT、または Zlib OR Apache-2.0 OR MIT) を引く |
| キーチェーン (v0.6.20、macOS。evo-platform の中だけ) | security-framework | 3.7.0 | MIT OR Apache-2.0。rustls-platform-verifier が使う版と同じ |
| 名前の書き方をそろえる (v0.6.20、macOS。evo-core と evo-vcs) | unicode-normalization | 0.1.26 | (MIT OR Apache-2.0) AND Unicode-3.0。依存の tinyvec は Zlib OR Apache-2.0 OR MIT |
| 端末の入力の待ち (macOS は v0.6.20、Linux は v0.6.23 から。crossterm から) | filedescriptor | 0.8.3 | MIT。crossterm の `use-dev-tty` が使う (06 §9.2、§9.3) |
| 試験 (開発用) | insta | 1.49.0 | Apache-2.0 |
| 試験 (開発用) | proptest | 1.12.0 | MIT OR Apache-2.0 |
| 試験 (開発用) | vt100 | 0.18.1 | MIT (2026-12-16 に crates.io で確認。ADR-0050) |

v0.5 で足す依存と外す依存 (**確定**。ADR-0068〜ADR-0071。版は実装の時に crates.io で確かめてこの表に書く):

| 用途 | クレート | ライセンス | 備考 |
|---|---|---|---|
| HTTP (evo-platform の中だけ) | ureq 3.6.0 | MIT OR Apache-2.0 | 機能は `rustls-no-provider`、`platform-verifier`、`win-system-proxy` (winreg、MIT)。webpki-roots の機能は使わない。JSON は serde_json で読むので `json` は使わない |
| TLS の暗号 (evo-platform の中だけ) | rustls 0.23 の `ring` | Apache-2.0 OR ISC OR MIT、ring は Apache-2.0 AND ISC | aws-lc-rs は C のビルドが要るので使わない |
| ルート証明書 (evo-platform の中だけ) | rustls-platform-verifier (ureq から) | MIT OR Apache-2.0 | OS の証明書ストア (OQ-18)。wasm 向けだけに入る webpki-root-certs (CDLA) は使わないので、`deny.toml` の `[graph] targets` で配る OS に絞る |
| 資格情報 (evo-platform の中だけ) | Linux は keyring-core 1.1.0、zbus-secret-service-keyring-store 1.0.1 (`rt-async-io-crypto-rust`) | MIT OR Apache-2.0 | Linux の Secret Service に C のライブラリを使わずに話す。Windows の資格情報マネージャーは windows-sys で直接呼ぶ (windows-sys を2つの版で入れないため) |
| LSP の型 (evo-lsp の中だけ) | lsp-types | MIT | |
| JSON (evo-lsp、evo-app、evo-vcs) | serde_json 1.0.157 | MIT OR Apache-2.0 | |
| 更新の確かめ (evo-app の中だけ) | sha2 0.11.3、minisign-verify 0.3.2 | MIT OR Apache-2.0、MIT | |
| 更新の展開 (evo-app の中だけ) | zip 9.10.1 (`deflate-flate2` だけ)、flate2 1.1.11、tar 0.4.47 (既定の機能なし) | MIT、MIT OR Apache-2.0、MIT OR Apache-2.0 | 展開の機能だけを使う。zip と tar は両方の OS で入れる (試験で両方を作るため) |
| 試験 (開発用、evo-app) | minisign 0.11.0 | MIT | 偽のリリースに署名する。製品には入れない |
| 外す | gix、gix-fs | — | Git は PC の git にする (ADR-0069) |

- BSL-1.0 (xxhash-rust) を `deny.toml` の許可リストに足す。足さないと cargo-deny が失敗する。
- Rust は `rust-toolchain.toml` で 1.101 に固定する (v0.6.29 から。ADR-0112。それまでは 1.97)。MSRV は 1.91 以上 (v0.3 から。tree-sitter 0.27 が 1.90、notify 9 が 1.91 を求める。ADR-0054。v0.2 までは 1.88)。v0.4 から 1.95 以上 (gix 0.91 が 1.95 を求める。ADR-0056)。v0.6.30 から 1.101 以上 (標準ライブラリと Cargo の新しい機能を使う。ADR-0113)。
- 版は M0 で `Cargo.lock` に固定し、更新のたびに cargo-deny と cargo-about を通す。
- 依存を上げるときは、公開から7日たった版だけを選ぶ (ADR-0113)。乗っ取られた版をつかむ危険を減らすため。Cargo の `CARGO_REGISTRY_GLOBAL_MIN_PUBLISH_AGE="7 days"` を付けて `cargo update` を動かす。脆弱性の修正は7日を待たない。この設定では、すでに入れた7日未満の版が古い版へ戻ることがあるので、更新の後に `Cargo.lock` の差分を見て、下がったものは `cargo update --precise` で元へ戻す。

## 4. 他のプロジェクトのコード

- 許可リスト (§3.1) のライセンスのコードは流用してよい。写したファイルの先頭に出所と変更した旨を書き、THIRD-PARTY-NOTICES に載せる。
- GPL、LGPL、AGPL のコードは写さない。書き写しや逐語的な書き直しも避ける。
- 旧リポジトリのコードは、著作者が同じなので移植してよい (ADR-0001)。
- 個別のプロジェクトの名前と扱いは、リポジトリに書かない。

## 5. 名前とロゴ (TRADEMARKS.md)

商標出願はせず、使用規則だけを公開する (ADR-0008)。public にする前に、次の内容で TRADEMARKS.md を置く。

1. 「evoeditor」「evoeditor-pro」「evoeditor Pro」の名前と、ロゴは、コードのライセンス (MIT、Apache-2.0) では使用を許諾しません。使ってよい範囲は以下のとおりです。
2. 改変していない evoeditor を再配布するときは、名前をそのまま使ってかまいません。
3. 改変した版や fork を配布するときは、別の名前を使ってください。「based on evoeditor」のように元を示す説明は歓迎します。
4. 「evoeditor Pro」「evoeditor-pro」は作者だけが使います。

実行ファイルのアイコン (`bins/evoeditor/evoeditor.ico`) と、README のアイコン (`.github/icon.svg`) も、このロゴに当たる (ADR-0107、ADR-0108)。

登録商標がないので、この規則は主にお願いとして働く。必要になったら出願を検討する。

## 6. AI 生成コード

ADR-0015 の運用を定める。

| 項目 | 規則 | 状態 |
|---|---|---|
| 規約の確認 | 使う AI ツールのプランで、出力の権利が利用者にあり商用利用できることを確かめ、その時点の規約を保存する。プランや規約が変わったら確かめ直す | 確定 |
| コミットの記録 | 寄稿者は、AI の支援を受けたコミットに `Assisted-by:` などの行を付ける (ADR-0015)。作者のコミットは、AI ツールが付ける行 (`Co-Authored-By:` など) を消さずに残す | 寄稿者: 確定、作者: 提案 |
| 人の関与の記録 | 仕様書、設計、レビューと修正を記録に残す (このリポジトリの docs/ と PR) | 確定 |
| 他人のコードの混入 | GPL のコードを AI への指示に貼らない。有償版のリリース前に、類似コードの検査 (ScanCode など) を通す | 確定 |
| 寄稿者 | CONTRIBUTING.md に「AI の支援を使ってよいが、寄稿者が内容を理解して確認し、DCO の責任を負う」と書く | 確定 |
| 有償版の保護 | 著作権に頼らず、ソースの非公開、EULA、ライセンスキーで守る | 確定 |

## 7. public にする前のチェック

ADR-0017 の「public にする前に」の具体。2026-12-17 にすべて確かめ、v0.1.0 の公開と同時にリポジトリを public にした。

- [x] 履歴に秘密情報 (トークン、鍵) が入っていないか、gitleaks などで全履歴を検査する (2026-12-17、gitleaks 8.30.1 で全履歴と作業フォルダ。見つかったものなし)
- [x] 履歴の作者名とメールアドレスが、公開してよいものだけか (今のまま公開する。ADR-0051)
- [x] LICENSE-MIT、LICENSE-APACHE、README、CONTRIBUTING.md、TRADEMARKS.md、SECURITY.md がそろっている
- [x] cargo-deny と THIRD-PARTY-NOTICES の生成が CI で通る
- [x] docs/ に、公開しない有償版の詳細 (実装、価格、販売の手順) が入っていない。有償版の機能の一覧と、境界・拡張点は書いてよい

## 8. 未決事項

| 番号 | 件名 |
|---|---|
| ~~OQ-17~~ | 脆弱性の報告窓口 → ADR-0051 で確定 (GitHub の private vulnerability reporting) |
| ~~OQ-18~~ | rustls のルート証明書 → ADR-0071 で OS の証明書ストア (rustls-platform-verifier) に決めた (webpki-roots は入れない) |
