//! Original TEST FIXTURE video and tones only. No credentials or providers.
use nimo_core::{
    Project,
    fs::{hash, write_json},
    media,
};
use nimo_editor::*;
use nimo_media::Ffmpeg;
use serde_json::Value;
use std::{fs, path::Path, process::Command};

fn setup() -> (tempfile::TempDir, Project, Ffmpeg, EditPlan) {
    let dir = tempfile::tempdir().unwrap();
    nimo_core::scaffold::create(
        "Editorial TEST FIXTURE",
        "demo",
        Some(&dir.path().join("film")),
        false,
        false,
    )
    .unwrap();
    let p = Project::load(&dir.path().join("film")).unwrap();
    nimo_core::config::set(Some(&p), "project", "defaults.width", "320").unwrap();
    nimo_core::config::set(Some(&p), "project", "defaults.height", "180").unwrap();
    let p = Project::load(&dir.path().join("film")).unwrap();
    let ff = Ffmpeg::default();
    assert!(
        ff.available(),
        "FFmpeg and ffprobe are required for editorial acceptance"
    );
    nimo_media::demo(&ff, &p, "SC001", None).unwrap();
    let draft = init(&p, "SC001", &ff).unwrap();
    let plan: EditPlan = serde_json::from_value(draft["plan"].clone()).unwrap();
    (dir, p, ff, plan)
}
fn movie(project: &Project, manifest: &Value) -> std::path::PathBuf {
    project.root.join(manifest["path"].as_str().unwrap())
}
fn frames(ff: &Ffmpeg, path: &Path) -> u64 {
    let out = Command::new(&ff.ffprobe)
        .args([
            "-v",
            "error",
            "-select_streams",
            "v:0",
            "-count_frames",
            "-show_entries",
            "stream=nb_read_frames",
            "-of",
            "json",
        ])
        .arg(path)
        .output()
        .unwrap();
    let v: Value = serde_json::from_slice(&out.stdout).unwrap();
    v["streams"][0]["nb_read_frames"]
        .as_str()
        .unwrap()
        .parse()
        .unwrap()
}
fn tone(ff: &Ffmpeg, path: &Path, seconds: f64) {
    assert!(
        Command::new(&ff.ffmpeg)
            .args([
                "-nostdin",
                "-v",
                "error",
                "-f",
                "lavfi",
                "-i",
                &format!("sine=frequency=440:sample_rate=48000:duration={seconds}"),
                "-metadata",
                "comment=TEST FIXTURE",
                "-c:a",
                "pcm_s16le"
            ])
            .arg(path)
            .status()
            .unwrap()
            .success()
    );
}
#[test]
fn cuts_finishing_inspection_and_film_are_versioned_and_reproducible() {
    let (_dir, p, ff, mut plan) = setup();
    plan.audio.clear();
    plan.picture.truncate(2);
    plan.picture[0].source_in = Time::from_seconds(0.25);
    plan.picture[0].source_out = Time::from_seconds(1.25);
    plan.picture[0].frames = 24;
    plan.picture[0].transform.crop = Some(Crop {
        x: 10,
        y: 10,
        width: 280,
        height: 160,
    });
    plan.picture[0].transform.zoom_end = 1.05;
    plan.picture[0].transform.temperature = 0.1;
    plan.picture[0].transition = Transition {
        kind: TransitionKind::Fade,
        frames: 3,
    };
    plan.picture[1].source_out = Time::from_seconds(1.0);
    plan.picture[1].frames = 24;
    plan.picture[1].at_frame = 18;
    plan.picture[1].transition = Transition {
        kind: TransitionKind::Dissolve,
        frames: 6,
    };
    plan.titles.push(Title {
        text: "TEST FIXTURE: 100% literal 'title'".into(),
        at_frame: 0,
        frames: 12,
        size: 16,
        position: TitlePosition::Bottom,
    });
    let v = validate(&p, &plan, &ff).unwrap();
    assert_eq!(v.frames, 42);
    let first = render(&p, &plan, &ff).unwrap();
    let before = hash(&movie(&p, &first)).unwrap();
    assert!(first["fixture"] == true && first["status"] == "provisional");
    assert_eq!(frames(&ff, &movie(&p, &first)), 42);
    let second = render(&p, &plan, &ff).unwrap();
    assert_ne!(first["path"], second["path"]);
    assert_eq!(before, hash(&movie(&p, &first)).unwrap());
    assert_eq!(first["sha256"], second["sha256"]);
    assert_eq!(versions(&p, "SC001").unwrap().as_array().unwrap().len(), 2);
    assert_eq!(
        compare(&p, "SC001", 1, 2).unwrap()["from"],
        compare(&p, "SC001", 1, 2).unwrap()["to"]
    );
    for mode in ["frames", "contact-sheet", "waveform", "audio"] {
        let out = inspection::extract(
            &p,
            first["path"].as_str().unwrap(),
            mode,
            0.25,
            1.25,
            2.0,
            &ff,
        )
        .unwrap();
        assert!(!out["files"].as_array().unwrap().is_empty());
        assert!(out["provenance"]["fixture"] == true);
    }
    let film = FilmPlan {
        schema: FILM_SCHEMA.into(),
        scenes: vec![
            FilmScene {
                scene_id: "SC001".into(),
                version: 1,
                sha256: before.clone(),
            },
            FilmScene {
                scene_id: "SC001".into(),
                version: 2,
                sha256: second["sha256"].as_str().unwrap().into(),
            },
        ],
        transition_frames: 0,
    };
    validate_film(&p, &film, &ff).unwrap();
    let feature = render_film(&p, &film, &ff).unwrap();
    assert_eq!(frames(&ff, &movie(&p, &feature)), 84);
    assert_eq!(hash(&movie(&p, &first)).unwrap(), before);
}

