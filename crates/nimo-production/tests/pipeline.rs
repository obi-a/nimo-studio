use nimo_core::{
    Project,
    fs::{Lock, safe_join},
    money::Usd,
};
use nimo_media::{Ffmpeg, MediaEngine};
use nimo_production::{ProduceOptions, load, persist, produce, resume};
use nimo_provider::{
    mock::MockProvider,
    staging::{LocalStager, MockStager},
};
fn setup() -> Option<(tempfile::TempDir, Project, Ffmpeg, MockProvider)> {
    let engine = Ffmpeg::default();
    if !engine.available() {
        assert!(
            std::env::var_os("NIMO_REQUIRE_FFMPEG").is_none(),
            "FFmpeg required in CI"
        );
        return None;
    }
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("film");
    nimo_core::scaffold::create("Film", "demo", Some(&root), false, false).unwrap();
    let mut p = Project::load(&root).unwrap();
    p.config.defaults.width = 320;
    p.config.defaults.height = 180;
    p.scenes[0].document.metadata.location = None;
    for shot in &mut p.scenes[0].shots {
        shot.metadata.characters.clear();
        shot.metadata.vehicles.clear();
        shot.metadata.location = None;
    }
    let clip = dir.path().join("fixture.mp4");
    engine
        .synthetic(&clip, "TEST FIXTURE", 2.0, 320, 180, 24)
        .unwrap();
    let mut provider = MockProvider::new(std::fs::read(clip).unwrap());
    provider.models[0].resolutions.push("180p".into());
    Some((dir, p, engine, provider))
}
#[tokio::test]
async fn complete_mock_scene_and_resume_never_resubmit() {
    let Some((_dir, p, engine, provider)) = setup() else {
        return;
    };
    let options = ProduceOptions {
        budget: Some(Usd(1_000_000)),
        approved: true,
        ..Default::default()
    };
    let result = produce(&p, "SC001", &options, &provider, &MockStager, &engine)
        .await
        .unwrap();
    assert_eq!(result["state"], "completed");
    assert_eq!(result["fixture"], true);
    assert_eq!(provider.submissions.lock().unwrap().len(), 3);
    let id = result["run_id"].as_str().unwrap();
    let mut run = load(&p, id).unwrap();
    assert!(run.render.as_ref().unwrap().fixture);
    run.state = "interrupted".into();
    run.jobs[0].state = "pending".into();
    persist(&p, &run).unwrap();
    let resumed = resume(&p, id, &provider, &engine).await.unwrap();
    assert_eq!(resumed["state"], "completed");
    assert_eq!(provider.submissions.lock().unwrap().len(), 3);
    // Recover the first job, then encounter a second submission without an ID.
    run.jobs[1].state = "submission_intent".into();
    run.jobs[1].remote_id = None;
    run.ledger.operations[1].provider_reported_actual = None;
    run.ledger.operations[1].state = "unknown".into();
    run.state = "interrupted".into();
    persist(&p, &run).unwrap();
    let error = resume(&p, id, &provider, &engine).await.unwrap_err();
    assert_eq!(error.code, "SUBMISSION_UNCERTAIN");
    assert_eq!(error.context["shot_id"], run.jobs[1].shot_id);
    assert_eq!(error.context["state"], "submission_uncertain");
    let saved = load(&p, id).unwrap();
    assert_eq!(saved.state, "submission_uncertain");
    assert_eq!(saved.jobs[0].state, "completed");
    assert_eq!(saved.jobs[1].state, "submission_uncertain");
    assert_eq!(
        saved.ledger.committed().unwrap(),
        run.ledger.committed().unwrap()
    );
    assert_eq!(provider.submissions.lock().unwrap().len(), 3);
}
#[tokio::test]
async fn uncertain_submission_retains_diagnostics_and_reservation_without_resubmission() {
    let Some((_dir, p, engine, mut provider)) = setup() else {
        return;
    };
    let diagnostics = serde_json::json!({
        "http_status":520,
        "submission_uncertain":true,
        "reported_generation_id":"gen-fixture-error-123"
    });
    provider.video_submission_error = Some(
        nimo_core::Error::new(5, "PROVIDER_HTTP", "Private response withheld")
            .context(diagnostics.clone()),
    );
    let error = produce(
        &p,
        "SC001",
        &ProduceOptions {
            budget: Some(Usd(1_000_000)),
            approved: true,
            only_shot: Some("SC001-SH001".into()),
            ..Default::default()
        },
        &provider,
        &MockStager,
        &engine,
    )
    .await
    .unwrap_err();
    assert_eq!(error.context["provider_error"], diagnostics);
    let run = load(&p, error.context["run_id"].as_str().unwrap()).unwrap();
    assert_eq!(run.state, "submission_uncertain");
    assert_eq!(run.jobs.len(), 1);
    assert_eq!(run.jobs[0].state, "submission_uncertain");
    assert_eq!(run.jobs[0].error_context, diagnostics);
    assert!(run.jobs[0].remote_id.is_none());
    assert!(run.jobs[0].generation_id.is_none());
    assert_eq!(run.ledger.operations[0].state, "unknown");
    assert!(run.ledger.operations[0].provider_reported_actual.is_none());
    assert_eq!(
        run.ledger.committed().unwrap(),
        run.ledger.operations[0].reserved
    );
    assert_eq!(provider.submissions.lock().unwrap().len(), 1);
    assert_eq!(
        resume(&p, &run.run_id, &provider, &engine)
            .await
            .unwrap_err()
            .code,
        "SUBMISSION_UNCERTAIN"
    );
    assert_eq!(provider.submissions.lock().unwrap().len(), 1);

    let mut legacy = serde_json::to_value(&run.jobs[0]).unwrap();
    legacy.as_object_mut().unwrap().remove("error_context");
    let legacy: nimo_production::Job = serde_json::from_value(legacy).unwrap();
    assert!(legacy.error_context.is_null());
}

