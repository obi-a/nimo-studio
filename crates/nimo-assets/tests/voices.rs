use nimo_assets::{
    Actor,
    voices::{self, ImportOptions},
};
use nimo_core::{Project, fs::hash};
use nimo_media::Ffmpeg;
use std::{fs, path::Path, process::Command};

fn recording(path: &Path) -> bool {
    let engine = Ffmpeg::default();
    if !engine.available() {
        assert!(std::env::var_os("NIMO_REQUIRE_FFMPEG").is_none());
        return false;
    }
    assert!(
        Command::new(&engine.ffmpeg)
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
            .arg(path)
            .status()
            .unwrap()
            .success()
    );
    true
}

#[test]
fn scripted_performances_require_review_and_bind_script_voice_and_bytes() {
    use nimo_assets::performances;
    let dir = tempfile::tempdir().unwrap();
    let source = dir.path().join("SCRIPTED-TEST-FIXTURE.wav");
    if !recording(&source) {
        return;
    }
    let root = dir.path().join("film");
    nimo_core::scaffold::create(
        "Performance TEST FIXTURE",
        "demo",
        Some(&root),
        false,
        false,
    )
    .unwrap();
    let mut project = Project::load(&root).unwrap();
    project.scenes[0].shots[0].metadata.dialogue = vec![nimo_core::Dialogue {
        speaker: "ada".into(),
        text: "Synthetic fixture tone represents an externally reviewed line.".into(),
        offset_seconds: Some(0.1),
    }];
    let shot = project.scenes[0].shots[0].metadata.id.clone();
    let voice = voices::import(
        &project,
        "ada",
        ImportOptions {
            file: Some(&source),
            model: None,
            provider: "recorded",
            voice_id: None,
            rights: "consented",
            transcript: None,
            fixture: true,
        },
    )
    .unwrap();
    voices::approve(
        &project,
        voice.extra["asset_id"].as_str().unwrap(),
        Actor::Director,
        true,
    )
    .unwrap();
    let candidate = performances::import(&project, &shot, 1, &source, "consented", true).unwrap();
    assert_eq!(candidate.status, "candidate");
    assert!(
        performances::approved_for_turn(&project, &shot, 1)
            .unwrap()
            .is_none()
    );
    assert_eq!(
        performances::approve(&project, &candidate.id, Actor::Agent, true)
            .unwrap_err()
            .code,
        "DIRECTOR_APPROVAL_REQUIRED"
    );
    assert_eq!(
        performances::approve(&project, &candidate.id, Actor::Director, false)
            .unwrap_err()
            .code,
        "DIRECTOR_APPROVAL_REQUIRED"
    );
    let approved = performances::approve(&project, &candidate.id, Actor::Director, true).unwrap();
    assert!(approved.fixture);
    assert!(
        performances::list(&project, Some(&shot), true)
            .unwrap()
            .is_empty()
    );
    assert_eq!(
        performances::approved_for_turn(&project, &shot, 1)
            .unwrap()
            .unwrap()
            .sha256,
        hash(&source).unwrap()
    );
    assert!(
        !nimo_assets::preflight(&project, "SC001")
            .unwrap()
            .blockers
            .iter()
            .any(|b| b.shot_id == shot && b.code == "VOICE_BACKEND_UNCONFIGURED")
    );
    project.scenes[0].shots[0].metadata.dialogue[0]
        .text
        .push('!');
    assert_eq!(
        performances::verify(&project, &approved).unwrap_err().code,
        "PERFORMANCE_CHANGED"
    );
    project.scenes[0].shots[0].metadata.dialogue[0].text.pop();
    let mut changed_voice = nimo_assets::voice(&project, "ada").unwrap();
    changed_voice.language = "fr-FR".into();
    fs::write(
        root.join("characters/ada/voice.yaml"),
        serde_saphyr::to_string(&changed_voice).unwrap(),
    )
    .unwrap();
    assert_eq!(
        performances::verify(&project, &approved).unwrap_err().code,
        "PERFORMANCE_CHANGED"
    );
    voices::approve(
        &project,
        voice.extra["asset_id"].as_str().unwrap(),
        Actor::Director,
        true,
    )
    .unwrap();
    fs::write(
        nimo_core::storage::resolve(&project, &approved.path).unwrap(),
        b"changed",
    )
    .unwrap();
    assert!(performances::verify(&project, &approved).is_err());
    assert!(source.is_file());
}

