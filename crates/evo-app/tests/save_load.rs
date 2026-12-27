//! 保存と読み込みの手順の試験 (04 §5.4、09 §2.3)。失敗はエラーコード単位で注入する。

use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;

use evo_app::load::{load, load_simple};
use evo_app::save::save;
use evo_app::util::parse_side_file;
use evo_core::encoding::TextEncoding;
use evo_core::jobs::{FileRecord, LoadError, LoadRequest, SaveFailKind, SaveRequest};
use evo_platform::{FileSystem, FsErrorKind};
use evo_testkit::{FakeFs, Fault, Op};
use evo_text::Text;

// 試験のパスは OS の書き方に合わせる (Linux では `C:\` が親のフォルダとして読めない)。
#[cfg(windows)]
const DIR: &str = r"C:\w";
#[cfg(windows)]
const FILE: &str = r"C:\w\a.txt";
#[cfg(windows)]
const MARKERS: &str = r"C:\local\markers";
#[cfg(not(windows))]
const DIR: &str = "/w";
#[cfg(not(windows))]
const FILE: &str = "/w/a.txt";
#[cfg(not(windows))]
const MARKERS: &str = "/local/markers";

/// `DIR` の下のパス。
fn at(name: &str) -> PathBuf {
    Path::new(DIR).join(name)
}

fn setup(content: &[u8]) -> (FakeFs, FileRecord) {
    let fs = FakeFs::new();
    fs.mkdir(DIR);
    fs.mkdir(MARKERS);
    fs.put(FILE, content);
    let l = load_simple(&fs, Path::new(FILE), None).unwrap();
    (fs, l.record)
}

fn req(text: &str, record: Option<FileRecord>) -> SaveRequest {
    SaveRequest {
        path: PathBuf::from(FILE),
        text: Text::from_str(text),
        encoding: TextEncoding::Utf8,
        bom: false,
        record,
        overwrite_external: false,
        recreate_missing: false,
        clear_readonly: false,
        replace_existing: false,
        history: None,
    }
}

/// フォルダに残った一時ファイルとバックアップ。
fn leftovers(fs: &FakeFs) -> Vec<(String, bool)> {
    fs.names_in(DIR)
        .into_iter()
        .filter_map(|n| parse_side_file(&Path::new(DIR).join(&n)).map(|(_, bak)| (n, bak)))
        .collect()
}

#[test]
fn save_replaces_and_cleans_up() {
    let (fs, rec) = setup(b"old");
    let saved = save(&fs, &req("new", Some(rec)), Path::new(MARKERS)).unwrap();
    assert_eq!(fs.get_string(FILE).unwrap(), "new");
    assert!(leftovers(&fs).is_empty());
    assert!(saved.notes.is_empty());
    // 比べる値を取り直している: 続けて保存しても外部の変更と誤らない
    save(&fs, &req("newer", Some(saved.record)), Path::new(MARKERS)).unwrap();
    assert_eq!(fs.get_string(FILE).unwrap(), "newer");
}

#[test]
fn encodes_with_bom_and_legacy() {
    let (fs, rec) = setup(b"x");
    let mut r = req("日本\r\n", Some(rec));
    r.encoding = TextEncoding::from_label("shift_jis").unwrap();
    let s = save(&fs, &r, Path::new(MARKERS)).unwrap();
    assert_eq!(fs.get(FILE).unwrap(), b"\x93\xfa\x96\x7b\r\n");
    let mut r = req("a", Some(s.record));
    r.encoding = TextEncoding::Utf16Le;
    r.bom = true;
    save(&fs, &r, Path::new(MARKERS)).unwrap();
    assert_eq!(fs.get(FILE).unwrap(), b"\xff\xfea\x00");
}

#[test]
fn unencodable_removes_temp() {
    let (fs, rec) = setup(b"old");
    let mut r = req("ab😀", Some(rec));
    r.encoding = TextEncoding::from_label("shift_jis").unwrap();
    let f = save(&fs, &r, Path::new(MARKERS)).unwrap_err();
    assert_eq!(f.kind, SaveFailKind::Unencodable(2));
    assert_eq!(fs.get_string(FILE).unwrap(), "old");
    assert!(leftovers(&fs).is_empty());
}

