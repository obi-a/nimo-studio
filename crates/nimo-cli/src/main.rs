use clap::{CommandFactory, Parser, Subcommand};
use nimo_core::{Error, Project, Result};
use nimo_production::voices;
use serde_json::{Value, json};
use std::{path::PathBuf, process::ExitCode};
mod auth;
mod director;
mod editorial;
mod workflow;

#[derive(Debug, Parser)]
#[command(
    name = "nimo",
    version,
    about = "Nimo Studio — Markdown-first filmmaking",
    color = clap::ColorChoice::Never
)]
struct Cli {
    /// Load supported credentials from this file; existing environment variables win.
    #[arg(long, global = true, value_name = "PATH")]
    env_file: Option<PathBuf>,
    #[arg(long, global = true)]
    project: Option<PathBuf>,
    #[arg(long, global = true)]
    json: bool,
    #[arg(long, global = true)]
    quiet: bool,
    #[arg(short='v',long,global=true,action=clap::ArgAction::Count)]
    verbose: u8,
    #[arg(
        long,
        global = true,
        help = "Skip safe local confirmations; never authorizes spending or canon changes"
    )]
    yes: bool,
    #[command(subcommand)]
    command: Option<Commands>,
}
#[derive(Debug, Subcommand)]
enum Commands {
    /// Inspect local picture and sound, or register rights-cleared sound assets.
    #[command(subcommand)]
    Media(editorial::MediaCommand),
    /// Create, validate and render non-destructive editorial plans.
    #[command(subcommand)]
    Edit(editorial::EditCommand),
    /// Assemble immutable scene edits into a provisional film review.
    #[command(subcommand)]
    Film(editorial::FilmCommand),
    /// Create an independent film project without API calls.
    New {
        name: String,
        #[arg(long,default_value="empty",value_parser=["empty","demo"])]
        template: String,
        #[arg(long)]
        git: bool,
        #[arg(long)]
        path: Option<PathBuf>,
        #[arg(long)]
        dry_run: bool,
    },
    #[command(subcommand)]
    Project(ProjectCommand),
    /// Inspect local project production metadata.
    Status,
    #[command(subcommand)]
    Config(ConfigCommand),
    /// Manage credential-file settings and inspect credential sources locally.
    #[command(subcommand)]
    Auth(AuthCommand),
    #[command(subcommand)]
    Scene(SceneCommand),
    #[command(subcommand)]
    Shot(ShotCommand),
    #[command(subcommand)]
    Character(InspectCommand),
    #[command(subcommand)]
    Vehicle(InspectCommand),
    #[command(subcommand)]
    Location(InspectCommand),
    #[command(subcommand)]
    Refs(RefsCommand),
    #[command(subcommand)]
    Voice(VoiceCommand),
    /// Generate, import, audition and approve scripted performances.
    #[command(subcommand)]
    Performance(PerformanceCommand),
    Doctor,
    #[command(subcommand)]
    Demo(DemoCommand),
    #[command(subcommand)]
    Take(TakeCommand),
    #[command(subcommand)]
    Models(ModelsCommand),
    #[command(subcommand)]
    Job(JobCommand),
    #[command(subcommand)]
    Costs(CostsCommand),
    /// Bounded natural-language director; remote inference requires an authorized budget.
    Agent(director::AgentArgs),
    /// Generate shell completions.
    Completions {
        shell: clap_complete::Shell,
    },
}
#[derive(Debug, Subcommand)]
enum ProjectCommand {
    Validate {
        #[arg(long)]
        strict: bool,
    },
    Info,
    Migrate {
        #[arg(long, default_value = "studio-0.1")]
        from: String,
        #[arg(long)]
        apply: bool,
    },
}
#[derive(Debug, Subcommand)]
enum ConfigCommand {
    Show {
        #[arg(long)]
        effective: bool,
    },
    Set {
        key: String,
        value: String,
        #[arg(long,default_value="project",value_parser=["user","project"])]
        scope: String,
    },
}
#[derive(Debug, Subcommand)]
enum AuthCommand {
    /// Show credential availability and sources without keys or network requests.
    Status,
    #[command(subcommand)]
    EnvFile(EnvFileCommand),
}
#[derive(Debug, Subcommand)]
enum EnvFileCommand {
    /// Validate a credential file and remember its absolute path in user settings.
    Set { path: PathBuf },
    /// Forget the remembered path without deleting or changing the credential file.
    Unset,
}
#[derive(Debug, Subcommand)]
enum InspectCommand {
    List,
    Show { id: String },
}
#[derive(Debug, Subcommand)]
enum SceneCommand {
    /// Show camera layouts and optionally measure selected takes locally.
    Spatial {
        id: String,
        #[arg(long)]
        shot: Option<String>,
        #[arg(long)]
        check: bool,
    },
    Produce {
        id: String,
        #[command(flatten)]
        options: workflow::ProduceArgs,
    },
    Plan {
        id: String,
        #[command(flatten)]
        options: workflow::PlanArgs,
    },
    Render {
        id: String,
        #[arg(long)]
        output: Option<PathBuf>,
        #[arg(long)]
        allow_partial: bool,
        #[arg(long)]
        open: bool,
    },
    Preflight {
        id: String,
        #[arg(long)]
        video_model: Option<String>,
    },
    List {
        #[arg(long)]
        status: Option<String>,
    },
    Show {
        id: String,
    },
    New {
        title: String,
        #[arg(long)]
        id: Option<String>,
        #[arg(long)]
        dry_run: bool,
    },
}
#[derive(Debug, Subcommand)]
enum ShotCommand {
    Generate {
        shot_id: String,
        #[command(flatten)]
        options: workflow::ProduceArgs,
    },
    List {
        scene_id: String,
    },
    Show {
        id: String,
    },
}
#[derive(Debug, Subcommand)]
enum JobCommand {
    List {
        #[arg(long)]
        status: Option<String>,
    },
    Show {
        job_id: String,
    },
    Resume {
        job_id: String,
    },
    Cancel {
        job_id: String,
        #[arg(long)]
        confirm: bool,
    },
}
#[derive(Debug, Subcommand)]
enum CostsCommand {
    Show {
        #[arg(long)]
        scene: Option<String>,
    },
}
#[derive(Debug, Subcommand)]
enum ModelsCommand {
    List {
        #[arg(long,default_value="video",value_parser=["text","image","video","speech"])]
        kind: String,
        #[arg(long)]
        refresh: bool,
    },
    Show {
        model_id: String,
        #[arg(long,value_parser=["text","image","video","speech"],requires="refresh")]
        kind: Option<String>,
        #[arg(long, requires = "kind")]
        refresh: bool,
    },
}
#[derive(Debug, Subcommand)]
enum DemoCommand {
    Render {
        scene_id: String,
        #[arg(long)]
        output: Option<PathBuf>,
    },
}
#[derive(Debug, Subcommand)]
enum TakeCommand {
    List {
        shot_id: String,
    },
    Select {
        shot_id: String,
        take_id: String,
        #[arg(long)]
        confirm: bool,
    },
    Review {
        shot_id: String,
        take_id: String,
        #[arg(long,value_parser=["pass","fail","uncertain","not_applicable"],default_value="uncertain")]
        words: String,
        #[arg(long,value_parser=["pass","fail","uncertain","not_applicable"],default_value="uncertain")]
        speaker: String,
        #[arg(long,value_parser=["pass","fail","uncertain","not_applicable"],default_value="uncertain")]
        voice: String,
        #[arg(long,value_parser=["pass","fail","uncertain","not_applicable"],default_value="uncertain")]
        appearance: String,
        #[arg(long,value_parser=["pass","fail","uncertain","not_applicable"],default_value="uncertain")]
        geography: String,
        #[arg(long,value_parser=["pass","fail","uncertain","not_applicable"],default_value="uncertain")]
        mouth_movement: String,
        #[arg(long, default_value = "")]
        notes: String,
        #[arg(long)]
        confirm: bool,
    },
    Reviews {
        shot_id: String,
        take_id: String,
    },
}

