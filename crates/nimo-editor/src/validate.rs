use crate::*;
use nimo_core::{media, script};
use std::collections::{BTreeMap, BTreeSet};

pub struct Validated {
    pub frames: u64,
    pub fixture: bool,
    pub picture_paths: Vec<PathBuf>,
    pub audio_paths: Vec<PathBuf>,
    pub dialogue_tracks: Vec<bool>,
    pub warnings: Vec<String>,
    pub source_reviews: Vec<Value>,
}
pub fn validate(project: &Project, plan: &EditPlan, engine: &Ffmpeg) -> Result<Validated> {
    project.ensure_valid()?;
    if plan.schema != EDIT_SCHEMA
        || plan.source_snapshot_sha256 != snapshot(project, &plan.scene_id)?
    {
        return Err(invalid(
            "Unsupported edit schema or changed screenplay, voice assignment, or spatial layout; create a fresh plan",
        ));
    }
    let scene = project.scene(&plan.scene_id)?;
    if scene
        .shots
        .iter()
        .any(|s| s.metadata.has_dialogue() && s.metadata.dialogue.is_empty())
    {
        return Err(Error::new(
            8,
            "DIALOGUE_MISSING",
            "Declare exact dialogue before editing a shot that requires speech",
        ));
    }
    if !plan.output.fps.valid()
        || !(1.0..=120.0).contains(&plan.output.fps.value())
        || !(16..=8192).contains(&plan.output.width)
        || !(16..=8192).contains(&plan.output.height)
        || !plan.output.width.is_multiple_of(2)
        || !plan.output.height.is_multiple_of(2)
        || plan.picture.is_empty()
        || plan.picture.len() > 1000
        || plan.audio.len() > 1000
        || plan.titles.len() > 1000
        || plan.notes.len() > 65536
    {
        return Err(invalid(
            "Invalid output settings or excessive edit complexity",
        ));
    }
    script::validate_assignment(
        &scene.document.metadata,
        &scene.document.body,
        &scene
            .shots
            .iter()
            .flat_map(|s| &s.metadata.dialogue)
            .collect::<Vec<_>>(),
        true,
    )?;
    let mut result = Validated {
        frames: 0,
        fixture: false,
        picture_paths: vec![],
        audio_paths: vec![],
        dialogue_tracks: vec![],
        warnings: vec![],
        source_reviews: vec![],
    };
    let mut takes: BTreeMap<String, media::Take> = BTreeMap::new();
    let mut inspect_take = |id: &str| -> Result<media::Take> {
        if let Some(take) = takes.get(id) {
            return Ok(Clone::clone(take));
        }
        let take = media::take(project, scene, id)?;
        verify_bytes(project, &take)?;
        let (_, shot) = project.shot(&take.shot_id)?;
        let reviews = media::reviews(project, &take.shot_id, id)?;
        if reviews
            .iter()
            .rev()
            .find(|r| r["current"] == true)
            .is_some_and(|r| {
                ["words", "speaker", "voice"]
                    .iter()
                    .any(|key| r["review"]["findings"][*key] == "fail")
            })
            && shot.metadata.has_dialogue()
        {
            return Err(Error::new(
                8,
                "DIALOGUE_REVIEW_REJECTED",
                "The director rejected this performance",
            ));
        }
        if !take.audio.is_empty()
            && (take.audio.len() != shot.metadata.dialogue.len()
                || take
                    .audio
                    .iter()
                    .zip(&shot.metadata.dialogue)
                    .any(|(a, t)| {
                        a.speaker != t.speaker
                            || a.transcript != t.text
                            || t.offset_seconds
                                .is_some_and(|o| (o - a.offset_seconds).abs() > 0.001)
                    }))
        {
            return Err(Error::new(
                8,
                "DIALOGUE_CHANGED",
                "Registered performances no longer match the canonical dialogue",
            ));
        }
        result.source_reviews.push(json!({"take_id":id,"human_reviews":reviews,"selection_status":media::selections(project,scene)?.selections.get(&take.shot_id).filter(|s|s.take_id==id).map(|s|s.status.clone())}));
        takes.insert(id.into(), take.clone());
        Ok(take)
    };
    for (index, clip) in plan.picture.iter().enumerate() {
        let take = inspect_take(&clip.take_id)?;
        if clip.sha256 != take.sha256 {
            return Err(invalid(
                "Picture source hash differs from the registered take",
            ));
        }
        let path = nimo_core::storage::resolve(project, &take.path)?;
        let probe = engine.probe(&path)?;
        let (_, shot) = project.shot(&take.shot_id)?;
        if !clip.source_in.time_base.valid()
            || !clip.source_out.time_base.valid()
            || !clip.speed.valid()
            || !(0.25..=4.0).contains(&clip.speed.value())
            || clip.source_in.seconds() >= clip.source_out.seconds()
            || clip.source_out.seconds() > probe.duration_seconds + 0.001
            || clip.frames == 0
            || clip.frames > 1_000_000
            || clip.hold_frames >= clip.frames
        {
            return Err(invalid(
                "Picture range, speed, frame count, or hold is invalid",
            ));
        }
        let expected = (clip.source_out.seconds() - clip.source_in.seconds()) / clip.speed.value()
            * plan.output.fps.value()
            + clip.hold_frames as f64;
        if (expected - clip.frames as f64).abs() > 1.001 {
            return Err(invalid(
                "Picture frame count must match the timebase-aware source range, speed, and hold",
            ));
        }
        if (clip.speed != Rate::default() || clip.hold_frames > 0) && shot.metadata.has_dialogue() {
            return Err(invalid(
                "Speed changes and holds on dialogue footage require a separately verified performance workflow",
            ));
        }
        let overlap = if clip.transition.kind == TransitionKind::Dissolve {
            clip.transition.frames
        } else {
            0
        };
        if (index == 0 && clip.transition.kind == TransitionKind::Dissolve)
            || (clip.transition.kind == TransitionKind::Cut && clip.transition.frames != 0)
            || (clip.transition.kind != TransitionKind::Cut
                && (clip.transition.frames == 0 || clip.transition.frames >= clip.frames))
            || (overlap > 0 && overlap >= plan.picture[index.saturating_sub(1)].frames)
            || clip.at_frame
                != result
                    .frames
                    .checked_sub(overlap)
                    .ok_or_else(|| invalid("Invalid transition overlap"))?
        {
            return Err(invalid(
                "Picture must cover a continuous timeline; only explicit dissolves may overlap",
            ));
        }
        let t = &clip.transform;
        if ![t.zoom_start, t.zoom_end, t.contrast, t.saturation]
            .iter()
            .all(|v| v.is_finite() && (0.1..=4.0).contains(v))
            || t.zoom_start < 1.0
            || t.zoom_end < 1.0
            || !t.exposure.is_finite()
            || !(-1.0..=1.0).contains(&t.exposure)
            || !t.temperature.is_finite()
            || !(-1.0..=1.0).contains(&t.temperature)
            || t.crop.as_ref().is_some_and(|c| {
                c.width < 2
                    || c.height < 2
                    || c.x as u64 + c.width as u64 > probe.width as u64
                    || c.y as u64 + c.height as u64 > probe.height as u64
            })
            || clip.reason.len() > 16384
        {
            return Err(invalid(
                "Invalid crop, zoom, color setting, or editorial note",
            ));
        }
        result.frames = clip
            .at_frame
            .checked_add(clip.frames)
            .ok_or_else(|| invalid("Timeline overflow"))?;
        if result.frames as f64 / plan.output.fps.value() > 14400.0 {
            return Err(invalid("A scene edit may be at most four hours"));
        }
        result.fixture |= take.fixture;
        result.picture_paths.push(path);
    }
    let total_samples = samples(result.frames as f64 / plan.output.fps.value());
    let mut covered = BTreeMap::new();
    for audio in &plan.audio {
        let (path, expected_hash, duration, fixture, turns, protected) = match &audio.source {
            AudioSource::Take { take_id } => {
                let take = inspect_take(take_id)?;
                let (_, shot) = project.shot(&take.shot_id)?;
                if take.provenance["native_audio_experimental"] == false || !take.audio.is_empty() {
                    return Err(invalid(
                        "Native provider audio was disabled or replaced by controlled performances",
                    ));
                }
                let path = nimo_core::storage::resolve(project, &take.path)?;
                let probe = engine.probe(&path)?;
                if !probe.audio {
                    return Err(invalid("Selected take has no native audio"));
                }
                let turns = shot
                    .metadata
                    .dialogue
                    .iter()
                    .enumerate()
                    .map(|(i, _)| (take.shot_id.clone(), i))
                    .collect::<Vec<_>>();
                (
                    path,
                    take.sha256,
                    native_audio_duration(&probe),
                    take.fixture,
                    turns,
                    shot.metadata.has_dialogue(),
                )
            }
            AudioSource::Dialogue { take_id, track } => {
                let take = inspect_take(take_id)?;
                let (_, shot) = project.shot(&take.shot_id)?;
                let a = take
                    .audio
                    .get(*track)
                    .ok_or_else(|| invalid("Unknown registered dialogue track"))?;
                let turn = shot
                    .metadata
                    .dialogue
                    .get(*track)
                    .ok_or_else(|| invalid("No canonical dialogue for this recording"))?;
                if a.speaker != turn.speaker || a.transcript != turn.text {
                    return Err(invalid("Dialogue speaker or wording changed"));
                }
                let path = nimo_core::storage::resolve(project, &a.path)?;
                let probe = engine.inspect_audio(&path)?;
                (
                    path,
                    a.sha256.clone(),
                    probe.duration_seconds,
                    take.fixture || a.fixture,
                    vec![(take.shot_id, *track)],
                    true,
                )
            }
            AudioSource::Asset { asset_id } => {
                if !nimo_core::project::valid_slug(asset_id) {
                    return Err(invalid("Invalid audio asset ID"));
                }
                let asset: SoundAsset = serde_json::from_slice(&fs::read(safe_join(
                    &project.root,
                    format!("production/editorial-assets/approved/{asset_id}.json"),
                )?)?)?;
                if asset.schema != "nimo-editorial-audio/0.1"
                    || asset.id != *asset_id
                    || asset.status != "approved"
                    || !["licensed", "consented", "original-fiction"]
                        .contains(&asset.rights.as_str())
                    || !["music", "effect", "ambience"].contains(&asset.kind.as_str())
                {
                    return Err(Error::new(
                        7,
                        "AUDIO_APPROVAL_REQUIRED",
                        "Sound assets must have an immutable director approval and source rights",
                    ));
                }
                let path = nimo_core::storage::resolve(project, &asset.path)?;
                let probe = engine.inspect_audio(&path)?;
                (
                    path,
                    asset.sha256,
                    probe.duration_seconds,
                    asset.fixture,
                    vec![],
                    false,
                )
            }
        };
        if hash(&path)? != expected_hash || audio.sha256 != expected_hash {
            return Err(invalid(
                "Audio source hash differs from its registered or approved bytes",
            ));
        }
        if audio.source_in_sample >= audio.source_out_sample
            || audio.source_out_sample > samples(duration) + 1
            || audio
                .at_sample
                .checked_add(audio.source_out_sample - audio.source_in_sample)
                .is_none_or(|end| end > total_samples + 1)
            || !audio.gain_db.is_finite()
            || !(-60.0..=24.0).contains(&audio.gain_db)
            || audio
                .fade_in_samples
                .checked_add(audio.fade_out_samples)
                .is_none_or(|n| n > audio.source_out_sample - audio.source_in_sample)
            || audio.reason.len() > 16384
        {
            return Err(invalid(
                "Audio range, placement, gain, fade, or timeline bounds are invalid",
            ));
        }
        if protected
            && (audio.source_in_sample != 0
                || audio.source_out_sample.abs_diff(samples(duration)) > 1
                || audio.fade_in_samples > 0
                || audio.fade_out_samples > 0
                || audio.duck_for_dialogue)
        {
            return Err(Error::new(
                8,
                "DIALOGUE_TIMING_OVERFLOW",
                "Preserve the full protected performance at its original speed without fades or ducking",
            ));
        }
        for (turn_index, key) in turns.iter().enumerate() {
            if covered
                .insert(key.clone(), (audio.at_sample, turn_index))
                .is_some()
            {
                return Err(invalid("A canonical dialogue turn appears more than once"));
            }
        }
        result.fixture |= fixture;
        result.audio_paths.push(path);
        result.dialogue_tracks.push(protected);
    }
    let expected = scene
        .shots
        .iter()
        .flat_map(|s| {
            s.metadata
                .dialogue
                .iter()
                .enumerate()
                .map(|(i, _)| (s.metadata.id.clone(), i))
        })
        .collect::<Vec<_>>();
    let actual_keys = covered.keys().cloned().collect::<BTreeSet<_>>();
    if expected.iter().cloned().collect::<BTreeSet<_>>() != actual_keys {
        return Err(Error::new(
            8,
            "DIALOGUE_MISSING",
            "The edit must contain every canonical dialogue turn exactly once",
        ));
    }
    let mut actual = covered.into_iter().collect::<Vec<_>>();
    actual.sort_by_key(|(_, position)| *position);
    if expected != actual.into_iter().map(|(key, _)| key).collect::<Vec<_>>() {
        return Err(invalid("The edit reorders canonical dialogue"));
    }
    for title in &plan.titles {
        if title.text.is_empty()
            || title.text.len() > 16384
            || title.text.contains('\0')
            || !(8..=300).contains(&title.size)
            || title.frames == 0
            || title
                .at_frame
                .checked_add(title.frames)
                .is_none_or(|end| end > result.frames)
        {
            return Err(invalid("Invalid title text, font size, or timing"));
        }
    }
    result.warnings.push("Provisional editorial review. Creative quality, exact native speech, and lip sync require listening and visual review; automated checks do not approve a take.".into());
    Ok(result)
}