#[test]
fn temp_create_failure_leaves_original() {
    let (fs, rec) = setup(b"old");
    fs.inject(Fault::once(Op::CreateNew, FsErrorKind::BadPath));
    let f = save(&fs, &req("new", Some(rec)), Path::new(MARKERS)).unwrap_err();
    assert_eq!(f.message.id, "save-failed-bad-path");
    assert_eq!(
        f.kind,
        SaveFailKind::Plain {
            suggest_save_as: true
        }
    );
    assert_eq!(fs.get_string(FILE).unwrap(), "old");
}

/// `DIR` に新しいファイルを作れないようにする (ファイルには書ける)。
fn lock_folder(fs: &FakeFs) {
    for op in [Op::CreateNew, Op::Copy, Op::Replace] {
        fs.inject(Fault::once(op, FsErrorKind::AccessDenied).on(FILE).times(9));
        fs.inject(
            Fault::once(op, FsErrorKind::AccessDenied)
                .on(&at(".a.txt").to_string_lossy())
                .times(9),
        );
    }
}

/// フォルダに書けなくても、書けるファイルは直接書いて保存する (ADR-0092)。
#[test]
fn unwritable_folder_falls_back_to_direct_write() {
    let (fs, rec) = setup(b"old");
    lock_folder(&fs);
    let s = save(&fs, &req("new", Some(rec)), Path::new(MARKERS)).unwrap();
    assert_eq!(fs.get_string(FILE).unwrap(), "new");
    assert!(s.notes.is_empty(), "{:?}", s.notes);
    assert!(leftovers(&fs).is_empty());
    assert!(
        fs.names_in(MARKERS).is_empty(),
        "控えと印を片付ける: {:?}",
        fs.names_in(MARKERS)
    );
}

/// ファイルにも書けなければ、何も残さずに断る。読み取り専用も元に戻す。
#[test]
fn unwritable_folder_and_file_changes_nothing() {
    let (fs, rec) = setup(b"old");
    lock_folder(&fs);
    fs.set_ro(FILE, true);
    fs.inject(
        Fault::once(Op::OpenWrite, FsErrorKind::AccessDenied)
            .on(FILE)
            .times(9),
    );
    let mut r = req("new", Some(rec));
    r.clear_readonly = true;
    let f = save(&fs, &r, Path::new(MARKERS)).unwrap_err();
    assert_eq!(f.message.id, "save-failed-denied");
    assert_eq!(fs.get_string(FILE).unwrap(), "old");
    assert!(fs.metadata(Path::new(FILE)).unwrap().readonly);
    assert!(leftovers(&fs).is_empty());
    assert!(fs.names_in(MARKERS).is_empty());
}

/// 書けないフォルダで、書いている途中に落ちても、印の場所の控えから戻せる。
#[test]
fn backup_beside_the_marker_is_written_back() {
    use evo_core::jobs::{MarkerState, RecoveryAction, RecoveryItem};
    let (fs, rec) = setup(b"old content");
    lock_folder(&fs);
    fs.inject(Fault::once(Op::Truncate, FsErrorKind::DiskFull).on(FILE));
    let f = save(&fs, &req("new", Some(rec)), Path::new(MARKERS)).unwrap_err();
    assert_eq!(f.message.id, "save-failed-direct");
    assert_eq!(fs.get_string(FILE).unwrap(), "new content", "書きかけ");
    let items = evo_app::recovery::scan_markers(&fs, Path::new(MARKERS));
    let [
        RecoveryItem::Marker {
            marker,
            target,
            backup,
            state: MarkerState::Incomplete,
        },
    ] = &items[..]
    else {
        panic!("{items:?}");
    };
    let n = evo_app::recovery::execute(
        &fs,
        &RecoveryAction::RestoreMarker {
            marker: marker.clone(),
            backup: backup.clone(),
            target: target.clone(),
        },
    )
    .unwrap();
    assert_eq!(n.message.id, "notice-backup-restored");
    assert_eq!(fs.get_string(FILE).unwrap(), "old content");
    assert!(fs.names_in(MARKERS).is_empty());
}

