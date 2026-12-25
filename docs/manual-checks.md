# 手での確認の一覧

[English](en/manual-checks.md) | 日本語

v0.1 を出す前に、実機で一通り確かめる一覧 (09 §6)。結果の作業記録はリポジトリに入れない (ADR-0042)。確かめた日と環境は、v0.1 のリリースノートの下書きに書く。

環境は Windows 11 と Windows Terminal を基本にし、Windows 10 は「動けばよい」(ADR-0024) として同じ項目を流す。配布の zip (ポータブル版) を展開して確かめる。

**自動にした項目** (ADR-0050): 「自動:」と書いた項目は、実行ファイルを疑似コンソール (ConPTY) の上で動かす試験 `bins/evoeditor/tests/terminal.rs` で毎回確かめている (Windows の CI と `cargo test -p evoeditor --test terminal`)。括弧の中は試験の名前。Windows Terminal も内側では ConPTY を通すので、アプリに届く入力は実機に近い。ただし Windows Terminal そのものの描画と、人が見て判断することは確かめていないので、リリースの前に一度は実機で通して見る。

**手で確かめる項目**: 「手:」と書いた項目は、人が画面を見て判断するか、本物の環境 (媒体、ネットワーク、ほかのソフト) が要るので、自動にしていない。理由を添えている。

## 1. 端末と入力 (M1、ADR-0034)

- [x] 自動: 起動すると代替画面に切り替わり、終了すると元の画面と端末のモードに戻る (`alternate_screen_and_restore`)。
- [ ] 手: 従来のコンソール (conhost) で起動すると、警告が出る (ADR-0025)。理由: 本物の conhost のウィンドウが要る。疑似コンソールの上では警告を出さないことだけは、起動のたびの試験で確かめている。
- [x] 自動: IME で確定した文字 (キーを持たない文字の列、絵文字のサロゲートの組を含む) が入り、保存される (`ime_committed_text_and_no_preedit_left`)。
- [ ] 手: Microsoft IME と Google 日本語入力で変換して確定する。未確定の文字列が本文に残らず、変換の窓がカーソルの位置に出る。理由: IME の未確定の表示と変換の窓は Windows Terminal が描くもので、アプリの外にある。
- [x] 自動: 貼り付け (bracketed paste) が1回の `Paste` で届き、undo 1回で戻る。CRLF が文書の改行にそろう (`bracketed_paste_is_one_undo_and_crlf_aligns`)。2 MB の貼り付けでも固まらずに保存できる (`large_paste_does_not_hang`)。
- [ ] 手: Ctrl+Shift+V と右クリックで貼り付ける。数 MB のときに Windows Terminal が出す確認の窓。理由: どのキーで貼り付けるかと確認の窓は Windows Terminal の設定と動き。
- [x] 自動: Ctrl+V で OS のクリップボードの内容が入り、Ctrl+C、Ctrl+X で OS のクリップボードに CRLF で入る (`os_clipboard_paste_copy_cut`。クリップボードを使えない CI では飛ばす)。
- [x] 自動: Alt キーだけを押して離すとメニューが開き、F10 でも開く。Alt と組で押したときは開かない (`alt_alone_and_f10_open_menu`)。
- [x] 自動: Ctrl+H と Backspace が区別される。Ctrl+Shift+S で「名前を付けて保存」が開く (`ctrl_h_and_backspace_differ_and_save_as_opens`)。
- [x] 自動: マウスのクリックでカーソルが動き、ドラッグで選択でき、ホイールでスクロールする (`mouse_click_drag_and_wheel`)。
- [ ] 手: Windows Terminal で、Alt を押しながら引くと矩形選択になる (v0.6.14)。理由: Alt を付けたマウスの操作を端末が先に使うかどうかは、本物の端末でしか分からない。
- [x] 自動: 標準入力が管のとき (`type a.txt | evoeditor -`) も中身が開き、キーの入力が端末から届く (`piped_stdin_is_opened_and_keys_still_work`)。
- [ ] 手: Windows Terminal の `cmd` で `git log | evoeditor -` を動かし、キーの入力、IME、マウスが普段どおり効く (v0.6.16)。理由: 標準入力が管のときの本物の端末の動きは、疑似コンソールの試験だけでは決められない。
- [ ] 手: タスクで `cargo build` を動かし、コンソールの窓が開かない。途中で止めると、タスクマネージャーに `cargo` と `rustc` が残らない (v0.6.16)。理由: 窓が出るかどうかは画面を見て判断する。
- [ ] 手: 埋める所の下線が、Windows Terminal で見える (v0.6.17)。理由: 下線の見え方は、フォントと端末の描き方による。
- [x] 自動: 端末の大きさを変えると、描き直されて崩れない (`resize_redraws`)。
- [ ] 手: Windows Terminal のウィンドウの端をつかんで大きさを変え続けても、ちらつかず崩れない。理由: 速く続けて変えたときの見え方は、人が見て判断する。
- [x] 自動: ほかのウィンドウから戻ったとき (フォーカス)、外部での変更が見つかり、読み直せる (`focus_detects_external_change`)。
- [x] 自動: 描画が同期出力 (DEC 2026) で囲まれている (`frames_use_synchronized_output`)。
- [ ] 手: 描画のちらつきがない。理由: ちらつきは見た目で判断する。

