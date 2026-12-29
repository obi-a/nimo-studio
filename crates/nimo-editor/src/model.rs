use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Rate {
    pub numerator: u32,
    pub denominator: u32,
}
impl Rate {
    pub fn value(self) -> f64 {
        self.numerator as f64 / self.denominator as f64
    }
    pub fn valid(self) -> bool {
        self.numerator > 0
            && self.denominator > 0
            && self.numerator <= 1_000_000
            && self.denominator <= 1_000_000
    }
    pub fn ffmpeg(self) -> String {
        format!("{}/{}", self.numerator, self.denominator)
    }
}
impl Default for Rate {
    fn default() -> Self {
        Self {
            numerator: 1,
            denominator: 1,
        }
    }
}

/// A source presentation timestamp in its declared rational time base.
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Time {
    pub ticks: u64,
    pub time_base: Rate,
}
impl Time {
    pub fn seconds(self) -> f64 {
        self.ticks as f64 * self.time_base.value()
    }
    pub fn from_seconds(value: f64) -> Self {
        Self {
            ticks: (value * 1_000_000.0).round() as u64,
            time_base: Rate {
                numerator: 1,
                denominator: 1_000_000,
            },
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Output {
    pub width: u32,
    pub height: u32,
    pub fps: Rate,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Crop {
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Transform {
    pub crop: Option<Crop>,
    pub zoom_start: f64,
    pub zoom_end: f64,
    pub exposure: f64,
    pub contrast: f64,
    pub saturation: f64,
    pub temperature: f64,
}
impl Default for Transform {
    fn default() -> Self {
        Self {
            crop: None,
            zoom_start: 1.0,
            zoom_end: 1.0,
            exposure: 0.0,
            contrast: 1.0,
            saturation: 1.0,
            temperature: 0.0,
        }
    }
}
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum TransitionKind {
    #[default]
    Cut,
    Fade,
    Dissolve,
}
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Transition {
    pub kind: TransitionKind,
    pub frames: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Picture {
    pub take_id: String,
    pub sha256: String,
    pub source_in: Time,
    pub source_out: Time,
    pub at_frame: u64,
    pub frames: u64,
    #[serde(default)]
    pub hold_frames: u64,
    #[serde(default)]
    pub speed: Rate,
    #[serde(default)]
    pub transform: Transform,
    #[serde(default)]
    pub transition: Transition,
    #[serde(default)]
    pub reason: String,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum AudioSource {
    Take { take_id: String },
    Dialogue { take_id: String, track: usize },
    Asset { asset_id: String },
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Audio {
    pub source: AudioSource,
    pub sha256: String,
    pub source_in_sample: u64,
    pub source_out_sample: u64,
    pub at_sample: u64,
    #[serde(default)]
    pub gain_db: f64,
    #[serde(default)]
    pub fade_in_samples: u64,
    #[serde(default)]
    pub fade_out_samples: u64,
    #[serde(default)]
    pub duck_for_dialogue: bool,
    #[serde(default)]
    pub reason: String,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Title {
    pub text: String,
    pub at_frame: u64,
    pub frames: u64,
    #[serde(default = "title_size")]
    pub size: u32,
    #[serde(default)]
    pub position: TitlePosition,
}
fn title_size() -> u32 {
    36
}
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TitlePosition {
    Top,
    Center,
    #[default]
    Bottom,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EditPlan {
    pub schema: String,
    pub scene_id: String,
    pub source_snapshot_sha256: String,
    pub output: Output,
    pub picture: Vec<Picture>,
    #[serde(default)]
    pub audio: Vec<Audio>,
    #[serde(default)]
    pub titles: Vec<Title>,
    #[serde(default)]
    pub notes: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FilmScene {
    pub scene_id: String,
    pub version: u32,
    pub sha256: String,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FilmPlan {
    pub schema: String,
    pub scenes: Vec<FilmScene>,
    #[serde(default)]
    pub transition_frames: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SoundAsset {
    pub schema: String,
    pub id: String,
    pub path: std::path::PathBuf,
    pub sha256: String,
    pub kind: String,
    pub rights: String,
    pub status: String,
    pub fixture: bool,
}

pub const SAMPLE_RATE: u64 = 48_000;
pub const EDIT_SCHEMA: &str = "nimo-edit/0.1";
pub const FILM_SCHEMA: &str = "nimo-film/0.1";

pub fn samples(seconds: f64) -> u64 {
    (seconds * SAMPLE_RATE as f64).round() as u64
}
