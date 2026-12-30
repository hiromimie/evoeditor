//! 疑似コンソール (ConPTY) で実行ファイルを動かす試験。docs/manual-checks.md のうち、
//! 端末の側から入力を送って画面とファイルを確かめられる項目を自動にしたもの。
#![cfg(windows)]

mod pty;

use std::sync::Mutex;
use std::time::Duration;

use evo_platform::{Clipboard, OsClipboard};
use pty::*;

/// OS のクリップボードを使う試験は一つずつ動かす。
static CLIPBOARD: Mutex<()> = Mutex::new(());

fn quit(t: &mut Term) -> Option<u32> {
    t.key(CTRL_Q);
    let screen = t.screen();
    if screen.contains("保存していない変更") {
        t.choose("保存しない");
    } else if screen.contains("unsaved changes") {
        t.choose("Don't Save");
    }
    t.wait_exit()
}

// ---- 1. 端末と入力 ----

#[test]
fn alternate_screen_and_restore() {
    let sb = Sandbox::new("altscreen");
    std::fs::write(sb.work("a.txt"), "abc\r\n").unwrap();
    let mut t = sb.spawn(&["a.txt"]);
    t.wait_for("abc");
    assert_eq!(quit(&mut t), Some(0));
    let raw = String::from_utf8_lossy(&t.raw()).into_owned();
    let enter = raw.find("\x1b[?1049h").expect("代替画面に切り替える");
    let leave = raw.rfind("\x1b[?1049l").expect("元の画面に戻す");
    assert!(enter < leave);
    // 終了の後は、マウスや貼り付けのモードを外している
    let tail = &raw[leave..];
    assert!(!tail.contains("\x1b[?1000h") && !tail.contains("\x1b[?2004h"));
}

#[test]
fn ime_committed_text_and_no_preedit_left() {
    let sb = Sandbox::new("ime");
    let mut t = sb.spawn(&["new.txt"]);
    t.wait_for("新しいファイル");
    // IME で確定した文字は、キーを持たない文字の列で届く (サロゲートの組を含む)
    t.type_text("日本語を入力😀");
    t.wait_for("日本語を入力😀");
    assert!(t.last_row().contains("1 行 8 列"), "{}", t.last_row());
    t.key(CTRL_S);
    t.wait_for("保存しました");
    assert_eq!(read(&sb.work("new.txt")), "日本語を入力😀".as_bytes());
    quit(&mut t);
}

#[test]
fn bracketed_paste_is_one_undo_and_crlf_aligns() {
    let sb = Sandbox::new("paste");
    std::fs::write(sb.work("a.txt"), "x\n").unwrap();
    let mut t = sb.spawn(&["a.txt"]);
    // 本文が出れば、読み終えている (読む前の状態表示にも「CRLF」が出るので、改行の表示では待てない)
    t.wait_top("1  x", true);
    t.paste("一\r\n二\r\n三");
    t.wait_for("三x");
    t.key(CTRL_S);
    t.wait_for("保存しました");
    // 文書の改行 (LF) にそろう
    assert_eq!(read(&sb.work("a.txt")), "一\n二\n三x\n".as_bytes());
    t.key(CTRL_Z);
    t.wait_top("1  x", true);
    assert!(!t.screen().contains('一'), "{}", t.screen());
    quit(&mut t);
}

/// Windows Terminal は、貼り付けの中の改行だけを Enter のキーの列で送ることがある (v0.6.14)。
#[test]
fn enter_keys_inside_a_paste_are_newlines() {
    let sb = Sandbox::new("pastekeys");
    std::fs::write(sb.work("a.txt"), "x\n").unwrap();
    let mut t = sb.spawn(&["a.txt"]);
    // 本文が出れば、読み終えている (読む前の状態表示にも「CRLF」が出るので、改行の表示では待てない)
    t.wait_top("1  x", true);
    let enter = w32_tap(0x0D, 0x1C, 0x0D, 0);
    t.paste(&format!("一{enter}二{enter}三"));
    t.wait_for("三x");
    t.key(CTRL_S);
    t.wait_for("保存しました");
    assert_eq!(read(&sb.work("a.txt")), "一\n二\n三x\n".as_bytes());
    quit(&mut t);
}