#[tokio::test]
async fn uncertain_middle_submission_drains_batch_continues_and_recovers_later_ids() {
    use std::sync::atomic::Ordering;
    let Some((_dir, p, engine, mut provider)) = setup() else {
        return;
    };
    let diagnostics = serde_json::json!({"http_status":520,"submission_uncertain":true});
    provider.video_submission_errors.insert(
        2,
        nimo_core::Error::new(5, "PROVIDER_HTTP", "HTTP 520").context(diagnostics.clone()),
    );
    let error = produce(
        &p,
        "SC001",
        &ProduceOptions {
            budget: Some(Usd(120_000)),
            approved: true,
            parallel: Some(2),
            max_attempts: Some(2),
            ..Default::default()
        },
        &provider,
        &MockStager,
        &engine,
    )
    .await
    .unwrap_err();
    assert_eq!(error.code, "SUBMISSION_UNCERTAIN");
    assert_eq!(error.context["provider_error"], diagnostics);
    assert_eq!(
        error.context["uncertain_shots"],
        serde_json::json!(["SC001-SH002"])
    );
    assert_eq!(
        error.context["completed_shots"],
        serde_json::json!(["SC001-SH001", "SC001-SH003"])
    );
    let mut run = load(&p, error.context["run_id"].as_str().unwrap()).unwrap();
    assert_eq!(run.state, "submission_uncertain");
    assert_eq!(run.jobs.len(), 3);
    assert!(run.jobs.iter().all(|j| j.attempt == 1));
    assert!(run.jobs[1].remote_id.is_none());
    assert_eq!(run.jobs[1].state, "submission_uncertain");
    assert_eq!(run.ledger.operations[1].state, "unknown");
    assert_eq!(run.ledger.committed().unwrap(), Usd(40_000));
    let review = run.render.as_ref().unwrap();
    assert!(review.partial && review.fixture);
    assert_eq!(review.timeline[1]["missing"], true);
    assert_eq!(provider.video_polls.load(Ordering::SeqCst), 2);
    // A pending job after the unresolved one must still be recoverable by ID.
    run.jobs[2].state = "pending".into();
    run.ledger.operations[2].provider_reported_actual = None;
    run.ledger.operations[2].state = "submitted".into();
    persist(&p, &run).unwrap();
    let error = resume(&p, &run.run_id, &provider, &engine)
        .await
        .unwrap_err();
    assert_eq!(error.context["shot_id"], "SC001-SH002");
    let recovered = load(&p, &run.run_id).unwrap();
    assert_eq!(recovered.jobs[2].state, "completed");
    assert_eq!(recovered.ledger.committed().unwrap(), Usd(40_000));
    assert_eq!(provider.video_polls.load(Ordering::SeqCst), 3);
    assert_eq!(provider.submissions.lock().unwrap().len(), 3);
}

#[tokio::test]
async fn sequential_ambiguities_keep_separate_reservations_and_never_retry() {
    let Some((_dir, p, engine, mut provider)) = setup() else {
        return;
    };
    for number in [1, 3] {
        provider.video_submission_errors.insert(
            number,
            nimo_core::Error::new(5, "SUBMISSION_UNCERTAIN", "Timeout"),
        );
    }
    let error = produce(
        &p,
        "SC001",
        &ProduceOptions {
            approved: true,
            budget: Some(Usd(60_000)),
            parallel: Some(1),
            max_attempts: Some(1),
            no_auto_render: true,
            ..Default::default()
        },
        &provider,
        &MockStager,
        &engine,
    )
    .await
    .unwrap_err();
    assert_eq!(
        error.context["uncertain_shots"],
        serde_json::json!(["SC001-SH001", "SC001-SH003"])
    );
    let run = load(&p, error.context["run_id"].as_str().unwrap()).unwrap();
    assert_eq!(run.ledger.committed().unwrap(), Usd(50_000));
    assert!(run.render.is_none());
    assert_eq!(run.jobs[1].state, "completed");
    assert_eq!(provider.submissions.lock().unwrap().len(), 3);
}