#[test]
fn approved_wav_performance_renders_locally_and_cannot_be_trimmed_or_reworded() {
    use nimo_core::media;
    use nimo_media::{MediaEngine, RenderOptions};
    let dir = tempfile::tempdir().unwrap();
    let source = dir.path().join("WAV-TEST-FIXTURE.wav");
    if !recording(&source) {
        return;
    }
    let root = dir.path().join("film");
    nimo_core::scaffold::create(
        "Recorded review TEST FIXTURE",
        "demo",
        Some(&root),
        false,
        false,
    )
    .unwrap();
    let mut p = Project::load(&root).unwrap();
    p.config.defaults.width = 320;
    p.config.defaults.height = 180;
    p.scenes[0].shots.truncate(1);
    p.scenes[0].shots[0].metadata.dialogue = vec![nimo_core::Dialogue {
        speaker: "ada".into(),
        text: "Fixture line.".into(),
        offset_seconds: Some(0.1),
    }];
    let engine = Ffmpeg::default();
    let video = root.join("fixture.mp4");
    engine
        .synthetic(&video, "TEST FIXTURE recorded audio", 2.0, 320, 180, 24)
        .unwrap();
    let mut take = media::Take {
        schema: "nimo-take/0.1".into(),
        id: "recorded-fixture".into(),
        shot_id: p.scenes[0].shots[0].metadata.id.clone(),
        path: "fixture.mp4".into(),
        sha256: hash(&video).unwrap(),
        fixture: true,
        source: "local-test-fixture".into(),
        created_at: "2026-01-01T00:00:00Z".into(),
        audio: vec![media::AudioTrack {
            path: "fixture.wav".into(),
            sha256: hash(&source).unwrap(),
            speaker: "ada".into(),
            transcript: "Fixture line.".into(),
            offset_seconds: 0.1,
            fixture: true,
        }],
        provenance: serde_json::json!({}),
        qc: serde_json::json!({}),
    };
    fs::copy(&source, root.join("fixture.wav")).unwrap();
    media::register(&p, &p.scenes[0], &take).unwrap();
    media::select(&p, &take.shot_id, &take.id, "provisional").unwrap();
    let result = nimo_media::render(&engine, &p, "SC001", &RenderOptions::default()).unwrap();
    assert!(!result.partial);
    assert!(result.fixture);
    assert!(engine.probe(&root.join(&result.path)).unwrap().audio);
    assert_eq!(result.lip_sync, "not_verified");
    let mut findings = [
        "words",
        "speaker",
        "voice",
        "appearance",
        "geography",
        "mouth_movement",
    ]
    .into_iter()
    .map(|key| (key.to_owned(), "pass".to_owned()))
    .collect::<std::collections::BTreeMap<_, _>>();
    assert_eq!(
        media::record_review(
            &p,
            &take.shot_id,
            &take.id,
            findings.clone(),
            "Fixture review",
            false
        )
        .unwrap_err()
        .code,
        "DIRECTOR_APPROVAL_REQUIRED"
    );
    findings.insert("words".into(), "fail".into());
    let rejected = media::record_review(
        &p,
        &take.shot_id,
        &take.id,
        findings.clone(),
        "TEST FIXTURE rejected words",
        true,
    )
    .unwrap();
    assert!(rejected.fixture);
    assert_eq!(
        nimo_media::render(&engine, &p, "SC001", &RenderOptions::default())
            .unwrap_err()
            .code,
        "DIALOGUE_REVIEW_REJECTED"
    );
    findings.insert("words".into(), "pass".into());
    findings.insert("mouth_movement".into(), "uncertain".into());
    media::record_review(
        &p,
        &take.shot_id,
        &take.id,
        findings,
        "TEST FIXTURE reviewed dub",
        true,
    )
    .unwrap();
    let reviewed = nimo_media::render(&engine, &p, "SC001", &RenderOptions::default()).unwrap();
    assert_eq!(reviewed.human_reviews[0]["status"], "uncertain");
    assert_eq!(reviewed.human_reviews[0]["selection_status"], "provisional");
    assert_eq!(
        media::reviews(&p, &take.shot_id, &take.id).unwrap().len(),
        2
    );
    p.scenes[0].shots[0].metadata.dialogue[0].text = "Changed line.".into();
    assert!(
        media::reviews(&p, &take.shot_id, &take.id)
            .unwrap()
            .iter()
            .all(|review| review["current"] == false)
    );
    assert_eq!(
        nimo_media::render(&engine, &p, "SC001", &RenderOptions::default())
            .unwrap_err()
            .code,
        "DIALOGUE_CHANGED"
    );
    p.scenes[0].shots[0].metadata.dialogue[0].text = "Fixture line.".into();
    p.scenes[0].shots[0].metadata.dialogue[0].offset_seconds = Some(1.9);
    take.id = "overflow-fixture".into();
    take.audio[0].offset_seconds = 1.9;
    media::register(&p, &p.scenes[0], &take).unwrap();
    media::select(&p, &take.shot_id, &take.id, "provisional").unwrap();
    assert_eq!(
        nimo_media::render(&engine, &p, "SC001", &RenderOptions::default())
            .unwrap_err()
            .code,
        "DIALOGUE_TIMING_OVERFLOW"
    );
}

