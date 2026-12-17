use nimo_core::{
    Project, ShotMeta,
    fs::{atomic_write, hash},
    media,
    money::Usd,
    project::document_bytes,
};
use nimo_media::{Ffmpeg, MediaEngine};
use nimo_production::{
    ProduceOptions, load, persist,
    planner::{self, PlanOptions},
    produce,
};
use nimo_provider::{ChatResponse, ModelCaps, ModelKind, mock::MockProvider, staging::MockStager};
use serde_json::json;
use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
    sync::atomic::Ordering,
};

fn fixture() -> Option<(tempfile::TempDir, Project, Ffmpeg, MockProvider)> {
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
    nimo_core::scaffold::create("Regression fixture", "empty", Some(&root), false, false).unwrap();
    let p = Project::load(&root).unwrap();
    nimo_core::config::set(Some(&p), "project", "defaults.width", "320").unwrap();
    nimo_core::config::set(Some(&p), "project", "defaults.height", "180").unwrap();
    nimo_core::scaffold::new_scene(&p, "Regression scene", Some("SC001"), false).unwrap();
    let p = Project::load(&root).unwrap();
    for order in 1..=2 {
        let shot: ShotMeta = serde_json::from_value(json!({"id":format!("SC001-SH{order:03}"),"scene_id":"SC001","order":order,"title":format!("Fixture shot {order}"),"duration_seconds":2,"status":"planned","fixture":true})).unwrap();
        atomic_write(
            &root
                .join(&p.scene("SC001").unwrap().directory)
                .join(format!("shots/SH{order:03}.md")),
            &document_bytes(&shot, "Original TEST FIXTURE direction.\n").unwrap(),
            false,
        )
        .unwrap();
    }
    let p = Project::load(&root).unwrap();
    p.ensure_valid().unwrap();
    let clip = dir.path().join("fixture.mp4");
    engine
        .synthetic(&clip, "REGRESSION TEST FIXTURE", 2.0, 320, 180, 24)
        .unwrap();
    let mut provider = MockProvider::new(fs::read(clip).unwrap());
    provider.models[0].resolutions.push("180p".into());
    Some((dir, p, engine, provider))
}

fn paid_options() -> ProduceOptions {
    ProduceOptions {
        budget: Some(Usd(1_000_000)),
        approved: true,
        max_attempts: Some(2),
        ..Default::default()
    }
}

#[tokio::test]
async fn mounted_local_media_is_used_for_generation_and_rendering_without_s3() {
    let Some((_dir, p, engine, provider)) = fixture() else {
        return;
    };
    let mounted = tempfile::tempdir().unwrap();
    let mounted_root = mounted.path().canonicalize().unwrap();
    nimo_core::config::set(
        Some(&p),
        "project",
        "storage.media_root",
        mounted.path().to_str().unwrap(),
    )
    .unwrap();
    let result = produce(
        &p,
        "SC001",
        &paid_options(),
        &provider,
        &MockStager,
        &engine,
    )
    .await
    .unwrap();
    assert_eq!(result["state"], "completed");
    let takes = media::takes(&p, p.scene("SC001").unwrap()).unwrap();
    assert_eq!(takes.len(), 2);
    for take in takes {
        assert!(take.fixture);
        assert!(take.path.starts_with("media"));
        let actual = nimo_core::storage::resolve(&p, &take.path).unwrap();
        assert!(actual.starts_with(&mounted_root));
        assert!(actual.is_file());
        assert!(!p.root.join(&take.path).exists());
    }
    assert!(
        p.root
            .join(result["render"]["path"].as_str().unwrap())
            .is_file()
    );
}