#[test]
fn registered_dialogue_survives_reaction_cuts_and_cannot_be_trimmed_or_duplicated() {
    let (_dir, mut p, ff, mut plan) = setup();
    let shot = p.scene("SC001").unwrap().shots[0].metadata.id.clone();
    // Add a canonical turn to both scene and shot in this disposable fixture.
    let scene_path = p.root.join(&p.scene("SC001").unwrap().document.path);
    let shot_path = p.root.join(&p.scene("SC001").unwrap().shots[0].path);
    let add = "dialogue:\n  - speaker: ada\n    text: The light is moving.\n";
    for path in [scene_path, shot_path] {
        let text = fs::read_to_string(&path).unwrap();
        let text = text.replacen("---\n", &format!("---\n{add}"), 1);
        fs::write(path, text.replace("characters: []", "characters: [ada]")).unwrap();
    }
    p = Project::load(&p.root).unwrap();
    let scene = p.scene("SC001").unwrap();
    let mut take = media::take(&p, scene, &plan.picture[0].take_id).unwrap();
    let audio_path = p.root.join("line.wav");
    tone(&ff, &audio_path, 0.75);
    take.audio = vec![media::AudioTrack {
        path: "line.wav".into(),
        sha256: hash(&audio_path).unwrap(),
        speaker: "ada".into(),
        transcript: "The light is moving.".into(),
        offset_seconds: 0.0,
        fixture: true,
    }];
    let record = p.root.join(
        scene
            .directory
            .join(format!("production/takes/{}.json", take.id)),
    );
    write_json(&record, &take, true).unwrap();
    plan.source_snapshot_sha256 = snapshot(&p, "SC001").unwrap();
    // Show only the listener while the complete recorded line plays.
    let reaction = plan.picture[1].clone();
    plan.picture = vec![Picture {
        at_frame: 0,
        frames: 24,
        source_out: Time::from_seconds(1.0),
        ..reaction
    }];
    plan.audio = vec![Audio {
        source: AudioSource::Dialogue {
            take_id: take.id.clone(),
            track: 0,
        },
        sha256: hash(&audio_path).unwrap(),
        source_in_sample: 0,
        source_out_sample: 36000,
        at_sample: 0,
        gain_db: 0.0,
        fade_in_samples: 0,
        fade_out_samples: 0,
        duck_for_dialogue: false,
        reason: "Preserve the exact line over the listener".into(),
    }];
    validate(&p, &plan, &ff).unwrap();
    let room = p.root.join("reaction-room.wav");
    tone(&ff, &room, 1.0);
    let asset = import_audio(&p, &room, "ambience", "original-fiction", true, &ff).unwrap();
    let asset_id = asset["id"].as_str().unwrap();
    approve_audio(&p, asset_id, true).unwrap();
    plan.audio.push(Audio {
        source: AudioSource::Asset {
            asset_id: asset_id.into(),
        },
        sha256: asset["sha256"].as_str().unwrap().into(),
        source_in_sample: 0,
        source_out_sample: 48000,
        at_sample: 0,
        gain_db: -18.0,
        fade_in_samples: 1000,
        fade_out_samples: 1000,
        duck_for_dialogue: true,
        reason: "Test fixture room tone ducked beneath the complete line".into(),
    });
    let out = render(&p, &plan, &ff).unwrap();
    assert_eq!(frames(&ff, &movie(&p, &out)), 24);
    plan.audio[0].source_in_sample = 1000;
    assert!(validate(&p, &plan, &ff).is_err());
    plan.audio[0].source_in_sample = 0;
    plan.audio.push(plan.audio[0].clone());
    assert!(validate(&p, &plan, &ff).is_err());
    plan.audio.pop();
    plan.audio.clear();
    assert_eq!(
        validate(&p, &plan, &ff).err().unwrap().code,
        "DIALOGUE_MISSING"
    );
    // Native speech remains unverified but its complete soundtrack is protected.
    take.audio.clear();
    take.provenance["native_audio_experimental"] = Value::Bool(true);
    write_json(&record, &take, true).unwrap();
    let native = init(&p, "SC001", &ff).unwrap();
    let mut native: EditPlan = serde_json::from_value(native["plan"].clone()).unwrap();
    validate(&p, &native, &ff).unwrap();
    native.audio[0].source_out_sample -= 4800;
    assert_eq!(
        validate(&p, &native, &ff).err().unwrap().code,
        "DIALOGUE_TIMING_OVERFLOW"
    );
    assert!(!shot.is_empty());
}