#[test]
fn large_paste_does_not_hang() {
    let sb = Sandbox::new("bigpaste");
    let mut t = sb.spawn(&["big.txt"]);
    t.wait_for("新しいファイル");
    let line = "0123456789abcdefghijklmnopqrstuvwxyz日本語のテキスト\r\n";
    let text = line.repeat(2 * 1024 * 1024 / line.len());
    let start = std::time::Instant::now();
    t.paste(&text);
    t.key(CTRL_S);
    t.wait_for_within("保存しました", Duration::from_secs(120));
    let elapsed = start.elapsed();
    // 試験の実行ファイルは最適化していないので、上限は緩くする
    assert!(elapsed < Duration::from_secs(120), "{elapsed:?}");
    assert_eq!(read(&sb.work("big.txt")), text.as_bytes());
    quit(&mut t);
}

#[test]
fn os_clipboard_paste_copy_cut() {
    let _g = CLIPBOARD.lock().unwrap_or_else(|e| e.into_inner());
    let mut cb = OsClipboard::new();
    let saved = cb.get();
    let sb = Sandbox::new("clipboard");
    let mut t = sb.spawn(&["c.txt"]);
    t.wait_for("新しいファイル");
    if !cb.set("クリップ\r\nボード") {
        // 対話のデスクトップがない環境 (サービスとして動く CI など) では確かめられない
        eprintln!("クリップボードを使えないので飛ばす");
        quit(&mut t);
        return;
    }
    // クリップボードの履歴などが中身を読み終えるのを待つ
    std::thread::sleep(Duration::from_millis(300));
    assert_eq!(cb.get().as_deref(), Some("クリップ\r\nボード"));
    t.key(CTRL_V);
    t.wait_for("ボード");
    assert!(t.row(0).starts_with("1  クリップ"), "{}", t.screen());
    t.key(CTRL_A);
    t.key(CTRL_C);
    assert_eq!(cb.get().as_deref(), Some("クリップ\r\nボード"));
    t.key(CTRL_A);
    t.key(CTRL_X);
    assert!(!t.screen().contains("クリップ"));
    assert_eq!(cb.get().as_deref(), Some("クリップ\r\nボード"));
    quit(&mut t);
    if let Some(s) = saved {
        cb.set(&s);
    }
}

#[test]
fn alt_alone_and_f10_open_menu() {
    let sb = Sandbox::new("menu");
    let mut t = sb.spawn(&[]);
    // 画面が出るまで待つ。遅い機械では起動に時間がかかり、入力の設定を変える前に届いた Alt は、
    // 文字を持たないので読めずに消える
    t.wait_for("新規");
    t.key(ALT);
    t.wait_top("ファイル", true);
    t.key(ESC);
    t.wait_top("ファイル", false);
    t.key(F10);
    t.wait_top("ファイル", true);
    t.key(ESC);
    // F10 の後に F でメニューの「ファイル」へ (ADR-0078。Alt+F は既定にない。ADR-0080)
    t.key(F10);
    t.send(w32_tap(0x46, 0x21, u32::from('f'), 0).as_bytes());
    t.wait_top("ファイル", true);
    t.wait_for("名前を付けて保存");
    t.key(ESC);
    t.wait_top("ファイル", false);
    // ほかのキーと組で押したとき (Alt+Z。割り当てはない) は開かない
    t.send(
        (w32(0x12, 0x38, 0, true, LEFT_ALT)
            + &w32_tap(0x5A, 0x2C, u32::from('z'), LEFT_ALT)
            + &w32(0x12, 0x38, 0, false, 0))
            .as_bytes(),
    );
    assert!(!t.row(0).contains("ファイル"), "{}", t.screen());
    quit(&mut t);
}