#[test]
fn imported_recordings_preserve_source_and_require_director_approval() {
    let dir = tempfile::tempdir().unwrap();
    let source = dir.path().join("TEST-FIXTURE.wav");
    if !recording(&source) {
        return;
    }
    let root = dir.path().join("film");
    nimo_core::scaffold::create("Voice test fixture", "demo", Some(&root), false, false).unwrap();
    let project = Project::load(&root).unwrap();
    let active_before = fs::read(root.join("characters/ada/voice.yaml")).unwrap();
    let options = || ImportOptions {
        file: Some(&source),
        model: Some("fixture/speech"),
        provider: "recorded",
        voice_id: None,
        rights: "original-fiction",
        transcript: Some("Synthetic test tone; not a real voice"),
        fixture: true,
    };
    let first = voices::import(&project, "ada", options()).unwrap();
    assert!(first.fixture);
    assert_eq!(first.status, "candidate");
    assert_eq!(
        active_before,
        fs::read(root.join("characters/ada/voice.yaml")).unwrap()
    );
    assert_eq!(
        hash(&source).unwrap(),
        first.reference_sha256.as_ref().unwrap().as_str()
    );
    assert!(first.extra["audio"]["duration_seconds"].as_f64().unwrap() > 0.0);
    let id = first.extra["asset_id"].as_str().unwrap();
    assert_eq!(
        voices::approve(&project, id, Actor::Agent, true)
            .unwrap_err()
            .code,
        "DIRECTOR_APPROVAL_REQUIRED"
    );
    assert_eq!(
        voices::approve(&project, id, Actor::Director, false)
            .unwrap_err()
            .code,
        "DIRECTOR_APPROVAL_REQUIRED"
    );
    let approved = voices::approve(&project, id, Actor::Director, true).unwrap();
    assert_eq!(approved.status, "approved");
    let approval = root.join(format!("characters/ada/voices/approved/{id}.yaml"));
    let approved_bytes = fs::read(&approval).unwrap();
    let second = voices::import(&project, "ada", options()).unwrap();
    assert_ne!(first.extra["asset_id"], second.extra["asset_id"]);
    assert_eq!(voices::list(&project, Some("ada"), true).unwrap().len(), 1);
    assert_eq!(fs::read(approval).unwrap(), approved_bytes);
    assert_eq!(
        nimo_assets::voice(&project, "ada").unwrap().status,
        "approved"
    );
    let stored = root.join(approved.reference.unwrap());
    fs::write(stored, b"changed").unwrap();
    assert_eq!(
        voices::verify(&project, &first).unwrap_err().code,
        "VOICE_REFERENCE_CHANGED"
    );
    assert!(source.is_file());
    assert!(
        nimo_assets::validate_library(&project)
            .iter()
            .any(|d| d.severity == "ERROR" && d.code == "VOICE_REFERENCE_CHANGED")
    );
}

