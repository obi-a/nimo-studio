use serde_json::Value;
use std::{
    path::Path,
    process::{Command, Output},
};

fn run(root: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_nimo"))
        .args(args)
        .current_dir(root)
        .env("NIMO_CONFIG_HOME", root.join("user-config"))
        .env_remove("OPENROUTER_API_KEY")
        .env_remove("OPENROUTER_BASE_URL")
        .env_remove("NIMO_ALLOW_MOCK_PROVIDER")
        .output()
        .unwrap()
}

#[test]
fn json_help_version_and_completions_follow_the_public_envelope() {
    let dir = tempfile::tempdir().unwrap();
    for args in [
        vec!["--help", "--json"],
        vec!["--version", "--json"],
        vec!["completions", "bash", "--json"],
    ] {
        let out = run(dir.path(), &args);
        assert!(out.status.success());
        let value = json(&out);
        assert_eq!(
            value
                .as_object()
                .unwrap()
                .keys()
                .map(String::as_str)
                .collect::<Vec<_>>(),
            vec!["data", "errors", "ok", "schema"]
        );
        assert_eq!(value["schema"], "nimo-cli-result/0.1");
        assert!(value["errors"].as_array().unwrap().is_empty());
    }
    assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 0);
}

#[test]
fn user_defaults_take_precedence_without_rewriting_project_configuration() {
    let dir = tempfile::tempdir().unwrap();
    assert!(
        run(dir.path(), &["new", "film", "--template", "demo"])
            .status
            .success()
    );
    let project = dir.path().join("film");
    let before = std::fs::read(project.join("nimo.toml")).unwrap();
    assert!(
        run(
            &project,
            &["config", "set", "defaults.width", "1280", "--scope", "user"]
        )
        .status
        .success()
    );
    let out = run(&project, &["project", "info", "--json"]);
    assert_eq!(json(&out)["data"]["defaults"]["width"], 1280);
    let out = run(&project, &["config", "show", "--effective", "--json"]);
    assert_eq!(json(&out)["data"]["defaults.width"]["source"], "user");
    assert_eq!(before, std::fs::read(project.join("nimo.toml")).unwrap());
}

