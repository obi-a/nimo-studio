use crate::*;
use nimo_core::fs::{Lock, hash_bytes};
use nimo_media::run;
use std::process::Command;

pub(crate) fn command(engine: &Ffmpeg) -> Command {
    let mut c = Command::new(&engine.ffmpeg);
    c.args([
        "-hide_banner",
        "-loglevel",
        "error",
        "-nostdin",
        "-n",
        "-threads",
        "1",
        "-filter_complex_threads",
        "1",
        "-filter_threads",
        "1",
    ]);
    c
}
pub(crate) fn input(c: &mut Command, path: &Path) {
    c.args(["-protocol_whitelist", "file,pipe", "-i"]).arg(path);
}
fn publish_dir(project: &Project, root: &Path, prefix: &str) -> Result<(u32, PathBuf)> {
    fs::create_dir_all(root)?;
    for version in 1..=999999 {
        let path = root.join(format!("{prefix}-v{version:03}"));
        // Validate the destination against symlinks as well as ordinary paths.
        safe_join(
            &project.root,
            path.strip_prefix(&project.root)
                .map_err(|_| invalid("Output outside project"))?,
        )?;
        if !path.exists() {
            return Ok((version, path));
        }
    }
    Err(invalid("No output version available"))
}
fn finish(c: &mut Command, output: &Path) {
    c.args([
        "-c:v",
        "libx264",
        "-preset",
        "fast",
        "-pix_fmt",
        "yuv420p",
        "-threads",
        "1",
        "-c:a",
        "aac",
        "-ar",
        "48000",
        "-ac",
        "2",
        "-movflags",
        "+faststart",
    ])
    .arg(output);
}
fn total_seconds(frames: u64, output: &Output) -> f64 {
    frames as f64 / output.fps.value()
}

fn verify_output(
    engine: &Ffmpeg,
    path: &Path,
    frames: u64,
    output: &Output,
) -> Result<nimo_media::Probe> {
    let probe = engine.probe(path)?;
    let actual = probe.streams["streams"]
        .as_array()
        .and_then(|streams| streams.iter().find(|s| s["codec_type"] == "video"))
        .and_then(|s| s["nb_frames"].as_str())
        .and_then(|s| s.parse::<u64>().ok());
    if actual != Some(frames)
        || (probe.duration_seconds - total_seconds(frames, output)).abs() > 0.1
        || !probe.audio
    {
        return Err(Error::new(
            8,
            "EDIT_TIMING_MISMATCH",
            "Rendered frame count, duration, or audio differs from the plan",
        ));
    }
    let mut decode = command(engine);
    decode.arg("-xerror");
    input(&mut decode, path);
    decode.args(["-map", "0:v:0", "-map", "0:a:0", "-f", "null", "-"]);
    run(&mut decode)?;
    Ok(probe)
}

