//! 子プロセスの起動 (06 §2 の `ProcessSpawner`、06 §6.3、ADR-0057)。
//!
//! LSP のサーバーと外部の git (v0.5) が使う。v0.4.1 では試験だけが使う。
//! - 実行ファイルは絶対パスで受け取る。名前から探すときは [`find_program`] を使い、作業フォルダと
//!   相対のパスの項目は探さない (NFR-307)。
//! - 標準入出力は管でつなぐ。Windows ではコンソールの窓を出さない。
//! - Windows ではジョブオブジェクトに入れ、エディタが落ちても子が残らないようにする。
//!   Linux ではプロセスグループを分け、止めるときはグループごと止める。
//! - 信頼していないワークスペースで起動しない判断は、呼ぶ側 (Core) が行う (NFR-302)。

use std::ffi::{OsStr, OsString};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};

/// 起動するコマンド。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ProcessCommand {
    /// 実行ファイルの絶対パス
    pub program: PathBuf,
    /// 引数
    pub args: Vec<OsString>,
    /// 作業フォルダ (`None` ならエディタと同じ)
    pub cwd: Option<PathBuf>,
    /// 足す環境変数 (同じ名前なら置き換える)
    pub env: Vec<(OsString, OsString)>,
    /// 引き継がない環境変数 (`env` で足すものが先)
    pub env_remove: Vec<OsString>,
    /// Windows で、引用符を付け直さずに `args` の後ろへそのまま足す文字列 (06 §6.3.1)。
    /// ほかの OS では使わない
    pub raw_args: Option<OsString>,
    /// 標準エラー出力を、標準出力と同じ管につなぐ (出た順に読める。`take_stderr` は `None`)
    pub merge_output: bool,
    /// 孫までまとめて止められるようにする。[`ChildProcess::kill`] は、子が終わった後でも、
    /// 残っている孫を止める
    pub tree: bool,
}

impl ProcessCommand {
    /// 作る。
    pub fn new(program: impl Into<PathBuf>) -> Self {
        Self {
            program: program.into(),
            ..Self::default()
        }
    }

    /// 引数を足す。
    pub fn arg(mut self, a: impl Into<OsString>) -> Self {
        self.args.push(a.into());
        self
    }

    /// 作業フォルダを決める。
    pub fn cwd(mut self, dir: impl Into<PathBuf>) -> Self {
        self.cwd = Some(dir.into());
        self
    }
}

/// 動いている子プロセス。捨てると止める。
pub trait ChildProcess: Send + std::fmt::Debug {
    /// 子の標準入力 (一度だけ取れる)。閉じると子に入力の終わりが届く。
    fn take_stdin(&mut self) -> Option<Box<dyn Write + Send>>;
    /// 子の標準出力 (一度だけ取れる)。
    fn take_stdout(&mut self) -> Option<Box<dyn Read + Send>>;
    /// 子の標準エラー出力 (一度だけ取れる)。
    fn take_stderr(&mut self) -> Option<Box<dyn Read + Send>>;
    /// プロセスの番号。
    fn id(&self) -> u32;
    /// 終わっていれば終了コード (シグナルで終わったなどで分からなければ `Some(None)`)。
    fn try_wait(&mut self) -> io::Result<Option<Option<i32>>>;
    /// 終わるまで待つ。
    fn wait(&mut self) -> io::Result<Option<i32>>;
    /// 止める (Linux ではプロセスグループごと)。
    fn kill(&mut self) -> io::Result<()>;
}

/// 起こしただけで終わりを待たない子プロセスを、裏で片付ける。
pub(crate) fn reap(mut child: std::process::Child) {
    // スレッドを起こせなければ片付かないだけで、子プロセスは動き続けるので、失敗は見ない
    let _ = std::thread::Builder::new()
        .name("evo-reap".into())
        .spawn(move || child.wait());
}

/// 確かめたインストーラーを動かし、終わるまで待つ (06 §6.9、ADR-0110)。返すのは終了コード。
///
/// [`OsProcessSpawner`] を使わないのは、エディタを閉じたときに巻き添えで止めないため。
/// 入れ替えの途中で止まると、実行ファイルがなくなる。
pub fn run_setup(program: &Path, args: &[&str]) -> io::Result<Option<i32>> {
    let status = Command::new(program)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()?;
    Ok(status.code())
}

/// 子プロセスを起こす。
pub trait ProcessSpawner: Send + Sync {
    /// 起動する。`cmd.program` が絶対パスでなければ断る。
    fn spawn(&self, cmd: &ProcessCommand) -> io::Result<Box<dyn ChildProcess>>;
}