#[test]
fn project_validation_detects_changed_approved_reference_bytes() {
    let dir = tempfile::tempdir().unwrap();
    assert!(
        run(dir.path(), &["new", "film", "--template", "demo"])
            .status
            .success()
    );
    let project = dir.path().join("film");
    assert!(
        run(&project, &["refs", "approve", "ada-test-v001", "--confirm"])
            .status
            .success()
    );
    std::fs::write(
        project.join("characters/ada/references/approved/test-reference.png"),
        b"changed after approval",
    )
    .unwrap();
    let out = run(&project, &["project", "validate", "--json"]);
    assert_eq!(out.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&out.stdout).contains("REFERENCE_HASH_CHANGED"));
}
fn json(out: &Output) -> Value {
    serde_json::from_slice(&out.stdout).unwrap_or_else(|_| {
        panic!(
            "stdout: {} stderr: {}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        )
    })
}

#[test]
fn pending_references_and_delivery_configuration_are_offline_and_explicit() {
    let dir = tempfile::tempdir().unwrap();
    assert!(
        run(dir.path(), &["new", "film", "--template", "demo"])
            .status
            .success()
    );
    let root = dir.path().join("film");
    let out = run(&root, &["refs", "pending", "--json"]);
    assert!(out.status.success());
    assert!(!json(&out)["data"].as_array().unwrap().is_empty());
    assert!(
        run(
            &root,
            &[
                "config",
                "set",
                "delivery.mode",
                "local",
                "--scope",
                "project"
            ]
        )
        .status
        .success()
    );
    let out = run(&root, &["doctor", "--json"]);
    assert!(out.status.success());
    assert_eq!(json(&out)["data"]["cloud_storage_required"], false);
    assert!(
        json(&out)["data"]["delivery"]["description"]
            .as_str()
            .unwrap()
            .starts_with("local files")
    );
    assert!(!root.join(".nimo").exists());
    assert_eq!(
        run(
            &root,
            &[
                "config",
                "set",
                "delivery.mode",
                "public-server",
                "--scope",
                "project"
            ]
        )
        .status
        .code(),
        Some(2)
    );
}
#[test]
fn dry_run_and_resume_are_rejected_before_project_or_provider_access() {
    let dir = tempfile::tempdir().unwrap();
    for command in [
        vec!["scene", "produce", "SC001"],
        vec!["shot", "generate", "SC001-SH001"],
    ] {
        let mut args = command;
        args.extend(["--dry-run", "--resume", "run-saved", "--json"]);
        let out = run(dir.path(), &args);
        assert_eq!(
            out.status.code(),
            Some(2),
            "{}",
            String::from_utf8_lossy(&out.stdout)
        );
        let value = json(&out);
        assert_eq!(value["ok"], false);
        assert!(
            value["errors"][0]["message"]
                .as_str()
                .unwrap()
                .contains("--dry-run")
        );
        assert!(
            value["errors"][0]["message"]
                .as_str()
                .unwrap()
                .contains("--resume")
        );
    }
    assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 0);
}
#[test]
fn scaffold_discover_validate_and_inspect() {
    let dir = tempfile::tempdir().unwrap();
    let out = run(
        dir.path(),
        &["new", "Test Film", "--template", "demo", "--git", "--json"],
    );
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(json(&out)["schema"], "nimo-cli-result/0.1");
    let project = dir.path().join("test-film");
    let nested = project.join("scenes/SC001-a-light-across-the-harbor");
    for args in [
        vec!["project", "validate", "--strict", "--json"],
        vec!["project", "info", "--json"],
        vec!["scene", "list", "--json"],
        vec!["scene", "show", "SC001", "--json"],
        vec!["character", "list", "--json"],
        vec!["vehicle", "show", "skiff", "--json"],
        vec!["location", "show", "harbor", "--json"],
        vec!["status", "--json"],
    ] {
        let out = run(&nested, &args);
        assert!(
            out.status.success(),
            "args={args:?} {}",
            String::from_utf8_lossy(&out.stdout)
        );
        assert_eq!(json(&out)["ok"], true);
        assert!(out.stderr.is_empty());
    }
    let before = std::fs::read(nested.join("scene.md")).unwrap();
    let out = run(
        &project,
        &[
            "scene",
            "new",
            "New Scene",
            "--id",
            "SC003",
            "--dry-run",
            "--json",
        ],
    );
    assert!(out.status.success());
    assert!(!project.join("scenes/SC003-new-scene").exists());
    assert_eq!(std::fs::read(nested.join("scene.md")).unwrap(), before);
    assert!(!project.join(".nimo").exists());
}
#[test]
fn errors_are_json_and_no_tty_does_not_generate() {
    let dir = tempfile::tempdir().unwrap();
    for (args, code) in [
        (vec!["scene", "show", "SC001", "--json"], 3),
        (vec!["unknown", "--json"], 2),
    ] {
        let out = run(dir.path(), &args);
        assert_eq!(out.status.code(), Some(code));
        let value = json(&out);
        assert_eq!(value["ok"], false);
        assert!(value["errors"][0]["code"].is_string());
        assert!(!String::from_utf8_lossy(&out.stdout).contains('\u{1b}'));
    }
    assert!(run(dir.path(), &[]).status.success());
    assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 0);
}
#[test]
fn invalid_metadata_and_duplicate_ids_are_diagnosed() {
    let dir = tempfile::tempdir().unwrap();
    assert!(
        run(dir.path(), &["new", "film", "--template", "demo"])
            .status
            .success()
    );
    let project = dir.path().join("film");
    let path = project.join("scenes/SC002-the-observatory-signal/scene.md");
    let text = std::fs::read_to_string(&path)
        .unwrap()
        .replace("id: SC002", "id: SC001");
    std::fs::write(path, text).unwrap();
    let out = run(&project, &["project", "validate", "--json"]);
    assert_eq!(out.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&out.stdout).contains("INVALID_SCENE_ID"));
}
#[test]
fn secret_configuration_is_rejected_and_legacy_is_detected() {
    let dir = tempfile::tempdir().unwrap();
    let out = run(
        dir.path(),
        &[
            "config",
            "set",
            "OPENROUTER_API_KEY",
            "never-write-this",
            "--scope",
            "user",
            "--json",
        ],
    );
    assert_eq!(out.status.code(), Some(2));
    assert!(!dir.path().join("user-config").exists());
    std::fs::write(
        dir.path().join("studio.toml"),
        "format_version='0.1'\nproject_id='legacy'\ntitle='Legacy'\n",
    )
    .unwrap();
    let out = run(dir.path(), &["project", "validate", "--json"]);
    assert_eq!(out.status.code(), Some(2));
    assert_eq!(json(&out)["errors"][0]["code"], "LEGACY_PROJECT");
    let out = run(dir.path(), &["project", "migrate", "--json"]);
    assert!(out.status.success());
    assert!(!dir.path().join("nimo.toml").exists());
    assert!(!dir.path().join(".nimo").exists());
}

