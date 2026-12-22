use clap::Args;
use nimo_core::{Error, Project, Result, money::Usd};
use nimo_provider::ModelProvider;
use serde_json::{Value, json};
use std::io::{IsTerminal, Write};
#[derive(Debug, Clone, Default, Args)]
pub struct AgentArgs {
    pub instruction: Option<String>,
    #[arg(long)]
    pub model: Option<String>,
    #[arg(long)]
    pub budget_usd: Option<Usd>,
    #[arg(long)]
    pub approve_spend: bool,
    #[arg(
        long,
        help = "Grant one production invocation for this scene within the session cap"
    )]
    pub allow_production: Option<String>,
    #[arg(
        long,
        help = "Grant one reference candidate for this entity within the session cap"
    )]
    pub allow_reference: Option<String>,
    /// Grant one original casting batch for this character within the session cap.
    #[arg(long)]
    pub allow_voice: Option<String>,
    /// Grant one directed dialogue batch for this scene within the session cap.
    #[arg(long)]
    pub allow_performance: Option<String>,
    #[arg(long)]
    pub session: Option<String>,
    #[arg(long)]
    pub apply_proposal: Option<String>,
    #[arg(long)]
    pub confirm: bool,
}
pub async fn agent(project: &Project, args: &AgentArgs, json_mode: bool) -> Result<Value> {
    if let Some(id) = &args.session {
        return if let Some(proposal) = &args.apply_proposal {
            nimo_agent::apply_proposal(
                project,
                id,
                proposal,
                args.confirm,
                nimo_assets::Actor::Director,
            )
        } else {
            nimo_agent::read_session(project, id)
        };
    }
    if args.apply_proposal.is_some() {
        return Err(Error::new(
            2,
            "SESSION_REQUIRED",
            "--apply-proposal requires --session",
        ));
    }
    if let Some(id) = &args.allow_voice
        && project.entity(id)?.kind != "character"
    {
        return Err(Error::new(2, "INVALID_VOICE_ENTITY", "Choose a character"));
    }
    if let Some(id) = &args.allow_performance {
        project.scene(id)?;
    }
    if let Some(scene) = &args.allow_production {
        project.scene(scene)?;
    }
    if let Some(entity) = &args.allow_reference {
        project.entity(entity)?;
    }
    if let Some(instruction) = &args.instruction {
        let approved = if std::io::stdin().is_terminal() && !json_mode {
            crate::workflow::confirm(
                &crate::workflow::SpendArgs {
                    budget_usd: args.budget_usd,
                    approve_spend: args.approve_spend,
                },
                json_mode,
                &json!({"task":"Director agent session","provider":"OpenRouter","data_egress":"Instruction and relevant project context; approved visual inputs if reference generation is granted. Granted voice batches send design prompts and passages or directed dialogue to ElevenLabs.","voice_grant":args.allow_voice,"performance_grant":args.allow_performance,"budget_usd":args.budget_usd,"production_scene_grant":args.allow_production,"reference_entity_grant":args.allow_reference}),
            )?
        } else {
            args.approve_spend
        };
        return turn(project, args, instruction, args.budget_usd, approved).await;
    }
    if !std::io::stdin().is_terminal() || json_mode {
        return Err(Error::new(
            2,
            "AGENT_TTY_REQUIRED",
            "Interactive director requires a terminal; supply a one-shot instruction for scripts",
        ));
    }
    eprintln!(
        "Nimo Studio — {}\nDirector: /help, /status, /budget USD, /quit. No inference is paid until you authorize a cap.",
        project.config.title
    );
    let mut remaining = args.budget_usd;
    let mut approved = false;
    let mut turns = 0;
    loop {
        eprint!("You > ");
        std::io::stderr().flush()?;
        let mut line = String::new();
        if std::io::stdin().read_line(&mut line)? == 0 {
            break;
        }
        let line = line.trim();
        match line {
            "/quit" | "/exit" => break,
            "/help" => {
                eprintln!(
                    "/status reads local metadata. /budget USD sets a session cap. Natural-language instructions use a bounded paid agent. Apply a proposal with the explicit command printed in its result."
                );
                continue;
            }
            "/status" => {
                eprintln!(
                    "{}",
                    serde_json::to_string_pretty(
                        &json!({"project":project.config.title,"scenes":project.scenes.iter().map(|s|&s.document.metadata).collect::<Vec<_>>(),"remaining_cap_usd":remaining})
                    )?
                );
                continue;
            }
            "" => continue,
            _ => {}
        }
        if let Some(value) = line.strip_prefix("/budget ") {
            remaining = Some(value.parse()?);
            approved = false;
            continue;
        }
        if remaining.is_none() {
            eprintln!("Set an explicit session cap with /budget USD before remote inference.");
            continue;
        }
        if !approved {
            approved = crate::workflow::confirm(
                &crate::workflow::SpendArgs {
                    budget_usd: remaining,
                    approve_spend: false,
                },
                false,
                &json!({"task":"Director session","provider":"OpenRouter","data_egress":"Your instructions and relevant project context; approved visual inputs if reference generation is granted. Granted voice batches send design prompts and passages or directed dialogue to ElevenLabs.","voice_grant":args.allow_voice,"performance_grant":args.allow_performance,"cap_usd":remaining,"production_scene_grant":args.allow_production,"reference_entity_grant":args.allow_reference}),
            )?;
            if !approved {
                continue;
            }
        }
        let mut current = Project::load(&project.root)?;
        nimo_core::config::apply_effective(&mut current)?;
        match turn(&current, args, line, remaining, true).await {
            Ok(value) => {
                let ledger: nimo_production::ledger::Ledger =
                    serde_json::from_value(value["ledger"].clone())?;
                let spent = ledger.committed()?;
                remaining = remaining.map(|cap| Usd(cap.0.saturating_sub(spent.0)));
                eprintln!("Director > {}", serde_json::to_string_pretty(&value)?);
                turns += 1;
            }
            Err(error) => {
                if let Ok(ledger) = serde_json::from_value::<nimo_production::ledger::Ledger>(
                    error.context["ledger"].clone(),
                ) {
                    let spent = ledger.committed()?;
                    remaining = remaining.map(|cap| Usd(cap.0.saturating_sub(spent.0)));
                } else {
                    remaining = Some(Usd(0));
                }
                eprintln!("{error}");
            }
        }
    }
    Ok(json!({"session_closed":true,"completed_turns":turns,"remaining_cap_usd":remaining}))
}
async fn turn(
    project: &Project,
    args: &AgentArgs,
    instruction: &str,
    budget: Option<Usd>,
    approved: bool,
) -> Result<Value> {
    let provider = nimo_provider::openrouter::OpenRouter::from_env()?;
    let stager = crate::workflow::stager(project, provider.fixture())?;
    let scene = instruction
        .split(|c: char| !c.is_ascii_alphanumeric())
        .find(|word| nimo_core::project::valid_scene_id(word))
        .map(str::to_owned);
    nimo_agent::run(
        project,
        &nimo_agent::AgentOptions {
            reference_entity_grant: args.allow_reference.clone(),
            voice_grant: args.allow_voice.clone(),
            performance_grant: args.allow_performance.clone(),
            instruction: instruction.into(),
            model: args.model.clone(),
            budget,
            approved,
            production_scene_grant: args.allow_production.clone(),
            context_scene: scene,
        },
        &provider,
        stager.as_ref(),
    )
    .await
}