#[tokio::test]
async fn definitive_provider_rejection_still_stops_the_run() {
    let Some((_dir, p, engine, mut provider)) = setup() else {
        return;
    };
    provider.video_submission_error = Some(
        nimo_core::Error::new(5, "PROVIDER_HTTP", "Unauthorized")
            .context(serde_json::json!({"http_status":401,"submission_uncertain":false})),
    );
    let error = produce(
        &p,
        "SC001",
        &ProduceOptions {
            approved: true,
            budget: Some(Usd(1_000_000)),
            ..Default::default()
        },
        &provider,
        &MockStager,
        &engine,
    )
    .await
    .unwrap_err();
    assert_eq!(error.code, "PROVIDER_HTTP");
    let run = load(&p, error.context["run_id"].as_str().unwrap()).unwrap();
    assert_eq!(run.jobs[0].state, "failed");
    assert_eq!(provider.submissions.lock().unwrap().len(), 1);
}

#[tokio::test]
async fn ambiguous_qc_retry_ends_that_shot_only() {
    let Some((_dir, p, engine, mut provider)) = setup() else {
        return;
    };
    provider
        .video_responses
        .lock()
        .unwrap()
        .extend([vec![0], vec![1]]);
    provider.video_submission_errors.insert(
        4,
        nimo_core::Error::new(5, "SUBMISSION_UNCERTAIN", "Timeout"),
    );
    let error = produce(
        &p,
        "SC001",
        &ProduceOptions {
            approved: true,
            budget: Some(Usd(180_000)),
            max_attempts: Some(3),
            no_auto_render: true,
            ..Default::default()
        },
        &provider,
        &MockStager,
        &engine,
    )
    .await
    .unwrap_err();
    let run = load(&p, error.context["run_id"].as_str().unwrap()).unwrap();
    assert_eq!(run.jobs.len(), 5);
    assert_eq!(run.jobs[3].shot_id, "SC001-SH001");
    assert_eq!(run.jobs[3].state, "submission_uncertain");
    assert_eq!(run.jobs[4].shot_id, "SC001-SH002");
    assert_eq!(run.jobs[4].state, "completed");
    assert_eq!(provider.submissions.lock().unwrap().len(), 5);
}
#[tokio::test]
async fn dry_run_and_missing_consent_or_budget_never_submit() {
    let Some((_dir, p, engine, provider)) = setup() else {
        return;
    };
    let options = ProduceOptions {
        dry_run: true,
        budget: Some(Usd(1_000_000)),
        ..Default::default()
    };
    let result = produce(&p, "SC001", &options, &provider, &MockStager, &engine)
        .await
        .unwrap();
    assert_eq!(result["paid_jobs"], 0);
    assert!(!p.root.join(".nimo").exists());
    for options in [
        ProduceOptions {
            budget: Some(Usd(1_000_000)),
            ..Default::default()
        },
        ProduceOptions {
            budget: Some(Usd(1)),
            approved: true,
            ..Default::default()
        },
    ] {
        assert_eq!(
            produce(&p, "SC001", &options, &provider, &MockStager, &engine)
                .await
                .unwrap_err()
                .exit,
            6
        );
    }
    assert!(provider.submissions.lock().unwrap().is_empty());
    assert!(!p.root.join(".nimo").exists());
}
#[tokio::test]
async fn concurrent_resume_is_locked() {
    let Some((_dir, p, engine, provider)) = setup() else {
        return;
    };
    let options = ProduceOptions {
        budget: Some(Usd(1_000_000)),
        approved: true,
        ..Default::default()
    };
    let result = produce(&p, "SC001", &options, &provider, &MockStager, &engine)
        .await
        .unwrap();
    let id = result["run_id"].as_str().unwrap();
    let _lock = Lock::acquire(&safe_join(&p.root, format!(".nimo/state/locks/{id}.lock")).unwrap())
        .unwrap();
    assert_eq!(
        resume(&p, id, &provider, &engine).await.unwrap_err().code,
        "LOCKED"
    );
}

#[tokio::test]
async fn material_changes_after_consent_never_submit() {
    let Some((_dir, mut p, engine, provider)) = setup() else {
        return;
    };
    let mut options = ProduceOptions {
        budget: Some(Usd(1_000_000)),
        approved: true,
        ..Default::default()
    };
    let quote = nimo_production::quote(&p, "SC001", &options, &provider, &MockStager, &engine)
        .await
        .unwrap();
    assert!(quote.blockers.is_empty());
    options.authorized_plan_hash = Some(quote.plan_hash);
    p.scenes[0].shots[0]
        .body
        .push_str("Materially changed direction.");
    assert_eq!(
        produce(&p, "SC001", &options, &provider, &MockStager, &engine)
            .await
            .unwrap_err()
            .code,
        "AUTHORIZED_PLAN_CHANGED"
    );
    assert!(provider.submissions.lock().unwrap().is_empty());
    assert!(!p.root.join(".nimo").exists());
}

