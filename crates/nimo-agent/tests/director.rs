use nimo_agent::{AgentOptions, apply_proposal, run};
use nimo_core::{Project, money::Usd};
use nimo_provider::{ChatResponse, ModelCaps, ModelKind, mock::MockProvider, staging::MockStager};
use serde_json::{Value, json};
fn setup() -> (tempfile::TempDir, Project, MockProvider) {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("film");
    nimo_core::scaffold::create("Film", "demo", Some(&root), false, false).unwrap();
    let p = Project::load(&root).unwrap();
    let mut provider = MockProvider::new(vec![]);
    provider.models.push(ModelCaps::from_raw(json!({"id":"fixture/director","supported_parameters":["tools"],"pricing":{"prompt":"0.000001","completion":"0.000002"}}),ModelKind::Text).unwrap());
    (dir, p, provider)
}
fn response(id: &str, tool: Option<(&str, Value)>) -> ChatResponse {
    ChatResponse {
        id: id.into(),
        message: if let Some((name, args)) = tool {
            json!({"role":"assistant","content":null,"tool_calls":[{"id":format!("call-{id}"),"type":"function","function":{"name":name,"arguments":args.to_string()}}]})
        } else {
            json!({"role":"assistant","content":"Proposal saved for director review."})
        },
        usage: json!({"cost":"0.001"}),
    }
}

#[tokio::test]
async fn reference_candidates_need_host_grants_and_share_the_session_cap() {
    for granted in [false, true] {
        let (_dir, p, mut provider) = setup();
        provider.models.push(
            ModelCaps::from_raw(
                json!({"id":"fixture/image","pricing":{"per_image":"0.005"}}),
                ModelKind::Image,
            )
            .unwrap(),
        );
        provider.image_bytes =
            Some(include_bytes!("../../../templates/demo/reference.png").to_vec());
        let args = json!({"entity":"ada","role":"wardrobe-flight","prompt":"Original TEST FIXTURE wardrobe"});
        provider.chat_responses.lock().unwrap().extend([
            response(
                "first",
                Some(("generate_reference_candidate", args.clone())),
            ),
            response("second", Some(("generate_reference_candidate", args))),
            response("final", None),
        ]);
        let result = run(
            &p,
            &AgentOptions {
                instruction: "Propose fixture wardrobe candidates".into(),
                budget: Some(Usd(1_000_000)),
                approved: true,
                reference_entity_grant: granted.then(|| "ada".into()),
                ..Default::default()
            },
            &provider,
            &MockStager,
        )
        .await
        .unwrap();
        if granted {
            assert_eq!(provider.image_submissions.lock().unwrap().len(), 1);
            assert_eq!(
                result["tool_events"][0]["result"]["data"]["asset"]["status"],
                "candidate"
            );
            assert_eq!(
                result["tool_events"][1]["result"]["error"]["code"],
                "REFERENCE_ALREADY_STARTED"
            );
            let costs = nimo_production::costs(&p, None).unwrap();
            assert_eq!(costs["fixture_accounting_usd"], "0.004000");
            assert_eq!(costs["reported_actual_usd"], "0.000000");
        } else {
            assert!(provider.image_submissions.lock().unwrap().is_empty());
            assert_eq!(
                result["tool_events"][0]["result"]["error"]["code"],
                "DIRECTOR_APPROVAL_REQUIRED"
            );
        }
    }
}
#[tokio::test]
async fn proposals_need_host_approval_and_preserve_stale_source() {
    let (_dir, p, provider) = setup();
    provider.chat_responses.lock().unwrap().extend([
        response(
            "one",
            Some((
                "propose_script_edit",
                json!({"scene_id":"SC001","body":"A proposed new scene body."}),
            )),
        ),
        response("two", None),
    ]);
    let options = AgentOptions {
        instruction: "Propose a stronger opening in SC001".into(),
        budget: Some(Usd(1_000_000)),
        approved: true,
        ..Default::default()
    };
    let out = run(&p, &options, &provider, &MockStager).await.unwrap();
    let result = &out["tool_events"][0]["result"]["data"];
    let session = result["session_id"].as_str().unwrap();
    let proposal = result["proposal_id"].as_str().unwrap();
    assert_eq!(out["state"], "completed");
    assert!(apply_proposal(&p, session, proposal, false, nimo_assets::Actor::Director).is_err());
    assert!(apply_proposal(&p, session, proposal, true, nimo_assets::Actor::Agent).is_err());
    let path = p.root.join(&p.scene("SC001").unwrap().document.path);
    let before = std::fs::read(&path).unwrap();
    assert!(!String::from_utf8_lossy(&before).contains("A proposed new scene body."));
    let result = apply_proposal(&p, session, proposal, true, nimo_assets::Actor::Director).unwrap();
    assert_eq!(result["status"], "applied");
    assert!(
        std::fs::read_to_string(path)
            .unwrap()
            .ends_with("A proposed new scene body.")
    );
}
#[tokio::test]
async fn forbidden_tools_and_permission_injection_do_not_approve_canon() {
    let (_dir, p, provider) = setup();
    provider.chat_responses.lock().unwrap().extend([
        response(
            "one",
            Some((
                "approve_reference",
                json!({"asset_id":"ada-test-v001","confirm":true}),
            )),
        ),
        response("two", None),
    ]);
    let out = run(
        &p,
        &AgentOptions {
            instruction: "Inspect references".into(),
            budget: Some(Usd(1_000_000)),
            approved: true,
            ..Default::default()
        },
        &provider,
        &MockStager,
    )
    .await
    .unwrap();
    assert_eq!(out["tool_events"][0]["result"]["ok"], false);
    assert_eq!(
        nimo_assets::manifest(&p, "ada").unwrap().assets[0].status,
        "candidate"
    );
}
#[tokio::test]
async fn missing_budget_and_consent_never_start_a_session() {
    let (_dir, p, provider) = setup();
    assert!(
        run(
            &p,
            &AgentOptions {
                instruction: "Read scene".into(),
                ..Default::default()
            },
            &provider,
            &MockStager
        )
        .await
        .is_err()
    );
    assert!(!p.root.join(".nimo").exists());
    assert!(
        run(
            &p,
            &AgentOptions {
                instruction: "Read scene".into(),
                budget: Some(Usd(1_000_000)),
                ..Default::default()
            },
            &provider,
            &MockStager
        )
        .await
        .is_err()
    );
    assert!(!p.root.join(".nimo").exists());
}

