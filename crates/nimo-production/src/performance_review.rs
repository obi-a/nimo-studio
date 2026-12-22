//! Narrow candidate-only test. Reuse the normal approvals, reservation, job and QC path.
use super::*;
use nimo_provider::performance_delivery::{LIMIT, Lease, MODE};
use std::io::Read;

// A lease is deliberately memory-only. Let a graceful termination during
// polling unwind to the deletion path without racing the chargeable POST.
async fn stop_signal() {
    #[cfg(unix)]
    if let Ok(mut term) = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
    {
        tokio::select! {
            Some(()) = term.recv() => return,
            Ok(()) = tokio::signal::ctrl_c() => return,
            else => {}
        }
    }
    if tokio::signal::ctrl_c().await.is_err() {
        std::future::pending::<()>().await;
    }
}

async fn poll_with_cleanup(
    polling: impl Future<Output = Result<()>>,
    stop: impl Future<Output = ()>,
    cleanup: impl Future<Output = Result<()>>,
) -> (Result<()>, bool) {
    let result = tokio::select! {
        biased;
        result = polling => result,
        () = stop => Err(Error::new(130, "CANCELLED",
            "Local polling interrupted. Resume the existing job to check its result and cost.")),
    };
    (result, cleanup.await.is_ok())
}

pub(super) fn check_scope(
    project: &Project,
    scene_id: &str,
    options: &ProduceOptions,
    provider: &dyn ModelProvider,
) -> Result<()> {
    if options.only_shot.is_none()
        || options.skip_dialogue
        || options.experimental_native_audio
        || options
            .max_attempts
            .unwrap_or(project.config.production.max_attempts_per_shot)
            != 1
        || options.video_model.as_deref() != Some("alibaba/wan-3.0")
        || provider.fixture()
        || provider.endpoint() != "OpenRouter API at https://openrouter.ai"
    {
        return Err(Error::new(
            4,
            "INVALID_PERFORMANCE_REVIEW",
            "Choose shot generate, alibaba/wan-3.0 and one attempt with approved dialogue on the official endpoint",
        ));
    }
    let (scene, shot) = project.shot(options.only_shot.as_deref().expect("checked above"))?;
    if scene.document.metadata.id != scene_id
        || shot.metadata.dialogue.len() != 1
        || shot.metadata.characters.len() != 1
        || shot.metadata.characters[0] != shot.metadata.dialogue[0].speaker
    {
        return Err(Error::new(
            4,
            "SINGLE_PERFORMANCE_REQUIRED",
            "Choose a single speaker close-up with one assigned line",
        ));
    }
    Ok(())
}

pub(super) fn direction(
    project: &Project,
    scene: &Scene,
    shot: &Document<ShotMeta>,
    model: &ModelCaps,
    references: &[&ResolvedReference],
    frames: bool,
    engine: &Ffmpeg,
) -> Result<String> {
    if frames || references.is_empty() || !model.supports_performance_reference() {
        return Err(Error::new(
            4,
            "UNVERIFIED_PERFORMANCE_INPUT",
            "Require Wan 3.0 audio and image reference support with verified pricing",
        ));
    }
    let p = nimo_assets::performances::approved_for_turn(project, &shot.metadata.id, 1)?
        .ok_or_else(|| {
            Error::new(
                4,
                "PERFORMANCE_APPROVAL_REQUIRED",
                "Approve the scripted performance before video generation",
            )
        })?;
    let voice = nimo_assets::voice(project, &p.speaker)?;
    if p.fixture
        || voice.fixture
        || voice.rights != "original-fiction"
        || p.rights != "original-fiction"
        || voice.extra.get("source").and_then(Value::as_str) != Some("voice-design")
        || p.generation
            .as_ref()
            .is_none_or(|g| g.provider != "elevenlabs")
    {
        return Err(Error::new(
            4,
            "VOICE_RIGHTS_REQUIRED",
            "Use an approved original fictional Voice Design performance",
        ));
    }
    let file = nimo_core::storage::resolve(project, &p.path)?;
    if fs::metadata(&file)?.len() > LIMIT as u64 {
        return Err(Error::new(
            4,
            "PERFORMANCE_TOO_LARGE",
            "Wan accepts up to 15 MB",
        ));
    }
    let probe = engine.inspect_audio(&file)?;
    if probe.codec != "mp3"
        || !(1.0..=15.0).contains(&probe.duration_seconds)
        || (probe.duration_seconds - p.duration_seconds).abs() > 0.05
    {
        return Err(Error::new(
            4,
            "INVALID_PERFORMANCE_AUDIO",
            "Expected an approved 1 to 15 second MP3 matching its recorded duration",
        ));
    }
    let offset = voices::performance_offset(&p, &shot.metadata.dialogue[0]).unwrap_or_default();
    let visual = references
        .iter()
        .enumerate()
        .map(|(n, r)| format!("Image {} shows {} ({}).", n + 1, r.entity, r.asset.role))
        .collect::<Vec<_>>()
        .join(" ");
    let layout = nimo_core::spatial::resolve(project, scene, &shot.metadata)?
        .map(|l| l.direction())
        .unwrap_or_default();
    let time = scene
        .document
        .metadata
        .extra
        .get("time_of_day")
        .and_then(Value::as_str)
        .unwrap_or("as shown");
    Ok(format!(
        "One continuous photoreal live-action close-up of {} at {time}. {visual} Keep the face, hair, eyewear, clothes, restraints and lighting consistent. Stay tight on the speaker's eyes and mouth. Keep the background softly defocused and distant scenery out of frame. No cuts, subtitles or added text.\n{layout}\n{}\nVoice timbre reference Audio 1. Lip sync. Use the supplied English performance exactly once, beginning at {offset:.2} seconds and lasting {:.2} seconds. Preserve its vocal identity, pitch, natural breathing, phrasing, pauses and emotional timing. Match lip closures, cheeks and expression to that recording. Only {} speaks, saying exactly \"{}\". Hold a silent, natural reaction after the last word. Keep dialogue clear, intimate and present, with quiet location ambience. No other voices or music.",
        p.speaker, shot.body, p.duration_seconds, p.speaker, p.transcript
    ))
}

