//! OS の資格情報ストア (v0.5。06 §6.10、ADR-0071)。
//!
//! GitHub のトークンを置く。Windows は資格情報マネージャー、Linux は Secret Service、
//! macOS はキーチェーン。
//! 使えない環境では [`io::ErrorKind::Unsupported`] を返す (呼ぶ側は起動の間だけ持つ)。
//! ファイルには書かない。

use std::collections::HashMap;
use std::io;
use std::sync::{Arc, Mutex};

/// 資格情報ストアの窓口。`name` は `evoeditor:github.com` の形。
pub trait SecretStore: Send + Sync {
    /// 読む (`Ok(None)` はない)。
    fn get(&self, name: &str) -> io::Result<Option<String>>;
    /// 書く (あれば上書きする)。
    fn set(&self, name: &str, secret: &str) -> io::Result<()>;
    /// 消す (なければ何もしない)。
    fn delete(&self, name: &str) -> io::Result<()>;
}

/// OS の資格情報ストア。
pub fn os_secret_store() -> Arc<dyn SecretStore> {
    #[cfg(windows)]
    {
        Arc::new(crate::win::secret::CredentialManager)
    }
    #[cfg(target_os = "linux")]
    {
        Arc::new(linux::SecretService::default())
    }
    #[cfg(target_os = "macos")]
    {
        Arc::new(crate::mac::Keychain)
    }
    #[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
    {
        Arc::new(Unsupported)
    }
}

/// 使えないストア。
#[derive(Debug, Default)]
pub struct Unsupported;

impl SecretStore for Unsupported {
    fn get(&self, _: &str) -> io::Result<Option<String>> {
        Err(io::ErrorKind::Unsupported.into())
    }
    fn set(&self, _: &str, _: &str) -> io::Result<()> {
        Err(io::ErrorKind::Unsupported.into())
    }
    fn delete(&self, _: &str) -> io::Result<()> {
        Err(io::ErrorKind::Unsupported.into())
    }
}

/// 試験用の、メモリーに持つストア。
#[derive(Debug, Default)]
pub struct MemorySecretStore {
    map: Mutex<HashMap<String, String>>,
}

impl SecretStore for MemorySecretStore {
    fn get(&self, name: &str) -> io::Result<Option<String>> {
        Ok(self.map.lock().expect("ストア").get(name).cloned())
    }
    fn set(&self, name: &str, secret: &str) -> io::Result<()> {
        self.map
            .lock()
            .expect("ストア")
            .insert(name.to_string(), secret.to_string());
        Ok(())
    }
    fn delete(&self, name: &str) -> io::Result<()> {
        self.map.lock().expect("ストア").remove(name);
        Ok(())
    }
}

#[cfg(target_os = "linux")]
mod linux {
    use std::io;
    use std::sync::{Arc, OnceLock};

    use keyring_core::{CredentialStore, Entry, Error};

    /// Secret Service (D-Bus)。最初に使うときにつなぐ。
    #[derive(Default)]
    pub(super) struct SecretService {
        store: OnceLock<Option<Arc<CredentialStore>>>,
    }

    /// keyring の利用者の名前 (サービスの名前は `evoeditor:github.com` の形)。
    const USER: &str = "evoeditor";

    fn to_io(e: Error) -> io::Error {
        match e {
            Error::NoStorageAccess(_) | Error::NoDefaultStore => {
                io::Error::new(io::ErrorKind::Unsupported, e.to_string())
            }
            other => io::Error::other(other.to_string()),
        }
    }

    impl SecretService {
        fn entry(&self, name: &str) -> io::Result<Entry> {
            let store =
                self.store
                    .get_or_init(|| match zbus_secret_service_keyring_store::Store::new() {
                        Ok(s) => Some(s),
                        Err(e) => {
                            log::info!("Secret Service を使えない: {e}");
                            None
                        }
                    });
            let Some(store) = store else {
                return Err(io::ErrorKind::Unsupported.into());
            };
            store.build(name, USER, None).map_err(to_io)
        }
    }

    impl super::SecretStore for SecretService {
        fn get(&self, name: &str) -> io::Result<Option<String>> {
            match self.entry(name)?.get_password() {
                Ok(s) => Ok(Some(s)),
                Err(Error::NoEntry) => Ok(None),
                Err(e) => Err(to_io(e)),
            }
        }
        fn set(&self, name: &str, secret: &str) -> io::Result<()> {
            self.entry(name)?.set_password(secret).map_err(to_io)
        }
        fn delete(&self, name: &str) -> io::Result<()> {
            match self.entry(name)?.delete_credential() {
                Ok(()) | Err(Error::NoEntry) => Ok(()),
                Err(e) => Err(to_io(e)),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn memory_store_keeps_and_deletes() {
        let s = MemorySecretStore::default();
        assert_eq!(s.get("a").unwrap(), None);
        s.set("a", "x").unwrap();
        s.set("a", "y").unwrap();
        assert_eq!(s.get("a").unwrap().as_deref(), Some("y"));
        s.delete("a").unwrap();
        s.delete("a").unwrap();
        assert_eq!(s.get("a").unwrap(), None);
    }
}
