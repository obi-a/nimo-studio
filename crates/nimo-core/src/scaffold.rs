use crate::{
    Error, PROJECT_SCHEMA, Project, Result,
    fs::{atomic_write, safe_join},
    project::{
        Defaults, Paths, Production, ProjectConfig, SceneMeta, document_bytes, slug, valid_scene_id,
    },
};
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
    process::Command,
};

// All template text is embedded in the executable, never read relative to cwd.
const PROJECT_README: &str = include_str!("../../../templates/common/README.md");
const PROJECT_AGENTS: &str = include_str!("../../../templates/common/AGENTS.md");
const GITIGNORE: &str = include_str!("../../../templates/common/gitignore");
const DEMO_STORY: &str = include_str!("../../../templates/demo/PROJECT.md");

pub fn files(name: &str, template: &str) -> Result<BTreeMap<PathBuf, Vec<u8>>> {
    if !["empty", "demo"].contains(&template) {
        return Err(Error::new(
            2,
            "UNKNOWN_TEMPLATE",
            "Template must be empty or demo",
        ));
    }
    let id = slug(name)?;
    let config = ProjectConfig {
        schema: PROJECT_SCHEMA.into(),
        id,
        title: name.into(),
        kind: "film".into(),
        paths: Paths::default(),
        defaults: Defaults::default(),
        production: Production::default(),
        extra: BTreeMap::new(),
    };
    let mut files = BTreeMap::new();
    let mut put = |path: &str, text: String| {
        files.insert(PathBuf::from(path), text.into_bytes());
    };
    put(
        "nimo.toml",
        toml::to_string_pretty(&config)
            .map_err(|e| Error::new(2, "TEMPLATE_ERROR", e.to_string()))?,
    );
    put("README.md", PROJECT_README.into());
    put("AGENTS.md", PROJECT_AGENTS.into());
    put(".gitignore", GITIGNORE.into());
    put(".gitattributes","* text=auto\n*.md text eol=lf\n# Enable Git LFS explicitly before tracking approved media.\n".into());
    put(
        "PROJECT.md",
        if template == "demo" {
            DEMO_STORY.into()
        } else {
            format!("# {name}\n\nDescribe this film and its production goals.\n")
        },
    );
    put(
        "canon/world.md",
        "# World\n\nAn original fictional harbor on a distant moon.\n".into(),
    );
    put("canon/visual-style.md","# Visual style\n\nWarm work lights, cool ocean colors. Demo references are synthetic test fixtures.\n".into());
    put(
        "template-version.toml",
        format!("schema = \"nimo-template/0.1\"\nname = \"{template}\"\n"),
    );
    if template == "demo" {
        for (kind, id, title) in [
            ("character", "ada", "Ada the Cartographer"),
            ("character", "bo", "Bo the Mechanic"),
            ("vehicle", "skiff", "Survey Skiff"),
            ("location", "harbor", "Moon Harbor"),
            ("location", "observatory", "Old Observatory"),
        ] {
            let base = format!("{}s/{id}", kind);
            put(
                &format!("{base}/{kind}.md"),
                format!(
                    "---\nid: {id}\ntitle: {title}\nfixture: true\n---\n# {title}\n\nOriginal fictional demo entity. Test assets do not establish live production canon.\n"
                ),
            );
            put(
                &format!("{base}/references/manifest.yaml"),
                format!("schema: nimo-references/0.1\nentity_id: {id}\nassets: []\n"),
            );
            put(&format!("{base}/references/candidates/README.md"),"Synthetic reference PNGs are created by `nimo demo render`. Import real references for live production.\n".into());
            if kind == "character" {
                put(
                    &format!("{base}/voice.yaml"),
                    format!(
                        "schema: nimo-voice/0.1\ncharacter_id: {id}\nmodel: local-fixture\nvoice: fixture-{id}\nlanguage: en-US\nstyle: synthetic test tone\nstatus: candidate\nfixture: true\nrights: original-fiction\n"
                    ),
                );
            }
        }
        for (num, title, location) in [
            (1, "A Light Across the Harbor", "harbor"),
            (2, "The Observatory Signal", "observatory"),
        ] {
            let scene = format!("SC{num:03}");
            let dir = format!("scenes/{scene}-{}", slug(title)?);
            put(
                &format!("{dir}/scene.md"),
                format!(
                    "---\nid: {scene}\ntitle: {title}\nstatus: draft\ncharacters: [ada, bo]\nvehicles: [skiff]\nlocation: {location}\ntarget_duration_seconds: 6\nrequires_dialogue: false\nfixture: true\n---\n# {title}\n\nAda and Bo follow a mysterious light. This original demo is synthetic test material.\n"
                ),
            );
            put(
                &format!("{dir}/continuity.md"),
                "# Continuity\n\nPreserve the harbor light and skiff direction.\n".into(),
            );
            put(
                &format!("{dir}/production/selected-takes.yaml"),
                "schema: nimo-selections/0.1\nselections: {}\n".into(),
            );
            for shot in 1..=3 {
                put(
                    &format!("{dir}/shots/SH{shot:03}.md"),
                    format!(
                        "---\nid: {scene}-SH{shot:03}\nscene_id: {scene}\norder: {shot}\ntitle: Survey shot {shot}\nduration_seconds: 2\nstatus: planned\ncharacters: {}\nvehicles: [skiff]\nlocation: {location}\nrequires_dialogue: false\nfixture: true\n---\n# Survey shot {shot}\n\nA simple wide view for the offline test sequence.\n",
                        if shot == 1 { "[]" } else { "[ada, bo]" }
                    ),
                );
            }
        }
    }
    if template == "demo" {
        let image = include_bytes!("../../../templates/demo/reference.png");
        for (kind, id, role) in [
            ("character", "ada", "face-master"),
            ("character", "bo", "face-master"),
            ("vehicle", "skiff", "vehicle-exterior"),
            ("location", "harbor", "location-master"),
            ("location", "observatory", "location-master"),
        ] {
            let base = format!("{kind}s/{id}/references");
            files.insert(
                PathBuf::from(format!("{base}/candidates/test-reference.png")),
                image.to_vec(),
            );
            files.insert(PathBuf::from(format!("{base}/manifest.yaml")),format!("schema: nimo-references/0.1\nentity_id: {id}\nassets:\n  - id: {id}-test-v001\n    role: {role}\n    status: candidate\n    path: candidates/test-reference.png\n    sha256: {}\n    width: 32\n    height: 32\n    version: 1\n    mime: image/png\n    source: bundled-original-fixture\n    rights: original-fiction\n    fixture: true\n",crate::fs::hash_bytes(image)).into_bytes());
        }
    }
    Ok(files)
}

