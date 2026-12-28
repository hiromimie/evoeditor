//! ジョブの実行 (05 §6.2、ADR-0035)。ジョブごとにスレッドを起こし、結果をイベントで返す。

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Sender;
use std::time::{Duration, Instant};

use evo_core::jobs::{
    DiffResult, DiffSource, ExternalState, FileRecord, JobKind, JobOutcome, JobRequest, LoadError,
    ReplaceAllError, ServiceEvent,
};
use evo_core::search::{MATCH_CAP, Matches};
use evo_platform::{FileSystem, FsErrorKind, ProcessIdentity};
use evo_text::Text;
use evo_ui::Message;

use crate::load::{LoadProgress, load, load_simple};
use crate::recovery::scan_leftovers;
use crate::util::{hash_file, same_stamp, stamp};

/// ジョブに渡す環境。
#[derive(Clone)]
pub struct JobEnv {
    /// ファイルシステム
    pub fs: Arc<dyn FileSystem>,
    /// 「保存中」の印の場所
    pub markers: PathBuf,
    /// 「開いている」印
    pub marks: Arc<crate::swap::OpenMarks>,
    /// ローカルの履歴の場所 (v0.4.8。ADR-0065)
    pub history: PathBuf,
    /// 設定の場所 (信頼の一覧を書く。06 §6.6)
    pub config: PathBuf,
    /// Git のグローバルの除外を読む (試験では外す)
    pub global_ignores: bool,
    /// PC の git (最初に使うときに探す。v0.5。ADR-0069)
    pub git: Arc<GitSlot>,
    /// 更新 (v0.5。ADR-0070)
    pub update: Arc<crate::update::UpdateService>,
    /// GitHub のサインイン (v0.5。ADR-0071)
    pub github: Arc<crate::github::GithubService>,
    /// evoeditor 自身の実行ファイル (v0.6.3)
    pub self_exe: Option<PathBuf>,
    /// タスクと外部コマンドを起こす手段 (v0.6.16)
    pub runner: Arc<dyn evo_platform::ProcessSpawner>,
    /// 標準入力 (v0.6.16)
    pub stdin: crate::stdin::StdinSlot,
    /// このプロセス
    pub me: ProcessIdentity,
    /// 結果の送り先
    pub tx: Sender<ServiceEvent>,
    /// ループを起こす
    pub wake: Arc<dyn Fn() + Send + Sync>,
}

impl std::fmt::Debug for JobEnv {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("JobEnv")
            .field("markers", &self.markers)
            .finish()
    }
}

/// PC の git を最初に使うときに探して覚える (起動の時間に響かないよう、ジョブの中で探す)。
pub struct GitSlot {
    path: String,
    spawner: Arc<dyn evo_platform::ProcessSpawner>,
    found: std::sync::OnceLock<Result<evo_vcs::Git, evo_vcs::Missing>>,
}

impl std::fmt::Debug for GitSlot {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("GitSlot").field("path", &self.path).finish()
    }
}

impl GitSlot {
    /// 作る。`path` は設定の `git.path` (空なら PATH から探す)。
    pub fn new(path: String, spawner: Arc<dyn evo_platform::ProcessSpawner>) -> Self {
        Self {
            path,
            spawner,
            found: std::sync::OnceLock::new(),
        }
    }

    /// git を探す (2回目からは覚えたもの)。
    pub fn get(&self) -> Result<&evo_vcs::Git, &evo_vcs::Missing> {
        self.found
            .get_or_init(|| {
                let setting = (!self.path.is_empty()).then(|| Path::new(&self.path));
                evo_vcs::Git::locate(
                    setting,
                    std::env::var_os("PATH").as_deref(),
                    self.spawner.clone(),
                )
                .map(|g| g.with_text_decoder(crate::git::output_text))
            })
            .as_ref()
    }
}

struct Progress<'a> {
    env: &'a JobEnv,
    req: &'a JobRequest,
}

