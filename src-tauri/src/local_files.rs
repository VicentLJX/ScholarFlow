#[cfg(not(unix))]
use std::{fs, path::PathBuf};
use std::{fs::File, io, path::Path};

#[cfg(unix)]
pub(crate) struct ReadDirectory(File);

#[cfg(unix)]
impl ReadDirectory {
    pub(crate) fn open(path: &Path) -> io::Result<Self> {
        if !path.is_absolute() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "源目录必须使用绝对路径",
            ));
        }
        use rustix::fs::{openat, Mode, OFlags};
        let mut folder = File::open("/")?;
        for part in path.components() {
            if let std::path::Component::Normal(part) = part {
                folder = openat(
                    &folder,
                    part,
                    OFlags::RDONLY | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC,
                    Mode::empty(),
                )?
                .into();
            }
        }
        Ok(Self(folder))
    }

    pub(crate) fn file(&self, name: &str) -> io::Result<File> {
        validate_component(name)?;
        use rustix::fs::{openat, Mode, OFlags};
        let file: File = openat(
            &self.0,
            name,
            OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::CLOEXEC,
            Mode::empty(),
        )?
        .into();
        if file.metadata()?.is_file() {
            Ok(file)
        } else {
            Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "源文件不是普通文件",
            ))
        }
    }

    pub(crate) fn folder(&self, name: &str) -> io::Result<Self> {
        validate_component(name)?;
        use rustix::fs::{openat, Mode, OFlags};
        Ok(Self(
            openat(
                &self.0,
                name,
                OFlags::RDONLY | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC,
                Mode::empty(),
            )?
            .into(),
        ))
    }

    pub(crate) fn contains(&self, name: &str) -> io::Result<bool> {
        validate_component(name)?;
        use rustix::fs::{statat, AtFlags};
        match statat(&self.0, name, AtFlags::SYMLINK_NOFOLLOW) {
            Err(rustix::io::Errno::NOENT) => Ok(false),
            Err(error) => Err(error.into()),
            Ok(_) => Ok(true),
        }
    }
}

#[cfg(not(unix))]
pub(crate) struct ReadDirectory(PathBuf);

#[cfg(not(unix))]
impl ReadDirectory {
    pub(crate) fn open(path: &Path) -> io::Result<Self> {
        if !path.is_absolute() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "源目录必须使用绝对路径",
            ));
        }
        Ok(Self(path.to_owned()))
    }

    pub(crate) fn file(&self, name: &str) -> io::Result<File> {
        validate_component(name)?;
        let path = self.0.join(name);
        if !fs::symlink_metadata(&path)?.is_file() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "源文件不是普通文件",
            ));
        }
        File::open(path)
    }

    pub(crate) fn folder(&self, name: &str) -> io::Result<Self> {
        validate_component(name)?;
        let path = self.0.join(name);
        if !fs::symlink_metadata(&path)?.is_dir() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "源路径不是目录",
            ));
        }
        Ok(Self(path))
    }

    pub(crate) fn contains(&self, name: &str) -> io::Result<bool> {
        validate_component(name)?;
        match fs::symlink_metadata(self.0.join(name)) {
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(false),
            Err(error) => Err(error),
            Ok(_) => Ok(true),
        }
    }
}

fn validate_component(name: &str) -> io::Result<()> {
    let mut components = Path::new(name).components();
    if matches!(components.next(), Some(std::path::Component::Normal(value)) if value == name)
        && components.next().is_none()
    {
        return Ok(());
    }
    Err(io::Error::new(
        io::ErrorKind::InvalidInput,
        "源路径包含不允许的组件",
    ))
}
