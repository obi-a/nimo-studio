use nimo_core::{Project, fs::write_json, money::Usd};
use nimo_production::references::{self, Options};
use nimo_provider::{ModelCaps, ModelKind, mock::MockProvider, staging::LocalStager};
use serde_json::json;

fn fixture() -> (tempfile::TempDir, Project, MockProvider, Options) {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("film");
    nimo_core::scaffold::create("Reference TEST FIXTURE", "demo", Some(&root), false, false)
        .unwrap();
    let project = Project::load(&root).unwrap();
    let mut provider = MockProvider::new(vec![]);
    provider.image_bytes = Some(include_bytes!("../../../templates/demo/reference.png").to_vec());
    provider.models.push(
        ModelCaps::from_raw(
            json!({"id":"fixture/image","max_input_references":4,"pricing":{"per_image":"0.005"}}),
            ModelKind::Image,
        )
        .unwrap(),
    );
    let options = Options {
        entity: "ada".into(),
        role: "wardrobe-flight".into(),
        prompt: "Original TEST FIXTURE flight wardrobe reference".into(),
        sources: vec!["ada-test-v001".into()],
        model: Some("fixture/image".into()),
        budget: Some(Usd(1_000_000)),
        approved: true,
        ..Default::default()
    };
    (dir, project, provider, options)
}

#[tokio::test]
async fn generated_references_are_candidates_with_sanitized_provenance_and_accounting() {
    let (_dir, project, provider, options) = fixture();
    assert_eq!(
        references::generate(&project, &options, &provider, &LocalStager)
            .await
            .unwrap_err()
            .code,
        "REFERENCE_UNAPPROVED"
    );
    assert!(provider.image_submissions.lock().unwrap().is_empty());
    nimo_assets::approve(
        &project,
        "ada-test-v001",
        None,
        nimo_assets::Actor::Director,
        true,
    )
    .unwrap();
    let result = references::generate(&project, &options, &provider, &LocalStager)
        .await
        .unwrap();
    assert_eq!(result["state"], "completed");
    assert_eq!(result["asset"]["status"], "candidate");
    assert_eq!(result["asset"]["fixture"], true);
    assert!(result["asset"]["approved_at"].is_null());
    assert_eq!(
        result["ledger"]["operations"][0]["provider_reported_actual"],
        "0.001000"
    );
    let asset = nimo_assets::find(&project, result["asset"]["id"].as_str().unwrap())
        .unwrap()
        .1;
    nimo_assets::verify(&project, "ada", &asset).unwrap();
    assert!(asset.extra["generation"]["inputs"][0]["sha256"].is_string());
    assert!(!result.to_string().contains("data:image"));
    let recovered = references::recover(&project, result["id"].as_str().unwrap()).unwrap();
    assert_eq!(recovered["asset"]["id"], result["asset"]["id"]);
    assert_eq!(
        nimo_assets::manifest(&project, "ada")
            .unwrap()
            .assets
            .iter()
            .filter(|a| a.role == "wardrobe-flight")
            .count(),
        1
    );
    assert_eq!(provider.image_submissions.lock().unwrap().len(), 1);
    let costs = nimo_production::costs(&project, None).unwrap();
    assert_eq!(costs["reported_actual_usd"], "0.000000");
    assert_eq!(costs["fixture_accounting_usd"], "0.001000");
    assert_eq!(costs["reference_runs"].as_array().unwrap().len(), 1);
    assert!(
        provider.image_submissions.lock().unwrap()[0].input_references[0]["image_url"]["url"]
            .as_str()
            .unwrap()
            .starts_with("data:image/png;base64,")
    );
}