impl LoadProgress for Progress<'_> {
    fn progress(&mut self, done: u64, total: u64, preview: Option<Text>) {
        let _ = self.env.tx.send(ServiceEvent::Progress {
            id: self.req.id,
            doc: self.req.doc,
            done,
            total,
            preview,
        });
        (self.env.wake)();
    }
}

/// ジョブのスレッドの名前の始まり。
const THREAD_PREFIX: &str = "evo-job-";

/// ジョブの中で手伝いのスレッドを起こすときの名前。
pub(crate) fn helper_name(what: &str, n: usize) -> String {
    format!("{THREAD_PREFIX}{what}-{n}")
}

/// ジョブをスレッドで実行する。途中で落ちても、スレッドを起こせなくても、結果を1つ返す
/// (05 §6.2、ADR-0090)。
pub fn spawn(env: JobEnv, req: JobRequest, cancel: Arc<AtomicBool>) {
    let shared = Arc::new((env, req));
    let own = shared.clone();
    let r = std::thread::Builder::new()
        .name(format!("{THREAD_PREFIX}{}", shared.1.id.0))
        .spawn(move || {
            let (env, req) = &*own;
            let outcome = run_guarded(env, req, &cancel);
            finish(env, req, outcome);
        });
    if let Err(e) = r {
        log::error!("ジョブのスレッドを起こせない: {e}");
        let (env, req) = &*shared;
        let outcome = give_up(env, req, &e.to_string());
        finish(env, req, outcome);
    }
}

/// ジョブを実行する。途中で落ちたら、その種類の失敗にする。
pub fn run_guarded(env: &JobEnv, req: &JobRequest, cancel: &AtomicBool) -> JobOutcome {
    use std::panic::{AssertUnwindSafe, catch_unwind};
    catch_unwind(AssertUnwindSafe(|| run(env, req, cancel))).unwrap_or_else(|p| {
        let why = p
            .downcast_ref::<&str>()
            .map(|s| (*s).to_owned())
            .or_else(|| p.downcast_ref::<String>().cloned())
            .unwrap_or_else(|| "panic".to_owned());
        log::error!("ジョブ {} が落ちた: {why}", req.id.0);
        give_up(env, req, &why)
    })
}

/// 終わりを返せなかったジョブの結果を決め、要れば知らせを送る。
fn give_up(env: &JobEnv, req: &JobRequest, why: &str) -> JobOutcome {
    let b = req.kind.broken(why);
    if let Some(n) = b.notice {
        let _ = env.tx.send(ServiceEvent::Notice(n));
    }
    b.outcome
}

fn finish(env: &JobEnv, req: &JobRequest, outcome: JobOutcome) {
    let _ = env.tx.send(ServiceEvent::JobDone {
        id: req.id,
        doc: req.doc,
        version: req.version,
        outcome,
    });
    (env.wake)();
}

/// 文書のフォルダから上へ `.editorconfig` を集めて、字下げを決める (06 §6.5)。
fn editorconfig_for(fs: &dyn FileSystem, path: &Path) -> evo_core::editorconfig::IndentRules {
    use evo_core::editorconfig::{EditorConfig, MAX_DEPTH, resolve};
    let mut files = Vec::new();
    for dir in path.ancestors().skip(1).take(MAX_DEPTH) {
        let Some(src) = read_editorconfig(fs, &dir.join(".editorconfig")) else {
            continue;
        };
        let config = EditorConfig::parse(&src);
        let Some(rel) = evo_core::paths::relative(path, dir) else {
            break;
        };
        let rel: Vec<_> = rel
            .components()
            .map(|c| c.as_os_str().to_string_lossy())
            .collect();
        let root = config.root;
        files.push((config, rel.join("/")));
        if root {
            break;
        }
    }
    resolve(&files)
}