#[test]
fn hashes_bounds_source_changes_and_sound_approvals_are_enforced() {
    let (_dir, p, ff, mut plan) = setup();
    let wav = p.root.join("room.wav");
    tone(&ff, &wav, 1.0);
    let sound = import_audio(&p, &wav, "ambience", "original-fiction", true, &ff).unwrap();
    let id = sound["id"].as_str().unwrap();
    assert_eq!(
        approve_audio(&p, id, false).unwrap_err().code,
        "DIRECTOR_APPROVAL_REQUIRED"
    );
    plan.audio.push(Audio {
        source: AudioSource::Asset {
            asset_id: id.into(),
        },
        sha256: sound["sha256"].as_str().unwrap().into(),
        source_in_sample: 0,
        source_out_sample: 48000,
        at_sample: 0,
        gain_db: -12.0,
        fade_in_samples: 1000,
        fade_out_samples: 1000,
        duck_for_dialogue: false,
        reason: "Continuous fixture room tone".into(),
    });
    assert!(validate(&p, &plan, &ff).is_err());
    approve_audio(&p, id, true).unwrap();
    validate(&p, &plan, &ff).unwrap();
    render(&p, &plan, &ff).unwrap();
    plan.picture[0].sha256 = "changed".into();
    assert!(validate(&p, &plan, &ff).is_err());
    let before = fs::read(p.root.join("nimo.toml")).unwrap();
    assert!(!before.is_empty());
    plan.source_snapshot_sha256 = "stale".into();
    assert!(validate(&p, &plan, &ff).is_err());
    assert!(inspection::inspect(&p, "../outside.mp4", &ff).is_err());
}