/// 本物のファイルで、読み取り専用を外して保存しても権限が広がらない (ADR-0092)。
#[cfg(unix)]
#[test]
fn clearing_readonly_does_not_open_the_file_to_others() {
    use std::os::unix::fs::PermissionsExt;
    let dir = std::env::var_os("EVO_TMP")
        .map_or_else(std::env::temp_dir, PathBuf::from)
        .join(format!("evo-save-mode-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("a.txt");
    std::fs::write(&file, b"old").unwrap();
    std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o444)).unwrap();
    let fs = evo_platform::OsFs::new();
    let rec = load_simple(&fs, &file, None).unwrap().record;
    let mut r = req("new", Some(rec));
    r.path = file.clone();
    r.clear_readonly = true;
    save(&fs, &r, &dir.join("markers")).unwrap();
    let mode = std::fs::metadata(&file).unwrap().permissions().mode() & 0o777;
    assert_eq!(
        (std::fs::read(&file).unwrap(), mode),
        (b"new".to_vec(), 0o644)
    );
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn disk_full_and_flush_failure_remove_temp() {
    for op in [Op::Write, Op::Flush] {
        let (fs, rec) = setup(b"old");
        fs.inject(Fault::once(op, FsErrorKind::DiskFull).on(".tmp"));
        let f = save(&fs, &req("new", Some(rec)), Path::new(MARKERS)).unwrap_err();
        assert_eq!(f.message.id, "save-failed-disk-full", "{op:?}");
        assert_eq!(fs.get_string(FILE).unwrap(), "old");
        assert!(leftovers(&fs).is_empty(), "{op:?}");
    }
}

#[test]
fn sharing_violation_is_retried() {
    let (fs, rec) = setup(b"old");
    fs.inject(Fault::once(Op::Replace, FsErrorKind::Sharing).times(2));
    save(&fs, &req("new", Some(rec)), Path::new(MARKERS)).unwrap();
    assert_eq!(fs.get_string(FILE).unwrap(), "new");
    assert!(leftovers(&fs).is_empty());
}

#[test]
fn replace_errors_follow_the_table() {
    // ERROR_UNABLE_TO_REMOVE_REPLACED と ERROR_UNABLE_TO_MOVE_REPLACEMENT: 元のまま、一時ファイルは消す
    for kind in [
        FsErrorKind::ReplaceUnableToRemove,
        FsErrorKind::ReplaceUnableToMove,
        FsErrorKind::AccessDenied,
    ] {
        let (fs, rec) = setup(b"old");
        fs.inject(Fault::once(Op::Replace, kind).times(100));
        let f = save(&fs, &req("new", Some(rec)), Path::new(MARKERS)).unwrap_err();
        assert!(matches!(f.kind, SaveFailKind::Plain { .. }), "{kind:?}");
        assert_eq!(fs.get_string(FILE).unwrap(), "old", "{kind:?}");
        assert!(leftovers(&fs).is_empty(), "{kind:?}");
    }
}

#[test]
fn replace_move2_restores_original() {
    let (fs, rec) = setup(b"old");
    fs.inject(Fault::once(Op::Replace, FsErrorKind::ReplaceUnableToMove2));
    let f = save(&fs, &req("new", Some(rec)), Path::new(MARKERS)).unwrap_err();
    assert_eq!(f.message.id, "save-failed-restored");
    assert_eq!(fs.get_string(FILE).unwrap(), "old");
    assert!(leftovers(&fs).is_empty());
}

#[test]
fn replace_move2_keeps_both_when_restore_fails() {
    let (fs, rec) = setup(b"old");
    fs.inject(Fault::once(Op::Replace, FsErrorKind::ReplaceUnableToMove2));
    fs.inject(Fault::once(Op::Rename, FsErrorKind::AccessDenied));
    let f = save(&fs, &req("new", Some(rec)), Path::new(MARKERS)).unwrap_err();
    assert_eq!(f.message.id, "save-failed-move2");
    assert!(fs.get(FILE).is_none());
    let left = leftovers(&fs);
    assert_eq!(left.len(), 2, "旧版と新しい内容の両方を残す");
}

#[test]
fn external_change_is_detected() {
    let (fs, rec) = setup(b"old");
    fs.put(FILE, b"other");
    let f = save(&fs, &req("new", Some(rec)), Path::new(MARKERS)).unwrap_err();
    assert_eq!(f.kind, SaveFailKind::ExternalChanged);
    assert_eq!(fs.get_string(FILE).unwrap(), "other");
    assert!(leftovers(&fs).is_empty());
    // 利用者が上書きを選べば書く
    let mut r = req("new", Some(rec));
    r.overwrite_external = true;
    save(&fs, &r, Path::new(MARKERS)).unwrap();
    assert_eq!(fs.get_string(FILE).unwrap(), "new");
}

#[test]
fn hash_only_difference_is_detected() {
    // 大きさと時刻が同じで中身だけが違う (時刻の粗いファイルシステム)
    let (fs, rec) = setup(b"old");
    fs.put(FILE, b"OLD");
    fs.set_modified(FILE, rec.stamp.modified.unwrap());
    let mut r = rec;
    r.stamp.file_id = fs.metadata(Path::new(FILE)).unwrap().file_id;
    let f = save(&fs, &req("new", Some(r)), Path::new(MARKERS)).unwrap_err();
    assert_eq!(f.kind, SaveFailKind::ExternalChanged);
}

#[test]
fn change_just_before_replace_keeps_backup() {
    let (fs, rec) = setup(b"old");
    // 2回目の確かめ (置き換えの直前) の後、置き換えの瞬間に外部で書かれる
    fs.before(Op::Replace, "a.txt", |fs| fs.put(FILE, b"sneaky"));
    let saved = save(&fs, &req("new", Some(rec)), Path::new(MARKERS)).unwrap();
    assert_eq!(fs.get_string(FILE).unwrap(), "new");
    assert_eq!(saved.notes.len(), 1);
    assert_eq!(saved.notes[0].message.id, "save-note-overwrote-external");
    let left = leftovers(&fs);
    assert_eq!(left.len(), 1);
    assert!(left[0].1, "旧版 (.bak) を残す");
    let bak = Path::new(DIR).join(&left[0].0);
    assert_eq!(fs.get_string(bak).unwrap(), "sneaky");
}

#[test]
fn original_missing() {
    let (fs, rec) = setup(b"old");
    fs.remove(Path::new(FILE)).unwrap();
    let f = save(&fs, &req("new", Some(rec)), Path::new(MARKERS)).unwrap_err();
    assert_eq!(f.kind, SaveFailKind::OriginalMissing);
    assert!(fs.get(FILE).is_none());
    let mut r = req("new", Some(rec));
    r.recreate_missing = true;
    save(&fs, &r, Path::new(MARKERS)).unwrap();
    assert_eq!(fs.get_string(FILE).unwrap(), "new");
    // 置き換えの時点で消えていた (ERROR_FILE_NOT_FOUND)
    let (fs, rec) = setup(b"old");
    fs.before(Op::Replace, "a.txt", |fs| {
        fs.remove(Path::new(FILE)).unwrap();
    });
    let mut r = req("new", Some(rec));
    r.overwrite_external = true;
    let f = save(&fs, &r, Path::new(MARKERS)).unwrap_err();
    assert_eq!(f.kind, SaveFailKind::OriginalMissing);
    assert!(leftovers(&fs).is_empty());
}

#[test]
fn readonly_and_exists_and_reserved() {
    let (fs, rec) = setup(b"old");
    fs.set_ro(FILE, true);
    let f = save(&fs, &req("new", Some(rec)), Path::new(MARKERS)).unwrap_err();
    assert_eq!(f.kind, SaveFailKind::ReadOnlyFile);
    let mut r = req("new", Some(rec));
    r.clear_readonly = true;
    save(&fs, &r, Path::new(MARKERS)).unwrap();
    assert_eq!(fs.get_string(FILE).unwrap(), "new");
    assert!(!fs.metadata(Path::new(FILE)).unwrap().readonly);

    // 名前を付けて保存の先にファイルがある
    let f = save(&fs, &req("x", None), Path::new(MARKERS)).unwrap_err();
    assert_eq!(f.kind, SaveFailKind::Exists);
    let mut r = req("x", None);
    r.replace_existing = true;
    save(&fs, &r, Path::new(MARKERS)).unwrap();
    assert_eq!(fs.get_string(FILE).unwrap(), "x");

    if cfg!(windows) {
        let mut r = req("x", None);
        r.path = at("CON.txt");
        let f = save(&fs, &r, Path::new(MARKERS)).unwrap_err();
        assert_eq!(f.message.id, "save-failed-reserved");
    }
}

#[test]
fn new_file_in_missing_folder() {
    let fs = FakeFs::new();
    let mut r = req("x", None);
    r.path = Path::new(DIR).with_file_name("nope").join("a.txt");
    let f = save(&fs, &r, Path::new(MARKERS)).unwrap_err();
    assert_eq!(f.message.id, "save-failed-no-folder");
}

#[test]
fn hard_link_is_written_directly() {
    let (fs, rec) = setup(b"old content");
    fs.set_links(FILE, 2);
    let id = fs.metadata(Path::new(FILE)).unwrap().file_id;
    save(&fs, &req("new", Some(rec)), Path::new(MARKERS)).unwrap();
    assert_eq!(fs.get_string(FILE).unwrap(), "new");
    assert_eq!(
        fs.metadata(Path::new(FILE)).unwrap().file_id,
        id,
        "ID が変わらない"
    );
    assert!(leftovers(&fs).is_empty());
    assert!(fs.names_in(MARKERS).is_empty(), "印を消す");
}

#[test]
fn direct_write_failure_keeps_marker_and_backup() {
    let (fs, rec) = setup(b"old content");
    fs.set_links(FILE, 2);
    fs.inject(
        Fault::once(Op::Write, FsErrorKind::DiskFull)
            .on("a.txt")
            .skip(0),
    );
    // 一時ファイルではなく本体への書き込みだけを失敗させる
    let f = save(&fs, &req("new", Some(rec)), Path::new(MARKERS)).unwrap_err();
    assert_eq!(f.message.id, "save-failed-direct");
    let left = leftovers(&fs);
    assert_eq!(left.len(), 1);
    assert!(left[0].1);
    assert_eq!(fs.names_in(MARKERS).len(), 1);
    // 次の起動で印を見つける
    let items = evo_app::recovery::scan_markers(&fs, Path::new(MARKERS));
    assert_eq!(items.len(), 1);
    match &items[0] {
        evo_core::jobs::RecoveryItem::Marker { state, .. } => {
            assert_eq!(*state, evo_core::jobs::MarkerState::Incomplete);
        }
        _ => panic!(),
    }
}

#[test]
fn backup_failure_stops_direct_write() {
    let (fs, rec) = setup(b"old");
    fs.set_links(FILE, 2);
    fs.inject(Fault::once(Op::Copy, FsErrorKind::DiskFull));
    let f = save(&fs, &req("new", Some(rec)), Path::new(MARKERS)).unwrap_err();
    assert_eq!(f.message.id, "save-failed-backup");
    assert_eq!(fs.get_string(FILE).unwrap(), "old");
    assert!(fs.names_in(MARKERS).is_empty());
}

#[test]
fn unknown_replace_error_falls_back_to_direct() {
    let (fs, rec) = setup(b"old");
    fs.inject(Fault::once(Op::Replace, FsErrorKind::Other));
    save(&fs, &req("new", Some(rec)), Path::new(MARKERS)).unwrap();
    assert_eq!(fs.get_string(FILE).unwrap(), "new");
    assert!(leftovers(&fs).is_empty());
}

#[test]
fn backup_delete_failure_is_success_with_note() {
    let (fs, rec) = setup(b"old");
    fs.inject(Fault::once(Op::Remove, FsErrorKind::Sharing).on(".bak"));
    let s = save(&fs, &req("new", Some(rec)), Path::new(MARKERS)).unwrap();
    assert_eq!(s.notes[0].message.id, "save-note-backup-left");
}

// ---- 読み込み ----

#[test]
fn load_detects_and_records() {
    let fs = FakeFs::new();
    fs.put(at("sj.txt"), b"\x93\xfa\x96\x7b\x8c\xea\x82\xcc\x95\xb6\x8f\xcd\r\n\x82\xa0\x82\xa2\x82\xa4\x82\xa6\x82\xa8\r\n");
    let l = load_simple(&fs, &at("sj.txt"), None).unwrap();
    assert_eq!(l.encoding.name(), "Shift_JIS");
    assert_eq!(
        l.text.to_string_lossless(),
        "日本語の文章\r\nあいうえお\r\n"
    );
    assert_eq!(l.eols.crlf, 2);
    assert_eq!(l.roundtrip_error, None);

    fs.put(at("bom.txt"), b"\xef\xbb\xbfabc");
    let l = load_simple(&fs, &at("bom.txt"), None).unwrap();
    assert!(l.bom);
    assert_eq!(l.text.to_string_lossless(), "abc");
}

#[test]
fn load_errors() {
    let fs = FakeFs::new();
    fs.mkdir(at("dir"));
    let e = |p: &Path| load_simple(&fs, p, None).unwrap_err().unwrap();
    assert_eq!(e(&at("none.txt")), LoadError::NotFound);
    assert_eq!(e(&at("dir")), LoadError::IsDirectory);
    fs.put(at("bin"), &[0u8, 1, 2, 0, 0, 3, 0, 0, 0, 0, 0, 7]);
    let r = LoadRequest {
        path: at("bin"),
        encoding: None,
        hint: None,
        allow_binary: false,
        allow_other_encoding: false,
        reload_from: None,
    };
    assert_eq!(
        load(&fs, &r, &AtomicBool::new(false), &mut ()).unwrap_err(),
        Some(LoadError::Binary)
    );
    fs.inject(Fault::once(Op::OpenRead, FsErrorKind::Sharing));
    assert_eq!(e(&at("bin")), LoadError::Locked);
}

#[test]
fn load_roundtrip_failure_is_reported() {
    let fs = FakeFs::new();
    // 先頭は UTF-8 として正しく、後ろの塊に不正なバイトがある
    let mut data = "あ".repeat(400_000).into_bytes();
    data.extend_from_slice(b"\xff\xfe tail");
    fs.put(at("big.txt"), &data);
    let l = load_simple(&fs, &at("big.txt"), None).unwrap();
    assert_eq!(l.encoding, TextEncoding::Utf8);
    assert_eq!(l.roundtrip_error, Some(1_200_000));
}

#[test]
fn load_aborts_when_changed() {
    let fs = FakeFs::new();
    fs.put(at("big.txt"), &vec![b'a'; 5 << 20]);
    // 2つ目の塊を読む前に外部で書き換わる
    let fs2 = fs.clone();
    struct P(FakeFs, bool);
    impl evo_app::load::LoadProgress for P {
        fn progress(&mut self, _: u64, _: u64, _: Option<Text>) {
            if !self.1 {
                self.1 = true;
                self.0.put(at("big.txt"), b"short");
            }
        }
    }
    let r = LoadRequest {
        path: at("big.txt"),
        encoding: None,
        hint: None,
        allow_binary: false,
        allow_other_encoding: false,
        reload_from: None,
    };
    let e = load(&fs, &r, &AtomicBool::new(false), &mut P(fs2, false)).unwrap_err();
    assert_eq!(e, Some(LoadError::ChangedDuringLoad));
}

#[test]
fn reload_gives_minimal_changes() {
    let fs = FakeFs::new();
    fs.put(FILE, b"a\nB\nc\n");
    let r = LoadRequest {
        path: PathBuf::from(FILE),
        encoding: None,
        hint: None,
        allow_binary: false,
        allow_other_encoding: false,
        reload_from: Some(Text::from_str("a\nb\nc\n")),
    };
    let l = load(&fs, &r, &AtomicBool::new(false), &mut ()).unwrap();
    let cs = l.reload_changes.unwrap();
    let mut t = Text::from_str("a\nb\nc\n");
    cs.apply(&mut t);
    assert_eq!(t.to_string_lossless(), "a\nB\nc\n");
}

/// 名前の長いファイルも保存でき、残ったバックアップから元の名前が分かる。
/// 一時ファイルの名前は元の名前より長いので、名前の長さの上限に近いと作れない。
#[cfg(unix)]
#[test]
fn a_file_with_a_long_name_can_be_saved() {
    let fs = evo_platform::OsFs;
    let base = std::env::var_os("EVO_TMP")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir);
    let dir = base.join(format!("long-name-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    // 80文字の日本語の名前 (UTF-8 で 244 バイト。上限は 255 バイト)
    let path = dir.join(format!("{}.txt", "あ".repeat(80)));
    std::fs::write(&path, "old").unwrap();
    let l = load_simple(&fs, &path, None).unwrap();
    let mut r = req("new", Some(l.record));
    r.path = path.clone();
    let res = save(&fs, &r, &dir);
    let now = std::fs::read_to_string(&path).unwrap();
    let left = evo_app::util::side_file(&path, "bak");
    std::fs::write(&left, "old").unwrap();
    let found = |only| evo_app::recovery::scan_leftovers(&fs, &dir, only);
    let (one, all) = (found(Some(path.as_path())), found(None));
    let _ = std::fs::remove_dir_all(&dir);
    for list in [one, all] {
        assert!(
            matches!(&list[..], [evo_core::jobs::RecoveryItem::Leftover { original, path: p, backup: true }]
                if *original == path && *p == left),
            "{list:?}"
        );
    }
    assert!(res.is_ok(), "{:?}", res.err());
    assert_eq!(now, "new");
}

/// 大文字と小文字だけが違う別のファイルの残りを、このファイルのものとしない。
#[cfg(target_os = "linux")]
#[test]
fn leftovers_of_a_name_with_another_case_are_not_mixed_up() {
    let fs = evo_platform::OsFs;
    let base = std::env::var_os("EVO_TMP")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir);
    let dir = base.join(format!("case-name-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("Makefile");
    std::fs::write(&path, "big").unwrap();
    std::fs::write(evo_app::util::side_file(&dir.join("makefile"), "bak"), "x").unwrap();
    let one = evo_app::recovery::scan_leftovers(&fs, &dir, Some(&path));
    let all = evo_app::recovery::scan_leftovers(&fs, &dir, None);
    let _ = std::fs::remove_dir_all(&dir);
    assert!(one.is_empty(), "{one:?}");
    assert!(
        matches!(&all[..], [evo_core::jobs::RecoveryItem::Leftover { original, .. }]
            if *original == dir.join("makefile")),
        "{all:?}"
    );
}

// ---- 日本語の文字コード (04 §4.2、ADR-0099) ----

fn enc(label: &str) -> TextEncoding {
    TextEncoding::from_label(label).expect("知っている")
}

fn bytes_of(label: &str, s: &str) -> Vec<u8> {
    evo_core::encoding::encode_all(&Text::from_str(s), enc(label), false).expect("表せる")
}

fn request(name: &str) -> LoadRequest {
    LoadRequest {
        path: at(name),
        encoding: None,
        hint: None,
        allow_binary: false,
        allow_other_encoding: false,
        reload_from: None,
    }
}

/// 日本語が、読み込みの塊 (2MB) のどこから始まっていても読める。
#[test]
fn japanese_far_from_the_start_is_decoded() {
    const LINE: &str = "INSERT INTO t VALUES (1, 'abc');\r\n";
    let fs = FakeFs::new();
    let tail = "-- 日本語のコメントです。ここから先に本文があります。\r\n";
    // 塊の中ほど、塊の境目のすぐ前、最後の1文字だけ
    for size in [
        100_000,
        (2 << 20) - 5,
        (2 << 20) - 1,
        3 << 20,
        (4 << 20) - 2,
    ] {
        let mut head = LINE.repeat(size / LINE.len() + 1);
        head.truncate(size);
        for label in ["utf-8", "shift_jis", "euc-jp", "iso-2022-jp"] {
            let want = format!("{head}{tail}{LINE}");
            let data = bytes_of(label, &want);
            fs.put(at("late.sql"), &data);
            let l = load(&fs, &request("late.sql"), &AtomicBool::new(false), &mut ()).unwrap();
            assert_eq!(l.encoding, enc(label), "{size}");
            assert_eq!(l.roundtrip_error, None, "{size} {label}");
            assert!(l.text.to_string_lossless() == want, "{size} {label}");
            assert_eq!(l.eols.crlf + l.eols.lf, want.matches('\n').count());
        }
    }
    // 終わりまで ASCII だけなら UTF-8
    fs.put(at("ascii.txt"), &vec![b'a'; 5 << 20]);
    let l = load_simple(&fs, &at("ascii.txt"), None).unwrap();
    assert_eq!(l.encoding, TextEncoding::Utf8);
    assert_eq!(l.text.len_bytes(), 5 << 20);
}

/// はっきりしないときは、候補とその読み方を付けて尋ねる。後ろの塊で分かったときも同じ。
#[test]
fn unclear_encodings_are_asked_with_previews() {
    let fs = FakeFs::new();
    let ask = |name: &str| match load(&fs, &request(name), &AtomicBool::new(false), &mut ()) {
        Err(Some(LoadError::ConfirmEncoding(list))) => list,
        r => panic!("{r:?}"),
    };
    fs.put(at("short.txt"), &bytes_of("euc-jp", "氏名\n"));
    let list = ask("short.txt");
    assert_eq!(list[0], (enc("euc-jp"), "氏名".to_owned()));
    let mut data = vec![b'a'; 3 << 20];
    data.extend(bytes_of("euc-jp", "\n氏名\n"));
    fs.put(at("late.txt"), &data);
    assert_eq!(ask("late.txt")[0], (enc("euc-jp"), "氏名".to_owned()));
    // 検索などの尋ねられない場面では、日本語として読む
    for name in ["short.txt", "late.txt"] {
        let l = load_simple(&fs, &at(name), None).unwrap();
        assert!(l.text.to_string_lossless().ends_with("氏名\n"), "{name}");
    }
}

/// 開いている間に、ほかの道具が文字コードを変えたファイルの読み直し。
#[test]
fn reload_follows_a_changed_encoding() {
    let fs = FakeFs::new();
    let s = "設定の説明です。\n名前と住所を書きます。\n";
    for was in ["shift_jis", "euc-jp", "utf-8"] {
        for now in ["utf-8", "shift_jis", "euc-jp", "utf-16le"] {
            fs.put(FILE, &bytes_of(now, s));
            let mut r = request("a.txt");
            r.hint = Some(enc(was));
            r.allow_binary = true;
            r.allow_other_encoding = true;
            r.reload_from = Some(Text::from_str(s));
            let l = load(&fs, &r, &AtomicBool::new(false), &mut ()).unwrap();
            assert_eq!(l.encoding, enc(now), "{was} だったもの");
            assert_eq!(l.text.to_string_lossless(), s);
        }
    }
    // 判定では決まらない短いものは、前の文字コードのまま
    fs.put(FILE, &bytes_of("euc-jp", "氏名\n"));
    let l = load_simple(&fs, &at("a.txt"), Some(enc("euc-jp"))).unwrap();
    assert_eq!(l.text.to_string_lossless(), "氏名\n");
}

/// 外字のある Shift_JIS を編集して保存しても、ほかのバイトが変わらない。
#[test]
fn user_defined_characters_are_editable() {
    let mut data = bytes_of("shift_jis", "氏名: ");
    data.extend(b"\xF0\x40\xF9\xFC");
    data.extend(bytes_of("shift_jis", "田さん\r\n"));
    let (fs, rec) = setup(&data);
    let l = load_simple(&fs, &at("a.txt"), None).unwrap();
    assert_eq!(l.roundtrip_error, None);
    let mut text = l.text.clone();
    text.insert(text.len_bytes(), "追記\r\n");
    let mut r = req("", Some(rec));
    r.text = text;
    r.encoding = l.encoding;
    save(&fs, &r, Path::new(MARKERS)).unwrap();
    data.extend(bytes_of("shift_jis", "追記\r\n"));
    assert_eq!(fs.get(FILE), Some(data));
}

/// 「髙」などを、既定と違う番号 (NEC 選定 IBM 拡張文字など) で書いたファイル (ADR-0103)。
#[test]
fn characters_with_another_code_are_editable() {
    let mut data = bytes_of("shift_jis", "氏名: ");
    data.extend(b"\xEE\xE0"); // 髙
    data.extend(bytes_of("shift_jis", "橋さん、"));
    data.extend(b"\xED\x95"); // 﨑
    data.extend(bytes_of("shift_jis", "山さん\r\n"));
    let (fs, rec) = setup(&data);
    let l = load_simple(&fs, &at("a.txt"), None).unwrap();
    assert!(l.is_faithful());
    assert_eq!(l.encoding, enc("shift_jis"));
    assert_eq!(l.text.to_string_lossless(), "氏名: 髙橋さん、﨑山さん\r\n");
    let mut r = req("", Some(rec));
    r.text = l.text.clone();
    r.encoding = l.encoding;
    // 何も変えなければ同じバイト列。足した文字も、ファイルと同じ番号
    let rec = save(&fs, &r, Path::new(MARKERS)).unwrap().record;
    assert_eq!(fs.get(FILE), Some(data.clone()));
    r.text.insert(r.text.len_bytes(), "髙\r\n");
    r.record = Some(rec);
    save(&fs, &r, Path::new(MARKERS)).unwrap();
    data.extend(b"\xEE\xE0\r\n");
    assert_eq!(fs.get(FILE), Some(data));
}

/// 塊の境目に当たっても、番号の混ざったものを見落とさない。
#[test]
fn mixed_codes_are_found_across_chunks() {
    let fs = FakeFs::new();
    for pad in 0..4 {
        let mut data = b"\xEE\xE0\n".to_vec();
        data.extend(std::iter::repeat_n(b'a', (1 << 20) - 3 - pad));
        let at_text = "髙\n".len() + (1 << 20) - 3 - pad;
        data.extend(b"\xFB\xFC\n");
        fs.put(FILE, &data);
        let l = load_simple(&fs, &at("a.txt"), Some(enc("shift_jis"))).unwrap();
        assert_eq!(l.roundtrip_error, None);
        assert_eq!(l.mixed_codes, Some(at_text), "{pad}");
        assert!(!l.is_faithful());
    }
}
