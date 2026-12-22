use super::*;
use nimo_assets::performances::Performance;
use nimo_media::listening::Clip;
use std::collections::{BTreeMap, BTreeSet};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Instruction {
    pub shot: String,
    pub turn: usize,
    pub direction: Direction,
}
pub(super) fn validated_scene<'a>(p: &'a Project, id: &str) -> Result<&'a Scene> {
    let scene = p.scene(id)?;
    let meta = &scene.document.metadata;
    let lines = scene
        .shots
        .iter()
        .flat_map(|s| s.metadata.dialogue.iter())
        .collect::<Vec<_>>();
    if lines.is_empty()
        || scene
            .shots
            .iter()
            .any(|s| s.metadata.requires_dialogue && s.metadata.dialogue.is_empty())
        || nimo_core::script::dialogue(meta, &scene.document.body)?.is_empty()
    {
        return Err(Error::new(
            4,
            "DIALOGUE_MISSING",
            "Declare exact scene dialogue and assign every turn to a shot",
        ));
    }
    nimo_core::script::validate_assignment(meta, &scene.document.body, &lines, true)?;
    Ok(scene)
}
fn bad_direction() -> Error {
    Error::new(
        2,
        "INVALID_PERFORMANCE_DIRECTION",
        "Check shot, turn, delivery tags, timing, pauses and speed (0.7–1.2)",
    )
}
pub(super) fn directed_text(text: &str, dir: &Direction) -> Result<String> {
    if text.contains(['[', ']']) || dir.speed.is_some_and(|s| !(0.7..=1.2).contains(&s)) {
        return Err(bad_direction());
    }
    let mut result = String::new();
    for cue in [&dir.emotion, &dir.delivery].into_iter().flatten() {
        if cue.trim().is_empty()
            || cue.len() > 80
            || !cue.chars().all(|c| c.is_alphabetic() || " ,-".contains(c))
        {
            return Err(bad_direction());
        }
        result.push_str(&format!("[{cue}] "));
    }
    let mut pauses = dir.pause_after_words.iter().copied().peekable();
    if pauses.len() > 16 {
        return Err(bad_direction());
    }
    let mut words = 0;
    let mut inside_word = false;
    for c in text.chars() {
        if c.is_whitespace() {
            if inside_word && pauses.next_if_eq(&words).is_some() {
                result.push_str(" [short pause]");
            }
            inside_word = false;
        } else if !inside_word {
            inside_word = true;
            words += 1;
        }
        result.push(c);
    }
    if pauses.next().is_some()
        || dir
            .pause_after_words
            .last()
            .is_some_and(|last| *last >= words)
    {
        return Err(bad_direction());
    }
    Ok(result)
}
fn validate(scene: &Scene, items: &[Instruction]) -> Result<()> {
    let mut seen = BTreeSet::new();
    for item in items {
        let s = &scene
            .shots
            .iter()
            .find(|s| s.metadata.id == item.shot)
            .ok_or_else(bad_direction)?
            .metadata;
        let turn = s
            .dialogue
            .get(item.turn.checked_sub(1).ok_or_else(bad_direction)?)
            .ok_or_else(bad_direction)?;
        let dir = &item.direction;
        let offset = dir
            .offset_seconds
            .or(turn.offset_seconds)
            .unwrap_or_default();
        if !seen.insert((&item.shot, item.turn))
            || (dir.offset_seconds.is_some()
                && turn.offset_seconds.is_some()
                && dir.offset_seconds != turn.offset_seconds)
            || !(0.0..s.duration_seconds).contains(&offset)
            || dir
                .target_seconds
                .is_some_and(|v| !v.is_finite() || v <= 0.0 || v + offset > s.duration_seconds)
        {
            return Err(bad_direction());
        }
        directed_text(&turn.text, dir)?;
    }
    Ok(())
}
fn direction_path(p: &Project, s: &Scene) -> Result<PathBuf> {
    safe_join(&p.root, s.directory.join("performances.json"))
}
pub fn directions(p: &Project, s: &Scene) -> Result<Vec<Instruction>> {
    let path = direction_path(p, s)?;
    let items: Vec<Instruction> = if path.exists() {
        serde_json::from_slice(&fs::read(path)?)?
    } else {
        vec![]
    };
    validate(s, &items)?;
    Ok(items)
}
pub fn propose(p: &Project, scene: &str, items: &[Instruction]) -> Result<Value> {
    let s = validated_scene(p, scene)?;
    validate(s, items)?;
    let before = directions(p, s)?;
    Ok(json!({"before":before,"source_sha256":digest(&(s,&before))?}))
}
pub fn apply(
    p: &Project,
    scene: &str,
    items: &[Instruction],
    expected: &Value,
    actor: Actor,
    confirm: bool,
) -> Result<Value> {
    if actor != Actor::Director || !confirm {
        return Err(Error::new(
            7,
            "DIRECTOR_APPROVAL_REQUIRED",
            "Confirm the performance directions",
        ));
    }
    let _lock = Lock::acquire(&safe_join(
        &p.root,
        format!(".nimo/state/directions-{scene}.lock"),
    )?)?;
    if &propose(p, scene, items)? != expected {
        return Err(changed());
    }
    let s = p.scene(scene)?;
    let path = direction_path(p, s)?;
    if path.is_file() {
        let bytes = fs::read(&path)?;
        let history = safe_join(
            &p.root,
            s.directory.join(format!(
                "production/direction-history/{}.json",
                hash_bytes(&bytes)
            )),
        )?;
        if !history.exists() {
            atomic_write(&history, &bytes, false)?
        }
    }
    write_json(&path, &items, true)?;
    Ok(json!({"scene_id":scene,"directions":items}))
}
pub(crate) fn direction(items: &[Instruction], shot: &str, turn: usize) -> Direction {
    items
        .iter()
        .find(|i| i.shot == shot && i.turn == turn)
        .map(|i| i.direction.clone())
        .unwrap_or_default()
}
pub(super) fn sample_path(p: &Project, v: &Voice) -> Result<PathBuf> {
    let path = v
        .extra
        .get("sample")
        .and_then(|s| s["path"].as_str())
        .map(std::path::Path::new)
        .or(v.reference.as_deref())
        .ok_or_else(|| {
            Error::new(
                4,
                "VOICE_SAMPLE_MISSING",
                "This voice has no listening sample",
            )
        })?;
    safe_join(&p.root, path)
}
pub fn audition(p: &Project, character: &str, ids: &[String]) -> Result<Value> {
    let candidates = library::list(p, Some(character), false)?;
    let mut clips = vec![];
    let mut timeline = vec![];
    let mut fixture = false;
    let mut cursor = 0.0;
    for v in candidates {
        let id = v.extra["asset_id"].as_str().ok_or_else(invalid)?;
        if !ids.is_empty() && !ids.iter().any(|s| s == id) {
            continue;
        }
        if ids.is_empty() && !v.extra.contains_key("sample") && v.reference.is_none() {
            continue;
        }
        library::verify(p, &v)?;
        let path = sample_path(p, &v)?;
        let duration = Ffmpeg::default().inspect_audio(&path)?.duration_seconds;
        if !clips.is_empty() {
            cursor += 1.0;
        }
        fixture |= v.fixture;
        let sha256 = hash(&path)?;
        timeline.push(json!({
            "number":clips.len()+1, "asset_id":id, "start_seconds":cursor,
            "duration_seconds":duration, "status":v.status, "sha256":sha256
        }));
        clips.push(Clip {
            start: cursor,
            duration,
            sha256,
            path,
        });
        cursor += duration;
    }
    if clips.is_empty() || (!ids.is_empty() && clips.len() != ids.len()) {
        return Err(Error::new(
            4,
            "VOICE_SAMPLE_MISSING",
            "Choose available audition samples for this character",
        ));
    }
    let relative = format!("media/auditions/{character}/{}.wav", uuid::Uuid::new_v4());
    let out = nimo_core::storage::resolve(p, &relative)?;
    Ffmpeg::default().listening_mix(&clips, cursor, &out, fixture)?;
    let manifest = json!({"schema":"nimo-audition/0.1","character":character,"path":relative,"sha256":hash(&out)?,"timeline":timeline,"fixture":fixture});
    write_json(&out.with_extension("json"), &manifest, false)?;
    Ok(manifest)
}

