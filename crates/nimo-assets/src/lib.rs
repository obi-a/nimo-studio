//! Reference registration, immutable approvals, and shot-specific dependency resolution.
pub mod performances;
pub mod voices;
use nimo_core::{
    Document, Error, Project, ReferenceNeed, Result, Scene, ShotMeta,
    fs::{Lock, atomic_write, hash, hash_bytes, safe_join},
    project::valid_slug,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Actor {
    Director,
    Agent,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Asset {
    pub id: String,
    pub role: String,
    pub status: String,
    pub path: PathBuf,
    pub sha256: String,
    #[serde(default)]
    pub width: u32,
    #[serde(default)]
    pub height: u32,
    #[serde(default)]
    pub mime: String,
    #[serde(default)]
    pub version: u32,
    #[serde(default)]
    pub approved_at: Option<String>,
    #[serde(default)]
    pub source: String,
    #[serde(default = "unknown")]
    pub rights: String,
    #[serde(default)]
    pub fixture: bool,
    #[serde(flatten)]
    pub extra: BTreeMap<String, Value>,
}
fn unknown() -> String {
    "unknown".into()
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ReferenceManifest {
    pub schema: String,
    pub entity_id: String,
    pub assets: Vec<Asset>,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Voice {
    pub schema: String,
    pub character_id: String,
    pub model: String,
    #[serde(default)]
    pub voice: Option<String>,
    #[serde(default)]
    pub reference: Option<PathBuf>,
    #[serde(default)]
    pub reference_sha256: Option<String>,
    #[serde(default = "language")]
    pub language: String,
    #[serde(default)]
    pub style: String,
    pub status: String,
    #[serde(default)]
    pub fixture: bool,
    #[serde(default = "unknown")]
    pub rights: String,
    #[serde(default)]
    pub approved_at: Option<String>,
    #[serde(flatten)]
    pub extra: BTreeMap<String, Value>,
}
fn language() -> String {
    "en-US".into()
}
fn yaml<T: Serialize>(value: &T) -> Result<Vec<u8>> {
    Ok(serde_saphyr::to_string(value)
        .map_err(|e| Error::new(2, "INVALID_MANIFEST", e.to_string()))?
        .into_bytes())
}
fn base(project: &Project, entity: &str) -> Result<PathBuf> {
    Ok(project.entity(entity)?.directory.join("references"))
}
pub fn manifest(project: &Project, entity: &str) -> Result<ReferenceManifest> {
    let path = safe_join(&project.root, base(project, entity)?.join("manifest.yaml"))?;
    if !path.exists() {
        return Ok(ReferenceManifest {
            schema: "nimo-references/0.1".into(),
            entity_id: entity.into(),
            assets: vec![],
        });
    }
    let m: ReferenceManifest = serde_saphyr::from_str(&fs::read_to_string(path)?)
        .map_err(|e| Error::new(2, "INVALID_REFERENCES", e.to_string()))?;
    if m.schema != "nimo-references/0.1" || m.entity_id != entity {
        return Err(Error::new(
            2,
            "INVALID_REFERENCES",
            "Reference schema or entity ID mismatch",
        ));
    }
    let mut ids = std::collections::BTreeSet::new();
    for asset in &m.assets {
        if !valid_slug(&asset.id)
            || !valid_role(&asset.role)
            || !["candidate", "approved", "deprecated"].contains(&asset.status.as_str())
            || !ids.insert(&asset.id)
        {
            return Err(Error::new(
                2,
                "INVALID_REFERENCES",
                "Invalid/duplicate asset ID, role, or status",
            ));
        }
        safe_join(&project.root, base(project, entity)?.join(&asset.path))?;
    }
    Ok(m)
}
pub fn asset_path(project: &Project, entity: &str, asset: &Asset) -> Result<PathBuf> {
    safe_join(&project.root, base(project, entity)?.join(&asset.path))
}
pub fn valid_role(role: &str) -> bool {
    [
        "face-master",
        "full-body",
        "vehicle-exterior",
        "cockpit-interior",
        "location-master",
        "style-guide",
        "first-frame",
        "last-frame",
    ]
    .contains(&role)
        || role.strip_prefix("wardrobe-").is_some_and(valid_slug)
}
fn rights_ok(rights: &str) -> bool {
    ["original-fiction", "licensed", "consented"].contains(&rights)
}
fn approval(actor: Actor, confirmed: bool) -> Result<()> {
    if actor != Actor::Director || !confirmed {
        return Err(Error::new(
            7,
            "DIRECTOR_APPROVAL_REQUIRED",
            "A director must explicitly approve this canonical change; --yes does not grant approval",
        ));
    }
    Ok(())
}

pub fn import(
    project: &Project,
    source: &Path,
    kind: &str,
    entity: &str,
    role: &str,
    rights: &str,
    fixture: bool,
) -> Result<Asset> {
    import_with_provenance(project, source, kind, entity, role, rights, fixture, None)
}
#[allow(clippy::too_many_arguments)]
pub fn import_with_provenance(
    project: &Project,
    source: &Path,
    kind: &str,
    entity: &str,
    role: &str,
    rights: &str,
    fixture: bool,
    generation: Option<Value>,
) -> Result<Asset> {
    project.ensure_valid()?;
    let e = project.entity(entity)?;
    if e.kind != kind || !valid_role(role) {
        return Err(Error::new(
            2,
            "INVALID_REFERENCE",
            "Entity type or reference role is invalid",
        ));
    }
    if fs::metadata(source)?.len() > 32 * 1024 * 1024 {
        return Err(Error::new(
            2,
            "REFERENCE_TOO_LARGE",
            "Reference image exceeds 32 MiB",
        ));
    }
    let bytes = fs::read(source)?;
    let format = image::guess_format(&bytes).map_err(|_| {
        Error::new(
            2,
            "INVALID_IMAGE",
            "Expected PNG, JPEG, or WebP image bytes",
        )
    })?;
    let (extension, mime) = match format {
        image::ImageFormat::Png => ("png", "image/png"),
        image::ImageFormat::Jpeg => ("jpg", "image/jpeg"),
        image::ImageFormat::WebP => ("webp", "image/webp"),
        _ => {
            return Err(Error::new(
                2,
                "INVALID_IMAGE",
                "Expected PNG, JPEG, or WebP",
            ));
        }
    };
    let reader = image::ImageReader::with_format(std::io::Cursor::new(&bytes), format);
    let (width, height) = reader
        .into_dimensions()
        .map_err(|e| Error::new(2, "INVALID_IMAGE", e.to_string()))?;
    if width == 0 || height == 0 || u64::from(width) * u64::from(height) > 100_000_000 {
        return Err(Error::new(
            2,
            "INVALID_IMAGE",
            "Image dimensions exceed safety limits",
        ));
    }
    image::load_from_memory_with_format(&bytes, format).map_err(|_| {
        Error::new(
            2,
            "INVALID_IMAGE",
            "Image header exists but pixel data cannot be decoded",
        )
    })?;
    let _lock = Lock::acquire(&safe_join(
        &project.root,
        format!(".nimo/state/refs-{entity}.lock"),
    )?)?;
    let mut m = manifest(project, entity)?;
    let version = m
        .assets
        .iter()
        .filter(|a| a.role == role)
        .map(|a| a.version)
        .max()
        .unwrap_or(0)
        + 1;
    let id = format!("{entity}-{role}-v{version:03}");
    let path = PathBuf::from(format!("candidates/{id}.{extension}"));
    let mut asset = Asset {
        id,
        role: role.into(),
        status: "candidate".into(),
        path,
        sha256: hash_bytes(&bytes),
        width,
        height,
        mime: mime.into(),
        version,
        approved_at: None,
        source: "imported".into(),
        rights: rights.into(),
        fixture,
        extra: Default::default(),
    };
    if let Some(generation) = generation {
        asset.source = "generated".into();
        asset.extra.insert("generation".into(), generation);
        asset.extra.insert("ai_generated".into(), json!(true));
    }
    atomic_write(&asset_path(project, entity, &asset)?, &bytes, false)?;
    m.assets.push(asset.clone());
    atomic_write(
        &safe_join(&project.root, base(project, entity)?.join("manifest.yaml"))?,
        &yaml(&m)?,
        true,
    )?;
    Ok(asset)
}
pub fn find(project: &Project, id: &str) -> Result<(String, Asset)> {
    let mut found = None;
    for e in &project.entities {
        for a in manifest(project, &e.document.metadata.id)?.assets {
            if a.id == id {
                if found.is_some() {
                    return Err(Error::new(
                        2,
                        "DUPLICATE_ASSET",
                        "Asset ID occurs in multiple manifests",
                    ));
                }
                found = Some((e.document.metadata.id.clone(), a));
            }
        }
    }
    found.ok_or_else(|| Error::new(3, "ASSET_NOT_FOUND", format!("Asset {id} not registered")))
}
pub fn verify(project: &Project, entity: &str, asset: &Asset) -> Result<()> {
    let path = asset_path(project, entity, asset)?;
    if !path.is_file() {
        return Err(Error::new(
            4,
            "MEDIA_MISSING",
            format!("Missing reference {}", asset.id),
        ));
    }
    if hash(&path)? != asset.sha256 {
        return Err(Error::new(
            4,
            "REFERENCE_HASH_CHANGED",
            format!("Reference bytes changed: {}", asset.id),
        ));
    }
    Ok(())
}
pub fn approve(
    project: &Project,
    id: &str,
    role: Option<&str>,
    actor: Actor,
    confirmed: bool,
) -> Result<Asset> {
    approval(actor, confirmed)?;
    let (entity, _) = find(project, id)?;
    let _lock = Lock::acquire(&safe_join(
        &project.root,
        format!(".nimo/state/refs-{entity}.lock"),
    )?)?;
    let mut m = manifest(project, &entity)?;
    let asset = m
        .assets
        .iter_mut()
        .find(|a| a.id == id)
        .ok_or_else(|| Error::new(3, "ASSET_NOT_FOUND", "Asset disappeared"))?;
    verify(project, &entity, asset)?;
    if role.is_some_and(|r| r != asset.role) {
        return Err(Error::new(
            7,
            "ROLE_CHANGE_REQUIRES_NEW_VERSION",
            "Import a new candidate to assign a different role",
        ));
    }
    if asset.status == "approved" {
        return Ok(asset.clone());
    }
    if asset.status != "candidate" {
        return Err(Error::new(
            7,
            "INVALID_APPROVAL_TRANSITION",
            "Only candidates can be approved",
        ));
    }
    if !asset.fixture && !rights_ok(&asset.rights) {
        return Err(Error::new(
            7,
            "RIGHTS_REQUIRED",
            "Import with rights original-fiction, licensed, or consented before approval",
        ));
    }
    let bytes = fs::read(asset_path(project, &entity, asset)?)?;
    let destination = PathBuf::from("approved").join(
        asset
            .path
            .file_name()
            .ok_or_else(|| Error::new(2, "UNSAFE_PATH", "Invalid asset filename"))?,
    );
    atomic_write(
        &safe_join(&project.root, base(project, &entity)?.join(&destination))?,
        &bytes,
        false,
    )?;
    asset.path = destination;
    asset.status = "approved".into();
    asset.approved_at = Some(chrono::Utc::now().to_rfc3339());
    let approved = asset.clone();
    atomic_write(
        &safe_join(
            &project.root,
            base(project, &entity)?.join(format!("approved/{id}.approval.yaml")),
        )?,
        &yaml(&approved)?,
        false,
    )?;
    atomic_write(
        &safe_join(&project.root, base(project, &entity)?.join("manifest.yaml"))?,
        &yaml(&m)?,
        true,
    )?;
    Ok(approved)
}
pub fn list(project: &Project, entity: &str) -> Result<Value> {
    let m = manifest(project, entity)?;
    Ok(json!(m.assets.iter().map(|a|json!({"asset":a,"available":asset_path(project,entity,a).is_ok_and(|p|p.is_file()),"verified":verify(project,entity,a).is_ok()})).collect::<Vec<_>>()))
}
pub fn pending(project: &Project) -> Result<Value> {
    let mut assets = Vec::new();
    for entity in &project.entities {
        let id = &entity.document.metadata.id;
        for asset in manifest(project, id)?.assets {
            if asset.status == "candidate" {
                let available = asset_path(project, id, &asset).is_ok_and(|path| path.is_file());
                assets.push(json!({"entity":id,"verified":verify(project,id,&asset).is_ok(),"available":available,"asset":asset}));
            }
        }
    }
    Ok(json!(assets))
}
pub fn voice(project: &Project, entity: &str) -> Result<Voice> {
    let e = project.entity(entity)?;
    if e.kind != "character" {
        return Err(Error::new(
            2,
            "INVALID_VOICE_ENTITY",
            "Voices belong to characters",
        ));
    }
    let path = safe_join(&project.root, e.directory.join("voice.yaml"))?;
    if !path.exists() {
        return Err(Error::new(
            4,
            "VOICE_MISSING",
            format!("No voice configured for {entity}"),
        ));
    }
    let voice: Voice = serde_saphyr::from_str(&fs::read_to_string(path)?)
        .map_err(|e| Error::new(2, "INVALID_VOICE", e.to_string()))?;
    if voice.schema != "nimo-voice/0.1" || voice.character_id != entity {
        return Err(Error::new(
            2,
            "INVALID_VOICE",
            "Voice schema or character mismatch",
        ));
    }
    Ok(voice)
}
#[derive(Debug, Clone)]
pub struct VoiceOptions<'a> {
    pub model: &'a str,
    pub voice: Option<&'a str>,
    pub reference: Option<&'a Path>,
    pub rights: &'a str,
    pub approve: bool,
}
pub fn set_voice(
    project: &Project,
    entity: &str,
    options: VoiceOptions<'_>,
    actor: Actor,
) -> Result<Voice> {
    let e = project.entity(entity)?;
    if e.kind != "character"
        || options.model.trim().is_empty()
        || (options.voice.is_some() == options.reference.is_some())
    {
        return Err(Error::new(
            2,
            "INVALID_VOICE",
            "Specify a character, model, and exactly one voice ID or reference recording",
        ));
    }
    if options.approve {
        approval(actor, true)?;
        if !rights_ok(options.rights) {
            return Err(Error::new(
                7,
                "RIGHTS_REQUIRED",
                "Voice approval requires provenance and consent/rights",
            ));
        }
    }
    let _lock = Lock::acquire(&safe_join(
        &project.root,
        format!(".nimo/state/voice-{entity}.lock"),
    )?)?;
    let mut value = Voice {
        schema: "nimo-voice/0.1".into(),
        character_id: entity.into(),
        model: options.model.into(),
        voice: options.voice.map(str::to_owned),
        reference: None,
        reference_sha256: None,
        language: language(),
        style: String::new(),
        status: if options.approve {
            "approved"
        } else {
            "candidate"
        }
        .into(),
        fixture: false,
        rights: options.rights.into(),
        approved_at: options.approve.then(|| chrono::Utc::now().to_rfc3339()),
        extra: Default::default(),
    };
    if let Some(source) = options.reference {
        let bytes = fs::read(source)?;
        if bytes.len() > 15 * 1024 * 1024
            || !(bytes.starts_with(b"RIFF")
                || bytes.starts_with(b"ID3")
                || bytes.first() == Some(&0xff))
        {
            return Err(Error::new(
                2,
                "INVALID_AUDIO_REFERENCE",
                "Expected a WAV or MP3 recording of at most 15 MiB",
            ));
        }
        nimo_media::Ffmpeg::default().inspect_audio(source)?;
        let hash = hash_bytes(&bytes);
        let extension = if bytes.starts_with(b"RIFF") {
            "wav"
        } else {
            "mp3"
        };
        let relative = e
            .directory
            .join(format!("voice-references/{hash}.{extension}"));
        let dest = safe_join(&project.root, &relative)?;
        if !dest.exists() {
            atomic_write(&dest, &bytes, false)?;
        }
        value.reference = Some(relative);
        value.reference_sha256 = Some(hash);
    }
    let history = e.directory.join(format!(
        "voice-history/{}.yaml",
        chrono::Utc::now().format("%Y%m%dT%H%M%S%.9f")
    ));
    atomic_write(&safe_join(&project.root, history)?, &yaml(&value)?, false)?;
    atomic_write(
        &safe_join(&project.root, e.directory.join("voice.yaml"))?,
        &yaml(&value)?,
        true,
    )?;
    Ok(value)
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ResolvedReference {
    pub entity: String,
    pub asset: Asset,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Blocker {
    pub code: String,
    pub shot_id: String,
    pub entity: Option<String>,
    pub role: Option<String>,
    pub message: String,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ShotPreflight {
    pub shot_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub spatial: Option<nimo_core::spatial::ShotLayout>,
    pub references: Vec<ResolvedReference>,
    pub voices: Vec<Voice>,
    pub blockers: Vec<Blocker>,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Preflight {
    pub scene_id: String,
    pub ready: bool,
    pub shots: Vec<ShotPreflight>,
    pub blockers: Vec<Blocker>,
    pub paid_jobs: u32,
}
fn block(
    shot: &str,
    entity: Option<&str>,
    role: Option<&str>,
    code: &str,
    message: impl Into<String>,
) -> Blocker {
    Blocker {
        code: code.into(),
        shot_id: shot.into(),
        entity: entity.map(str::to_owned),
        role: role.map(str::to_owned),
        message: message.into(),
    }
}
pub fn resolve_shot(
    project: &Project,
    scene: &Scene,
    shot: &Document<ShotMeta>,
) -> Result<ShotPreflight> {
    resolve_shot_inner(project, scene, shot, false)
}
/// Resolve visual inputs for a new frame candidate without requiring dialogue voices.
pub fn resolve_frame_inputs(
    project: &Project,
    scene: &Scene,
    shot: &Document<ShotMeta>,
) -> Result<ShotPreflight> {
    let mut source = shot.clone();
    source
        .metadata
        .reference_requirements
        .retain(|need| !["first-frame", "last-frame"].contains(&need.role.as_str()));
    resolve_shot_inner(project, scene, &source, true)
}
fn resolve_shot_inner(
    project: &Project,
    scene: &Scene,
    shot: &Document<ShotMeta>,
    skip_voices: bool,
) -> Result<ShotPreflight> {
    let m = &shot.metadata;
    let mut needs = m.reference_requirements.clone();
    let spatial = nimo_core::spatial::resolve(project, scene, m)?;
    if let Some(layout) = &spatial {
        // The view supplies the version for matching unpinned roles. Conflicting
        // explicit versions are rejected by resolve. Keep every unrelated need.
        for pin in layout.view.references.iter().rev() {
            needs.retain(|n| !(n.entity == pin.entity && n.role == pin.role));
            needs.insert(
                0,
                ReferenceNeed {
                    entity: pin.entity.clone(),
                    role: pin.role.clone(),
                    asset_id: Some(pin.asset_id.clone()),
                },
            );
        }
    }
    for character in &m.characters {
        if !needs
            .iter()
            .any(|n| n.entity == *character && n.role == "face-master")
            && (m.has_dialogue()
                || !needs
                    .iter()
                    .any(|n| n.entity == *character && n.role == "full-body"))
        {
            needs.push(ReferenceNeed {
                entity: character.clone(),
                role: "face-master".into(),
                asset_id: None,
            });
        }
        if let Some(wardrobe) = m
            .wardrobe
            .get(character)
            .or_else(|| scene.document.metadata.wardrobe.get(character))
        {
            let role = format!("wardrobe-{wardrobe}");
            if !needs
                .iter()
                .any(|n| n.entity == *character && n.role == role)
            {
                needs.push(ReferenceNeed {
                    entity: character.clone(),
                    role,
                    asset_id: None,
                });
            }
        }
    }
    if m.has_dialogue() {
        for character in &m.characters {
            if !needs
                .iter()
                .any(|n| n.entity == *character && n.role.starts_with("wardrobe-"))
            {
                let approved = manifest(project, character)?
                    .assets
                    .into_iter()
                    .filter(|a| a.status == "approved" && a.role.starts_with("wardrobe-"))
                    .map(|a| a.role)
                    .collect::<std::collections::BTreeSet<_>>();
                let role = if approved.len() == 1 {
                    approved
                        .into_iter()
                        .next()
                        .unwrap_or_else(|| "wardrobe-default".into())
                } else {
                    "wardrobe-default".into()
                };
                needs.push(ReferenceNeed {
                    entity: character.clone(),
                    role,
                    asset_id: None,
                });
            }
        }
    }
    let inherited_location = m
        .location
        .as_ref()
        .or(scene.document.metadata.location.as_ref());
    for (entity, role) in m.vehicles.iter().map(|v| (v, "vehicle-exterior")).chain(
        inherited_location
            .into_iter()
            .map(|l| (l, "location-master")),
    ) {
        if !needs.iter().any(|n| {
            n.entity == *entity
                && [
                    "location-master",
                    "vehicle-exterior",
                    "cockpit-interior",
                    "first-frame",
                    "last-frame",
                ]
                .contains(&n.role.as_str())
        }) {
            needs.push(ReferenceNeed {
                entity: entity.clone(),
                role: role.into(),
                asset_id: None,
            });
        }
    }
    let mut result = ShotPreflight {
        spatial,
        shot_id: m.id.clone(),
        references: vec![],
        voices: vec![],
        blockers: vec![],
    };
    for need in needs {
        let library = manifest(project, &need.entity)?;
        let asset = library
            .assets
            .iter()
            .filter(|a| a.role == need.role && need.asset_id.as_ref().is_none_or(|id| a.id == *id))
            .max_by_key(|a| (a.status == "approved", a.version));
        match asset {
            None => result.blockers.push(block(
                &m.id,
                Some(&need.entity),
                Some(&need.role),
                "REFERENCE_MISSING",
                format!("Missing {} for {}", need.role, need.entity),
            )),
            Some(asset) => {
                if asset.status != "approved" {
                    result.blockers.push(block(
                        &m.id,
                        Some(&need.entity),
                        Some(&need.role),
                        "REFERENCE_UNAPPROVED",
                        format!("{} is {}", asset.id, asset.status),
                    ));
                } else if asset.fixture {
                    result.blockers.push(block(
                        &m.id,
                        Some(&need.entity),
                        Some(&need.role),
                        "FIXTURE_REFERENCE",
                        "Synthetic test references cannot establish live canon",
                    ));
                } else if !rights_ok(&asset.rights) {
                    result.blockers.push(block(
                        &m.id,
                        Some(&need.entity),
                        Some(&need.role),
                        "RIGHTS_REQUIRED",
                        "Reference rights/consent is unknown",
                    ));
                }
                if let Err(e) = verify(project, &need.entity, asset) {
                    result.blockers.push(block(
                        &m.id,
                        Some(&need.entity),
                        Some(&need.role),
                        &e.code,
                        e.message,
                    ));
                }
                result.references.push(ResolvedReference {
                    entity: need.entity,
                    asset: asset.clone(),
                });
            }
        }
    }
    if m.requires_dialogue && m.dialogue.is_empty() {
        result.blockers.push(block(
            &m.id,
            None,
            None,
            "DIALOGUE_UNRESOLVED",
            "Declare exact dialogue turns and canonical speaker IDs before generation",
        ));
    }
    if !skip_voices && m.has_dialogue() {
        let speakers = if m.dialogue.is_empty() {
            m.characters.clone()
        } else {
            m.dialogue
                .iter()
                .map(|t| t.speaker.clone())
                .collect::<std::collections::BTreeSet<_>>()
                .into_iter()
                .collect()
        };
        for speaker in speakers {
            match voice(project, &speaker) {
                Err(e) => {
                    result
                        .blockers
                        .push(block(&m.id, Some(&speaker), None, &e.code, e.message))
                }
                Ok(v) => {
                    if v.status != "approved" || v.fixture || !rights_ok(&v.rights) {
                        result.blockers.push(block(
                            &m.id,
                            Some(&speaker),
                            None,
                            "VOICE_UNAPPROVED",
                            "A real approved, rights-cleared voice is required",
                        ));
                    }
                    let mut recorded = true;
                    for (index, turn) in m
                        .dialogue
                        .iter()
                        .enumerate()
                        .filter(|(_, t)| t.speaker == speaker)
                    {
                        match performances::approved_for_turn(project, &m.id, index + 1) {
                            Ok(Some(performance)) => {
                                if performance.fixture {
                                    result.blockers.push(block(
                                        &m.id,
                                        Some(&speaker),
                                        None,
                                        "FIXTURE_PERFORMANCE",
                                        "Fixture performances cannot establish production dialogue",
                                    ));
                                }
                            }
                            Ok(None) => {
                                recorded = false;
                                if v.extra
                                    .get("synthesis_backend")
                                    .is_some_and(|b| b == "elevenlabs")
                                {
                                    result.blockers.push(block(&m.id,Some(&speaker),None,"PERFORMANCE_APPROVAL_REQUIRED","Generate and approve the scripted performance before video production"));
                                }
                            }
                            Err(error) => {
                                recorded = false;
                                result.blockers.push(block(
                                    &m.id,
                                    Some(&turn.speaker),
                                    None,
                                    &error.code,
                                    error.message,
                                ));
                            }
                        }
                    }
                    if (!recorded || m.dialogue.is_empty())
                        && (v.model == "not-configured" || v.model.trim().is_empty())
                    {
                        result.blockers.push(block(
                            &m.id,
                            Some(&speaker),
                            None,
                            "VOICE_BACKEND_UNCONFIGURED",
                            "Select and verify a compatible speech backend for this approved voice",
                        ));
                    }
                    if let Err(error) = voices::verify(project, &v) {
                        result.blockers.push(block(
                            &m.id,
                            Some(&speaker),
                            None,
                            &error.code,
                            error.message,
                        ));
                    }
                    if let Some(reference) = &v.reference {
                        let path = safe_join(&project.root, reference)?;
                        if !path.is_file()
                            || v.reference_sha256.as_ref().is_none_or(|expected| {
                                !hash(&path).is_ok_and(|found| found == *expected)
                            })
                        {
                            result.blockers.push(block(
                                &m.id,
                                Some(&speaker),
                                None,
                                "VOICE_REFERENCE_CHANGED",
                                "Voice reference is missing or has changed",
                            ));
                        }
                    }
                    result.voices.push(v);
                }
            }
        }
    }
    Ok(result)
}
pub fn preflight(project: &Project, id: &str) -> Result<Preflight> {
    preflight_with_skipped_dialogue(project, id, false)
}
/// Explicit provider-native voice review. This does not approve or configure custom
/// voices; visual approvals and exact canonical dialogue assignment remain mandatory.
pub fn preflight_native_audio_review(project: &Project, id: &str) -> Result<Preflight> {
    preflight_with_skipped_dialogue(project, id, true)
}
pub fn preflight_with_skipped_dialogue(
    project: &Project,
    id: &str,
    skip_voices: bool,
) -> Result<Preflight> {
    project.ensure_valid()?;
    let scene = project.scene(id)?;
    let mut shots = vec![];
    let mut blockers = vec![];
    if scene.shots.is_empty() {
        blockers.push(block(
            id,
            None,
            None,
            "SHOTS_MISSING",
            "Scene has no shots; create a proposed shot plan",
        ));
    }
    for shot in &scene.shots {
        let mut resolved = resolve_shot_inner(project, scene, shot, skip_voices)?;
        if let Err(error) = nimo_core::script::validate_assignment(
            &scene.document.metadata,
            &scene.document.body,
            &shot.metadata.dialogue.iter().collect::<Vec<_>>(),
            false,
        ) {
            resolved.blockers.push(block(
                &shot.metadata.id,
                None,
                None,
                &error.code,
                error.message,
            ));
        }
        blockers.extend(resolved.blockers.clone());
        shots.push(resolved);
    }
    if let Err(error) = nimo_core::script::validate_assignment(
        &scene.document.metadata,
        &scene.document.body,
        &scene
            .shots
            .iter()
            .flat_map(|s| &s.metadata.dialogue)
            .collect::<Vec<_>>(),
        true,
    ) {
        blockers.push(block(id, None, None, &error.code, error.message));
    }
    Ok(Preflight {
        scene_id: id.into(),
        ready: blockers.is_empty(),
        shots,
        blockers,
        paid_jobs: 0,
    })
}

/// Validate registered media without treating an unapproved candidate as a malformed project.
pub fn validate_library(project: &Project) -> Vec<nimo_core::Diagnostic> {
    let mut diagnostics = vec![];
    for entity in &project.entities {
        let id = &entity.document.metadata.id;
        if let Some(layout) = &entity.spatial {
            for (view, camera) in &layout.views {
                for pin in &camera.references {
                    if !manifest(project, &pin.entity).is_ok_and(|lib| {
                        lib.assets
                            .iter()
                            .any(|a| a.id == pin.asset_id && a.role == pin.role)
                    }) {
                        diagnostics.push(nimo_core::Diagnostic {
                            severity: "ERROR".into(),
                            code: "SPATIAL_REFERENCE_MISSING".into(),
                            message: format!(
                                "View {view} needs registered {} {} on {}",
                                pin.role, pin.asset_id, pin.entity
                            ),
                            path: entity.directory.join("spatial.yaml"),
                            hint: None,
                        });
                    }
                }
            }
        }
        match manifest(project, id) {
            Err(error) => diagnostics.push(nimo_core::Diagnostic {
                severity: "ERROR".into(),
                code: error.code,
                message: error.message,
                path: entity.directory.join("references/manifest.yaml"),
                hint: None,
            }),
            Ok(library) => {
                for asset in library.assets {
                    if let Err(error) = verify(project, id, &asset) {
                        diagnostics.push(nimo_core::Diagnostic {
                            severity: if asset.status == "approved" {
                                "ERROR"
                            } else {
                                "WARNING"
                            }
                            .into(),
                            code: error.code,
                            message: error.message,
                            path: entity.directory.join("references").join(asset.path),
                            hint: Some(
                                "Restore the registered media bytes or import a new version".into(),
                            ),
                        });
                    }
                }
            }
        }
        if entity.kind == "character" {
            let voice_path = entity.directory.join("voice.yaml");
            if safe_join(&project.root, &voice_path).is_ok_and(|p| p.exists()) {
                match voice(project, id) {
                    Err(error) => diagnostics.push(nimo_core::Diagnostic {
                        severity: "ERROR".into(),
                        code: error.code,
                        message: error.message,
                        path: voice_path.clone(),
                        hint: None,
                    }),
                    Ok(record) => {
                        if let Err(error) = voices::verify(project, &record) {
                            diagnostics.push(nimo_core::Diagnostic {
                                severity: if record.status == "approved" {
                                    "ERROR"
                                } else {
                                    "WARNING"
                                }
                                .into(),
                                code: error.code,
                                message: error.message,
                                path: voice_path.clone(),
                                hint: Some(
                                    "Restore the original recording or import a new voice version"
                                        .into(),
                                ),
                            });
                        }
                    }
                }
            }
            match voices::list(project, Some(id), false) {
                Err(error) => diagnostics.push(nimo_core::Diagnostic {
                    severity: "ERROR".into(),
                    code: error.code,
                    message: error.message,
                    path: entity.directory.join("voices"),
                    hint: None,
                }),
                Ok(records) => {
                    for record in records {
                        if let Err(error) = voices::verify(project, &record) {
                            diagnostics.push(nimo_core::Diagnostic {
                                severity: if record.status == "approved" {
                                    "ERROR"
                                } else {
                                    "WARNING"
                                }
                                .into(),
                                code: error.code,
                                message: error.message,
                                path: entity.directory.join("voices"),
                                hint: Some(
                                    "Restore the original recording or import a new voice version"
                                        .into(),
                                ),
                            });
                        }
                    }
                }
            }
        }
    }
    diagnostics
}

#[cfg(test)]
mod tests {
    use super::*;
    fn fixture() -> (tempfile::TempDir, Project, PathBuf) {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("film");
        nimo_core::scaffold::create("Film", "demo", Some(&root), false, false).unwrap();
        let image = dir.path().join("ref.png");
        image::RgbImage::from_pixel(8, 8, image::Rgb([20, 80, 140]))
            .save(&image)
            .unwrap();
        let p = Project::load(&root).unwrap();
        (dir, p, image)
    }
    #[test]
    fn import_approval_hash_and_agent_boundary() {
        let (_dir, p, file) = fixture();
        let asset = import(
            &p,
            &file,
            "character",
            "ada",
            "face-master",
            "original-fiction",
            false,
        )
        .unwrap();
        assert_eq!(asset.status, "candidate");
        assert!(approve(&p, &asset.id, None, Actor::Agent, true).is_err());
        assert!(approve(&p, &asset.id, None, Actor::Director, false).is_err());
        let approved = approve(&p, &asset.id, None, Actor::Director, true).unwrap();
        verify(&p, "ada", &approved).unwrap();
        fs::write(asset_path(&p, "ada", &approved).unwrap(), b"tampered").unwrap();
        assert!(verify(&p, "ada", &approved).is_err());
    }
    #[test]
    fn exterior_shot_does_not_require_a_face() {
        let (_dir, p, _) = fixture();
        let report = preflight(&p, "SC001").unwrap();
        let wide = &report.shots[0];
        assert!(
            wide.blockers
                .iter()
                .all(|b| b.role.as_deref() != Some("face-master"))
        );
        assert!(!report.ready);
        assert!(
            report.shots[1]
                .blockers
                .iter()
                .any(|b| b.role.as_deref() == Some("face-master"))
        );
    }
    #[test]
    fn synthetic_legacy_zip_preserves_files_and_blocks_unapproved_dialogue_production() {
        use std::io::{Cursor, Write};
        let mut files = nimo_core::scaffold::files("Legacy fixture", "demo").unwrap();
        files.remove(&PathBuf::from("nimo.toml"));
        files.insert("studio.toml".into(), b"format_version = \"0.1\"\nproject_id = \"legacy-fixture\"\ntitle = \"Legacy fixture\"\n[video]\nframerate = 24\n[storage]\nmedia_backend = \"local\"\n".to_vec());
        let scene_path = PathBuf::from("scenes/SC001-a-light-across-the-harbor/scene.md");
        let shot_path = PathBuf::from("scenes/SC001-a-light-across-the-harbor/shots/SH002.md");
        let mut scene = nimo_core::project::parse_document::<nimo_core::SceneMeta>(
            std::str::from_utf8(&files[&scene_path]).unwrap(),
            scene_path.clone(),
        )
        .unwrap();
        scene.metadata.requires_dialogue = true;
        scene
            .body
            .push_str("\n## Dialogue\n**ADA:** Hold course.\n");
        files.insert(
            scene_path,
            nimo_core::project::document_bytes(&scene.metadata, &scene.body).unwrap(),
        );
        let mut shot = nimo_core::project::parse_document::<ShotMeta>(
            std::str::from_utf8(&files[&shot_path]).unwrap(),
            shot_path.clone(),
        )
        .unwrap();
        shot.metadata.requires_dialogue = true;
        shot.metadata.dialogue.push(nimo_core::Dialogue {
            speaker: "ada".into(),
            text: "Hold course.".into(),
            offset_seconds: None,
        });
        files.insert(
            shot_path,
            nimo_core::project::document_bytes(&shot.metadata, &shot.body).unwrap(),
        );
        files.insert(
            "scenes/SC001-a-light-across-the-harbor/production.yaml".into(),
            b"legacy_notes: preserve verbatim\r\n".to_vec(),
        );
        let mut zip = zip::ZipWriter::new(Cursor::new(vec![]));
        for (path, bytes) in &files {
            zip.start_file(
                path.to_string_lossy().replace('\\', "/"),
                zip::write::SimpleFileOptions::default(),
            )
            .unwrap();
            zip.write_all(bytes).unwrap();
        }
        let dir = tempfile::tempdir().unwrap();
        zip::ZipArchive::new(Cursor::new(zip.finish().unwrap().into_inner()))
            .unwrap()
            .extract(dir.path())
            .unwrap();
        assert_eq!(
            Project::open(dir.path()).unwrap_err().code,
            "LEGACY_PROJECT"
        );
        nimo_core::migrate::migrate(dir.path(), "studio-0.1", false).unwrap();
        assert!(!dir.path().join("nimo.toml").exists());
        assert!(!dir.path().join(".nimo").exists());
        nimo_core::migrate::migrate(dir.path(), "studio-0.1", true).unwrap();
        let p = Project::load(dir.path()).unwrap();
        p.ensure_valid().unwrap();
        let report = preflight(&p, "SC001").unwrap();
        assert!(!report.ready);
        assert_eq!(report.paid_jobs, 0);
        assert!(
            report
                .blockers
                .iter()
                .any(|b| b.code == "REFERENCE_UNAPPROVED" && b.entity.as_deref() == Some("ada"))
        );
        assert!(
            report
                .blockers
                .iter()
                .any(|b| b.code.starts_with("VOICE_") && b.entity.as_deref() == Some("ada"))
        );
        for (path, bytes) in files {
            assert_eq!(fs::read(dir.path().join(path)).unwrap(), bytes);
        }
    }
}
