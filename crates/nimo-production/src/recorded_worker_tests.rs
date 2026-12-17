use super::*;
#[tokio::test]
async fn recorded_performance_worker_assembles_without_speech_requests() {
    let engine = Ffmpeg::default();
    if !engine.available() {
        assert!(std::env::var_os("NIMO_REQUIRE_FFMPEG").is_none());
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("film");
    nimo_core::scaffold::create(
        "Recorded worker TEST FIXTURE",
        "demo",
        Some(&root),
        false,
        false,
    )
    .unwrap();
    fs::write(
        root.join("locations/harbor/spatial.yaml"),
        r#"
schema: nimo-spatial/0.1
location_id: harbor
anchors: {chair: Fixed beside the table}
placements: {ada: chair}
default_view: side
views:
  side: {direction: Face the table from the window}
"#,
    )
    .unwrap();
    let mut project = Project::load(&root).unwrap();
    project.config.defaults.width = 320;
    project.config.defaults.height = 180;
    project.scenes[0].shots.truncate(1);
    project.scenes[0].shots[0].metadata.characters = vec!["ada".into()];
    project.scenes[0].shots[0].metadata.dialogue = vec![nimo_core::Dialogue {
        speaker: "ada".into(),
        text: "Exact TEST FIXTURE line.".into(),
        offset_seconds: Some(0.1),
    }];
    let shot_id = project.scenes[0].shots[0].metadata.id.clone();
    let wav = dir.path().join("fixture.wav");
    assert!(
        std::process::Command::new(&engine.ffmpeg)
            .args([
                "-v",
                "error",
                "-nostdin",
                "-f",
                "lavfi",
                "-i",
                "sine=frequency=440:duration=0.3",
                "-c:a",
                "pcm_s16le"
            ])
            .arg(&wav)
            .status()
            .unwrap()
            .success()
    );
    let voice = nimo_assets::voices::import(
        &project,
        "ada",
        nimo_assets::voices::ImportOptions {
            file: Some(&wav),
            model: None,
            provider: "recorded",
            voice_id: None,
            rights: "original-fiction",
            transcript: None,
            fixture: true,
        },
    )
    .unwrap();
    nimo_assets::voices::approve(
        &project,
        voice.extra["asset_id"].as_str().unwrap(),
        nimo_assets::Actor::Director,
        true,
    )
    .unwrap();
    let performance =
        nimo_assets::performances::import(&project, &shot_id, 1, &wav, "original-fiction", true)
            .unwrap();
    let performance = nimo_assets::performances::approve(
        &project,
        &performance.id,
        nimo_assets::Actor::Director,
        true,
    )
    .unwrap();
    let clip = dir.path().join("fixture.mp4");
    engine
        .synthetic(&clip, "TEST FIXTURE recorded worker", 2.0, 320, 180, 24)
        .unwrap();
    // Exercise the worker with a fixture-only plan. Public preflight continues
    // to reject fixture identities; no production approval gate is relaxed.
    let mut provider = nimo_provider::mock::MockProvider::new(fs::read(clip).unwrap());
    provider.models[0].resolutions.push("180p".into());
    let plan = PlannedShot {
        spatial: nimo_core::spatial::resolve(
            &project,
            &project.scenes[0],
            &project.scenes[0].shots[0].metadata,
        )
        .unwrap(),
        transmitted_references: vec![],
        editorial_duration: 2.0,
        input_mode: "none".into(),
        native_audio: false,
        voice_targets: vec![nimo_assets::voice(&project, "ada").unwrap()],
        shot_id: shot_id.clone(),
        model: provider.models[0].clone(),
        prompt: prompt(&project, &project.scenes[0], &project.scenes[0].shots[0]).unwrap(),
        duration: 2,
        resolution: "180p".into(),
        references: vec![],
        audio: vec![PlannedAudio {
            speaker: "ada".into(),
            request: SpeechRequest {
                model: "external-recording".into(),
                input: "Exact TEST FIXTURE line.".into(),
                voice: None,
                instructions: None,
                response_format: "source".into(),
                input_references: vec![],
                provider: json!({}),
            },
            maximum: Usd(0),
            offset_seconds: Some(0.1),
            performance: Some(performance.clone()),
        }],
        maximum_video: Usd(20_000),
    };
    let quote = Quote {
        schema: "nimo-production-quote/0.1".into(),
        scene_id: "SC001".into(),
        budget_usd: Some(Usd(1_000_000)),
        maximum_usd: Usd(20_000),
        max_attempts: 1,
        parallel: 1,
        shots: vec![plan],
        blockers: vec![],
        plan_hash: "fixture-worker-plan".into(),
        data_egress: vec![],
        dry_run: false,
    };
    let mut run = Run {
        schema: "nimo-run/0.1".into(),
        run_id: format!("run-{}", uuid::Uuid::new_v4()),
        project_id: project.config.id.clone(),
        scene_id: "SC001".into(),
        state: "approved".into(),
        created_at: chrono::Utc::now().to_rfc3339(),
        quote,
        ledger: Ledger::new(Usd(1_000_000)).unwrap(),
        jobs: vec![],
        consent: json!({"fixture":true}),
        warnings: vec![],
        render: None,
        fixture: true,
    };
    execute_run(
        &project,
        &mut run,
        &ProduceOptions::default(),
        &provider,
        &nimo_provider::staging::MockStager,
        &engine,
    )
    .await
    .unwrap();
    assert_eq!(run.state, "completed");
    assert_eq!(provider.submissions.lock().unwrap().len(), 1);
    assert!(run.jobs.iter().all(|job| job.kind == "video"));
    assert!(run.ledger.operations.iter().all(|op| op.kind != "speech"));
    let take = media::takes(&project, &project.scenes[0])
        .unwrap()
        .pop()
        .unwrap();
    assert_eq!(take.audio[0].sha256, performance.sha256);
    assert_eq!(take.audio[0].path, performance.path);
    assert_eq!(take.provenance["performances"][0]["id"], performance.id);
    assert!(
        provider.submissions.lock().unwrap()[0]
            .prompt
            .contains("Keep ada at chair")
    );
    assert_eq!(take.provenance["spatial"]["view_id"], "side");
    assert_eq!(take.qc["checks"]["spatial"], "manual_review");
    let render = run.render.unwrap();
    assert!(render.fixture);
    assert_eq!(
        render.human_reviews[0]["spatial"]["status"],
        "manual_review"
    );
}