#[test]
fn ctrl_h_and_backspace_differ_and_save_as_opens() {
    let sb = Sandbox::new("ctrlh");
    std::fs::write(sb.work("a.txt"), "abc").unwrap();
    let mut t = sb.spawn(&["a.txt"]);
    t.wait_for("abc");
    t.send(b"\x1b[F");
    t.key(BACKSPACE);
    assert!(t.row(0).starts_with("1  ab "), "{}", t.screen());
    t.key(CTRL_H);
    t.wait_for("検索");
    assert!(
        t.row(0).starts_with("1  ab "),
        "Ctrl+H で文字が消えた: {}",
        t.screen()
    );
    t.key(ESC);
    t.key(CTRL_SHIFT_S);
    t.wait_for("パス");
    t.key(ESC);
    quit(&mut t);
}

#[test]
fn mouse_click_drag_and_wheel() {
    let sb = Sandbox::new("mouse");
    let text: String = (1..=200).map(|i| format!("line{i:03}\r\n")).collect();
    std::fs::write(sb.work("m.txt"), &text).unwrap();
    let mut t = sb.spawn(&["m.txt"]);
    t.wait_for("line001");
    // 読み終わってガターの幅 (5 列) が決まるまで待つ
    for _ in 0..50 {
        if t.cursor() == (5, 0) {
            break;
        }
        t.settle(Duration::from_millis(100));
    }
    assert_eq!(t.cursor(), (5, 0));
    // クリック (SGR の座標は 1 から。ガターは 5 列)
    t.send(b"\x1b[<0;9;3M\x1b[<0;9;3m");
    assert!(t.last_row().contains("3 行 4 列"), "{}", t.last_row());
    // ドラッグで選択して、文字で置き換える
    t.send(b"\x1b[<0;6;1M\x1b[<32;10;1M\x1b[<0;10;1m");
    t.type_text("X");
    assert!(t.row(0).contains("X001"), "{}", t.screen());
    // ホイール
    t.send(b"\x1b[<65;10;10M\x1b[<65;10;10M");
    assert!(!t.row(0).contains("X001"), "{}", t.screen());
    quit(&mut t);
}

#[test]
fn resize_redraws() {
    let sb = Sandbox::new("resize");
    std::fs::write(sb.work("a.txt"), "日本語のテキスト\r\n").unwrap();
    let mut t = sb.spawn(&["a.txt"]);
    t.wait_for("日本語");
    t.resize(50, 12);
    assert!(t.row(11).contains("1 行 1 列"), "{}", t.screen());
    assert!(
        t.row(0).starts_with("1  日本語のテキスト"),
        "{}",
        t.screen()
    );
    t.resize(100, 30);
    assert!(t.row(29).contains("1 行 1 列"), "{}", t.screen());
    quit(&mut t);
}

#[test]
fn external_change_is_reloaded_when_unmodified() {
    // 未保存の変更がなければ、監視の通知で尋ねずに読み直す (04 §5.6)
    let sb = Sandbox::new("watch");
    std::fs::write(sb.work("a.txt"), "old\r\n").unwrap();
    let mut t = sb.spawn(&["a.txt"]);
    t.wait_for("old");
    std::thread::sleep(Duration::from_millis(50));
    std::fs::write(sb.work("a.txt"), "new contents\r\n").unwrap();
    t.wait_for("new contents");
    t.wait_for("読み直しました");
    quit(&mut t);
}

#[test]
fn folder_argument_opens_tree_without_error() {
    // フォルダを渡して起動すると、ツリーの根にする。Windows がフォルダを開くときに返す
    // 「アクセスが拒否されました」を、権限の問題として知らせない (04 §8.3)
    let sb = Sandbox::new("folder-arg");
    std::fs::create_dir_all(sb.work("proj")).unwrap();
    std::fs::write(sb.work("proj").join("hello.txt"), "hi\r\n").unwrap();
    let mut t = sb.spawn(&["proj"]);
    t.wait_for("hello.txt");
    t.settle(Duration::from_millis(300));
    let screen = t.screen();
    assert!(!screen.contains("権限がありません"), "{screen}");
    assert!(!screen.contains("os error 5"), "{screen}");
    quit(&mut t);
}