#[tokio::test]
async fn shot_prompts_exclude_other_scene_actions_and_unassigned_dialogue() {
    let Some((_dir, mut p, engine, provider)) = setup() else {
        return;
    };
    let unrelated = "OTHER SHOT: cut into another room, introduce a new person, and speak the unrelated scene line.";
    p.scenes[0].document.body.push_str(unrelated);
    p.scenes[0]
        .document
        .metadata
        .extra
        .insert("time_of_day".into(), serde_json::json!("dawn"));
    let quote = nimo_production::quote(
        &p,
        "SC001",
        &ProduceOptions {
            only_shot: Some("SC001-SH001".into()),
            ..Default::default()
        },
        &provider,
        &MockStager,
        &engine,
    )
    .await
    .unwrap();
    assert!(quote.blockers.is_empty());
    assert_eq!(quote.shots.len(), 1);
    let prompt = &quote.shots[0].prompt;
    assert!(prompt.contains("ONE continuous shot"));
    assert!(prompt.contains("On-camera characters: none"));
    assert!(prompt.contains("Time of day: dawn"));
    assert!(prompt.contains(&p.scenes[0].shots[0].body));
    assert!(!prompt.contains(unrelated));
    assert!(provider.submissions.lock().unwrap().is_empty());
}

#[tokio::test]
async fn explicit_native_audio_review_keeps_script_reference_and_spend_gates_without_custom_voices()
{
    use serde_json::json;
    let Some((_dir, mut p, engine, mut provider)) = setup() else {
        return;
    };
    let source = p
        .root
        .join("characters/ada/references/candidates/test-reference.png");
    for role in ["face-master", "wardrobe-flight"] {
        let asset = nimo_assets::import_with_provenance(
            &p,
            &source,
            "character",
            "ada",
            role,
            "original-fiction",
            false,
            Some(json!({"fixture":true,"source":"native-audio-review TEST FIXTURE"})),
        )
        .unwrap();
        nimo_assets::approve(&p, &asset.id, None, nimo_assets::Actor::Director, true).unwrap();
    }
    let voice = p.root.join("characters/ada/voice.yaml");
    let voice_before = std::fs::read(&voice).unwrap();
    let words = "We take the east channel.";
    p.scenes[0]
        .document
        .metadata
        .extra
        .insert("dialogue".into(), json!([{"speaker":"ada","text":words}]));
    let shot = &mut p.scenes[0].shots[0].metadata;
    shot.characters = vec!["ada".into()];
    shot.wardrobe.insert("ada".into(), "flight".into());
    shot.requires_dialogue = true;
    shot.dialogue = vec![nimo_core::Dialogue {
        speaker: "ada".into(),
        text: words.into(),
        offset_seconds: None,
    }];
    provider.models[0].generate_audio = true;
    provider.models[0].raw["generate_audio"] = json!(true);
    let options = ProduceOptions {
        budget: Some(Usd(1_000_000)),
        max_attempts: Some(1),
        ..Default::default()
    };
    let strict = nimo_production::quote(&p, "SC001", &options, &provider, &MockStager, &engine)
        .await
        .unwrap();
    assert!(
        strict
            .blockers
            .iter()
            .any(|b| b["code"] == "VOICE_UNAPPROVED")
    );
    let native = ProduceOptions {
        experimental_native_audio: true,
        ..options
    };
    let quote = nimo_production::quote(&p, "SC001", &native, &provider, &MockStager, &engine)
        .await
        .unwrap();
    assert!(quote.blockers.is_empty(), "{:?}", quote.blockers);
    assert!(
        quote
            .shots
            .iter()
            .all(|s| s.native_audio && s.voice_targets.is_empty() && s.audio.is_empty())
    );
    assert!(quote.shots[0].prompt.contains(words));
    assert!(quote.shots[1].prompt.contains("ambience only"));
    assert_eq!(
        produce(&p, "SC001", &native, &provider, &MockStager, &engine)
            .await
            .unwrap_err()
            .exit,
        6
    );
    assert!(provider.submissions.lock().unwrap().is_empty());
    assert_eq!(
        nimo_production::quote(
            &p,
            "SC001",
            &ProduceOptions {
                skip_dialogue: true,
                ..native.clone()
            },
            &provider,
            &MockStager,
            &engine
        )
        .await
        .unwrap_err()
        .code,
        "CONFLICTING_AUDIO_MODES"
    );
    let out = produce(
        &p,
        "SC001",
        &ProduceOptions {
            approved: true,
            ..native.clone()
        },
        &provider,
        &MockStager,
        &engine,
    )
    .await
    .unwrap();
    assert_eq!(out["state"], "completed");
    assert_eq!(out["fixture"], true);
    assert!(!out["render"]["partial"].as_bool().unwrap());
    assert!(
        provider
            .submissions
            .lock()
            .unwrap()
            .iter()
            .all(|request| request.generate_audio)
    );
    assert_eq!(std::fs::read(&voice).unwrap(), voice_before);
    for take in nimo_core::media::takes(&p, p.scene("SC001").unwrap()).unwrap() {
        assert_eq!(take.qc["checks"]["dialogue_wording"], "not_tested");
        assert_eq!(take.qc["checks"]["lip_sync"], "not_verified");
    }
    p.scenes[0].shots[0].metadata.dialogue[0].text = "Unapproved rewritten line.".into();
    let changed = nimo_production::quote(&p, "SC001", &native, &provider, &MockStager, &engine)
        .await
        .unwrap();
    assert!(!changed.blockers.is_empty());
    p.scenes[0].shots[0].metadata.dialogue[0].text = words.into();
    let candidate = nimo_assets::import_with_provenance(
        &p,
        &source,
        "character",
        "ada",
        "full-body",
        "original-fiction",
        false,
        Some(json!({"fixture":true})),
    )
    .unwrap();
    p.scenes[0].shots[0]
        .metadata
        .reference_requirements
        .push(nimo_core::ReferenceNeed {
            entity: "ada".into(),
            role: "full-body".into(),
            asset_id: Some(candidate.id),
        });
    let blocked = nimo_production::quote(&p, "SC001", &native, &provider, &MockStager, &engine)
        .await
        .unwrap();
    assert!(
        blocked
            .blockers
            .iter()
            .any(|b| b["code"] == "REFERENCE_UNAPPROVED")
    );
    assert_eq!(provider.submissions.lock().unwrap().len(), 3);
}