pub fn create(
    name: &str,
    template: &str,
    path: Option<&Path>,
    git: bool,
    dry_run: bool,
) -> Result<Value> {
    let target = path
        .map(PathBuf::from)
        .unwrap_or(PathBuf::from(slug(name)?));
    if target.exists() {
        return Err(Error::new(
            2,
            "DESTINATION_EXISTS",
            "Scaffolding refuses to overwrite an existing path",
        ));
    }
    let files = files(name, template)?;
    if dry_run {
        return Ok(
            json!({"dry_run":true,"path":target,"template":template,"files":files.keys().collect::<Vec<_>>(),"git":git}),
        );
    }
    let parent = target
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    fs::create_dir_all(parent)?;
    let stage = tempfile::Builder::new()
        .prefix(".nimo-new-")
        .tempdir_in(parent)?;
    for (path, bytes) in files {
        atomic_write(&safe_join(stage.path(), path)?, &bytes, false)?;
    }
    for dir in ["scenes", "characters", "vehicles", "locations", "canon"] {
        fs::create_dir_all(stage.path().join(dir))?;
    }
    Project::load(stage.path())?.ensure_valid()?;
    // create_dir is the no-clobber claim; moving children leaves a valid, inspectable scaffold if interrupted.
    fs::create_dir(&target)?;
    for entry in fs::read_dir(stage.path())? {
        let entry = entry?;
        fs::rename(entry.path(), target.join(entry.file_name()))?;
    }
    let mut warnings = vec![];
    let mut git_initialized = false;
    if git {
        match Command::new("git")
            .arg("init")
            .arg("--quiet")
            .arg(&target)
            .output()
        {
            Ok(out) if out.status.success() => git_initialized = true,
            _ => warnings
                .push("Git initialization failed or Git is unavailable; scaffold remains valid"),
        }
    }
    Ok(
        json!({"path":target.canonicalize()?,"template":template,"git_initialized":git_initialized,"warnings":warnings}),
    )
}