/// `.editorconfig` を読む。なければ、大きすぎれば、読めなければ `None`。
fn read_editorconfig(fs: &dyn FileSystem, path: &Path) -> Option<String> {
    use evo_core::editorconfig::MAX_BYTES;
    let meta = fs.metadata(path).ok()?;
    if meta.is_dir || meta.size > MAX_BYTES as u64 {
        return None;
    }
    let out = evo_platform::read_file(fs, path, MAX_BYTES).ok()??;
    Some(evo_core::encoding::decode_guess(&out))
}

/// ジョブを実行する (試験では直接呼ぶ)。
pub fn run(env: &JobEnv, req: &JobRequest, cancel: &AtomicBool) -> JobOutcome {
    let fs = env.fs.as_ref();
    match &req.kind {
        JobKind::Load(l) => {
            let mut p = Progress { env, req };
            match load(fs, l, cancel, &mut p) {
                Ok(mut loaded) => {
                    loaded.other_process = env.marks.elsewhere(fs, &l.path);
                    if !loaded.other_process {
                        // 読み直しでは、相手が閉じて編集できるようになったときに置く
                        env.marks.mark(fs, req.doc, &l.path);
                    }
                    if l.reload_from.is_none()
                        && let Some(dir) = l.path.parent()
                    {
                        let left = scan_leftovers(fs, dir, Some(&l.path));
                        if !left.is_empty() {
                            let _ = env.tx.send(ServiceEvent::Recovery(left));
                        }
                    }
                    JobOutcome::Loaded(Box::new(loaded))
                }
                Err(None) => JobOutcome::Cancelled,
                Err(Some(e)) => {
                    if e == LoadError::NotFound
                        && let Some(dir) = l.path.parent()
                    {
                        let left = scan_leftovers(fs, dir, Some(&l.path));
                        if !left.is_empty() {
                            let _ = env.tx.send(ServiceEvent::Recovery(left));
                        }
                    }
                    JobOutcome::LoadFailed(e)
                }
            }
        }
        JobKind::ReadStdin { encoding } => {
            let mut p = Progress { env, req };
            JobOutcome::Stdin(Box::new(crate::stdin::read(
                &env.stdin, *encoding, cancel, &mut p,
            )))
        }
        JobKind::Follow { path, reader, cap } => {
            let mut r = reader.lock().unwrap_or_else(|e| e.into_inner());
            JobOutcome::Follow(crate::tail::poll(fs, path, &mut r, *cap))
        }
        JobKind::Filter(r) => match crate::runner::filter(env.runner.as_ref(), r, cancel) {
            Some(r) => JobOutcome::Filtered(r),
            None => JobOutcome::Cancelled,
        },
        JobKind::ListTasks { root } => {
            let (list, warnings) = crate::tasklist::list(fs, root, &env.config);
            JobOutcome::TaskList(list, warnings)
        }
        JobKind::RunTask(spec) => {
            let send = |chunk| {
                let _ = env.tx.send(ServiceEvent::Partial {
                    id: req.id,
                    outcome: JobOutcome::TaskOutput(chunk),
                });
                (env.wake)();
            };
            let end = crate::runner::run_task(fs, env.runner.as_ref(), spec, cancel, &send);
            JobOutcome::TaskEnded(end)
        }
        JobKind::Save(s) => {
            // 置き換える前のファイルを履歴に写す。写せなくても保存は続ける (ADR-0065)
            let kept = s.history.map(|limits| {
                crate::history::keep(fs, &env.history, &s.path, limits, crate::history::now_ms())
            });
            match crate::save::save(fs, s, &env.markers) {
                Ok(mut saved) => {
                    // 新しいファイルと、名前を付けて保存したファイル
                    env.marks.mark(fs, req.doc, &s.path);
                    if let Some(Err(e)) = kept {
                        log::warn!("履歴に写せなかった: {e:?}");
                        saved
                            .notes
                            .push(evo_ui::Notice::warning(evo_ui::Message::new(
                                "notice-history-failed",
                            )));
                    }
                    JobOutcome::Saved(saved)
                }
                Err(f) => JobOutcome::SaveFailed(f),
            }
        }
        JobKind::ListHistory(path) => {
            JobOutcome::History(crate::history::list(fs, &env.history, path))
        }
        JobKind::CheckExternal { path, record } => JobOutcome::External(check(fs, path, record)),
        JobKind::Marks {
            text,
            opts,
            measure,
        } => JobOutcome::Marks(evo_core::jobs::build_marks(text, opts, measure, &|| {
            cancel.load(Ordering::Relaxed)
        })),
        JobKind::Search {
            text,
            range,
            query,
            cache_bytes,
        } => match query.compile(*cache_bytes) {
            Ok(s) => s
                .find_all_until(text, range.clone(), MATCH_CAP, &|| {
                    cancel.load(Ordering::Relaxed)
                })
                .map_or(JobOutcome::Cancelled, JobOutcome::Matches),
            Err(_) => JobOutcome::Matches(Matches::default()),
        },
        JobKind::ReplaceAll {
            text,
            range,
            query,
            replacement,
            eol,
            cache_bytes,
        } => match query.compile(*cache_bytes) {
            Ok(s) => s
                .replace_all_until(text, range.clone(), replacement, *eol, MATCH_CAP, &|| {
                    cancel.load(Ordering::Relaxed)
                })
                .map_or(JobOutcome::Cancelled, |r| {
                    JobOutcome::ReplaceAll(r.map_err(ReplaceAllError::TooMany))
                }),
            Err(e) => JobOutcome::ReplaceAll(Err(ReplaceAllError::Pattern(e.0))),
        },
        JobKind::CompletePath {
            dir,
            prefix,
            folders_only,
        } => {
            // 読めないフォルダは、候補がないとみなす
            let list = fs.list_dir(dir).unwrap_or_default();
            JobOutcome::PathNames(evo_core::matching_names(
                list.into_iter().map(|e| (e.name, e.is_dir)),
                prefix,
                *folders_only,
            ))
        }
        JobKind::ListDir {
            path,
            root,
            exclude,
            show_ignored,
            show_hidden,
            with_meta,
        } => {
            let rules = evo_workspace::IgnoreRules::for_dir(fs, path, env.global_ignores);
            let mut r = evo_workspace::list_dir(
                fs,
                path,
                root,
                exclude,
                Some(&rules),
                *show_ignored,
                *show_hidden,
            );
            // 名前以外で並べるときだけ、展開しているフォルダの属性を読む (v0.6.5)
            if *with_meta && let Ok(l) = r.as_mut() {
                for e in &mut l.entries {
                    if let Ok(m) = fs.metadata(&path.join(&e.name)) {
                        e.size = (!e.is_dir).then_some(m.size);
                        e.modified = m.modified;
                    }
                }
            }
            JobOutcome::Listed(r)
        }
        JobKind::FileInfo(path) => JobOutcome::FileInfo(file_info(fs, path, cancel)),
        JobKind::CompareFolders {
            left,
            right,
            exclude,
            with_ignored,
            limit,
        } => {
            let rules = (!with_ignored).then(|| {
                (
                    evo_workspace::IgnoreRules::for_dir(fs, left, env.global_ignores),
                    evo_workspace::IgnoreRules::for_dir(fs, right, env.global_ignores),
                )
            });
            let stop = || cancel.load(Ordering::Relaxed);
            match evo_workspace::compare_folders(fs, left, right, exclude, rules, *limit, &stop) {
                _ if stop() => JobOutcome::Cancelled,
                r => JobOutcome::FoldersCompared(r.map(Box::new)),
            }
        }
        JobKind::UpdatePlaces(change) => {
            JobOutcome::Written(crate::config::update_places(fs, &env.config, change))
        }
        JobKind::FileOps(ops) => JobOutcome::FileOpsDone(file_ops(env, req, ops, cancel)),
        JobKind::UpdateTrust { dir, trusted } => {
            JobOutcome::Written(crate::config::update_trust(fs, &env.config, dir, *trusted))
        }
        JobKind::Volumes => JobOutcome::Volumes(
            fs.volumes()
                .into_iter()
                .map(|v| evo_core::jobs::DriveInfo {
                    kind: match v.kind {
                        evo_platform::VolumeKind::Fixed => evo_ui::DriveKind::Fixed,
                        evo_platform::VolumeKind::Removable => evo_ui::DriveKind::Removable,
                        evo_platform::VolumeKind::Network => evo_ui::DriveKind::Network,
                        evo_platform::VolumeKind::Optical => evo_ui::DriveKind::Optical,
                        evo_platform::VolumeKind::Ram => evo_ui::DriveKind::Ram,
                        _ => evo_ui::DriveKind::Unknown,
                    },
                    root: v.root,
                })
                .collect(),
        ),
        JobKind::DiffTexts { left, right, title } => JobOutcome::Diff(Box::new(DiffResult {
            view: evo_core::diff::build_view(left, right),
            title: title.clone(),
            left: left.clone(),
            right: None,
            right_encoding: None,
        })),
        JobKind::VolumeLabel(root) => JobOutcome::VolumeLabel(fs.volume_label(root)),
        JobKind::SearchProject(p) => crate::project::search(env, req, p, cancel),
        JobKind::FindName(p) => crate::project::find_name(env, p, cancel),
        JobKind::ReplaceInFiles(p) => crate::project::replace_in_files(env, p, cancel),
        JobKind::ScanFolder(p) => crate::convert::scan(env, p, cancel),
        JobKind::ConvertFiles(p) => crate::convert::convert(env, p, cancel),
        JobKind::ListFiles(l) => crate::project::list_files(env, req, l, cancel),
        JobKind::GitProbe(dir) => {
            JobOutcome::GitProbe(dir.ancestors().any(|d| fs.exists(&d.join(".git"))))
        }
        JobKind::GitDiscover(dir) => JobOutcome::GitRepo(match env.git.get() {
            Ok(g) => Ok(crate::git::discover(g, dir)),
            Err(m) => Err(crate::git::missing(m)),
        }),
        JobKind::GitStatus(workdir) => JobOutcome::GitStatus(match env.git.get() {
            Ok(g) => crate::git::status(g, workdir),
            Err(_) => Err("git is not available".into()),
        }),
        JobKind::GitBase {
            workdir,
            path,
            encoding,
        } => JobOutcome::GitBase(match env.git.get() {
            Ok(g) => crate::git::base(g, workdir, path, *encoding),
            Err(_) => Err("git is not available".into()),
        }),
        JobKind::GitMarks { base, text } => {
            JobOutcome::GitMarks(evo_core::git::line_marks(base.as_ref(), text))
        }
        JobKind::GitRun {
            workdir,
            git_dir,
            cmd,
        } => {
            let mut progress = remote_progress(env, req);
            JobOutcome::GitRan(git_or_fail(env).and_then(|g| {
                let mut g = crate::git::for_repo(g, workdir, || env.github.git_auth());
                if cmd.traits().remote.is_some() {
                    g = g.with_remote_auth(env.github.git_auth());
                }
                crate::git::run(env, &g, workdir, git_dir, cmd, &mut progress, cancel)
            }))
        }
        JobKind::GithubSignIn => {
            let mut on_code = |code| {
                let _ = env.tx.send(ServiceEvent::Partial {
                    id: req.id,
                    outcome: JobOutcome::GithubCode(code),
                });
                (env.wake)();
            };
            match env.github.sign_in(&mut on_code, cancel) {
                _ if cancel.load(std::sync::atomic::Ordering::Relaxed) => JobOutcome::Cancelled,
                r => JobOutcome::GithubAccount(r.map(Some)),
            }
        }
        JobKind::GithubSignOut => JobOutcome::GithubAccount(env.github.sign_out()),
        JobKind::GithubStatus => JobOutcome::GithubAccount(env.github.status()),
        JobKind::UpdateCheck { auto } => {
            JobOutcome::UpdateChecked(env.update.run_check(*auto, std::time::SystemTime::now()))
        }
        JobKind::UpdateInstall { tag } => {
            let mut progress = update_progress(env, req);
            JobOutcome::UpdateInstalled(env.update.run_install(tag, &mut progress, cancel))
        }
        JobKind::FindUnencodable {
            text,
            encoding,
            from,
        } => JobOutcome::Unencodable(evo_core::chars::find_unencodable_from(
            text,
            *encoding,
            *from,
            &|| cancel.load(Ordering::Relaxed),
        )),
        JobKind::CountChars { text, ranges } => JobOutcome::CharCounts(Box::new(
            evo_core::chars::count_chars(text, ranges, &|| cancel.load(Ordering::Relaxed)),
        )),
        JobKind::ExtractLines(spec) => {
            evo_core::extract::extract_lines(spec, &|| cancel.load(Ordering::Relaxed))
                .map_or(JobOutcome::Cancelled, |r| {
                    JobOutcome::Extracted(Box::new(r))
                })
        }
        JobKind::CheckCharacters(spec) => {
            evo_core::charcheck::check_characters(spec, &|| cancel.load(Ordering::Relaxed))
                .map_or(JobOutcome::Cancelled, |r| {
                    JobOutcome::CharCheck(Box::new(r))
                })
        }
        JobKind::Table {
            text,
            table,
            opts,
            measure,
        } => evo_text::table::build(text, table, opts, measure, &|| {
            cancel.load(Ordering::Relaxed)
        })
        .map_or(JobOutcome::Cancelled, |t| JobOutcome::Table(Box::new(t))),
        JobKind::EditorConfig(path) => JobOutcome::EditorConfig(editorconfig_for(fs, path)),
        JobKind::Diff {
            text,
            other:
                DiffSource::Git {
                    workdir,
                    path,
                    encoding,
                    staged,
                },
        } => match env.git.get() {
            Ok(g) => {
                let g = crate::git::for_repo(g, workdir, || env.github.git_auth());
                crate::git::diff(&g, workdir, path, *encoding, *staged, text)
            }
            Err(_) => JobOutcome::DiffFailed(Message::new("notice-git-missing")),
        },
        JobKind::Diff {
            text,
            other:
                DiffSource::Revision {
                    workdir,
                    path,
                    rev,
                    encoding,
                },
        } => match env.git.get() {
            Ok(g) => {
                let g = crate::git::for_repo(g, workdir, || env.github.git_auth());
                crate::git::diff_revision(&g, workdir, path, rev, *encoding, text)
            }
            Err(_) => JobOutcome::DiffFailed(Message::new("notice-git-missing")),
        },
        JobKind::Diff { text, other } => {
            let (path, enc, title) = match other {
                DiffSource::Saved { path, encoding } => {
                    (path.clone(), Some(*encoding), "diff-title-saved")
                }
                DiffSource::File(p) => (p.clone(), None, "diff-title-file"),
                DiffSource::History {
                    file,
                    encoding,
                    when,
                } => {
                    return match load_simple(fs, file, Some(*encoding)) {
                        Ok(l) => {
                            let (view, left) = evo_core::diff::build_view_sharing(l.text, text);
                            JobOutcome::Diff(Box::new(DiffResult {
                                view,
                                title: Message::new("diff-title-history").arg("when", when.clone()),
                                left,
                                right: None,
                                right_encoding: None,
                            }))
                        }
                        Err(None) => JobOutcome::Cancelled,
                        Err(Some(_)) => {
                            JobOutcome::DiffFailed(Message::new("notice-history-unreadable"))
                        }
                    };
                }
                _ => return JobOutcome::DiffFailed(Message::new("diff-failed-unknown")),
            };
            match load_simple(fs, &path, enc) {
                Ok(l) => {
                    let (view, left) = evo_core::diff::build_view_sharing(l.text, text);
                    JobOutcome::Diff(Box::new(DiffResult {
                        view,
                        title: Message::new(title).arg("path", show(&path)),
                        left,
                        right: None,
                        right_encoding: None,
                    }))
                }
                Err(None) => JobOutcome::Cancelled,
                Err(Some(e)) => JobOutcome::DiffFailed(
                    Message::new("diff-failed").arg("path", show(&path)).arg(
                        "reason",
                        match e {
                            LoadError::NotFound => "not-found".to_owned(),
                            LoadError::Binary => "binary".to_owned(),
                            LoadError::Denied(_) => "denied".to_owned(),
                            _ => "other".to_owned(),
                        },
                    ),
                ),
            }
        }
        _ => JobOutcome::Cancelled,
    }
}