#[derive(Debug, Subcommand)]
enum RefsCommand {
    Runs,
    /// Register an already downloaded image without submitting a new request.
    Recover {
        run_id: String,
    },
    Generate(workflow::ReferenceArgs),
    Pending,
    Inspect {
        asset_id: String,
    },
    Import {
        file: PathBuf,
        #[arg(long,value_parser=["character","vehicle","location"])]
        entity_type: String,
        #[arg(long)]
        entity: String,
        #[arg(long)]
        role: String,
        #[arg(long)]
        candidate: bool,
        #[arg(long,default_value="unknown",value_parser=["unknown","original-fiction","licensed","consented"])]
        rights: String,
    },
    List {
        entity_id: String,
    },
    Approve {
        asset_id: String,
        #[arg(long)]
        role: Option<String>,
        #[arg(long)]
        confirm: bool,
    },
    Show {
        scene_id: String,
    },
    Validate {
        scene_id: String,
    },
}
#[derive(Debug, Subcommand)]
enum PerformanceCommand {
    /// Generate candidate readings with approved character voices.
    Generate {
        scene_id: String,
        #[arg(long)]
        shot: Option<String>,
        #[arg(long, requires = "shot")]
        turn: Option<usize>,
        #[arg(long, default_value_t = 3)]
        variants: u32,
        #[command(flatten)]
        spend: workflow::SpendArgs,
        #[arg(long)]
        dry_run: bool,
    },
    /// Render a provisional dialogue WAV. Override any turn by its performance ID.
    Preview {
        scene_id: String,
        #[arg(long = "select")]
        selections: Vec<String>,
        #[arg(long)]
        variant: Option<u32>,
    },
    /// Confirm review of all words, voices, timing and performances in a specific preview.
    ApproveScene {
        scene_id: String,
        #[arg(long)]
        preview: String,
        #[arg(long)]
        confirm: bool,
    },
    Import {
        shot_id: String,
        file: PathBuf,
        #[arg(long)]
        turn: usize,
        #[arg(long,default_value="unknown",value_parser=["unknown","original-fiction","licensed","consented"])]
        rights: String,
    },
    List {
        shot_id: Option<String>,
        #[arg(long)]
        pending: bool,
    },
    Inspect {
        asset_id: String,
    },
    /// Confirms review of exact words, speaker, voice identity and performance.
    Approve {
        asset_id: String,
        #[arg(long)]
        confirm: bool,
    },
}
#[derive(Debug, Subcommand)]
enum VoiceCommand {
    /// Design original voice auditions with ElevenLabs.
    Generate {
        character_id: String,
        #[arg(long)]
        prompt: String,
        #[arg(long,default_value=voices::PASSAGE)]
        passage: String,
        #[command(flatten)]
        spend: workflow::SpendArgs,
        #[arg(long)]
        dry_run: bool,
    },
    /// Assemble local listening samples into a WAV with a numbered timeline.
    Audition {
        character_id: String,
        #[arg(long = "select")]
        selections: Vec<String>,
    },
    /// Show casting and dialogue jobs, reservations and candidate IDs.
    Runs,
    /// Finish registering received audio locally without repurchasing it.
    Recover {
        run_id: String,
    },
    Import {
        character_id: String,
        file: Option<PathBuf>,
        #[arg(long)]
        model: Option<String>,
        #[arg(long, default_value = "external")]
        provider: String,
        #[arg(long = "voice")]
        voice_id: Option<String>,
        #[arg(long, default_value = "unknown", value_parser = ["unknown", "original-fiction", "licensed", "consented"])]
        rights: String,
        #[arg(long)]
        transcript: Option<String>,
    },
    List {
        character_id: Option<String>,
    },
    Pending,
    Inspect {
        asset_id: String,
    },
    /// Confirm assignment. Saving a new audition creates a voice in the provider library and uses one slot.
    Approve {
        asset_id: String,
        #[arg(long)]
        confirm: bool,
    },
    Show {
        character_id: String,
    },
    Set {
        character_id: String,
        #[arg(long)]
        model: String,
        #[arg(long, conflicts_with = "reference")]
        voice: Option<String>,
        #[arg(long)]
        reference: Option<PathBuf>,
        #[arg(long)]
        approve: bool,
        #[arg(long,default_value="unknown",value_parser=["unknown","original-fiction","licensed","consented"])]
        rights: String,
    },
}

