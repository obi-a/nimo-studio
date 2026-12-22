//! Only loopback, dummy credentials and explicitly marked fixture audio.
use base64::{Engine, engine::general_purpose::STANDARD};
use serde_json::{Value, json};
use std::{fs, path::Path, process::Command};
use wiremock::{
    Mock, MockServer, ResponseTemplate,
    matchers::{body_partial_json, header, method, path, query_param},
};

const PROMPT: &str = "An original fictional performer with a soft, warm delivery";
const CAST: &[&str] = &[
    "voice",
    "generate",
    "ada",
    "--prompt",
    PROMPT,
    "--budget-usd",
    "1",
    "--approve-spend",
];
fn execute(p: &Path, server: &MockServer, args: &[&str], ok: bool) -> Value {
    let result=Command::new(env!("CARGO_BIN_EXE_nimo"))
        .current_dir(p).args(args).arg("--json")
        .env("OPENROUTER_API_KEY","test-key").env("OPENROUTER_BASE_URL",format!("{}/router/",server.uri()))
        .env("NIMO_CONFIG_HOME",p.join(".config"))
        .env("NIMO_ALLOW_MOCK_PROVIDER","1")
        .env("ELEVENLABS_BASE_URL",server.uri())
        .env("ELEVENLABS_API_KEY","test-key")
        .env("NIMO_ELEVENLABS_PRICING",json!({"tier":"starter","source":"TEST FIXTURE only","valid_until":"2099-01-01T00:00:00Z","design_usd_per_character":"0.0001","speech_usd_per_character":"0.0001"}).to_string())
        .output().unwrap();
    assert_eq!(
        result.status.success(),
        ok,
        "{args:?}: {} {}",
        String::from_utf8_lossy(&result.stdout),
        String::from_utf8_lossy(&result.stderr)
    );
    let v: Value = serde_json::from_slice(&result.stdout).unwrap();
    if ok {
        v["data"].clone()
    } else {
        v["errors"][0].clone()
    }
}
fn project(root: &Path) {
    nimo_core::scaffold::create("Casting TEST FIXTURE", "demo", Some(root), false, false).unwrap();
    let p = nimo_core::Project::load(root).unwrap();
    let scene = &p.scenes[0];
    for path in [&scene.document.path, &scene.shots[1].path] {
        let file = root.join(path);
        let text = fs::read_to_string(&file).unwrap();
        fs::write(
            file,
            text.replace(
                "requires_dialogue: false",
                "requires_dialogue: true\ndialogue:\n  - speaker: ada\n    text: I saw the light.",
            ),
        )
        .unwrap();
    }
    fs::write(root.join(&scene.directory).join("performances.json"),json!([{"shot":"SC001-SH002","turn":1,"direction":{"emotion":"thoughtful","speed":0.95,"offset_seconds":0.3,"target_seconds":1.0,"pause_after_words":[2]}}]).to_string()).unwrap();
}

