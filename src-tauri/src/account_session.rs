//! The signed-in account of this app install. Signing in is optional: every local
//! feature works without it. The server address, email and device live in
//! `account.json` in the app data folder; the refresh token is kept only in
//! memory unless the user asks to remember the login, in which case it goes to a
//! [`TokenStore`] (the login Keychain on macOS). Passwords are never stored.

use crate::metadata_transport::account::normalize_server_url;
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    fs, io,
    path::{Path, PathBuf},
    sync::Mutex,
};

const PROFILE_FILE: &str = "account.json";
const SYNC_SERVER_FILE: &str = "sync-server.json";
pub const KEYCHAIN_SERVICE: &str = "org.scholarflow.desktop.account";

#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct AccountProfile {
    pub server: String,
    pub email: String,
    pub display_name: String,
    pub user_id: String,
    /// The library replica the session was bound to at sign-in.
    pub device_id: String,
    pub device_name: String,
    /// Whether the refresh token is kept in the token store across restarts.
    pub remembered: bool,
}

impl AccountProfile {
    /// The token store entry; tied to the server and user so a changed server
    /// never receives another server's token.
    pub fn token_key(&self) -> String {
        format!("{}|{}", self.server, self.user_id)
    }
}

pub trait TokenStore {
    fn get(&self, key: &str) -> io::Result<Option<String>>;
    fn set(&self, key: &str, token: &str) -> io::Result<()>;
    fn delete(&self, key: &str) -> io::Result<()>;
}

/// For tests and platforms without a supported credential store.
#[derive(Default)]
pub struct MemoryTokens(Mutex<BTreeMap<String, String>>);

impl TokenStore for MemoryTokens {
    fn get(&self, key: &str) -> io::Result<Option<String>> {
        Ok(self.0.lock().unwrap().get(key).cloned())
    }
    fn set(&self, key: &str, token: &str) -> io::Result<()> {
        self.0
            .lock()
            .unwrap()
            .insert(key.to_owned(), token.to_owned());
        Ok(())
    }
    fn delete(&self, key: &str) -> io::Result<()> {
        self.0.lock().unwrap().remove(key);
        Ok(())
    }
}

#[cfg(target_os = "macos")]
pub struct KeychainTokens;

#[cfg(target_os = "macos")]
impl TokenStore for KeychainTokens {
    fn get(&self, key: &str) -> io::Result<Option<String>> {
        use security_framework::passwords::get_generic_password;
        match get_generic_password(KEYCHAIN_SERVICE, key) {
            Ok(bytes) => String::from_utf8(bytes)
                .map(Some)
                .map_err(|_| io::Error::other("钥匙串中的登录信息格式无效。")),
            Err(error) if error.code() == ERR_ITEM_NOT_FOUND => Ok(None),
            Err(_) => Err(io::Error::other("无法读取钥匙串中的登录信息。")),
        }
    }
    fn set(&self, key: &str, token: &str) -> io::Result<()> {
        security_framework::passwords::set_generic_password(KEYCHAIN_SERVICE, key, token.as_bytes())
            .map_err(|_| io::Error::other("无法把登录信息存入钥匙串。"))
    }
    fn delete(&self, key: &str) -> io::Result<()> {
        match security_framework::passwords::delete_generic_password(KEYCHAIN_SERVICE, key) {
            Ok(()) => Ok(()),
            Err(error) if error.code() == ERR_ITEM_NOT_FOUND => Ok(()),
            Err(_) => Err(io::Error::other("无法从钥匙串删除登录信息。")),
        }
    }
}

/// `errSecItemNotFound`.
#[cfg(target_os = "macos")]
const ERR_ITEM_NOT_FOUND: i32 = -25300;

fn profile_path(app_root: &Path) -> PathBuf {
    app_root.join(PROFILE_FILE)
}

pub fn load_profile(app_root: &Path) -> io::Result<Option<AccountProfile>> {
    match fs::read(profile_path(app_root)) {
        Ok(data) => serde_json::from_slice(&data)
            .map(Some)
            .map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "账号设置文件已损坏。")),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error),
    }
}

pub fn save_profile(app_root: &Path, profile: &AccountProfile) -> io::Result<()> {
    write_config(app_root, PROFILE_FILE, profile)
}

pub fn load_sync_server(app_root: &Path) -> io::Result<Option<String>> {
    match fs::read(app_root.join(SYNC_SERVER_FILE)) {
        Ok(data) => {
            let server: Option<String> = serde_json::from_slice(&data).map_err(|_| {
                io::Error::new(io::ErrorKind::InvalidData, "同步服务器设置文件已损坏。")
            })?;
            server
                .as_deref()
                .map(normalize_server_url)
                .transpose()
                .map_err(Into::into)
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            Ok(load_profile(app_root)?.map(|profile| profile.server))
        }
        Err(error) => Err(error),
    }
}

pub fn save_sync_server(app_root: &Path, address: &str) -> io::Result<Option<String>> {
    let server = if address.trim().is_empty() {
        None
    } else {
        Some(normalize_server_url(address)?)
    };
    write_config(app_root, SYNC_SERVER_FILE, &server)?;
    Ok(server)
}

fn write_config(app_root: &Path, file: &str, value: &impl Serialize) -> io::Result<()> {
    fs::create_dir_all(app_root)?;
    let data = serde_json::to_vec_pretty(value).map_err(io::Error::other)?;
    let mut temporary = tempfile::NamedTempFile::new_in(app_root)?;
    io::Write::write_all(&mut temporary, &data)?;
    temporary.as_file().sync_all()?;
    temporary
        .persist(app_root.join(file))
        .map_err(|error| error.error)?;
    Ok(())
}