#[test]
fn focus_detects_external_change() {
    // 未保存の変更があれば確認を出す (画面に戻ったときにも確かめる)
    let sb = Sandbox::new("focus");
    std::fs::write(sb.work("a.txt"), "old\r\n").unwrap();
    let mut t = sb.spawn(&["a.txt"]);
    t.wait_for("old");
    t.type_text("x");
    t.wait_for("xold");
    std::thread::sleep(Duration::from_millis(50));
    std::fs::write(sb.work("a.txt"), "new contents\r\n").unwrap();
    t.send(b"\x1b[O\x1b[I");
    t.wait_for("ほかのプログラムで変更されました");
    t.choose("読み直す");
    t.wait_for("new contents");
    quit(&mut t);
}

#[test]
fn frames_use_synchronized_output() {
    let sb = Sandbox::new("sync");
    let mut t = sb.spawn(&[]);
    t.type_text("abc");
    quit(&mut t);
    let raw = String::from_utf8_lossy(&t.raw()).into_owned();
    assert!(raw.contains("\x1b[?2026h") && raw.contains("\x1b[?2026l"));
}

// ---- 2. 表示 ----

#[test]
fn control_characters_are_shown_as_symbols() {
    let sb = Sandbox::new("controls");
    let body = "a\x1b]52;c;aGVsbG8=\x07b\x1b]0;title\x07c\u{202e}rtl\x1b[2Jd\r\n";
    std::fs::write(sb.work("c.txt"), body).unwrap();
    let mut t = sb.spawn(&["c.txt"]);
    t.wait_for("rtl");
    let raw = String::from_utf8_lossy(&t.raw()).into_owned();
    assert!(
        !raw.contains("\x1b]52;"),
        "クリップボードを書き換える列が出た"
    );
    assert!(
        !raw.contains("\x1b]0;title"),
        "タイトルを書き換える列が出た"
    );
    let row = t.row(0);
    assert!(row.contains("^["), "{row}");
    assert!(row.contains("<U+202E>"), "{row}");
    assert!(
        t.screen().contains("c.txt"),
        "画面が消された:\n{}",
        t.screen()
    );
    quit(&mut t);
}

#[test]
fn cursor_stays_aligned_on_wide_and_combining() {
    let sb = Sandbox::new("wide");
    std::fs::write(sb.work("w.txt"), "日本😀が\u{304b}\u{3099}x\r\n").unwrap();
    let mut t = sb.spawn(&["w.txt"]);
    t.wait_for("x");
    t.send(b"\x1b[F");
    // ガター 3 列 + 日本😀 (6 列) + が (2 列) + か゛ (2 列) + x (1 列)
    assert_eq!(t.cursor(), (3 + 11, 0), "{}", t.screen());
    assert!(t.last_row().contains("1 行 7 列"), "{}", t.last_row());
    quit(&mut t);
}

// ---- 3. ファイルの置き場所 ----

#[test]
fn ntfs_save_save_as_and_readonly() {
    let sb = Sandbox::new("ntfs");
    std::fs::write(sb.work("a.txt"), "abc\r\n").unwrap();
    let mut t = sb.spawn(&["a.txt"]);
    t.wait_for("abc");
    t.type_text("1");
    t.key(CTRL_S);
    t.wait_for("保存しました");
    assert_eq!(read(&sb.work("a.txt")), b"1abc\r\n");
    t.key(CTRL_SHIFT_S);
    // 入力欄には今のファイルの絶対のパスが入っている
    let current = sb.work("a.txt").display().to_string();
    t.wait_for(&current);
    for _ in 0..current.chars().count() {
        t.key(BACKSPACE);
    }
    t.type_text(&sb.work("b.txt").display().to_string());
    t.key(ENTER);
    t.wait_for("b.txt");
    assert_eq!(read(&sb.work("b.txt")), b"1abc\r\n");
    quit(&mut t);

    let ro = sb.work("ro.txt");
    std::fs::write(&ro, "keep\r\n").unwrap();
    let mut perm = std::fs::metadata(&ro).unwrap().permissions();
    perm.set_readonly(true);
    std::fs::set_permissions(&ro, perm.clone()).unwrap();
    let mut t = sb.spawn(&["ro.txt"]);
    t.wait_for("keep");
    t.type_text("z");
    t.key(CTRL_S);
    t.wait_for("読み取り専用");
    assert_eq!(read(&ro), b"keep\r\n");
    t.key(ESC);
    quit(&mut t);
    #[allow(clippy::permissions_set_readonly_false)]
    perm.set_readonly(false);
    std::fs::set_permissions(&ro, perm).unwrap();
}

