//! Native, local editorial operations. No provider calls or shell evaluation.
pub mod inspection;
mod model;
mod render;
mod validate;
pub use model::*;
use nimo_core::{
    Error, Project, Result,
    fs::{hash, safe_join, write_json},
    media,
};
use nimo_media::{Ffmpeg, MediaEngine};
pub use render::{render, render_film, validate_film};
use serde_json::{Value, json};
use std::{
    fs,
    path::{Path, PathBuf},
};
pub use validate::{Validated, validate};

pub fn capabilities() -> Value {
    json!({"schemas":[EDIT_SCHEMA,FILM_SCHEMA],"commands":["media inspect","media frames","media contact-sheet","media waveform","media audio","media import","media approve","edit init","edit show","edit validate","edit render","edit versions","edit compare","film validate","film render"],"operations":["trim","split","reorder","reaction","j_cut","l_cut","crop","reframe","push_in","hold","silent_speed","fade","dissolve","audio_gain","audio_fade","ambience","ducking","exposure","contrast","saturation","white_balance","titles","subtitles","credits"],"sample_rate":SAMPLE_RATE,"approval":"local cuts remain provisional; canon approvals and spending require existing director authority"})
}
pub(crate) fn invalid(message: &str) -> Error {
    Error::new(2, "INVALID_EDIT", message)
}