pub(super) async fn execute(
    project: &Project,
    run: &mut Run,
    provider: &dyn ModelProvider,
    stager: &dyn AssetStager,
    engine: &Ffmpeg,
) -> Result<()> {
    let [plan] = run.quote.shots.as_slice() else {
        return Err(Error::new(
            4,
            "SINGLE_PERFORMANCE_REQUIRED",
            "Expected one quoted shot",
        ));
    };
    if plan.input_mode != MODE || run.fixture || !plan.native_audio || run.quote.max_attempts != 1 {
        return Err(Error::new(
            4,
            "INVALID_PERFORMANCE_REVIEW",
            "Missing approved performance reference plan",
        ));
    }
    let plan = plan.clone();
    let current = nimo_assets::performances::approved_for_turn(project, &plan.shot_id, 1)?;
    let p = current
        .as_ref()
        .ok_or_else(|| Error::new(4, "PERFORMANCE_APPROVAL_REQUIRED", "Approval missing"))?;
    if serde_json::to_value(p)? != serde_json::to_value(&plan.audio[0].performance)? {
        return Err(Error::new(
            7,
            "PERFORMANCE_CHANGED",
            "Quoted performance changed",
        ));
    }
    for r in &plan.references {
        nimo_assets::verify(project, &r.entity, &r.asset)?;
    }
    let mut bytes = Vec::new();
    fs::File::open(nimo_core::storage::resolve(project, &p.path)?)?
        .take(LIMIT as u64 + 1)
        .read_to_end(&mut bytes)?;
    check_cancel(project, run)?;
    state(project, run, "staging_performance")?;
    let (lease, reference, scanned) = Lease::upload(&bytes, &p.sha256).await?;
    run.consent["temporary_audio_host_scanned"] = json!(scanned);
    if !scanned {
        run.warnings.push(
            "Temporary host scanning disabled. Verified MP3 metadata, risk flags and downloaded bytes against the locally decoded, approved recording.".into(),
        );
    }
    let submission = submit(
        project,
        run,
        &plan,
        VideoAudio::Reference(reference),
        1,
        provider,
        stager,
    )
    .await;
    let polling = async {
        match submission? {
            Some(index) => complete(project, run, index, provider, engine).await,
            None => Err(unresolved_video_error(run).unwrap_or_else(|| {
                Error::new(
                    5,
                    "SUBMISSION_UNCERTAIN",
                    "Check job status before any new purchase",
                )
            })),
        }
    };
    let (result, deleted) = poll_with_cleanup(polling, stop_signal(), lease.delete()).await;
    run.consent["temporary_audio_deletion_confirmed"] = json!(deleted);
    if !deleted {
        run.warnings.push(
            "Could not confirm early deletion of temporary audio. One-hour expiry requested."
                .into(),
        );
    }
    persist(project, run)?;
    result?;
    finalize(project, run, engine, true, false)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::future::{pending, ready};

    #[tokio::test]
    async fn interruption_still_runs_cleanup_and_reports_its_result() {
        let mut cleaned = false;
        let (result, confirmed) = poll_with_cleanup(pending(), ready(()), async {
            cleaned = true;
            Ok(())
        })
        .await;
        assert!(cleaned && confirmed);
        assert_eq!(result.unwrap_err().code, "CANCELLED");
        let (result, confirmed) = poll_with_cleanup(ready(Ok(())), pending(), async {
            Err(Error::new(
                5,
                "AUDIO_DELIVERY_FAILED",
                "Fixture deletion failure",
            ))
        })
        .await;
        assert!(result.is_ok() && !confirmed);
    }
}