#[test]
fn hard_link_is_written_in_place() {
    let sb = Sandbox::new("hardlink");
    std::fs::write(sb.work("a.txt"), "abc\r\n").unwrap();
    std::fs::hard_link(sb.work("a.txt"), sb.work("link.txt")).unwrap();
    let mut t = sb.spawn(&["a.txt"]);
    t.wait_for("abc");
    t.type_text("Z");
    t.key(CTRL_S);
    t.wait_for("保存しました");
    assert_eq!(read(&sb.work("link.txt")), b"Zabc\r\n");
    quit(&mut t);
}

#[test]
fn long_path_open_and_save() {
    let sb = Sandbox::new("longpath");
    let mut dir = sb.work("");
    while dir.as_os_str().len() < 300 {
        dir.push("long-folder-name-0123456789");
    }
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("a.txt");
    std::fs::write(&file, "long\r\n").unwrap();
    let arg = file.display().to_string();
    let mut t = sb.spawn(&[&arg]);
    t.wait_for("long");
    t.type_text("L");
    t.key(CTRL_S);
    t.wait_for("保存しました");
    assert_eq!(read(&file), b"Llong\r\n");
    quit(&mut t);
}

#[test]
fn zone_identifier_survives_save() {
    let sb = Sandbox::new("zone");
    let file = sb.work("dl.txt");
    std::fs::write(&file, "abc\r\n").unwrap();
    let zone = format!("{}:Zone.Identifier", file.display());
    std::fs::write(&zone, "[ZoneTransfer]\r\nZoneId=3\r\n").unwrap();
    let mut t = sb.spawn(&["dl.txt"]);
    t.wait_for("abc");
    t.type_text("Z");
    t.key(CTRL_S);
    t.wait_for("保存しました");
    assert_eq!(read(&file), b"Zabc\r\n");
    assert_eq!(
        std::fs::read_to_string(&zone).ok().as_deref(),
        Some("[ZoneTransfer]\r\nZoneId=3\r\n")
    );
    quit(&mut t);
}

// ---- 4. 配布 ----

#[test]
fn config_and_local_folders_are_used() {
    let sb = Sandbox::new("folders");
    std::fs::remove_dir_all(sb.config_dir()).unwrap();
    let mut t = sb.spawn(&["--log", "a.txt"]);
    // 設定を消したので、表示の言語は OS に従う (どちらの言語でも出る文字で確かめる)
    t.wait_for("a.txt");
    t.type_text("abc");
    // 設定の雛形を書いたので、スワップは既定の 2 秒の後に書かれる
    std::thread::sleep(Duration::from_millis(3000));
    assert!(sb.config_dir().is_dir(), "設定の場所が作られない");
    assert!(
        sb.local_dir().join("logs").is_dir(),
        "ログの場所が作られない"
    );
    let swaps = std::fs::read_dir(sb.local_dir().join("swap"))
        .map(|d| d.count())
        .unwrap_or(0);
    assert!(swaps > 0, "スワップが書かれない");
    // ヘルプ (Ctrl+K H。ADR-0078) に設定の場所が出る
    t.key(CTRL_K);
    t.key(KEY_H);
    let screen = t.screen();
    assert!(
        screen.contains("設定の場所") || screen.contains("Settings folder"),
        "{screen}"
    );
    t.key(ESC);
    quit(&mut t);
}