fn show(p: &Path) -> String {
    evo_core::sanitize::sanitize(&p.to_string_lossy())
}

/// 外部の変更を確かめる。ハッシュはほかの値がすべて同じで、時刻の粗いファイルシステムのときだけ取る。
pub fn check(fs: &dyn FileSystem, path: &Path, record: &FileRecord) -> ExternalState {
    let m = match fs.metadata(path) {
        Ok(m) => m,
        Err(e) if e.kind == FsErrorKind::NotFound => return ExternalState::Missing,
        Err(_) => return ExternalState::Unchanged,
    };
    let now = stamp(&m);
    if !same_stamp(&now, &record.stamp) {
        return ExternalState::Changed(now);
    }
    if now.coarse_time && hash_file(fs, path).is_ok_and(|h| h != record.hash) {
        return ExternalState::Changed(now);
    }
    ExternalState::Unchanged
}

/// git が使えなければ失敗にする。
fn git_or_fail(env: &JobEnv) -> Result<&evo_vcs::Git, evo_core::jobs::GitError> {
    env.git
        .get()
        .map_err(|_| evo_core::jobs::GitError::Other("git is not available".into()))
}

/// fetch と push の途中経過を Core に渡す。
fn remote_progress<'a>(env: &'a JobEnv, req: &'a JobRequest) -> impl FnMut(String) + 'a {
    move |line: String| {
        let _ = env.tx.send(ServiceEvent::Partial {
            id: req.id,
            outcome: JobOutcome::GitProgress(line),
        });
        (env.wake)();
    }
}

