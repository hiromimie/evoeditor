# セキュリティの方針

[English](SECURITY.md) | 日本語

## 対象の版

最新のリリースだけを対象にします。修正は新しい patch の版 (v0.1.1 など) で出します。

## 脆弱性の報告

脆弱性は、公開の issue に書かず、GitHub の [private vulnerability reporting](https://github.com/hiromimie/evoeditor/security/advisories/new) で知らせてください。

報告には、次を含めてください。報告は英語でも日本語でも書けます。

- 影響を受ける版と環境 (Windows の版、端末)
- 再現の手順 (再現用のファイルがあれば、その作り方)
- 想定される影響

受け取ったことを、なるべく早く返信します。修正を出すまでは、内容を公開しないでください。

## このエディタが特に気を付けていること

- 開いたファイルの内容 (制御文字、双方向テキストの制御文字など) で、端末の表示やクリップボードを書き換えられないこと。
- 保存の途中の失敗で、元のファイルを失わないこと。
- 既定では、ネットワークに通信しないこと。

## 配布物の確かめ方

リリースには、配布物の SHA-256 の一覧 `SHA256SUMS` と、その minisign の署名 `SHA256SUMS.minisig` を付けます (v0.5.0 から)。エディタの更新 (`--update` や「更新」のコマンド) は、この署名を次の公開鍵で確かめてから入れ替えます。

```
untrusted comment: minisign public key 467FBD94B197EF9B
RWSb75exlL1/RgN9JB8RW3WkLsa/DKC3f7o4O5m8Ij8ygdsqttbSfBiw
```

手で確かめるときは、次のようにします。

```
minisign -Vm SHA256SUMS -P RWSb75exlL1/RgN9JB8RW3WkLsa/DKC3f7o4O5m8Ij8ygdsqttbSfBiw
```
