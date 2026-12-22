use super::*;
use nimo_production::voices::{self, Task};
use nimo_provider::voices::{ElevenLabs, VoiceProvider};

pub(super) fn tools() -> Vec<Value> {
    let selection = json!({"type":"array","items":{"type":"string"}});
    let direction = object(
        json!({"emotion":{"type":"string"},"delivery":{"type":"string"},"speed":{"type":"number","minimum":0.7,"maximum":1.2},"offset_seconds":{"type":"number"},"target_seconds":{"type":"number"},"pause_after_words":{"type":"array","items":{"type":"integer","minimum":1}}}),
        vec![],
    );
    let instruction = object(
        json!({"shot":{"type":"string"},"turn":{"type":"integer","minimum":1},"direction":direction}),
        vec!["shot", "turn", "direction"],
    );
    vec![
        tool(
            "generate_voice_candidates",
            "Create one explicitly granted original casting batch. Derive the 20–1000 character description from the character. Write an original noncanonical 100–1000 character audition passage.",
            object(
                json!({"character":{"type":"string"},"prompt":{"type":"string"},"passage":{"type":"string"}}),
                vec!["character", "prompt", "passage"],
            ),
        ),
        tool(
            "inspect_voice_candidates",
            "Read audition identities, prompts, durations and status without audio or provider handles.",
            object(json!({"character":{"type":"string"}}), vec!["character"]),
        ),
        tool(
            "audition_voices",
            "Build a local numbered WAV and timeline for director listening.",
            object(
                json!({"character":{"type":"string"},"selections":selection}),
                vec!["character"],
            ),
        ),
        tool(
            "propose_performance_direction",
            "Propose all scene directions for director confirmation. Use short delivery tags, natural speed and one-based word positions for brief pauses.",
            object(
                json!({"scene_id":{"type":"string"},"directions":{"type":"array","items":instruction}}),
                vec!["scene_id", "directions"],
            ),
        ),
        tool(
            "inspect_performances",
            "Read current directions and recording IDs, durations and approval status for a scene.",
            object(json!({"scene_id":{"type":"string"}}), vec!["scene_id"]),
        ),
        tool(
            "generate_performance_candidates",
            "Generate approved-voice dialogue readings within a single host-granted scene. Optional shot and one-based turn. Three variants by default.",
            object(
                json!({"scene_id":{"type":"string"},"shot":{"type":"string"},"turn":{"type":"integer"},"variants":{"type":"integer","minimum":1,"maximum":10}}),
                vec!["scene_id"],
            ),
        ),
        tool(
            "preview_performances",
            "Create a local provisional scene WAV. Optionally specify one-based variant and individual performance ID overrides.",
            object(
                json!({"scene_id":{"type":"string"},"variant":{"type":"integer"},"selections":selection}),
                vec!["scene_id"],
            ),
        ),
    ]
}
pub(super) fn selections(args: &Value) -> Result<Vec<String>> {
    Ok(serde_json::from_value(
        args.get("selections").cloned().unwrap_or(json!([])),
    )?)
}
pub(super) fn inspect(p: &Project, scene: &str) -> Result<Value> {
    let s = p.scene(scene)?;
    let all = nimo_assets::performances::list(p, None, false)?;
    let readings=all.iter().filter(|r|s.shots.iter().any(|shot|shot.metadata.id==r.shot_id)).map(|r|json!({"id":r.id,"shot":r.shot_id,"turn":r.turn,"duration_seconds":r.duration_seconds,"status":r.status,"variant":r.generation.as_ref().map(|g|g.variant)})).collect::<Vec<_>>();
    Ok(json!({"directions":voices::directions(p,s)?,"readings":readings}))
}

pub(super) async fn generate(
    p: &Project,
    session: &mut Session,
    options: &AgentOptions,
    name: &str,
    args: &Value,
) -> Result<Value> {
    let denied = || {
        Error::new(
            7,
            "DIRECTOR_APPROVAL_REQUIRED",
            "Only one generation batch per explicit character or scene grant is permitted",
        )
    };
    let task = if name == "generate_voice_candidates" {
        check_fields(args, &["character", "prompt", "passage"])?;
        let character = string(args, "character")?;
        if options.voice_grant.as_deref() != Some(character) || session.voice_started {
            return Err(denied());
        }
        Task::Cast {
            character: character.into(),
            prompt: string(args, "prompt")?.into(),
            passage: string(args, "passage")?.into(),
        }
    } else {
        check_fields(args, &["scene_id", "shot", "turn", "variants"])?;
        let scene = string(args, "scene_id")?;
        if options.performance_grant.as_deref() != Some(scene) || session.performance_started {
            return Err(denied());
        }
        Task::Perform {
            scene: scene.into(),
            shot: args
                .get("shot")
                .map(|_| string(args, "shot").map(str::to_owned))
                .transpose()?,
            turn: args
                .get("turn")
                .cloned()
                .map(serde_json::from_value)
                .transpose()?,
            variants: args
                .get("variants")
                .cloned()
                .map(serde_json::from_value)
                .transpose()?
                .unwrap_or(3),
        }
    };
    let provider = ElevenLabs::from_env()?;
    if provider.fixture() != session.fixture {
        return Err(Error::new(
            4,
            "FIXTURE_MISMATCH",
            "Agent and voice providers must use the same fixture mode",
        ));
    }
    let remaining = Usd(session
        .ledger
        .budget_usd
        .0
        .saturating_sub(session.ledger.committed()?.0));
    let quote = voices::quote(p, &task, &provider, Some(remaining))?;
    let quote = voices::quote(p, &task, &provider, Some(quote.maximum_usd))?;
    let operation = session
        .ledger
        .reserve("voice_allocation", quote.maximum_usd)?;
    if task.scene().is_some() {
        session.performance_started = true
    } else {
        session.voice_started = true
    }
    persist(p, session)?;
    let run = voices::generate(p, &quote, true, Some(operation.clone()), &provider).await;
    // The parent holds the full suballocation. Project totals count child operations once.
    session.ledger.state(&operation, "unknown")?;
    if run.as_ref().is_err_and(|e| e.code == "VOICE_USAGE_OVERRUN") {
        session.ledger.overrun = true;
    }
    persist(p, session)?;
    Ok(run?.summary())
}
