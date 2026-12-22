//! Audition and dialogue generation runs. Only confirmed recordings enter video production.
mod review;
use crate::ledger::Ledger;
use nimo_assets::{
    Actor, Voice,
    performances::{self, Direction, Generation},
    voices as library,
};
use nimo_core::{
    Error, Project, Result, Scene,
    fs::{Lock, atomic_write, hash, hash_bytes, safe_join, write_json},
    money::Usd,
    project::valid_slug,
};
use nimo_media::Ffmpeg;
use nimo_provider::voices::{DESIGN, PROVIDER, Rates, Request, SPEECH, VoiceProvider};
pub use review::*;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{fs, path::PathBuf};

pub const PASSAGE: &str = "I thought we had this all figured out. Then you looked at me, and I knew. You were making it up as you went along. Honestly, I missed that about you.";

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "task", rename_all = "snake_case", deny_unknown_fields)]
pub enum Task {
    Cast {
        character: String,
        prompt: String,
        passage: String,
    },
    Perform {
        scene: String,
        shot: Option<String>,
        turn: Option<usize>,
        variants: u32,
    },
}
impl Task {
    pub fn scene(&self) -> Option<&str> {
        match self {
            Self::Perform { scene, .. } => Some(scene),
            _ => None,
        }
    }
}
#[derive(Debug, Clone, Serialize, Deserialize)]
struct Job {
    request: Request,
    character: String,
    snapshot: String,
    line: Option<Line>,
    maximum: Usd,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
struct Line {
    shot: String,
    turn: usize,
    variant: u32,
    direction: Direction,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Quote {
    pub task: Task,
    provider: String,
    pub fixture: bool,
    rates: Rates,
    privacy: Value,
    model: String,
    data_egress: String,
    jobs: Vec<Job>,
    pub maximum_usd: Usd,
    pub budget_usd: Option<Usd>,
    pub plan_hash: String,
}
fn digest(data: &impl Serialize) -> Result<String> {
    Ok(hash_bytes(&serde_json::to_vec(data)?))
}
fn changed() -> Error {
    Error::new(
        7,
        "AUTHORIZED_PLAN_CHANGED",
        "Voice, direction, script, price or approved inputs changed. Review a new quote",
    )
}
fn invalid() -> Error {
    Error::new(
        2,
        "INVALID_VOICE_RUN",
        "Invalid voice run or result metadata",
    )
}
fn policy(project: &Project) -> Result<Value> {
    let config = nimo_core::config::effective(Some(project))?;
    let val = |k: &str| config.get(k).and_then(|v| v.get("value"));
    if val("privacy.zdr").is_some_and(|v| v != false)
        || val("privacy.data_collection").is_some_and(|v| v != "allow")
        || val("providers.ignore").is_some_and(|v| {
            v.as_array().is_none_or(|a| {
                a.iter().any(|item| {
                    item.as_str()
                        .is_none_or(|s| !valid_slug(s) || s == PROVIDER)
                })
            })
        })
    {
        return Err(Error::new(
            4,
            "VOICE_PRIVACY_UNVERIFIED",
            "ElevenLabs cannot satisfy the configured exclusion, data collection or retention requirements",
        ));
    }
    Ok(
        json!({"zdr":val("privacy.zdr"),"data_collection":val("privacy.data_collection"),"ignore":val("providers.ignore")}),
    )
}
fn identity(project: &Project, character: &str) -> Result<String> {
    let entity = project.entity(character)?;
    if entity.kind != "character" {
        return Err(Error::new(
            2,
            "INVALID_VOICE_ENTITY",
            "Casting requires a character",
        ));
    }
    digest(&(&entity.document, &project.config.defaults.language))
}
fn line_snapshot(project: &Project, line: &Line, voice: &Voice) -> Result<String> {
    digest(&(
        performances::script(project, &line.shot, line.turn)?,
        voice,
        &line.direction,
    ))
}
fn authorized_voice(project: &Project, speaker: &str, fixture: bool) -> Result<Voice> {
    let v = nimo_assets::voice(project, speaker)?;
    library::verify(project, &v)?;
    if v.status != "approved"
        || !matches!(
            v.rights.as_str(),
            "original-fiction" | "licensed" | "consented"
        )
        || (v.fixture && !fixture)
    {
        return Err(Error::new(
            4,
            "VOICE_UNAPPROVED",
            "Approve a rights-cleared character voice before generation",
        ));
    }
    if v.extra.get("synthesis_backend") != Some(&json!(PROVIDER))
        || v.extra.get("source_provider") != Some(&json!(PROVIDER))
        || v.model != SPEECH
        || v.voice.is_none()
        || v.reference.is_some()
    {
        return Err(Error::new(
            4,
            "VOICE_BACKEND_UNCONFIGURED",
            "Approve a designed ElevenLabs identity with the supported speech model",
        ));
    }
    let asset = v
        .extra
        .get("asset_id")
        .and_then(Value::as_str)
        .ok_or_else(changed)?;
    if digest(&library::find(project, asset)?)? != digest(&v)? {
        return Err(changed());
    }
    Ok(v)
}
pub fn quote(
    project: &Project,
    task: &Task,
    provider: &dyn VoiceProvider,
    budget: Option<Usd>,
) -> Result<Quote> {
    project.ensure_valid()?;
    let privacy = policy(project)?;
    if provider.name() != PROVIDER {
        return Err(invalid());
    }
    if !Ffmpeg::default().available() {
        return Err(Error::new(
            4,
            "FFMPEG_MISSING",
            "Install FFmpeg and ffprobe",
        ));
    }
    let mut jobs = vec![];
    match task {
        Task::Cast {
            character,
            prompt,
            passage,
        } => {
            jobs.push(Job {
                character: character.clone(),
                request: Request::Design {
                    description: prompt.clone(),
                    passage: passage.clone(),
                },
                snapshot: identity(project, character)?,
                line: None,
                maximum: Usd(0),
            });
        }
        Task::Perform {
            scene,
            shot,
            turn,
            variants,
        } => {
            if !(1..=10).contains(variants) || turn.is_some() && shot.is_none() {
                return Err(Error::new(
                    2,
                    "INVALID_SELECTION",
                    "Specify 1–10 variants and a shot for a turn selection",
                ));
            }
            let scene = validated_scene(project, scene)?;
            let directions = directions(project, scene)?;
            for s in &scene.shots {
                let id = &s.metadata.id;
                if shot.as_ref().is_some_and(|x| x != id) {
                    continue;
                }
                for (idx, t) in s.metadata.dialogue.iter().enumerate() {
                    let i = idx + 1;
                    if turn.is_some_and(|n| n != i) {
                        continue;
                    }
                    let voice = authorized_voice(project, &t.speaker, provider.fixture())?;
                    let dir = direction(&directions, id, i);
                    let request = Request::Speech {
                        voice: voice.voice.clone().ok_or_else(changed)?,
                        text: directed_text(&t.text, &dir)?,
                        speed: dir.speed.unwrap_or(1.0),
                        language: voice
                            .language
                            .split('-')
                            .next()
                            .unwrap_or_default()
                            .to_lowercase(),
                    };
                    for variant in 1..=*variants {
                        let line = Line {
                            shot: id.clone(),
                            turn: i,
                            variant,
                            direction: dir.clone(),
                        };
                        jobs.push(Job {
                            character: t.speaker.clone(),
                            snapshot: line_snapshot(project, &line, &voice)?,
                            line: Some(line),
                            request: request.clone(),
                            maximum: Usd(0),
                        });
                    }
                }
            }
        }
    }
    if jobs.is_empty() {
        return Err(Error::new(
            4,
            "DIALOGUE_MISSING",
            "No matching scripted dialogue turns",
        ));
    }
    for job in &jobs {
        job.request.validate()?;
    }
    let rates = provider.rates()?;
    let mut total = Usd(0);
    for job in &mut jobs {
        job.maximum = rates.bound(&job.request)?;
        total = total.plus(job.maximum)?;
    }
    if budget.is_some_and(|cap| cap < total) {
        return Err(
            Error::new(6, "BUDGET_INSUFFICIENT", "Voice quote exceeds the cap")
                .context(json!({"maximum_usd":total})),
        );
    }
    let casting = matches!(task, Task::Cast { .. });
    let data_egress = if casting {
        "ElevenLabs receives the description and audition passage. Saving a chosen preview consumes a voice slot."
    } else {
        "ElevenLabs receives the approved voice ID and directed script for each reading."
    };
    let mut result = Quote {
        task: task.clone(),
        provider: provider.name().into(),
        fixture: provider.fixture(),
        rates,
        privacy,
        model: if casting { DESIGN } else { SPEECH }.into(),
        data_egress: data_egress.into(),
        jobs,
        maximum_usd: total,
        budget_usd: budget,
        plan_hash: String::new(),
    };
    result.plan_hash = digest(&(project.config.id.clone(), &result))?;
    Ok(result)
}

#[derive(Debug, Serialize, Deserialize)]
struct Receipt {
    preview: Option<String>,
    sha256: String,
    asset_id: Option<String>,
}
#[derive(Debug, Serialize, Deserialize)]
struct Step {
    operation: String,
    request_id: Option<String>,
    character_cost: Option<u64>,
    results: Vec<Receipt>,
}
#[derive(Debug, Serialize, Deserialize)]
pub struct Run {
    schema: String,
    created_at: String,
    pub id: String,
    pub parent_operation_id: Option<String>,
    pub quote: Quote,
    pub ledger: Ledger,
    pub state: String,
    steps: Vec<Step>,
}
impl Run {
    pub fn summary(&self) -> Value {
        let operations = self
            .steps
            .iter()
            .map(|step| {
                let assets = step
                    .results
                    .iter()
                    .filter_map(|a| a.asset_id.as_ref())
                    .collect::<Vec<_>>();
                json!({
                    "operation_id":step.operation,"request_id":step.request_id,
                    "character_cost":step.character_cost,"assets":assets
                })
            })
            .collect::<Vec<_>>();
        json!({
            "id":self.id,"created_at":self.created_at,"parent_operation_id":self.parent_operation_id,
            "scene_id":self.quote.task.scene(),"fixture":self.quote.fixture,"state":self.state,
            "provider":self.quote.provider,"model":self.quote.model,"plan_hash":self.quote.plan_hash,
            "ledger":self.ledger,"operations":operations
        })
    }
    fn persist(&self, p: &Project) -> Result<()> {
        write_json(&run_path(p, &self.id)?, self, true)
    }
}
fn run_path(p: &Project, id: &str) -> Result<PathBuf> {
    if !valid_slug(id) {
        return Err(invalid());
    }
    safe_join(&p.root, format!("production/voice-runs/{id}.json"))
}
fn read_run(p: &Project, id: &str) -> Result<Run> {
    let run: Run = serde_json::from_slice(&fs::read(run_path(p, id)?)?)?;
    let mut quote = run.quote.clone();
    let expected = std::mem::take(&mut quote.plan_hash);
    if run.schema != "nimo-voice-run/0.1"
        || run.id != id
        || digest(&(p.config.id.clone(), quote))? != expected
        || run.steps.len() > run.quote.jobs.len()
    {
        return Err(invalid());
    }
    Ok(run)
}
pub fn runs(p: &Project) -> Result<Vec<Run>> {
    let root = safe_join(&p.root, "production/voice-runs")?;
    let mut results = vec![];
    if root.is_dir() {
        for item in fs::read_dir(root)? {
            let file = item?.path();
            if file.extension().is_some_and(|s| s == "json") {
                results.push(read_run(
                    p,
                    file.file_stem()
                        .and_then(|s| s.to_str())
                        .ok_or_else(invalid)?,
                )?)
            }
        }
    }
    results.sort_by(|a, b| a.created_at.cmp(&b.created_at));
    Ok(results)
}
fn result_path(p: &Project, id: &str, index: usize, n: usize) -> Result<PathBuf> {
    safe_join(
        &p.root,
        format!(".nimo/state/voice-results/{id}/{index}-{n}.mp3"),
    )
}
fn ensure_snapshot(p: &Project, job: &Job, fixture: bool) -> Result<()> {
    let current = if let Some(line) = &job.line {
        let (scene, _) = p.shot(&line.shot)?;
        validated_scene(p, &scene.document.metadata.id)?;
        if direction(&directions(p, scene)?, &line.shot, line.turn) != line.direction {
            return Err(changed());
        }
        line_snapshot(p, line, &authorized_voice(p, &job.character, fixture)?)?
    } else {
        identity(p, &job.character)?
    };
    if current != job.snapshot {
        return Err(changed());
    }
    Ok(())
}
fn register(p: &Project, run: &mut Run, index: usize) -> Result<()> {
    let job = &run.quote.jobs[index];
    let step = &mut run.steps[index];
    let fixture = run.quote.fixture;
    for (n, item) in step.results.iter_mut().enumerate() {
        if item.asset_id.is_some() {
            continue;
        }
        ensure_snapshot(p, job, fixture)?;
        let path = result_path(p, &run.id, index, n)?;
        if hash(&path)? != item.sha256 || Ffmpeg::default().inspect_audio(&path)?.codec != "mp3" {
            return Err(invalid());
        }
        let id = match (&job.request, &job.line) {
            (
                Request::Design {
                    description,
                    passage,
                },
                None,
            ) => {
                let info = json!({"run_id":run.id,"index":n,"model":DESIGN,"description":description,"preview_sha256":hash_bytes(item.preview.as_ref().ok_or_else(invalid)?.as_bytes())});
                let voice = library::register(
                    p,
                    &job.character,
                    library::ImportOptions {
                        file: Some(&path),
                        provider: PROVIDER,
                        model: Some(SPEECH),
                        voice_id: None,
                        rights: "original-fiction",
                        transcript: Some(passage),
                        fixture,
                    },
                    Some(info),
                )?;
                voice.extra["asset_id"]
                    .as_str()
                    .ok_or_else(invalid)?
                    .to_owned()
            }
            (Request::Speech { voice, .. }, Some(line)) => {
                let g = Generation {
                    run_id: run.id.clone(),
                    operation_id: step.operation.clone(),
                    variant: line.variant,
                    provider: run.quote.provider.clone(),
                    model: run.quote.model.clone(),
                    voice_id: voice.clone(),
                    direction: line.direction.clone(),
                    request_sha256: digest(&job.request)?,
                };
                performances::register(
                    p,
                    &line.shot,
                    line.turn,
                    &path,
                    &nimo_assets::voice(p, &job.character)?.rights,
                    fixture,
                    Some(g),
                )?
                .id
            }
            _ => return Err(invalid()),
        };
        item.asset_id = Some(id);
    }
    if !run.ledger.overrun
        && run.steps.len() == run.quote.jobs.len()
        && run
            .steps
            .iter()
            .all(|s| !s.results.is_empty() && s.results.iter().all(|r| r.asset_id.is_some()))
    {
        run.state = "completed".into();
    }
    run.persist(p)
}
pub fn recover(p: &Project, id: &str) -> Result<Value> {
    if !valid_slug(id) {
        return Err(invalid());
    }
    let _lock = Lock::acquire(&safe_join(&p.root, format!(".nimo/state/{id}.lock"))?)?;
    let mut run = read_run(p, id)?;
    if run.steps.iter().any(|step| step.results.is_empty()) {
        return Err(Error::new(
            4,
            "VOICE_RESULT_UNAVAILABLE",
            "No received audio for this submission. Reconcile the request before authorizing a new purchase",
        ));
    }
    for index in 0..run.steps.len() {
        register(p, &mut run, index)?;
    }
    Ok(run.summary())
}
pub async fn generate(
    p: &Project,
    authorized: &Quote,
    approved: bool,
    parent: Option<String>,
    provider: &dyn VoiceProvider,
) -> Result<Run> {
    if !approved {
        return Err(Error::new(
            6,
            "SPEND_APPROVAL_REQUIRED",
            "Explicit voice generation consent required",
        ));
    }
    let ledger = Ledger::new(
        authorized
            .budget_usd
            .ok_or_else(|| Error::new(6, "BUDGET_REQUIRED", "Supply an explicit USD cap"))?,
    )?;
    let q = quote(p, &authorized.task, provider, authorized.budget_usd)?;
    if q.plan_hash != authorized.plan_hash {
        return Err(changed());
    }
    let requests = q.jobs.iter().map(|j| j.request.clone()).collect::<Vec<_>>();
    provider.check(&q.rates.tier, &requests).await?;
    let id = format!("voice-run-{}", uuid::Uuid::new_v4());
    let _lock = Lock::acquire(&safe_join(&p.root, format!(".nimo/state/{id}.lock"))?)?;
    let mut run = Run {
        schema: "nimo-voice-run/0.1".into(),
        created_at: chrono::Utc::now().to_rfc3339(),
        id,
        parent_operation_id: parent,
        quote: q,
        state: "planned".into(),
        ledger,
        steps: vec![],
    };
    for (i, request) in requests.iter().enumerate() {
        let mut current = Project::load(&p.root)?;
        nimo_core::config::apply_effective(&mut current)?;
        current.ensure_valid()?;
        if policy(&current)? != run.quote.privacy
            || run.quote.rates.bound(request)? != run.quote.jobs[i].maximum
        {
            return Err(changed());
        }
        ensure_snapshot(&current, &run.quote.jobs[i], run.quote.fixture)?;
        nimo_core::storage::ensure_capacity(&current.root, 96 * 1024 * 1024)?;
        if matches!(request, Request::Speech { .. }) {
            nimo_core::storage::ensure_capacity(
                &nimo_core::storage::root(&current)?,
                15 * 1024 * 1024,
            )?;
        }
        let operation = run.ledger.reserve("voice", run.quote.jobs[i].maximum)?;
        run.steps.push(Step {
            operation: operation.clone(),
            request_id: None,
            character_cost: None,
            results: vec![],
        });
        run.state = "submission_intent".into();
        run.persist(p)?;
        let output = match provider.generate(request).await {
            Ok(output) => output,
            Err(e) => {
                run.state = if e.code == "PROVIDER_HTTP" {
                    "failed"
                } else {
                    "submission_uncertain"
                }
                .into();
                run.ledger.state(&operation, "unknown")?;
                run.persist(p)?;
                return Err(
                    e.context(json!({"voice_run_id":run.id,"automatic_resubmission":false}))
                );
            }
        };
        let step = &mut run.steps[i];
        step.request_id = output.request_id;
        step.character_cost = output.character_cost;
        for (n, sample) in output.samples.iter().enumerate() {
            atomic_write(&result_path(p, &run.id, i, n)?, &sample.bytes, false)?;
            step.results.push(Receipt {
                preview: sample.preview.clone(),
                sha256: hash_bytes(&sample.bytes),
                asset_id: None,
            });
        }
        run.ledger.reconcile(&operation, None)?;
        // A larger debit invalidates the remaining quote, even when dollar usage is unknown.
        let units = match request {
            Request::Design { passage, .. } => passage.len(),
            Request::Speech { text, .. } => text.len(),
        };
        if output.character_cost.is_some_and(|n| n > units as u64) {
            run.state = "usage_exceeds_bound".into();
            run.ledger.overrun = true;
            run.persist(p)?;
            return Err(Error::new(6,"VOICE_USAGE_OVERRUN","Reported character cost exceeded the quoted units. Review billing before further purchases").context(json!({"voice_run_id":run.id})));
        }
        run.state = "received".into();
        run.persist(p)?;
        let mut current = Project::load(&p.root)?;
        nimo_core::config::apply_effective(&mut current)?;
        register(&current, &mut run, i).map_err(|e| {
            e.context(json!({"voice_run_id":run.id,"automatic_resubmission":false}))
        })?;
    }
    Ok(run)
}

pub async fn approve_voice(
    p: &Project,
    asset: &str,
    actor: Actor,
    confirmed: bool,
    provider: &dyn VoiceProvider,
) -> Result<Voice> {
    if !confirmed || actor != Actor::Director {
        return Err(Error::new(
            7,
            "DIRECTOR_APPROVAL_REQUIRED",
            "Confirm the chosen audition and saving it in your provider library",
        ));
    }
    let candidate = library::find(p, asset)?;
    if candidate.status == "approved" || !candidate.extra.contains_key("design") {
        return library::approve(p, asset, actor, confirmed);
    }
    policy(p)?;
    let _lock = Lock::acquire(&safe_join(
        &p.root,
        format!(".nimo/state/save-{asset}.lock"),
    )?)?;
    library::verify(p, &candidate)?;
    let design = &candidate.extra["design"];
    let run = read_run(p, design["run_id"].as_str().ok_or_else(invalid)?)?;
    let index = design["index"].as_u64().ok_or_else(invalid)? as usize;
    let receipt = run
        .steps
        .first()
        .and_then(|step| step.results.get(index))
        .ok_or_else(invalid)?;
    let Task::Cast {
        character,
        prompt,
        passage,
    } = &run.quote.task
    else {
        return Err(invalid());
    };
    let preview = receipt.preview.as_deref().ok_or_else(invalid)?;
    if provider.name() != run.quote.provider
        || provider.fixture() != candidate.fixture
        || candidate.fixture != run.quote.fixture
        || character != &candidate.character_id
        || receipt.asset_id.as_deref() != Some(asset)
        || design["description"] != *prompt
        || design["preview_sha256"] != hash_bytes(preview.as_bytes())
        || candidate.extra["sample"]["sha256"] != receipt.sha256
        || candidate.extra["reference_transcript"] != *passage
        || candidate.rights != "original-fiction"
        || candidate.model != SPEECH
        || candidate.status != "candidate"
        || candidate.voice.is_some()
        || candidate.reference.is_some()
        || candidate.extra["synthesis_backend"] != PROVIDER
        || candidate.extra["source_provider"] != PROVIDER
    {
        return Err(changed());
    }
    Ffmpeg::default().inspect_audio(&sample_path(p, &candidate)?)?;
    let snapshot = digest(&candidate)?;
    let path = safe_join(&p.root, format!("production/voice-saves/{asset}.json"))?;
    let id = if path.is_file() {
        let save: Value = serde_json::from_slice(&fs::read(&path)?)?;
        if save["candidate_sha256"] != snapshot {
            return Err(changed());
        }
        save["voice_id"].as_str().ok_or_else(||Error::new(
           5,"VOICE_SAVE_UNCERTAIN",
           "A save was already attempted without a verified receipt. Reconcile provider state before proceeding"
        ))?.to_owned()
    } else {
        provider.check_save().await?;
        write_json(
            &path,
            &json!({"state":"submission_intent","candidate_sha256":snapshot,"fixture":candidate.fixture}),
            false,
        )?;
        let saved = provider.save(asset, prompt, preview).await?;
        write_json(
            &path,
            &json!({"state":"received","candidate_sha256":snapshot,"voice_id":saved,"fixture":candidate.fixture}),
            true,
        )?;
        saved
    };
    provider.verify_voice(&id).await?;
    library::approve_saved(p, asset, actor, true, Some((&id, &snapshot)))
}