#[tokio::test]
async fn disabled_native_audio_is_muted_in_new_renders_and_experimental_audio_is_preserved() {
    use nimo_core::media;
    use serde_json::json;
    use std::process::Command;
    let Some((dir, p, engine, mut provider)) = setup() else {
        return;
    };
    let tone = dir.path().join("AUDIBLE-TEST-FIXTURE.mp4");
    let result = Command::new(&engine.ffmpeg)
        .args([
            "-v",
            "error",
            "-nostdin",
            "-protocol_whitelist",
            "file,pipe",
            "-i",
        ])
        .arg(dir.path().join("fixture.mp4"))
        .args([
            "-f",
            "lavfi",
            "-i",
            "sine=frequency=440:sample_rate=48000:duration=2",
            "-map",
            "0:v:0",
            "-map",
            "1:a:0",
            "-c:v",
            "copy",
            "-c:a",
            "aac",
            "-t",
            "2",
        ])
        .arg(&tone)
        .output()
        .unwrap();
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    fn peak(engine: &Ffmpeg, path: &std::path::Path) -> i32 {
        let result = Command::new(&engine.ffmpeg)
            .args([
                "-v",
                "error",
                "-nostdin",
                "-protocol_whitelist",
                "file,pipe",
                "-i",
            ])
            .arg(path)
            .args(["-map", "0:a:0", "-vn", "-f", "s16le", "-ac", "1", "pipe:1"])
            .output()
            .unwrap();
        assert!(result.status.success());
        result
            .stdout
            .as_chunks::<2>()
            .0
            .iter()
            .map(|bytes| i32::from(i16::from_le_bytes(*bytes)).abs())
            .max()
            .unwrap()
    }
    assert!(peak(&engine, &tone) > 1000);
    let original_hash = nimo_core::fs::hash(&tone).unwrap();
    provider.video = std::fs::read(&tone).unwrap();
    let out = produce(
        &p,
        "SC001",
        &ProduceOptions {
            budget: Some(Usd(1_000_000)),
            approved: true,
            ..Default::default()
        },
        &provider,
        &MockStager,
        &engine,
    )
    .await
    .unwrap();
    let muted = p.root.join(out["render"]["path"].as_str().unwrap());
    assert!(peak(&engine, &muted) <= 4);
    assert_eq!(nimo_core::fs::hash(&tone).unwrap(), original_hash);
    let scene = p.scene("SC001").unwrap();
    let mut take = media::takes(&p, scene)
        .unwrap()
        .into_iter()
        .find(|t| t.shot_id == "SC001-SH001")
        .unwrap();
    take.id = "experimental-audio-fixture".into();
    take.provenance["native_audio_experimental"] = json!(true);
    media::register(&p, scene, &take).unwrap();
    media::select(&p, &take.shot_id, &take.id, "provisional").unwrap();
    let kept = nimo_media::render(&engine, &p, "SC001", &Default::default()).unwrap();
    assert!(peak(&engine, &p.root.join(kept.path)) > 1000);
    assert!(muted.is_file());
}