/// 名前から実行ファイルを探し、絶対パスにする (06 §6.3)。
///
/// `path_var` は環境変数 PATH の値。相対のパスの項目と、作業フォルダは探さない。
/// Windows では PATHEXT (なければ `.COM;.EXE;.BAT;.CMD`) の拡張子を順に試す。
/// `name` が区切りを含むときは、絶対パスで、ファイルがあるときだけ返す。
pub fn find_program(name: &OsStr, path_var: Option<&OsStr>) -> Option<PathBuf> {
    let p = Path::new(name);
    if p.components().count() != 1 {
        return (p.is_absolute() && p.is_file()).then(|| p.to_path_buf());
    }
    let exts: Vec<OsString> = if cfg!(windows) {
        let has_ext = p.extension().is_some();
        let list = std::env::var_os("PATHEXT")
            .map(|v| v.to_string_lossy().into_owned())
            .unwrap_or_else(|| ".COM;.EXE;.BAT;.CMD".to_string());
        let mut v: Vec<OsString> = Vec::new();
        if has_ext {
            v.push(OsString::new());
        }
        v.extend(
            list.split(';')
                .filter(|e| !e.is_empty())
                .map(|e| OsString::from(e.to_ascii_lowercase())),
        );
        v
    } else {
        vec![OsString::new()]
    };
    for dir in std::env::split_paths(path_var?) {
        if !dir.is_absolute() {
            continue;
        }
        for e in &exts {
            let mut file = name.to_os_string();
            file.push(e);
            let cand = dir.join(&file);
            #[cfg(target_os = "macos")]
            if crate::mac::is_empty_shim(&cand) {
                continue;
            }
            if cand.is_file() {
                return Some(cand);
            }
        }
    }
    None
}

/// OS の子プロセスを起こす。
#[derive(Debug, Default)]
pub struct OsProcessSpawner {
    #[cfg(windows)]
    job: std::sync::OnceLock<Option<crate::win::job::Job>>,
}

impl OsProcessSpawner {
    /// 作る。
    pub fn new() -> Self {
        Self::default()
    }
}

impl ProcessSpawner for OsProcessSpawner {
    fn spawn(&self, cmd: &ProcessCommand) -> io::Result<Box<dyn ChildProcess>> {
        if !cmd.program.is_absolute() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "実行ファイルは絶対パスで渡す",
            ));
        }
        let mut c = Command::new(&cmd.program);
        c.args(&cmd.args).stdin(Stdio::piped());
        let merged = if cmd.merge_output {
            let (r, w) = io::pipe()?;
            c.stdout(w.try_clone()?).stderr(w);
            Some(r)
        } else {
            c.stdout(Stdio::piped()).stderr(Stdio::piped());
            None
        };
        if let Some(d) = &cmd.cwd {
            c.current_dir(d);
        }
        for k in &cmd.env_remove {
            c.env_remove(k);
        }
        for (k, v) in &cmd.env {
            c.env(k, v);
        }
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            use windows_sys::Win32::System::Threading::{CREATE_NO_WINDOW, CREATE_SUSPENDED};
            // コンソールの窓を出さない。止めたまま起こし、ジョブオブジェクトに入れてから動かす。
            // 先に動くと、入れる前に生まれた孫が、ジョブオブジェクトの外に残る (06 §6.3)
            c.creation_flags(CREATE_NO_WINDOW | CREATE_SUSPENDED);
            if let Some(raw) = &cmd.raw_args {
                c.raw_arg(raw);
            }
        }
        #[cfg(unix)]
        {
            use std::os::unix::process::CommandExt;
            // 自分のプロセスグループにして、止めるときに孫まで届くようにする
            c.process_group(0);
        }
        #[cfg_attr(not(windows), expect(unused_mut, reason = "Windows だけで止める"))]
        let mut child = c.spawn()?;
        // 管の書く側を持ち続けると、読む側に終わりが届かない
        drop(c);
        #[cfg(windows)]
        let own = if cmd.tree {
            use std::os::windows::io::AsRawHandle;
            // 子だけのジョブオブジェクト。閉じると、孫も止まる
            crate::win::job::Job::kill_on_close().filter(|j| j.assign(child.as_raw_handle()))
        } else {
            None
        };
        #[cfg(windows)]
        if own.is_none() {
            use std::os::windows::io::AsRawHandle;
            let job = self.job.get_or_init(crate::win::job::Job::kill_on_close);
            match job {
                Some(j) => {
                    if !j.assign(child.as_raw_handle()) {
                        log::warn!("子プロセスをジョブオブジェクトに入れられない");
                    }
                }
                None => log::warn!("ジョブオブジェクトを作れない"),
            }
        }
        #[cfg(windows)]
        if let Err(e) = crate::win::process::resume(&child) {
            // 止まったままの子を残さない
            let _ = child.kill();
            let _ = child.wait();
            return Err(e);
        }
        Ok(Box::new(OsChild {
            child,
            merged,
            #[cfg(unix)]
            tree: cmd.tree,
            #[cfg(windows)]
            own,
        }))
    }
}