async fn setup(p: &Path) -> MockServer {
    project(p);
    let server = MockServer::start().await;
    let ff = nimo_media::Ffmpeg::default();
    let file = p.join("tone.mp3");
    assert!(
        Command::new(ff.ffmpeg)
            .args([
                "-nostdin",
                "-v",
                "error",
                "-f",
                "lavfi",
                "-i",
                "sine=duration=0.5",
                "-metadata",
                "comment=TEST FIXTURE",
                "-c:a",
                "libmp3lame"
            ])
            .arg(&file)
            .status()
            .unwrap()
            .success()
    );
    let bytes = fs::read(file).unwrap();
    let audio = STANDARD.encode(&bytes);
    for (route, data) in [
        (
            "/user/subscription",
            json!({"tier":"starter","voice_slots_used":1,"voice_limit":10,"max_voice_add_edits":10,"voice_add_edit_counter":2}),
        ),
        (
            "/models",
            json!([{"model_id":"eleven_v4","can_do_text_to_speech":true,"languages":[{"language_id":"en"}],"maximum_text_length_per_request":10000}]),
        ),
        (
            "/voices/permanent",
            json!({"voice_id":"permanent","category":"generated"}),
        ),
    ] {
        Mock::given(method("GET"))
            .and(path(route))
            .and(header("xi-api-key", "test-key"))
            .respond_with(ResponseTemplate::new(200).set_body_json(data))
            .mount(&server)
            .await;
    }
    let samples=(1..=3).map(|id|json!({"generated_voice_id":format!("candidate{id}"),"audio_base_64":audio,"media_type":"audio/mpeg"})).collect::<Vec<_>>();
    Mock::given(method("POST")).and(path("/text-to-voice/design")).and(header("xi-api-key","test-key"))
        .and(body_partial_json(json!({"voice_description":PROMPT,"text":nimo_production::voices::PASSAGE,"model_id":"eleven_ttv_v4","auto_generate_text":false})))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({"previews":samples,"text":nimo_production::voices::PASSAGE})))
        .mount(&server).await;
    Mock::given(method("POST"))
        .and(path("/text-to-voice"))
        .and(body_partial_json(
            json!({"generated_voice_id":"candidate2","voice_description":PROMPT}),
        ))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({"voice_id":"permanent"})))
        .mount(&server)
        .await;
    Mock::given(method("POST"))
        .and(path("/text-to-voice"))
        .and(body_partial_json(
            json!({"generated_voice_id":"candidate1"}),
        ))
        .respond_with(ResponseTemplate::new(503).set_body_string("private test-key"))
        .mount(&server)
        .await;
    Mock::given(method("POST")).and(path("/text-to-speech/permanent")).and(query_param("output_format","mp3_44100_128"))
        .and(body_partial_json(json!({"text":"[thoughtful] I saw [short pause] the light.","voice_settings":{"speed":0.95},"model_id":"eleven_v4","language_code":"en"})))
        .respond_with(ResponseTemplate::new(200).insert_header("request-id","fixture-response").insert_header("character-cost","43").set_body_raw(bytes,"audio/mpeg")).mount(&server).await;
    server
}
fn available() -> bool {
    let ok = nimo_media::Ffmpeg::default().available();
    assert!(ok || std::env::var_os("NIMO_REQUIRE_FFMPEG").is_none());
    ok
}
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn headless_casting_to_reviewed_dialogue() {
    if !available() {
        return;
    }
    let tmp = tempfile::tempdir().unwrap();
    let p = tmp.path().join("film");
    let server = setup(&p).await;
    let run = |args: &[&str]| execute(&p, &server, args, true);
    let fail = |args: &[&str]| execute(&p, &server, args, false);
    let active = p.join("characters/ada/voice.yaml");
    let original = fs::read(&active).unwrap();
    let dry = run(&[&CAST[..5], &["--dry-run"]].concat());
    assert_eq!(dry["paid_jobs"], 0);
    assert!(!p.join("production/voice-runs").exists());
    assert_eq!(fail(&CAST[..7])["code"], "SPEND_APPROVAL_REQUIRED");
    assert_eq!(
        fail(&[&CAST[..5], &["--budget-usd", "0.000001", "--approve-spend"]].concat())["code"],
        "BUDGET_INSUFFICIENT"
    );
    assert!(server.received_requests().await.unwrap().is_empty());
    let casting = run(CAST);
    assert_eq!(casting["state"], "completed");
    assert_eq!(casting["fixture"], true);
    let id = casting["id"].as_str().unwrap();
    let pending = run(&["voice", "pending"]);
    assert_eq!(pending.as_array().unwrap().len(), 3);
    assert!(pending[0]["voice"].is_null());
    assert_eq!(pending[0]["fixture"], true);
    let audition = run(&["voice", "audition", "ada"]);
    assert_eq!(audition["timeline"][1]["asset_id"], "ada-voice-v002");
    assert!(p.join(audition["path"].as_str().unwrap()).is_file());
    assert_eq!(
        fail(&["voice", "approve", "ada-voice-v002"])["code"],
        "DIRECTOR_APPROVAL_REQUIRED"
    );
    assert_eq!(fs::read(&active).unwrap(), original);
    // Simulate interruption between the final registration and persisting its ID.
    let journal = p.join(format!("production/voice-runs/{id}.json"));
    let mut state: Value = serde_json::from_slice(&fs::read(&journal).unwrap()).unwrap();
    state["state"] = json!("received");
    state["steps"][0]["results"][2]["asset_id"] = Value::Null;
    fs::write(journal, serde_json::to_vec(&state).unwrap()).unwrap();
    assert_eq!(run(&["voice", "recover", id])["state"], "completed");
    assert_eq!(run(&["voice", "pending"]).as_array().unwrap().len(), 3);
    let approved = run(&["voice", "approve", "ada-voice-v002", "--confirm"]);
    assert_eq!(approved["voice"], "permanent");
    assert_eq!(
        run(&["voice", "approve", "ada-voice-v002", "--confirm"]),
        approved
    );
    let readings = run(&[
        "performance",
        "generate",
        "SC001",
        "--variants",
        "2",
        "--budget-usd",
        "1",
        "--approve-spend",
    ]);
    assert_eq!(readings["operations"].as_array().unwrap().len(), 2);
    assert_eq!(readings["operations"][0]["character_cost"], 43);
    let preview = run(&["performance", "preview", "SC001", "--variant", "1"]);
    assert_eq!(preview["starts"][0], 2.3);
    let wav = p.join(preview["path"].as_str().unwrap());
    let probe = nimo_media::Ffmpeg::default().inspect_audio(&wav).unwrap();
    assert_eq!(probe.duration_seconds, 6.0);
    assert_eq!(probe.sample_rate, 48000);
    let review = [
        "performance",
        "approve-scene",
        "SC001",
        "--preview",
        preview["preview_id"].as_str().unwrap(),
        "--confirm",
    ];
    assert_eq!(fail(&review[..5])["code"], "DIRECTOR_APPROVAL_REQUIRED");
    let saved = fs::read(&wav).unwrap();
    fs::write(&wav, b"tampered TEST FIXTURE").unwrap();
    assert_eq!(fail(&review)["code"], "AUTHORIZED_PLAN_CHANGED");
    fs::write(&wav, saved).unwrap();
    let scene_path = p.join("scenes/SC001-a-light-across-the-harbor");
    let directions = scene_path.join("performances.json");
    let before = fs::read(&directions).unwrap();
    fs::write(&directions, "[]").unwrap();
    assert_eq!(fail(&review)["code"], "AUTHORIZED_PLAN_CHANGED");
    assert!(
        !scene_path
            .join("production/performances/scene-approvals")
            .exists()
    );
    fs::write(directions, before).unwrap();
    let result = run(&review);
    assert_eq!(result["approved"][0], preview["readings"][0]["id"]);
    let listing = run(&["performance", "list", "SC001-SH002", "--pending"]);
    assert_eq!(listing.as_array().unwrap().len(), 1);
    let loaded = nimo_core::Project::load(&p).unwrap();
    let selected = nimo_assets::performances::approved_for_turn(&loaded, "SC001-SH002", 1)
        .unwrap()
        .unwrap();
    assert_eq!(selected.transcript, "I saw the light.");
    assert!(selected.fixture);
    assert_eq!(selected.generation.unwrap().variant, 1);
    let costs = run(&["costs", "show"]);
    assert_eq!(costs["voice_runs"].as_array().unwrap().len(), 2);
    assert_eq!(costs["reported_actual_usd"], "0.000000");
    assert_eq!(
        server
            .received_requests()
            .await
            .unwrap()
            .iter()
            .filter(|r| r.method == "POST")
            .count(),
        4
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn privacy_and_ambiguous_save_are_fail_closed() {
    if !available() {
        return;
    }
    let tmp = tempfile::tempdir().unwrap();
    let p = tmp.path().join("film");
    let server = setup(&p).await;
    let run = |args: &[&str]| execute(&p, &server, args, true);
    let fail = |args: &[&str]| execute(&p, &server, args, false);
    run(&["config", "set", "privacy.zdr", "true", "--scope", "project"]);
    assert_eq!(fail(CAST)["code"], "VOICE_PRIVACY_UNVERIFIED");
    assert!(server.received_requests().await.unwrap().is_empty());
    run(&[
        "config",
        "set",
        "privacy.zdr",
        "false",
        "--scope",
        "project",
    ]);
    run(CAST);
    let save = ["voice", "approve", "ada-voice-v001", "--confirm"];
    let err = fail(&save);
    assert_eq!(err["code"], "SUBMISSION_UNCERTAIN");
    assert!(!err.to_string().contains("test-key"));
    assert_eq!(fail(&save)["code"], "VOICE_SAVE_UNCERTAIN");
    assert_eq!(run(&["voice", "show", "ada"])["status"], "candidate");
    assert_eq!(
        server
            .received_requests()
            .await
            .unwrap()
            .iter()
            .filter(|r| r.url.path() == "/text-to-voice")
            .count(),
        1
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn agent_casting_needs_a_specific_grant_and_counts_child_cost_once() {
    if !available() {
        return;
    }
    let tmp = tempfile::tempdir().unwrap();
    let p = tmp.path().join("film");
    let server = setup(&p).await;
    Mock::given(method("GET")).and(path("/router/models")).respond_with(ResponseTemplate::new(200).set_body_json(json!({"data":[{"id":"fixture/director","supported_parameters":["tools"],"pricing":{"prompt":"0.000001","completion":"0.000002"}}]}))).mount(&server).await;
    let calls=["bo","ada","ada"].iter().enumerate().map(|(i,c)|json!({"id":format!("test-{i}"),"type":"function","function":{"name":"generate_voice_candidates","arguments":json!({"character":c,"prompt":PROMPT,"passage":nimo_production::voices::PASSAGE}).to_string()}})).collect::<Vec<_>>();
    for (i, msg) in [
        json!({"role":"assistant","tool_calls":calls}),
        json!({"role":"assistant","content":"Auditions ready for review."}),
    ]
    .into_iter()
    .enumerate()
    {
        Mock::given(method("POST")).and(path("/router/chat/completions")).respond_with(ResponseTemplate::new(200).set_body_json(json!({"id":format!("test-{i}"),"choices":[{"message":msg}],"usage":{"cost":"0.001"}}))).up_to_n_times(1).mount(&server).await;
    }
    let agent = execute(
        &p,
        &server,
        &[
            "agent",
            "Design an original TEST FIXTURE voice",
            "--allow-voice",
            "ada",
            "--budget-usd",
            "1",
            "--approve-spend",
        ],
        true,
    );
    let events = agent["tool_events"].as_array().unwrap();
    assert_eq!(
        events[0]["result"]["error"]["code"],
        "DIRECTOR_APPROVAL_REQUIRED"
    );
    assert_eq!(events[1]["result"]["data"]["state"], "completed", "{agent}");
    assert_eq!(
        events[2]["result"]["error"]["code"],
        "DIRECTOR_APPROVAL_REQUIRED"
    );
    let ledger: nimo_production::ledger::Ledger =
        serde_json::from_value(agent["ledger"].clone()).unwrap();
    let costs = execute(&p, &server, &["costs", "show"], true);
    assert_eq!(
        costs["fixture_accounting_usd"],
        ledger.committed().unwrap().to_string()
    );
    assert_eq!(costs["voice_runs"].as_array().unwrap().len(), 1);
    assert_eq!(
        execute(&p, &server, &["voice", "show", "ada"], true)["status"],
        "candidate"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn unexpected_character_usage_stops_the_batch_and_preserves_received_bytes() {
    if !available() {
        return;
    }
    let tmp = tempfile::tempdir().unwrap();
    let p = tmp.path().join("film");
    let server = setup(&p).await;
    execute(&p, &server, CAST, true);
    execute(
        &p,
        &server,
        &["voice", "approve", "ada-voice-v002", "--confirm"],
        true,
    );
    Mock::given(method("POST"))
        .and(path("/text-to-speech/permanent"))
        .respond_with(
            ResponseTemplate::new(200)
                .insert_header("character-cost", "200")
                .set_body_raw(fs::read(p.join("tone.mp3")).unwrap(), "audio/mpeg"),
        )
        .with_priority(1)
        .expect(1)
        .mount(&server)
        .await;
    let failure = execute(
        &p,
        &server,
        &[
            "performance",
            "generate",
            "SC001",
            "--budget-usd",
            "1",
            "--approve-spend",
        ],
        false,
    );
    assert_eq!(failure["code"], "VOICE_USAGE_OVERRUN");
    let id = failure["context"]["voice_run_id"].as_str().unwrap();
    let result = execute(&p, &server, &["voice", "recover", id], true);
    assert_eq!(result["state"], "usage_exceeds_bound");
    assert_eq!(result["ledger"]["overrun"], true);
    assert_eq!(result["operations"].as_array().unwrap().len(), 1);
    assert_eq!(
        result["operations"][0]["assets"].as_array().unwrap().len(),
        1
    );
}