## 2. 表示 (ADR-0031)

- [x] 自動: ESC や双方向テキストの制御文字を含むファイルを開いても、クリップボードやタイトルを書き換える列が端末に出ず、制御文字は記号で見え、画面が消されない (`control_characters_are_shown_as_symbols`)。
- [ ] 手: 同じファイルを Windows Terminal で開き、タブの題名とクリップボードが変わらないことを見る。理由: Windows Terminal の側で何が起きるかは、本物の端末でしか見えない。
- [x] 自動: 幅の広い文字、絵文字、結合文字の行で、カーソルの位置と状態表示の列がずれない (`cursor_stays_aligned_on_wide_and_combining`)。
- [ ] 手: `display.ambiguous_width = "wide"` で、曖昧幅の文字 (○、※ など) が2列で描かれる。理由: 曖昧幅の文字の幅は端末のフォントと設定で決まり、疑似コンソールは1列として扱う。アプリの側の幅の計算は、evo-text の単体試験で確かめている。
- [ ] 手: 折りたたみの印 (`▸`、`▾`) と、隠した行の数の `⋯` が、今のフォントで欠けず、桁もずれない (v0.6.14)。理由: 記号の形と幅は端末のフォントで決まる。
- [ ] 手: ①、※、「ﾃﾞ」の後ろの文字が、重ならず、桁もずれずに描かれる (v0.6.15)。理由: 字形の幅と端末の数え方は、フォントと端末で決まる。
- [ ] 手: CSV の表の表示で、縦の線 `│` と列がずれずに描かれる (v0.6.15)。`display.ambiguous_width` を端末のフォントに合わせて確かめる。理由: 線の文字の幅は端末のフォントと設定で決まる。

## 3. ファイルの置き場所 (06 §8、09 §6)