#[test]
fn version_and_help_show_config_path() {
    let sb = Sandbox::new("version");
    for arg in ["--version", "--help"] {
        let out = std::process::Command::new(&sb.exe)
            .arg(arg)
            .output()
            .unwrap();
        assert!(out.status.success());
        let s = String::from_utf8_lossy(&out.stdout);
        assert!(s.contains("evoeditor-config"), "{arg}: {s}");
    }
    assert!(
        !sb.local_dir().exists(),
        "--version で PC ごとの場所を作った"
    );
}

/// インストーラーで入れたとき (印のファイルがある) は、設定を `%APPDATA%` に置く (ADR-0110)。
#[test]
fn setup_install_uses_appdata() {
    let sb = Sandbox::new("setup-dirs");
    let appdata = sb.root.join("roaming");
    let version = || {
        let out = std::process::Command::new(&sb.exe)
            .arg("--version")
            .env("APPDATA", &appdata)
            .output()
            .unwrap();
        String::from_utf8_lossy(&out.stdout).into_owned()
    };
    assert!(version().contains("evoeditor-config"));
    std::fs::write(sb.root.join("app").join("package-type"), "setup\n").unwrap();
    let s = version();
    let config = appdata.join("evoeditor").display().to_string();
    assert!(s.contains(&config), "{s}");
    // zip の設定のフォルダが隣にあっても、混ぜない
    assert!(!s.contains("evoeditor-config"), "{s}");
}

#[test]
fn unwritable_location_warns_and_does_not_move() {
    let sb = Sandbox::new("unwritable");
    std::fs::remove_dir_all(sb.config_dir()).unwrap();
    let app = sb.root.join("app");
    let icacls = |args: &[&str]| {
        let ok = std::process::Command::new("icacls")
            .arg(&app)
            .args(args)
            .output()
            .is_ok_and(|o| o.status.success());
        assert!(ok, "icacls {args:?}");
    };
    // 書き込みとフォルダの作成を拒む (Everyone)
    icacls(&["/deny", "*S-1-1-0:(OI)(CI)(WD,AD)"]);
    let mut t = sb.spawn_size(&[], 200, 24);
    // 設定がないので、表示の言語は OS に従う
    t.wait_for("evoeditor-config");
    let screen = t.joined();
    let warned = screen.contains("書き込めません。設定は保存しません。")
        || screen.contains("Settings will not be saved.");
    quit(&mut t);
    icacls(&["/remove:d", "*S-1-1-0"]);
    assert!(warned, "警告が出ない:\n{screen}");
    assert!(!sb.config_dir().exists());
}

// ---- 5. 異常終了と復元 ----

#[test]
fn killed_process_is_recovered_from_swap() {
    let sb = Sandbox::new("crash");
    std::fs::write(sb.work("a.txt"), "base\r\n").unwrap();
    let mut t = sb.spawn(&["a.txt"]);
    t.wait_for("base");
    t.type_text("unsaved ");
    sb.wait_swap("unsaved base");
    t.pty.kill();
    assert!(t.wait_exit().is_some());
    drop(t);
    assert_eq!(read(&sb.work("a.txt")), b"base\r\n");

    let mut t = sb.spawn(&["a.txt"]);
    t.wait_for("復元しますか");
    t.choose("復元する");
    t.wait_for("unsaved base");
    quit(&mut t);
}

#[test]
fn second_process_opens_read_only() {
    let sb = Sandbox::new("twoproc");
    std::fs::write(sb.work("a.txt"), "shared\r\n").unwrap();
    let mut first = sb.spawn(&["a.txt"]);
    first.wait_for("shared");
    let mut second = sb.spawn(&["a.txt"]);
    second.wait_for("ほかの evoeditor");
    assert!(
        second.last_row().contains("読み取り専用"),
        "{}",
        second.last_row()
    );
    quit(&mut second);
    quit(&mut first);
}

