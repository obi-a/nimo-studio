//! Exact scripted performances from recordings or reviewed synthesis.
use crate::{Actor, Voice, approval, rights_ok};
use nimo_core::{
    Error, Project, Result,
    fs::{Lock, atomic_write, hash, hash_bytes, safe_join, write_json},
};
use serde::{Deserialize, Serialize};
use std::{
    fs,
    io::{Read, Write},
    path::{Path, PathBuf},
};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Generation {
    pub run_id: String,
    pub operation_id: String,
    pub variant: u32,
    pub provider: String,
    pub model: String,
    pub voice_id: String,
    pub direction: Direction,
    pub request_sha256: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Direction {
    #[serde(default)]
    pub emotion: Option<String>,
    #[serde(default)]
    pub delivery: Option<String>,
    #[serde(default)]
    pub speed: Option<f64>,
    #[serde(default)]
    pub offset_seconds: Option<f64>,
    #[serde(default)]
    pub target_seconds: Option<f64>,
    #[serde(default)]
    pub pause_after_words: Vec<usize>,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Performance {
    pub schema: String,
    pub id: String,
    pub shot_id: String,
    /// One-based canonical dialogue turn, never inferred from recording contents.
    pub turn: usize,
    pub speaker: String,
    pub transcript: String,
    pub script_sha256: String,
    pub voice_sha256: String,
    pub path: PathBuf,
    pub sha256: String,
    pub duration_seconds: f64,
    pub rights: String,
    pub fixture: bool,
    pub source: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub generation: Option<Generation>,
    pub status: String,
    pub created_at: String,
    pub approved_at: Option<String>,
}

pub fn voice_hash(voice: &Voice) -> Result<String> {
    Ok(hash_bytes(&serde_json::to_vec(voice)?))
}
pub fn script(project: &Project, shot: &str, turn: usize) -> Result<(String, String, String, f64)> {
    let (_, shot) = project.shot(shot)?;
    let dialogue = turn
        .checked_sub(1)
        .and_then(|n| shot.metadata.dialogue.get(n))
        .ok_or_else(|| {
            Error::new(
                2,
                "INVALID_DIALOGUE_TURN",
                "Choose a one-based canonical dialogue turn",
            )
        })?;
    let digest = hash_bytes(&serde_json::to_vec(
        &serde_json::json!({"shot":shot.metadata.id,"turn":turn,"speaker":dialogue.speaker,"text":dialogue.text,"offset_seconds":dialogue.offset_seconds,"shot_duration":shot.metadata.duration_seconds}),
    )?);
    Ok((
        dialogue.speaker.clone(),
        dialogue.text.clone(),
        digest,
        shot.metadata.duration_seconds,
    ))
}
fn record_path(project: &Project, shot: &str, id: &str, approved: bool) -> Result<PathBuf> {
    if !nimo_core::project::valid_slug(id) {
        return Err(Error::new(
            2,
            "INVALID_PERFORMANCE",
            "Invalid performance ID",
        ));
    }
    let (scene, _) = project.shot(shot)?;
    safe_join(
        &project.root,
        scene.directory.join(format!(
            "production/performances/{}/{id}.json",
            if approved { "approved" } else { "candidates" }
        )),
    )
}

pub fn import(
    project: &Project,
    shot: &str,
    turn: usize,
    source: &Path,
    rights: &str,
    fixture: bool,
) -> Result<Performance> {
    register(project, shot, turn, source, rights, fixture, None)
}

pub fn register(
    project: &Project,
    shot: &str,
    turn: usize,
    source: &Path,
    rights: &str,
    fixture: bool,
    generation: Option<Generation>,
) -> Result<Performance> {
    project.ensure_valid()?;
    let (speaker, transcript, script_sha256, duration) = script(project, shot, turn)?;
    let voice = crate::voice(project, &speaker)?;
    if voice.status != "approved"
        || !rights_ok(&voice.rights)
        || !["unknown", "original-fiction", "licensed", "consented"].contains(&rights)
    {
        return Err(Error::new(
            4,
            "VOICE_UNAPPROVED",
            "Import a performance for an approved character voice with valid rights metadata",
        ));
    }
    crate::voices::verify(project, &voice)?;
    let mut bytes = vec![];
    fs::File::open(source)?
        .take(15 * 1024 * 1024 + 1)
        .read_to_end(&mut bytes)?;
    if bytes.len() > 15 * 1024 * 1024 {
        return Err(Error::new(
            2,
            "VOICE_REFERENCE_TOO_LARGE",
            "Recording exceeds 15 MiB",
        ));
    }
    let mut snapshot = tempfile::NamedTempFile::new()?;
    snapshot.write_all(&bytes)?;
    snapshot.flush()?;
    let audio = nimo_media::Ffmpeg::default().inspect_audio(snapshot.path())?;
    if generation.is_none() && audio.duration_seconds > duration {
        return Err(Error::new(
            4,
            "DIALOGUE_TIMING_OVERFLOW",
            "Performance exceeds the editorial shot duration",
        ));
    }
    let digest = hash_bytes(&bytes);
    let extension = if bytes.starts_with(b"RIFF") {
        "wav"
    } else {
        "mp3"
    };
    let path = PathBuf::from(format!("media/performances/{shot}/{digest}.{extension}"));
    let output = nimo_core::storage::resolve(project, &path)?;
    nimo_core::storage::ensure_capacity(&output, bytes.len() as u64)?;
    if output.exists() {
        if hash(&output)? != digest {
            return Err(Error::new(
                4,
                "PERFORMANCE_CHANGED",
                "Stored performance bytes have changed",
            ));
        }
    } else {
        atomic_write(&output, &bytes, false)?;
    }
    if let Some(g) = &generation
        && let Some(record) = list(project, Some(shot), false)?.into_iter().find(|p| {
            p.generation
                .as_ref()
                .is_some_and(|prev| prev.operation_id == g.operation_id)
        })
    {
        if record.sha256 != digest
            || record.turn != turn
            || record.fixture != (fixture || voice.fixture)
        {
            return Err(Error::new(
                4,
                "PERFORMANCE_CHANGED",
                "Previously registered generation differs",
            ));
        }
        return Ok(record);
    }
    let performance = Performance {
        schema: "nimo-performance/0.1".into(),
        id: format!("performance-{}", uuid::Uuid::new_v4()),
        shot_id: shot.into(),
        turn,
        speaker,
        transcript,
        script_sha256,
        voice_sha256: voice_hash(&voice)?,
        path,
        sha256: digest,
        duration_seconds: audio.duration_seconds,
        rights: rights.into(),
        fixture: fixture || voice.fixture,
        source: if generation.is_some() {
            "generated-scripted-performance"
        } else {
            "externally-recorded-scripted-performance"
        }
        .into(),
        generation,
        status: "candidate".into(),
        created_at: chrono::Utc::now().to_rfc3339(),
        approved_at: None,
    };
    write_json(
        &record_path(project, shot, &performance.id, false)?,
        &performance,
        false,
    )?;
    Ok(performance)
}

pub fn list(project: &Project, shot: Option<&str>, pending: bool) -> Result<Vec<Performance>> {
    if let Some(id) = shot {
        project.shot(id)?;
    }
    let mut records = vec![];
    for scene in &project.scenes {
        let relative = scene.directory.join("production/performances/candidates");
        let directory = safe_join(&project.root, &relative)?;
        if !directory.is_dir() {
            continue;
        }
        for entry in fs::read_dir(directory)? {
            let entry = entry?;
            if !entry.path().extension().is_some_and(|e| e == "json") {
                continue;
            }
            let candidate: Performance = serde_json::from_slice(&fs::read(safe_join(
                &project.root,
                relative.join(entry.file_name()),
            )?)?)?;
            if candidate.schema != "nimo-performance/0.1"
                || !scene
                    .shots
                    .iter()
                    .any(|s| s.metadata.id == candidate.shot_id)
                || entry.file_name().to_string_lossy() != format!("{}.json", candidate.id)
            {
                return Err(Error::new(
                    2,
                    "INVALID_PERFORMANCE",
                    "Performance identity, schema or shot association is invalid",
                ));
            }
            if shot.is_some_and(|id| id != candidate.shot_id) {
                continue;
            }
            let approved = record_path(project, &candidate.shot_id, &candidate.id, true)?;
            if approved.is_file() {
                if !pending {
                    let record: Performance = serde_json::from_slice(&fs::read(approved)?)?;
                    if record.id != candidate.id
                        || record.shot_id != candidate.shot_id
                        || record.schema != candidate.schema
                        || record.status != "approved"
                        || record.approved_at.is_none()
                    {
                        return Err(Error::new(
                            2,
                            "INVALID_PERFORMANCE",
                            "Invalid immutable performance approval",
                        ));
                    }
                    records.push(record);
                }
            } else {
                records.push(candidate);
            }
        }
    }
    for scene in &project.scenes {
        let dir = scene
            .directory
            .join("production/performances/scene-approvals");
        let root = safe_join(&project.root, &dir)?;
        if !root.is_dir() {
            continue;
        }
        for entry in fs::read_dir(root)? {
            let name = entry?.file_name();
            if !Path::new(&name).extension().is_some_and(|s| s == "json") {
                continue;
            }
            let batch: Vec<Performance> =
                serde_json::from_slice(&fs::read(safe_join(&project.root, dir.join(name))?)?)?;
            for p in batch {
                if p.status != "approved"
                    || p.approved_at.is_none()
                    || !scene.shots.iter().any(|s| s.metadata.id == p.shot_id)
                {
                    return Err(Error::new(
                        2,
                        "INVALID_PERFORMANCE",
                        "Invalid scene approval",
                    ));
                }
                if let Some(current) = records
                    .iter_mut()
                    .find(|c| c.id == p.id && c.shot_id == p.shot_id)
                    && p.approved_at > current.approved_at
                {
                    *current = p
                }
            }
        }
    }
    if pending {
        records.retain(|p| p.status == "candidate");
    }
    records.sort_by(|a, b| a.created_at.cmp(&b.created_at).then(a.id.cmp(&b.id)));
    Ok(records)
}
pub fn find(project: &Project, id: &str) -> Result<Performance> {
    list(project, None, false)?
        .into_iter()
        .find(|p| p.id == id)
        .ok_or_else(|| Error::new(3, "PERFORMANCE_NOT_FOUND", "Scripted performance not found"))
}
pub fn verify(project: &Project, record: &Performance) -> Result<()> {
    let (speaker, text, digest, duration) = script(project, &record.shot_id, record.turn)?;
    let voice = crate::voice(project, &speaker)?;
    crate::voices::verify(project, &voice)?;
    let path = nimo_core::storage::resolve(project, &record.path)?;
    if record.schema != "nimo-performance/0.1"
        || record.speaker != speaker
        || record.transcript != text
        || record.script_sha256 != digest
        || record.voice_sha256 != voice_hash(&voice)?
        || voice.status != "approved"
        || !rights_ok(&voice.rights)
        || !record.duration_seconds.is_finite()
        || record.duration_seconds <= 0.0
        || record.duration_seconds > duration
        || (voice.fixture && !record.fixture)
        || record.generation.as_ref().is_some_and(|g| {
            voice.voice.as_ref() != Some(&g.voice_id)
                || voice.model != g.model
                || voice
                    .extra
                    .get("synthesis_backend")
                    .and_then(|v| v.as_str())
                    != Some(&g.provider)
                || g.direction.offset_seconds.is_some_and(|v| {
                    !v.is_finite() || v < 0.0 || v + record.duration_seconds > duration
                })
        })
        || hash(&path)? != record.sha256
    {
        return Err(Error::new(
            4,
            "PERFORMANCE_CHANGED",
            "Script, voice assignment, timing or recorded bytes changed; import and review a new performance",
        ));
    }
    Ok(())
}
pub fn approved_for_turn(
    project: &Project,
    shot: &str,
    turn: usize,
) -> Result<Option<Performance>> {
    let record = list(project, Some(shot), false)?
        .into_iter()
        .filter(|p| p.status == "approved" && p.turn == turn)
        .max_by(|a, b| a.approved_at.cmp(&b.approved_at).then(a.id.cmp(&b.id)));
    if let Some(record) = &record {
        verify(project, record)?;
        if !rights_ok(&record.rights) {
            return Err(Error::new(
                4,
                "RIGHTS_REQUIRED",
                "Performance rights are unknown",
            ));
        }
    }
    Ok(record)
}
pub fn approve(project: &Project, id: &str, actor: Actor, confirmed: bool) -> Result<Performance> {
    approval(actor, confirmed)?;
    let mut record = find(project, id)?;
    let _lock = Lock::acquire(&safe_join(
        &project.root,
        format!(".nimo/state/performance-{}.lock", record.shot_id),
    )?)?;
    verify(project, &record)?;
    let (_, shot) = project.shot(&record.shot_id)?;
    if shot.metadata.dialogue[record.turn - 1]
        .offset_seconds
        .unwrap_or(0.0)
        + record.duration_seconds
        > shot.metadata.duration_seconds
    {
        return Err(Error::new(
            4,
            "DIALOGUE_TIMING_OVERFLOW",
            "Performance does not fit its shot",
        ));
    }
    if !rights_ok(&record.rights) {
        return Err(Error::new(
            7,
            "RIGHTS_REQUIRED",
            "Performance approval requires known rights",
        ));
    }
    if record.status == "approved" {
        return Ok(record);
    }
    if record.status != "candidate" {
        return Err(Error::new(
            7,
            "INVALID_PERFORMANCE",
            "Only candidates can be approved",
        ));
    }
    nimo_media::Ffmpeg::default()
        .inspect_audio(&nimo_core::storage::resolve(project, &record.path)?)?;
    record.status = "approved".into();
    record.approved_at = Some(chrono::Utc::now().to_rfc3339());
    write_json(
        &record_path(project, &record.shot_id, id, true)?,
        &record,
        false,
    )?;
    Ok(record)
}

/// Commit all reviewed readings in one immutable write. The caller binds these to a verified WAV.
pub fn approve_batch(
    project: &Project,
    scene: &nimo_core::Scene,
    preview_id: &str,
    records: &[Performance],
    actor: Actor,
    confirmed: bool,
) -> Result<()> {
    approval(actor, confirmed)?;
    if !nimo_core::project::valid_slug(preview_id) || records.is_empty() {
        return Err(Error::new(
            2,
            "INVALID_PREVIEW",
            "Expected a scene preview ID and its readings",
        ));
    }
    let mut locks = vec![];
    let mut approvals = vec![];
    let mut iter = records.iter();
    for shot in &scene.shots {
        if shot.metadata.dialogue.is_empty() {
            continue;
        }
        locks.push(Lock::acquire(&safe_join(
            &project.root,
            format!(".nimo/state/performance-{}.lock", shot.metadata.id),
        )?)?);
        for i in 1..=shot.metadata.dialogue.len() {
            let expected = iter
                .next()
                .ok_or_else(|| Error::new(4, "DIALOGUE_MISSING", "Incomplete preview"))?;
            let mut current = find(project, &expected.id)?;
            verify(project, &current)?;
            if current.shot_id != shot.metadata.id
                || current.turn != i
                || !rights_ok(&current.rights)
                || !matches!(current.status.as_str(), "candidate" | "approved")
                || serde_json::to_value(&current)? != serde_json::to_value(expected)?
            {
                return Err(Error::new(
                    4,
                    "PREVIEW_CHANGED",
                    "Reviewed performances have changed or lack rights",
                ));
            }
            current.status = "approved".into();
            current.approved_at = Some(chrono::Utc::now().to_rfc3339());
            approvals.push(current);
        }
    }
    if iter.next().is_some() {
        return Err(Error::new(4, "INVALID_PREVIEW", "Extra preview readings"));
    }
    write_json(
        &safe_join(
            &project.root,
            scene.directory.join(format!(
                "production/performances/scene-approvals/{preview_id}.json"
            )),
        )?,
        &approvals,
        false,
    )
}