#[test]
fn retired_audition_stays_in_history_and_reserves_its_version() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("film");
    nimo_core::scaffold::create("Casting TEST FIXTURE", "demo", Some(&root), false, false).unwrap();
    let project = Project::load(&root).unwrap();
    let import = || {
        voices::import(
            &project,
            "ada",
            ImportOptions {
                file: None,
                model: Some("fixture"),
                provider: "fixture",
                voice_id: Some("fixture-voice"),
                rights: "original-fiction",
                transcript: None,
                fixture: true,
            },
        )
        .unwrap()
    };
    let mut first = import();
    let id = "ada-voice-v001";
    let path = root.join(format!("characters/ada/voices/candidates/{id}.yaml"));
    first.extra.insert(
        "sample".into(),
        serde_json::json!({"path":"characters/ada/voices/recordings/missing.mp3","sha256":"fixture"}),
    );
    fs::write(&path, serde_saphyr::to_string(&first).unwrap()).unwrap();
    // Losing a file alone must never count as a casting decision.
    assert_eq!(voices::list(&project, None, true).unwrap().len(), 1);
    assert!(
        nimo_assets::validate_library(&project)
            .iter()
            .any(|d| d.code == "VOICE_REFERENCE_CHANGED")
    );
    first.status = "deprecated".into();
    fs::write(&path, serde_saphyr::to_string(&first).unwrap()).unwrap();
    assert!(voices::list(&project, None, true).unwrap().is_empty());
    assert!(voices::list(&project, None, false).unwrap().is_empty());
    assert_eq!(voices::find(&project, id).unwrap().status, "deprecated");
    assert!(voices::approve(&project, id, Actor::Director, true).is_err());
    assert_eq!(import().extra["asset_id"], "ada-voice-v002");
}

#[test]
fn listening_sample_is_not_implicitly_a_cloning_reference() {
    let dir = tempfile::tempdir().unwrap();
    let source = dir.path().join("TEST-FIXTURE.wav");
    if !recording(&source) {
        return;
    }
    let root = dir.path().join("film");
    nimo_core::scaffold::create("Voice test fixture", "demo", Some(&root), false, false).unwrap();
    let project = Project::load(&root).unwrap();
    let voice = voices::import(
        &project,
        "ada",
        ImportOptions {
            file: Some(&source),
            model: Some("fixture/speech"),
            provider: "test-provider",
            voice_id: Some("test-voice"),
            rights: "unknown",
            transcript: None,
            fixture: true,
        },
    )
    .unwrap();
    assert!(voice.reference.is_none());
    assert!(voice.extra["sample"]["path"].is_string());
    voices::verify(&project, &voice).unwrap();
    assert_eq!(
        voices::approve(
            &project,
            voice.extra["asset_id"].as_str().unwrap(),
            Actor::Director,
            true
        )
        .unwrap_err()
        .code,
        "RIGHTS_REQUIRED"
    );
}

#[test]
fn invalid_audio_never_becomes_a_candidate() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("film");
    nimo_core::scaffold::create("Voice test fixture", "demo", Some(&root), false, false).unwrap();
    let project = Project::load(&root).unwrap();
    let source = dir.path().join("malformed.wav");
    fs::write(&source, b"RIFF0000WAVEtruncated test fixture").unwrap();
    assert!(
        voices::import(
            &project,
            "ada",
            ImportOptions {
                file: Some(&source),
                model: None,
                provider: "recorded",
                voice_id: None,
                rights: "original-fiction",
                transcript: None,
                fixture: true
            }
        )
        .is_err()
    );
    assert!(!root.join("characters/ada/voices").exists());
    assert!(!root.join(".nimo").exists());
}

#[test]
fn visual_only_preflight_does_not_read_malformed_voice_configuration() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("film");
    nimo_core::scaffold::create("Silent test fixture", "demo", Some(&root), false, false).unwrap();
    let mut project = Project::load(&root).unwrap();
    let scene = &mut project.scenes[0];
    scene.shots[0].metadata.requires_dialogue = true;
    scene.shots[0].metadata.characters = vec!["ada".into()];
    let id = scene.document.metadata.id.clone();
    fs::write(root.join("characters/ada/voice.yaml"), b"not: [valid yaml").unwrap();
    let voiced = nimo_assets::preflight(&project, &id).unwrap();
    assert!(voiced.blockers.iter().any(|b| b.code == "INVALID_VOICE"));
    let silent = nimo_assets::preflight_with_skipped_dialogue(&project, &id, true).unwrap();
    assert!(!silent.blockers.iter().any(|b| b.code == "INVALID_VOICE"));
    assert!(
        silent
            .blockers
            .iter()
            .any(|b| b.code == "FIXTURE_REFERENCE" || b.code == "REFERENCE_UNAPPROVED")
    );
}