#[test]
fn closing_the_window_finishes_the_swap() {
    let sb = Sandbox::new("close");
    std::fs::write(sb.work("a.txt"), "base\r\n").unwrap();
    let mut t = sb.spawn(&["a.txt"]);
    t.wait_for("base");
    t.type_text("typed ");
    t.wait_for("typed base");
    t.pty.close_console();
    assert!(
        t.pty.wait(Duration::from_secs(10)).is_some(),
        "閉じても終わらない"
    );
    drop(t);

    let mut t = sb.spawn(&["a.txt"]);
    t.wait_for("復元しますか");
    t.choose("復元する");
    t.wait_for("typed base");
    quit(&mut t);
}

// ---- 6. 文字コード ----

#[test]
fn encoding_option_skips_detection() {
    let sb = Sandbox::new("encoding");
    // Shift_JIS の「日本語」
    std::fs::write(sb.work("s.txt"), b"\x93\xfa\x96\x7b\x8c\xea\r\n").unwrap();
    let mut t = sb.spawn(&["--encoding", "shift_jis", "s.txt"]);
    t.wait_for("日本語");
    assert!(t.last_row().contains("Shift_JIS"), "{}", t.last_row());
    t.type_text("を");
    t.key(CTRL_S);
    t.wait_for("保存しました");
    assert_eq!(
        read(&sb.work("s.txt")),
        b"\x82\xf0\x93\xfa\x96\x7b\x8c\xea\r\n"
    );
    quit(&mut t);
}

#[test]
fn low_confidence_is_reported() {
    let sb = Sandbox::new("lowconf");
    // 非 ASCII が少ない Shift_JIS
    std::fs::write(
        sb.work("l.txt"),
        b"hello \x82\xb1\x82\xf1\x82\xc9\x82\xbf\x82\xcd\r\n",
    )
    .unwrap();
    let mut t = sb.spawn(&["l.txt"]);
    t.wait_for("hello こんにちは");
    t.wait_for("確かではありません");
    quit(&mut t);
}

#[test]
fn iso_2022_jp_roundtrips() {
    let sb = Sandbox::new("iso2022");
    // ISO-2022-JP の「日本語」と ASCII
    let bytes = b"abc \x1b$BF|K\\8l\x1b(B def\r\n";
    std::fs::write(sb.work("j.txt"), bytes).unwrap();
    let mut t = sb.spawn(&["j.txt"]);
    t.wait_for("日本語");
    t.type_text("X");
    t.key(BACKSPACE);
    t.key(CTRL_S);
    t.wait_for("保存しました");
    assert_eq!(read(&sb.work("j.txt")), bytes);
    quit(&mut t);
}

#[test]
fn leftover_side_files_are_found_on_open() {
    let sb = Sandbox::new("leftover");
    std::fs::write(sb.work("a.txt"), "abc\r\n").unwrap();
    std::fs::write(sb.work(".a.txt.evoeditor-0123456789abcdef.tmp"), "new").unwrap();
    std::fs::write(sb.work(".a.txt.evoeditor-fedcba9876543210.bak"), "old").unwrap();
    let mut t = sb.spawn_size(&["a.txt"], 160, 24);
    t.wait_for("保存の途中の");
    let screen = t.screen();
    assert!(
        screen.contains("一時ファイル") || screen.contains("バックアップ"),
        "{screen}"
    );
    t.key(ESC);
    quit(&mut t);
}

/// 標準入力が管でも、キーは端末から届く (v0.6.16。04 §8.9)。
#[test]
fn piped_stdin_is_opened_and_keys_still_work() {
    let sb = Sandbox::new("stdin");
    std::fs::write(
        sb.work("src.txt"),
        b"\x93\xfa\x96{\x8c\xea\x82\xcc\x8ds\r\n2\x8ds\x96\xda\r\n",
    )
    .unwrap();
    let mut t = sb.spawn_piped("src.txt", "-");
    t.wait_for("日本語の行");
    t.wait_for("2行目");
    assert!(t.last_row().contains("Shift_JIS"), "{}", t.last_row());
    t.type_text("X");
    t.wait_top("1  X日本語の行", true);
    // 未保存なので、閉じるときに尋ねる
    assert_eq!(quit(&mut t), Some(0));
}
