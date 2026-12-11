//! Remembered remote sync settings. The endpoint and account name live in the
//! library folder; the password or secret key lives in a [`SecretStore`] (the
//! login Keychain on macOS), scoped to one local replica and its exact profile.

use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    fs, io,
    path::{Path, PathBuf},
    sync::Mutex,
};

const PROFILE_FILE: &str = "remote-profile.json";
pub const KEYCHAIN_SERVICE: &str = "org.scholarflow.desktop.remote-sync";

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(
    tag = "provider",
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub enum RemoteProfile {
    WebDav {
        endpoint: String,
        username: String,
    },
    S3 {
        endpoint: String,
        bucket: String,
        region: String,
        access_id: String,
    },
}

#[derive(Deserialize, Serialize)]
struct StoredCredential {
    profile: RemoteProfile,
    secret: String,
}

pub trait SecretStore {
    fn get(&self, account: &str) -> io::Result<Option<String>>;
    fn set(&self, account: &str, secret: &str) -> io::Result<()>;
    fn delete(&self, account: &str) -> io::Result<()>;
}

/// For tests and platforms without a supported credential store.
#[derive(Default)]
pub struct MemoryStore(Mutex<BTreeMap<String, String>>);

impl SecretStore for MemoryStore {
    fn get(&self, account: &str) -> io::Result<Option<String>> {
        Ok(self.0.lock().unwrap().get(account).cloned())
    }
    fn set(&self, account: &str, secret: &str) -> io::Result<()> {
        self.0
            .lock()
            .unwrap()
            .insert(account.to_owned(), secret.to_owned());
        Ok(())
    }
    fn delete(&self, account: &str) -> io::Result<()> {
        self.0.lock().unwrap().remove(account);
        Ok(())
    }
}

#[cfg(target_os = "macos")]
pub struct KeychainStore;

#[cfg(target_os = "macos")]
impl SecretStore for KeychainStore {
    fn get(&self, account: &str) -> io::Result<Option<String>> {
        use security_framework::passwords::get_generic_password;
        match get_generic_password(KEYCHAIN_SERVICE, account) {
            Ok(bytes) => String::from_utf8(bytes)
                .map(Some)
                .map_err(|_| io::Error::other("钥匙串中的凭据格式无效。")),
            Err(error) if error.code() == ERR_ITEM_NOT_FOUND => Ok(None),
            Err(_) => Err(io::Error::other("无法读取钥匙串中的同步凭据。")),
        }
    }
    fn set(&self, account: &str, secret: &str) -> io::Result<()> {
        security_framework::passwords::set_generic_password(
            KEYCHAIN_SERVICE,
            account,
            secret.as_bytes(),
        )
        .map_err(|_| io::Error::other("无法把同步凭据存入钥匙串。"))
    }
    fn delete(&self, account: &str) -> io::Result<()> {
        match security_framework::passwords::delete_generic_password(KEYCHAIN_SERVICE, account) {
            Ok(()) => Ok(()),
            Err(error) if error.code() == ERR_ITEM_NOT_FOUND => Ok(()),
            Err(_) => Err(io::Error::other("无法从钥匙串删除同步凭据。")),
        }
    }
}

/// `errSecItemNotFound`.
#[cfg(target_os = "macos")]
const ERR_ITEM_NOT_FOUND: i32 = -25300;

fn profile_path(library_root: &Path) -> PathBuf {
    library_root.join(PROFILE_FILE)
}

pub fn load_profile(library_root: &Path) -> io::Result<Option<RemoteProfile>> {
    match fs::read(profile_path(library_root)) {
        Ok(bytes) => serde_json::from_slice(&bytes)
            .map(Some)
            .map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "已保存的远端设置无效。")),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error),
    }
}

pub fn saved_secret(
    library_root: &Path,
    store: &dyn SecretStore,
    replica: &str,
    requested: &RemoteProfile,
) -> io::Result<Option<String>> {
    if load_profile(library_root)?.as_ref() != Some(requested) {
        return Ok(None);
    }
    let Some(record) = store.get(&replica_account(replica))? else {
        return Ok(None);
    };
    let record: StoredCredential = serde_json::from_str(&record)
        .map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "已保存的同步凭据格式无效。"))?;
    Ok((record.profile == *requested).then_some(record.secret))
}

fn replica_account(replica: &str) -> String {
    // Legacy plain passwords were kept under the shared library UUID.
    format!("replica:{replica}")
}

/// Stores the credential before publishing the settings file. If replacing the
/// file fails, `saved_secret` rejects the mismatch between the file and store.
pub fn remember(
    library_root: &Path,
    store: &dyn SecretStore,
    replica: &str,
    profile: &RemoteProfile,
    secret: &str,
) -> io::Result<()> {
    let bytes = serde_json::to_vec_pretty(profile).map_err(io::Error::other)?;
    let draft = tempfile::NamedTempFile::new_in(library_root)?;
    fs::write(draft.path(), bytes)?;
    let credential = serde_json::to_string(&StoredCredential {
        profile: profile.clone(),
        secret: secret.to_owned(),
    })
    .map_err(io::Error::other)?;
    store.set(&replica_account(replica), &credential)?;
    draft
        .persist(profile_path(library_root))
        .map_err(|error| error.error)?;
    Ok(())
}

pub fn forget(library_root: &Path, store: &dyn SecretStore, replica: &str) -> io::Result<()> {
    store.delete(&replica_account(replica))?;
    match fs::remove_file(profile_path(library_root)) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
        _ => Ok(()),
    }
}
