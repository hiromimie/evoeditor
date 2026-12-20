//! 資格情報マネージャー (06 §6.10)。汎用の資格情報として、名前 (`evoeditor:github.com`) で置く。

use std::io;

use windows_sys::Win32::Foundation::{ERROR_NOT_FOUND, GetLastError};
use windows_sys::Win32::Security::Credentials::{
    CRED_PERSIST_LOCAL_MACHINE, CRED_TYPE_GENERIC, CREDENTIALW, CredDeleteW, CredFree, CredReadW,
    CredWriteW,
};

use super::wide;

/// 資格情報マネージャー。
#[derive(Debug, Default)]
pub(crate) struct CredentialManager;

/// 資格情報に置ける最大の大きさ (CRED_MAX_CREDENTIAL_BLOB_SIZE)。
const BLOB_MAX: usize = 5 * 512;

impl crate::secret::SecretStore for CredentialManager {
    fn get(&self, name: &str) -> io::Result<Option<String>> {
        let target = wide(name.as_ref());
        let mut cred: *mut CREDENTIALW = std::ptr::null_mut();
        // SAFETY: target は NUL で終わる UTF-16。cred は成功したときだけ書かれ、下で CredFree する。
        let ok = unsafe { CredReadW(target.as_ptr(), CRED_TYPE_GENERIC, 0, &mut cred) };
        if ok == 0 {
            // SAFETY: 直前の API の失敗の理由を読むだけ。
            let err = unsafe { GetLastError() };
            if err == ERROR_NOT_FOUND {
                return Ok(None);
            }
            return Err(io::Error::from_raw_os_error(err as i32));
        }
        // SAFETY: CredReadW が成功したので cred は有効な CREDENTIALW を指す。
        // CredentialBlob は CredentialBlobSize バイトの領域 (0 のときは null のこともある)。
        let bytes = unsafe {
            let c = &*cred;
            if c.CredentialBlob.is_null() || c.CredentialBlobSize == 0 {
                Vec::new()
            } else {
                std::slice::from_raw_parts(c.CredentialBlob, c.CredentialBlobSize as usize).to_vec()
            }
        };
        // SAFETY: CredReadW が割り当てた領域を1回だけ返す。
        unsafe { CredFree(cred.cast()) };
        String::from_utf8(bytes)
            .map(Some)
            .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))
    }

    fn set(&self, name: &str, secret: &str) -> io::Result<()> {
        if secret.len() > BLOB_MAX {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, "too large"));
        }
        let mut target = wide(name.as_ref());
        let mut user = wide("evoeditor".as_ref());
        let mut blob = secret.as_bytes().to_vec();
        let cred = CREDENTIALW {
            Type: CRED_TYPE_GENERIC,
            TargetName: target.as_mut_ptr(),
            UserName: user.as_mut_ptr(),
            CredentialBlobSize: blob.len() as u32,
            CredentialBlob: blob.as_mut_ptr(),
            Persist: CRED_PERSIST_LOCAL_MACHINE,
            ..Default::default()
        };
        // SAFETY: cred の指す文字列と本体は、この呼び出しの間生きている。
        let ok = unsafe { CredWriteW(&cred, 0) };
        blob.fill(0);
        if ok == 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    }

    fn delete(&self, name: &str) -> io::Result<()> {
        let target = wide(name.as_ref());
        // SAFETY: target は NUL で終わる UTF-16。
        let ok = unsafe { CredDeleteW(target.as_ptr(), CRED_TYPE_GENERIC, 0) };
        if ok == 0 {
            // SAFETY: 直前の API の失敗の理由を読むだけ。
            let err = unsafe { GetLastError() };
            if err != ERROR_NOT_FOUND {
                return Err(io::Error::from_raw_os_error(err as i32));
            }
        }
        Ok(())
    }
}