/// Saves a new sign-in. A previously remembered token for a different server or
/// user is removed first, and the new refresh token is stored only if `profile`
/// asks to be remembered.
pub fn sign_in(
    app_root: &Path,
    store: &dyn TokenStore,
    profile: &AccountProfile,
    refresh_token: &str,
) -> io::Result<()> {
    if let Some(previous) = load_profile(app_root)? {
        if previous.remembered && previous.token_key() != profile.token_key() {
            store.delete(&previous.token_key())?;
        }
    }
    if profile.remembered {
        store.set(&profile.token_key(), refresh_token)?;
    } else {
        store.delete(&profile.token_key())?;
    }
    save_profile(app_root, profile)
}

/// Records a rotated refresh token for a remembered login.
pub fn rotate(
    store: &dyn TokenStore,
    profile: &AccountProfile,
    refresh_token: &str,
) -> io::Result<()> {
    if profile.remembered {
        store.set(&profile.token_key(), refresh_token)?;
    }
    Ok(())
}

pub fn remembered_token(
    store: &dyn TokenStore,
    profile: &AccountProfile,
) -> io::Result<Option<String>> {
    if profile.remembered {
        store.get(&profile.token_key())
    } else {
        Ok(None)
    }
}

/// Signs out locally: the stored token is deleted and the login is no longer
/// remembered. The server address and email stay to prefill the next sign-in.
pub fn sign_out(app_root: &Path, store: &dyn TokenStore) -> io::Result<()> {
    let Some(mut profile) = load_profile(app_root)? else {
        return Ok(());
    };
    store.delete(&profile.token_key())?;
    profile.remembered = false;
    save_profile(app_root, &profile)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn profile(server: &str, remembered: bool) -> AccountProfile {
        AccountProfile {
            server: server.into(),
            email: "a@example.com".into(),
            display_name: String::new(),
            user_id: "00000000-0000-4000-8000-000000000001".into(),
            device_id: "00000000-0000-4000-8000-000000000002".into(),
            device_name: "测试 Mac".into(),
            remembered,
        }
    }

    #[test]
    fn sync_server_is_saved_offline_and_can_be_cleared_without_changing_the_account() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        assert_eq!(load_sync_server(root).unwrap(), None);
        let previous = profile("https://old.example", true);
        save_profile(root, &previous).unwrap();
        assert_eq!(
            load_sync_server(root).unwrap(),
            Some(previous.server.clone())
        );

        let server = Some("https://new.example/scholarflow".to_owned());
        assert_eq!(
            save_sync_server(root, "  https://new.example/scholarflow/  ").unwrap(),
            server
        );
        assert_eq!(load_sync_server(root).unwrap(), server);
        assert!(save_sync_server(root, "https://admin:secret@new.example/").is_err());
        assert_eq!(load_sync_server(root).unwrap(), server);

        assert_eq!(save_sync_server(root, " ").unwrap(), None);
        assert_eq!(load_sync_server(root).unwrap(), None);
        assert_eq!(load_profile(root).unwrap(), Some(previous));
    }

    #[test]
    fn remembered_tokens_follow_the_profile_and_sign_out_forgets_them() {
        let temp = tempfile::tempdir().unwrap();
        let store = MemoryTokens::default();
        let first = profile("https://a.example", true);
        sign_in(temp.path(), &store, &first, "refresh-1").unwrap();
        assert_eq!(load_profile(temp.path()).unwrap(), Some(first.clone()));
        assert_eq!(
            remembered_token(&store, &first).unwrap().as_deref(),
            Some("refresh-1")
        );
        rotate(&store, &first, "refresh-2").unwrap();
        assert_eq!(
            remembered_token(&store, &first).unwrap().as_deref(),
            Some("refresh-2")
        );

        // Signing in to another server drops the old server's token.
        let second = profile("https://b.example", true);
        sign_in(temp.path(), &store, &second, "refresh-b").unwrap();
        assert_eq!(store.get(&first.token_key()).unwrap(), None);

        // A login that is not remembered never reaches the store.
        let session_only = profile("https://b.example", false);
        sign_in(temp.path(), &store, &session_only, "refresh-c").unwrap();
        assert_eq!(store.get(&session_only.token_key()).unwrap(), None);
        rotate(&store, &session_only, "refresh-d").unwrap();
        assert_eq!(store.get(&session_only.token_key()).unwrap(), None);

        sign_in(temp.path(), &store, &second, "refresh-e").unwrap();
        sign_out(temp.path(), &store).unwrap();
        assert_eq!(store.get(&second.token_key()).unwrap(), None);
        let kept = load_profile(temp.path()).unwrap().unwrap();
        assert_eq!(
            (kept.server.as_str(), kept.remembered),
            ("https://b.example", false)
        );
    }

    #[test]
    fn a_corrupt_profile_is_reported_not_ignored() {
        let temp = tempfile::tempdir().unwrap();
        assert_eq!(load_profile(temp.path()).unwrap(), None);
        fs::write(temp.path().join(PROFILE_FILE), b"{oops").unwrap();
        assert_eq!(
            load_profile(temp.path()).unwrap_err().kind(),
            io::ErrorKind::InvalidData
        );
    }
}
