use crate::{
    Error, PROJECT_SCHEMA, Result,
    fs::{atomic_write, safe_join},
    project::{Defaults, Paths, Production, ProjectConfig, slug},
};
use serde_json::{Value, json};
use std::{
    fs,
    path::{Path, PathBuf},
};

fn legacy_root(start: &Path) -> Result<PathBuf> {
    let canonical = start.canonicalize()?;
    canonical
        .ancestors()
        .find(|p| p.join("studio.toml").is_file())
        .map(PathBuf::from)
        .ok_or_else(|| Error::new(3, "LEGACY_PROJECT_NOT_FOUND", "No studio.toml found"))
}
pub fn migrate(start: &Path, from: &str, apply: bool) -> Result<Value> {
    if from != "studio-0.1" {
        return Err(Error::new(
            2,
            "UNSUPPORTED_MIGRATION",
            "Supported migration: studio-0.1",
        ));
    }
    let root = legacy_root(start)?;
    if root.join("nimo.toml").exists() {
        return Err(Error::new(
            2,
            "MIGRATION_CONFLICT",
            "nimo.toml already exists; migration will not overwrite it",
        ));
    }
    let source = safe_join(&root, "studio.toml")?;
    let original = fs::read(&source)?;
    let legacy: toml::Value = toml::from_str(
        std::str::from_utf8(&original)
            .map_err(|_| Error::new(2, "INVALID_LEGACY", "studio.toml must be UTF-8"))?,
    )
    .map_err(|e| Error::new(2, "INVALID_LEGACY", e.to_string()))?;
    let mut warnings = vec![];
    let title = legacy
        .get("title")
        .and_then(|v| v.as_str())
        .unwrap_or("Migrated Film");
    let raw_id = legacy
        .get("project_id")
        .and_then(|v| v.as_str())
        .unwrap_or(title);
    let mut config = ProjectConfig {
        schema: PROJECT_SCHEMA.into(),
        id: slug(raw_id)?,
        title: title.into(),
        kind: legacy
            .get("kind")
            .and_then(|v| v.as_str())
            .unwrap_or("film")
            .into(),
        paths: Paths::default(),
        defaults: Defaults::default(),
        production: Production::default(),
        extra: Default::default(),
    };
    if let Some(paths) = legacy.get("paths") {
        config.paths = paths
            .clone()
            .try_into()
            .map_err(|e| Error::new(2, "INVALID_LEGACY", format!("Invalid legacy paths: {e}")))?;
    }
    let settings = legacy.get("video").or_else(|| legacy.get("defaults"));
    if let Some(settings) = settings {
        config.defaults = settings.clone().try_into().map_err(|e| {
            Error::new(
                2,
                "INVALID_LEGACY",
                format!("Invalid legacy video settings: {e}"),
            )
        })?;
    }
    if let Some(production) = legacy.get("production") {
        config.production = production.clone().try_into().map_err(|e| {
            Error::new(
                2,
                "INVALID_LEGACY",
                format!("Invalid legacy production settings: {e}"),
            )
        })?;
    }
    if config.production.reference_policy != "approved-only"
        || !config.production.require_approved_voices_for_dialogue
        || !config.production.require_explicit_spend_approval
    {
        warnings.push("Unsafe legacy production policies require explicit review; original settings retained in legacy extension");
        config.production = Production::default();
    }
    if let Some(storage) = legacy.get("storage") {
        config.extra.insert("storage".into(), storage.clone());
    }
    // Retain the complete source metadata; unsupported fields can never disappear silently.
    config.extra.insert("legacy".into(), legacy.clone());
    warnings.push(
        "Scene, shot, and production prose are preserved; validate references after migration",
    );
    let output = toml::to_string_pretty(&config)
        .map_err(|e| Error::new(2, "MIGRATION_ERROR", e.to_string()))?;
    for path in [
        &config.paths.scenes,
        &config.paths.characters,
        &config.paths.vehicles,
        &config.paths.locations,
        &config.paths.canon,
    ] {
        safe_join(&root, path)?;
    }
    let backup = (1..=999999)
        .map(|n| format!("studio.toml.backup-{n:03}"))
        .find(|p| !root.join(p).exists())
        .ok_or_else(|| Error::new(2, "BACKUP_EXHAUSTED", "No backup filename available"))?;
    if apply {
        let _lock = crate::fs::Lock::acquire(&safe_join(&root, ".nimo/state/migration.lock")?)?;
        if fs::read(&source)? != original {
            return Err(Error::new(
                2,
                "MIGRATION_CONFLICT",
                "Legacy source changed since preview",
            ));
        }
        atomic_write(&safe_join(&root, &backup)?, &original, false)?;
        atomic_write(&safe_join(&root, "nimo.toml")?, output.as_bytes(), false)?;
    }
    Ok(
        json!({"applied":apply,"root":root,"backup":backup,"warnings":warnings,"original":String::from_utf8_lossy(&original),"proposed":output,"changes":["studio.toml → nimo.toml","project_id → id","format_version → schema","video → defaults","original metadata → legacy extension"]}),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Cursor, Read, Write};
    #[test]
    fn zip_migration_is_previewable_and_preserves_prose() {
        let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
        for (path, bytes) in [
            (
                "film/studio.toml",
                "format_version = \"0.1\"\nproject_id = \"legacy-film\"\ntitle = \"Legacy Film\"\ncustom = \"preserve\"\n",
            ),
            (
                "film/scenes/SC001-arrival/scene.md",
                "Original private-free fixture prose.\r\n",
            ),
        ] {
            zip.start_file(path, zip::write::SimpleFileOptions::default())
                .unwrap();
            zip.write_all(bytes.as_bytes()).unwrap();
        }
        let bytes = zip.finish().unwrap().into_inner();
        let root = tempfile::tempdir().unwrap();
        let mut archive = zip::ZipArchive::new(Cursor::new(bytes)).unwrap();
        for i in 0..archive.len() {
            let mut file = archive.by_index(i).unwrap();
            let path = root.path().join(file.enclosed_name().unwrap());
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            let mut data = vec![];
            file.read_to_end(&mut data).unwrap();
            fs::write(path, data).unwrap();
        }
        let project = root.path().join("film");
        let scene = project.join("scenes/SC001-arrival/scene.md");
        let before = fs::read(&scene).unwrap();
        migrate(&project, "studio-0.1", false).unwrap();
        assert!(!project.join("nimo.toml").exists());
        assert!(!project.join(".nimo").exists());
        migrate(&project, "studio-0.1", true).unwrap();
        assert_eq!(fs::read(scene).unwrap(), before);
        assert!(project.join("studio.toml.backup-001").exists());
        let config: ProjectConfig =
            toml::from_str(&fs::read_to_string(project.join("nimo.toml")).unwrap()).unwrap();
        assert_eq!(config.extra["legacy"]["custom"].as_str(), Some("preserve"));
        assert!(migrate(&project, "studio-0.1", true).is_err());
    }
}
