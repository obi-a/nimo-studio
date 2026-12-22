//! Provider-neutral media and inference contracts. Spending is enforced by production services.
pub mod mock;
pub mod openrouter;
pub mod performance_delivery;
pub mod staging;
pub mod video;
pub mod voices;
use async_trait::async_trait;
use nimo_core::{
    Error, Result,
    money::{Usd, price_times},
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::path::Path;

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum ModelKind {
    Text,
    Image,
    Video,
    Speech,
}
impl ModelKind {
    pub fn name(self) -> &'static str {
        match self {
            Self::Text => "text",
            Self::Image => "image",
            Self::Video => "video",
            Self::Speech => "speech",
        }
    }
}
impl std::str::FromStr for ModelKind {
    type Err = Error;
    fn from_str(s: &str) -> Result<Self> {
        match s {
            "text" => Ok(Self::Text),
            "image" => Ok(Self::Image),
            "video" => Ok(Self::Video),
            "speech" => Ok(Self::Speech),
            _ => Err(Error::new(
                2,
                "INVALID_MODEL_KIND",
                "Expected text, image, video, or speech",
            )),
        }
    }
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ModelCaps {
    pub id: String,
    pub kind: ModelKind,
    pub durations: Vec<u32>,
    pub resolutions: Vec<String>,
    pub aspect_ratios: Vec<String>,
    pub frame_types: Vec<String>,
    pub reference_limit: Option<usize>,
    pub tool_calling: bool,
    pub generate_audio: bool,
    pub raw: Value,
}
fn strings(v: &Value) -> Vec<String> {
    v.as_array()
        .map(|a| {
            a.iter()
                .filter_map(|s| s.as_str().map(str::to_owned))
                .collect()
        })
        .unwrap_or_default()
}
impl ModelCaps {
    pub fn from_raw(raw: Value, kind: ModelKind) -> Result<Self> {
        let id = raw["id"]
            .as_str()
            .ok_or_else(|| Error::new(5, "PROVIDER_SCHEMA", "Model has no ID"))?
            .to_owned();
        let parameters = strings(&raw["supported_parameters"]);
        Ok(Self {
            id,
            kind,
            durations: raw["supported_durations"]
                .as_array()
                .map(|a| {
                    a.iter()
                        .filter_map(|n| n.as_u64().and_then(|n| u32::try_from(n).ok()))
                        .collect()
                })
                .unwrap_or_default(),
            resolutions: strings(&raw["supported_resolutions"]),
            aspect_ratios: strings(&raw["supported_aspect_ratios"]),
            frame_types: strings(&raw["supported_frame_images"]),
            reference_limit: raw["max_input_references"]
                .as_u64()
                .or_else(|| {
                    raw.pointer("/supported_parameters/input_references/max")
                        .and_then(Value::as_u64)
                })
                .and_then(|n| usize::try_from(n).ok()),
            tool_calling: parameters.iter().any(|s| s == "tools"),
            generate_audio: raw["generate_audio"].as_bool().unwrap_or(false),
            raw,
        })
    }
    pub fn quote_video(&self, seconds: u32, resolution: &str, aspect: &str) -> Result<Usd> {
        self.quote_video_with_inputs(seconds, resolution, aspect, 0)
    }
    pub fn quote_chat(&self, input_bytes: usize, max_tokens: u32) -> Result<Usd> {
        let prompt = self
            .raw
            .pointer("/pricing/prompt")
            .and_then(Value::as_str)
            .ok_or_else(|| Error::new(6, "UNKNOWN_PRICING", "No text input price"))?;
        let completion = self
            .raw
            .pointer("/pricing/completion")
            .and_then(Value::as_str)
            .ok_or_else(|| Error::new(6, "UNKNOWN_PRICING", "No text output price"))?;
        // Byte count plus a fixed tool/message framing allowance bounds ordinary text tokenization conservatively.
        let subtotal = price_times(
            prompt,
            (input_bytes as u64)
                .checked_add(4096)
                .ok_or_else(|| Error::new(6, "COST_OVERFLOW", "Input too large"))?,
        )?
        .plus(price_times(completion, u64::from(max_tokens))?)?;
        subtotal.plus(price_times(
            self.raw
                .pointer("/pricing/request")
                .and_then(Value::as_str)
                .unwrap_or("0"),
            1,
        )?)
    }
    pub fn quote_speech(&self, characters: usize) -> Result<Usd> {
        let price=self.raw.pointer("/pricing/per_character").and_then(Value::as_str).ok_or_else(||Error::new(6,"UNKNOWN_PRICING","Speech pricing must declare verified per-character units; output-duration/token pricing requires an explicit bound"))?;
        price_times(price, characters as u64)
    }
    pub fn quote_image(&self) -> Result<Usd> {
        self.quote_image_with_references(0)
    }
    pub fn quote_image_with_references(&self, references: usize) -> Result<Usd> {
        if self.kind != ModelKind::Image {
            return Err(Error::new(
                4,
                "MODEL_INCOMPATIBLE",
                "Expected an image model",
            ));
        }
        if let Some(endpoints) = self.raw["nimo_image_pricing"].as_array() {
            return endpoints
                .iter()
                .map(|endpoint| {
                    endpoint
                        .as_array()
                        .ok_or_else(|| {
                            Error::new(6, "UNKNOWN_PRICING", "Invalid endpoint image pricing")
                        })?
                        .iter()
                        .try_fold(Usd(0), |total, line| {
                            let count = match line["billable"].as_str() {
                                Some("output_image") => 1,
                                Some("input_image" | "input_reference") => references as u64,
                                _ => {
                                    return Err(Error::new(
                                        6,
                                        "UNKNOWN_PRICING",
                                        "Unknown image billing component",
                                    ));
                                }
                            };
                            let price = line["cost_usd"]
                                .as_str()
                                .map(str::to_owned)
                                .unwrap_or_else(|| line["cost_usd"].to_string());
                            if line["unit"] != "image" {
                                return Err(Error::new(
                                    6,
                                    "UNKNOWN_PRICING",
                                    "Only verified per-image units are bounded",
                                ));
                            }
                            total.plus(price_times(&price, count)?)
                        })
                })
                .collect::<Result<Vec<_>>>()?
                .into_iter()
                .max()
                .ok_or_else(|| Error::new(6, "UNKNOWN_PRICING", "No endpoint price bounds"));
        }
        let price = self.raw.pointer("/pricing/per_image").and_then(Value::as_str).ok_or_else(|| Error::new(6,"UNKNOWN_PRICING","Image pricing needs verified total per-image units; token and megapixel pricing require separate bounds"))?;
        price_times(price, 1)
    }
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VideoRequest {
    /// A verified, short-lived capability. Never include in saved requests or logs.
    #[serde(skip)]
    pub performance_reference: Option<performance_delivery::Reference>,
    pub model: String,
    pub prompt: String,
    pub duration: u32,
    pub resolution: String,
    pub aspect_ratio: String,
    #[serde(skip_serializing_if = "Vec::is_empty", default)]
    pub frame_images: Vec<Value>,
    #[serde(skip_serializing_if = "Vec::is_empty", default)]
    pub input_references: Vec<Value>,
    pub generate_audio: bool,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RemoteJob {
    pub id: String,
    #[serde(default)]
    pub generation_id: Option<String>,
    pub status: String,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RemoteStatus {
    pub id: String,
    pub status: String,
    #[serde(default)]
    pub generation_id: Option<String>,
    #[serde(default)]
    pub usage: Value,
    #[serde(default)]
    pub error: Option<String>,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChatRequest {
    pub model: String,
    pub messages: Vec<Value>,
    #[serde(skip_serializing_if = "Vec::is_empty", default)]
    pub tools: Vec<Value>,
    pub max_tokens: u32,
    #[serde(default)]
    pub provider: Value,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChatResponse {
    pub id: String,
    pub message: Value,
    pub usage: Value,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SpeechRequest {
    pub model: String,
    pub input: String,
    pub voice: Option<String>,
    pub instructions: Option<String>,
    pub response_format: String,
    #[serde(skip_serializing_if = "Vec::is_empty", default)]
    pub input_references: Vec<Value>,
    #[serde(default)]
    pub provider: Value,
}
#[derive(Debug, Clone)]
pub struct AudioResult {
    pub bytes: Vec<u8>,
    pub content_type: String,
    pub generation_id: Option<String>,
}
#[derive(Debug, Clone)]
pub struct ImageResult {
    pub bytes: Vec<u8>,
    pub media_type: String,
    pub usage: Value,
}
#[derive(Clone, Serialize, Deserialize)]
pub struct ImageRequest {
    pub model: String,
    pub prompt: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub input_references: Vec<Value>,
    pub n: u32,
    #[serde(default)]
    pub provider: Value,
}
#[async_trait]
pub trait ModelProvider: Send + Sync {
    async fn bounded_model(&self, model: &ModelCaps) -> Result<ModelCaps> {
        if self.fixture() {
            return Ok(model.clone());
        }
        Err(Error::new(
            6,
            "PRICING_BOUND_UNVERIFIED",
            "Provider must establish a conservative endpoint pricing bound",
        ))
    }
    fn name(&self) -> &str;
    fn endpoint(&self) -> String {
        self.name().into()
    }
    fn fixture(&self) -> bool {
        false
    }
    async fn list_models(&self, kind: ModelKind) -> Result<Vec<ModelCaps>>;
    async fn chat(&self, request: &ChatRequest) -> Result<ChatResponse>;
    async fn generate_image(&self, request: &ImageRequest) -> Result<ImageResult>;
    async fn synthesize_speech(&self, request: &SpeechRequest) -> Result<AudioResult>;
    async fn submit_video(&self, request: &VideoRequest) -> Result<RemoteJob>;
    async fn poll_video(&self, id: &str) -> Result<RemoteStatus>;
    async fn download_video(&self, id: &str, target: &Path) -> Result<()>;
    async fn usage(&self, id: &str) -> Result<Value>;
}
pub fn usage_cost(usage: &Value) -> Result<Option<Usd>> {
    match usage.get("cost").or_else(|| usage.get("total_cost")) {
        Some(value) if !value.is_null() => Ok(Some(
            value
                .as_str()
                .map(str::to_owned)
                .unwrap_or_else(|| value.to_string())
                .parse()?,
        )),
        _ => Ok(None),
    }
}
pub async fn catalog(
    provider: &dyn ModelProvider,
    project: &nimo_core::Project,
    kind: ModelKind,
    refresh: bool,
) -> Result<Value> {
    let path = nimo_core::fs::safe_join(
        &project.root,
        format!(".nimo/cache/models-{}.json", kind.name()),
    )?;
    if !refresh && path.exists() {
        return Ok(serde_json::from_slice(&std::fs::read(path)?)?);
    }
    let models = provider.list_models(kind).await?;
    let snapshot = json!({"schema":"nimo-model-catalog/0.1","provider":provider.name(),"refreshed_at":chrono::Utc::now().to_rfc3339(),"kind":kind,"models":models});
    nimo_core::fs::write_json(&path, &snapshot, true)?;
    Ok(snapshot)
}

/// Explicitly refresh one model's endpoint bounds for subsequent offline quotes.
pub async fn refresh_model(
    provider: &dyn ModelProvider,
    project: &nimo_core::Project,
    kind: ModelKind,
    id: &str,
) -> Result<Value> {
    let mut models = provider.list_models(kind).await?;
    let index = models
        .iter()
        .position(|model| model.id == id)
        .ok_or_else(|| {
            Error::new(
                4,
                "MODEL_UNAVAILABLE",
                "Model is absent from current discovery",
            )
        })?;
    models[index] = provider.bounded_model(&models[index]).await?;
    let selected = serde_json::to_value(&models[index])?;
    let snapshot = json!({"schema":"nimo-model-catalog/0.1","provider":provider.name(),"refreshed_at":chrono::Utc::now().to_rfc3339(),"kind":kind,"models":models});
    nimo_core::fs::write_json(
        &nimo_core::fs::safe_join(
            &project.root,
            format!(".nimo/cache/models-{}.json", kind.name()),
        )?,
        &snapshot,
        true,
    )?;
    Ok(selected)
}
