//! Offline credential bootstrap tests. All files and keys are disposable TEST FIXTURE data.
use serde_json::{Value, json};
use std::{
    fs,
    path::Path,
    process::{Command, Output},
};
use wiremock::{
    Mock, MockServer, ResponseTemplate,
    matchers::{header, method, path},
};

fn command(root: &Path) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_nimo"));
    command
        .env_clear()
        .env("PATH", std::env::var_os("PATH").unwrap_or_default())
        .env("NIMO_CONFIG_HOME", root.join("user-config"))
        .current_dir(root);
    // Winsock needs SystemRoot to load its providers, even for loopback.
    #[cfg(windows)]
    command.env(
        "SystemRoot",
        std::env::var_os("SystemRoot").expect("Windows must define SystemRoot"),
    );
    command
}

fn run(root: &Path, args: &[&str]) -> Output {
    command(root).args(args).arg("--json").output().unwrap()
}

fn data(output: &Output) -> Value {
    assert!(
        output.status.success(),
        "{} {}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    serde_json::from_slice::<Value>(&output.stdout).unwrap()["data"].clone()
}

fn error(output: &Output, code: &str) {
    assert_eq!(output.status.code(), Some(2));
    let value: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(value["schema"], "nimo-cli-result/0.1");
    assert_eq!(value["ok"], false);
    assert_eq!(value["errors"][0]["code"], code);
}

#[test]
fn explicit_file_is_process_local_literal_and_visible_to_doctor() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let sentinel = root.join("must-not-exist");
    // The child runs in root. Keep native path separators out of the quoted value.
    let key = "$(echo fixture > must-not-exist)";
    let text = format!(
        "# TEST FIXTURE\nOPENROUTER_API_KEY=\"{key}\"\nELEVENLABS_API_KEY=dummy-eleven-secret\n"
    );
    fs::write(root.join("credentials.env"), &text).unwrap();
    let output = run(root, &["auth", "status", "--env-file", "credentials.env"]);
    let status = data(&output);
    assert_eq!(status["env_file_source"], "flag");
    assert_eq!(
        status["credentials"]["OPENROUTER_API_KEY"],
        json!({"configured":true,"source":"env-file"})
    );
    assert_eq!(
        status["credentials"]["ELEVENLABS_API_KEY"]["configured"],
        true
    );
    assert_eq!(
        status["credentials"]["NIMO_S3_SESSION_TOKEN"]["configured"],
        false
    );
    assert_eq!(status["live_provider_verified"], false);
    for args in [
        vec!["--env-file", "credentials.env", "doctor", "--json"],
        vec!["--env-file", "credentials.env", "auth", "status"],
    ] {
        let output = command(root).args(args).output().unwrap();
        let combined = format!(
            "{}{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        assert!(output.status.success());
        assert!(!combined.contains(key));
        assert!(!combined.contains("dummy-eleven-secret"));
    }
    let report = data(&run(root, &["--env-file", "credentials.env", "doctor"]));
    assert_eq!(report["openrouter_credentials_present"], true);
    assert_eq!(report["elevenlabs_credentials_present"], true);
    assert_eq!(report["credentials"], status);
    assert!(!sentinel.exists());
    assert!(!root.join("user-config").exists());
    assert_eq!(
        fs::read_to_string(root.join("credentials.env")).unwrap(),
        text
    );
    assert_eq!(
        data(&run(root, &["auth", "status"]))["credentials"]["OPENROUTER_API_KEY"]["configured"],
        false
    );
}

#[test]
fn shell_environment_wins_even_when_explicitly_empty() {
    let temp = tempfile::tempdir().unwrap();
    fs::write(
        temp.path().join("credentials.env"),
        "# TEST FIXTURE\nOPENROUTER_API_KEY=dummy-file-secret\n",
    )
    .unwrap();
    for (value, configured) in [("dummy-shell-secret", true), ("", false)] {
        let output = command(temp.path())
            .args(["--env-file", "credentials.env", "auth", "status", "--json"])
            .env("OPENROUTER_API_KEY", value)
            .output()
            .unwrap();
        assert_eq!(
            data(&output)["credentials"]["OPENROUTER_API_KEY"],
            json!({"configured":configured,"source":"environment"})
        );
        assert!(!String::from_utf8_lossy(&output.stdout).contains("dummy-"));
    }
}

#[test]
fn remembered_path_is_absolute_user_only_and_flag_replaces_the_file() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    fs::create_dir(root.join("user-config")).unwrap();
    fs::create_dir(root.join("elsewhere")).unwrap();
    let config = root.join("user-config/config.toml");
    fs::write(&config, "# Preserve user prose\n[defaults]\nwidth = 1280\n").unwrap();
    fs::write(
        root.join("first.env"),
        "# TEST FIXTURE\nOPENROUTER_API_KEY=dummy-first-secret\n",
    )
    .unwrap();
    fs::write(
        root.join("second.env"),
        "# TEST FIXTURE\nELEVENLABS_API_KEY=dummy-second-secret\n",
    )
    .unwrap();
    let remembered = data(&run(root, &["auth", "env-file", "set", "first.env"]));
    assert_eq!(
        remembered["env_file"],
        root.join("first.env")
            .canonicalize()
            .unwrap()
            .to_str()
            .unwrap()
    );
    let stored = fs::read_to_string(&config).unwrap();
    assert!(stored.contains("# Preserve user prose"));
    assert!(stored.contains("width = 1280"));
    assert!(!stored.contains("dummy-first-secret"));
    let output = command(root)
        .current_dir(root.join("elsewhere"))
        .args(["auth", "status", "--json"])
        .output()
        .unwrap();
    assert_eq!(data(&output)["env_file_source"], "user");
    assert_eq!(
        data(&output)["credentials"]["OPENROUTER_API_KEY"]["configured"],
        true
    );
    let override_status = data(&run(root, &["--env-file", "second.env", "auth", "status"]));
    assert_eq!(override_status["env_file_source"], "flag");
    assert_eq!(
        override_status["credentials"]["OPENROUTER_API_KEY"]["configured"],
        false
    );
    assert_eq!(
        override_status["credentials"]["ELEVENLABS_API_KEY"]["configured"],
        true
    );
    assert_eq!(fs::read_to_string(&config).unwrap(), stored);
    assert_eq!(
        data(&run(root, &["auth", "env-file", "unset"]))["removed"],
        true
    );
    assert!(root.join("first.env").is_file());
    assert_eq!(
        data(&run(root, &["auth", "status"]))["env_file"],
        Value::Null
    );
    assert_eq!(
        data(&run(root, &["auth", "env-file", "unset"]))["removed"],
        false
    );
    let stored = fs::read_to_string(&config).unwrap();
    assert!(stored.contains("# Preserve user prose"));
    assert!(stored.contains("width = 1280"));
}