pub(crate) fn native_audio_duration(probe: &nimo_media::Probe) -> f64 {
    probe.streams["streams"]
        .as_array()
        .and_then(|s| s.iter().find(|s| s["codec_type"] == "audio"))
        .and_then(|s| s["duration"].as_str())
        .and_then(|s| s.parse::<f64>().ok())
        .filter(|n| n.is_finite() && *n > 0.0)
        .unwrap_or(probe.duration_seconds)
}
pub fn snapshot(project: &Project, scene_id: &str) -> Result<String> {
    let scene = project.scene(scene_id)?;
    let mut voices = serde_json::Map::new();
    for shot in &scene.shots {
        for turn in &shot.metadata.dialogue {
            let path = safe_join(
                &project.root,
                project.entity(&turn.speaker)?.directory.join("voice.yaml"),
            )?;
            voices.insert(
                turn.speaker.clone(),
                if path.is_file() {
                    json!(hash(&path)?)
                } else {
                    Value::Null
                },
            );
        }
    }
    let layouts = scene
        .shots
        .iter()
        .map(|shot| nimo_core::spatial::resolve(project, scene, &shot.metadata))
        .collect::<Result<Vec<_>>>()?;
    Ok(nimo_core::fs::hash_bytes(&serde_json::to_vec(
        &json!({"scene":scene,"voices":voices,"layouts":layouts}),
    )?))
}
pub fn read_plan(project: &Project, relative: &Path) -> Result<EditPlan> {
    let path = safe_join(&project.root, relative)?;
    if fs::metadata(&path)?.len() > 4 * 1024 * 1024 {
        return Err(invalid("Edit plans may be at most 4 MiB"));
    }
    let bytes = fs::read(path)?;
    serde_json::from_slice(&bytes).map_err(|error| {
        invalid(&format!("Invalid nimo-edit/0.1 plan near line {}, column {}; consult the native editorial format for exact field names",error.line(),error.column()))
            .context(json!({"line":error.line(),"column":error.column(),"documentation":"docs/editorial.md","title_example":{"text":"Title","at_frame":0,"frames":24,"size":36,"position":"bottom"}}))
    })
}
pub fn init(project: &Project, scene_id: &str, engine: &Ffmpeg) -> Result<Value> {
    let scene = project.scene(scene_id)?;
    let selected = media::selections(project, scene)?;
    let mut plan = EditPlan {
        schema: EDIT_SCHEMA.into(),
        scene_id: scene_id.into(),
        source_snapshot_sha256: snapshot(project, scene_id)?,
        output: Output {
            width: project.config.defaults.width,
            height: project.config.defaults.height,
            fps: Rate {
                numerator: project.config.defaults.framerate,
                denominator: 1,
            },
        },
        picture: vec![],
        audio: vec![],
        titles: vec![],
        notes: "Provisional editorial draft. Inspect picture and sound before refining.".into(),
    };
    let mut at_frame = 0;
    for shot in &scene.shots {
        let selection = selected.selections.get(&shot.metadata.id).ok_or_else(|| {
            Error::new(
                8,
                "MISSING_SHOTS",
                "An edit draft requires a selected local take for each shot",
            )
        })?;
        let take = media::take(project, scene, &selection.take_id)?;
        let path = nimo_core::storage::resolve(project, &take.path)?;
        verify_bytes(project, &take)?;
        let probe = engine.probe(&path)?;
        let protected_native = take.audio.is_empty() && shot.metadata.has_dialogue();
        let duration = if protected_native {
            probe.duration_seconds
        } else {
            take.provenance["editorial_duration"]
                .as_f64()
                .unwrap_or(probe.duration_seconds)
        };
        let frames = if protected_native {
            (duration * plan.output.fps.value()).ceil() as u64
        } else {
            (duration * plan.output.fps.value()).round() as u64
        };
        let at_sample = samples(at_frame as f64 / plan.output.fps.value());
        plan.picture.push(Picture {
            take_id: take.id.clone(),
            sha256: take.sha256.clone(),
            source_in: Time::from_seconds(0.0),
            source_out: Time::from_seconds(duration),
            at_frame,
            frames,
            hold_frames: 0,
            speed: Rate::default(),
            transform: Transform::default(),
            transition: Transition::default(),
            reason: "Initial scene assembly from the existing selection".into(),
        });
        if take.audio.is_empty()
            && probe.audio
            && take.provenance["native_audio_experimental"] != false
        {
            plan.audio.push(Audio {
                source: AudioSource::Take {
                    take_id: take.id.clone(),
                },
                sha256: take.sha256.clone(),
                source_in_sample: 0,
                source_out_sample: samples(if protected_native {
                    native_audio_duration(&probe)
                } else {
                    duration.min(native_audio_duration(&probe))
                }),
                at_sample,
                gain_db: 0.0,
                fade_in_samples: 0,
                fade_out_samples: 0,
                duck_for_dialogue: false,
                reason: "Preserve the existing native soundtrack".into(),
            });
        }
        for (track, audio) in take.audio.iter().enumerate() {
            let probe =
                engine.inspect_audio(&nimo_core::storage::resolve(project, &audio.path)?)?;
            plan.audio.push(Audio {
                source: AudioSource::Dialogue {
                    take_id: take.id.clone(),
                    track,
                },
                sha256: audio.sha256.clone(),
                source_in_sample: 0,
                source_out_sample: samples(probe.duration_seconds),
                at_sample: at_sample + samples(audio.offset_seconds),
                gain_db: 0.0,
                fade_in_samples: 0,
                fade_out_samples: 0,
                duck_for_dialogue: false,
                reason: "Preserve the complete registered performance".into(),
            });
        }
        at_frame += frames;
    }
    validate(project, &plan, engine)?;
    let dir = safe_join(&project.root, scene.directory.join("editorial"))?;
    fs::create_dir_all(&dir)?;
    let _lock = nimo_core::fs::Lock::acquire(&safe_join(
        &project.root,
        format!(".nimo/state/edit-draft-{scene_id}.lock"),
    )?)?;
    let relative = (1..=999999)
        .map(|v| scene.directory.join(format!("editorial/edit-v{v:03}.json")))
        .find(|p| !project.root.join(p).exists())
        .ok_or_else(|| invalid("No edit draft version available"))?;
    write_json(&safe_join(&project.root, &relative)?, &plan, false)?;
    Ok(json!({"path":relative,"plan":plan,"status":"provisional"}))
}
pub fn verify_bytes(project: &Project, take: &media::Take) -> Result<()> {
    for (path, expected) in std::iter::once((&take.path, &take.sha256))
        .chain(take.audio.iter().map(|a| (&a.path, &a.sha256)))
    {
        media::verify_source(project, path, expected)?;
    }
    Ok(())
}
pub(crate) fn compiled(project: &Project, scene_id: &str) -> Result<PathBuf> {
    safe_join(
        &project.root,
        project.scene(scene_id)?.directory.join("compiled"),
    )
}
pub fn version_path(project: &Project, scene_id: &str, version: u32) -> Result<PathBuf> {
    if version == 0 || version > 999999 {
        return Err(invalid("Version must be between 1 and 999999"));
    }
    safe_join(
        &project.root,
        project
            .scene(scene_id)?
            .directory
            .join(format!("compiled/edit-v{version:03}")),
    )
}
pub fn versions(project: &Project, scene_id: &str) -> Result<Value> {
    let root = compiled(project, scene_id)?;
    let mut values = vec![];
    if root.is_dir() {
        for entry in fs::read_dir(root)? {
            let name = entry?.file_name().to_string_lossy().into_owned();
            if let Some(version) = name
                .strip_prefix("edit-v")
                .and_then(|s| s.parse::<u32>().ok())
            {
                let dir = version_path(project, scene_id, version)?;
                if dir.join("manifest.json").is_file() {
                    values.push(serde_json::from_slice::<Value>(&fs::read(
                        dir.join("manifest.json"),
                    )?)?);
                }
            }
        }
    }
    values.sort_by_key(|v| v["version"].as_u64());
    Ok(json!(values))
}
pub fn compare(project: &Project, scene_id: &str, from: u32, to: u32) -> Result<Value> {
    let read = |v| -> Result<Value> {
        Ok(serde_json::from_slice(&fs::read(
            version_path(project, scene_id, v)?.join("plan.json"),
        )?)?)
    };
    Ok(
        json!({"from":read(from)?,"to":read(to)?,"inspection":"Inspect both rendered files and important cut windows using media commands; this comparison describes plans."}),
    )
}

