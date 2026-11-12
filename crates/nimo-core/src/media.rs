//! Portable take and selection records; media bytes may be absent after a Git clone.
use crate::{
    Error, Project, Result, Scene,
    fs::{Lock, atomic_write, safe_join, write_json},
    project::valid_slug,
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{collections::BTreeMap, fs, path::PathBuf};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AudioTrack {
    pub path: PathBuf,
    pub sha256: String,
    pub speaker: String,
    pub transcript: String,
    pub offset_seconds: f64,
    #[serde(default)]
    pub fixture: bool,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Take {
    pub schema: String,
    pub id: String,
    pub shot_id: String,
    pub path: PathBuf,
    pub sha256: String,
    pub fixture: bool,
    pub source: String,
    pub created_at: String,
    #[serde(default)]
    pub audio: Vec<AudioTrack>,
    #[serde(default)]
    pub provenance: Value,
    #[serde(default)]
    pub qc: Value,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Selection {
    pub take_id: String,
    pub status: String,
    pub event_id: String,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Selections {
    pub schema: String,
    pub selections: BTreeMap<String, Selection>,
}
pub fn selections(project: &Project, scene: &Scene) -> Result<Selections> {
    let path = safe_join(
        &project.root,
        scene.directory.join("production/selected-takes.yaml"),
    )?;
    if !path.exists() {
        return Ok(Selections {
            schema: "nimo-selections/0.1".into(),
            selections: Default::default(),
        });
    }
    let value: Selections = serde_saphyr::from_str(&fs::read_to_string(path)?)
        .map_err(|e| Error::new(2, "INVALID_SELECTIONS", e.to_string()))?;
    if value.schema != "nimo-selections/0.1" {
        return Err(Error::new(
            2,
            "UNSUPPORTED_SCHEMA",
            "Unsupported selection schema",
        ));
    }
    Ok(value)
}
pub fn takes(project: &Project, scene: &Scene) -> Result<Vec<Take>> {
    let dir = safe_join(&project.root, scene.directory.join("production/takes"))?;
    let mut takes = vec![];
    if !dir.exists() {
        return Ok(takes);
    }
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        if entry.path().extension().is_some_and(|e| e == "json") {
            let rel = scene
                .directory
                .join("production/takes")
                .join(entry.file_name());
            takes.push(read_take(project, scene, &rel)?);
        }
    }
    takes.sort_by(|a, b| a.created_at.cmp(&b.created_at));
    Ok(takes)
}
fn read_take(project: &Project, scene: &Scene, relative: &std::path::Path) -> Result<Take> {
    let take: Take = serde_json::from_slice(&fs::read(safe_join(&project.root, relative)?)?)?;
    if take.schema != "nimo-take/0.1"
        || !valid_slug(&take.id)
        || !scene.shots.iter().any(|s| s.metadata.id == take.shot_id)
    {
        return Err(Error::new(
            2,
            "INVALID_TAKE",
            "Take schema, ID, or shot association is invalid",
        ));
    }
    safe_join(&project.root, &take.path)?;
    for audio in &take.audio {
        safe_join(&project.root, &audio.path)?;
    }
    Ok(take)
}
pub fn take(project: &Project, scene: &Scene, id: &str) -> Result<Take> {
    if !valid_slug(id) {
        return Err(Error::new(
            2,
            "INVALID_TAKE_ID",
            "Take IDs must be safe identifiers",
        ));
    }
    let relative = scene.directory.join(format!("production/takes/{id}.json"));
    if !safe_join(&project.root, &relative)?.exists() {
        return Err(Error::new(
            3,
            "TAKE_NOT_FOUND",
            format!("Take {id} not found"),
        ));
    }
    read_take(project, scene, &relative)
}
pub fn register(project: &Project, scene: &Scene, take: &Take) -> Result<()> {
    if !valid_slug(&take.id) || !scene.shots.iter().any(|s| s.metadata.id == take.shot_id) {
        return Err(Error::new(2, "INVALID_TAKE", "Invalid take ID or shot"));
    }
    write_json(
        &safe_join(
            &project.root,
            scene
                .directory
                .join(format!("production/takes/{}.json", take.id)),
        )?,
        take,
        false,
    )
}
pub fn select(project: &Project, shot_id: &str, take_id: &str, status: &str) -> Result<Selection> {
    if !["demo", "provisional", "approved"].contains(&status) {
        return Err(Error::new(
            2,
            "INVALID_SELECTION",
            "Invalid selection state",
        ));
    }
    let (scene, _) = project.shot(shot_id)?;
    let selected = take(project, scene, take_id)?;
    if selected.shot_id != shot_id {
        return Err(Error::new(
            2,
            "TAKE_SHOT_MISMATCH",
            "Take belongs to a different shot",
        ));
    }
    let path = safe_join(&project.root, &selected.path)?;
    if !path.is_file() || crate::fs::hash(&path)? != selected.sha256 {
        return Err(Error::new(
            8,
            "TAKE_MEDIA_CHANGED",
            "Restore the registered take media before selecting or approving it",
        ));
    }
    for audio in &selected.audio {
        let path = safe_join(&project.root, &audio.path)?;
        if !path.is_file() || crate::fs::hash(&path)? != audio.sha256 {
            return Err(Error::new(
                8,
                "TAKE_AUDIO_CHANGED",
                "Restore the registered dialogue before selecting or approving the take",
            ));
        }
    }
    let _lock = Lock::acquire(&safe_join(
        &project.root,
        format!(".nimo/state/selections-{}.lock", scene.document.metadata.id),
    )?)?;
    let mut index = selections(project, scene)?;
    if status != "approved"
        && index
            .selections
            .get(shot_id)
            .is_some_and(|s| s.status == "approved")
    {
        return Err(Error::new(
            7,
            "APPROVED_TAKE_PINNED",
            "An approved take may only be replaced by the director",
        ));
    }
    let event_id = format!("selection-{}", uuid::Uuid::new_v4());
    let selection = Selection {
        take_id: take_id.into(),
        status: status.into(),
        event_id: event_id.clone(),
    };
    write_json(
        &safe_join(
            &project.root,
            scene
                .directory
                .join(format!("production/selections/{event_id}.json")),
        )?,
        &serde_json::json!({"schema":"nimo-selection-event/0.1","shot_id":shot_id,"selection":selection,"at":chrono::Utc::now().to_rfc3339()}),
        false,
    )?;
    index.selections.insert(shot_id.into(), selection.clone());
    let yaml = serde_saphyr::to_string(&index)
        .map_err(|e| Error::new(2, "INVALID_SELECTIONS", e.to_string()))?;
    atomic_write(
        &safe_join(
            &project.root,
            scene.directory.join("production/selected-takes.yaml"),
        )?,
        yaml.as_bytes(),
        true,
    )?;
    Ok(selection)
}