pub fn new_scene(project: &Project, title: &str, id: Option<&str>, dry_run: bool) -> Result<Value> {
    project.ensure_valid()?;
    let _lock = if dry_run {
        None
    } else {
        Some(crate::fs::Lock::acquire(&safe_join(
            &project.root,
            ".nimo/state/scene-allocation.lock",
        )?)?)
    };
    let fresh = Project::load(&project.root)?;
    let generated = (1..=999999)
        .map(|n| format!("SC{n:03}"))
        .find(|id| !fresh.scenes.iter().any(|s| s.document.metadata.id == *id))
        .ok_or_else(|| Error::new(2, "ID_EXHAUSTED", "No scene IDs available"))?;
    let id = id.unwrap_or(&generated);
    if !valid_scene_id(id) || fresh.scenes.iter().any(|s| s.document.metadata.id == id) {
        return Err(Error::new(
            2,
            "INVALID_SCENE_ID",
            "Scene ID is invalid or already exists",
        ));
    }
    let relative =
        PathBuf::from(&project.config.paths.scenes).join(format!("{id}-{}", slug(title)?));
    let metadata = SceneMeta {
        id: id.into(),
        title: title.into(),
        status: "draft".into(),
        characters: vec![],
        vehicles: vec![],
        location: None,
        target_duration_seconds: None,
        requires_dialogue: false,
        wardrobe: Default::default(),
        extra: Default::default(),
    };
    if !dry_run {
        atomic_write(
            &safe_join(&project.root, relative.join("scene.md"))?,
            &document_bytes(&metadata, &format!("# {title}\n"))?,
            false,
        )?;
    }
    Ok(json!({"id":id,"path":relative,"dry_run":dry_run}))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn both_templates_validate_and_dry_run_writes_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let destination = dir.path().join("film");
        create("Film", "demo", Some(&destination), false, true).unwrap();
        assert!(!destination.exists());
        create("Film", "demo", Some(&destination), false, false).unwrap();
        let project = Project::load(&destination).unwrap();
        project.ensure_valid().unwrap();
        assert_eq!(project.scenes.len(), 2);
        assert_eq!(project.entities.len(), 5);
        assert!(create("Film", "demo", Some(&destination), false, false).is_err());
        let empty = dir.path().join("empty");
        create("Empty", "empty", Some(&empty), false, false).unwrap();
        Project::load(&empty).unwrap().ensure_valid().unwrap();
    }
    #[test]
    fn template_snapshot() {
        let tree = files("Snapshot Film", "demo").unwrap();
        let summary = tree
            .iter()
            .map(|(p, b)| {
                format!(
                    "{} {}",
                    p.to_string_lossy().replace('\\', "/"),
                    crate::fs::hash_bytes(b)
                )
            })
            .collect::<Vec<_>>()
            .join("\n");
        assert_eq!(
            summary,
            include_str!("../../../templates/demo/snapshot.txt").trim_end()
        );
    }
}