#[tokio::test]
async fn explicit_provider_duration_is_costed_and_trimmed_to_the_source_timeline() {
    let Some((_dir, p, engine, provider)) = fixture() else {
        return;
    };
    for shot in &p.scene("SC001").unwrap().shots {
        let mut metadata = shot.metadata.clone();
        metadata.duration_seconds = 1.0;
        atomic_write(
            &p.root.join(&shot.path),
            &document_bytes(&metadata, &shot.body).unwrap(),
            true,
        )
        .unwrap();
    }
    let p = Project::load(&p.root).unwrap();
    let result = produce(
        &p,
        "SC001",
        &ProduceOptions {
            generation_duration: Some(2),
            ..paid_options()
        },
        &provider,
        &MockStager,
        &engine,
    )
    .await
    .unwrap();
    assert_eq!(result["state"], "completed");
    assert!((result["render"]["duration_seconds"].as_f64().unwrap() - 2.0).abs() < 0.1);
    for request in provider.submissions.lock().unwrap().iter() {
        assert_eq!(request.duration, 2);
    }
    for shot in &p.scene("SC001").unwrap().shots {
        assert_eq!(shot.metadata.duration_seconds, 1.0);
    }
    let before = provider.submissions.lock().unwrap().len();
    let rejected = nimo_production::quote(
        &p,
        "SC001",
        &ProduceOptions {
            generation_duration: Some(2),
            experimental_native_audio: true,
            ..paid_options()
        },
        &provider,
        &MockStager,
        &engine,
    )
    .await
    .unwrap();
    assert!(
        rejected
            .blockers
            .iter()
            .any(|b| b["code"] == "NATIVE_AUDIO_TRIM_UNVERIFIED")
    );
    assert_eq!(provider.submissions.lock().unwrap().len(), before);
}

fn snapshot(root: &Path) -> BTreeMap<PathBuf, Option<String>> {
    fn visit(root: &Path, current: &Path, entries: &mut BTreeMap<PathBuf, Option<String>>) {
        for entry in fs::read_dir(current).unwrap() {
            let path = entry.unwrap().path();
            let relative = path.strip_prefix(root).unwrap().to_path_buf();
            if path.is_dir() {
                entries.insert(relative, None);
                visit(root, &path, entries);
            } else {
                entries.insert(relative, Some(hash(&path).unwrap()));
            }
        }
    }
    let mut entries = BTreeMap::new();
    visit(root, root, &mut entries);
    entries
}

#[tokio::test]
async fn replanning_preserves_shots_with_director_approved_selections() {
    for approve_all in [false, true] {
        let Some((_dir, p, engine, mut provider)) = fixture() else {
            return;
        };
        produce(
            &p,
            "SC001",
            &paid_options(),
            &provider,
            &MockStager,
            &engine,
        )
        .await
        .unwrap();
        let scene = p.scene("SC001").unwrap();
        let provisional = media::selections(&p, scene).unwrap();
        for shot in scene.shots.iter().take(if approve_all { 2 } else { 1 }) {
            media::select(
                &p,
                &shot.metadata.id,
                &provisional.selections[&shot.metadata.id].take_id,
                "approved",
            )
            .unwrap();
        }
        assert!(scene.shots[0].metadata.approved_take.is_none());
        let before = snapshot(&p.root);
        provider.models.push(ModelCaps::from_raw(json!({"id":"fixture/planner","supported_parameters":["tools"],"pricing":{"prompt":"0.000001","completion":"0.000002"}}),ModelKind::Text).unwrap());
        provider.chat_responses.lock().unwrap().push_back(ChatResponse {id:"fixture-plan".into(),message:json!({"content":json!({"shots":[{"title":"Changed pinned shot","duration_seconds":4,"direction":"Changed TEST FIXTURE direction."},{"title":"Changed other shot","duration_seconds":4,"direction":"Changed TEST FIXTURE direction."}]}).to_string()}),usage:json!({"cost":"0.001"})});
        let out = planner::plan(
            &p,
            "SC001",
            &PlanOptions {
                budget: Some(Usd(1_000_000)),
                approved: true,
                replace_draft: true,
                ..Default::default()
            },
            &provider,
        )
        .await
        .unwrap();
        let after = snapshot(&p.root);
        for (path, bytes) in &before {
            let protected = path.starts_with(scene.directory.join("generations"))
                || path.starts_with(scene.directory.join("compiled"))
                || path.starts_with(scene.directory.join("production/takes"))
                || path.starts_with(scene.directory.join("production/selections"))
                || path == &scene.directory.join("production/selected-takes.yaml")
                || scene
                    .shots
                    .iter()
                    .take(if approve_all { 2 } else { 1 })
                    .any(|s| s.path == *path);
            if protected {
                assert_eq!(
                    after.get(path),
                    Some(bytes),
                    "Protected artifact changed: {}",
                    path.display()
                );
            }
        }
        let updated = Project::load(&p.root).unwrap();
        let shots = &updated.scene("SC001").unwrap().shots;
        assert_eq!(shots[0].metadata.duration_seconds, 2.0);
        assert_eq!(
            shots[1].metadata.duration_seconds,
            if approve_all { 2.0 } else { 4.0 }
        );
        assert_eq!(out["active_shots_updated"], !approve_all);
        assert_eq!(out["proposed_files"].as_array().unwrap().len(), 2);
        let proposed = nimo_core::project::read_document::<ShotMeta>(
            &p.root,
            Path::new(out["proposed_files"][0].as_str().unwrap()),
        )
        .unwrap();
        assert_eq!(proposed.metadata.duration_seconds, 4.0);
    }
}