/// ファイルの操作を順に行う。1つが失敗しても次へ進む。やめたら、残りはすべて `Cancelled`。
fn file_ops(
    env: &JobEnv,
    req: &JobRequest,
    ops: &[evo_core::jobs::FileOp],
    cancel: &AtomicBool,
) -> Vec<Result<(), evo_core::jobs::FileOpError>> {
    let mut watch = OpsWatch {
        env,
        req,
        cancel,
        now: Default::default(),
        // 短い操作では状態表示をちらつかせない
        next: Instant::now() + OPS_QUIET,
    };
    ops.iter()
        .map(|op| {
            watch.now.files = 0;
            let r = evo_workspace::file_op(env.fs.as_ref(), op, &mut watch);
            watch.now.done += 1;
            r
        })
        .collect()
}

/// 始めてからこの間は、進み具合を送らない。
const OPS_QUIET: Duration = Duration::from_millis(300);
/// 進み具合を送る間隔。
const OPS_EVERY: Duration = Duration::from_millis(200);

/// ファイルの操作の進み具合を Core に渡す (05 §2.7.1、ADR-0090)。
struct OpsWatch<'a> {
    env: &'a JobEnv,
    req: &'a JobRequest,
    cancel: &'a AtomicBool,
    now: evo_core::jobs::FileOpsProgress,
    /// 次に送ってよい時刻
    next: Instant,
}