pub fn import_audio(
    project: &Project,
    file: &Path,
    kind: &str,
    rights: &str,
    fixture: bool,
    engine: &Ffmpeg,
) -> Result<Value> {
    if !["ambience", "effect", "music"].contains(&kind)
        || !["unknown", "original-fiction", "licensed", "consented"].contains(&rights)
    {
        return Err(invalid(
            "Choose a supported audio kind and rights declaration",
        ));
    }
    engine.inspect_audio(file)?;
    if fs::metadata(file)?.len() > 512 * 1024 * 1024 {
        return Err(invalid("Audio imports may be at most 512 MiB"));
    }
    let id = format!("sound-{}", uuid::Uuid::new_v4());
    let ext = file
        .extension()
        .and_then(|s| s.to_str())
        .filter(|s| ["wav", "mp3"].contains(s))
        .ok_or_else(|| invalid("Audio imports require .wav or .mp3 files"))?;
    let relative = PathBuf::from(format!("media/editorial/{id}.{ext}"));
    let dest = nimo_core::storage::resolve(project, &relative)?;
    nimo_core::storage::ensure_capacity(&dest, fs::metadata(file)?.len())?;
    let bytes = fs::read(file)?;
    nimo_core::fs::atomic_write(&dest, &bytes, false)?;
    let asset = SoundAsset {
        schema: "nimo-editorial-audio/0.1".into(),
        id: id.clone(),
        path: relative,
        sha256: hash(&dest)?,
        kind: kind.into(),
        rights: rights.into(),
        status: "candidate".into(),
        fixture,
    };
    write_json(
        &safe_join(
            &project.root,
            format!("production/editorial-assets/candidates/{id}.json"),
        )?,
        &asset,
        false,
    )?;
    Ok(json!(asset))
}
pub fn approve_audio(project: &Project, id: &str, confirm: bool) -> Result<Value> {
    if !confirm {
        return Err(Error::new(
            7,
            "DIRECTOR_APPROVAL_REQUIRED",
            "Audio approval requires explicit director confirmation",
        ));
    }
    if !nimo_core::project::valid_slug(id) {
        return Err(invalid("Invalid audio asset ID"));
    }
    let mut asset: SoundAsset = serde_json::from_slice(&fs::read(safe_join(
        &project.root,
        format!("production/editorial-assets/candidates/{id}.json"),
    )?)?)?;
    if asset.rights == "unknown" || asset.id != id || asset.schema != "nimo-editorial-audio/0.1" {
        return Err(Error::new(
            7,
            "RIGHTS_REQUIRED",
            "Verify source rights before approval",
        ));
    }
    if hash(&nimo_core::storage::resolve(project, &asset.path)?)? != asset.sha256 {
        return Err(invalid("Imported audio has changed"));
    }
    asset.status = "approved".into();
    write_json(
        &safe_join(
            &project.root,
            format!("production/editorial-assets/approved/{id}.json"),
        )?,
        &asset,
        false,
    )?;
    Ok(json!(asset))
}