#[tokio::test]
async fn frame_guided_requests_preserve_all_approved_reference_provenance() {
    let Some((_dir, mut p, engine, mut provider)) = setup() else {
        return;
    };
    let image = p
        .root
        .join("vehicles/skiff/references/candidates/test-reference.png");
    for role in ["vehicle-exterior", "first-frame"] {
        let asset = nimo_assets::import(
            &p,
            &image,
            "vehicle",
            "skiff",
            role,
            "original-fiction",
            false,
        )
        .unwrap();
        nimo_assets::approve(&p, &asset.id, None, nimo_assets::Actor::Director, true).unwrap();
    }
    p.scenes[0].shots[0].metadata.vehicles = vec!["skiff".into()];
    p.scenes[0].shots[0]
        .metadata
        .reference_requirements
        .push(nimo_core::ReferenceNeed {
            entity: "skiff".into(),
            role: "first-frame".into(),
            asset_id: None,
        });
    p.scenes[0].shots[0]
        .metadata
        .reference_requirements
        .push(nimo_core::ReferenceNeed {
            entity: "skiff".into(),
            role: "vehicle-exterior".into(),
            asset_id: None,
        });
    provider.models[0].frame_types = vec!["first_frame".into()];
    provider.models[0].raw["nimo_video_delivery"] =
        serde_json::json!({"contract":nimo_provider::video::INLINE_CONTRACT,"fixture":true});
    provider.models[0].raw["pricing_skus"] =
        serde_json::json!({"duration_seconds":"0.1","cents_per_image_input":"1"});
    let out = produce(
        &p,
        "SC001",
        &ProduceOptions {
            budget: Some(Usd(1_000_000)),
            approved: true,
            only_shot: Some("SC001-SH001".into()),
            ..Default::default()
        },
        &provider,
        &LocalStager,
        &engine,
    )
    .await
    .unwrap();
    assert_eq!(out["state"], "completed");
    assert_eq!(out["quote"]["shots"][0]["maximum_video"], "0.210000");
    let requests = provider.submissions.lock().unwrap();
    assert_eq!(requests.len(), 1);
    assert_eq!(requests[0].frame_images.len(), 1);
    assert!(requests[0].input_references.is_empty());
    assert!(
        requests[0].frame_images[0]["image_url"]["url"]
            .as_str()
            .unwrap()
            .starts_with("data:image/png;base64,")
    );
    let take_id = out["jobs"][0]["take_id"].as_str().unwrap();
    let take = nimo_core::media::take(&p, p.scene("SC001").unwrap(), take_id).unwrap();
    assert_eq!(take.provenance["references"].as_array().unwrap().len(), 2);
    assert!(take.fixture);
    assert!(!serde_json::to_string(&take).unwrap().contains("data:image"));
}

#[tokio::test]
async fn inline_reference_costs_privacy_and_recovery_keep_the_same_production_gates() {
    use nimo_core::fs::write_json;
    use serde_json::json;
    let Some((_dir, mut p, engine, mut provider)) = setup() else {
        return;
    };
    // Production-shaped input records exist only in this original fixture project.
    // Source provenance and every generated run/take remain explicitly synthetic.
    let image = p
        .root
        .join("vehicles/skiff/references/candidates/test-reference.png");
    for role in ["vehicle-exterior", "style-guide"] {
        let asset = nimo_assets::import_with_provenance(
            &p,
            &image,
            "vehicle",
            "skiff",
            role,
            "original-fiction",
            false,
            Some(json!({"fixture":true,"source":"offline TEST FIXTURE"})),
        )
        .unwrap();
        nimo_assets::approve(&p, &asset.id, None, nimo_assets::Actor::Director, true).unwrap();
        p.scenes[0].shots[0]
            .metadata
            .reference_requirements
            .push(nimo_core::ReferenceNeed {
                entity: "skiff".into(),
                role: role.into(),
                asset_id: Some(asset.id),
            });
    }
    provider.models[0].raw["nimo_video_delivery"] =
        json!({"contract":nimo_provider::video::INLINE_CONTRACT,"fixture":true});
    provider.models[0].raw["pricing_skus"] =
        json!({"duration_seconds":"0.1","cents_per_image_input":"1"});
    let options = ProduceOptions {
        budget: Some(Usd(210_000)),
        approved: true,
        max_attempts: Some(1),
        only_shot: Some("SC001-SH001".into()),
        ..Default::default()
    };
    let quote = nimo_production::quote(&p, "SC001", &options, &provider, &LocalStager, &engine)
        .await
        .unwrap();
    assert!(quote.blockers.is_empty(), "{:?}", quote.blockers);
    assert_eq!(quote.maximum_usd, Usd(210_000));
    assert_eq!(quote.shots[0].references.len(), 2);
    assert_eq!(
        quote.shots[0].transmitted_references.len(),
        1,
        "Identical bytes fill both roles without being transmitted or billed twice"
    );
    assert_eq!(
        produce(
            &p,
            "SC001",
            &ProduceOptions {
                budget: Some(Usd(209_999)),
                ..options.clone()
            },
            &provider,
            &LocalStager,
            &engine
        )
        .await
        .unwrap_err()
        .exit,
        6
    );
    assert_eq!(
        produce(
            &p,
            "SC001",
            &ProduceOptions {
                approved: false,
                ..options.clone()
            },
            &provider,
            &LocalStager,
            &engine
        )
        .await
        .unwrap_err()
        .exit,
        6
    );
    nimo_core::config::set(Some(&p), "project", "privacy.zdr", "true").unwrap();
    let blocked = nimo_production::quote(&p, "SC001", &options, &provider, &LocalStager, &engine)
        .await
        .unwrap();
    assert!(
        blocked
            .blockers
            .iter()
            .any(|b| b["code"] == "VIDEO_ZDR_UNAVAILABLE")
    );
    nimo_core::config::set(Some(&p), "project", "privacy.zdr", "false").unwrap();
    let capacity = provider.models[0].reference_limit;
    provider.models[0].reference_limit = None;
    let blocked = nimo_production::quote(&p, "SC001", &options, &provider, &LocalStager, &engine)
        .await
        .unwrap();
    assert!(!blocked.blockers.is_empty());
    assert!(provider.submissions.lock().unwrap().is_empty());
    provider.models[0].reference_limit = capacity;
    write_json(
        &p.root.join(".nimo/cache/models-video.json"),
        &json!({"models":provider.models}),
        false,
    )
    .unwrap();
    let before = std::fs::read(p.root.join(".nimo/cache/models-video.json")).unwrap();
    let dry = produce(
        &p,
        "SC001",
        &ProduceOptions {
            dry_run: true,
            ..options.clone()
        },
        &provider,
        &LocalStager,
        &engine,
    )
    .await
    .unwrap();
    assert_eq!(dry["ready"], true);
    assert_eq!(dry["paid_jobs"], 0);
    assert_eq!(
        std::fs::read(p.root.join(".nimo/cache/models-video.json")).unwrap(),
        before
    );
    let out = produce(&p, "SC001", &options, &provider, &LocalStager, &engine)
        .await
        .unwrap();
    assert_eq!(out["state"], "completed");
    assert_eq!(out["fixture"], true);
    {
        let submissions = provider.submissions.lock().unwrap();
        assert_eq!(submissions.len(), 1);
        assert!(submissions[0].frame_images.is_empty());
        assert_eq!(submissions[0].input_references.len(), 1);
        assert!(submissions[0].input_references.iter().all(|r| {
            r["image_url"]["url"]
                .as_str()
                .unwrap()
                .starts_with("data:image/png;base64,")
        }));
    }
    let run_id = out["run_id"].as_str().unwrap();
    let mut run = load(&p, run_id).unwrap();
    assert!(!serde_json::to_string(&run).unwrap().contains("data:image"));
    let takes = nimo_core::media::takes(&p, p.scene("SC001").unwrap()).unwrap();
    assert_eq!(takes.len(), 1);
    assert!(takes[0].fixture);
    assert!(
        !serde_json::to_string(&takes)
            .unwrap()
            .contains("data:image")
    );
    run.state = "interrupted".into();
    run.jobs[0].state = "pending".into();
    persist(&p, &run).unwrap();
    let resumed = resume(&p, run_id, &provider, &engine).await.unwrap();
    assert_eq!(resumed["jobs"][0]["state"], "completed");
    // The other scene shots were intentionally not purchased.
    assert_eq!(resumed["state"], "partial");
    assert_eq!(provider.submissions.lock().unwrap().len(), 1);
}

