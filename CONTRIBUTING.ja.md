# 寄稿の手引き

[English](CONTRIBUTING.md) | 日本語

evoeditor への関心をありがとうございます。不具合の報告、提案、プルリクエストを歓迎します。

## 始める前に

- 仕様と設計の記録は [docs/](docs/README.md) にあります。このプロジェクトは仕様を先に決めてからコードを書きます。仕様と違う動きにしたいときは、まず issue で相談してください。
- 脆弱性は issue に書かず、[SECURITY.ja.md](SECURITY.ja.md) の方法で知らせてください。
- issue とプルリクエストは、英語でも日本語でも書けます。

## プルリクエスト

- `main` から `feat/…` か `fix/…` のブランチを切り、プルリクエストを送ってください。
- `cargo fmt --all`、`cargo clippy --workspace --all-targets -- -D warnings`、`cargo test --workspace` を通してください。
- 不具合を直すときは、それを再現する試験を先に足してください。
- コミットの件名は `feat: …`、`fix: …`、`docs: …` の形で、何をしたかを書いてください。
- `docs/` の文書を変えるときは、`docs/en/` の英語の訳も同じプルリクエストで直してください (ADR-0073)。どちらかの言語で書けないときは、プルリクエストにそう書いてください。こちらで補います。

## ライセンスと DCO

- 寄稿は、このプロジェクトと同じ MIT OR Apache-2.0 で提供されたものとします。
- すべてのコミットに、[Developer Certificate of Origin](https://developercertificate.org/) に同意したことを示す `Signed-off-by:` の行を付けてください (`git commit -s`)。CLA はありません。
- GPL、LGPL、AGPL などのコードを写さないでください。依存を足すときは、寛容なライセンス (docs/07-licensing.md の許可リスト) のものに限ります。

## AI の支援

AI の支援を使って書いたコードも受け付けます。ただし、寄稿者が内容を理解して確かめ、DCO の責任を負ってください。AI の支援を受けたコミットには、`Assisted-by: <ツールの名前>` などの行を付けてください。
