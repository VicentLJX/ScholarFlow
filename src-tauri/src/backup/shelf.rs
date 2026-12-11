use super::{sync_directory, DATABASE_NAME};
use crate::{
    library::{LibraryError, Result},
    local_files::ReadDirectory,
};
use serde::Serialize;
use std::{
    fs::{self, File},
    io::{self, Read, Write},
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};
use tempfile::{Builder, NamedTempFile, TempDir};

const COPIES_FOLDER: &str = "recovered-libraries";
const DEFAULT_ID: &str = "default";
const COPY_PREFIX: &str = "recovered-";
const RECEIPT: &str = ".received";
const ACTIVE_POINTER: &str = "next-library";

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CopyInfo {
    pub id: String,
    pub path: PathBuf,
    pub restored_at: Option<u64>,
}

pub fn list_copies(base: &Path) -> Result<Vec<CopyInfo>> {
    let mut copies = vec![default_copy(base)];
    let root = base.join(COPIES_FOLDER);
    let folders = match fs::read_dir(&root) {
        Ok(folders) if fs::symlink_metadata(root)?.is_dir() => folders,
        Ok(_) => return Err(LibraryError::new("恢复目录无效。")),
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(copies),
        Err(error) => return Err(error.into()),
    };
    for folder in folders {
        if let Some(id) = folder?.file_name().to_str() {
            if let Ok(copy) = lookup_copy(base, id) {
                if copy.restored_at.is_some() {
                    copies.push(copy);
                }
            }
        }
    }
    copies.sort_by_key(|value| (value.restored_at, value.id.clone()));
    Ok(copies)
}

pub fn selected_copy(base: &Path) -> Result<PathBuf> {
    if !base.exists() {
        return Ok(base.to_owned());
    }
    let directory = ReadDirectory::open(&base.canonicalize()?)?;
    match directory.file(ACTIVE_POINTER) {
        Ok(pointer) => {
            let id = read_short(pointer)?;
            Ok(lookup_copy(base, id.trim())?.path)
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(base.to_owned()),
        Err(error) => Err(error.into()),
    }
}

pub fn schedule_copy(base: &Path, id: &str) -> Result<()> {
    lookup_copy(base, id)?;
    let mut pointer = NamedTempFile::new_in(base)?;
    writeln!(pointer, "{id}")?;
    pointer.as_file().sync_all()?;
    pointer
        .persist(base.join(ACTIVE_POINTER))
        .map_err(|error| error.error)?;
    sync_directory(base)
}

pub(super) fn new_copy(base: &Path) -> Result<TempDir> {
    let root = base.join(COPIES_FOLDER);
    match fs::create_dir(&root) {
        Ok(()) => sync_directory(base)?,
        Err(error)
            if error.kind() == io::ErrorKind::AlreadyExists
                && fs::symlink_metadata(&root)?.is_dir() => {}
        Err(error) => return Err(error.into()),
    }
    Ok(Builder::new().prefix(COPY_PREFIX).tempdir_in(root)?)
}

pub(super) fn finish_copy(stage: TempDir) -> Result<CopyInfo> {
    let restored_at = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|error| LibraryError::new(format!("系统时间无效：{error}")))?
        .as_secs();
    let id = stage
        .path()
        .file_name()
        .and_then(|name| name.to_str())
        .ok_or_else(|| LibraryError::new("无法识别恢复目录。"))?
        .to_owned();
    let mut receipt = NamedTempFile::new_in(stage.path())?;
    writeln!(receipt, "{restored_at}")?;
    receipt.as_file().sync_all()?;
    receipt
        .persist_noclobber(stage.path().join(RECEIPT))
        .map_err(|error| error.error)?;
    sync_directory(stage.path())?;
    if let Some(parent) = stage.path().parent() {
        sync_directory(parent)?;
    }
    let path = stage.keep();
    Ok(CopyInfo {
        id,
        path,
        restored_at: Some(restored_at),
    })
}

fn default_copy(base: &Path) -> CopyInfo {
    CopyInfo {
        id: DEFAULT_ID.to_owned(),
        path: base.to_owned(),
        restored_at: None,
    }
}

fn lookup_copy(base: &Path, id: &str) -> Result<CopyInfo> {
    if id == DEFAULT_ID {
        return Ok(default_copy(base));
    }
    let valid = id.strip_prefix(COPY_PREFIX).is_some_and(|suffix| {
        !suffix.is_empty()
            && suffix.len() <= 32
            && suffix.bytes().all(|ch| ch.is_ascii_alphanumeric())
    });
    if !valid {
        return Err(LibraryError::new("恢复库标识无效。"));
    }
    let root = ReadDirectory::open(&base.canonicalize()?)?;
    let folder = root.folder(COPIES_FOLDER)?.folder(id)?;
    let restored_at = read_short(folder.file(RECEIPT)?)?
        .trim()
        .parse::<u64>()
        .map_err(|_| LibraryError::new("恢复库的本地记录无效。"))?;
    folder.file(DATABASE_NAME)?;
    Ok(CopyInfo {
        id: id.to_owned(),
        path: base.join(COPIES_FOLDER).join(id),
        restored_at: Some(restored_at),
    })
}

fn read_short(file: File) -> Result<String> {
    let mut data = String::new();
    file.take(129).read_to_string(&mut data)?;
    if data.len() > 128 {
        return Err(LibraryError::new("本地文献库指针超出长度限制。"));
    }
    Ok(data)
}
