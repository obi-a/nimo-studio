use clap::Args;
use nimo_core::{Error, Project, Result, money::Usd};
use nimo_production::{ProduceOptions, planner::PlanOptions};
use nimo_provider::{
    openrouter::OpenRouter,
    staging::{AssetStager, LocalStager, MockStager, S3Stager, UnavailableStager},
};
use serde_json::Value;
use std::io::{IsTerminal, Write};
#[derive(Debug, Clone, Args)]
pub struct SpendArgs {
    #[arg(long)]
    pub budget_usd: Option<Usd>,
    #[arg(long)]
    pub approve_spend: bool,
}
#[derive(Debug, Clone, Copy, clap::ValueEnum)]
pub enum AudioHost {
    #[value(name = "tmp0.cc")]
    Tmp0,
}

#[derive(Debug, Clone, Args)]
pub struct ProduceArgs {
    #[arg(
        long,
        help = "Explicit provider duration; any excess is trimmed from the tail for controlled/silent footage"
    )]
    pub generation_duration: Option<u32>,
    #[arg(
        long,
        conflicts_with = "skip_dialogue",
        help = "Provider-generated voices and ambience for review; custom voices are not used and wording/identity remain unverified"
    )]
    pub experimental_native_audio: bool,
    /// One candidate using an approved fictional MP3 via a temporary host. See the dry-run disclosure.
    #[arg(long, value_name="AUDIO_HOST", value_enum, conflicts_with_all=["skip_dialogue","experimental_native_audio","resume"])]
    pub experimental_performance_reference: Option<AudioHost>,
    #[command(flatten)]
    pub spend: SpendArgs,
    #[arg(long)]
    pub max_attempts: Option<u32>,
    #[arg(long)]
    pub video_model: Option<String>,
    #[arg(long)]
    pub planner_model: Option<String>,
    #[arg(long)]
    pub voice_model: Option<String>,
    #[arg(long)]
    pub qc_model: Option<String>,
    #[arg(long)]
    pub parallel: Option<u32>,
    #[arg(long,default_value="openrouter",value_parser=["openrouter"])]
    pub provider: String,
    #[arg(long)]
    pub dry_run: bool,
    #[arg(long)]
    pub skip_dialogue: bool,
    #[arg(long)]
    pub no_auto_render: bool,
    #[arg(long, conflicts_with = "dry_run")]
    pub resume: Option<String>,
}
#[derive(Debug, Clone, Args)]
pub struct PlanArgs {
    #[command(flatten)]
    pub spend: SpendArgs,
    #[arg(long)]
    pub model: Option<String>,
    #[arg(long)]
    pub dry_run: bool,
    #[arg(long)]
    pub replace_draft: bool,
}
#[derive(Debug, Clone, Args)]
pub struct ReferenceArgs {
    /// Create a first/last frame using this shot's approved visual masters and direction.
    #[arg(long)]
    pub shot: Option<String>,
    #[arg(long)]
    pub entity: String,
    #[arg(long)]
    pub role: String,
    #[arg(long)]
    pub prompt: String,
    #[arg(long)]
    pub model: Option<String>,
    #[arg(long = "source")]
    pub sources: Vec<String>,
    #[command(flatten)]
    pub spend: SpendArgs,
    #[arg(long)]
    pub dry_run: bool,
}
pub async fn generate_reference(
    project: &Project,
    args: &ReferenceArgs,
    json_mode: bool,
) -> Result<Value> {
    use nimo_provider::ModelProvider;
    let provider = OpenRouter::from_env()?;
    let delivery = stager(project, provider.fixture())?;
    let mut options = nimo_production::references::Options {
        parent_run_id: None,
        shot: args.shot.clone(),
        entity: args.entity.clone(),
        role: args.role.clone(),
        prompt: args.prompt.clone(),
        sources: args.sources.clone(),
        model: args.model.clone(),
        budget: args.spend.budget_usd,
        approved: args.spend.approve_spend,
        dry_run: args.dry_run,
        authorized_plan_hash: None,
    };
    if !options.dry_run {
        let quote =
            nimo_production::references::quote(project, &options, &provider, delivery.as_ref())
                .await?;
        options.authorized_plan_hash = Some(quote.plan_hash.clone());
        options.approved = confirm(&args.spend, json_mode, &serde_json::to_value(quote)?)?;
    }
    nimo_production::references::generate(project, &options, &provider, delivery.as_ref()).await
}
pub fn stager(project: &Project, fixture: bool) -> Result<Box<dyn AssetStager>> {
    if fixture {
        return Ok(Box::new(MockStager));
    }
    let config = nimo_core::config::effective(Some(project))?;
    // Legacy bucket configuration is an explicit S3 selection; credential presence alone is not.
    let mode = config["delivery.mode"]["value"]
        .as_str()
        .unwrap_or_else(|| {
            if config["staging.bucket"]["value"].is_string() {
                "s3"
            } else {
                "local"
            }
        });
    match mode {
        "local" => Ok(Box::new(LocalStager)),
        "none" => Ok(Box::new(UnavailableStager)),
        "s3" => match S3Stager::from_config(&config)? {
            Some(stager) => Ok(Box::new(stager)),
            None => Err(Error::new(
                4,
                "ASSET_STAGING_UNAVAILABLE",
                "S3 delivery was selected but no bucket is configured",
            )),
        },
        _ => Err(Error::new(
            2,
            "INVALID_CONFIG_VALUE",
            "delivery.mode must be local, s3, or none",
        )),
    }
}
pub fn confirm(spend: &SpendArgs, json_mode: bool, notice: &Value) -> Result<bool> {
    if !std::io::stdin().is_terminal() || json_mode {
        return Ok(spend.approve_spend);
    }
    let cap = spend.budget_usd.ok_or_else(|| {
        Error::new(
            6,
            "BUDGET_REQUIRED",
            "Supply an explicit --budget-usd before approval",
        )
    })?;
    eprintln!("{}", serde_json::to_string_pretty(notice)?);
    eprint!("Authorize this plan up to ${cap}? [y/N] ");
    std::io::stderr().flush()?;
    let mut answer = String::new();
    std::io::stdin().read_line(&mut answer)?;
    Ok(["y", "yes"].contains(&answer.trim().to_ascii_lowercase().as_str()))
}
pub async fn produce(
    project: &Project,
    id: &str,
    args: &ProduceArgs,
    json_mode: bool,
    shot: Option<String>,
) -> Result<Value> {
    use nimo_provider::ModelProvider;
    let provider = OpenRouter::from_env()?;
    let stager = stager(project, provider.fixture())?;
    let engine = nimo_media::Ffmpeg::default();
    let mut options = ProduceOptions {
        generation_duration: args.generation_duration,
        experimental_native_audio: args.experimental_native_audio,
        performance_reference: matches!(
            args.experimental_performance_reference,
            Some(AudioHost::Tmp0)
        ),
        authorized_asset_hashes: None,
        authorized_plan_hash: None,
        parent_run_id: None,
        budget: args.spend.budget_usd,
        approved: args.spend.approve_spend,
        max_attempts: args.max_attempts,
        video_model: args.video_model.clone(),
        planner_model: args.planner_model.clone(),
        voice_model: args.voice_model.clone(),
        qc_model: args.qc_model.clone(),
        parallel: args.parallel,
        dry_run: args.dry_run,
        skip_dialogue: args.skip_dialogue,
        no_auto_render: args.no_auto_render,
        resume: args.resume.clone(),
        only_shot: shot,
    };
    if !options.dry_run && options.resume.is_none() {
        if project.scene(id)?.shots.is_empty() {
            let envelope =
                nimo_production::planning_envelope(project, id, &options, &provider, &engine)
                    .await?;
            options.approved = confirm(&args.spend, json_mode, &envelope)?;
            if options.approved && (!std::io::stdin().is_terminal() || json_mode) {
                eprintln!("{}", serde_json::to_string(&envelope)?);
            }
            return nimo_production::produce(
                project,
                id,
                &options,
                &provider,
                stager.as_ref(),
                &engine,
            )
            .await;
        }
        let quote =
            nimo_production::quote(project, id, &options, &provider, stager.as_ref(), &engine)
                .await?;
        if !quote.blockers.is_empty() {
            return Err(
                Error::new(4, "BLOCKED_PREFLIGHT", "Resolve production blockers first")
                    .context(serde_json::to_value(quote)?),
            );
        }
        options.authorized_plan_hash = Some(quote.plan_hash.clone());
        let notice = serde_json::json!({"scene_id":id,"cap_usd":quote.budget_usd,"maximum_usd":quote.maximum_usd,"max_attempts":quote.max_attempts,"parallel":quote.parallel,"plan_hash":quote.plan_hash,"models":quote.shots.iter().map(|s|serde_json::json!({"shot_id":s.shot_id,"video":s.model.id,"speech":s.audio.iter().map(|a|&a.request.model).collect::<Vec<_>>()})).collect::<Vec<_>>(),"data_egress":quote.data_egress});
        options.approved = confirm(&args.spend, json_mode, &notice)?;
        if options.approved && (!std::io::stdin().is_terminal() || json_mode) {
            eprintln!("{}", serde_json::to_string(&notice)?);
        }
    }
    nimo_production::produce(project, id, &options, &provider, stager.as_ref(), &engine).await
}
pub async fn plan(project: &Project, id: &str, args: &PlanArgs, json_mode: bool) -> Result<Value> {
    let provider = OpenRouter::from_env()?;
    let mut options = PlanOptions {
        quote_only: false,
        authorized_plan_hash: None,
        model: args.model.clone(),
        budget: args.spend.budget_usd,
        approved: args.spend.approve_spend,
        dry_run: args.dry_run,
        replace_draft: args.replace_draft,
    };
    if !options.dry_run {
        let preview = nimo_production::planner::plan(
            project,
            id,
            &PlanOptions {
                quote_only: true,
                ..options.clone()
            },
            &provider,
        )
        .await?;
        options.authorized_plan_hash = preview["plan_hash"].as_str().map(str::to_owned);
        options.approved = confirm(&args.spend, json_mode, &preview)?;
        if options.approved && (!std::io::stdin().is_terminal() || json_mode) {
            eprintln!("{}", serde_json::to_string(&preview)?);
        }
    }
    nimo_production::planner::plan(project, id, &options, &provider).await
}

pub async fn generate_audio(
    p: &Project,
    task: nimo_production::voices::Task,
    spend: &SpendArgs,
    dry_run: bool,
    json_mode: bool,
) -> Result<Value> {
    use nimo_production::voices;
    let provider = nimo_provider::voices::ElevenLabs::from_env()?;
    let quote = voices::quote(p, &task, &provider, spend.budget_usd)?;
    if dry_run {
        return Ok(
            serde_json::json!({"dry_run":true,"paid_jobs":0,"quote":quote,"account_checks":"deferred until live preflight"}),
        );
    }
    let approved = confirm(spend, json_mode, &serde_json::to_value(&quote)?)?;
    Ok(voices::generate(p, &quote, approved, None, &provider)
        .await?
        .summary())
}
