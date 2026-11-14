use crate::{Error, Result};
use fs2::FileExt;
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File, OpenOptions},
    io::{Read, Write},
    path::{Component, Path, PathBuf},
};

pub fn safe_join(root: &Path, relative: impl AsRef<Path>) -> Result<PathBuf> {
    let relative = relative.as_ref();
    if relative.as_os_str().is_empty()
        || (!cfg!(windows) && relative.to_string_lossy().contains('\\'))
        || relative
            .components()
            .any(|c| !matches!(c, Component::Normal(_) | Component::CurDir))
    {
        return Err(Error::new(
            2,
            "UNSAFE_PATH",
            "Expected a relative path inside the project",
        ));
    }
    let canonical_root = root.canonicalize()?;
    let joined = canonical_root.join(relative);
    let mut ancestor = joined.as_path();
    loop {
        match fs::symlink_metadata(ancestor) {
            Ok(_) => {
                let resolved = ancestor
                    .canonicalize()
                    .map_err(|_| Error::new(2, "UNSAFE_PATH", "Broken symlink in project path"))?;
                if !resolved.starts_with(&canonical_root) {
                    return Err(Error::new(
                        2,
                        "UNSAFE_PATH",
                        "Path escapes project through a symlink",
                    ));
                }
                break;
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                ancestor = ancestor
                    .parent()
                    .ok_or_else(|| Error::new(2, "UNSAFE_PATH", "Path has no safe parent"))?;
            }
            Err(e) => return Err(e.into()),
        }
    }
    Ok(joined)
}

pub fn atomic_write(path: &Path, bytes: &[u8], replace: bool) -> Result<()> {
    let parent = path
        .parent()
        .ok_or_else(|| Error::new(2, "UNSAFE_PATH", "File needs a parent directory"))?;
    fs::create_dir_all(parent)?;
    let mut tmp = tempfile::NamedTempFile::new_in(parent)?;
    tmp.write_all(bytes)?;
    tmp.as_file().sync_all()?;
    let result = if replace {
        tmp.persist(path)
    } else {
        tmp.persist_noclobber(path)
    };
    result.map_err(|e| Error::new(2, "WRITE_CONFLICT", e.error.to_string()))?;
    #[cfg(unix)]
    File::open(parent)?.sync_all()?;
    Ok(())
}

pub fn write_json(path: &Path, value: &impl serde::Serialize, replace: bool) -> Result<()> {
    atomic_write(path, &serde_json::to_vec_pretty(value)?, replace)
}
pub fn hash(path: &Path) -> Result<String> {
    let mut file = File::open(path)?;
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 65536];
    loop {
        let count = file.read(&mut buf)?;
        if count == 0 {
            break;
        }
        hasher.update(&buf[..count]);
    }
    Ok(hex::encode(hasher.finalize()))
}
pub fn hash_bytes(bytes: &[u8]) -> String {
    hex::encode(Sha256::digest(bytes))
}

pub struct Lock {
    file: File,
}
impl Lock {
    pub fn acquire(path: &Path) -> Result<Self> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        let file = OpenOptions::new()
            .create(true)
            .truncate(false)
            .read(true)
            .write(true)
            .open(path)?;
        file.try_lock_exclusive()
            .map_err(|_| Error::new(4, "LOCKED", "Another process owns this operation"))?;
        Ok(Self { file })
    }
}
impl Drop for Lock {
    fn drop(&mut self) {
        let _ = FileExt::unlock(&self.file);
    }
}

pub fn sorted_dirs(path: &Path) -> Result<Vec<PathBuf>> {
    if !path.exists() {
        return Ok(vec![]);
    }
    let mut dirs = vec![];
    for entry in fs::read_dir(path)? {
        let entry = entry?;
        if entry.file_type()?.is_dir() || entry.file_type()?.is_symlink() {
            dirs.push(entry.path());
        }
    }
    dirs.sort();
    Ok(dirs)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn native_relative_paths_are_safe() {
        let dir = tempfile::tempdir().unwrap();
        let native = Path::new("scenes").join("SC001-arrival").join("scene.md");
        assert_eq!(
            safe_join(dir.path(), &native).unwrap(),
            dir.path().canonicalize().unwrap().join(native)
        );
        #[cfg(windows)]
        assert!(safe_join(dir.path(), r"scenes\SC001-arrival\scene.md").is_ok());
        #[cfg(not(windows))]
        assert!(safe_join(dir.path(), r"scenes\SC001-arrival\scene.md").is_err());
    }
    #[test]
    fn native_separators_do_not_allow_traversal_or_rooted_paths() {
        let dir = tempfile::tempdir().unwrap();
        for relative in ["", "..", "../outside", "scenes/../../outside", "/outside"] {
            assert!(safe_join(dir.path(), relative).is_err(), "{relative}");
        }
        assert!(safe_join(dir.path(), Path::new("scenes").join("..").join("outside")).is_err());
        #[cfg(windows)]
        for relative in [
            r"..\outside",
            r"scenes\..\..\outside",
            r"C:\outside",
            r"C:outside",
            r"\outside",
            r"\\server\share\outside",
            r"\\?\C:\outside",
        ] {
            assert!(safe_join(dir.path(), relative).is_err(), "{relative}");
        }
    }
    #[test]
    fn paths_and_immutable_writes() {
        let dir = tempfile::tempdir().unwrap();
        assert!(safe_join(dir.path(), "../outside").is_err());
        let p = safe_join(dir.path(), "a/data.json").unwrap();
        atomic_write(&p, b"first", false).unwrap();
        assert!(atomic_write(&p, b"second", false).is_err());
        assert_eq!(fs::read(&p).unwrap(), b"first");
        atomic_write(&p, b"third", true).unwrap();
        assert_eq!(fs::read(p).unwrap(), b"third");
    }
    #[cfg(unix)]
    #[test]
    fn symlink_escape_and_lock_conflict() {
        let root = tempfile::tempdir().unwrap();
        let outside = tempfile::tempdir().unwrap();
        std::os::unix::fs::symlink(outside.path(), root.path().join("escape")).unwrap();
        assert!(safe_join(root.path(), "escape/file").is_err());
        let _lock = Lock::acquire(&root.path().join("lock")).unwrap();
        assert!(Lock::acquire(&root.path().join("lock")).is_err());
    }
}