#[derive(Debug)]
struct OsChild {
    child: Child,
    /// 標準出力と標準エラー出力をまとめた管
    merged: Option<io::PipeReader>,
    /// 子が終わった後でも、残っている孫を止める
    #[cfg(unix)]
    tree: bool,
    /// この子と孫だけのジョブオブジェクト
    #[cfg(windows)]
    own: Option<crate::win::job::Job>,
}

impl ChildProcess for OsChild {
    fn take_stdin(&mut self) -> Option<Box<dyn Write + Send>> {
        self.child
            .stdin
            .take()
            .map(|s| Box::new(s) as Box<dyn Write + Send>)
    }

    fn take_stdout(&mut self) -> Option<Box<dyn Read + Send>> {
        if let Some(r) = self.merged.take() {
            return Some(Box::new(r));
        }
        self.child
            .stdout
            .take()
            .map(|s| Box::new(s) as Box<dyn Read + Send>)
    }

    fn take_stderr(&mut self) -> Option<Box<dyn Read + Send>> {
        self.child
            .stderr
            .take()
            .map(|s| Box::new(s) as Box<dyn Read + Send>)
    }

    fn id(&self) -> u32 {
        self.child.id()
    }

    fn try_wait(&mut self) -> io::Result<Option<Option<i32>>> {
        Ok(self.child.try_wait()?.map(|s| s.code()))
    }

    fn wait(&mut self) -> io::Result<Option<i32>> {
        Ok(self.child.wait()?.code())
    }

    fn kill(&mut self) -> io::Result<()> {
        // ジョブオブジェクトを閉じると、子と孫がまとめて止まる
        #[cfg(windows)]
        drop(self.own.take());
        #[cfg(unix)]
        if std::mem::take(&mut self.tree) {
            // 子が先に終わっていても、孫が残っていればグループは残っている。番号は子のもの
            // なので、使い回されていないうちに1回だけ送る
            crate::unix_sys::kill_group(self.child.id());
        }
        if self.child.try_wait()?.is_some() {
            return Ok(());
        }
        #[cfg(unix)]
        crate::unix_sys::kill_group(self.child.id());
        match self.child.kill() {
            Err(e) if e.kind() != io::ErrorKind::InvalidInput => Err(e),
            _ => Ok(()),
        }
    }
}

