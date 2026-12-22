//! Bounded production orchestration and recoverable operation ledgers.
pub mod ledger;
mod performance_review;
pub mod planner;
pub mod references;
pub mod spatial;
pub mod voices;
use ledger::Ledger;
use nimo_assets::{Preflight, ResolvedReference};
use nimo_core::{
    Document, Error, Project, Result, Scene, ShotMeta,
    fs::{Lock, hash, hash_bytes, safe_join, write_json},
    media::{self, AudioTrack, Take},
    money::Usd,
};
use nimo_media::{Ffmpeg, MediaEngine, RenderOptions, RenderReport};
use nimo_provider::{
    ModelCaps, ModelKind, ModelProvider, SpeechRequest, VideoRequest,
    staging::{AssetStager, StagingInput},
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{fs, path::PathBuf, time::Duration};

#[derive(Debug, Clone, Default)]
pub struct ProduceOptions {
    pub generation_duration: Option<u32>,
    pub experimental_native_audio: bool,
    pub performance_reference: bool,
    pub authorized_asset_hashes: Option<Vec<String>>,
    pub authorized_plan_hash: Option<String>,
    pub parent_run_id: Option<String>,
    pub budget: Option<Usd>,
    pub approved: bool,
    pub max_attempts: Option<u32>,
    pub video_model: Option<String>,
    pub planner_model: Option<String>,
    pub voice_model: Option<String>,
    pub qc_model: Option<String>,
    pub parallel: Option<u32>,
    pub dry_run: bool,
    pub skip_dialogue: bool,
    pub no_auto_render: bool,
    pub resume: Option<String>,
    pub only_shot: Option<String>,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PlannedAudio {
    #[serde(default)]
    pub performance: Option<nimo_assets::performances::Performance>,
    pub speaker: String,
    pub request: SpeechRequest,
    pub maximum: Usd,
    pub offset_seconds: Option<f64>,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PlannedShot {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub spatial: Option<nimo_core::spatial::ShotLayout>,
    #[serde(default)]
    pub transmitted_references: Vec<String>,
    #[serde(default)]
    pub editorial_duration: f64,
    #[serde(default)]
    pub input_mode: String,
    #[serde(default)]
    pub native_audio: bool,
    #[serde(default)]
    pub voice_targets: Vec<nimo_assets::Voice>,
    pub shot_id: String,
    pub model: ModelCaps,
    pub prompt: String,
    pub duration: u32,
    pub resolution: String,
    pub references: Vec<ResolvedReference>,
    pub audio: Vec<PlannedAudio>,
    pub maximum_video: Usd,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Quote {
    pub schema: String,
    pub scene_id: String,
    pub budget_usd: Option<Usd>,
    pub maximum_usd: Usd,
    pub max_attempts: u32,
    pub parallel: u32,
    pub shots: Vec<PlannedShot>,
    pub blockers: Vec<Value>,
    pub plan_hash: String,
    pub data_egress: Vec<String>,
    pub dry_run: bool,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Job {
    pub id: String,
    pub kind: String,
    pub shot_id: String,
    pub attempt: u32,
    pub state: String,
    pub remote_id: Option<String>,
    pub generation_id: Option<String>,
    pub operation_id: String,
    pub output: PathBuf,
    pub take_id: String,
    pub request_hash: String,
    pub error: Option<String>,
    #[serde(default, skip_serializing_if = "Value::is_null")]
    pub error_context: Value,
    pub audio: Vec<AudioTrack>,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Run {
    pub schema: String,
    pub run_id: String,
    pub project_id: String,
    pub scene_id: String,
    pub state: String,
    pub created_at: String,
    pub quote: Quote,
    pub ledger: Ledger,
    pub jobs: Vec<Job>,
    pub consent: Value,
    pub warnings: Vec<String>,
    pub render: Option<RenderReport>,
    pub fixture: bool,
}

fn cached_models(project: &Project, kind: ModelKind) -> Result<Vec<ModelCaps>> {
    let path = safe_join(
        &project.root,
        format!(".nimo/cache/models-{}.json", kind.name()),
    )?;
    if !path.is_file() {
        return Err(Error::new(
            4,
            "MODEL_CATALOG_MISSING",
            "Dry-run needs a cached model catalog; refresh it explicitly first",
        ));
    }
    let value: Value = serde_json::from_slice(&fs::read(path)?)?;
    serde_json::from_value(value["models"].clone())
        .map_err(|_| Error::new(2, "INVALID_MODEL_CACHE", "Invalid model catalog cache"))
}
fn dependencies(project: &Project, id: &str, options: &ProduceOptions) -> Result<Preflight> {
    let mut report = if options.experimental_native_audio && !options.skip_dialogue {
        nimo_assets::preflight_native_audio_review(project, id)?
    } else {
        nimo_assets::preflight_with_skipped_dialogue(project, id, options.skip_dialogue)?
    };
    if let Some(shot) = &options.only_shot {
        project.shot(shot)?;
        report.shots.retain(|s| s.shot_id == *shot);
        report.blockers.retain(|b| b.shot_id == *shot);
    }
    if options.skip_dialogue {
        report
            .blockers
            .retain(|b| !b.code.starts_with("VOICE_") && !b.code.starts_with("DIALOGUE_"));
    }
    report.ready = report.blockers.is_empty();
    Ok(report)
}
fn supplied_references(references: &[ResolvedReference], frames: bool) -> Vec<&ResolvedReference> {
    let mut seen = std::collections::BTreeSet::new();
    references
        .iter()
        .filter(|reference| {
            if frames {
                ["first-frame", "last-frame"].contains(&reference.asset.role.as_str())
            } else {
                seen.insert((&reference.asset.sha256, &reference.asset.mime))
            }
        })
        .collect()
}
fn prompt(project: &Project, scene: &Scene, shot: &Document<ShotMeta>) -> Result<String> {
    let mut text = format!(
        "Generate exactly ONE continuous shot, without cuts, montage, or actions from other shots. Preserve the approved identities and the dialogue assigned to this shot only.\nScene title (context only): {}\nShot {}: {}\nOn-camera characters: {}\nShot location: {}\nShot direction:\n{}\n",
        scene.document.metadata.title,
        shot.metadata.id,
        shot.metadata.title,
        if shot.metadata.characters.is_empty() {
            "none; do not show people, faces, or a character's point of view".into()
        } else {
            shot.metadata.characters.join(", ")
        },
        shot.metadata
            .location
            .as_deref()
            .unwrap_or("as specified in this shot's direction"),
        shot.body
    );
    if let Some(time) = scene
        .document
        .metadata
        .extra
        .get("time_of_day")
        .and_then(Value::as_str)
    {
        text.push_str(&format!("\nTime of day: {time}\n"));
    }
    for entity in shot
        .metadata
        .characters
        .iter()
        .chain(shot.metadata.vehicles.iter())
        .chain(shot.metadata.location.iter())
    {
        let e = project.entity(entity)?;
        text.push_str(&format!(
            "\n{}\n{}",
            e.document.metadata.title, e.document.body
        ));
    }
    if let Some(layout) = nimo_core::spatial::resolve(project, scene, &shot.metadata)? {
        text.push_str(&layout.direction());
    }
    for turn in &shot.metadata.dialogue {
        text.push_str(&format!(
            "\nExact scripted dialogue by {}: {}\n",
            turn.speaker, turn.text
        ));
    }
    let style = safe_join(
        &project.root,
        PathBuf::from(&project.config.paths.canon).join("visual-style.md"),
    )?;
    if style.is_file() {
        text.push_str(&fs::read_to_string(style)?);
    }
    text.push_str("\nScope lock: canon and style descriptions constrain the listed shot subjects; they do not add people, locations, dialogue, or actions. Remain in this shot's location and framing for the entire clip.\n");
    if text.len() > 65536 {
        return Err(Error::new(
            4,
            "CONTEXT_TOO_LARGE",
            "Relevant shot context exceeds 64 KiB; reduce or split the shot",
        ));
    }
    Ok(text)
}
pub async fn quote(
    project: &Project,
    id: &str,
    options: &ProduceOptions,
    provider: &dyn ModelProvider,
    stager: &dyn AssetStager,
    engine: &Ffmpeg,
) -> Result<Quote> {
    if options.performance_reference {
        performance_review::check_scope(project, id, options, provider)?;
    }
    if options.experimental_native_audio && options.skip_dialogue {
        return Err(Error::new(
            2,
            "CONFLICTING_AUDIO_MODES",
            "Choose provider-native audio review or skipped dialogue explicitly",
        ));
    }
    let preflight = dependencies(project, id, options)?;
    if options.qc_model.is_some() {
        return Err(Error::new(
            4,
            "VISION_QC_CAPABILITY_UNVERIFIED",
            "Paid vision QC lacks a verified input and cost bound for this adapter; structural QC remains available",
        ));
    }
    let mut result = Quote {
        schema: "nimo-production-quote/0.1".into(),
        scene_id: id.into(),
        budget_usd: options.budget,
        maximum_usd: Usd(0),
        max_attempts: options
            .max_attempts
            .unwrap_or(project.config.production.max_attempts_per_shot),
        parallel: options
            .parallel
            .unwrap_or(project.config.production.max_parallel_jobs),
        shots: vec![],
        blockers: preflight
            .blockers
            .iter()
            .map(|b| serde_json::to_value(b).expect("serializable blocker"))
            .collect(),
        plan_hash: String::new(),
        data_egress: vec![
            format!(
                "Relevant scene text, approved images, and dialogue go to {}",
                provider.endpoint()
            ),
            stager.description(),
            "Asynchronous OpenRouter video is not ZDR eligible; lip sync remains unverified".into(),
        ],
        dry_run: options.dry_run,
    };
    if result.max_attempts == 0
        || result.max_attempts > 10
        || result.parallel == 0
        || result.parallel > 32
    {
        return Err(Error::new(
            2,
            "INVALID_LIMIT",
            "Attempts must be 1–10 and parallel jobs 1–32",
        ));
    }
    if !engine.available() {
        result.blockers.push(json!({"code":"FFMPEG_MISSING","message":"Install FFmpeg and ffprobe; run nimo doctor"}));
    }
    if options.experimental_native_audio {
        result.data_egress.push("Explicit native-audio review uses provider-generated voices instead of custom voice assignments. Voice identity, exact wording and lip sync require human review; custom voice approvals remain unchanged.".into());
    }
    if options.performance_reference {
        result
            .data_egress
            .push(nimo_provider::performance_delivery::DISCLOSURE.into());
    }
    if !result.blockers.is_empty() {
        return Ok(result);
    }
    let config = nimo_core::config::effective(Some(project))?;
    if config["providers.ignore"]["value"]
        .as_array()
        .is_some_and(|a| !a.is_empty())
        || config["privacy.data_collection"]["value"] == "deny"
    {
        result.blockers.push(json!({"code":"VIDEO_ROUTING_POLICY_UNVERIFIED","message":"This video adapter cannot verify the configured provider exclusions/data-collection policy; no private inputs will be sent"}));
        return Ok(result);
    }
    if config["privacy.zdr"]["value"] == true {
        result.blockers.push(json!({"code":"VIDEO_ZDR_UNAVAILABLE","message":"Video cannot meet this project's ZDR requirement"}));
        return Ok(result);
    }
    let preferred = options
        .video_model
        .as_deref()
        .or_else(|| config["models.video"]["value"].as_str());
    let video_models = if options.dry_run {
        cached_models(project, ModelKind::Video)
    } else {
        provider.list_models(ModelKind::Video).await
    };
    let models = match video_models {
        Ok(models) => models,
        Err(e) => {
            result
                .blockers
                .push(json!({"code":e.code,"message":e.message}));
            return Ok(result);
        }
    };
    let scene = project.scene(id)?;
    let resolution = format!("{}p", project.config.defaults.height);
    let mut speech_models = None;
    for resolved in &preflight.shots {
        let (_, shot) = project.shot(&resolved.shot_id)?;
        let duration = options
            .generation_duration
            .unwrap_or(shot.metadata.duration_seconds as u32);
        if duration == 0
            || f64::from(duration) < shot.metadata.duration_seconds
            || (options.generation_duration.is_none()
                && f64::from(duration) != shot.metadata.duration_seconds)
        {
            result.blockers.push(json!({"code":"MODEL_DURATION_UNSUPPORTED","shot_id":resolved.shot_id,"message":"Provider requires integral seconds"}));
            continue;
        }
        if (options.experimental_native_audio || options.performance_reference)
            && f64::from(duration) != shot.metadata.duration_seconds
        {
            result.blockers.push(json!({"code":"NATIVE_AUDIO_TRIM_UNVERIFIED","shot_id":resolved.shot_id,"message":"Use the exact editorial duration for native speech; automatic trimming cannot verify spoken-word coverage"}));
            continue;
        }
        let frame_only = resolved
            .references
            .iter()
            .any(|r| ["first-frame", "last-frame"].contains(&r.asset.role.as_str()));
        let supplied = supplied_references(&resolved.references, frame_only);
        for role in ["first-frame", "last-frame"] {
            if resolved
                .references
                .iter()
                .filter(|r| r.asset.role == role)
                .count()
                > 1
            {
                result.blockers.push(json!({"code":"AMBIGUOUS_FRAME_CONTROL","shot_id":resolved.shot_id,"role":role,"message":"Choose one approved frame for each frame role"}));
            }
        }
        let mut candidates = models
            .iter()
            .filter(|m| preferred.is_none_or(|id| m.id == id))
            .filter(|m| {
                !options.experimental_native_audio || options.skip_dialogue || m.generate_audio
            })
            .filter(|m| {
                if frame_only {
                    resolved
                        .references
                        .iter()
                        .filter(|r| ["first-frame", "last-frame"].contains(&r.asset.role.as_str()))
                        .all(|r| m.frame_types.contains(&r.asset.role.replace('-', "_")))
                } else {
                    resolved.references.is_empty()
                        || m.reference_limit.is_some_and(|n| n >= supplied.len())
                }
            })
            .filter_map(|m| {
                m.quote_video_with_inputs(
                    duration,
                    &resolution,
                    &project.config.defaults.aspect_ratio,
                    supplied.len(),
                )
                .ok()
                .map(|cost| (cost, m))
            })
            .collect::<Vec<_>>();
        candidates.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.id.cmp(&b.1.id)));
        let Some((_, selected_model)) = candidates.first().copied() else {
            result.blockers.push(json!({"code":"MODEL_OR_PRICING_UNSUPPORTED","shot_id":resolved.shot_id,"message":"No compatible model with verified bounded pricing; inspect models show"}));
            continue;
        };
        let model = if options.dry_run {
            selected_model.clone()
        } else {
            match provider.bounded_model(selected_model).await {
                Ok(model) => model,
                Err(error) => {
                    result.blockers.push(json!({"code":error.code,"shot_id":resolved.shot_id,"message":error.message}));
                    continue;
                }
            }
        };
        if !provider.fixture()
            && model.supports_inline_video_images()
            && model.raw["nimo_video_endpoint_bound"].is_null()
        {
            result.blockers.push(json!({"code":"PRICING_BOUND_UNVERIFIED","shot_id":resolved.shot_id,"message":"Refresh this model's endpoint bounds explicitly with models show MODEL --kind video --refresh"}));
            continue;
        }
        let maximum = model.quote_video_with_inputs(
            duration,
            &resolution,
            &project.config.defaults.aspect_ratio,
            supplied.len(),
        )?;
        if !resolved.references.is_empty() && !stager.supports(&model) {
            result
                .blockers
                .push(json!({"code":"ASSET_STAGING_UNAVAILABLE","shot_id":resolved.shot_id,"message":"Selected delivery does not have a verified input contract for this model; local storage remains available"}));
            continue;
        }
        let shot_prompt = if options.performance_reference {
            performance_review::direction(
                project, scene, shot, &model, &supplied, frame_only, engine,
            )?
        } else if options.skip_dialogue {
            format!(
                "VISUAL-ONLY SILENT TEST: no speech or dialogue audio. Preserve character, wardrobe and set. The script is retained for a later dialogue version.\n{}",
                prompt(project, scene, shot)?
            )
        } else if options.experimental_native_audio {
            format!(
                "PROVIDER-NATIVE AUDIO REVIEW: generate ambient sound and provider-chosen character voices. Speak only the exact dialogue assigned to this shot, exactly once, by its named speaker. For a shot with no assigned dialogue, use ambience only and no spoken words. Custom voice assignments are not used.\n{}",
                prompt(project, scene, shot)?
            )
        } else {
            prompt(project, scene, shot)?
        };
        let native_audio = (options.experimental_native_audio || options.performance_reference)
            && !options.skip_dialogue;
        let request_bytes = serde_json::to_vec(&VideoRequest {
            performance_reference: None,
            model: model.id.clone(),
            prompt: shot_prompt.clone(),
            duration,
            resolution: resolution.clone(),
            aspect_ratio: project.config.defaults.aspect_ratio.clone(),
            generate_audio: native_audio,
            frame_images: vec![],
            input_references: vec![],
        })?
        .len()
            + if options.performance_reference {
                2048
            } else {
                0
            };
        let inputs = supplied
            .iter()
            .map(|reference| {
                Ok(StagingInput {
                    path: nimo_assets::asset_path(project, &reference.entity, &reference.asset)?,
                    sha256: reference.asset.sha256.clone(),
                    mime: reference.asset.mime.clone(),
                })
            })
            .collect::<Result<Vec<_>>>()?;
        if let Err(error) = stager.preflight(&model, &inputs, request_bytes) {
            result.blockers.push(
                json!({"code":error.code,"shot_id":resolved.shot_id,"message":error.message}),
            );
            continue;
        }
        if frame_only
            && resolved
                .references
                .iter()
                .filter(|r| ["first-frame", "last-frame"].contains(&r.asset.role.as_str()))
                .any(|r| !model.frame_types.contains(&r.asset.role.replace('-', "_")))
        {
            result
                .blockers
                .push(json!({"code":"FRAME_CONTROL_UNSUPPORTED","shot_id":resolved.shot_id}));
            continue;
        }

        if !resolved.references.is_empty()
            && !frame_only
            && model.reference_limit.is_none_or(|n| n < supplied.len())
        {
            result.blockers.push(json!({"code":"REFERENCE_MODE_UNSUPPORTED","shot_id":resolved.shot_id,"message":"Reference capacity is unknown or inadequate; approve a composite first frame or choose another model"}));
            continue;
        }
        let mut audio = vec![];
        if !options.skip_dialogue
            && !options.experimental_native_audio
            && !shot.metadata.dialogue.is_empty()
        {
            let mut cursor = 0.0;
            for (index, turn) in shot.metadata.dialogue.iter().enumerate() {
                if let Some(performance) = nimo_assets::performances::approved_for_turn(
                    project,
                    &shot.metadata.id,
                    index + 1,
                )? {
                    if performance.fixture && !provider.fixture() {
                        return Err(Error::new(
                            4,
                            "FIXTURE_PERFORMANCE",
                            "Fixture recordings cannot establish production dialogue",
                        ));
                    }
                    let start = voices::performance_offset(&performance, turn);
                    if let Some(g) = &performance.generation {
                        let cues = voices::directions(project, scene)?;
                        if voices::direction(&cues, &shot.metadata.id, index + 1) != g.direction {
                            return Err(Error::new(
                                4,
                                "PERFORMANCE_CHANGED",
                                "Review a new reading for updated performance direction",
                            ));
                        }
                    }
                    let offset = start.unwrap_or(cursor);
                    if offset + performance.duration_seconds > shot.metadata.duration_seconds {
                        return Err(Error::new(
                            4,
                            "DIALOGUE_TIMING_OVERFLOW",
                            "Recorded dialogue exceeds the editorial shot duration",
                        ));
                    }
                    cursor = offset + performance.duration_seconds;
                    audio.push(PlannedAudio {
                        speaker: turn.speaker.clone(),
                        request: SpeechRequest {
                            model: "external-recording".into(),
                            input: turn.text.clone(),
                            voice: None,
                            instructions: None,
                            response_format: "source".into(),
                            input_references: vec![],
                            provider: json!({}),
                        },
                        maximum: Usd(0),
                        offset_seconds: start,
                        performance: Some(performance),
                    });
                    continue;
                }
                if resolved.voices.iter().any(|v| {
                    v.character_id == turn.speaker
                        && v.extra
                            .get("synthesis_backend")
                            .is_some_and(|b| b == "elevenlabs")
                }) {
                    return Err(Error::new(
                        4,
                        "PERFORMANCE_APPROVAL_REQUIRED",
                        "Approve the ElevenLabs reading before production",
                    ));
                }
                if speech_models.is_none() {
                    speech_models = Some(if options.dry_run {
                        cached_models(project, ModelKind::Speech)?
                    } else {
                        provider.list_models(ModelKind::Speech).await?
                    });
                }
                let voice = resolved
                    .voices
                    .iter()
                    .find(|v| v.character_id == turn.speaker)
                    .ok_or_else(|| Error::new(4, "VOICE_MISSING", "No approved speaker voice"))?;
                if options
                    .voice_model
                    .as_ref()
                    .is_some_and(|id| *id != voice.model)
                {
                    return Err(Error::new(
                        7,
                        "VOICE_MODEL_CHANGE",
                        "Reapprove the character voice before changing its model",
                    ));
                }
                let model = speech_models
                    .as_ref()
                    .and_then(|models| models.iter().find(|m| m.id == voice.model))
                    .ok_or_else(|| {
                        Error::new(
                            4,
                            "VOICE_MODEL_UNAVAILABLE",
                            "Approved voice model is not in discovery",
                        )
                    })?;
                if voice.reference.is_some() {
                    return Err(Error::new(
                        4,
                        "VOICE_CLONING_CAPABILITY_UNVERIFIED",
                        "Live cloning needs verified endpoint capabilities; use an approved stable voice ID",
                    ));
                }
                if model.raw["supported_voices"]
                    .as_array()
                    .is_none_or(|voices| {
                        !voices.iter().any(|v| v.as_str() == voice.voice.as_deref())
                    })
                {
                    return Err(Error::new(
                        4,
                        "VOICE_CAPABILITY_UNVERIFIED",
                        "Approved voice ID is not listed for this discovered model",
                    ));
                }
                let request = SpeechRequest {
                    model: voice.model.clone(),
                    input: turn.text.clone(),
                    voice: voice.voice.clone(),
                    instructions: (!voice.style.is_empty()).then(|| voice.style.clone()),
                    response_format: "mp3".into(),
                    input_references: vec![],
                    provider: json!({}),
                };
                audio.push(PlannedAudio {
                    performance: None,
                    speaker: turn.speaker.clone(),
                    maximum: provider
                        .bounded_model(model)
                        .await?
                        .quote_speech(turn.text.chars().count() + voice.style.chars().count())?,
                    request,
                    offset_seconds: turn.offset_seconds,
                });
            }
        }
        if options.performance_reference && (audio.len() != 1 || audio[0].performance.is_none()) {
            return Err(Error::new(
                4,
                "PERFORMANCE_APPROVAL_REQUIRED",
                "Expected one approved performance",
            ));
        }
        let audio_max = audio
            .iter()
            .try_fold(Usd(0), |sum, a| sum.plus(a.maximum))?;
        result.maximum_usd = result.maximum_usd.plus(
            maximum
                .plus(audio_max)?
                .times(u64::from(result.max_attempts))?,
        )?;
        result.shots.push(PlannedShot {
            spatial: resolved.spatial.clone(),
            transmitted_references: supplied.iter().map(|r| r.asset.id.clone()).collect(),
            editorial_duration: shot.metadata.duration_seconds,
            input_mode: if options.performance_reference {
                nimo_provider::performance_delivery::MODE
            } else if frame_only {
                "frames"
            } else if resolved.references.is_empty() {
                "text"
            } else {
                "references"
            }
            .into(),
            native_audio,
            voice_targets: resolved.voices.clone(),
            shot_id: resolved.shot_id.clone(),
            model: model.clone(),
            prompt: shot_prompt,
            duration,
            resolution: resolution.clone(),
            references: resolved.references.clone(),
            audio,
            maximum_video: maximum,
        });
    }
    if options.budget.is_some_and(|cap| cap < result.maximum_usd) {
        result.blockers.push(json!({"code":"BUDGET_INSUFFICIENT","message":"Cap is below the quoted worst-case cost including all attempts"}));
    }
    // Include creative inputs and approval snapshots, excluding transport URLs and volatile quote timestamps.
    result.plan_hash = hash_bytes(&serde_json::to_vec(
        &json!({"project":project.config,"scene":scene,"shots":result.shots,"attempts":result.max_attempts,"cap":result.budget_usd,"delivery":stager.description(),"media_root":nimo_core::storage::root(project)?}),
    )?);
    Ok(result)
}
fn run_path(project: &Project, id: &str) -> Result<PathBuf> {
    if !nimo_core::project::valid_slug(id) {
        return Err(Error::new(
            2,
            "INVALID_RUN_ID",
            "Expected a run/job identifier",
        ));
    }
    safe_join(&project.root, format!(".nimo/state/runs/{id}.json"))
}
pub fn persist(project: &Project, run: &Run) -> Result<()> {
    write_json(&run_path(project, &run.run_id)?, run, true)?;
    let scene = project.scene(&run.scene_id)?;
    write_json(
        &safe_join(
            &project.root,
            scene
                .directory
                .join(format!("production/runs/{}.json", run.run_id)),
        )?,
        run,
        true,
    )
}
pub fn load(project: &Project, id: &str) -> Result<Run> {
    let path = run_path(project, id)?;
    let source = if path.exists() {
        path
    } else {
        project
            .scenes
            .iter()
            .map(|s| {
                safe_join(
                    &project.root,
                    s.directory.join(format!("production/runs/{id}.json")),
                )
            })
            .collect::<Result<Vec<_>>>()?
            .into_iter()
            .find(|p| p.exists())
            .ok_or_else(|| Error::new(3, "RUN_NOT_FOUND", "No durable production run found"))?
    };
    let run: Run = serde_json::from_slice(&fs::read(source)?)?;
    if run.schema != "nimo-run/0.1" || run.project_id != project.config.id {
        return Err(Error::new(
            2,
            "INVALID_RUN",
            "Run schema or project mismatch",
        ));
    }
    Ok(run)
}
fn state(project: &Project, run: &mut Run, next: &str) -> Result<()> {
    run.state = next.into();
    persist(project, run)
}
fn uncertain_video_jobs(run: &Run) -> impl Iterator<Item = &Job> {
    run.jobs
        .iter()
        .filter(|job| job.kind == "video" && job.state == "submission_uncertain")
}

fn unresolved_video_error(run: &Run) -> Option<Error> {
    let first = uncertain_video_jobs(run).next()?;
    let shots = uncertain_video_jobs(run)
        .map(|job| job.shot_id.as_str())
        .collect::<Vec<_>>()
        .join(", ");
    Some(Error::new(
        5,
        "SUBMISSION_UNCERTAIN",
        format!("No acknowledged video job ID for {shots}. Reservations remain held. Check provider activity before purchasing replacements."),
    ).context(first.error_context.clone()))
}

fn failed(project: &Project, run: &mut Run, error: Error) -> Error {
    run.state = if error.code == "CANCELLED" {
        "cancelled"
    } else if error.code == "SUBMISSION_UNCERTAIN" || error.context["submission_uncertain"] == true
    {
        "submission_uncertain"
    } else {
        "partial"
    }
    .into();
    let warning = format!("{}: {}", error.code, error.message);
    if !run.warnings.contains(&warning) {
        run.warnings.push(warning);
    }
    let _ = persist(project, run);
    let provider_error = error.context.clone();
    let mut context = json!({
        "run_id": run.run_id, "state": run.state, "ledger": run.ledger,
        "warnings": run.warnings, "provider_error": provider_error,
    });
    if let Some(first) = uncertain_video_jobs(run).next() {
        context["job_id"] = json!(first.id);
        context["shot_id"] = json!(first.shot_id);
        context["uncertain_shots"] = json!(
            uncertain_video_jobs(run)
                .map(|job| &job.shot_id)
                .collect::<Vec<_>>()
        );
        context["completed_shots"] = json!(
            run.jobs
                .iter()
                .filter(|job| job.kind == "video" && job.state == "completed")
                .map(|job| &job.shot_id)
                .collect::<Vec<_>>()
        );
        context["review_path"] = json!(run.render.as_ref().map(|report| &report.path));
    }
    error.context(context)
}

pub async fn produce(
    project: &Project,
    id: &str,
    options: &ProduceOptions,
    provider: &dyn ModelProvider,
    stager: &dyn AssetStager,
    engine: &Ffmpeg,
) -> Result<Value> {
    if options.dry_run && options.resume.is_some() {
        return Err(Error::new(
            2,
            "CONFLICTING_OPTIONS",
            "--dry-run cannot be combined with --resume; recovery may poll providers and write files",
        ));
    }
    if let Some(id) = &options.resume {
        return resume(project, id, provider, engine).await;
    }
    if project.scene(id)?.shots.is_empty() && !options.dry_run {
        return plan_then_produce(project, id, options, provider, stager, engine).await;
    }
    let quote = quote(project, id, options, provider, stager, engine).await?;
    if options.dry_run {
        return Ok(
            json!({"dry_run":true,"ready":quote.blockers.is_empty(),"paid_jobs":0,"quote":quote}),
        );
    }
    if !quote.blockers.is_empty() {
        return Err(Error::new(
            if quote
                .blockers
                .iter()
                .any(|b| b["code"] == "BUDGET_INSUFFICIENT")
            {
                6
            } else {
                4
            },
            "BLOCKED_PREFLIGHT",
            "Resolve quote/preflight blockers before paid production",
        )
        .context(json!({"quote":quote,"paid_jobs":0})));
    }
    let cap = options.budget.ok_or_else(|| {
        Error::new(
            6,
            "BUDGET_REQUIRED",
            "Supply --budget-usd and explicitly approve the quoted plan",
        )
    })?;
    if !options.approved {
        return Err(Error::new(6,"SPEND_APPROVAL_REQUIRED","Explicit spend approval is required; --yes and a budget alone do not authorize spending").context(json!({"quote":quote,"paid_jobs":0})));
    }
    if options
        .authorized_plan_hash
        .as_ref()
        .is_some_and(|hash| *hash != quote.plan_hash)
    {
        return Err(Error::new(
            7,
            "AUTHORIZED_PLAN_CHANGED",
            "Inputs, models, or prices changed after consent; review a fresh quote",
        ));
    }
    if options
        .authorized_asset_hashes
        .as_ref()
        .is_some_and(|allowed| {
            quote
                .shots
                .iter()
                .flat_map(|s| s.references.iter())
                .any(|r| !allowed.contains(&r.asset.sha256))
        })
    {
        return Err(Error::new(
            7,
            "AUTHORIZED_ASSETS_CHANGED",
            "The proposed plan requires references outside the authorized envelope",
        ));
    }
    let run_id = format!("run-{}", uuid::Uuid::new_v4());
    let _lock = Lock::acquire(&safe_join(
        &project.root,
        format!(".nimo/state/locks/{run_id}.lock"),
    )?)?;
    let mut run = Run {
        schema: "nimo-run/0.1".into(),
        run_id: run_id.clone(),
        project_id: project.config.id.clone(),
        scene_id: id.into(),
        state: "approved".into(),
        created_at: chrono::Utc::now().to_rfc3339(),
        ledger: Ledger::new(cap)?,
        consent: json!({"at":chrono::Utc::now().to_rfc3339(),"plan_hash":quote.plan_hash,"cap_usd":cap,"method":"explicit-director-consent","parent_run_id":options.parent_run_id}),
        quote,
        jobs: vec![],
        warnings: vec![],
        render: None,
        fixture: provider.fixture(),
    };
    if options.skip_dialogue {
        run.warnings
            .push("Dialogue explicitly skipped; scene remains incomplete".into());
    }
    persist(project, &run)?;
    let result = if options.performance_reference {
        performance_review::execute(project, &mut run, provider, stager, engine).await
    } else {
        execute_run(project, &mut run, options, provider, stager, engine).await
    };
    match result {
        Ok(()) => Ok(serde_json::to_value(run)?),
        Err(e) => Err(failed(project, &mut run, e)),
    }
}

async fn execute_run(
    project: &Project,
    run: &mut Run,
    options: &ProduceOptions,
    provider: &dyn ModelProvider,
    stager: &dyn AssetStager,
    engine: &Ffmpeg,
) -> Result<()> {
    // Submit in bounded batches. Remote jobs execute concurrently; state and reservations remain serialized.
    let plans = run.quote.shots.clone();
    for batch in plans.chunks(run.quote.parallel as usize) {
        check_cancel(project, run)?;
        let mut pending = vec![];
        for plan in batch {
            let (scene, shot) = project.shot(&plan.shot_id)?;
            let pinned = media::selections(project, scene)?
                .selections
                .get(&plan.shot_id)
                .is_some_and(|s| s.status == "approved");
            if pinned {
                run.warnings.push(format!(
                    "{} retains its director-approved take",
                    plan.shot_id
                ));
                continue;
            }
            let mut audio = vec![];
            if !plan.audio.is_empty() {
                state(project, run, "generating_audio")?;
                let mut cursor = 0.0;
                for track in &plan.audio {
                    check_cancel(project, run)?;
                    if let Some(performance) = &track.performance {
                        nimo_assets::performances::verify(project, performance)?;
                        let offset = track.offset_seconds.unwrap_or(cursor);
                        if offset + performance.duration_seconds > shot.metadata.duration_seconds {
                            return Err(Error::new(
                                4,
                                "DIALOGUE_TIMING_OVERFLOW",
                                "Recorded dialogue exceeds the editorial shot duration",
                            ));
                        }
                        cursor = offset + performance.duration_seconds;
                        audio.push(AudioTrack {
                            path: performance.path.clone(),
                            sha256: performance.sha256.clone(),
                            speaker: performance.speaker.clone(),
                            transcript: performance.transcript.clone(),
                            offset_seconds: offset,
                            fixture: performance.fixture,
                        });
                        continue;
                    }
                    let operation = run.ledger.reserve("speech", track.maximum)?;
                    let job_id = format!("job-{}", uuid::Uuid::new_v4());
                    let relative = PathBuf::from(format!(
                        "media/audio/{}/{job_id}.mp3",
                        scene.document.metadata.id
                    ));
                    run.jobs.push(Job {
                        id: job_id.clone(),
                        kind: "speech".into(),
                        shot_id: plan.shot_id.clone(),
                        attempt: 1,
                        state: "submission_intent".into(),
                        remote_id: None,
                        generation_id: None,
                        operation_id: operation.clone(),
                        output: relative.clone(),
                        take_id: String::new(),
                        request_hash: hash_bytes(&serde_json::to_vec(&track.request)?),
                        error: None,
                        error_context: Value::Null,
                        audio: vec![],
                    });
                    persist(project, run)?;
                    let response = provider.synthesize_speech(&track.request).await?;
                    let index = run.jobs.len() - 1;
                    run.jobs[index].generation_id = response.generation_id.clone();
                    run.jobs[index].state = "received".into();
                    persist(project, run)?;
                    if response.content_type != "audio/mpeg" {
                        return Err(Error::new(
                            5,
                            "AUDIO_FORMAT_UNSUPPORTED",
                            "Requested MP3 but provider returned a different format; no PCM format is guessed",
                        ));
                    }
                    let path = nimo_core::storage::resolve(project, &relative)?;
                    nimo_core::fs::atomic_write(&path, &response.bytes, false)?;
                    let offset = track.offset_seconds.unwrap_or(cursor);
                    let duration = audio_duration(engine, &path)?;
                    if offset + duration > shot.metadata.duration_seconds + 0.25 {
                        return Err(Error::new(
                            4,
                            "DIALOGUE_TIMING_OVERFLOW",
                            "Dialogue exceeds shot duration; adjust the proposed shot timeline",
                        ));
                    }
                    cursor = offset + duration;
                    audio.push(AudioTrack {
                        path: relative,
                        sha256: hash(&path)?,
                        speaker: track.speaker.clone(),
                        transcript: track.request.input.clone(),
                        offset_seconds: offset,
                        fixture: provider.fixture(),
                    });
                    let actual = if let Some(id) = response.generation_id {
                        provider
                            .usage(&id)
                            .await
                            .ok()
                            .and_then(|v| nimo_provider::usage_cost(&v).ok().flatten())
                    } else {
                        None
                    };
                    run.jobs[index].state = "completed".into();
                    run.ledger.reconcile(&operation, actual)?;
                    persist(project, run)?;
                }
            }
            state(project, run, "generating_video")?;
            if let Some(index) = submit(
                project,
                run,
                plan,
                VideoAudio::Overlay(audio),
                1,
                provider,
                stager,
            )
            .await?
            {
                pending.push(index);
            }
        }
        for index in pending {
            complete(project, run, index, provider, engine).await?;
        }
    }
    // Structural failures can be retried only after an acknowledged completion, within the original attempts and cap.
    for plan in &plans {
        let indices = run
            .jobs
            .iter()
            .enumerate()
            .filter(|(_, j)| j.kind == "video" && j.shot_id == plan.shot_id)
            .map(|(i, _)| i)
            .collect::<Vec<_>>();
        if let Some(mut index) = indices.last().copied() {
            while run.jobs[index].state == "qc_failed"
                && run.jobs[index].attempt < run.quote.max_attempts
            {
                state(project, run, "retrying")?;
                let previous = run.jobs[index].clone();
                let Some(next) = submit(
                    project,
                    run,
                    plan,
                    VideoAudio::Overlay(previous.audio),
                    previous.attempt + 1,
                    provider,
                    stager,
                )
                .await?
                else {
                    // An uncertain retry must never trigger another purchase for this shot.
                    break;
                };
                index = next;
                complete(project, run, index, provider, engine).await?;
            }
        }
    }
    let unresolved = unresolved_video_error(run);
    if unresolved.is_none()
        || run
            .jobs
            .iter()
            .any(|job| job.kind == "video" && job.state == "completed")
    {
        finalize(
            project,
            run,
            engine,
            options.no_auto_render || options.only_shot.is_some(),
            options.skip_dialogue,
        )?;
    }
    unresolved.map_or(Ok(()), Err)
}
fn audio_duration(engine: &Ffmpeg, path: &std::path::Path) -> Result<f64> {
    let output = std::process::Command::new(&engine.ffprobe)
        .args([
            "-v",
            "error",
            "-protocol_whitelist",
            "file,pipe",
            "-f",
            "mp3",
            "-show_entries",
            "format=duration",
            "-of",
            "json",
        ])
        .arg(path)
        .output()
        .map_err(|e| Error::new(8, "AUDIO_PROBE_FAILED", e.to_string()))?;
    if !output.status.success() {
        return Err(Error::new(
            8,
            "AUDIO_PROBE_FAILED",
            "Speech output is not decodable audio",
        ));
    }
    let value: Value = serde_json::from_slice(&output.stdout)?;
    value["format"]["duration"]
        .as_str()
        .and_then(|s| s.parse::<f64>().ok())
        .filter(|n| n.is_finite() && *n > 0.0)
        .ok_or_else(|| Error::new(8, "AUDIO_PROBE_FAILED", "Audio duration unavailable"))
}

enum VideoAudio {
    Overlay(Vec<AudioTrack>),
    Reference(nimo_provider::performance_delivery::Reference),
}

/// Return a pollable job index, or None only after durably recording a missing
/// acknowledgement with its full reservation. All other failures stop scheduling.
async fn submit(
    project: &Project,
    run: &mut Run,
    plan: &PlannedShot,
    audio: VideoAudio,
    attempt: u32,
    provider: &dyn ModelProvider,
    stager: &dyn AssetStager,
) -> Result<Option<usize>> {
    check_cancel(project, run)?;
    for reference in &plan.references {
        nimo_assets::verify(project, &reference.entity, &reference.asset)?;
    }
    let (audio, performance_reference) = match audio {
        VideoAudio::Overlay(tracks) => (tracks, None),
        VideoAudio::Reference(reference) => (vec![], Some(reference)),
    };
    let mut request = VideoRequest {
        performance_reference,
        model: plan.model.id.clone(),
        prompt: plan.prompt.clone(),
        duration: plan.duration,
        resolution: plan.resolution.clone(),
        aspect_ratio: project.config.defaults.aspect_ratio.clone(),
        frame_images: vec![],
        input_references: vec![],
        generate_audio: plan.native_audio,
    };
    for reference in supplied_references(&plan.references, plan.input_mode == "frames") {
        let input = stager
            .stage(
                &nimo_assets::asset_path(project, &reference.entity, &reference.asset)?,
                &reference.asset.sha256,
                &reference.asset.mime,
            )
            .await?;
        let mut image = input.image_part();
        if plan.input_mode == "frames" {
            image["frame_type"] = json!(reference.asset.role.replace('-', "_"));
            request.frame_images.push(image);
        } else {
            request.input_references.push(image);
        }
    }
    if plan.input_mode == "frames"
        && plan
            .references
            .iter()
            .any(|r| !["first-frame", "last-frame"].contains(&r.asset.role.as_str()))
    {
        run.warnings.push(format!("{} uses approved frame guidance; identity/set references were verified but cannot be supplied simultaneously. Continuity remains unverified.",plan.shot_id));
    }
    check_cancel(project, run)?;
    let operation = run.ledger.reserve("video", plan.maximum_video)?;
    let id = format!("job-{}", uuid::Uuid::new_v4());
    let take_id = format!("take-{}", uuid::Uuid::new_v4());
    let (scene, _) = project.shot(&plan.shot_id)?;
    let index = run.jobs.len();
    run.jobs.push(Job {
        id,
        kind: "video".into(),
        shot_id: plan.shot_id.clone(),
        attempt,
        state: "submission_intent".into(),
        remote_id: None,
        generation_id: None,
        operation_id: operation.clone(),
        output: PathBuf::from(format!(
            "media/generations/{}/{take_id}.mp4",
            scene.document.metadata.id
        )),
        take_id,
        request_hash: hash_bytes(&serde_json::to_vec(plan)?),
        error: None,
        error_context: Value::Null,
        audio,
    });
    persist(project, run)?;
    // There is deliberately no retry around this chargeable request.
    let remote = match provider.submit_video(&request).await {
        Ok(remote) => remote,
        Err(e) => {
            let uncertain =
                e.code == "SUBMISSION_UNCERTAIN" || e.context["submission_uncertain"] == true;
            run.jobs[index].state = if uncertain {
                "submission_uncertain"
            } else {
                "failed"
            }
            .into();
            run.jobs[index].error = Some(e.code.clone());
            run.jobs[index].error_context = e.context.clone();
            run.ledger.state(&operation, "unknown")?;
            if uncertain {
                run.warnings.push(format!(
                    "{}: {}. Video submission uncertain, reservation held. No automatic retry.",
                    plan.shot_id, e.message
                ));
                persist(project, run)?;
                return Ok(None);
            }
            persist(project, run)?;
            return Err(e);
        }
    };
    run.jobs[index].remote_id = Some(remote.id);
    run.jobs[index].generation_id = remote.generation_id;
    run.jobs[index].state = "pending".into();
    run.ledger.state(&operation, "submitted")?;
    persist(project, run)?;
    Ok(Some(index))
}
async fn complete(
    project: &Project,
    run: &mut Run,
    index: usize,
    provider: &dyn ModelProvider,
    engine: &Ffmpeg,
) -> Result<()> {
    let job = run.jobs[index].clone();
    if ["completed", "qc_failed"].contains(&job.state.as_str()) {
        return Ok(());
    }
    let remote = job.remote_id.as_deref().ok_or_else(|| {
        Error::new(
            5,
            "SUBMISSION_UNCERTAIN",
            "No acknowledged provider job ID; never automatically resubmit",
        )
    })?;
    let mut transient = 0u32;
    let mut polls = 0u32;
    loop {
        check_cancel(project, run)?;
        let status = match provider.poll_video(remote).await {
            Ok(status) => {
                transient = 0;
                status
            }
            Err(e) => {
                transient += 1;
                if transient > 5 {
                    return Err(e);
                }
                let delay = e.context["retry_after_seconds"]
                    .as_u64()
                    .unwrap_or(1 << transient.min(5))
                    .clamp(1, 60);
                tokio::time::sleep(Duration::from_secs(delay)).await;
                continue;
            }
        };
        if status.id != remote {
            return Err(Error::new(
                5,
                "PROVIDER_JOB_MISMATCH",
                "Poll response belongs to another job",
            ));
        }
        if status.generation_id.is_some() {
            run.jobs[index].generation_id = status.generation_id.clone();
        }
        match status.status.as_str() {
            "completed" => {
                run.jobs[index].state = "downloading".into();
                persist(project, run)?;
                let path = nimo_core::storage::resolve(project, &job.output)?;
                if !path.exists() {
                    let mut attempts = 0;
                    loop {
                        match provider.download_video(remote, &path).await {
                            Ok(()) => break,
                            Err(e) => {
                                attempts += 1;
                                if attempts >= 3 {
                                    return Err(e);
                                }
                                tokio::time::sleep(Duration::from_secs(attempts)).await;
                            }
                        }
                    }
                }
                let actual = nimo_provider::usage_cost(&status.usage)?;
                let actual = if actual.is_some() {
                    actual
                } else if let Some(id) = &run.jobs[index].generation_id {
                    provider
                        .usage(id)
                        .await
                        .ok()
                        .and_then(|v| nimo_provider::usage_cost(&v).ok().flatten())
                } else {
                    None
                };
                let reconciliation = run.ledger.reconcile(&job.operation_id, actual);
                persist(project, run)?;
                reconciliation?;
                state(project, run, "evaluating")?;
                let probe = engine.probe(&path);
                let plan = run
                    .quote
                    .shots
                    .iter()
                    .find(|p| p.shot_id == job.shot_id)
                    .ok_or_else(|| Error::new(10, "PLAN_MISSING", "Job has no quoted shot"))?;
                let decodable = probe.is_ok() && engine.decode(&path).is_ok();
                let duration_ok = probe
                    .as_ref()
                    .is_ok_and(|p| (p.duration_seconds - f64::from(plan.duration)).abs() <= 0.25);
                let dimensions_ok = probe.as_ref().is_ok_and(|p| {
                    p.width == project.config.defaults.width
                        && p.height == project.config.defaults.height
                });
                let audio_ok = !plan.native_audio || probe.as_ref().is_ok_and(|p| p.audio);
                let valid = decodable && duration_ok && dimensions_ok && audio_ok;
                if !plan.native_audio && probe.as_ref().is_ok_and(|p| p.audio) {
                    run.warnings.push(format!("{} contains an embedded audio stream although native audio was disabled. Its source bytes are retained; review renders exclude embedded provider audio.", job.take_id));
                }
                let mut qc = json!({"schema":"nimo-qc/0.1","shot_id":job.shot_id,"take_id":job.take_id,"checks":{"decodable":if decodable{"pass"}else{"fail"},"duration":if duration_ok{"pass"}else{"fail"},"dimensions":if dimensions_ok{"pass"}else{"fail"},"native_audio":if audio_ok{"pass"}else{"fail"},"face_consistency":"uncertain","dialogue_wording":"not_tested","lip_sync":"not_verified"},"selection":if valid{"provisional"}else{"rejected"},"fixture":provider.fixture(),"warnings":["Human continuity and performance review required"]});
                let review_only = plan.input_mode == nimo_provider::performance_delivery::MODE;
                if review_only && valid {
                    qc["selection"] = json!("candidate");
                }
                if let Some(layout) = &plan.spatial {
                    let evidence = if valid {
                        spatial::check(
                            project,
                            engine,
                            layout,
                            &plan.references,
                            &path,
                            plan.editorial_duration,
                        )
                    } else {
                        json!({"status":"unmeasured","reason":"structural_qc_failed"})
                    };
                    qc["checks"]["spatial"] = evidence["status"].clone();
                    run.warnings.push(format!(
                        "{} spatial continuity: {}. Director review required.",
                        job.shot_id,
                        evidence["status"].as_str().unwrap_or("unmeasured")
                    ));
                    qc["spatial"] = evidence;
                }
                let (scene, _) = project.shot(&job.shot_id)?;
                let mut take = Take {
                    schema: "nimo-take/0.1".into(),
                    id: job.take_id.clone(),
                    shot_id: job.shot_id.clone(),
                    path: job.output.clone(),
                    sha256: hash(&path)?,
                    fixture: provider.fixture(),
                    source: provider.name().into(),
                    created_at: chrono::Utc::now().to_rfc3339(),
                    audio: job.audio,
                    provenance: json!({"run_id":run.run_id,"job_id":job.id,"remote_id":remote,"request_hash":job.request_hash,"references":plan.references,"transmitted_references":plan.transmitted_references,"model":plan.model.id,"native_audio_experimental":plan.native_audio,"voice_targets":plan.voice_targets,"performances":plan.audio.iter().filter_map(|a|a.performance.as_ref()).collect::<Vec<_>>(),"editorial_duration":if plan.editorial_duration > 0.0 {plan.editorial_duration} else {f64::from(plan.duration)}}),
                    qc: qc.clone(),
                };
                if review_only {
                    take.provenance["performance_reference"] = json!(plan.input_mode);
                }
                if let Some(layout) = &plan.spatial {
                    take.provenance["spatial"] = serde_json::to_value(layout)?;
                }
                let record = safe_join(
                    &project.root,
                    scene
                        .directory
                        .join(format!("production/takes/{}.json", take.id)),
                )?;
                if !record.exists() {
                    media::register(project, scene, &take)?;
                }
                let qc_path = safe_join(
                    &project.root,
                    scene
                        .directory
                        .join(format!("production/qc/{}.json", take.id)),
                )?;
                if !qc_path.exists() {
                    write_json(&qc_path, &qc, false)?;
                }
                if valid {
                    if !review_only {
                        state(project, run, "selecting")?;
                    }
                    if !review_only
                        && !media::selections(project, scene)?
                            .selections
                            .get(&job.shot_id)
                            .is_some_and(|s| s.status == "approved")
                    {
                        media::select(project, &job.shot_id, &job.take_id, "provisional")?;
                    }
                    run.jobs[index].state = "completed".into();
                } else {
                    run.jobs[index].state = "qc_failed".into();
                    run.warnings
                        .push(format!("{} failed structural QC", job.take_id));
                }
                persist(project, run)?;
                return Ok(());
            }
            "failed" | "cancelled" | "expired" => {
                run.jobs[index].state = status.status;
                run.jobs[index].error = Some("PROVIDER_GENERATION_FAILED".into());
                run.ledger
                    .reconcile(&job.operation_id, nimo_provider::usage_cost(&status.usage)?)?;
                persist(project, run)?;
                return Err(Error::new(
                    5,
                    "PROVIDER_GENERATION_FAILED",
                    "Remote job failed; no automatic paid resubmission",
                ));
            }
            "pending" | "processing" | "in_progress" | "queued" => {
                run.jobs[index].state = status.status;
                persist(project, run)?;
                polls += 1;
                if polls >= 120 {
                    return Err(Error::new(
                        5,
                        "POLL_TIMEOUT",
                        "Polling paused after an hour; resume the existing job",
                    ));
                }
                tokio::time::sleep(Duration::from_secs(30)).await;
            }
            _ => {
                return Err(Error::new(
                    5,
                    "PROVIDER_SCHEMA",
                    "Unknown provider status; existing job remains recoverable",
                ));
            }
        }
    }
}
fn jobs_complete(jobs: &[Job]) -> bool {
    jobs.iter().all(|job| {
        job.state == "completed"
            // Keep failed QC attempts in history, but let a successful retry supersede them.
            || (job.kind == "video"
                && job.state == "qc_failed"
                && jobs.iter().any(|later| {
                    later.kind == "video"
                        && later.shot_id == job.shot_id
                        && later.attempt > job.attempt
                        && later.state == "completed"
                }))
    })
}
fn finalize(
    project: &Project,
    run: &mut Run,
    engine: &Ffmpeg,
    no_render: bool,
    skip_dialogue: bool,
) -> Result<()> {
    if no_render {
        run.warnings
            .push("Render not requested; completed takes are not a finished scene".into());
        return state(
            project,
            run,
            if skip_dialogue || !jobs_complete(&run.jobs) {
                "partial"
            } else {
                "completed"
            },
        );
    }
    state(project, run, "assembling")?;
    let report = nimo_media::render(
        engine,
        project,
        &run.scene_id,
        &RenderOptions {
            output: None,
            allow_partial: true,
        },
    )?;
    let partial = report.partial || skip_dialogue || !jobs_complete(&run.jobs);
    run.render = Some(report);
    state(project, run, if partial { "partial" } else { "completed" })
}
pub fn runs(project: &Project) -> Result<Vec<Run>> {
    let mut result: Vec<Run> = vec![];
    for scene in &project.scenes {
        let dir = safe_join(&project.root, scene.directory.join("production/runs"))?;
        if !dir.is_dir() {
            continue;
        }
        for entry in fs::read_dir(dir)? {
            let entry = entry?;
            if entry.path().extension().is_some_and(|e| e == "json") {
                let path = scene
                    .directory
                    .join("production/runs")
                    .join(entry.file_name());
                let value: Value =
                    serde_json::from_slice(&fs::read(safe_join(&project.root, path)?)?)?;
                if value.get("ledger").is_some() {
                    result.push(serde_json::from_value(value)?);
                }
            }
        }
    }
    result.sort_by(|a, b| a.created_at.cmp(&b.created_at));
    Ok(result)
}
pub fn locate(project: &Project, id: &str) -> Result<Run> {
    if id.starts_with("run-") {
        return load(project, id);
    }
    runs(project)?
        .into_iter()
        .find(|r| {
            r.jobs
                .iter()
                .any(|j| j.id == id || j.remote_id.as_deref() == Some(id))
        })
        .ok_or_else(|| Error::new(3, "JOB_NOT_FOUND", "No job with that identity"))
}
pub async fn resume(
    project: &Project,
    id: &str,
    provider: &dyn ModelProvider,
    engine: &Ffmpeg,
) -> Result<Value> {
    let mut run = locate(project, id)?;
    let _lock = Lock::acquire(&safe_join(
        &project.root,
        format!(".nimo/state/locks/{}.lock", run.run_id),
    )?)?;
    if run.fixture != provider.fixture() {
        return Err(Error::new(
            4,
            "PROVIDER_MISMATCH",
            "Resume must use the same live/fixture provider class",
        ));
    }
    if run.state == "completed" {
        return Ok(serde_json::to_value(run)?);
    }
    write_json(
        &safe_join(
            &project.root,
            format!(".nimo/state/cancel/{}.json", run.run_id),
        )?,
        &json!({"requested":false}),
        true,
    )?;
    for index in 0..run.jobs.len() {
        if run.jobs[index].kind == "video"
            && run.jobs[index].state != "completed"
            && run.jobs[index].state != "qc_failed"
        {
            if run.jobs[index].remote_id.is_none() {
                if !matches!(
                    run.jobs[index].state.as_str(),
                    "submission_uncertain" | "failed" | "expired" | "cancelled"
                ) {
                    // A crash between sending and saving the acknowledgement is ambiguous.
                    run.jobs[index].state = "submission_uncertain".into();
                    run.ledger.state(&run.jobs[index].operation_id, "unknown")?;
                    persist(project, &run)?;
                }
                // A different shot can have a recoverable ID later in the same run.
                continue;
            }
            if let Err(e) = complete(project, &mut run, index, provider, engine).await {
                return Err(failed(project, &mut run, e));
            }
        }
    }
    if let Some(error) = unresolved_video_error(&run) {
        return Err(failed(project, &mut run, error));
    }
    let candidate = run
        .quote
        .shots
        .iter()
        .any(|s| s.input_mode == nimo_provider::performance_delivery::MODE);
    finalize(project, &mut run, engine, candidate, false)?;
    Ok(serde_json::to_value(run)?)
}
fn check_cancel(project: &Project, run: &Run) -> Result<()> {
    let path = safe_join(
        &project.root,
        format!(".nimo/state/cancel/{}.json", run.run_id),
    )?;
    if path.is_file() {
        let value: Value = serde_json::from_slice(&fs::read(path)?)?;
        if value["requested"] == true {
            return Err(Error::new(
                130,
                "CANCELLED",
                "Local scheduling/polling stopped. Remote jobs may still complete and bill; reservations remain held",
            ));
        }
    }
    Ok(())
}
pub fn cancel(project: &Project, id: &str, confirmed: bool) -> Result<Value> {
    if !confirmed {
        return Err(Error::new(
            7,
            "DIRECTOR_APPROVAL_REQUIRED",
            "Cancellation requires --confirm",
        ));
    }
    let run = locate(project, id)?;
    write_json(
        &safe_join(
            &project.root,
            format!(".nimo/state/cancel/{}.json", run.run_id),
        )?,
        &json!({"requested":true}),
        true,
    )?;
    let lock = Lock::acquire(&safe_join(
        &project.root,
        format!(".nimo/state/locks/{}.lock", run.run_id),
    )?);
    match lock {
        Ok(_lock) => {
            let mut run = load(project, &run.run_id)?;
            run.warnings.push("Local scheduling stopped. Remote jobs may still complete and bill; reservations remain held".into());
            state(project, &mut run, "cancelled")?;
            Ok(serde_json::to_value(run)?)
        }
        Err(e) if e.code == "LOCKED" => Ok(
            json!({"run_id":run.run_id,"state":"cancel_requested","remote_cancellation":"unsupported","possible_charges":true}),
        ),
        Err(e) => Err(e),
    }
}
pub fn costs(project: &Project, scene: Option<&str>) -> Result<Value> {
    let runs = runs(project)?
        .into_iter()
        .filter(|r| scene.is_none_or(|s| r.scene_id == s))
        .collect::<Vec<_>>();
    let mut reported = Usd(0);
    let mut reserved = Usd(0);
    let mut unknown = 0;
    let mut fixture_usd = Usd(0);
    for run in &runs {
        if run.fixture {
            fixture_usd = fixture_usd.plus(run.ledger.committed()?)?;
            continue;
        }
        for op in &run.ledger.operations {
            if let Some(actual) = op.provider_reported_actual {
                reported = reported.plus(actual)?;
            } else {
                reserved = reserved.plus(op.reserved)?;
                unknown += 1;
            }
        }
    }
    let voice_runs = voices::runs(project)?
        .into_iter()
        .filter(|r| scene.is_none_or(|s| r.quote.task.scene() == Some(s)))
        .collect::<Vec<_>>();
    for run in &voice_runs {
        if run.quote.fixture {
            fixture_usd = fixture_usd.plus(run.ledger.committed()?)?;
            continue;
        }
        for operation in &run.ledger.operations {
            if let Some(actual) = operation.provider_reported_actual {
                reported = reported.plus(actual)?
            } else {
                reserved = reserved.plus(operation.reserved)?;
                unknown += 1
            }
        }
    }
    let mut agent_sessions = vec![];
    let reference_runs = if scene.is_none() {
        references::runs(project)?
    } else {
        vec![]
    };
    for reference in &reference_runs {
        let ledger: Ledger = serde_json::from_value(reference["ledger"].clone())?;
        if reference["fixture"] == true {
            fixture_usd = fixture_usd.plus(ledger.committed()?)?;
            continue;
        }
        for operation in &ledger.operations {
            if let Some(actual) = operation.provider_reported_actual {
                reported = reported.plus(actual)?;
            } else {
                reserved = reserved.plus(operation.reserved)?;
                unknown += 1;
            }
        }
    }
    if scene.is_none() {
        let directory = safe_join(&project.root, "production/agent-sessions")?;
        if directory.is_dir() {
            for entry in fs::read_dir(directory)? {
                let entry = entry?;
                if entry.path().extension().is_some_and(|e| e == "json") {
                    let path = PathBuf::from("production/agent-sessions").join(entry.file_name());
                    let value: Value =
                        serde_json::from_slice(&fs::read(safe_join(&project.root, path)?)?)?;
                    let ledger: Ledger = serde_json::from_value(value["ledger"].clone())?;
                    for operation in &ledger.operations {
                        if operation.kind == "voice_allocation"
                            && voice_runs
                                .iter()
                                .any(|r| r.parent_operation_id.as_deref() == Some(&operation.id))
                        {
                            continue;
                        }
                        if operation.kind == "production_allocation" {
                            continue;
                        }
                        if operation.kind == "reference_allocation"
                            && reference_runs
                                .iter()
                                .any(|run| run["consent"]["parent_run_id"] == value["session_id"])
                        {
                            continue;
                        }
                        if value["fixture"] == true {
                            fixture_usd = fixture_usd.plus(
                                operation
                                    .provider_reported_actual
                                    .unwrap_or(operation.reserved),
                            )?;
                            continue;
                        }
                        if let Some(actual) = operation.provider_reported_actual {
                            reported = reported.plus(actual)?;
                        } else {
                            reserved = reserved.plus(operation.reserved)?;
                            unknown += 1;
                        }
                    }
                    agent_sessions.push(value);
                }
            }
        }
    }
    Ok(
        json!({"reported_actual_usd":reported,"fixture_accounting_usd":fixture_usd,"reserved_or_unknown_usd":reserved,"unknown_operations":unknown,"reference_runs":reference_runs,"voice_runs":voice_runs.iter().map(voices::Run::summary).collect::<Vec<_>>(),"agent_sessions":agent_sessions,"runs":runs.iter().map(|r|json!({"run_id":r.run_id,"scene_id":r.scene_id,"ledger":r.ledger})).collect::<Vec<_>>()}),
    )
}

/// Quote the bounded planning phase when a scene has no shots. Media remains gated after planning.
pub async fn planning_envelope(
    project: &Project,
    id: &str,
    options: &ProduceOptions,
    provider: &dyn ModelProvider,
    engine: &Ffmpeg,
) -> Result<Value> {
    project.ensure_valid()?;
    let scene = project.scene(id)?;
    if scene.document.metadata.target_duration_seconds.is_none() {
        return Err(Error::new(
            4,
            "TARGET_DURATION_REQUIRED",
            "Declare a target scene duration before autonomous shot planning",
        ));
    }
    if !engine.available() {
        return Err(Error::new(
            4,
            "FFMPEG_MISSING",
            "Install FFmpeg/ffprobe before starting production",
        ));
    }
    let meta = ShotMeta {
        id: format!("{id}-SH001"),
        scene_id: id.into(),
        order: 1,
        title: "Planning dependency envelope".into(),
        duration_seconds: 1.0,
        status: "proposed".into(),
        characters: scene.document.metadata.characters.clone(),
        vehicles: scene.document.metadata.vehicles.clone(),
        location: scene.document.metadata.location.clone(),
        spatial_view: None,
        wardrobe: scene.document.metadata.wardrobe.clone(),
        requires_dialogue: scene.document.metadata.requires_dialogue && !options.skip_dialogue,
        dialogue: vec![],
        reference_requirements: vec![],
        approved_take: None,
        extra: Default::default(),
    };
    let resolved = nimo_assets::resolve_shot(
        project,
        scene,
        &Document {
            metadata: meta,
            body: String::new(),
            path: scene.document.path.clone(),
        },
    )?;
    let blockers = resolved
        .blockers
        .iter()
        .filter(|b| b.code != "DIALOGUE_UNRESOLVED")
        .collect::<Vec<_>>();
    if !blockers.is_empty() {
        return Err(Error::new(
            4,
            "BLOCKED_PREFLIGHT",
            "Approve scene dependencies before autonomous paid planning/production",
        )
        .context(json!({"blockers":blockers,"paid_jobs":0})));
    }
    let preview = planner::plan(
        project,
        id,
        &planner::PlanOptions {
            model: options.planner_model.clone(),
            budget: options.budget,
            quote_only: true,
            ..Default::default()
        },
        provider,
    )
    .await?;
    Ok(
        json!({"scene_id":id,"cap_usd":options.budget,"planning":preview,"maximum_media_usd":"bounded by the remaining explicitly authorized cap","notice":"Authorize planning followed by compatible media generation under one total cap. After planning, dependencies and exact media quotes are rechecked. If the remainder is inadequate, production stops and reports planning costs.","provider":provider.name(),"data_egress":"Only this scene and its linked canon, approved references and voices; asynchronous video is not ZDR eligible","approved_references":resolved.references}),
    )
}
async fn plan_then_produce(
    project: &Project,
    id: &str,
    options: &ProduceOptions,
    provider: &dyn ModelProvider,
    stager: &dyn AssetStager,
    engine: &Ffmpeg,
) -> Result<Value> {
    let envelope = planning_envelope(project, id, options, provider, engine).await?;
    let cap = options
        .budget
        .filter(|cap| cap.0 > 0)
        .ok_or_else(|| Error::new(6, "BUDGET_REQUIRED", "An explicit positive cap is required"))?;
    if !options.approved {
        return Err(Error::new(
            6,
            "SPEND_APPROVAL_REQUIRED",
            "Authorize the planning and production envelope before inference",
        )
        .context(envelope));
    }
    let maximum: Usd = envelope["planning"]["maximum_usd"]
        .as_str()
        .ok_or_else(|| Error::new(10, "QUOTE_INVALID", "Planner quote is missing"))?
        .parse()?;
    if maximum >= cap {
        return Err(Error::new(
            6,
            "BUDGET_INSUFFICIENT",
            "The planner alone would exhaust the production cap",
        ));
    }
    let result = planner::plan(
        project,
        id,
        &planner::PlanOptions {
            model: options.planner_model.clone(),
            budget: Some(Usd(maximum.0.max(1))),
            approved: true,
            authorized_plan_hash: envelope["planning"]["plan_hash"]
                .as_str()
                .map(str::to_owned),
            ..Default::default()
        },
        provider,
    )
    .await?;
    let parent = result["run_id"]
        .as_str()
        .ok_or_else(|| Error::new(10, "RUN_MISSING", "Planner run ID missing"))?;
    let mut planning_run = load(project, parent)?;
    planning_run.consent["parent_run_id"] = json!(options.parent_run_id);
    planning_run.consent["production_envelope_cap_usd"] = json!(cap);
    persist(project, &planning_run)?;
    let spent = planning_run.ledger.committed()?;
    if spent >= cap {
        return Err(Error::new(
            6,
            "BUDGET_EXHAUSTED",
            "Planning exhausted the cap; no media submitted",
        )
        .context(result));
    }
    let mut next = Project::load(&project.root)?;
    nimo_core::config::apply_effective(&mut next)?;
    let mut child = options.clone();
    child.authorized_asset_hashes = Some(
        envelope["approved_references"]
            .as_array()
            .map(|refs| {
                refs.iter()
                    .filter_map(|r| r["asset"]["sha256"].as_str().map(str::to_owned))
                    .collect()
            })
            .unwrap_or_default(),
    );
    child.budget = Some(Usd(cap.0 - spent.0));
    child.authorized_plan_hash = None;
    child.parent_run_id = Some(parent.into());
    let mut output = Box::pin(produce(&next, id, &child, provider, stager, engine))
        .await
        .map_err(|mut e| {
            e.context["planning_run_id"] = json!(parent);
            e.context["planning_cost_or_reservation_usd"] = json!(spent);
            e
        })?;
    output["planning_run_id"] = json!(parent);
    output["original_envelope_cap_usd"] = json!(cap);
    Ok(output)
}

#[cfg(test)]
mod recorded_worker_tests;