#[test]
fn canon_approval_requires_director_flags_and_demo_is_not_live() {
    let dir = tempfile::tempdir().unwrap();
    assert!(
        run(dir.path(), &["new", "film", "--template", "demo"])
            .status
            .success()
    );
    let p = dir.path().join("film");
    let out = run(&p, &["refs", "show", "SC001", "--json"]);
    assert!(out.status.success());
    assert_eq!(json(&out)["data"]["ready"], false);
    let out = run(&p, &["refs", "approve", "ada-test-v001", "--yes", "--json"]);
    assert_eq!(out.status.code(), Some(7));
    let out = run(
        &p,
        &["refs", "approve", "ada-test-v001", "--confirm", "--json"],
    );
    assert!(out.status.success());
    let out = run(&p, &["scene", "preflight", "SC001", "--json"]);
    assert_eq!(out.status.code(), Some(4));
    assert!(String::from_utf8_lossy(&out.stdout).contains("FIXTURE_REFERENCE"));
    assert_eq!(json(&out)["data"]["paid_jobs"], 0);
    let out = run(
        &p,
        &[
            "voice",
            "set",
            "ada",
            "--model",
            "test/model",
            "--voice",
            "test-voice",
            "--approve",
            "--json",
        ],
    );
    assert_eq!(out.status.code(), Some(7));
}

#[test]
fn spatial_inspection_is_local_and_layout_errors_block_production() {
    let dir = tempfile::tempdir().unwrap();
    assert!(
        run(dir.path(), &["new", "film", "--template", "demo"])
            .status
            .success()
    );
    let project = dir.path().join("film");
    let args = [
        "scene",
        "spatial",
        "SC001",
        "--shot",
        "SC001-SH002",
        "--json",
    ];
    let first = json(&run(&project, &args));
    assert_eq!(first["data"]["shots"][0]["status"], "not_configured");
    let path = project.join("locations/harbor/spatial.yaml");
    std::fs::write(
        &path,
        r#"
schema: nimo-spatial/0.1
location_id: harbor
anchors: {desk: Fixed beside the office door}
placements: {ada: desk}
default_view: door
views:
  door: {direction: Across the office}
"#,
    )
    .unwrap();
    let inspection = run(&project, &args);
    let data = &json(&inspection)["data"];
    assert!(inspection.status.success());
    assert_eq!(data["paid_jobs"], 0);
    assert_eq!(data["shots"][0]["spatial"]["placements"]["ada"], "desk");
    assert_eq!(data["shots"][0]["status"], "blocked");
    assert!(!project.join(".nimo/state/runs").exists());
    std::fs::write(path, "schema: unexpected\n").unwrap();
    let invalid = run(&project, &["project", "validate", "--strict", "--json"]);
    assert_eq!(invalid.status.code(), Some(2));
    assert!(
        json(&invalid)
            .to_string()
            .contains("INVALID_SPATIAL_LAYOUT")
    );
    assert!(!run(&project, &args).status.success());
}