#[tokio::test]
async fn invalid_media_is_never_selected_and_retries_stay_bounded() {
    let Some((_dir, p, engine, mut provider)) = setup() else {
        return;
    };
    provider.video = b"#EXTM3U\nhttp://example.invalid/should-never-be-fetched\n".to_vec();
    let out = produce(
        &p,
        "SC001",
        &ProduceOptions {
            budget: Some(Usd(1_000_000)),
            approved: true,
            max_attempts: Some(2),
            no_auto_render: true,
            only_shot: Some("SC001-SH001".into()),
            ..Default::default()
        },
        &provider,
        &MockStager,
        &engine,
    )
    .await
    .unwrap();
    assert_eq!(out["state"], "partial");
    assert_eq!(provider.submissions.lock().unwrap().len(), 2);
    assert!(
        out["jobs"]
            .as_array()
            .unwrap()
            .iter()
            .all(|j| j["state"] == "qc_failed")
    );
    assert!(
        nimo_core::media::selections(&p, p.scene("SC001").unwrap())
            .unwrap()
            .selections
            .is_empty()
    );
}

#[tokio::test]
async fn unplanned_scene_uses_one_shared_cap_for_planning_and_video() {
    use nimo_provider::{ChatResponse, ModelCaps, ModelKind};
    use serde_json::json;
    let Some((_dir, mut p, engine, mut provider)) = setup() else {
        return;
    };
    nimo_core::scaffold::new_scene(&p, "Unplanned", Some("SC003"), false).unwrap();
    let file = p.root.join("scenes/SC003-unplanned/scene.md");
    let text = std::fs::read_to_string(&file).unwrap().replace(
        "target_duration_seconds: null",
        "target_duration_seconds: 2",
    );
    std::fs::write(file, text).unwrap();
    // Use on-disk defaults so a reload after planning preserves the selected resolution.
    nimo_core::config::set(Some(&p), "project", "defaults.width", "320").unwrap();
    nimo_core::config::set(Some(&p), "project", "defaults.height", "180").unwrap();
    p = Project::load(&p.root).unwrap();
    provider.models.push(ModelCaps::from_raw(json!({"id":"fixture/text","supported_parameters":["tools"],"pricing":{"prompt":"0.000001","completion":"0.000002"}}),ModelKind::Text).unwrap());
    provider.chat_responses.lock().unwrap().push_back(ChatResponse {id:"planner-1".into(),message:json!({"role":"assistant","content":json!({"shots":[{"title":"A light","duration_seconds":2,"direction":"Original wide view"}]}).to_string()}),usage:json!({"cost":"0.001"})});
    let out = produce(
        &p,
        "SC003",
        &ProduceOptions {
            budget: Some(Usd(1_000_000)),
            approved: true,
            ..Default::default()
        },
        &provider,
        &MockStager,
        &engine,
    )
    .await
    .unwrap();
    assert_eq!(out["state"], "completed");
    assert!(out["planning_run_id"].is_string());
    assert_eq!(provider.submissions.lock().unwrap().len(), 1);
    let reports = nimo_production::runs(&Project::load(&p.root).unwrap()).unwrap();
    assert_eq!(reports.len(), 2);
    let total = reports
        .iter()
        .map(|r| r.ledger.committed().unwrap().0)
        .sum::<u64>();
    assert!(total <= 1_000_000);
}

