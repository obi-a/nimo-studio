//! Deterministic, shell-free FFmpeg review assembly.
pub mod listening;
pub mod spatial;
use nimo_core::{
    Error, Project, Result,
    fs::{Lock, hash, safe_join, write_json},
    media::{self, Take},
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    fs,
    io::Read,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    time::{Duration, Instant},
};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Probe {
    pub duration_seconds: f64,
    pub width: u32,
    pub height: u32,
    pub audio: bool,
    pub streams: Value,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AudioProbe {
    pub duration_seconds: f64,
    pub sample_rate: u32,
    pub channels: u32,
    pub codec: String,
}
pub trait MediaEngine {
    fn probe(&self, path: &Path) -> Result<Probe>;
    fn synthetic(
        &self,
        path: &Path,
        label: &str,
        duration: f64,
        width: u32,
        height: u32,
        fps: u32,
    ) -> Result<()>;
}
#[derive(Debug, Clone)]
pub struct Ffmpeg {
    pub ffmpeg: PathBuf,
    pub ffprobe: PathBuf,
}
impl Default for Ffmpeg {
    fn default() -> Self {
        Self {
            ffmpeg: std::env::var_os("NIMO_FFMPEG")
                .map(PathBuf::from)
                .unwrap_or("ffmpeg".into()),
            ffprobe: std::env::var_os("NIMO_FFPROBE")
                .map(PathBuf::from)
                .unwrap_or("ffprobe".into()),
        }
    }
}
fn audio_format(path: &Path) -> Result<&'static str> {
    let mut header = [0u8; 12];
    let count = fs::File::open(path)?.read(&mut header)?;
    if count >= 12 && &header[..4] == b"RIFF" && &header[8..12] == b"WAVE" {
        Ok("wav")
    } else if count >= 3
        && (&header[..3] == b"ID3" || (header[0] == 0xff && header[1] & 0xe0 == 0xe0))
    {
        Ok("mp3")
    } else {
        Err(Error::new(
            2,
            "INVALID_AUDIO_REFERENCE",
            "Expected a WAV or MP3 recording",
        ))
    }
}
fn run(command: &mut Command) -> Result<Vec<u8>> {
    let mut stdout = tempfile::tempfile()?;
    let mut stderr = tempfile::tempfile()?;
    let mut child = command
        .stdin(Stdio::null())
        .stdout(stdout.try_clone()?)
        .stderr(stderr.try_clone()?)
        .spawn()
        .map_err(|e| {
            Error::new(
                8,
                "MEDIA_TOOL_UNAVAILABLE",
                format!(
                    "Cannot run media tool: {e}. Install FFmpeg and ffprobe, then run nimo doctor"
                ),
            )
        })?;
    let started = Instant::now();
    let status = loop {
        if let Some(status) = child.try_wait()? {
            break status;
        }
        if started.elapsed() > Duration::from_secs(300) {
            let _ = child.kill();
            let _ = child.wait();
            return Err(Error::new(
                8,
                "MEDIA_TIMEOUT",
                "Media subprocess exceeded five minutes",
            ));
        }
        std::thread::sleep(Duration::from_millis(25));
    };
    use std::io::{Seek, SeekFrom};
    stdout.seek(SeekFrom::Start(0))?;
    stderr.seek(SeekFrom::Start(0))?;
    let mut bytes = vec![];
    stdout.take(4 * 1024 * 1024).read_to_end(&mut bytes)?;
    if !status.success() {
        let mut error = String::new();
        stderr.take(16384).read_to_string(&mut error)?;
        return Err(Error::new(
            8,
            "MEDIA_FAILED",
            format!("FFmpeg/ffprobe exited {status}: {error}"),
        ));
    }
    Ok(bytes)
}
impl Ffmpeg {
    /// Probe and decode a bounded local recording, without permitting network protocols.
    pub fn inspect_audio(&self, path: &Path) -> Result<AudioProbe> {
        let format = audio_format(path)?;
        let probe = run(Command::new(&self.ffprobe)
            .args([
                "-v",
                "error",
                "-protocol_whitelist",
                "file,pipe",
                "-f",
                format,
                "-show_streams",
                "-show_format",
                "-of",
                "json",
            ])
            .arg(path))
        .map_err(|_| {
            Error::new(
                8,
                "INVALID_AUDIO_REFERENCE",
                "Cannot decode recording; check the file and FFmpeg/ffprobe availability",
            )
        })?;
        let value: Value = serde_json::from_slice(&probe)?;
        let streams = value["streams"].as_array().ok_or_else(|| {
            Error::new(
                8,
                "INVALID_AUDIO_REFERENCE",
                "Recording has no audio stream",
            )
        })?;
        if streams.len() != 1 || streams[0]["codec_type"] != "audio" {
            return Err(Error::new(
                8,
                "INVALID_AUDIO_REFERENCE",
                "Expected exactly one audio stream",
            ));
        }
        let stream = &streams[0];
        let result = AudioProbe {
            duration_seconds: value["format"]["duration"]
                .as_str()
                .and_then(|s| s.parse().ok())
                .unwrap_or(0.0),
            sample_rate: stream["sample_rate"]
                .as_str()
                .and_then(|s| s.parse().ok())
                .unwrap_or(0),
            channels: stream["channels"]
                .as_u64()
                .and_then(|n| u32::try_from(n).ok())
                .unwrap_or(0),
            codec: stream["codec_name"].as_str().unwrap_or("").into(),
        };
        if !result.duration_seconds.is_finite()
            || result.duration_seconds <= 0.0
            || result.sample_rate == 0
            || result.channels == 0
        {
            return Err(Error::new(
                8,
                "INVALID_AUDIO_REFERENCE",
                "Recording duration, sample rate, or channel count is invalid",
            ));
        }
        run(Command::new(&self.ffmpeg)
            .args([
                "-hide_banner",
                "-loglevel",
                "error",
                "-nostdin",
                "-xerror",
                "-protocol_whitelist",
                "file,pipe",
                "-f",
                format,
                "-i",
            ])
            .arg(path)
            .args(["-map", "0:a:0", "-f", "null", "-"]))
        .map_err(|_| {
            Error::new(
                8,
                "INVALID_AUDIO_REFERENCE",
                "Recording failed full audio decoding",
            )
        })?;
        Ok(result)
    }