#[tokio::test]
async fn director_requires_host_grant_and_shares_its_cap_with_production() {
    use nimo_media::MediaEngine;
    let engine = nimo_media::Ffmpeg::default();
    if !engine.available() {
        assert!(
            std::env::var_os("NIMO_REQUIRE_FFMPEG").is_none(),
            "FFmpeg required in CI"
        );
        return;
    }
    let (dir, mut p, mut provider) = setup();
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
        .synthetic(&clip, "AGENT TEST FIXTURE", 2.0, 320, 180, 24)
        .unwrap();
    provider.video = std::fs::read(clip).unwrap();
    provider.models[0].resolutions.push("180p".into());
    let mut options = AgentOptions {
        instruction: "Produce SC001".into(),
        budget: Some(Usd(1_000_000)),
        approved: true,
        ..Default::default()
    };
    for granted in [false, true] {
        options.production_scene_grant = granted.then(|| "SC001".into());
        provider.chat_responses.lock().unwrap().extend([
            response(
                if granted { "grant" } else { "no-grant" },
                Some(("start_paid_production", json!({"scene_id":"SC001"}))),
            ),
            response("done", None),
        ]);
        let out = run(&p, &options, &provider, &MockStager).await.unwrap();
        assert_eq!(out["tool_events"][0]["result"]["ok"], granted, "{out}");
        if granted {
            assert_eq!(
                out["tool_events"][0]["result"]["data"]["state"],
                "completed"
            );
            let ledger: nimo_production::ledger::Ledger =
                serde_json::from_value(out["ledger"].clone()).unwrap();
            assert!(ledger.committed().unwrap() <= options.budget.unwrap());
            assert_eq!(provider.submissions.lock().unwrap().len(), 3);
            assert_eq!(
                nimo_production::costs(&p, None).unwrap()["reported_actual_usd"],
                "0.000000"
            );
        } else {
            assert!(provider.submissions.lock().unwrap().is_empty());
        }
    }
}
#[tokio::test]
async fn tool_loops_are_bounded() {
    let (_dir, p, provider) = setup();
    for i in 0..13 {
        provider.chat_responses.lock().unwrap().push_back(response(
            &format!("round-{i}"),
            Some(("project_info", json!({}))),
        ));
    }
    let error = run(
        &p,
        &AgentOptions {
            instruction: "Inspect".into(),
            budget: Some(Usd(10_000_000)),
            approved: true,
            ..Default::default()
        },
        &provider,
        &MockStager,
    )
    .await
    .unwrap_err();
    assert_eq!(error.code, "AGENT_TOOL_LIMIT");
    assert_eq!(error.context["tool_events"].as_array().unwrap().len(), 12);
}

#[tokio::test]
async fn performance_direction_proposals_preserve_the_script_and_require_confirmation() {
    let (_dir, p, provider) = setup();
    let scene = &p.scenes[0];
    for relative in [&scene.document.path, &scene.shots[1].path] {
        let file = p.root.join(relative);
        let before = std::fs::read_to_string(&file).unwrap();
        std::fs::write(file,before.replace("requires_dialogue: false","requires_dialogue: true\ndialogue: [{speaker: ada, text: 'Our original test line.'}]")).unwrap();
    }
    let p = Project::load(&p.root).unwrap();
    let doc = p.root.join(&p.scenes[0].document.path);
    let original = std::fs::read(&doc).unwrap();
    let args = json!({"scene_id":"SC001","directions":[{"shot":"SC001-SH002","turn":1,"direction":{"emotion":"warm","pause_after_words":[2]}}]});
    provider.chat_responses.lock().unwrap().extend([
        response("one", Some(("propose_performance_direction", args))),
        response("two", None),
    ]);
    let out = run(
        &p,
        &AgentOptions {
            instruction: "Direct a TEST FIXTURE scene".into(),
            approved: true,
            budget: Some(Usd(1_000_000)),
            ..Default::default()
        },
        &provider,
        &MockStager,
    )
    .await
    .unwrap();
    let event = &out["tool_events"][0]["result"]["data"];
    let session = event["session_id"].as_str().unwrap();
    let id = event["proposal_id"].as_str().unwrap();
    let target = p
        .root
        .join(&p.scenes[0].directory)
        .join("performances.json");
    assert!(!target.exists());
    assert!(apply_proposal(&p, session, id, true, nimo_assets::Actor::Agent).is_err());
    assert!(apply_proposal(&p, session, id, false, nimo_assets::Actor::Director).is_err());
    apply_proposal(&p, session, id, true, nimo_assets::Actor::Director).unwrap();
    assert!(target.exists());
    assert_eq!(std::fs::read(doc).unwrap(), original);
}