impl Drop for OsChild {
    fn drop(&mut self) {
        let _ = self.kill();
        let _ = self.child.wait();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 標準入力をそのまま返すコマンド。
    fn echo_command() -> ProcessCommand {
        let path = std::env::var_os("PATH");
        if cfg!(windows) {
            let cmd = find_program(OsStr::new("cmd"), path.as_deref()).expect("cmd がある");
            ProcessCommand::new(cmd).arg("/d").arg("/c").arg("more")
        } else {
            ProcessCommand::new(
                find_program(OsStr::new("cat"), path.as_deref()).expect("cat がある"),
            )
        }
    }

    #[test]
    fn pipes_stdin_to_stdout() {
        let sp = OsProcessSpawner::new();
        let mut child = sp.spawn(&echo_command()).expect("起動できる");
        let mut input = child.take_stdin().expect("入力");
        let mut output = child.take_stdout().expect("出力");
        input.write_all(b"hello\n").expect("書ける");
        drop(input);
        let mut s = String::new();
        output.read_to_string(&mut s).expect("読める");
        assert!(s.contains("hello"), "{s:?}");
        assert_eq!(child.wait().expect("待てる"), Some(0));
    }

    #[test]
    fn kill_stops_a_waiting_child() {
        let sp = OsProcessSpawner::new();
        let mut child = sp.spawn(&echo_command()).expect("起動できる");
        // 入力を開いたままなので、子は待ち続ける
        let _input = child.take_stdin();
        assert!(child.try_wait().expect("問い合わせ").is_none());
        child.kill().expect("止められる");
        child.wait().expect("待てる");
        assert!(child.try_wait().expect("問い合わせ").is_some());
    }

    /// シェルで1行を動かすコマンド。
    fn shell(line: &str) -> ProcessCommand {
        let path = std::env::var_os("PATH");
        if cfg!(windows) {
            let cmd = find_program(OsStr::new("cmd"), path.as_deref()).expect("cmd がある");
            ProcessCommand {
                raw_args: Some(format!("/d /s /c \"{line}\"").into()),
                ..ProcessCommand::new(cmd)
            }
        } else {
            ProcessCommand::new("/bin/sh").arg("-c").arg(line)
        }
    }

    /// 標準出力と標準エラー出力が、出た順に1つの管へ届く (06 §6.3.1)。
    #[test]
    fn merged_output_keeps_the_order() {
        let sp = OsProcessSpawner::new();
        let mut cmd = shell("echo \"a b\"&& echo two 1>&2&& echo three");
        cmd.merge_output = true;
        let mut child = sp.spawn(&cmd).expect("起動できる");
        assert!(child.take_stderr().is_none());
        let mut s = String::new();
        let mut out = child.take_stdout().expect("出力");
        out.read_to_string(&mut s).expect("読める");
        let lines: Vec<&str> = s.lines().map(str::trim_end).collect();
        // cmd の echo は引用符も出す
        let first = if cfg!(windows) { "\"a b\"" } else { "a b" };
        assert_eq!(lines, [first, "two", "three"]);
        assert_eq!(child.wait().expect("待てる"), Some(0));
    }

    /// 子が終わった後に残った孫も止まる。止まれば、孫の持つ管が閉じて読み終わる。
    #[cfg(unix)]
    #[test]
    fn a_grandchild_left_behind_is_killed() {
        let sp = OsProcessSpawner::new();
        let mut cmd = shell("sleep 60 & echo started");
        cmd.tree = true;
        let mut child = sp.spawn(&cmd).expect("起動できる");
        let mut out = child.take_stdout().expect("出力");
        assert_eq!(child.wait().expect("待てる"), Some(0));
        child.kill().expect("止められる");
        let t = std::time::Instant::now();
        let mut s = String::new();
        out.read_to_string(&mut s).expect("読める");
        assert_eq!(s, "started\n");
        assert!(t.elapsed() < std::time::Duration::from_secs(30));
    }

    /// 起きてすぐに孫を起こして終わる子でも、孫がジョブオブジェクトに入っていて止まる (06 §6.3)。
    #[cfg(windows)]
    #[test]
    fn a_grandchild_left_behind_is_killed() {
        let sp = OsProcessSpawner::new();
        let mut cmd = shell("start /b ping -n 60 127.0.0.1 & echo started");
        cmd.tree = true;
        let mut child = sp.spawn(&cmd).expect("起動できる");
        let mut out = child.take_stdout().expect("出力");
        assert_eq!(child.wait().expect("待てる"), Some(0));
        child.kill().expect("止められる");
        let t = std::time::Instant::now();
        let mut s = Vec::new();
        out.read_to_end(&mut s).expect("読める");
        assert!(String::from_utf8_lossy_owned(s).contains("started"));
        assert!(t.elapsed() < std::time::Duration::from_secs(30));
    }

    #[test]
    fn relative_program_is_refused() {
        let sp = OsProcessSpawner::new();
        let e = sp
            .spawn(&ProcessCommand::new("cat"))
            .expect_err("相対のパスは断る");
        assert_eq!(e.kind(), io::ErrorKind::InvalidInput);
    }

    #[test]
    fn find_program_skips_relative_entries() {
        let base = std::env::var_os("EVO_TMP")
            .map_or_else(std::env::temp_dir, PathBuf::from)
            .join(format!("evo-find-program-{}", std::process::id()));
        let bin = base.join("bin");
        std::fs::create_dir_all(&bin).expect("作れる");
        let name = if cfg!(windows) {
            "evo-tool.exe"
        } else {
            "evo-tool"
        };
        std::fs::write(bin.join(name), b"").expect("書ける");
        // 相対の項目は探さない
        let rel = std::env::join_paths([Path::new("bin")]).expect("つなげる");
        assert_eq!(find_program(OsStr::new("evo-tool"), Some(&rel)), None);
        // 絶対の項目は探す
        let abs = std::env::join_paths([bin.as_path()]).expect("つなげる");
        assert_eq!(
            find_program(OsStr::new("evo-tool"), Some(&abs)),
            Some(bin.join(name))
        );
        // 区切りを含む名前は、絶対パスのときだけ
        assert_eq!(
            find_program(bin.join(name).as_os_str(), None),
            Some(bin.join(name))
        );
        assert_eq!(find_program(OsStr::new("bin/evo-tool"), Some(&abs)), None);
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn removed_variables_are_not_inherited() {
        let name = if cfg!(windows) { "USERPROFILE" } else { "HOME" };
        let show = if cfg!(windows) {
            "echo [%USERPROFILE%]"
        } else {
            "echo [${HOME-none}]"
        };
        let mut cmd = shell(show);
        // Windows では、捨てると子も止まるので、読み終わるまで持つ
        let sp = OsProcessSpawner::new();
        let run = |cmd: &ProcessCommand| {
            let mut child = sp.spawn(cmd).expect("起動できる");
            let mut s = String::new();
            let mut out = child.take_stdout().expect("出力");
            out.read_to_string(&mut s).expect("読める");
            let _ = child.wait();
            s
        };
        let value = std::env::var(name).expect("値がある");
        assert!(run(&cmd).contains(&value));
        cmd.env_remove.push(name.into());
        assert!(!run(&cmd).contains(&value));
    }
}