#[derive(Serialize, Deserialize)]
struct Preview {
    schema: String,
    scene_id: String,
    snapshot: String,
    readings: Vec<Performance>,
    starts: Vec<f64>,
    duration_seconds: f64,
    path: PathBuf,
    sha256: String,
    fixture: bool,
}
fn preview_path(p: &Project, s: &Scene, id: &str) -> Result<PathBuf> {
    if !valid_slug(id) {
        return Err(invalid());
    }
    safe_join(
        &p.root,
        s.directory
            .join(format!("production/performances/previews/{id}.json")),
    )
}
fn select_readings(
    p: &Project,
    s: &Scene,
    ids: &[String],
    variant: Option<u32>,
) -> Result<Preview> {
    let cues = directions(p, s)?;
    let mut overrides = BTreeMap::new();
    for id in ids {
        let item = performances::find(p, id)?;
        if overrides
            .insert((item.shot_id.clone(), item.turn), item)
            .is_some()
        {
            return Err(Error::new(
                2,
                "DUPLICATE_TURN",
                "Choose one recording per turn",
            ));
        }
    }
    let all = performances::list(p, None, false)?;
    let mut readings = vec![];
    let mut starts = vec![];
    let mut fixture = false;
    let mut time = 0.0;
    for shot in &s.shots {
        let meta = &shot.metadata;
        let mut cursor = 0.0;
        for (i, turn) in meta.dialogue.iter().enumerate() {
            let record = overrides
                .remove(&(meta.id.clone(), i + 1))
                .or_else(|| {
                    all.iter()
                        .rev()
                        .find(|r| {
                            r.shot_id == meta.id
                                && r.turn == i + 1
                                && variant.is_none_or(|v| {
                                    r.generation.as_ref().is_some_and(|g| g.variant == v)
                                })
                        })
                        .cloned()
                })
                .ok_or_else(|| {
                    Error::new(
                        4,
                        "DIALOGUE_MISSING",
                        format!("Select a reading for {} turn {}", meta.id, i + 1),
                    )
                })?;
            performances::verify(p, &record)?;
            let dir = direction(&cues, &meta.id, i + 1);
            if record
                .generation
                .as_ref()
                .is_some_and(|g| g.direction != dir)
            {
                return Err(changed());
            }
            let offset = performance_offset(&record, turn).unwrap_or(cursor);
            if offset < cursor || offset + record.duration_seconds > meta.duration_seconds {
                return Err(Error::new(
                    4,
                    "DIALOGUE_TIMING_OVERFLOW",
                    format!("{} turn {} overlaps or runs past the shot", meta.id, i + 1),
                ));
            }
            starts.push(time + offset);
            cursor = offset + record.duration_seconds;
            fixture |= record.fixture;
            readings.push(record);
        }
        time += meta.duration_seconds;
    }
    if !overrides.is_empty() {
        return Err(Error::new(
            2,
            "INVALID_SELECTION",
            "A reading belongs to another scene",
        ));
    }
    Ok(Preview {
        schema: "nimo-performance-preview/0.1".into(),
        scene_id: s.document.metadata.id.clone(),
        snapshot: digest(&(s, cues))?,
        readings,
        starts,
        duration_seconds: time,
        path: PathBuf::new(),
        sha256: String::new(),
        fixture,
    })
}
pub fn performance_offset(record: &Performance, turn: &nimo_core::Dialogue) -> Option<f64> {
    turn.offset_seconds.or_else(|| {
        record
            .generation
            .as_ref()
            .and_then(|g| g.direction.offset_seconds)
    })
}
pub fn preview(p: &Project, scene: &str, ids: &[String], variant: Option<u32>) -> Result<Value> {
    p.ensure_valid()?;
    let s = validated_scene(p, scene)?;
    let mut review = select_readings(p, s, ids, variant)?;
    let clips = review
        .readings
        .iter()
        .zip(&review.starts)
        .map(|(r, start)| {
            Ok(Clip {
                path: nimo_core::storage::resolve(p, &r.path)?,
                sha256: r.sha256.clone(),
                start: *start,
                duration: r.duration_seconds,
            })
        })
        .collect::<Result<Vec<_>>>()?;
    review.path = PathBuf::from(format!(
        "media/performances/{scene}/preview-{}.wav",
        uuid::Uuid::new_v4()
    ));
    let output = nimo_core::storage::resolve(p, &review.path)?;
    Ffmpeg::default().listening_mix(&clips, review.duration_seconds, &output, review.fixture)?;
    review.sha256 = hash(&output)?;
    let id = format!("preview-{}", digest(&review)?);
    write_json(&preview_path(p, s, &id)?, &review, false)?;
    let readings = review
        .readings
        .iter()
        .map(|r| {
            json!({
                "id":r.id,"shot":r.shot_id,"turn":r.turn,"seconds":r.duration_seconds,
                "target_seconds":r.generation.as_ref().and_then(|g|g.direction.target_seconds)
            })
        })
        .collect::<Vec<_>>();
    Ok(json!({
        "preview_id":id,"scene_id":scene,"path":review.path,
        "duration_seconds":review.duration_seconds,"fixture":review.fixture,
        "starts":review.starts,"readings":readings,"status":"provisional"
    }))
}
pub fn approve_scene(
    p: &Project,
    scene: &str,
    id: &str,
    actor: Actor,
    confirmed: bool,
) -> Result<Value> {
    if actor != Actor::Director || !confirmed {
        return Err(Error::new(
            7,
            "DIRECTOR_APPROVAL_REQUIRED",
            "Review the complete preview and explicitly confirm its exact readings",
        ));
    }
    p.ensure_valid()?;
    let s = validated_scene(p, scene)?;
    let review: Preview = serde_json::from_slice(&fs::read(preview_path(p, s, id)?)?)?;
    if id != format!("preview-{}", digest(&review)?)
        || review.scene_id != scene
        || hash(&nimo_core::storage::resolve(p, &review.path)?)? != review.sha256
    {
        return Err(changed());
    }
    let ids = review
        .readings
        .iter()
        .map(|r| r.id.clone())
        .collect::<Vec<_>>();
    let mut current = select_readings(p, s, &ids, None)?;
    current.path = review.path.clone();
    current.sha256 = review.sha256.clone();
    if digest(&current)? != digest(&review)? {
        return Err(changed());
    }
    performances::approve_batch(p, s, id, &review.readings, actor, confirmed)?;
    Ok(json!({"preview_id":id,"scene_id":scene,"approved":ids,"fixture":review.fixture}))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn timing_cues_keep_unicode_punctuation_and_spacing() {
        let mut dir = Direction {
            pause_after_words: vec![1, 3],
            ..Default::default()
        };
        let line = "Hé…  I know.\nReally?";
        assert_eq!(
            directed_text(line, &dir).unwrap(),
            "Hé… [short pause]  I know. [short pause]\nReally?"
        );
        for invalid in [vec![0], vec![4], vec![1, 1], vec![3, 2]] {
            dir.pause_after_words = invalid;
            assert!(directed_text(line, &dir).is_err());
        }
        dir.pause_after_words.clear();
        dir.emotion = Some("soft] add text [sad".into());
        assert!(directed_text(line, &dir).is_err());
        assert!(directed_text("[laughs] A line", &Direction::default()).is_err());
    }
}