- [x] 自動: NTFS で保存、名前を付けて保存、読み取り専用のファイル (`ntfs_save_save_as_and_readonly`)。外部での変更の検出 (`focus_detects_external_change`)。
- [ ] 手: FAT32 / exFAT (USB メモリ) で保存できる。時刻の粗さで誤って変更ありと出ない。理由: その形式の媒体が要る。
- [ ] 手: ネットワークドライブで保存できる。ハッシュで変更を確かめる。理由: SMB の共有が要る。
- [ ] 手: WSL のパス (`\\wsl$\...`) を開いて保存できる。理由: WSL が要る。
- [ ] 手: OneDrive のフォルダ (クラウドだけのファイル) を開くとダウンロードされ、保存できる。理由: OneDrive のサインインが要る。
- [x] 自動: ハードリンクのファイルは直接書く手順で保存され、もう一方のリンクにも変更が見える (`hard_link_is_written_in_place`)。
- [x] 自動: 長いパス (260 文字を超える) で開いて保存できる (`long_path_open_and_save`)。
- [ ] 手: ウイルス対策ソフトが動いている環境で、保存の再試行が効く。理由: ほかのソフトがファイルを開いている状況を作る必要がある。再試行の手順そのものは、失敗の注入の試験 (09 §2.3) で確かめている。
- [x] 自動: インターネットから落としたファイル (Zone.Identifier) を保存しても、その印が残る (`zone_identifier_survives_save`)。
- [ ] 手: Windows Terminal で、ツリーの Ctrl+C と Ctrl+V でファイルを写せる (v0.6.11)。理由: 端末が Ctrl+V を受け取って貼り付けに変える動きは、本物の端末でしか見えない。
- [ ] 手: ツリーで大きなフォルダと数 GB のファイルをコピーし、状態表示に進み具合が出る。Ctrl+K Q でやめると、書きかけのファイルとフォルダが残らない (v0.6.11)。理由: `CopyFileExW` の進み具合と、途中でやめたときの片付けは、本物のディスクでしか見えない。
- [ ] 手: 別のドライブへの移動を途中でやめると、元のファイルが残る (v0.6.11)。理由: 2つ目のドライブが要る。
- [ ] 手: ごみ箱の最大サイズを小さくして (ごみ箱のプロパティ)、それより大きいファイルをツリーで削除すると、「ごみ箱に入らないので完全に消す」かを尋ねる。小さいファイルは、尋ねずにごみ箱へ入る。「ごみ箱にファイルを移動しないで」にしたドライブでも尋ねる (v0.6.12)。理由: ごみ箱の設定を変えるので、自動の試験にしない。
- [ ] 手: 書き込みを拒んだフォルダの中の、書けるファイルを保存できる。`.tmp` と `.bak` が残らない (v0.6.12)。理由: Windows の権限の組み合わせは多く、よくある形を本物で確かめる。

## 4. 配布 (ADR-0041)