impl evo_workspace::OpWatch for OpsWatch<'_> {
    fn stopped(&self) -> bool {
        self.cancel.load(Ordering::Relaxed)
    }

    fn at(&mut self, path: &Path, percent: Option<u8>) {
        let now = Instant::now();
        if now < self.next {
            return;
        }
        self.next = now + OPS_EVERY;
        self.now.name = path
            .file_name()
            .unwrap_or(path.as_os_str())
            .to_string_lossy()
            .into_owned();
        self.now.percent = percent;
        let _ = self.env.tx.send(ServiceEvent::Partial {
            id: self.req.id,
            outcome: JobOutcome::FileOpsProgress(self.now.clone()),
        });
        (self.env.wake)();
    }

    fn file_done(&mut self) {
        self.now.files += 1;
    }
}

/// 更新の進み具合を送る (多すぎないよう 0.2 秒に1回まで)。
fn update_progress<'a>(env: &'a JobEnv, req: &'a JobRequest) -> impl FnMut(u64, Option<u64>) + 'a {
    let mut last: Option<std::time::Instant> = None;
    move |done: u64, total: Option<u64>| {
        let now = std::time::Instant::now();
        if last.is_some_and(|t| now.duration_since(t) < std::time::Duration::from_millis(200))
            && total != Some(done)
        {
            return;
        }
        last = Some(now);
        let _ = env.tx.send(ServiceEvent::Partial {
            id: req.id,
            outcome: JobOutcome::UpdateProgress(done, total),
        });
        (env.wake)();
    }
}

