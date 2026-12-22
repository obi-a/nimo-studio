//! Local, versioned import and explicit director approval of imported voices and original design auditions.
use crate::{Actor, Voice, approval, rights_ok};
use nimo_core::{
    Error, Project, Result,
    fs::{Lock, atomic_write, hash, hash_bytes, safe_join},
    project::valid_slug,
};
use serde_json::{Value, json};
use std::{
    fs,
    io::{Read, Write},
    path::{Path, PathBuf},
};

pub struct ImportOptions<'a> {
    pub file: Option<&'a Path>,
    pub model: Option<&'a str>,
    pub provider: &'a str,
    pub voice_id: Option<&'a str>,
    pub rights: &'a str,
    pub transcript: Option<&'a str>,
    pub fixture: bool,
}

fn directory(project: &Project, character: &str) -> Result<PathBuf> {
    let entity = project.entity(character)?;
    if entity.kind != "character" {
        return Err(Error::new(
            2,
            "INVALID_VOICE_ENTITY",
            "Voice assets belong to characters",
        ));
    }
    Ok(entity.directory.join("voices"))
}

fn yaml(voice: &Voice) -> Result<Vec<u8>> {
    serde_saphyr::to_string(voice)
        .map(String::into_bytes)
        .map_err(|_| Error::new(2, "INVALID_VOICE", "Cannot serialize voice asset"))
}
fn validate_record(voice: &Voice, character: &str, id: &str) -> Result<()> {
    if voice.schema != "nimo-voice/0.1"
        || voice.character_id != character
        || voice.extra.get("asset_id").and_then(Value::as_str) != Some(id)
        || !["candidate", "approved", "deprecated"].contains(&voice.status.as_str())
        || voice.model.trim().is_empty()
        || (voice.voice.is_some() && voice.reference.is_some())
    {
        return Err(Error::new(
            2,
            "INVALID_VOICE",
            "Imported voice identity, schema, status or synthesis source is invalid",
        ));
    }
    Ok(())
}

pub fn import(project: &Project, character: &str, options: ImportOptions<'_>) -> Result<Voice> {
    register(project, character, options, None)
}

pub fn register(
    project: &Project,
    character: &str,
    options: ImportOptions<'_>,
    design: Option<Value>,
) -> Result<Voice> {
    project.ensure_valid()?;
    let base = directory(project, character)?;
    if (design.is_some() && (options.file.is_none() || options.voice_id.is_some()))
        || (options.file.is_none() && options.voice_id.is_none())
        || !valid_slug(options.provider)
        || options.voice_id.is_some_and(|id| id.trim().is_empty())
        || options.model.is_some_and(|id| id.trim().is_empty())
        || !["unknown", "original-fiction", "licensed", "consented"].contains(&options.rights)
    {
        return Err(Error::new(
            2,
            "INVALID_VOICE",
            "Supply an audio file or real voice ID, a provider slug, and valid rights",
        ));
    }
    // Validate before taking a write lock or changing project state.
    let recording = if let Some(source) = options.file {
        if fs::metadata(source)?.len() > 15 * 1024 * 1024 {
            return Err(Error::new(
                2,
                "VOICE_REFERENCE_TOO_LARGE",
                "Recording exceeds 15 MiB",
            ));
        }
        let mut bytes = Vec::new();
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
        let probe = nimo_media::Ffmpeg::default().inspect_audio(snapshot.path())?;
        let extension = if bytes.starts_with(b"RIFF") {
            "wav"
        } else {
            "mp3"
        };
        Some((hash_bytes(&bytes), bytes, extension, probe))
    } else {
        None
    };
    let _lock = Lock::acquire(&safe_join(
        &project.root,
        format!(".nimo/state/voice-{character}.lock"),
    )?)?;
    if let Some(info) = &design
        && let Some(existing) = records(project, Some(character), false)?
            .into_iter()
            .find(|v| v.extra.get("design") == Some(info))
    {
        verify(project, &existing)?;
        if recording
            .as_ref()
            .is_none_or(|r| existing.extra["sample"]["sha256"] != r.0)
            || existing.fixture != options.fixture
        {
            return Err(Error::new(
                4,
                "VOICE_REFERENCE_CHANGED",
                "Previously registered audition differs",
            ));
        }
        return Ok(existing);
    }
    let candidates = safe_join(&project.root, base.join("candidates"))?;
    let mut version = 1;
    if candidates.is_dir() {
        for entry in fs::read_dir(&candidates)? {
            let entry = entry?;
            if entry.path().extension().is_some_and(|e| e == "yaml") {
                let record: Voice = serde_saphyr::from_str(&fs::read_to_string(safe_join(
                    &project.root,
                    base.join("candidates").join(entry.file_name()),
                )?)?)
                .map_err(|_| Error::new(2, "INVALID_VOICE", "Invalid imported voice record"))?;
                let previous = record
                    .extra
                    .get("version")
                    .and_then(Value::as_u64)
                    .ok_or_else(|| {
                        Error::new(2, "INVALID_VOICE", "Imported voice version is missing")
                    })?;
                version = version.max(
                    previous
                        .checked_add(1)
                        .ok_or_else(|| Error::new(2, "INVALID_VOICE", "Voice version overflow"))?,
                );
            }
        }
    }
    let id = format!("{character}-voice-v{version:03}");
    let mut voice = Voice {
        schema: "nimo-voice/0.1".into(),
        character_id: character.into(),
        model: options.model.unwrap_or("not-configured").into(),
        voice: options.voice_id.map(str::to_owned),
        reference: None,
        reference_sha256: None,
        language: project.config.defaults.language.clone(),
        style: String::new(),
        status: "candidate".into(),
        fixture: options.fixture,
        rights: options.rights.into(),
        approved_at: None,
        extra: Default::default(),
    };
    voice.extra.insert("asset_id".into(), json!(id));
    voice.extra.insert("version".into(), json!(version));
    voice
        .extra
        .insert("source_provider".into(), json!(options.provider));
    voice
        .extra
        .insert("source".into(), json!("externally-prepared"));
    voice.extra.insert(
        "synthesis_backend".into(),
        json!(if options.provider == "elevenlabs" {
            "elevenlabs"
        } else {
            "openrouter"
        }),
    );
    if let Some(info) = design {
        voice.extra.insert("source".into(), json!("voice-design"));
        voice.extra.insert("design".into(), info);
    }
    if let Some(transcript) = options.transcript {
        voice
            .extra
            .insert("reference_transcript".into(), json!(transcript));
    }
    if let Some((digest, bytes, extension, probe)) = recording {
        let relative = base.join(format!("recordings/{digest}.{extension}"));
        let path = safe_join(&project.root, &relative)?;
        if path.exists() {
            if hash(&path)? != digest {
                return Err(Error::new(
                    4,
                    "VOICE_REFERENCE_CHANGED",
                    "Stored recording no longer matches its content hash",
                ));
            }
        } else {
            atomic_write(&path, &bytes, false)?;
        }
        voice
            .extra
            .insert("audio".into(), serde_json::to_value(probe)?);
        if options.voice_id.is_some() || voice.extra.contains_key("design") {
            // A listening sample does not implicitly authorize cloning.
            voice
                .extra
                .insert("sample".into(), json!({"path":relative,"sha256":digest}));
        } else {
            voice.reference = Some(relative);
            voice.reference_sha256 = Some(digest);
        }
    }
    atomic_write(
        &safe_join(&project.root, base.join(format!("candidates/{id}.yaml")))?,
        &yaml(&voice)?,
        false,
    )?;
    Ok(voice)
}