#[tokio::test]
async fn reference_dry_runs_and_missing_consent_never_generate() {
    let (_dir, project, provider, mut options) = fixture();
    nimo_assets::approve(
        &project,
        "ada-test-v001",
        None,
        nimo_assets::Actor::Director,
        true,
    )
    .unwrap();
    write_json(&project.root.join(".nimo/cache/models-image.json"),&json!({"models":provider.models.iter().filter(|m|m.kind==ModelKind::Image).collect::<Vec<_>>()}),false).unwrap();
    options.dry_run = true;
    let result = references::generate(&project, &options, &provider, &LocalStager)
        .await
        .unwrap();
    assert_eq!(result["paid_jobs"], 0);
    assert!(!project.root.join("production/reference-runs").exists());
    options.dry_run = false;
    options.approved = false;
    assert_eq!(
        references::generate(&project, &options, &provider, &LocalStager)
            .await
            .unwrap_err()
            .code,
        "SPEND_APPROVAL_REQUIRED"
    );
    assert!(provider.image_submissions.lock().unwrap().is_empty());
    options.approved = true;
    options.authorized_plan_hash = Some("changed-consent-snapshot".into());
    assert_eq!(
        references::generate(&project, &options, &provider, &LocalStager)
            .await
            .unwrap_err()
            .code,
        "AUTHORIZED_PLAN_CHANGED"
    );
    assert!(provider.image_submissions.lock().unwrap().is_empty());
}

#[tokio::test]
async fn unknown_image_outcomes_keep_reservations_and_are_not_automatically_retried() {
    let (_dir, project, mut provider, options) = fixture();
    nimo_assets::approve(
        &project,
        "ada-test-v001",
        None,
        nimo_assets::Actor::Director,
        true,
    )
    .unwrap();
    provider.image_bytes = None;
    let error = references::generate(&project, &options, &provider, &LocalStager)
        .await
        .unwrap_err();
    assert_eq!(provider.image_submissions.lock().unwrap().len(), 1);
    let id = error.context["reference_run_id"].as_str().unwrap();
    let record: serde_json::Value = serde_json::from_slice(
        &std::fs::read(
            project
                .root
                .join(format!("production/reference-runs/{id}.json")),
        )
        .unwrap(),
    )
    .unwrap();
    assert_eq!(record["ledger"]["operations"][0]["state"], "unknown");
    assert_eq!(record["ledger"]["operations"][0]["reserved"], "0.005000");
    assert_eq!(record["fixture"], true);
    assert_eq!(
        references::recover(&project, id).unwrap_err().code,
        "REFERENCE_RESULT_UNAVAILABLE"
    );
    assert_eq!(provider.image_submissions.lock().unwrap().len(), 1);
}

#[tokio::test]
async fn shot_frame_generation_requires_visual_masters_and_records_direction() {
    let (_dir, mut project, provider, mut options) = fixture();
    options.shot = Some("SC001-SH001".into());
    options.role = "first-frame".into();
    assert_eq!(
        references::quote(&project, &options, &provider, &LocalStager)
            .await
            .unwrap_err()
            .code,
        "BLOCKED_FRAME_INPUTS"
    );
    // A deliberately empty wide shot needs no entity masters. Extra explicitly
    // requested source assets must still be separately approved.
    project.scenes[0].document.metadata.location = None;
    project.scenes[0].shots[0].metadata.characters.clear();
    project.scenes[0].shots[0].metadata.vehicles.clear();
    project.scenes[0].shots[0].metadata.location = None;
    assert_eq!(
        references::quote(&project, &options, &provider, &LocalStager)
            .await
            .unwrap_err()
            .code,
        "REFERENCE_UNAPPROVED"
    );
    nimo_assets::approve(
        &project,
        "ada-test-v001",
        None,
        nimo_assets::Actor::Director,
        true,
    )
    .unwrap();
    let result = references::generate(&project, &options, &provider, &LocalStager)
        .await
        .unwrap();
    assert_eq!(result["quote"]["shot"], "SC001-SH001");
    assert!(
        result["quote"]["prompt"]
            .as_str()
            .unwrap()
            .contains("Survey shot 1")
    );
    assert_eq!(result["asset"]["generation"]["shot_id"], "SC001-SH001");
    assert_eq!(result["asset"]["status"], "candidate");
}