#[test]
fn broken_remembered_file_can_be_overridden_replaced_or_forgotten() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    fs::write(root.join("old.env"), "OPENROUTER_API_KEY=dummy-old\n").unwrap();
    fs::write(root.join("new.env"), "OPENROUTER_API_KEY=dummy-new\n").unwrap();
    data(&run(root, &["auth", "env-file", "set", "old.env"]));
    fs::remove_file(root.join("old.env")).unwrap();
    error(
        &run(root, &["auth", "status"]),
        "CREDENTIAL_FILE_UNREADABLE",
    );
    assert!(run(root, &["--help"]).status.success());
    assert!(run(root, &["completions", "fish"]).status.success());
    assert_eq!(
        data(&run(root, &["--env-file", "new.env", "auth", "status"]))["env_file_source"],
        "flag"
    );
    data(&run(root, &["auth", "env-file", "set", "new.env"]));
    fs::write(root.join("new.env"), "OPENROUTER_API_KEY='dummy-invalid\n").unwrap();
    error(&run(root, &["auth", "status"]), "INVALID_CREDENTIAL_FILE");
    data(&run(root, &["auth", "env-file", "unset"]));
    assert!(run(root, &["auth", "status"]).status.success());
    assert!(root.join("new.env").is_file());
}

#[test]
fn ambient_project_and_parent_dotenv_files_are_never_loaded() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    nimo_core::scaffold::create(
        "Auth TEST FIXTURE",
        "demo",
        Some(&root.join("film")),
        false,
        false,
    )
    .unwrap();
    let film = root.join("film");
    let subdir = film.join("scenes");
    for dir in [root, film.as_path(), subdir.as_path()] {
        fs::write(
            dir.join(".env"),
            "NIMO_TRUSTED_OPENROUTER_ORIGINS='dummy-unclosed\n",
        )
        .unwrap();
    }
    let project_before = fs::read(film.join("nimo.toml")).unwrap();
    for dir in [root, film.as_path(), subdir.as_path()] {
        let output = command(root)
            .current_dir(dir)
            .arg("--project")
            .arg(&film)
            .args(["auth", "status", "--json"])
            .output()
            .unwrap();
        let status = data(&output);
        assert_eq!(status["env_file"], Value::Null);
        assert_eq!(
            status["credentials"]["OPENROUTER_API_KEY"]["configured"],
            false
        );
    }
    assert_eq!(fs::read(film.join("nimo.toml")).unwrap(), project_before);
    assert!(!root.join("user-config").exists());
}

