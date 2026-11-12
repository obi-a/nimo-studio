use nimo_core::{
    Project,
    fs::{Lock, safe_join},
    money::Usd,
};
use nimo_media::{Ffmpeg, MediaEngine};
use nimo_production::{ProduceOptions, load, persist, produce, resume};
use nimo_provider::{mock::MockProvider, staging::MockStager};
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
    run.jobs[0].state = "submission_intent".into();
    run.jobs[0].remote_id = None;
    run.state = "interrupted".into();
    persist(&p, &run).unwrap();
    let error = resume(&p, id, &provider, &engine).await.unwrap_err();
    assert_eq!(error.code, "SUBMISSION_UNCERTAIN");
    assert_eq!(provider.submissions.lock().unwrap().len(), 3);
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
        &MockStager,
        &engine,
    )
    .await
    .unwrap();
    assert_eq!(out["state"], "completed");
    let requests = provider.submissions.lock().unwrap();
    assert_eq!(requests.len(), 1);
    assert_eq!(requests[0].frame_images.len(), 1);
    assert!(requests[0].input_references.is_empty());
    let take_id = out["jobs"][0]["take_id"].as_str().unwrap();
    let take = nimo_core::media::take(&p, p.scene("SC001").unwrap(), take_id).unwrap();
    assert_eq!(take.provenance["references"].as_array().unwrap().len(), 2);
    assert!(take.fixture);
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