#[tokio::test]
async fn dry_run_resume_never_polls_or_changes_run_state_or_media() {
    let Some((_dir, p, engine, provider)) = fixture() else {
        return;
    };
    let out = produce(
        &p,
        "SC001",
        &paid_options(),
        &provider,
        &MockStager,
        &engine,
    )
    .await
    .unwrap();
    let run_id = out["run_id"].as_str().unwrap();
    let mut saved = load(&p, run_id).unwrap();
    saved.state = "interrupted".into();
    saved.jobs[0].state = "pending".into();
    persist(&p, &saved).unwrap();
    let before = snapshot(&p.root);
    let polls = provider.video_polls.load(Ordering::SeqCst);
    let submits = provider.submissions.lock().unwrap().len();
    let error = produce(
        &p,
        "SC001",
        &ProduceOptions {
            dry_run: true,
            resume: Some(run_id.into()),
            ..Default::default()
        },
        &provider,
        &MockStager,
        &engine,
    )
    .await
    .unwrap_err();
    assert_eq!(error.exit, 2);
    assert_eq!(error.code, "CONFLICTING_OPTIONS");
    assert_eq!(provider.video_polls.load(Ordering::SeqCst), polls);
    assert_eq!(provider.submissions.lock().unwrap().len(), submits);
    assert_eq!(snapshot(&p.root), before);
}

#[tokio::test]
async fn successful_qc_retry_completes_with_or_without_rendering() {
    for no_auto_render in [false, true] {
        let Some((_dir, p, engine, provider)) = fixture() else {
            return;
        };
        provider
            .video_responses
            .lock()
            .unwrap()
            .push_back(b"Corrupt TEST FIXTURE media".to_vec());
        let out = produce(
            &p,
            "SC001",
            &ProduceOptions {
                no_auto_render,
                ..paid_options()
            },
            &provider,
            &MockStager,
            &engine,
        )
        .await
        .unwrap();
        assert_eq!(out["jobs"][0]["state"], "qc_failed");
        assert_eq!(out["jobs"][2]["state"], "completed");
        assert_eq!(out["jobs"][2]["attempt"], 2);
        assert_eq!(out["jobs"][0]["shot_id"], out["jobs"][2]["shot_id"]);
        assert_eq!(out["state"], "completed");
        assert_eq!(out["fixture"], true);
        assert_eq!(provider.submissions.lock().unwrap().len(), 3);
        assert_eq!(out["ledger"]["operations"].as_array().unwrap().len(), 3);
        let selected = media::selections(&p, p.scene("SC001").unwrap()).unwrap();
        assert_eq!(
            selected.selections["SC001-SH001"].take_id,
            out["jobs"][2]["take_id"].as_str().unwrap()
        );
        assert_eq!(selected.selections.len(), 2);
        if !no_auto_render {
            assert_eq!(out["render"]["partial"], false);
            let path = p.root.join(out["render"]["path"].as_str().unwrap());
            engine.probe(&path).unwrap();
            engine.decode(&path).unwrap();
        } else {
            assert!(out["render"].is_null());
        }
    }
}