    pub fn available(&self) -> bool {
        Command::new(&self.ffmpeg)
            .arg("-version")
            .output()
            .is_ok_and(|o| o.status.success())
            && Command::new(&self.ffprobe)
                .arg("-version")
                .output()
                .is_ok_and(|o| o.status.success())
    }
    pub fn decode(&self, path: &Path) -> Result<()> {
        run(Command::new(&self.ffmpeg)
            .args([
                "-hide_banner",
                "-loglevel",
                "error",
                "-nostdin",
                "-xerror",
                "-protocol_whitelist",
                "file,pipe",
                "-f",
                "mov",
                "-i",
            ])
            .arg(path)
            .args(["-map", "0:v:0", "-f", "null", "-"]))?;
        Ok(())
    }
}
impl MediaEngine for Ffmpeg {
    fn probe(&self, path: &Path) -> Result<Probe> {
        let value: Value = serde_json::from_slice(&run(Command::new(&self.ffprobe)
            .args([
                "-v",
                "error",
                "-protocol_whitelist",
                "file,pipe",
                "-f",
                "mov",
                "-show_streams",
                "-show_format",
                "-of",
                "json",
            ])
            .arg(path))?)?;
        let streams = value["streams"]
            .as_array()
            .ok_or_else(|| Error::new(8, "INVALID_MEDIA", "No media streams"))?;
        let video = streams
            .iter()
            .find(|s| s["codec_type"] == "video")
            .ok_or_else(|| Error::new(8, "INVALID_MEDIA", "No video stream"))?;
        let duration = value["format"]["duration"]
            .as_str()
            .and_then(|s| s.parse::<f64>().ok())
            .unwrap_or(0.0);
        let width = video["width"].as_u64().unwrap_or(0) as u32;
        let height = video["height"].as_u64().unwrap_or(0) as u32;
        if !duration.is_finite() || duration <= 0.0 || width == 0 || height == 0 {
            return Err(Error::new(
                8,
                "INVALID_MEDIA",
                "Invalid video dimensions or duration",
            ));
        }
        Ok(Probe {
            duration_seconds: duration,
            width,
            height,
            audio: streams.iter().any(|s| s["codec_type"] == "audio"),
            streams: value,
        })
    }
    fn synthetic(
        &self,
        path: &Path,
        label: &str,
        duration: f64,
        width: u32,
        height: u32,
        fps: u32,
    ) -> Result<()> {
        if path.exists() {
            return Err(Error::new(
                8,
                "OUTPUT_EXISTS",
                "Refusing to overwrite media",
            ));
        }
        let parent = path
            .parent()
            .ok_or_else(|| Error::new(2, "UNSAFE_PATH", "Output needs a parent"))?;
        fs::create_dir_all(parent)?;
        let stage = tempfile::tempdir_in(parent)?;
        let image = stage.path().join("slate.png");
        slate(&image, label)?;
        run(Command::new(&self.ffmpeg)
            .args([
                "-hide_banner",
                "-loglevel",
                "error",
                "-nostdin",
                "-n",
                "-loop",
                "1",
                "-i",
            ])
            .arg(&image)
            .args([
                "-f",
                "lavfi",
                "-i",
                "anullsrc=r=48000:cl=stereo",
                "-t",
                &duration.to_string(),
                "-vf",
                &format!("scale={width}:{height},fps={fps},format=yuv420p"),
                "-c:v",
                "libx264",
                "-preset",
                "ultrafast",
                "-c:a",
                "aac",
                "-shortest",
            ])
            .arg(path))?;
        self.probe(path)?;
        Ok(())
    }
}
// A tiny original bitmap font makes test slates portable without a system font dependency.
fn glyph(ch: char) -> [u8; 5] {
    match ch {
        'A' => [2, 5, 7, 5, 5],
        'B' => [6, 5, 6, 5, 6],
        'C' => [3, 4, 4, 4, 3],
        'D' => [6, 5, 5, 5, 6],
        'E' => [7, 4, 6, 4, 7],
        'F' => [7, 4, 6, 4, 4],
        'G' => [3, 4, 5, 5, 3],
        'H' => [5, 5, 7, 5, 5],
        'I' => [7, 2, 2, 2, 7],
        'J' => [1, 1, 1, 5, 2],
        'K' => [5, 5, 6, 5, 5],
        'L' => [4, 4, 4, 4, 7],
        'M' => [5, 7, 7, 5, 5],
        'N' => [5, 7, 7, 7, 5],
        'O' => [2, 5, 5, 5, 2],
        'P' => [6, 5, 6, 4, 4],
        'Q' => [2, 5, 5, 3, 1],
        'R' => [6, 5, 6, 5, 5],
        'S' => [3, 4, 2, 1, 6],
        'T' => [7, 2, 2, 2, 2],
        'U' => [5, 5, 5, 5, 7],
        'V' => [5, 5, 5, 5, 2],
        'W' => [5, 5, 7, 7, 5],
        'X' => [5, 5, 2, 5, 5],
        'Y' => [5, 5, 2, 2, 2],
        'Z' => [7, 1, 2, 4, 7],
        '0' => [7, 5, 5, 5, 7],
        '1' => [2, 6, 2, 2, 7],
        '2' => [6, 1, 2, 4, 7],
        '3' => [6, 1, 2, 1, 6],
        '4' => [5, 5, 7, 1, 1],
        '5' => [7, 4, 6, 1, 6],
        '6' => [3, 4, 6, 5, 2],
        '7' => [7, 1, 2, 2, 2],
        '8' => [2, 5, 2, 5, 2],
        '9' => [2, 5, 3, 1, 6],
        '-' => [0, 0, 7, 0, 0],
        '/' => [1, 1, 2, 4, 4],
        _ => [0; 5],
    }
}
fn slate(path: &Path, label: &str) -> Result<()> {
    let mut image = image::RgbImage::from_pixel(640, 360, image::Rgb([35, 40, 65]));
    for (line_no, line) in label
        .to_uppercase()
        .as_bytes()
        .chunks(25)
        .enumerate()
        .take(5)
    {
        for (i, ch) in line.iter().enumerate() {
            for (row, bits) in glyph(*ch as char).iter().enumerate() {
                for col in 0..3 {
                    if bits & (1 << (2 - col)) != 0 {
                        for dy in 0..5 {
                            for dx in 0..5 {
                                image.put_pixel(
                                    (30 + i * 22 + col * 5 + dx) as u32,
                                    (40 + line_no * 48 + row * 5 + dy) as u32,
                                    image::Rgb([255, 210, 80]),
                                );
                            }
                        }
                    }
                }
            }
        }
    }
    image
        .save(path)
        .map_err(|e| Error::new(8, "SLATE_FAILED", e.to_string()))?;
    Ok(())
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RenderReport {
    #[serde(default)]
    pub human_reviews: Vec<Value>,
    pub schema: String,
    pub scene_id: String,
    pub path: PathBuf,
    pub sha256: String,
    pub fixture: bool,
    pub partial: bool,
    pub duration_seconds: f64,
    pub timeline: Vec<Value>,
    pub warnings: Vec<String>,
    pub lip_sync: String,
    pub ffmpeg_parameters: Vec<Vec<String>>,
}
#[derive(Debug, Default)]
pub struct RenderOptions {
    pub output: Option<PathBuf>,
    pub allow_partial: bool,
}
pub fn render(
    engine: &Ffmpeg,
    project: &Project,
    id: &str,
    options: &RenderOptions,
) -> Result<RenderReport> {
    project.ensure_valid()?;
    let scene = project.scene(id)?;
    if scene.shots.is_empty() {
        return Err(Error::new(8, "NO_SHOTS", "Scene has no shots to render"));
    }
    let _lock = Lock::acquire(&safe_join(
        &project.root,
        format!(".nimo/state/render-{id}.lock"),
    )?)?;
    let selections = media::selections(project, scene)?;
    let mut inputs = vec![];
    let mut missing = vec![];
    for shot in &scene.shots {
        let take = selections
            .selections
            .get(&shot.metadata.id)
            .map(|s| media::take(project, scene, &s.take_id))
            .transpose()?;
        if let Some(take) = &take {
            let path = nimo_core::storage::resolve(project, &take.path)?;
            if !path.is_file() || hash(&path)? != take.sha256 {
                return Err(Error::new(
                    8,
                    "MEDIA_MISSING_OR_CHANGED",
                    format!("Selected take {} is absent or changed", take.id),
                ));
            }
        } else {
            missing.push(shot.metadata.id.clone());
        }
        inputs.push(take);
    }
    if !missing.is_empty() && !options.allow_partial {
        return Err(Error::new(
            8,
            "MISSING_SHOTS",
            "Select local takes or use --allow-partial for marked slates",
        )
        .context(json!({"missing_shots":missing})));
    }
    let compiled = safe_join(&project.root, scene.directory.join("compiled"))?;
    fs::create_dir_all(&compiled)?;
    let output = if let Some(path) = &options.output {
        safe_join(&project.root, path)?
    } else {
        (1..=999999)
            .map(|v| compiled.join(format!("review-v{v:03}.mp4")))
            .find(|p| !p.exists() && !p.with_extension("manifest.json").exists())
            .ok_or_else(|| Error::new(8, "VERSION_EXHAUSTED", "No render version available"))?
    };
    if output.exists() || output.with_extension("manifest.json").exists() {
        return Err(Error::new(
            8,
            "OUTPUT_EXISTS",
            "Review outputs are immutable; choose a new path",
        ));
    }
    let output_parent = output
        .parent()
        .ok_or_else(|| Error::new(2, "UNSAFE_PATH", "Output needs a parent"))?;
    // Estimate staging headroom from retained inputs; actual encoder writes still
    // fail atomically if space runs out. This is not a compressed-size guarantee.
    let input_bytes = inputs
        .iter()
        .flatten()
        .try_fold(0u64, |sum, take| -> Result<u64> {
            let length = fs::metadata(nimo_core::storage::resolve(project, &take.path)?)?.len();
            sum.checked_add(length).ok_or_else(|| {
                Error::new(
                    8,
                    "MEDIA_SIZE_OVERFLOW",
                    "Render input size exceeds supported range",
                )
            })
        })?;
    let headroom = input_bytes
        .checked_mul(3)
        .and_then(|n| n.checked_add(64 * 1024 * 1024))
        .ok_or_else(|| {
            Error::new(
                8,
                "MEDIA_SIZE_OVERFLOW",
                "Render staging estimate exceeds supported range",
            )
        })?;
    nimo_core::storage::ensure_capacity(output_parent, headroom)?;
    fs::create_dir_all(output_parent)?;
    let stage = tempfile::tempdir_in(output_parent)?;
    let mut timeline = vec![];
    let mut human_reviews = vec![];
    let mut warnings = vec![];
    let dialogue_issue = nimo_core::script::validate_assignment(
        &scene.document.metadata,
        &scene.document.body,
        &scene
            .shots
            .iter()
            .flat_map(|s| &s.metadata.dialogue)
            .collect::<Vec<_>>(),
        true,
    )
    .err();
    if let Some(error) = &dialogue_issue {
        if !options.allow_partial {
            return Err(Error::new(8, &error.code, &error.message));
        }
        warnings.push(error.message.clone());
    }
    let mut time = 0.0;
    let mut fixture = !missing.is_empty();
    let mut partial = !missing.is_empty() || dialogue_issue.is_some();
    let mut commands: Vec<Vec<String>> = vec![];
    let defaults = &project.config.defaults;
    for (index, (shot, take)) in scene.shots.iter().zip(inputs).enumerate() {
        let normalized = stage.path().join(format!("clip{index:04}.mp4"));
        let (probe, take_id, take_hash) = if let Some(take) = take {
            let spatial = nimo_core::spatial::resolve(project, scene, &shot.metadata)?;
            let mut spatial_review = Value::Null;
            if spatial.is_some() || !take.provenance["spatial"].is_null() {
                let matches = serde_json::to_value(&spatial)? == take.provenance["spatial"];
                let status = if matches {
                    take.qc["checks"]["spatial"]
                        .as_str()
                        .unwrap_or("unmeasured")
                } else {
                    "layout_changed"
                };
                warnings.push(format!(
                    "{} spatial continuity: {status}. Check set geography before approval.",
                    shot.metadata.id
                ));
                spatial_review = json!({"status":status,"view":spatial.as_ref().map(|s| &s.view_id),"layout_matches_production":matches});
            }
            let reviews = media::reviews(project, &shot.metadata.id, &take.id)?;
            let latest = reviews
                .iter()
                .rev()
                .find(|record| record["current"] == true);
            let findings = latest.map(|record| &record["review"]["findings"]);
            let dialogue_failed = findings.is_some_and(|values| {
                ["words", "speaker", "voice"]
                    .iter()
                    .any(|key| values[*key] == "fail")
            });
            if shot.metadata.has_dialogue() && dialogue_failed {
                if !options.allow_partial {
                    return Err(Error::new(
                        8,
                        "DIALOGUE_REVIEW_REJECTED",
                        "Director review rejected this take's dialogue; select a reviewed performance or use an explicitly partial cut",
                    ));
                }
                partial = true;
                warnings.push(format!(
                    "{} has rejected dialogue findings",
                    shot.metadata.id
                ));
            }
            let status = findings.map_or("unreviewed", |values| {
                if values
                    .as_object()
                    .is_some_and(|values| values.values().any(|v| v == "fail"))
                {
                    "rejected"
                } else if (shot.metadata.has_dialogue()
                    && ["words", "speaker", "voice"]
                        .iter()
                        .any(|key| values[*key] == "not_applicable"))
                    || values
                        .as_object()
                        .is_some_and(|values| values.values().any(|v| v == "uncertain"))
                {
                    "uncertain"
                } else {
                    "reviewed"
                }
            });
            human_reviews.push(json!({"shot_id":shot.metadata.id,"take_id":take.id,"status":status,"evidence":latest,"selection_status":selections.selections.get(&shot.metadata.id).map(|s|s.status.as_str())}));
            if !spatial_review.is_null()
                && let Some(review) = human_reviews.last_mut()
            {
                review["spatial"] = spatial_review;
            }
            fixture |= take.fixture;
            let path = nimo_core::storage::resolve(project, &take.path)?;
            let probe = engine.probe(&path)?;
            engine.decode(&path)?;
            let editorial_duration = take
                .provenance
                .get("editorial_duration")
                .and_then(Value::as_f64)
                .unwrap_or(probe.duration_seconds);
            if !editorial_duration.is_finite()
                || editorial_duration <= 0.0
                || editorial_duration > probe.duration_seconds + 0.25
                || (take.provenance.get("editorial_duration").is_some()
                    && (editorial_duration - shot.metadata.duration_seconds).abs() > 0.01)
            {
                return Err(Error::new(
                    8,
                    "INVALID_EDITORIAL_WINDOW",
                    "Take editorial duration is invalid or differs from the source shot",
                ));
            }
            if take.provenance["native_audio_experimental"] == true
                && editorial_duration < probe.duration_seconds - 0.25
            {
                return Err(Error::new(
                    8,
                    "NATIVE_AUDIO_TRIM_UNVERIFIED",
                    "Cannot trim native speech without verified dialogue coverage",
                ));
            }
            if (probe.duration_seconds - shot.metadata.duration_seconds).abs() > 0.25 {
                warnings.push(format!(
                    "{} duration differs from requested duration; using actual {:.3}s",
                    shot.metadata.id, probe.duration_seconds
                ));
            }
            if shot.metadata.has_dialogue()
                && take.audio.is_empty()
                && !(take.provenance["native_audio_experimental"] == true && probe.audio)
            {
                if !options.allow_partial {
                    return Err(Error::new(
                        8,
                        "DIALOGUE_MISSING",
                        format!("No controlled dialogue track for {}", shot.metadata.id),
                    ));
                }
                partial = true;
                warnings.push(format!("Dialogue missing for {}", shot.metadata.id));
            }
            if take.provenance["native_audio_experimental"] == true {
                warnings.push("Experimental native audio: actor voice identity, wording, and lip sync are unverified".into());
            }
            if !take.audio.is_empty()
                && !shot.metadata.dialogue.is_empty()
                && (take.audio.len() != shot.metadata.dialogue.len()
                    || take
                        .audio
                        .iter()
                        .zip(&shot.metadata.dialogue)
                        .any(|(audio, turn)| {
                            audio.speaker != turn.speaker
                                || audio.transcript != turn.text
                                || turn.offset_seconds.is_some_and(|offset| {
                                    (offset - audio.offset_seconds).abs() > 0.001
                                })
                        }))
            {
                return Err(Error::new(
                    8,
                    "DIALOGUE_CHANGED",
                    "Controlled performance no longer matches the canonical dialogue; select a newly reviewed take",
                ));
            }
            let mut command = Command::new(&engine.ffmpeg);
            command
                .args([
                    "-hide_banner",
                    "-loglevel",
                    "error",
                    "-nostdin",
                    "-n",
                    "-protocol_whitelist",
                    "file,pipe",
                    "-f",
                    "mov",
                    "-i",
                ])
                .arg(&path);
            let audio_filter;
            if take.audio.is_empty() {
                if probe.audio && take.provenance["native_audio_experimental"] != false {
                    audio_filter =
                        "[0:a]aresample=48000,aformat=channel_layouts=stereo[a]".to_owned();
                } else {
                    if probe.audio && take.provenance["native_audio_experimental"] == false {
                        warnings.push(format!("{}: embedded provider audio excluded because native audio was explicitly disabled",take.id));
                    }
                    command.args(["-f", "lavfi", "-i", "anullsrc=r=48000:cl=stereo"]);
                    audio_filter = "[1:a]anull[a]".into();
                }
            } else {
                let mut filters = vec![];
                let mut labels = String::new();
                for (i, audio) in take.audio.iter().enumerate() {
                    let path = nimo_core::storage::resolve(project, &audio.path)?;
                    fixture |= audio.fixture;
                    if hash(&path)? != audio.sha256
                        || !audio.offset_seconds.is_finite()
                        || audio.offset_seconds < 0.0
                    {
                        return Err(Error::new(
                            8,
                            "AUDIO_CHANGED",
                            "Audio bytes or timing invalid",
                        ));
                    }
                    let recording = engine.inspect_audio(&path)?;
                    if audio.offset_seconds + recording.duration_seconds > editorial_duration + 0.01
                    {
                        return Err(Error::new(
                            8,
                            "DIALOGUE_TIMING_OVERFLOW",
                            "The editorial window would truncate controlled dialogue",
                        ));
                    }
                    command
                        .args([
                            "-protocol_whitelist",
                            "file,pipe",
                            "-f",
                            audio_format(&path)?,
                            "-i",
                        ])
                        .arg(path);
                    let offset = (audio.offset_seconds * 1000.0).round() as u64;
                    filters.push(format!("[{}:a]aresample=48000,loudnorm=I=-16:TP=-1.5:LRA=11,adelay={offset}|{offset}[a{i}]",i+1));
                    labels.push_str(&format!("[a{i}]"));
                }
                filters.push(format!(
                    "{labels}amix=inputs={}:normalize=0,alimiter=limit=0.95[a]",
                    take.audio.len()
                ));
                audio_filter = filters.join(";");
                warnings.push("Controlled dialogue is dubbed; lip sync is not verified".into());
            }
            let graph = format!(
                "[0:v]scale={}:{}:force_original_aspect_ratio=decrease,pad={}:{}:(ow-iw)/2:(oh-ih)/2,fps={},setsar=1,format=yuv420p[v];{audio_filter}",
                defaults.width,
                defaults.height,
                defaults.width,
                defaults.height,
                defaults.framerate
            );
            command
                .args([
                    "-filter_complex",
                    &graph,
                    "-map",
                    "[v]",
                    "-map",
                    "[a]",
                    "-t",
                    &editorial_duration.to_string(),
                    "-c:v",
                    "libx264",
                    "-preset",
                    "ultrafast",
                    "-c:a",
                    "aac",
                    "-ar",
                    "48000",
                    "-ac",
                    "2",
                ])
                .arg(&normalized);
            commands.push(
                command
                    .get_args()
                    .map(|s| s.to_string_lossy().to_string())
                    .collect(),
            );
            run(&mut command)?;
            (engine.probe(&normalized)?, Some(take.id), Some(take.sha256))
        } else {
            engine.synthetic(
                &normalized,
                &format!("MISSING SHOT / {}", shot.metadata.id),
                shot.metadata.duration_seconds,
                defaults.width,
                defaults.height,
                defaults.framerate,
            )?;
            warnings.push(format!(
                "Missing {} replaced by a visibly marked slate",
                shot.metadata.id
            ));
            (engine.probe(&normalized)?, None, None)
        };
        timeline.push(json!({"shot_id":shot.metadata.id,"take_id":take_id,"sha256":take_hash,"start_seconds":time,"end_seconds":time+probe.duration_seconds,"missing":take_id.is_none()}));
        time += probe.duration_seconds;
    }
    let concat = (0..scene.shots.len())
        .map(|i| format!("file 'clip{i:04}.mp4'\n"))
        .collect::<String>();
    fs::write(stage.path().join("concat.txt"), concat)?;
    let temporary = stage.path().join("review.mp4");
    run(Command::new(&engine.ffmpeg)
        .current_dir(stage.path())
        .args([
            "-hide_banner",
            "-loglevel",
            "error",
            "-nostdin",
            "-n",
            "-f",
            "concat",
            "-safe",
            "1",
            "-i",
            "concat.txt",
            "-c",
            "copy",
            "-movflags",
            "+faststart",
        ])
        .arg(&temporary))?;
    let probe = engine.probe(&temporary)?;
    engine.decode(&temporary)?;
    // Store stable arguments without ephemeral absolute paths.
    for args in &mut commands {
        for arg in args {
            if arg.contains(&project.root.to_string_lossy().to_string()) {
                *arg = arg.replace(&project.root.to_string_lossy().to_string(), "<project>");
            }
            if arg.contains(&stage.path().to_string_lossy().to_string()) {
                *arg = "<render-staging>".into();
            }
        }
    }
    warnings.sort();
    warnings.dedup();
    let report = RenderReport {
        human_reviews,
        schema: "nimo-render/0.1".into(),
        scene_id: id.into(),
        path: output
            .strip_prefix(&project.root)
            .map_err(|_| Error::new(2, "UNSAFE_PATH", "Output outside project"))?
            .into(),
        sha256: hash(&temporary)?,
        fixture,
        partial,
        duration_seconds: probe.duration_seconds,
        timeline,
        warnings,
        lip_sync: "not_verified".into(),
        ffmpeg_parameters: commands,
    };
    write_json(&output.with_extension("manifest.json"), &report, false)?;
    write_json(
        &output.with_extension("timeline.json"),
        &report.timeline,
        false,
    )?;
    let mut src = fs::File::open(&temporary)?;
    let mut published = tempfile::NamedTempFile::new_in(output_parent)?;
    std::io::copy(&mut src, &mut published)?;
    published.as_file().sync_all()?;
    published
        .persist_noclobber(&output)
        .map_err(|e| Error::new(8, "OUTPUT_CONFLICT", e.to_string()))?;
    Ok(report)
}

pub fn demo(
    engine: &Ffmpeg,
    project: &Project,
    id: &str,
    output: Option<PathBuf>,
) -> Result<RenderReport> {
    project.ensure_valid()?;
    let scene = project.scene(id)?;
    if !scene
        .document
        .metadata
        .extra
        .get("fixture")
        .and_then(Value::as_bool)
        .unwrap_or(false)
    {
        return Err(Error::new(
            7,
            "DEMO_SCENE_REQUIRED",
            "Demo rendering requires an explicitly fixture-marked scene",
        ));
    }
    let _lock = Lock::acquire(&safe_join(
        &project.root,
        format!(".nimo/state/demo-{id}.lock"),
    )?)?;
    let run_id = format!(
        "demo-{}",
        nimo_core::fs::hash_bytes(
            format!(
                "{}-{}",
                std::process::id(),
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .unwrap_or_default()
                    .as_nanos()
            )
            .as_bytes()
        )
    );
    let state = safe_join(&project.root, format!(".nimo/state/{run_id}.json"))?;
    write_json(
        &state,
        &json!({"schema":"nimo-run/0.1","run_id":run_id,"state":"generating_video","fixture":true,"paid_jobs":0}),
        false,
    )?;
    for shot in &scene.shots {
        let id = format!(
            "take-{}-{}",
            run_id.strip_prefix("demo-").unwrap_or(&run_id),
            shot.metadata.order
        );
        let relative = scene.directory.join(format!("generations/{id}.mp4"));
        let path = safe_join(&project.root, &relative)?;
        engine.synthetic(
            &path,
            &format!("TEST FIXTURE / {}", shot.metadata.id),
            shot.metadata.duration_seconds,
            project.config.defaults.width,
            project.config.defaults.height,
            project.config.defaults.framerate,
        )?;
        let take = Take {
            schema: "nimo-take/0.1".into(),
            id: id.clone(),
            shot_id: shot.metadata.id.clone(),
            path: relative,
            sha256: hash(&path)?,
            fixture: true,
            source: "local-ffmpeg-test-fixture".into(),
            created_at: run_id.clone(),
            audio: vec![],
            provenance: json!({"fixture":true,"run_id":run_id}),
            qc: json!({"decodable":"pass","fixture":true}),
        };
        media::register(project, scene, &take)?;
        // Respect director-pinned selections. New demo takes remain inspectable.
        if !media::selections(project, scene)?
            .selections
            .get(&shot.metadata.id)
            .is_some_and(|s| s.status == "approved")
        {
            media::select(project, &shot.metadata.id, &id, "demo")?;
        }
    }
    let report = render(
        engine,
        project,
        &scene.document.metadata.id,
        &RenderOptions {
            output,
            allow_partial: false,
        },
    )?;
    let summary = json!({"schema":"nimo-run/0.1","run_id":run_id,"scene_id":scene.document.metadata.id,"state":"completed","fixture":true,"paid_jobs":0,"reported_actual_usd":"0.00","render":report});
    write_json(&state, &summary, true)?;
    write_json(
        &safe_join(
            &project.root,
            scene
                .directory
                .join(format!("production/runs/{run_id}.json")),
        )?,
        &summary,
        false,
    )?;
    Ok(report)
}

pub fn doctor(engine: &Ffmpeg) -> Value {
    let available = engine.available();
    let encoders = if available {
        run(Command::new(&engine.ffmpeg).args(["-hide_banner", "-encoders"]))
            .ok()
            .map(|bytes| String::from_utf8_lossy(&bytes).into_owned())
    } else {
        None
    };
    let has = |name: &str| {
        encoders.as_ref().is_some_and(|text| {
            text.lines()
                .any(|line| line.split_whitespace().nth(1) == Some(name))
        })
    };
    json!({"version":env!("CARGO_PKG_VERSION"),"os":std::env::consts::OS,"ffmpeg":available,"encoders_advertised":{"libx264":has("libx264"),"aac":has("aac")},"elevenlabs_credentials_present":std::env::var_os("ELEVENLABS_API_KEY").is_some(),"elevenlabs_pricing_configured":std::env::var_os("NIMO_ELEVENLABS_PRICING").is_some(),"openrouter_credentials_present":std::env::var_os("OPENROUTER_API_KEY").is_some(),"video_zdr_eligible":false,"notice":"OpenRouter asynchronous video is not zero-data-retention eligible. No files or private content are uploaded by doctor.","ffmpeg_hint":"Install FFmpeg and ffprobe on PATH, or set NIMO_FFMPEG and NIMO_FFPROBE"})
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn real_offline_render_and_immutable_versions() {
        let engine = Ffmpeg::default();
        if !engine.available() {
            assert!(
                std::env::var_os("NIMO_REQUIRE_FFMPEG").is_none(),
                "FFmpeg is required in CI"
            );
            eprintln!("Skipping local media test: FFmpeg absent");
            return;
        }
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("film");
        nimo_core::scaffold::create("Film", "demo", Some(&root), false, false).unwrap();
        let mut project = Project::load(&root).unwrap();
        project.config.defaults.width = 320;
        project.config.defaults.height = 180;
        let one = demo(&engine, &project, "SC001", None).unwrap();
        assert!(one.fixture);
        assert!(!one.partial);
        assert_eq!(one.timeline.len(), 3);
        assert!(
            engine
                .probe(&root.join(&one.path))
                .unwrap()
                .duration_seconds
                > 5.5
        );
        let two = render(&engine, &project, "SC001", &RenderOptions::default()).unwrap();
        assert_ne!(one.path, two.path);
        assert_eq!(hash(&root.join(one.path)).unwrap(), one.sha256);
        assert!(render(&engine, &project, "SC002", &RenderOptions::default()).is_err());
        let partial = render(
            &engine,
            &project,
            "SC002",
            &RenderOptions {
                allow_partial: true,
                output: None,
            },
        )
        .unwrap();
        assert!(partial.partial);
        assert!(partial.timeline.iter().all(|s| s["missing"] == true));
    }
}