/// フォルダの中を数える上限 (`tree.info`)。
const INFO_COUNT_LIMIT: u64 = 1_000_000;

/// ファイルの情報 (`tree.info`。v0.6.5。05 §2.7.1)。
fn file_info(
    fs: &dyn evo_platform::FileSystem,
    path: &std::path::Path,
    cancel: &AtomicBool,
) -> Result<Box<evo_core::jobs::FileInfo>, String> {
    use evo_core::encoding::{DETECT_HEAD_BYTES, decode_all, detect};
    let d = evo_platform::filer::details(path).map_err(|e| e.to_string())?;
    let mut info = evo_core::jobs::FileInfo {
        is_dir: d.is_dir,
        size: d.size,
        created: d.created,
        modified: d.modified,
        offset: evo_platform::filer::local_offset_secs(),
        readonly: d.readonly,
        hidden: d.hidden,
        link: d.link,
        offline: d.offline,
        ..Default::default()
    };
    if d.is_dir {
        let stop = || cancel.load(Ordering::Relaxed);
        let (files, dirs, bytes, stopped) =
            evo_platform::filer::count_dir(path, INFO_COUNT_LIMIT, &stop);
        info.counts = Some((files, dirs));
        info.size = bytes;
        info.stopped = stopped;
    } else if !d.offline {
        // クラウドだけにあるファイルは、ダウンロードさせないよう読まない
        let mut head = vec![0u8; DETECT_HEAD_BYTES];
        let mut n = 0;
        if let Ok(mut h) = fs.open_read(path) {
            while n < head.len() {
                match h.read(&mut head[n..]) {
                    Ok(0) | Err(_) => break,
                    Ok(k) => n += k,
                }
            }
        }
        head.truncate(n);
        let det = detect(&head, (n as u64) >= d.size);
        if !det.binary {
            let encoding = det.quiet();
            let (text, _) = decode_all(encoding, &head);
            let name = if det.bom {
                format!("{} BOM", encoding.name())
            } else {
                encoding.name().to_string()
            };
            info.text = Some((name, evo_core::encoding::newline_kind(&text).to_string()));
        }
    }
    Ok(Box::new(info))
}
