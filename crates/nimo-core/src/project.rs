use crate::{
    Error, Result,
    fs::{safe_join, sorted_dirs},
};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::{Path, PathBuf},
};

pub const PROJECT_SCHEMA: &str = "nimo-project/0.1";
pub type Extra = BTreeMap<String, Value>;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Paths {
    pub scenes: String,
    pub characters: String,
    pub vehicles: String,
    pub locations: String,
    pub canon: String,
}
impl Default for Paths {
    fn default() -> Self {
        Self {
            scenes: "scenes".into(),
            characters: "characters".into(),
            vehicles: "vehicles".into(),
            locations: "locations".into(),
            canon: "canon".into(),
        }
    }
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Defaults {
    pub framerate: u32,
    pub width: u32,
    pub height: u32,
    pub aspect_ratio: String,
    pub language: String,
}
impl Default for Defaults {
    fn default() -> Self {
        Self {
            framerate: 24,
            width: 1920,
            height: 1080,
            aspect_ratio: "16:9".into(),
            language: "en-US".into(),
        }
    }
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Production {
    pub reference_policy: String,
    pub max_parallel_jobs: u32,
    pub max_attempts_per_shot: u32,
    pub require_approved_voices_for_dialogue: bool,
    pub require_explicit_spend_approval: bool,
}
impl Default for Production {
    fn default() -> Self {
        Self {
            reference_policy: "approved-only".into(),
            max_parallel_jobs: 2,
            max_attempts_per_shot: 2,
            require_approved_voices_for_dialogue: true,
            require_explicit_spend_approval: true,
        }
    }
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProjectConfig {
    pub schema: String,
    pub id: String,
    pub title: String,
    #[serde(default = "film_kind")]
    pub kind: String,
    #[serde(default)]
    pub paths: Paths,
    #[serde(default)]
    pub defaults: Defaults,
    #[serde(default)]
    pub production: Production,
    #[serde(flatten)]
    pub extra: BTreeMap<String, toml::Value>,
}
fn film_kind() -> String {
    "film".into()
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SceneMeta {
    pub id: String,
    pub title: String,
    #[serde(default = "draft")]
    pub status: String,
    #[serde(default)]
    pub characters: Vec<String>,
    #[serde(default)]
    pub vehicles: Vec<String>,
    #[serde(default)]
    pub location: Option<String>,
    #[serde(default)]
    pub target_duration_seconds: Option<f64>,
    #[serde(default)]
    pub requires_dialogue: bool,
    #[serde(default)]
    pub wardrobe: BTreeMap<String, String>,
    #[serde(flatten)]
    pub extra: Extra,
}
fn draft() -> String {
    "draft".into()
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Dialogue {
    pub speaker: String,
    pub text: String,
    #[serde(default)]
    pub offset_seconds: Option<f64>,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ReferenceNeed {
    pub entity: String,
    pub role: String,
    #[serde(default)]
    pub asset_id: Option<String>,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ShotMeta {
    pub id: String,
    pub scene_id: String,
    pub order: u32,
    pub title: String,
    pub duration_seconds: f64,
    #[serde(default = "draft")]
    pub status: String,
    #[serde(default)]
    pub characters: Vec<String>,
    #[serde(default)]
    pub vehicles: Vec<String>,
    #[serde(default)]
    pub location: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub spatial_view: Option<String>,
    #[serde(default)]
    pub wardrobe: BTreeMap<String, String>,
    #[serde(default)]
    pub requires_dialogue: bool,
    #[serde(default)]
    pub dialogue: Vec<Dialogue>,
    #[serde(default)]
    pub reference_requirements: Vec<ReferenceNeed>,
    #[serde(default)]
    pub approved_take: Option<String>,
    #[serde(flatten)]
    pub extra: Extra,
}
impl ShotMeta {
    pub fn has_dialogue(&self) -> bool {
        self.requires_dialogue || !self.dialogue.is_empty()
    }
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EntityMeta {
    pub id: String,
    pub title: String,
    #[serde(flatten)]
    pub extra: Extra,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Document<T> {
    pub metadata: T,
    pub body: String,
    pub path: PathBuf,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Scene {
    pub document: Document<SceneMeta>,
    pub directory: PathBuf,
    pub shots: Vec<Document<ShotMeta>>,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Entity {
    pub kind: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub spatial: Option<crate::spatial::Layout>,
    pub directory: PathBuf,
    pub document: Document<EntityMeta>,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Diagnostic {
    pub severity: String,
    pub code: String,
    pub message: String,
    pub path: PathBuf,
    pub hint: Option<String>,
}
#[derive(Debug, Clone, Serialize)]
pub struct Project {
    pub root: PathBuf,
    pub config: ProjectConfig,
    pub scenes: Vec<Scene>,
    pub entities: Vec<Entity>,
    pub diagnostics: Vec<Diagnostic>,
}

pub fn parse_document<T: DeserializeOwned>(text: &str, path: PathBuf) -> Result<Document<T>> {
    let mut lines = text.split_inclusive('\n');
    let first = lines.next().unwrap_or("");
    if first.trim_end_matches(['\r', '\n']) != "---" {
        return Err(Error::new(
            2,
            "MISSING_FRONTMATTER",
            "Markdown must begin with YAML frontmatter",
        )
        .context(json!({"path":path})));
    }
    let start = first.len();
    let mut end = start;
    for line in lines {
        if line.trim_end_matches(['\r', '\n']) == "---" {
            let metadata = serde_saphyr::from_str(&text[start..end]).map_err(|e| {
                Error::new(2, "INVALID_FRONTMATTER", e.to_string()).context(json!({"path":path}))
            })?;
            return Ok(Document {
                metadata,
                body: text[end + line.len()..].into(),
                path,
            });
        }
        end += line.len();
    }
    Err(Error::new(
        2,
        "UNCLOSED_FRONTMATTER",
        "YAML frontmatter needs a closing --- delimiter",
    )
    .context(json!({"path":path})))
}
pub fn read_document<T: DeserializeOwned>(root: &Path, relative: &Path) -> Result<Document<T>> {
    let file = safe_join(root, relative)?;
    parse_document(&fs::read_to_string(file)?, relative.into())
}
pub fn document_bytes<T: Serialize>(metadata: &T, body: &str) -> Result<Vec<u8>> {
    let yaml = serde_saphyr::to_string(metadata)
        .map_err(|e| Error::new(2, "INVALID_METADATA", e.to_string()))?;
    Ok(format!("---\n{yaml}---\n{body}").into_bytes())
}
pub fn discover(start: &Path) -> Result<PathBuf> {
    let canonical = start
        .canonicalize()
        .map_err(|_| Error::new(3, "PROJECT_NOT_FOUND", "Project path does not exist"))?;
    let start = if canonical.is_file() {
        canonical.parent().unwrap_or(&canonical)
    } else {
        &canonical
    };
    for dir in start.ancestors() {
        if dir.join("nimo.toml").is_file() {
            return Ok(dir.into());
        }
        if dir.join("studio.toml").is_file() {
            return Err(Error::new(
                2,
                "LEGACY_PROJECT",
                "Found studio.toml; preview migration before use",
            )
            .context(json!({"path":dir}))
            .suggest("nimo project migrate --from studio-0.1"));
        }
    }
    Err(Error::new(
        3,
        "PROJECT_NOT_FOUND",
        "No nimo.toml found in this directory or its parents",
    ))
}
pub fn valid_scene_id(id: &str) -> bool {
    id.strip_prefix("SC")
        .is_some_and(|s| s.len() >= 3 && s.bytes().all(|b| b.is_ascii_digit()))
}
pub fn valid_shot_id(id: &str) -> bool {
    id.split_once("-SH").is_some_and(|(scene, shot)| {
        valid_scene_id(scene) && shot.len() >= 3 && shot.bytes().all(|b| b.is_ascii_digit())
    })
}
pub fn valid_slug(id: &str) -> bool {
    !id.is_empty()
        && id
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
        && !id.starts_with('-')
        && !id.ends_with('-')
}
pub fn slug(title: &str) -> Result<String> {
    let mut result = String::new();
    for ch in title.chars() {
        if ch.is_ascii_alphanumeric() {
            result.push(ch.to_ascii_lowercase());
        } else if !result.is_empty() && !result.ends_with('-') {
            result.push('-');
        }
    }
    let result = result.trim_end_matches('-').to_owned();
    if !valid_slug(&result) {
        return Err(Error::new(
            2,
            "INVALID_NAME",
            "Name must contain ASCII letters or digits",
        ));
    }
    Ok(result)
}

pub fn validate_config(config: &ProjectConfig) -> Result<()> {
    if config.schema != PROJECT_SCHEMA {
        return Err(Error::new(
            2,
            "UNSUPPORTED_SCHEMA",
            format!(
                "Supported schema: {PROJECT_SCHEMA}; found {}",
                config.schema
            ),
        ));
    }
    if !valid_slug(&config.id)
        || config.title.trim().is_empty()
        || config.defaults.framerate == 0
        || config.defaults.framerate > 240
        || config.defaults.width == 0
        || config.defaults.height == 0
        || config.defaults.width > 8192
        || config.defaults.height > 8192
        || !config.defaults.width.is_multiple_of(2)
        || !config.defaults.height.is_multiple_of(2)
        || config.production.max_parallel_jobs == 0
        || config.production.max_parallel_jobs > 32
        || config.production.max_attempts_per_shot == 0
        || config.production.max_attempts_per_shot > 10
    {
        return Err(Error::new(
            2,
            "INVALID_CONFIG",
            "Invalid project ID, title, dimensions, frame rate, concurrency, or attempts",
        ));
    }
    if config.production.reference_policy != "approved-only"
        || !config.production.require_explicit_spend_approval
        || !config.production.require_approved_voices_for_dialogue
    {
        return Err(Error::new(
            2,
            "UNSAFE_POLICY",
            "v0.1 requires approved references/voices and explicit spending consent",
        ));
    }
    Ok(())
}

impl Project {
    pub fn open(start: &Path) -> Result<Self> {
        Self::load(&discover(start)?)
    }
    pub fn load(root: &Path) -> Result<Self> {
        let root = root.canonicalize()?;
        let config: ProjectConfig =
            toml::from_str(&fs::read_to_string(safe_join(&root, "nimo.toml")?)?)
                .map_err(|e| Error::new(2, "INVALID_CONFIG", e.to_string()))?;
        validate_config(&config)?;
        let mut project = Self {
            root,
            config,
            scenes: vec![],
            entities: vec![],
            diagnostics: vec![],
        };
        for (kind, dir) in [
            ("character", project.config.paths.characters.clone()),
            ("vehicle", project.config.paths.vehicles.clone()),
            ("location", project.config.paths.locations.clone()),
        ] {
            for path in sorted_dirs(&safe_join(&project.root, dir)?)? {
                let relative = path
                    .strip_prefix(&project.root)
                    .map_err(|_| Error::new(2, "UNSAFE_PATH", "Invalid entity path"))?
                    .to_path_buf();
                let doc = relative.join(format!("{kind}.md"));
                match read_document::<EntityMeta>(&project.root, &doc) {
                    Ok(document) => project.entities.push(Entity {
                        spatial: None,
                        kind: kind.into(),
                        directory: relative,
                        document,
                    }),
                    Err(error) => project.diagnostic("ERROR", &error.code, &error.message, doc),
                }
            }
        }
        safe_join(&project.root, &project.config.paths.canon)?;
        for index in 0..project.entities.len() {
            let entity = &project.entities[index];
            if entity.kind == "location" {
                match crate::spatial::load(
                    &project,
                    &entity.directory,
                    &entity.document.metadata.id,
                ) {
                    Ok(layout) => project.entities[index].spatial = layout,
                    Err(e) => project.diagnostic(
                        "ERROR",
                        &e.code,
                        &e.message,
                        entity.directory.join("spatial.yaml"),
                    ),
                }
            }
        }
        for path in sorted_dirs(&safe_join(&project.root, &project.config.paths.scenes)?)? {
            let relative = path
                .strip_prefix(&project.root)
                .map_err(|_| Error::new(2, "UNSAFE_PATH", "Invalid scene path"))?
                .to_path_buf();
            let doc = relative.join("scene.md");
            match read_document::<SceneMeta>(&project.root, &doc) {
                Ok(document) => {
                    let mut shots = vec![];
                    let shot_dir = safe_join(&project.root, relative.join("shots"))?;
                    if shot_dir.exists() {
                        let mut files =
                            fs::read_dir(shot_dir)?.collect::<std::io::Result<Vec<_>>>()?;
                        files.sort_by_key(|a| a.file_name());
                        for entry in files {
                            if entry.path().extension().is_some_and(|x| x == "md") {
                                let shot_path = relative.join("shots").join(entry.file_name());
                                match read_document::<ShotMeta>(&project.root, &shot_path) {
                                    Ok(shot) => shots.push(shot),
                                    Err(e) => {
                                        project.diagnostic("ERROR", &e.code, &e.message, shot_path)
                                    }
                                }
                            }
                        }
                    }
                    shots.sort_by_key(|shot| shot.metadata.order);
                    project.scenes.push(Scene {
                        document,
                        directory: relative,
                        shots,
                    });
                }
                Err(error) => project.diagnostic("ERROR", &error.code, &error.message, doc),
            }
        }
        project
            .scenes
            .sort_by(|a, b| a.document.metadata.id.cmp(&b.document.metadata.id));
        project.validate_links();
        Ok(project)
    }
    fn diagnostic(&mut self, severity: &str, code: &str, message: &str, path: PathBuf) {
        self.diagnostics.push(Diagnostic {
            severity: severity.into(),
            code: code.into(),
            message: message.into(),
            path,
            hint: None,
        });
    }
    fn validate_links(&mut self) {
        let mut diagnostics = vec![];
        let mut ids = BTreeSet::new();
        let mut paths = BTreeSet::new();
        let entity_ids = self
            .entities
            .iter()
            .map(|e| e.document.metadata.id.as_str())
            .collect::<BTreeSet<_>>();
        for entity in &self.entities {
            let id = &entity.document.metadata.id;
            if !valid_slug(id) || !ids.insert(id.to_lowercase()) {
                diagnostics.push((
                    "INVALID_ENTITY_ID",
                    format!("Invalid or duplicate entity ID {id}"),
                    entity.document.path.clone(),
                ));
            }
        }
        for scene in &self.scenes {
            let id = &scene.document.metadata.id;
            if !valid_scene_id(id)
                || !ids.insert(id.to_lowercase())
                || !scene.directory.file_name().is_some_and(|name| {
                    name.to_string_lossy().starts_with(&format!("{id}-")) || name == id.as_str()
                })
            {
                diagnostics.push((
                    "INVALID_SCENE_ID",
                    format!("Invalid, duplicate, or directory-mismatched scene ID {id}"),
                    scene.document.path.clone(),
                ));
            }
            let mut orders = BTreeSet::new();
            for shot in &scene.shots {
                let m = &shot.metadata;
                if let Err(e) = crate::spatial::resolve(self, scene, m) {
                    diagnostics.push(("INVALID_SPATIAL_LAYOUT", e.message, shot.path.clone()));
                }
                if !valid_shot_id(&m.id)
                    || m.scene_id != *id
                    || !m.id.starts_with(&format!("{id}-SH"))
                    || !ids.insert(m.id.to_lowercase())
                    || m.order == 0
                    || !orders.insert(m.order)
                    || !m.duration_seconds.is_finite()
                    || m.duration_seconds <= 0.0
                    || m.duration_seconds > 3600.0
                {
                    diagnostics.push((
                        "INVALID_SHOT",
                        format!("Invalid ID, scene, order, or duration for {}", m.id),
                        shot.path.clone(),
                    ));
                }
                for turn in &m.dialogue {
                    if !m.characters.contains(&turn.speaker)
                        || turn.text.trim().is_empty()
                        || turn
                            .offset_seconds
                            .is_some_and(|x| !x.is_finite() || x < 0.0 || x >= m.duration_seconds)
                    {
                        diagnostics.push((
                            "INVALID_DIALOGUE",
                            format!("Invalid speaker, text, or timing in {}", m.id),
                            shot.path.clone(),
                        ));
                    }
                }
                for reference in m
                    .characters
                    .iter()
                    .chain(m.vehicles.iter())
                    .chain(m.location.iter())
                    .chain(m.reference_requirements.iter().map(|r| &r.entity))
                {
                    if !entity_ids.contains(reference.as_str()) {
                        diagnostics.push((
                            "BROKEN_REFERENCE",
                            format!("Unknown entity {reference}"),
                            shot.path.clone(),
                        ));
                    }
                }
            }
            for reference in scene
                .document
                .metadata
                .characters
                .iter()
                .chain(scene.document.metadata.vehicles.iter())
                .chain(scene.document.metadata.location.iter())
            {
                if !entity_ids.contains(reference.as_str()) {
                    diagnostics.push((
                        "BROKEN_REFERENCE",
                        format!("Unknown entity {reference}"),
                        scene.document.path.clone(),
                    ));
                }
            }
            if scene
                .document
                .metadata
                .target_duration_seconds
                .is_some_and(|x| !x.is_finite() || x <= 0.0)
            {
                diagnostics.push((
                    "INVALID_DURATION",
                    "Scene duration must be positive".into(),
                    scene.document.path.clone(),
                ));
            }
        }
        for path in
            self.entities
                .iter()
                .map(|e| &e.document.path)
                .chain(self.scenes.iter().flat_map(|s| {
                    std::iter::once(&s.document.path).chain(s.shots.iter().map(|x| &x.path))
                }))
        {
            if !paths.insert(path.to_string_lossy().to_lowercase()) {
                diagnostics.push((
                    "CASE_COLLISION",
                    "Paths collide on a case-insensitive filesystem".into(),
                    path.clone(),
                ));
            }
        }
        for (code, message, path) in diagnostics {
            self.diagnostic("ERROR", code, &message, path);
        }
    }
    pub fn ensure_valid(&self) -> Result<()> {
        if self.diagnostics.iter().any(|d| d.severity == "ERROR") {
            Err(Error::new(
                2,
                "PROJECT_INVALID",
                "Fix project validation errors before this operation",
            )
            .context(json!({"diagnostics":self.diagnostics})))
        } else {
            Ok(())
        }
    }
    pub fn scene(&self, id: &str) -> Result<&Scene> {
        self.scenes
            .iter()
            .find(|s| s.document.metadata.id == id)
            .ok_or_else(|| Error::new(3, "SCENE_NOT_FOUND", format!("Scene {id} not found")))
    }
    pub fn shot(&self, id: &str) -> Result<(&Scene, &Document<ShotMeta>)> {
        for scene in &self.scenes {
            if let Some(shot) = scene.shots.iter().find(|s| s.metadata.id == id) {
                return Ok((scene, shot));
            }
        }
        Err(Error::new(
            3,
            "SHOT_NOT_FOUND",
            format!("Shot {id} not found"),
        ))
    }
    pub fn entity(&self, id: &str) -> Result<&Entity> {
        self.entities
            .iter()
            .find(|e| e.document.metadata.id == id)
            .ok_or_else(|| Error::new(3, "ENTITY_NOT_FOUND", format!("Entity {id} not found")))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn body_is_byte_preserved_and_unknown_fields_survive() {
        let input = "---\r\nid: hero\r\ntitle: Hero\r\ncustom: [one, two]\r\n---\r\n# Body\r\n\r\nKeep  spaces.\r\n";
        let doc: Document<EntityMeta> = parse_document(input, "hero.md".into()).unwrap();
        assert_eq!(doc.body.as_bytes(), b"# Body\r\n\r\nKeep  spaces.\r\n");
        let roundtrip: Document<EntityMeta> = parse_document(
            std::str::from_utf8(&document_bytes(&doc.metadata, &doc.body).unwrap()).unwrap(),
            "hero.md".into(),
        )
        .unwrap();
        assert_eq!(doc.body, roundtrip.body);
        assert_eq!(doc.metadata.extra, roundtrip.metadata.extra);
        assert!(
            parse_document::<EntityMeta>("---\nid: [bad]\ntitle: Hero\n---\n", "bad.md".into())
                .is_err()
        );
    }
    #[test]
    fn ids_are_not_human_slugs() {
        assert!(valid_scene_id("SC001"));
        assert!(!valid_scene_id("sc001"));
        assert!(valid_shot_id("SC1234-SH001"));
        assert!(!valid_shot_id("SC001-SH1"));
    }
}