pub fn verify(project: &Project, voice: &Voice) -> Result<()> {
    directory(project, &voice.character_id)?;
    if let Some(relative) = &voice.reference {
        let path = safe_join(&project.root, relative)?;
        if !path.is_file() || voice.reference_sha256.as_deref() != Some(hash(&path)?.as_str()) {
            return Err(Error::new(
                4,
                "VOICE_REFERENCE_CHANGED",
                "Voice reference is missing or has changed",
            ));
        }
    }
    if let Some(sample) = voice.extra.get("sample") {
        let relative = sample["path"]
            .as_str()
            .ok_or_else(|| Error::new(2, "INVALID_VOICE", "Sample path is missing"))?;
        let path = safe_join(&project.root, relative)?;
        if !path.is_file() || sample["sha256"].as_str() != Some(hash(&path)?.as_str()) {
            return Err(Error::new(
                4,
                "VOICE_REFERENCE_CHANGED",
                "Voice listening sample is missing or has changed",
            ));
        }
    }
    Ok(())
}

pub fn list(project: &Project, character: Option<&str>, pending: bool) -> Result<Vec<Voice>> {
    // Retired auditions retain their version and receipt for inspection and
    // recovery. Only the director's explicit status change retires a sample.
    let mut voices = records(project, character, pending)?;
    voices.retain(|v| v.status != "deprecated");
    Ok(voices)
}