pub fn render(project: &Project, plan: &EditPlan, engine: &Ffmpeg) -> Result<Value> {
    let checked = validate(project, plan, engine)?;
    let _lock = Lock::acquire(&safe_join(
        &project.root,
        format!(".nimo/state/editorial-render-{}.lock", plan.scene_id),
    )?)?;
    let root = compiled(project, &plan.scene_id)?;
    let (version, destination) = publish_dir(project, &root, "edit")?;
    let bytes = checked
        .picture_paths
        .iter()
        .chain(&checked.audio_paths)
        .try_fold(0u64, |sum, p| -> Result<u64> {
            sum.checked_add(fs::metadata(p)?.len())
                .ok_or_else(|| invalid("Source size overflow"))
        })?;
    nimo_core::storage::ensure_capacity(
        &root,
        bytes.saturating_mul(4).saturating_add(64 * 1024 * 1024),
    )?;
    let stage = tempfile::tempdir_in(&root)?;
    let output = stage.path().join("review.mp4");
    let mut c = command(engine);
    c.current_dir(stage.path());
    for path in checked.picture_paths.iter().chain(&checked.audio_paths) {
        input(&mut c, path);
    }
    let mut graph = vec![];
    let fps = plan.output.fps.ffmpeg();
    for (i, clip) in plan.picture.iter().enumerate() {
        let t = &clip.transform;
        let mut filters = format!(
            "[{i}:v:0]trim=start={:.9}:end={:.9},setpts=(PTS-STARTPTS)/{:.9}",
            clip.source_in.seconds(),
            clip.source_out.seconds(),
            clip.speed.value()
        );
        if let Some(crop) = &t.crop {
            filters.push_str(&format!(
                ",crop={}:{}:{}:{}",
                crop.width, crop.height, crop.x, crop.y
            ));
        }
        filters.push_str(&format!(",fps={fps},scale={}:{}:force_original_aspect_ratio=decrease,pad={}:{}:(ow-iw)/2:(oh-ih)/2,setsar=1,format=yuv420p",plan.output.width,plan.output.height,plan.output.width,plan.output.height));
        if t.zoom_start != 1.0 || t.zoom_end != 1.0 {
            filters.push_str(&format!(",zoompan=z='{:.9}+({:.9}-{:.9})*on/{}':x='iw/2-iw/zoom/2':y='ih/2-ih/zoom/2':d=1:s={}x{}:fps={fps}",t.zoom_start,t.zoom_end,t.zoom_start,clip.frames.saturating_sub(1).max(1),plan.output.width,plan.output.height));
        }
        filters.push_str(&format!(
            ",eq=brightness={}:contrast={}:saturation={},colorbalance=rs={}:bs={}",
            t.exposure,
            t.contrast,
            t.saturation,
            t.temperature * 0.2,
            -t.temperature * 0.2
        ));
        // Padding also absorbs rounding at the source/output timebase boundary.
        filters.push_str(&format!(
            ",tpad=stop_mode=clone:stop_duration={:.9},trim=end_frame={},setpts=PTS-STARTPTS",
            total_seconds(clip.hold_frames + 2, &plan.output),
            clip.frames
        ));
        if clip.transition.kind == TransitionKind::Fade {
            filters.push_str(&format!(
                ",fade=t=in:st=0:d={:.9}",
                total_seconds(clip.transition.frames, &plan.output)
            ));
        }
        filters.push_str(&format!("[p{i}]"));
        graph.push(filters);
    }
    let mut last = "p0".to_owned();
    for i in 1..plan.picture.len() {
        let clip = &plan.picture[i];
        let next = format!("join{i}");
        if clip.transition.kind == TransitionKind::Dissolve {
            graph.push(format!(
                "[{last}][p{i}]xfade=transition=fade:duration={:.9}:offset={:.9}[{next}]",
                total_seconds(clip.transition.frames, &plan.output),
                total_seconds(clip.at_frame, &plan.output)
            ));
        } else {
            graph.push(format!("[{last}][p{i}]concat=n=2:v=1:a=0[{next}]"));
        }
        last = next;
    }
    for (i, title) in plan.titles.iter().enumerate() {
        let file = format!("title{i}.txt");
        fs::write(stage.path().join(&file), &title.text)?;
        let y = match title.position {
            TitlePosition::Top => "h*0.08",
            TitlePosition::Center => "(h-text_h)/2",
            TitlePosition::Bottom => "h-text_h-h*0.08",
        };
        let next = format!("title{i}");
        graph.push(format!("[{last}]drawtext=textfile={file}:expansion=none:fontsize={}:fontcolor=white:box=1:boxcolor=black@0.5:boxborderw=8:x=(w-text_w)/2:y={y}:enable='gte(n,{})*lt(n,{})'[{next}]",title.size,title.at_frame,title.at_frame+title.frames));
        last = next;
    }
    let mut labels = vec![];
    for (i, audio) in plan.audio.iter().enumerate() {
        let n = plan.picture.len() + i;
        let mut filter = format!(
            "[{n}:a:0]aresample=48000,aformat=channel_layouts=stereo,atrim=start_sample={}:end_sample={},asetpts=PTS-STARTPTS,volume={}dB",
            audio.source_in_sample, audio.source_out_sample, audio.gain_db
        );
        if audio.fade_in_samples > 0 {
            filter.push_str(&format!(",afade=t=in:ss=0:ns={}", audio.fade_in_samples));
        }
        if audio.fade_out_samples > 0 {
            filter.push_str(&format!(
                ",afade=t=out:ss={}:ns={}",
                audio.source_out_sample - audio.source_in_sample - audio.fade_out_samples,
                audio.fade_out_samples
            ));
        }
        filter.push_str(&format!(",adelay={}S:all=1[a{i}]", audio.at_sample));
        graph.push(filter);
        labels.push(format!("a{i}"));
    }
    // Split the dialogue sidechain once per background track that requests ducking.
    let ducks = plan
        .audio
        .iter()
        .enumerate()
        .filter(|(_, a)| a.duck_for_dialogue)
        .map(|(i, _)| i)
        .collect::<Vec<_>>();
    let dialogue = checked
        .dialogue_tracks
        .iter()
        .enumerate()
        .filter(|(_, d)| **d)
        .map(|(i, _)| i)
        .collect::<Vec<_>>();
    if !ducks.is_empty() && !dialogue.is_empty() {
        let mut dlabels = String::new();
        for i in &dialogue {
            graph.push(format!("[a{i}]asplit=2[main{i}][key{i}]"));
            labels[*i] = format!("main{i}");
            dlabels.push_str(&format!("[key{i}]"));
        }
        graph.push(format!(
            "{dlabels}amix=inputs={}:normalize=0,apad,asplit={}{}",
            dialogue.len(),
            ducks.len(),
            (0..ducks.len())
                .map(|i| format!("[side{i}]"))
                .collect::<String>()
        ));
        for (side, i) in ducks.iter().enumerate() {
            graph.push(format!("[a{i}][side{side}]sidechaincompress=threshold=0.03:ratio=6:attack=20:release=300[duck{i}]"));
            labels[*i] = format!("duck{i}");
        }
    }
    let end_samples = samples(total_seconds(checked.frames, &plan.output));
    if labels.is_empty() {
        graph.push(format!(
            "anullsrc=r=48000:cl=stereo,atrim=end_sample={end_samples}[mix]"
        ));
    } else {
        graph.push(format!("{}amix=inputs={}:normalize=0,alimiter=limit=0.95:latency=1,apad,atrim=end_sample={end_samples}[mix]",labels.iter().map(|s|format!("[{s}]")).collect::<String>(),labels.len()));
    }
    c.args([
        "-filter_complex",
        &graph.join(";"),
        "-map",
        &format!("[{last}]"),
        "-map",
        "[mix]",
        "-frames:v",
        &checked.frames.to_string(),
        "-t",
        &format!("{:.9}", total_seconds(checked.frames, &plan.output)),
    ]);
    finish(&mut c, &output);
    run(&mut c)?;
    let probe = verify_output(engine, &output, checked.frames, &plan.output)?;
    let relative = destination
        .strip_prefix(&project.root)
        .map_err(|_| invalid("Output outside project"))?;
    let plan_bytes = serde_json::to_vec_pretty(plan)?;
    fs::write(stage.path().join("plan.json"), &plan_bytes)?;
    let timeline = json!({"picture":plan.picture,"audio":plan.audio,"fps":plan.output.fps,"sample_rate":SAMPLE_RATE,"frames":checked.frames});
    write_json(&stage.path().join("timeline.json"), &timeline, false)?;
    let manifest = json!({"schema":"nimo-edit-render/0.1","version":version,"scene_id":plan.scene_id,"path":relative.join("review.mp4"),"sha256":hash(&output)?,"plan_sha256":hash_bytes(&plan_bytes),"timeline_sha256":hash(&stage.path().join("timeline.json"))?,"fixture":checked.fixture,"partial":false,"status":"provisional","duration_seconds":probe.duration_seconds,"frames":checked.frames,"output":plan.output,"warnings":checked.warnings,"human_reviews":checked.source_reviews,"lip_sync":"not_verified"});
    write_json(&stage.path().join("manifest.json"), &manifest, false)?;
    // The lock prevents competing writers. Renaming publishes all four files together.
    fs::rename(stage.path(), &destination)?;
    Ok(manifest)
}