#[test]
fn invalid_files_fail_without_echoing_secrets_or_remembering_paths() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    for contents in [
        b"OPENROUTER_API_KEY='dummy-private-value\n".to_vec(),
        b"OPENROUTER_API_KEY=dummy-private-value\nNIMO_ALLOW_MOCK_PROVIDER=1\n".to_vec(),
        b"OPENROUTER_API_KEY=dummy-private-value\nOPENROUTER_API_KEY=duplicate\n".to_vec(),
        vec![0xff],
    ] {
        fs::write(root.join("invalid.env"), contents).unwrap();
        for args in [
            vec!["--env-file", "invalid.env", "auth", "status"],
            vec!["auth", "env-file", "set", "invalid.env"],
        ] {
            let output = run(root, &args);
            error(&output, "INVALID_CREDENTIAL_FILE");
            assert!(!String::from_utf8_lossy(&output.stdout).contains("dummy-private-value"));
            assert!(!String::from_utf8_lossy(&output.stderr).contains("dummy-private-value"));
        }
    }
    fs::write(root.join("large.env"), vec![b'X'; 64 * 1024 + 1]).unwrap();
    error(
        &run(root, &["--env-file", "large.env", "auth", "status"]),
        "CREDENTIAL_FILE_TOO_LARGE",
    );
    for path in ["missing.env", "."] {
        error(
            &run(root, &["--env-file", path, "auth", "status"]),
            "CREDENTIAL_FILE_UNREADABLE",
        );
    }
    error(
        &run(
            root,
            &["--env-file", "invalid.env", "auth", "env-file", "unset"],
        ),
        "CLI_USAGE",
    );
    data(&run(root, &["auth", "env-file", "unset"]));
    assert!(!root.join("user-config").exists());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn file_credentials_reach_the_existing_provider_and_shell_values_win() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let film = root.join("film");
    nimo_core::scaffold::create(
        "Provider auth TEST FIXTURE",
        "demo",
        Some(&film),
        false,
        false,
    )
    .unwrap();
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/api/v1/models"))
        .and(header("authorization", "Bearer test-key"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({"data":[]})))
        .expect(2)
        .mount(&server)
        .await;
    for from_shell in [false, true] {
        fs::write(
            root.join("credentials.env"),
            if from_shell {
                "# TEST FIXTURE\nOPENROUTER_API_KEY=dummy-file-key-must-not-win\n"
            } else {
                "# TEST FIXTURE\nOPENROUTER_API_KEY=test-key\n"
            },
        )
        .unwrap();
        let mut command = command(root);
        command
            .arg("--project")
            .arg(&film)
            .args([
                "--env-file",
                "credentials.env",
                "models",
                "list",
                "--kind",
                "text",
                "--refresh",
                "--json",
            ])
            .env("OPENROUTER_BASE_URL", format!("{}/api/v1/", server.uri()))
            .env("NIMO_ALLOW_MOCK_PROVIDER", "1");
        if from_shell {
            command.env("OPENROUTER_API_KEY", "test-key");
        }
        data(&command.output().unwrap());
    }
}