#[test]
fn rational_output_and_silent_retiming_keep_the_planned_frame_count() {
    let (_dir, p, ff, mut plan) = setup();
    plan.audio.clear();
    plan.picture.truncate(1);
    plan.output.fps = Rate {
        numerator: 30000,
        denominator: 1001,
    };
    let clip = &mut plan.picture[0];
    clip.source_out = Time::from_seconds(1.001);
    clip.speed = Rate::default();
    clip.frames = 30;
    clip.hold_frames = 0;
    let out = render(&p, &plan, &ff).unwrap();
    assert_eq!(frames(&ff, &movie(&p, &out)), 30);
    plan.output.fps = Rate {
        numerator: 24,
        denominator: 1,
    };
    let clip = &mut plan.picture[0];
    clip.source_out = Time::from_seconds(1.0);
    clip.speed = Rate {
        numerator: 2,
        denominator: 1,
    };
    clip.hold_frames = 12;
    clip.frames = 24;
    let out = render(&p, &plan, &ff).unwrap();
    assert_eq!(frames(&ff, &movie(&p, &out)), 24);
    let path = p.root.join(p.scene("SC001").unwrap().document.path.clone());
    let original = fs::read_to_string(&path).unwrap();
    fs::write(&path, format!("{original}\nChanged source\n")).unwrap();
    let changed = Project::load(&p.root).unwrap();
    assert!(validate(&changed, &plan, &ff).is_err());
}

#[test]
fn variable_rate_sources_use_presentation_time_and_escaping_versions_are_rejected() {
    let (_dir, p, ff, mut plan) = setup();
    let source = p.root.join("variable-rate.mp4");
    assert!(
        Command::new(&ff.ffmpeg)
            .args([
                "-nostdin",
                "-v",
                "error",
                "-f",
                "lavfi",
                "-i",
                "testsrc2=size=320x180:rate=30:duration=2",
                "-vf",
                "select='not(eq(mod(n,3),1))'",
                "-fps_mode",
                "vfr",
                "-metadata",
                "comment=TEST FIXTURE",
                "-c:v",
                "libx264",
                "-threads",
                "1"
            ])
            .arg(&source)
            .status()
            .unwrap()
            .success()
    );
    let scene = p.scene("SC001").unwrap();
    let mut take = media::take(&p, scene, &plan.picture[0].take_id).unwrap();
    take.id = "fixture-variable-rate".into();
    take.path = "variable-rate.mp4".into();
    take.sha256 = hash(&source).unwrap();
    take.provenance = serde_json::json!({"fixture":true,"native_audio_experimental":false});
    media::register(&p, scene, &take).unwrap();
    plan.picture.truncate(1);
    plan.audio.clear();
    let clip = &mut plan.picture[0];
    clip.take_id = take.id;
    clip.sha256 = take.sha256;
    clip.source_in = Time {
        ticks: 15,
        time_base: Rate {
            numerator: 1,
            denominator: 30,
        },
    };
    clip.source_out = Time {
        ticks: 45,
        time_base: Rate {
            numerator: 1,
            denominator: 30,
        },
    };
    clip.frames = 24;
    let out = render(&p, &plan, &ff).unwrap();
    assert_eq!(frames(&ff, &movie(&p, &out)), 24);
    let mut invalid = serde_json::to_value(&plan).unwrap();
    invalid["arbitrary_filter"] = Value::String("untrusted".into());
    assert!(serde_json::from_value::<EditPlan>(invalid.clone()).is_err());
    write_json(&p.root.join("invalid-plan.json"), &invalid, false).unwrap();
    let diagnostic = read_plan(&p, Path::new("invalid-plan.json")).unwrap_err();
    assert!(diagnostic.context["line"].as_u64().unwrap() > 0);
    let _: Title = serde_json::from_value(diagnostic.context["title_example"].clone()).unwrap();
    let before = fs::read(p.root.join("nimo.toml")).unwrap();
    plan.picture[0].at_frame = u64::MAX;
    assert!(validate(&p, &plan, &ff).is_err());
    assert_eq!(fs::read(p.root.join("nimo.toml")).unwrap(), before);
    #[cfg(unix)]
    {
        let external = tempfile::tempdir().unwrap();
        let link = p.root.join(scene.directory.join("compiled/edit-v900"));
        std::os::unix::fs::symlink(external.path(), link).unwrap();
        assert!(version_path(&p, "SC001", 900).is_err());
    }
}