fn records(project: &Project, character: Option<&str>, pending: bool) -> Result<Vec<Voice>> {
    if let Some(character) = character {
        directory(project, character)?;
    }
    let mut records = vec![];
    for entity in &project.entities {
        let id = &entity.document.metadata.id;
        if entity.kind != "character" || character.is_some_and(|expected| expected != id) {
            continue;
        }
        let base = directory(project, id)?;
        let candidates = safe_join(&project.root, base.join("candidates"))?;
        if !candidates.is_dir() {
            continue;
        }
        for entry in fs::read_dir(candidates)? {
            let entry = entry?;
            if !entry.path().extension().is_some_and(|e| e == "yaml") {
                continue;
            }
            let relative = base.join("candidates").join(entry.file_name());
            let candidate: Voice =
                serde_saphyr::from_str(&fs::read_to_string(safe_join(&project.root, relative)?)?)
                    .map_err(|_| Error::new(2, "INVALID_VOICE", "Invalid imported voice record"))?;
            let asset = candidate
                .extra
                .get("asset_id")
                .and_then(Value::as_str)
                .filter(|s| valid_slug(s))
                .ok_or_else(|| Error::new(2, "INVALID_VOICE", "Invalid voice asset ID"))?;
            validate_record(&candidate, id, asset)?;
            if entry.file_name().to_string_lossy() != format!("{asset}.yaml") {
                return Err(Error::new(
                    2,
                    "INVALID_VOICE",
                    "Voice asset ID differs from its record filename",
                ));
            }
            if candidate.character_id != *id || candidate.schema != "nimo-voice/0.1" {
                return Err(Error::new(
                    2,
                    "INVALID_VOICE",
                    "Voice record schema or character mismatch",
                ));
            }
            let approved = safe_join(&project.root, base.join(format!("approved/{asset}.yaml")))?;
            if approved.is_file() {
                if !pending {
                    let approved_record: Voice =
                        serde_saphyr::from_str(&fs::read_to_string(approved)?).map_err(|_| {
                            Error::new(2, "INVALID_VOICE", "Invalid voice approval record")
                        })?;
                    validate_record(&approved_record, id, asset)?;
                    if approved_record.status != "approved" {
                        return Err(Error::new(
                            2,
                            "INVALID_VOICE",
                            "Invalid immutable voice approval status",
                        ));
                    }
                    records.push(approved_record);
                }
            } else {
                records.push(candidate);
            }
        }
    }
    records.sort_by_key(|voice| voice.extra["asset_id"].as_str().unwrap_or("").to_owned());
    Ok(records)
}

pub fn find(project: &Project, asset: &str) -> Result<Voice> {
    if !valid_slug(asset) {
        return Err(Error::new(2, "INVALID_VOICE", "Invalid voice asset ID"));
    }
    let mut found = records(project, None, false)?
        .into_iter()
        .filter(|v| v.extra["asset_id"] == asset);
    let voice = found
        .next()
        .ok_or_else(|| Error::new(3, "VOICE_NOT_FOUND", "Imported voice asset not found"))?;
    if found.next().is_some() {
        return Err(Error::new(2, "INVALID_VOICE", "Duplicate voice asset ID"));
    }
    Ok(voice)
}

pub fn approve(project: &Project, asset: &str, actor: Actor, confirmed: bool) -> Result<Voice> {
    approve_saved(project, asset, actor, confirmed, None)
}

/// A preview handle is never an active identity. Only the confirmed save receipt supplies it.
pub fn approve_saved(
    project: &Project,
    asset: &str,
    actor: Actor,
    confirmed: bool,
    saved: Option<(&str, &str)>,
) -> Result<Voice> {
    approval(actor, confirmed)?;
    let first = find(project, asset)?;
    let character = &first.character_id;
    let _lock = Lock::acquire(&safe_join(
        &project.root,
        format!(".nimo/state/voice-{character}.lock"),
    )?)?;
    let mut voice = find(project, asset)?;
    verify(project, &voice)?;
    if voice.status == "approved" {
        select(project, &voice)?;
        return Ok(voice);
    }
    if voice.extra.contains_key("design") {
        let (id, digest) = saved.ok_or_else(|| {
            Error::new(
                4,
                "VOICE_SAVE_REQUIRED",
                "Save the selected audition with its provider first",
            )
        })?;
        if id.is_empty()
            || digest != hash_bytes(&serde_json::to_vec(&voice)?)
            || voice.voice.is_some()
            || voice.reference.is_some()
        {
            return Err(Error::new(
                4,
                "VOICE_CHANGED",
                "Audition changed during approval",
            ));
        }
        voice.voice = Some(id.into());
    } else if saved.is_some() {
        return Err(Error::new(4, "VOICE_CHANGED", "Missing audition record"));
    }
    if voice.status != "candidate"
        || !rights_ok(&voice.rights)
        || (voice.voice.is_none() && voice.reference.is_none())
    {
        return Err(Error::new(
            7,
            "RIGHTS_REQUIRED",
            "Approve a real candidate with known rights and a voice ID or recording",
        ));
    }
    if let Some(path) = &voice.reference {
        nimo_media::Ffmpeg::default().inspect_audio(&safe_join(&project.root, path)?)?;
    }
    voice.status = "approved".into();
    voice.approved_at = Some(chrono::Utc::now().to_rfc3339());
    let bytes = yaml(&voice)?;
    atomic_write(
        &safe_join(
            &project.root,
            directory(project, character)?.join(format!("approved/{asset}.yaml")),
        )?,
        &bytes,
        false,
    )?;
    // Reference approval and backend compatibility are independent. Unconfigured models still block production.
    select(project, &voice)?;
    Ok(voice)
}

fn select(project: &Project, voice: &Voice) -> Result<()> {
    let active = safe_join(
        &project.root,
        project
            .entity(&voice.character_id)?
            .directory
            .join("voice.yaml"),
    )?;
    if active.is_file() {
        let previous = fs::read(&active)?;
        let history = safe_join(
            &project.root,
            directory(project, &voice.character_id)?
                .join(format!("history/{}.yaml", hash_bytes(&previous))),
        )?;
        if !history.exists() {
            atomic_write(&history, &previous, false)?;
        }
    }
    atomic_write(&active, &yaml(voice)?, true)
}
