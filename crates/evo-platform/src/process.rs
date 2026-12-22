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
        c.args(&cmd.args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        if let Some(d) = &cmd.cwd {
            c.current_dir(d);
        }
        for (k, v) in &cmd.env {
            c.env(k, v);
        }
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            // コンソールの窓を出さない
            c.creation_flags(windows_sys::Win32::System::Threading::CREATE_NO_WINDOW);
        }
        #[cfg(unix)]
        {
            use std::os::unix::process::CommandExt;
            // 自分のプロセスグループにして、止めるときに孫まで届くようにする
            c.process_group(0);
        }
        let child = c.spawn()?;
        #[cfg(windows)]
        {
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
        Ok(Box::new(OsChild { child }))
    }
}

#[derive(Debug)]
struct OsChild {
    child: Child,
}

impl ChildProcess for OsChild {
    fn take_stdin(&mut self) -> Option<Box<dyn Write + Send>> {
        self.child
            .stdin
            .take()
            .map(|s| Box::new(s) as Box<dyn Write + Send>)
    }

    fn take_stdout(&mut self) -> Option<Box<dyn Read + Send>> {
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
}
