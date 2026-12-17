//! Logical media paths remain portable while a local media root can live on a mounted drive.
use crate::{Error, Project, Result, fs::safe_join};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};

fn settings(project: &Project) -> Result<(PathBuf, bool)> {
    let config = crate::config::effective(Some(project))?;
    for key in ["storage.media_backend", "storage.media_root"] {
        if config[key]
            .get("value")
            .is_some_and(|value| !value.is_string() || value.as_str() == Some(""))
        {
            return Err(Error::new(
                2,
                "INVALID_CONFIG_VALUE",
                format!("{key} must be a nonempty string"),
            ));
        }
    }
    let backend = config["storage.media_backend"]["value"]
        .as_str()
        .unwrap_or("local");
    if backend != "local" {
        return Err(Error::new(
            2,
            "STORAGE_BACKEND_UNSUPPORTED",
            "Retained media uses local storage; S3 is a separate optional delivery setting",
        ));
    }
    let configured = PathBuf::from(
        config["storage.media_root"]["value"]
            .as_str()
            .unwrap_or("media"),
    );
    if configured.is_absolute() {
        let canonical = configured.canonicalize().map_err(|_| {
            Error::new(
                4,
                "MEDIA_ROOT_UNAVAILABLE",
                "Configured media drive is unavailable; mount it or select the correct root",
            )
        })?;
        if !canonical.is_dir() {
            return Err(Error::new(
                4,
                "MEDIA_ROOT_UNAVAILABLE",
                "Configured media root is not a directory",
            ));
        }
        Ok((canonical, true))
    } else {
        Ok((safe_join(&project.root, &configured)?, false))
    }
}

pub fn root(project: &Project) -> Result<PathBuf> {
    Ok(settings(project)?.0)
}

/// `media/...` is a project-manifest namespace, not an arbitrary absolute pathname.
/// Legacy paths outside this namespace retain their original project-relative meaning.
pub fn resolve(project: &Project, relative: impl AsRef<Path>) -> Result<PathBuf> {
    let relative = relative.as_ref();
    // Always validate the logical path first, even when the actual media root is external.
    safe_join(&project.root, relative)?;
    if let Ok(suffix) = relative.strip_prefix("media") {
        let (root, external) = settings(project)?;
        if suffix.as_os_str().is_empty() {
            return Ok(root);
        }
        if external {
            safe_join(&root, suffix)
        } else {
            safe_join(
                &project.root,
                root.strip_prefix(&project.root)
                    .map_err(|_| {
                        Error::new(2, "UNSAFE_PATH", "Local media root escaped the project")
                    })?
                    .join(suffix),
            )
        }
    } else {
        safe_join(&project.root, relative)
    }
}

pub fn readiness(project: &Project) -> Value {
    match root(project) {
        Ok(path) => {
            let mut ancestor = path.as_path();
            while !ancestor.exists() {
                let Some(parent) = ancestor.parent() else {
                    break;
                };
                ancestor = parent;
            }
            json!({"backend":"local","media_root":path,"available":true,"exists":path.is_dir(),"available_bytes":fs2::available_space(ancestor).ok(),"permissions_readonly":std::fs::metadata(ancestor).map(|m|m.permissions().readonly()).ok(),"cloud_storage_required":false})
        }
        Err(error) => {
            json!({"backend":"local","available":false,"code":error.code,"message":error.message,"cloud_storage_required":false})
        }
    }
}

pub fn ensure_capacity(path: &Path, required: u64) -> Result<()> {
    let mut ancestor = path;
    while !ancestor.exists() {
        ancestor = ancestor.parent().ok_or_else(|| {
            Error::new(
                4,
                "MEDIA_ROOT_UNAVAILABLE",
                "No available parent for media output",
            )
        })?;
    }
    if ancestor.is_file() {
        ancestor = ancestor.parent().ok_or_else(|| {
            Error::new(
                4,
                "MEDIA_ROOT_UNAVAILABLE",
                "Media output needs a directory",
            )
        })?;
    }
    if fs2::available_space(ancestor)? < required {
        return Err(Error::new(
            8,
            "INSUFFICIENT_DISK_SPACE",
            "Not enough space on the selected media drive; free space and resume the existing job",
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn local_and_mounted_roots_preserve_legacy_paths_and_reject_escapes() {
        let project_dir = tempfile::tempdir().unwrap();
        let media_dir = tempfile::tempdir().unwrap();
        let project_root = project_dir.path().join("film");
        crate::scaffold::create(
            "Storage fixture",
            "empty",
            Some(&project_root),
            false,
            false,
        )
        .unwrap();
        let project = Project::load(&project_root).unwrap();
        assert_eq!(
            resolve(&project, "media/takes/one.mp4").unwrap(),
            project.root.join("media/takes/one.mp4")
        );
        crate::config::set(
            Some(&project),
            "project",
            "storage.media_root",
            media_dir.path().to_str().unwrap(),
        )
        .unwrap();
        let mounted_root = media_dir.path().canonicalize().unwrap();
        assert_eq!(
            resolve(&project, "media/takes/one.mp4").unwrap(),
            mounted_root.join("takes").join("one.mp4")
        );
        assert_eq!(
            resolve(&project, "scenes/legacy.mp4").unwrap(),
            project.root.join("scenes/legacy.mp4")
        );
        for path in ["media/../secret", "../secret", "/tmp/secret"] {
            assert!(resolve(&project, path).is_err());
        }
        crate::config::set(
            Some(&project),
            "project",
            "storage.media_root",
            media_dir.path().join("unmounted").to_str().unwrap(),
        )
        .unwrap();
        assert_eq!(
            resolve(&project, "media/takes/one.mp4").unwrap_err().code,
            "MEDIA_ROOT_UNAVAILABLE"
        );
        assert!(!media_dir.path().join("unmounted").exists());
    }
}