fn start(cli: &Cli) -> Result<PathBuf> {
    cli.project
        .clone()
        .map(Ok)
        .unwrap_or_else(|| std::env::current_dir().map_err(Error::from))
}
fn open(cli: &Cli) -> Result<Project> {
    let mut project = Project::open(&start(cli)?)?;
    nimo_core::config::apply_effective(&mut project)?;
    Ok(project)
}
fn info(project: &Project) -> Value {
    let git = std::process::Command::new("git")
        .args(["rev-parse", "--is-inside-work-tree"])
        .current_dir(&project.root)
        .output()
        .is_ok_and(|o| o.status.success());
    json!({"schema":project.config.schema,"id":project.config.id,"title":project.config.title,"root":project.root,"paths":project.config.paths,"defaults":project.config.defaults,"scenes":project.scenes.len(),"entities":project.entities.len(),"git_repository":git})
}
fn scene_status(project: &Project, scene: &nimo_core::Scene) -> Result<Value> {
    let selected = nimo_core::media::selections(project, scene)?;
    let mut selections = vec![];
    for (shot, selection) in &selected.selections {
        let take = nimo_core::media::take(project, scene, &selection.take_id)?;
        let path = nimo_core::storage::resolve(project, &take.path)?;
        selections.push(json!({"shot_id":shot,"selection":selection,"media_path":take.path,"fixture":take.fixture,"local_media_available":path.is_file(),"hash_matches":path.is_file() && nimo_core::fs::hash(&path)? == take.sha256}));
    }
    let compiled = nimo_core::fs::safe_join(&project.root, scene.directory.join("compiled"))?;
    let mut renders = vec![];
    if compiled.is_dir() {
        for entry in std::fs::read_dir(&compiled)? {
            let entry = entry?;
            if entry
                .file_name()
                .to_string_lossy()
                .ends_with(".manifest.json")
            {
                let path = scene.directory.join("compiled").join(entry.file_name());
                nimo_core::fs::safe_join(&project.root, &path)?;
                renders.push(path);
            }
        }
        renders.sort();
    }
    let preflight = match nimo_assets::preflight(project, &scene.document.metadata.id) {
        Ok(report) => serde_json::to_value(report)?,
        Err(error) => json!({"ready":false,"error":error.code,"message":error.message}),
    };
    Ok(
        json!({"id":scene.document.metadata.id,"status":scene.document.metadata.status,"shots":scene.shots.len(),"selected_takes":selections,"unselected_shots":scene.shots.iter().filter(|s|!selected.selections.contains_key(&s.metadata.id)).map(|s|&s.metadata.id).collect::<Vec<_>>(),"preflight":preflight,"render_manifests":renders}),
    )
}
async fn execute(cli: &Cli, credentials: &Value) -> Result<Value> {
    match cli.command.as_ref() {
        Some(Commands::Media(command)) => editorial::media(&open(cli)?, command),
        Some(Commands::Edit(command)) => editorial::edit(&open(cli)?, command),
        Some(Commands::Film(command)) => editorial::film(&open(cli)?, command),
        Some(Commands::Agent(args)) => director::agent(&open(cli)?, args, cli.json).await,
        Some(Commands::Costs(CostsCommand::Show { scene })) => {
            let p = open(cli)?;
            if let Some(scene) = scene {
                p.scene(scene)?;
            }
            nimo_production::costs(&p, scene.as_deref())
        }
        Some(Commands::Job(command)) => {
            let p = open(cli)?;
            match command {
                JobCommand::List { status } => Ok(json!(
                    nimo_production::runs(&p)?
                        .into_iter()
                        .flat_map(|r| r
                            .jobs
                            .into_iter()
                            .map(move |j| json!({"run_id":r.run_id,"job":j})))
                        .filter(|j| status.as_ref().is_none_or(|s| j["job"]["state"] == *s))
                        .collect::<Vec<_>>()
                )),
                JobCommand::Show { job_id } => {
                    Ok(serde_json::to_value(nimo_production::locate(&p, job_id)?)?)
                }
                JobCommand::Resume { job_id } => production_output(
                    nimo_production::resume(
                        &p,
                        job_id,
                        &nimo_provider::openrouter::OpenRouter::from_env()?,
                        &nimo_media::Ffmpeg::default(),
                    )
                    .await?,
                ),
                JobCommand::Cancel { job_id, confirm } => {
                    nimo_production::cancel(&p, job_id, *confirm)
                }
            }
        }
        Some(Commands::Models(command)) => {
            let p = open(cli)?;
            match command {
                ModelsCommand::List { kind, refresh } => {
                    let provider = nimo_provider::openrouter::OpenRouter::from_env()?;
                    nimo_provider::catalog(&provider, &p, kind.parse()?, *refresh).await
                }
                ModelsCommand::Show {
                    model_id,
                    kind,
                    refresh,
                } => {
                    if *refresh {
                        let provider = nimo_provider::openrouter::OpenRouter::from_env()?;
                        return nimo_provider::refresh_model(
                            &provider,
                            &p,
                            kind.as_deref().expect("clap requires kind").parse()?,
                            model_id,
                        )
                        .await;
                    }
                    for kind in ["text", "video", "image", "speech"] {
                        let path = nimo_core::fs::safe_join(
                            &p.root,
                            format!(".nimo/cache/models-{kind}.json"),
                        )?;
                        if path.exists() {
                            let value: Value = serde_json::from_slice(&std::fs::read(path)?)?;
                            if let Some(model) = value["models"]
                                .as_array()
                                .and_then(|m| m.iter().find(|m| m["id"] == *model_id))
                            {
                                return Ok(model.clone());
                            }
                        }
                    }
                    Err(Error::new(
                        3,
                        "MODEL_NOT_CACHED",
                        "Refresh the corresponding model catalog first",
                    )
                    .suggest("nimo models list --kind video --refresh"))
                }
            }
        }
        Some(Commands::Doctor) => {
            let mut report = nimo_media::doctor(&nimo_media::Ffmpeg::default());
            report["editorial"] = nimo_editor::capabilities();
            report["credentials"] = credentials.clone();
            report["live_provider_verified"] = json!(false);
            report["cloud_storage_required"] = json!(false);
            if let Ok(project) = open(cli) {
                report["storage"] = nimo_core::storage::readiness(&project);
                report["model_caches"] = json!({});
                for kind in ["text", "image", "video", "speech"] {
                    report["model_caches"][kind] = json!(
                        nimo_core::fs::safe_join(
                            &project.root,
                            format!(".nimo/cache/models-{kind}.json")
                        )
                        .is_ok_and(|path| path.is_file())
                    );
                }
                report["delivery"] = match workflow::stager(&project, false) {
                    Ok(delivery) => {
                        json!({"description":delivery.description(),"video_reference_transport_verified":false,"video_input_contract":"OpenRouter inline image data URLs or explicitly configured S3 HTTPS URLs; live acceptance pending"})
                    }
                    Err(error) => json!({"code":error.code,"message":error.message}),
                };
            }
            Ok(report)
        }
        Some(Commands::Demo(DemoCommand::Render { scene_id, output })) => {
            render_output(nimo_media::demo(
                &nimo_media::Ffmpeg::default(),
                &open(cli)?,
                scene_id,
                output.clone(),
            )?)
        }
        Some(Commands::Take(command)) => {
            let p = open(cli)?;
            match command {
                TakeCommand::Review {
                    shot_id,
                    take_id,
                    words,
                    speaker,
                    voice,
                    appearance,
                    geography,
                    mouth_movement,
                    notes,
                    confirm,
                } => Ok(serde_json::to_value(nimo_core::media::record_review(
                    &p,
                    shot_id,
                    take_id,
                    [
                        ("words", words),
                        ("speaker", speaker),
                        ("voice", voice),
                        ("appearance", appearance),
                        ("geography", geography),
                        ("mouth_movement", mouth_movement),
                    ]
                    .into_iter()
                    .map(|(key, value)| (key.to_owned(), value.clone()))
                    .collect(),
                    notes,
                    *confirm,
                )?)?),
                TakeCommand::Reviews { shot_id, take_id } => {
                    Ok(json!(nimo_core::media::reviews(&p, shot_id, take_id)?))
                }
                TakeCommand::List { shot_id } => {
                    let (scene, _) = p.shot(shot_id)?;
                    Ok(json!(
                        nimo_core::media::takes(&p, scene)?
                            .into_iter()
                            .filter(|t| t.shot_id == *shot_id)
                            .collect::<Vec<_>>()
                    ))
                }
                TakeCommand::Select {
                    shot_id,
                    take_id,
                    confirm,
                } => {
                    if !confirm {
                        return Err(Error::new(
                            7,
                            "DIRECTOR_APPROVAL_REQUIRED",
                            "Take selection requires --confirm; --yes cannot approve canon",
                        ));
                    }
                    Ok(serde_json::to_value(nimo_core::media::select(
                        &p, shot_id, take_id, "approved",
                    )?)?)
                }
            }
        }
        Some(Commands::Refs(command)) => {
            let p = open(cli)?;
            match command {
                RefsCommand::Runs => Ok(json!(nimo_production::references::runs(&p)?)),
                RefsCommand::Recover { run_id } => nimo_production::references::recover(&p, run_id),
                RefsCommand::Generate(args) => {
                    workflow::generate_reference(&p, args, cli.json).await
                }
                RefsCommand::Pending => nimo_assets::pending(&p),
                RefsCommand::Inspect { asset_id } => {
                    let (entity, asset) = nimo_assets::find(&p, asset_id)?;
                    Ok(
                        json!({"entity":entity,"path":nimo_assets::asset_path(&p,&entity,&asset)?,"verified":nimo_assets::verify(&p,&entity,&asset).is_ok(),"asset":asset}),
                    )
                }
                RefsCommand::Import {
                    file,
                    entity_type,
                    entity,
                    role,
                    rights,
                    ..
                } => Ok(serde_json::to_value(nimo_assets::import(
                    &p,
                    file,
                    entity_type,
                    entity,
                    role,
                    rights,
                    false,
                )?)?),
                RefsCommand::List { entity_id } => nimo_assets::list(&p, entity_id),
                RefsCommand::Approve {
                    asset_id,
                    role,
                    confirm,
                } => Ok(serde_json::to_value(nimo_assets::approve(
                    &p,
                    asset_id,
                    role.as_deref(),
                    nimo_assets::Actor::Director,
                    *confirm,
                )?)?),
                RefsCommand::Show { scene_id } => {
                    Ok(serde_json::to_value(nimo_assets::preflight(&p, scene_id)?)?)
                }
                RefsCommand::Validate { scene_id } => {
                    preflight_output(nimo_assets::preflight(&p, scene_id)?)
                }
            }
        }
        Some(Commands::Performance(command)) => {
            let p = open(cli)?;
            match command {
                PerformanceCommand::Generate {
                    scene_id,
                    shot,
                    turn,
                    variants,
                    spend,
                    dry_run,
                } => {
                    workflow::generate_audio(
                        &p,
                        voices::Task::Perform {
                            scene: scene_id.clone(),
                            shot: shot.clone(),
                            turn: *turn,
                            variants: *variants,
                        },
                        spend,
                        *dry_run,
                        cli.json,
                    )
                    .await
                }
                PerformanceCommand::Preview {
                    scene_id,
                    selections,
                    variant,
                } => voices::preview(&p, scene_id, selections, *variant),
                PerformanceCommand::ApproveScene {
                    scene_id,
                    preview,
                    confirm,
                } => voices::approve_scene(
                    &p,
                    scene_id,
                    preview,
                    nimo_assets::Actor::Director,
                    *confirm,
                ),
                PerformanceCommand::Import {
                    shot_id,
                    file,
                    turn,
                    rights,
                } => Ok(serde_json::to_value(nimo_assets::performances::import(
                    &p, shot_id, *turn, file, rights, false,
                )?)?),
                PerformanceCommand::List { shot_id, pending } => Ok(serde_json::to_value(
                    nimo_assets::performances::list(&p, shot_id.as_deref(), *pending)?,
                )?),
                PerformanceCommand::Inspect { asset_id } => {
                    let record = nimo_assets::performances::find(&p, asset_id)?;
                    nimo_assets::performances::verify(&p, &record)?;
                    Ok(
                        json!({"path":nimo_core::storage::resolve(&p,&record.path)?,"verified":true,"performance":record}),
                    )
                }
                PerformanceCommand::Approve { asset_id, confirm } => {
                    Ok(serde_json::to_value(nimo_assets::performances::approve(
                        &p,
                        asset_id,
                        nimo_assets::Actor::Director,
                        *confirm,
                    )?)?)
                }
            }
        }
        Some(Commands::Voice(command)) => {
            let p = open(cli)?;
            match command {
                VoiceCommand::Generate {
                    character_id,
                    prompt,
                    passage,
                    spend,
                    dry_run,
                } => {
                    workflow::generate_audio(
                        &p,
                        voices::Task::Cast {
                            character: character_id.clone(),
                            prompt: prompt.clone(),
                            passage: passage.clone(),
                        },
                        spend,
                        *dry_run,
                        cli.json,
                    )
                    .await
                }
                VoiceCommand::Audition {
                    character_id,
                    selections,
                } => voices::audition(&p, character_id, selections),
                VoiceCommand::Runs => Ok(json!(
                    voices::runs(&p)?
                        .iter()
                        .map(voices::Run::summary)
                        .collect::<Vec<_>>()
                )),
                VoiceCommand::Recover { run_id } => voices::recover(&p, run_id),
                VoiceCommand::Import {
                    character_id,
                    file,
                    model,
                    provider,
                    voice_id,
                    rights,
                    transcript,
                } => Ok(serde_json::to_value(nimo_assets::voices::import(
                    &p,
                    character_id,
                    nimo_assets::voices::ImportOptions {
                        file: file.as_deref(),
                        model: model.as_deref(),
                        provider,
                        voice_id: voice_id.as_deref(),
                        rights,
                        transcript: transcript.as_deref(),
                        fixture: false,
                    },
                )?)?),
                VoiceCommand::List { character_id } => Ok(serde_json::to_value(
                    nimo_assets::voices::list(&p, character_id.as_deref(), false)?,
                )?),
                VoiceCommand::Pending => Ok(serde_json::to_value(nimo_assets::voices::list(
                    &p, None, true,
                )?)?),
                VoiceCommand::Inspect { asset_id } => {
                    let voice = nimo_assets::voices::find(&p, asset_id)?;
                    Ok(
                        json!({"verified":nimo_assets::voices::verify(&p,&voice).is_ok(),"voice":voice}),
                    )
                }
                VoiceCommand::Approve { asset_id, confirm } => {
                    let v = nimo_assets::voices::find(&p, asset_id)?;
                    let approved = if v.status == "candidate" && v.extra.contains_key("design") {
                        voices::approve_voice(
                            &p,
                            asset_id,
                            nimo_assets::Actor::Director,
                            *confirm,
                            &nimo_provider::voices::ElevenLabs::from_env()?,
                        )
                        .await?
                    } else {
                        nimo_assets::voices::approve(
                            &p,
                            asset_id,
                            nimo_assets::Actor::Director,
                            *confirm,
                        )?
                    };
                    Ok(serde_json::to_value(approved)?)
                }
                VoiceCommand::Show { character_id } => {
                    Ok(serde_json::to_value(nimo_assets::voice(&p, character_id)?)?)
                }
                VoiceCommand::Set {
                    character_id,
                    model,
                    voice,
                    reference,
                    approve,
                    rights,
                } => Ok(serde_json::to_value(nimo_assets::set_voice(
                    &p,
                    character_id,
                    nimo_assets::VoiceOptions {
                        model,
                        voice: voice.as_deref(),
                        reference: reference.as_deref(),
                        rights,
                        approve: *approve,
                    },
                    nimo_assets::Actor::Director,
                )?)?),
            }
        }
        Some(Commands::New {
            name,
            template,
            git,
            path,
            dry_run,
        }) => nimo_core::scaffold::create(name, template, path.as_deref(), *git, *dry_run),
        Some(Commands::Project(ProjectCommand::Migrate { from, apply })) => {
            nimo_core::migrate::migrate(&start(cli)?, from, *apply)
        }
        Some(Commands::Project(ProjectCommand::Info)) => Ok(info(&open(cli)?)),
        Some(Commands::Project(ProjectCommand::Validate { strict })) => {
            let mut p = open(cli)?;
            p.diagnostics.extend(nimo_assets::validate_library(&p));
            let valid = !p
                .diagnostics
                .iter()
                .any(|d| d.severity == "ERROR" || (*strict && d.severity == "WARNING"));
            let data = json!({"valid":valid,"diagnostics":p.diagnostics});
            if valid {
                Ok(data)
            } else {
                Err(Error::new(2, "VALIDATION_FAILED", "Project validation failed").context(data))
            }
        }
        Some(Commands::Config(ConfigCommand::Show { .. })) => {
            let p = match open(cli) {
                Ok(p) => Some(p),
                Err(e) if e.code == "PROJECT_NOT_FOUND" => None,
                Err(e) => return Err(e),
            };
            nimo_core::config::effective(p.as_ref())
        }
        Some(Commands::Auth(AuthCommand::Status)) => Ok(credentials.clone()),
        Some(Commands::Auth(AuthCommand::EnvFile(EnvFileCommand::Set { path }))) => {
            nimo_core::credentials::remember(path)
        }
        Some(Commands::Auth(AuthCommand::EnvFile(EnvFileCommand::Unset))) => {
            nimo_core::credentials::forget()
        }
        Some(Commands::Config(ConfigCommand::Set { key, value, scope })) => {
            let p = if scope == "project" {
                Some(open(cli)?)
            } else {
                None
            };
            nimo_core::config::set(p.as_ref(), scope, key, value)
        }
        Some(Commands::Status) => {
            let p = open(cli)?;
            let outstanding_jobs = nimo_production::runs(&p)?
                .into_iter()
                .flat_map(|r| {
                    r.jobs
                        .into_iter()
                        .map(move |j| json!({"run_id":r.run_id,"job":j}))
                })
                .filter(|j| {
                    !["completed", "failed", "qc_failed", "cancelled"]
                        .iter()
                        .any(|state| j["job"]["state"] == *state)
                })
                .collect::<Vec<_>>();
            Ok(
                json!({"project":info(&p),"scenes":p.scenes.iter().map(|s|scene_status(&p,s)).collect::<Result<Vec<_>>>()?,"outstanding_jobs":outstanding_jobs,"costs":nimo_production::costs(&p,None)?,"diagnostics":p.diagnostics}),
            )
        }
        Some(Commands::Scene(command)) => {
            let p = open(cli)?;
            match command {
                SceneCommand::Spatial { id, shot, check } => nimo_production::spatial::inspect(
                    &p,
                    id,
                    shot.as_deref(),
                    *check,
                    &nimo_media::Ffmpeg::default(),
                ),
                SceneCommand::Produce { id, options } => {
                    production_output(workflow::produce(&p, id, options, cli.json, None).await?)
                }
                SceneCommand::Plan { id, options } => {
                    workflow::plan(&p, id, options, cli.json).await
                }
                SceneCommand::Render {
                    id,
                    output,
                    allow_partial,
                    open: open_video,
                } => {
                    let report = nimo_media::render(
                        &nimo_media::Ffmpeg::default(),
                        &p,
                        id,
                        &nimo_media::RenderOptions {
                            output: output.clone(),
                            allow_partial: *allow_partial,
                        },
                    )?;
                    if *open_video {
                        let path = p.root.join(&report.path);
                        let program = if cfg!(target_os = "macos") {
                            "open"
                        } else if cfg!(windows) {
                            "explorer.exe"
                        } else {
                            "xdg-open"
                        };
                        std::process::Command::new(program)
                            .arg(path)
                            .spawn()
                            .map_err(|e| Error::new(8, "OPEN_FAILED", e.to_string()))?;
                    }
                    render_output(report)
                }
                SceneCommand::Preflight { id, video_model } => {
                    use nimo_provider::ModelProvider;
                    let provider = nimo_provider::openrouter::OpenRouter::from_env()?;
                    let stager = workflow::stager(&p, provider.fixture())?;
                    let quote = nimo_production::quote(
                        &p,
                        id,
                        &nimo_production::ProduceOptions {
                            dry_run: true,
                            video_model: video_model.clone(),
                            ..Default::default()
                        },
                        &provider,
                        stager.as_ref(),
                        &nimo_media::Ffmpeg::default(),
                    )
                    .await?;
                    let data =
                        json!({"ready":quote.blockers.is_empty(),"paid_jobs":0,"quote":quote});
                    if quote.blockers.is_empty() {
                        Ok(data)
                    } else {
                        Err(Error::new(
                            4,
                            "BLOCKED_PREFLIGHT",
                            "Resolve production prerequisites before spending",
                        )
                        .context(data))
                    }
                }
                SceneCommand::List { status } => Ok(json!(
                    p.scenes
                        .iter()
                        .filter(|s| status
                            .as_ref()
                            .is_none_or(|x| *x == s.document.metadata.status))
                        .map(|s| &s.document.metadata)
                        .collect::<Vec<_>>()
                )),
                SceneCommand::Show { id } => {
                    let scene = p.scene(id)?;
                    let mut data = serde_json::to_value(scene)?;
                    data["production"] = scene_status(&p, scene)?;
                    Ok(data)
                }
                SceneCommand::New { title, id, dry_run } => {
                    nimo_core::scaffold::new_scene(&p, title, id.as_deref(), *dry_run)
                }
            }
        }
        Some(Commands::Shot(command)) => {
            let p = open(cli)?;
            match command {
                ShotCommand::Generate { shot_id, options } => {
                    let (scene, _) = p.shot(shot_id)?;
                    production_output(
                        workflow::produce(
                            &p,
                            &scene.document.metadata.id,
                            options,
                            cli.json,
                            Some(shot_id.clone()),
                        )
                        .await?,
                    )
                }
                ShotCommand::List { scene_id } => Ok(json!(
                    p.scene(scene_id)?
                        .shots
                        .iter()
                        .map(|shot| &shot.metadata)
                        .collect::<Vec<_>>()
                )),
                ShotCommand::Show { id } => Ok(serde_json::to_value(p.shot(id)?.1)?),
            }
        }
        Some(Commands::Character(command)) => inspect(&open(cli)?, "character", command),
        Some(Commands::Vehicle(command)) => inspect(&open(cli)?, "vehicle", command),
        Some(Commands::Location(command)) => inspect(&open(cli)?, "location", command),
        Some(Commands::Completions { shell }) => {
            if cli.json {
                let mut buffer = Vec::new();
                clap_complete::generate(*shell, &mut Cli::command(), "nimo", &mut buffer);
                Ok(json!({"shell":shell.to_string(),"script":String::from_utf8_lossy(&buffer)}))
            } else {
                clap_complete::generate(
                    *shell,
                    &mut Cli::command(),
                    "nimo",
                    &mut std::io::stdout(),
                );
                Ok(Value::Null)
            }
        }
        None => {
            use std::io::IsTerminal;
            if cli.json {
                return Err(Error::new(
                    2,
                    "COMMAND_REQUIRED",
                    "Supply a command in JSON mode",
                ));
            }
            if std::io::stdin().is_terminal() {
                match open(cli) {
                    Ok(p) => {
                        return director::agent(&p, &director::AgentArgs::default(), false).await;
                    }
                    Err(e) if e.code == "PROJECT_NOT_FOUND" => {}
                    Err(e) => return Err(e),
                }
            }
            Cli::command().print_help().map_err(Error::from)?;
            Ok(Value::Null)
        }
    }
}
fn production_output(value: Value) -> Result<Value> {
    if value["state"] == "partial" {
        Err(Error::new(
            9,
            "PARTIAL_PRODUCTION",
            "Production is partial; inspect the run report",
        )
        .context(value))
    } else {
        Ok(value)
    }
}
fn preflight_output(report: nimo_assets::Preflight) -> Result<Value> {
    let data = serde_json::to_value(&report)?;
    if report.ready {
        Ok(data)
    } else {
        Err(Error::new(
            4,
            "BLOCKED_PREFLIGHT",
            "Required production dependencies are missing or unapproved",
        )
        .context(data)
        .suggest("nimo refs show SC001"))
    }
}
fn render_output(report: nimo_media::RenderReport) -> Result<Value> {
    let data = serde_json::to_value(&report)?;
    if report.partial {
        Err(Error::new(
            9,
            "PARTIAL_RENDER",
            "A partial review cut exists; inspect missing-shot and dialogue warnings",
        )
        .context(data))
    } else {
        Ok(data)
    }
}
fn inspect(project: &Project, kind: &str, command: &InspectCommand) -> Result<Value> {
    let details = |entity: &nimo_core::Entity| -> Result<Value> {
        let id = &entity.document.metadata.id;
        let mut data = serde_json::to_value(entity)?;
        data["references"] = serde_json::to_value(nimo_assets::manifest(project, id)?)?;
        if kind == "character" {
            data["voice"] = match nimo_assets::voice(project, id) {
                Ok(voice) => serde_json::to_value(voice)?,
                Err(error) => {
                    json!({"status":"unavailable","code":error.code,"message":error.message})
                }
            };
        }
        Ok(data)
    };
    match command {
        InspectCommand::List => Ok(json!(
            project
                .entities
                .iter()
                .filter(|e| e.kind == kind)
                .map(details)
                .collect::<Result<Vec<_>>>()?
        )),
        InspectCommand::Show { id } => {
            let e = project.entity(id)?;
            if e.kind != kind {
                return Err(Error::new(
                    3,
                    "ENTITY_NOT_FOUND",
                    format!("No {kind} named {id}"),
                ));
            }
            details(e)
        }
    }
}
fn output(json_mode: bool, result: Result<Value>) -> ExitCode {
    match result {
        Ok(data) => {
            if json_mode {
                println!(
                    "{}",
                    json!({"schema":"nimo-cli-result/0.1","ok":true,"data":data,"errors":[]})
                );
            } else if !data.is_null() {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&data).unwrap_or_default()
                );
            }
            ExitCode::SUCCESS
        }
        Err(error) => {
            if json_mode {
                println!(
                    "{}",
                    json!({"schema":"nimo-cli-result/0.1","ok":false,"data":error.context,"errors":[error]})
                );
            } else {
                eprintln!("{error}");
                if error.context != json!({}) {
                    eprintln!(
                        "{}",
                        serde_json::to_string_pretty(&error.context).unwrap_or_default()
                    );
                }
                if let Some(command) = &error.suggested_command {
                    eprintln!("Try: {command}");
                }
            }
            ExitCode::from(error.exit.clamp(1, 255) as u8)
        }
    }
}
fn main() -> ExitCode {
    let json_mode = std::env::args_os().any(|arg| arg == "--json");
    let cli = match Cli::try_parse() {
        Ok(cli) => cli,
        Err(error) => {
            if error.exit_code() == 0 && json_mode {
                return output(true, Ok(json!({"message":error.to_string()})));
            }
            if error.exit_code() == 0 {
                let _ = error.print();
                return ExitCode::SUCCESS;
            }
            if json_mode {
                return output(true, Err(Error::new(2, "CLI_USAGE", error.to_string())));
            }
            let _ = error.print();
            return ExitCode::from(2);
        }
    };
    let manages_file = matches!(cli.command, Some(Commands::Auth(AuthCommand::EnvFile(_))));
    if manages_file && cli.env_file.is_some() {
        return output(
            cli.json,
            Err(Error::new(
                2,
                "CLI_USAGE",
                "Use --env-file with an operation or auth status; auth env-file set takes its own path",
            )),
        );
    }
    // File management must remain usable when a remembered file has moved or is invalid.
    let prepared = if manages_file || matches!(cli.command, Some(Commands::Completions { .. })) {
        auth::Prepared {
            exports: Default::default(),
            status: json!({}),
        }
    } else {
        match auth::prepare(cli.env_file.as_deref()) {
            Ok(prepared) => prepared,
            Err(error) => return output(cli.json, Err(error)),
        }
    };
    for (key, value) in &prepared.exports {
        // SAFETY: this synchronous main has not started Tokio or any other threads.
        // All file parsing and validation has completed, and shell values were excluded.
        unsafe { std::env::set_var(key, value) };
    }
    let runtime = match tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
    {
        Ok(runtime) => runtime,
        Err(_) => {
            return output(
                cli.json,
                Err(Error::new(
                    10,
                    "RUNTIME_UNAVAILABLE",
                    "Cannot start the async runtime",
                )),
            );
        }
    };
    output(cli.json, runtime.block_on(execute(&cli, &prepared.status)))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn help_version_and_global_flags() {
        assert_eq!(
            Cli::try_parse_from(["nimo", "--help"])
                .unwrap_err()
                .exit_code(),
            0
        );
        assert_eq!(
            Cli::try_parse_from(["nimo", "--version"])
                .unwrap_err()
                .exit_code(),
            0
        );
        assert!(
            Cli::try_parse_from(["nimo", "scene", "list", "--json"])
                .unwrap()
                .json
        );
    }
}