#[tokio::test]
async fn spatial_view_pins_older_master_without_waiving_preflight() {
    use nimo_production::{planner, quote};
    use serde_json::json;
    let Some((_dir, mut p, engine, provider)) = setup() else {
        return;
    };
    let root = p.root.join("locations/harbor");
    let old = nimo_assets::approve(
        &p,
        "harbor-test-v001",
        None,
        nimo_assets::Actor::Director,
        true,
    )
    .unwrap();
    let newer = nimo_assets::import(
        &p,
        &root.join("references/candidates/test-reference.png"),
        "location",
        "harbor",
        "location-master",
        "original-fiction",
        true,
    )
    .unwrap();
    nimo_assets::approve(&p, &newer.id, None, nimo_assets::Actor::Director, true).unwrap();
    let layout = json!({
        "schema":"nimo-spatial/0.1","location_id":"harbor","default_view":"pier",
        "anchors":{"pier":"Wooden dock","beacon":"Fixed on the seawall"},
        "placements":{"ada":"pier"},"constraints":["Beacon stays above the railing."],
        "views":{
            "pier":{"direction":"Locked on the pier","references":[{"entity":"harbor","role":"location-master","asset_id":old.id}]},
            "water":{"direction":"View from water"}
        }
    });
    let harbor = p
        .entities
        .iter()
        .position(|e| e.document.metadata.id == "harbor")
        .unwrap();
    p.entities[harbor].spatial = Some(serde_json::from_value(layout).unwrap());
    p.scenes[0].document.metadata.location = Some("harbor".into());
    p.scenes[0].shots[0]
        .metadata
        .reference_requirements
        .push(nimo_core::ReferenceNeed {
            entity: "harbor".into(),
            role: "location-master".into(),
            asset_id: None,
        });
    let opts = ProduceOptions {
        only_shot: Some("SC001-SH001".into()),
        ..Default::default()
    };
    let before = quote(&p, "SC001", &opts, &provider, &MockStager, &engine)
        .await
        .unwrap();
    assert!(
        before
            .blockers
            .iter()
            .any(|b| b["code"] == "FIXTURE_REFERENCE")
    );
    assert!(before.shots.is_empty());
    let shot = nimo_assets::resolve_shot(&p, &p.scenes[0], &p.scenes[0].shots[0]).unwrap();
    let layout = shot.spatial.unwrap();
    assert_eq!(layout.view_id, "pier");
    assert!(
        layout
            .direction()
            .contains("Beacon stays above the railing.")
    );
    assert!(!layout.direction().contains("Keep ada at pier"));
    assert_eq!(shot.references.len(), 1);
    assert_eq!(shot.references[0].asset.id, old.id);
    let draft = |key: &str| json!([{"title":"Pier","direction":"Hold","spatial_view":key,"duration_seconds":2}]);
    assert!(planner::validate_proposal(&p, "SC001", draft("missing")).is_err());
    let proposal = planner::validate_proposal(&p, "SC001", draft("water")).unwrap();
    assert_eq!(proposal[0].spatial_view.as_deref(), Some("water"));
    let inspection =
        nimo_production::spatial::inspect(&p, "SC001", Some("SC001-SH001"), true, &engine).unwrap();
    assert_eq!(inspection["shots"][0]["status"], "blocked");
    assert!(provider.submissions.lock().unwrap().is_empty());
    std::fs::write(
        nimo_assets::asset_path(&p, "harbor", &old).unwrap(),
        b"changed TEST FIXTURE",
    )
    .unwrap();
    let changed = quote(&p, "SC001", &opts, &provider, &MockStager, &engine)
        .await
        .unwrap();
    assert!(
        changed
            .blockers
            .iter()
            .any(|b| b["code"] == "REFERENCE_HASH_CHANGED")
    );
}