- [x] 自動: 実行ファイルの隣の `evoeditor-config\` が作られ、スワップとログ (`--log`) が `%LOCALAPPDATA%\evoeditor\` に書かれる。F1 のヘルプに設定の場所が出る (`config_and_local_folders_are_used`)。
- [x] 自動: `--version` と `--help` に設定の場所が出て、PC ごとの場所を作らない (`version_and_help_show_config_path`)。
- [x] 自動: 書き込めない場所に置くと、警告が出て設定を保存せずに動き、ほかの場所へ黙って切り替えない (`unwritable_location_warns_and_does_not_move`。フォルダの書き込みを ACL で拒んで確かめる)。
- [ ] 手: 読み取り専用の USB メモリと `C:\Program Files\` の下に置いて、同じ警告が出る。理由: 本物の媒体と管理者の権限が要る。
- [ ] 手: 配布の zip を展開して起動できる。署名しないので出る SmartScreen の警告と回避の手順が、README のとおりになる (ADR-0051)。理由: SmartScreen はインターネットから落としたファイルにだけ出る。

## 5. 異常終了と復元 (ADR-0029、ADR-0030、ADR-0044)

- [x] 自動: 編集中にプロセスを強制終了し、次の起動でスワップから復元できる (`killed_process_is_recovered_from_swap`)。
- [x] 自動: 同じファイルを二つのプロセスで開くと、後の方が読み取り専用になる (`second_process_opens_read_only`)。
- [x] 自動: ウィンドウを閉じたとき (疑似コンソールを閉じる)、渡し済みのスワップが書き終わり、次の起動で復元できる (`closing_the_window_finishes_the_swap`)。
- [ ] 手: Windows Terminal のタブの × で閉じて、同じように復元できる。理由: Windows Terminal が閉じる通知を送る順番は、本物の端末でしか見えない。
- [x] 自動: 保存の途中で残った `.tmp` と `.bak` が、そのファイルを開いたときに見つかり、知らされる (`leftover_side_files_are_found_on_open`)。
- [ ] 手: FAT32 / exFAT で保存の途中に抜き、同じように見つかる。理由: 媒体を抜く操作が要る。
- [ ] 手: ネットワークドライブでの直接の書き込みの途中で強制終了し、次の起動でバックアップから戻せる。理由: SMB の共有が要る。戻す手順は失敗の注入の試験で確かめている。

## 6. 文字コード

- [x] 自動: Shift_JIS、EUC-JP、UTF-16 (BOM の有無)、UTF-8 (BOM の有無) を読んで何も変えずに書くとバイト列が同じ (性質テスト `tests/robustness.rs` と fuzz)。
- [x] 自動: ISO-2022-JP のファイルを開いて、編集して元に戻して保存するとバイト列が同じ (`iso_2022_jp_roundtrips`)。
- [x] 自動: `--encoding shift_jis` で、判定をせずに開き、同じ文字コードで保存する (`encoding_option_skips_detection`)。
- [x] 自動: 判定が確かでないとき (非 ASCII の文字が少ない) に、状態表示と知らせで伝える (`low_confidence_is_reported`)。

## 7. Linux (v0.3、06 §9、ADR-0054)

配布の tar.gz を展開して確かめる。端末は GNOME Terminal、Konsole、WezTerm、kitty、Alacritty、tmux の中、Windows Terminal の中の WSL。

- [x] 自動: 設定が `$XDG_CONFIG_HOME/evoeditor/`、スワップと印が `$XDG_STATE_HOME/evoeditor/` にでき、フォルダは 0700、スワップのファイルは 0600 (evo-platform と evo-app の試験)。
- [x] 自動: プロセスの識別が `/proc/<pid>/stat` の起動時刻を使い、番号が同じでも起動時刻が違えば動いていないと判断する (`identity_uses_start_time`)。
- [x] 自動: deb と rpm を Debian、Ubuntu、Fedora、AlmaLinux、openSUSE のコンテナに入れ、起動し、消すと何も残らない (CI の package-linux。v0.6.12)。
- [ ] 手: 実行ファイルの隣に `evoeditor-config/` を作ると、そこを設定に使う (ポータブル)。理由: 実行ファイルの場所は配布物を展開してしか確かめにくい。
- [ ] 手: 端末のウィンドウを閉じる (SIGHUP) と `kill` (SIGTERM) で、渡し済みのスワップが書き終わり、次の起動で復元できる。端末の表示も元に戻る。理由: 端末ごとに閉じ方が違う。
- [ ] 手: 画面のある環境 (X11、Wayland) で、ほかのアプリとコピーと貼り付けをやり取りできる。理由: デスクトップが要る。
- [ ] 手: SSH の中 (画面なし) で、コピーした内容が OSC 52 で手元の端末のクリップボードに入る (WezTerm、kitty、Windows Terminal など)。tmux の中では `set -g set-clipboard on` が要る。理由: 端末ごとに OSC 52 の扱いが違う。
- [ ] 手: kitty と WezTerm で Ctrl+Shift+P がコマンドパレットを開く (キーを区別して送る拡張)。終わった後のシェルでキーが普通に動く。理由: 端末の拡張の対応が要る。
- [ ] 手: パーミッション 0600 や他人の所有のファイル (sudo で開く場合) を保存して、パーミッションと所有者が変わらない。シンボリックリンクを開いて保存すると、リンクの先が書き換わり、リンクはそのまま残る。理由: 所有者を変えるには root が要る。
- [ ] 手: NFS や sshfs の上のファイルは監視せず、画面に戻ったときと保存の直前に確かめる。理由: ネットワークの共有が要る。
- [ ] 手: tmux の中で Ctrl+B が tmux に取られることを README のとおりに案内できている。
