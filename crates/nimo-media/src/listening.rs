//! Local audition reels and provisional dialogue mixes. Never truncate an input.
use super::{Ffmpeg, audio_format, run};
use nimo_core::{Error, Result, fs::hash};
use std::{
    path::{Path, PathBuf},
    process::Command,
};

pub struct Clip {
    pub path: PathBuf,
    pub sha256: String,
    pub start: f64,
    pub duration: f64,
}

impl Ffmpeg {
    pub fn listening_mix(
        &self,
        clips: &[Clip],
        duration: f64,
        output: &Path,
        fixture: bool,
    ) -> Result<()> {
        if clips.is_empty()
            || clips.len() > 256
            || !duration.is_finite()
            || duration <= 0.0
            || duration > 14400.0
        {
            return Err(Error::new(
                4,
                "INVALID_PREVIEW",
                "A preview needs 1–256 clips and a timeline up to four hours",
            ));
        }
        let parent = output
            .parent()
            .ok_or_else(|| Error::new(2, "UNSAFE_PATH", "Missing output directory"))?;
        nimo_core::storage::ensure_capacity(output, (duration * 192000.0) as u64 + 4096)?;
        std::fs::create_dir_all(parent)?;
        let temp = tempfile::NamedTempFile::new_in(parent)?;
        let mut cmd = Command::new(&self.ffmpeg);
        cmd.args(["-nostdin", "-v", "error", "-xerror", "-y"]);
        let mut filters = Vec::new();
        let mut labels = String::new();
        for (index, clip) in clips.iter().enumerate() {
            if !clip.start.is_finite()
                || clip.start < 0.0
                || !clip.duration.is_finite()
                || clip.start + clip.duration > duration + 0.00001
                || hash(&clip.path)? != clip.sha256
                || (self.inspect_audio(&clip.path)?.duration_seconds - clip.duration).abs()
                    > 0.00001
            {
                return Err(Error::new(
                    4,
                    "AUDIO_CHANGED",
                    "Preview input changed or falls outside the timeline",
                ));
            }
            cmd.args([
                "-protocol_whitelist",
                "file,pipe",
                "-f",
                audio_format(&clip.path)?,
                "-i",
            ])
            .arg(&clip.path);
            let offset = (clip.start * 48000.0).round() as u64;
            // Dynamic loudnorm can emit discontinuous timestamps at the tail of
            // longer MP3s. Time the normalized samples before applying the offset
            // so the output time limit cannot cut the last syllable short.
            filters.push(format!("[{index}:a]loudnorm=I=-16:TP=-1.5:LRA=11,aresample=48000,aformat=channel_layouts=stereo,asetpts=N/SR/TB,adelay={offset}S:all=1[c{index}]"));
            labels.push_str(&format!("[c{index}]"));
        }
        filters.push(format!(
            "{labels}amix=inputs={}:normalize=0,alimiter=limit=0.95:latency=1,apad[a]",
            clips.len()
        ));
        cmd.args([
            "-filter_complex",
            &filters.join(";"),
            "-map",
            "[a]",
            "-map_metadata",
            "-1",
            "-ar",
            "48000",
            "-ac",
            "2",
            "-t",
            &duration.to_string(),
            "-f",
            "wav",
            "-c:a",
            "pcm_s16le",
        ]);
        if fixture {
            cmd.args(["-metadata", "comment=Nimo TEST FIXTURE"]);
        }
        run(cmd.arg(temp.path()))?;
        if (self.inspect_audio(temp.path())?.duration_seconds - duration).abs() > 0.001 {
            return Err(Error::new(
                8,
                "PREVIEW_DURATION",
                "Preview duration differs from the planned timeline",
            ));
        }
        temp.persist_noclobber(output)
            .map_err(|e| Error::new(8, "WRITE_CONFLICT", e.error.to_string()))?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn long_mp3_auditions_preserve_the_gaps_and_final_clip() {
        let ff = Ffmpeg::default();
        if !ff.available() {
            assert!(std::env::var_os("NIMO_REQUIRE_FFMPEG").is_none());
            return;
        }
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("tone.mp3");
        // Exercise dynamic normalization with a stream lacking a Xing header.
        run(Command::new(&ff.ffmpeg)
            .args([
                "-nostdin",
                "-v",
                "error",
                "-f",
                "lavfi",
                "-i",
                "sine=duration=4.37:sample_rate=44100",
                "-metadata",
                "comment=Nimo TEST FIXTURE",
                "-c:a",
                "libmp3lame",
                "-b:a",
                "128k",
                "-write_xing",
                "0",
            ])
            .arg(&path))
        .unwrap();
        let duration = ff.inspect_audio(&path).unwrap().duration_seconds;
        let clips = [0., 1., 2.].map(|i| Clip {
            path: path.clone(),
            sha256: hash(&path).unwrap(),
            start: i * (duration + 1.0),
            duration,
        });
        let reel = dir.path().join("reel.wav");
        let end = clips[2].start + duration;
        ff.listening_mix(&clips, end, &reel, true).unwrap();
        let samples = run(Command::new(&ff.ffmpeg)
            .args(["-nostdin", "-v", "error", "-i"])
            .arg(&reel)
            .args(["-ac", "1", "-ar", "48000", "-f", "s16le", "-"]))
        .unwrap();
        let (samples, remainder) = samples.as_chunks::<2>();
        assert!(remainder.is_empty());
        assert_eq!(samples.len(), (end * 48000.0).round() as usize);
        let audible = |seconds: f64| {
            let start = (seconds * 48000.0).round() as usize;
            samples[start..start + 480]
                .iter()
                .any(|&b| i16::from_le_bytes(b).unsigned_abs() > 100)
        };
        for clip in &clips[1..] {
            assert!(!audible(clip.start - 0.5));
            assert!(audible(clip.start + 0.1));
        }
        assert!(audible(end - 0.08));
    }
}
