use crate::*;
use nimo_media::run;
use std::process::Command;

pub fn resolve(project: &Project, source: &str) -> Result<(PathBuf, Value)> {
    for scene in &project.scenes {
        for take in media::takes(project, scene)? {
            if take.id == source {
                verify_bytes(project, &take)?;
                return Ok((
                    nimo_core::storage::resolve(project, &take.path)?,
                    json!({"take_id":take.id,"sha256":take.sha256,"fixture":take.fixture}),
                ));
            }
        }
    }
    let path = nimo_core::storage::resolve(project, source)?;
    let digest = hash(&path)?;
    let native = path.parent().map(|p| p.join("manifest.json"));
    let legacy = path.with_extension("manifest.json");
    let manifest = native.filter(|p| p.is_file()).unwrap_or(legacy);
    let provenance = if manifest.is_file() {
        let value: Value = serde_json::from_slice(&fs::read(&manifest)?)?;
        if value["sha256"] != digest {
            return Err(invalid(
                "Rendered source hash no longer matches its manifest",
            ));
        }
        json!({"sha256":digest,"fixture":value["fixture"],"manifest":manifest.strip_prefix(&project.root).ok()})
    } else {
        json!({"sha256":digest,"fixture":null,"source":"explicit_local_file","approval":"unregistered"})
    };
    Ok((path, provenance))
}
pub fn inspect(project: &Project, source: &str, engine: &Ffmpeg) -> Result<Value> {
    let (path, provenance) = resolve(project, source)?;
    let metadata = run(Command::new(&engine.ffprobe)
        .args([
            "-v",
            "error",
            "-protocol_whitelist",
            "file,pipe",
            "-show_streams",
            "-show_format",
            "-of",
            "json",
        ])
        .arg(&path))?;
    Ok(
        json!({"path":path,"provenance":provenance,"metadata":serde_json::from_slice::<Value>(&metadata)?,"perception":"Technical metadata does not establish what the footage shows or what was spoken."}),
    )
}
pub fn extract(
    project: &Project,
    source: &str,
    mode: &str,
    start: f64,
    end: f64,
    fps: f64,
    engine: &Ffmpeg,
) -> Result<Value> {
    if !start.is_finite()
        || !end.is_finite()
        || start < 0.0
        || end <= start
        || end - start > 60.0
        || !fps.is_finite()
        || !(0.1..=60.0).contains(&fps)
        || (end - start) * fps > 600.0
    {
        return Err(invalid(
            "Extraction needs a positive window of at most 60 seconds and at most 600 samples",
        ));
    }
    let (path, provenance) = resolve(project, source)?;
    let probe = inspect(project, source, engine)?;
    let duration = probe["metadata"]["format"]["duration"]
        .as_str()
        .and_then(|s| s.parse::<f64>().ok())
        .ok_or_else(|| invalid("Unknown media duration"))?;
    if end > duration + 0.001 {
        return Err(invalid("Extraction window exceeds source duration"));
    }
    let relative = PathBuf::from(format!(
        ".nimo/editorial-inspection/{}",
        uuid::Uuid::new_v4()
    ));
    let directory = safe_join(&project.root, &relative)?;
    fs::create_dir_all(&directory)?;
    let mut c = crate::render::command(engine);
    crate::render::input(&mut c, &path);
    let video_window = format!("trim=start={start}:end={end},setpts=PTS-STARTPTS");
    let audio_window = format!("atrim=start={start}:end={end},asetpts=PTS-STARTPTS");
    match mode {
        "frames" => {
            c.args([
                "-an",
                "-vf",
                &format!("{video_window},fps={fps},scale=960:-2"),
                "-frames:v",
                &((end - start) * fps).ceil().to_string(),
            ])
            .arg(directory.join("frame-%04d.png"));
        }
        "contact-sheet" => {
            let count = ((end - start) * fps).ceil() as u32;
            let columns = count.min(5);
            let rows = count.div_ceil(columns);
            if rows > 20 {
                return Err(invalid("Contact sheets may have at most 100 frames"));
            }
            c.args([
                "-an",
                "-vf",
                &format!(
                    "{video_window},fps={fps},scale=320:-2,tile={columns}x{rows}:padding=4:margin=4"
                ),
                "-frames:v",
                "1",
            ])
            .arg(directory.join("contact-sheet.png"));
        }
        "waveform" => {
            c.args([
                "-filter_complex",
                &format!("[0:a:0]{audio_window},showwavespic=s=1280x240:colors=white[v]"),
                "-map",
                "[v]",
                "-frames:v",
                "1",
            ])
            .arg(directory.join("waveform.png"));
        }
        "audio" => {
            c.args([
                "-vn",
                "-af",
                &audio_window,
                "-t",
                &(end - start).to_string(),
                "-ar",
                "48000",
                "-ac",
                "2",
                "-c:a",
                "pcm_s16le",
            ])
            .arg(directory.join("audio.wav"));
        }
        _ => return Err(invalid("Unknown extraction mode")),
    }
    run(&mut c)?;
    let mut files = fs::read_dir(&directory)?
        .map(|entry| entry.map(|e| relative.join(e.file_name())))
        .collect::<std::io::Result<Vec<_>>>()?;
    files.sort();
    if files.is_empty() {
        return Err(Error::new(
            8,
            "MEDIA_EXTRACTION_EMPTY",
            "The selected window produced no media",
        ));
    }
    let report = json!({"source":source,"provenance":provenance,"start_seconds":start,"end_seconds":end,"sampling_fps":fps,"files":files,"review":"Open the resulting images or audio in a supported perception tool. Sampled frames do not verify continuous motion or spoken wording."});
    write_json(&directory.join("inspection.json"), &report, false)?;
    Ok(report)
}