pub fn validate_film(project: &Project, plan: &FilmPlan, engine: &Ffmpeg) -> Result<Value> {
    if plan.schema != FILM_SCHEMA || plan.scenes.is_empty() || plan.scenes.len() > 1000 {
        return Err(invalid("Expected a nonempty nimo-film/0.1 scene sequence"));
    }
    let mut scenes = vec![];
    let mut output: Option<Output> = None;
    for entry in &plan.scenes {
        let dir = version_path(project, &entry.scene_id, entry.version)?;
        let manifest: Value = serde_json::from_slice(&fs::read(dir.join("manifest.json"))?)?;
        let plan_bytes = fs::read(dir.join("plan.json"))?;
        if manifest["schema"] != "nimo-edit-render/0.1"
            || manifest["scene_id"] != entry.scene_id
            || manifest["version"] != entry.version
            || manifest["sha256"] != entry.sha256
            || hash(&dir.join("review.mp4"))? != entry.sha256
            || manifest["plan_sha256"] != hash_bytes(&plan_bytes)
            || manifest["timeline_sha256"] != hash(&dir.join("timeline.json"))?
        {
            return Err(invalid(
                "Scene render or its immutable records have changed",
            ));
        }
        let edit: EditPlan = serde_json::from_slice(&plan_bytes)?;
        let checked = validate(project, &edit, engine)?;
        if output.as_ref().is_some_and(|o| *o != edit.output) {
            return Err(invalid(
                "Film scenes must use the same output dimensions and rational frame rate",
            ));
        }
        if plan.transition_frames >= checked.frames {
            return Err(invalid("Film transition exceeds a scene's duration"));
        }
        // Cross-scene dissolves cannot remove or overlap protected dialogue.
        if plan.transition_frames > 0 && !edit.audio.is_empty() {
            return Err(invalid(
                "Film dissolves currently require silent scene edits; preserve speech using a scene edit",
            ));
        }
        output = Some(edit.output.clone());
        scenes.push(json!({"scene_id":entry.scene_id,"version":entry.version,"path":dir.strip_prefix(&project.root).map_err(|_|invalid("Scene outside project"))?.join("review.mp4"),"fixture":checked.fixture,"frames":checked.frames,"sha256":entry.sha256}));
    }
    Ok(json!({"valid":true,"scenes":scenes,"output":output}))
}
pub fn render_film(project: &Project, plan: &FilmPlan, engine: &Ffmpeg) -> Result<Value> {
    let checked = validate_film(project, plan, engine)?;
    let _lock = Lock::acquire(&safe_join(&project.root, ".nimo/state/film-render.lock")?)?;
    let root = safe_join(&project.root, "compiled")?;
    let (version, destination) = publish_dir(project, &root, "film")?;
    let stage = tempfile::tempdir_in(&root)?;
    let mut c = command(engine);
    let mut graph = vec![];
    let scenes = checked["scenes"]
        .as_array()
        .ok_or_else(|| invalid("Invalid scene sequence"))?;
    let output: Output = serde_json::from_value(checked["output"].clone())?;
    let mut frames = 0u64;
    let mut last_v = String::new();
    let mut last_a = String::new();
    for (i, scene) in scenes.iter().enumerate() {
        input(
            &mut c,
            &safe_join(
                &project.root,
                scene["path"]
                    .as_str()
                    .ok_or_else(|| invalid("Missing scene path"))?,
            )?,
        );
        graph.push(format!(
            "[{i}:v]setpts=PTS-STARTPTS[v{i}];[{i}:a]asetpts=PTS-STARTPTS[a{i}]"
        ));
        if i == 0 {
            last_v = "v0".into();
            last_a = "a0".into();
            frames = scene["frames"].as_u64().unwrap_or(0);
            continue;
        }
        let (next_v, next_a) = (format!("outv{i}"), format!("outa{i}"));
        if plan.transition_frames > 0 {
            graph.push(format!("[{last_v}][v{i}]xfade=transition=fade:duration={}:offset={}[{next_v}];[{last_a}][a{i}]acrossfade=ns={}[{next_a}]",total_seconds(plan.transition_frames,&output),total_seconds(frames-plan.transition_frames,&output),samples(total_seconds(plan.transition_frames,&output))));
        } else {
            graph.push(format!(
                "[{last_v}][{last_a}][v{i}][a{i}]concat=n=2:v=1:a=1[{next_v}][{next_a}]"
            ));
        }
        frames += scene["frames"].as_u64().unwrap_or(0) - plan.transition_frames;
        last_v = next_v;
        last_a = next_a;
    }
    c.args([
        "-filter_complex",
        &graph.join(";"),
        "-map",
        &format!("[{last_v}]"),
        "-map",
        &format!("[{last_a}]"),
        "-frames:v",
        &frames.to_string(),
    ]);
    let movie = stage.path().join("review.mp4");
    finish(&mut c, &movie);
    run(&mut c)?;
    verify_output(engine, &movie, frames, &output)?;
    let manifest = json!({"schema":"nimo-film-render/0.1","version":version,"path":destination.strip_prefix(&project.root).map_err(|_|invalid("Output outside project"))?.join("review.mp4"),"sha256":hash(&movie)?,"plan":plan,"scenes":scenes,"fixture":scenes.iter().any(|s|s["fixture"]==true),"partial":false,"status":"provisional","frames":frames,"lip_sync":"not_verified"});
    write_json(&stage.path().join("manifest.json"), &manifest, false)?;
    write_json(&stage.path().join("plan.json"), plan, false)?;
    fs::rename(stage.path(), &destination)?;
    Ok(manifest)
}
