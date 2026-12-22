//! 裏の処理が途中で落ちたときの試験 (05 §6.2、ADR-0090)。本物のスレッドで動かす。

use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use evo_app::ui::{Capabilities, CommandRequest, Event, Host, Invoker};
use evo_app::{App, AppOptions, Settings};
use evo_platform::Dirs;
use evo_testkit::{FakeFs, Op};

fn base(name: &str) -> PathBuf {
    if cfg!(windows) {
        PathBuf::from("C:\\").join(name)
    } else {
        PathBuf::from("/").join(name)
    }
}

fn app(fs: &FakeFs) -> App {
    for d in ["w", "config", "local"] {
        fs.mkdir(base(d));
    }
    App::new(AppOptions {
        fs: Arc::new(fs.clone()),
        dirs: Dirs::at(base("config"), base("local")),
        settings: Settings::default(),
        binds: Vec::new(),
        warnings: Vec::new(),
        capabilities: Capabilities::default(),
        clock: Box::new(Instant::now),
    })
}

/// 動いているジョブがなくなるまで回す。
fn settle(app: &mut App) {
    let end = Instant::now() + Duration::from_secs(10);
    loop {
        let _ = app.handle(Vec::new());
        if app.running_jobs() == 0 {
            return;
        }
        assert!(Instant::now() < end, "終わらないジョブがある");
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn notices(app: &mut App) -> Vec<String> {
    app.shell()
        .notice
        .iter()
        .map(|n| n.message.id.clone())
        .collect()
}

#[test]
fn a_crashed_load_is_reported_and_can_be_retried() {
    let fs = FakeFs::new();
    let mut a = app(&fs);
    let file = base("w").join("a.txt");
    fs.put(&file, b"hello");
    fs.before(Op::OpenRead, "a.txt", |_| panic!("試験"));
    let _ = a.handle(vec![App::open_event(&file, None, false, None)]);
    settle(&mut a);
    assert!(!notices(&mut a).is_empty(), "失敗を知らせる");
    let d = a.core().main_document();
    assert!(!a.core().document(d).unwrap().is_loading());
    // 次は開ける
    let _ = a.handle(vec![App::open_event(&file, None, false, None)]);
    settle(&mut a);
    let d = a.core().main_document();
    assert_eq!(
        a.core().document(d).unwrap().text.to_string_lossless(),
        "hello"
    );
}

#[test]
fn a_crashed_save_keeps_the_text_and_can_be_retried() {
    let fs = FakeFs::new();
    let mut a = app(&fs);
    let file = base("w").join("a.txt");
    fs.put(&file, b"hello");
    let _ = a.handle(vec![App::open_event(&file, None, false, None)]);
    settle(&mut a);
    let _ = a.handle(vec![Event::Ime(evo_app::ui::ImeEvent::Commit {
        text: "x".into(),
    })]);
    settle(&mut a);
    fs.before(Op::CreateNew, "", |_| panic!("試験"));
    let save = || Event::Command(CommandRequest::user("file.save", Invoker::Key));
    let _ = a.handle(vec![save()]);
    settle(&mut a);
    assert_eq!(notices(&mut a), ["save-failed-broken"]);
    let _ = a.handle(vec![save()]);
    settle(&mut a);
    let d = a.core().main_document();
    assert!(!a.core().document(d).unwrap().is_modified());
    assert_eq!(fs.get_string(&file).as_deref(), Some("xhello"));
}

/// まとめてのファイルの操作は、1つが落ちずに失敗しても次へ進み、Ctrl+K Q の後は残りをやめる
/// (05 §2.7.1、ADR-0090)。
#[test]
fn file_operations_stop_between_items() {
    use std::sync::mpsc::channel;
    let fs = FakeFs::new();
    let mut a = app(&fs);
    let w = base("w");
    for n in ["a", "b", "c"] {
        fs.put(w.join(n), n.as_bytes());
    }
    let cmd = |id: &str| Event::Command(CommandRequest::user(id, Invoker::Palette));
    let open = CommandRequest::user("file.open_folder", Invoker::External).with_args(
        evo_app::ui::Value::object([("path", evo_app::ui::Value::from(&*w.to_string_lossy()))]),
    );
    let _ = a.handle(vec![Event::Command(open)]);
    settle(&mut a);
    let _ = a.handle(vec![cmd("tree.mark_all"), cmd("tree.delete")]);
    // 1つ目を送っている間に、やめると頼む
    let (at_first, reached) = channel();
    let (go, wait) = channel::<()>();
    let wait = std::sync::Mutex::new(wait);
    fs.before(Op::Trash, "a", move |_| {
        let _ = at_first.send(());
        let _ = wait.lock().unwrap().recv();
    });
    let _ = a.handle(vec![cmd("confirm.accept")]);
    reached.recv_timeout(Duration::from_secs(10)).unwrap();
    let _ = a.handle(vec![cmd("tree.stop")]);
    go.send(()).unwrap();
    // 取り消したジョブは数に入らないので、知らせが出るまで回す
    let end = Instant::now() + Duration::from_secs(10);
    while notices(&mut a) != ["notice-tree-stopped"] {
        assert!(Instant::now() < end, "{:?}", notices(&mut a));
        let _ = a.handle(Vec::new());
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(fs.trashed(), vec![w.join("a")]);
}
