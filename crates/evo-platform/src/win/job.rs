//! ジョブオブジェクト (06 §6.3)。ここに入れた子プロセスは、エディタが終わるか落ちて
//! ハンドルが閉じたときに、OS がまとめて止める。

use std::os::windows::io::RawHandle;

use windows_sys::Win32::Foundation::{CloseHandle, HANDLE};
use windows_sys::Win32::System::JobObjects::{
    AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
    JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JobObjectExtendedLimitInformation,
    SetInformationJobObject,
};

/// 閉じると中のプロセスを止めるジョブオブジェクト。
#[derive(Debug)]
pub(crate) struct Job(HANDLE);

// SAFETY: ハンドルはどのスレッドから使ってもよい。
unsafe impl Send for Job {}
// SAFETY: 使うのは AssignProcessToJobObject だけで、OS の側で排他される。
unsafe impl Sync for Job {}

impl Job {
    /// 作る。作れなければ `None`。
    pub(crate) fn kill_on_close() -> Option<Job> {
        // SAFETY: 属性と名前は空。返ったハンドルは Job が持ち、Drop で閉じる。
        let h = unsafe { CreateJobObjectW(std::ptr::null(), std::ptr::null()) };
        if h.is_null() {
            return None;
        }
        let job = Job(h);
        let mut info = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
        info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        // SAFETY: info は呼び出しの間だけ読まれ、大きさは型の大きさ。
        let ok = unsafe {
            SetInformationJobObject(
                job.0,
                JobObjectExtendedLimitInformation,
                (&raw const info).cast(),
                size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
            )
        };
        (ok != 0).then_some(job)
    }

    /// プロセスを入れる。
    pub(crate) fn assign(&self, process: RawHandle) -> bool {
        // SAFETY: process は生きている子プロセスのハンドル (std の Child が持つ)。
        unsafe { AssignProcessToJobObject(self.0, process as HANDLE) != 0 }
    }
}

impl Drop for Job {
    fn drop(&mut self) {
        // SAFETY: 自分が作ったハンドルを一度だけ閉じる。
        unsafe { CloseHandle(self.0) };
    }
}
