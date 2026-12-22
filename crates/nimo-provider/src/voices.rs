//! Provider boundary for original voice design, saving a selected preview and directed speech.
use crate::openrouter::bounded;
use async_trait::async_trait;
use base64::{Engine, engine::general_purpose::STANDARD};
use nimo_core::{
    Error, Result,
    money::{Usd, price_times},
};
use reqwest::{Client, Response, redirect::Policy};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::time::Duration;

pub const DESIGN: &str = "eleven_ttv_v4";
pub const SPEECH: &str = "eleven_v4";
pub const PROVIDER: &str = "elevenlabs";
const ORIGIN: &str = "https://api.elevenlabs.io/v1";
// Published Eleven v4 USD list price, reviewed 2026-12-17. A floor only.
const V4_MICROS_PER_CHARACTER: u64 = 80;
const MAX_MP3: usize = 15 * 1024 * 1024;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Rates {
    pub tier: String,
    pub valid_until: chrono::DateTime<chrono::Utc>,
    pub source: String,
    pub design_usd_per_character: Option<String>,
    pub speech_usd_per_character: Option<String>,
}
impl Rates {
    pub fn reviewed() -> Result<Self> {
        std::env::var("NIMO_ELEVENLABS_PRICING")
            .ok()
            .and_then(|v| serde_json::from_str(&v).ok())
            .ok_or_else(unpriced)
    }
    pub fn bound(&self, request: &Request) -> Result<Usd> {
        let (rate, text) = match request {
            Request::Design { passage, .. } => (&self.design_usd_per_character, passage),
            Request::Speech { text, .. } => (&self.speech_usd_per_character, text),
        };
        if self.tier.trim().is_empty()
            || self.source.trim().is_empty()
            || self.valid_until <= chrono::Utc::now()
        {
            return Err(unpriced());
        }
        let rate = rate.as_deref().ok_or_else(unpriced)?;
        // UTF-8 bytes conservatively cover scalar or UTF-16 counts, including direction tags.
        let bound = price_times(rate, text.len() as u64)?;
        if bound.0 == 0
            || (matches!(request, Request::Speech { .. })
                && bound.0 < V4_MICROS_PER_CHARACTER * text.len() as u64)
        {
            return Err(unpriced());
        }
        Ok(bound)
    }
}
fn unpriced() -> Error {
    Error::new(
        6,
        "PRICING_BOUND_UNVERIFIED",
        "Supply current reviewed ElevenLabs account ceilings in NIMO_ELEVENLABS_PRICING (see docs/voices.md)",
    )
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Request {
    Design {
        description: String,
        passage: String,
    },
    Speech {
        voice: String,
        text: String,
        speed: f64,
        language: String,
    },
}
impl Request {
    pub fn validate(&self) -> Result<()> {
        let valid = match self {
            Self::Design {
                description,
                passage,
            } => {
                (20..=1000).contains(&description.trim().chars().count())
                    && (100..=1000).contains(&passage.trim().chars().count())
                    && description.chars().count() <= 1000
                    && passage.chars().count() <= 1000
            }
            Self::Speech {
                voice,
                text,
                speed,
                language,
            } => {
                valid_id(voice)
                    && !text.trim().is_empty()
                    && text.chars().count() <= 10000
                    && (0.7..=1.2).contains(speed)
                    && language.len() == 2
                    && language.bytes().all(|b| b.is_ascii_lowercase())
            }
        };
        if !valid {
            return Err(Error::new(
                2,
                "INVALID_VOICE_REQUEST",
                "Expected a 20–1000 character description and 100–1000 character audition, or supported voice, language, text and speed",
            ));
        }
        Ok(())
    }
}
pub struct Sample {
    pub preview: Option<String>,
    pub bytes: Vec<u8>,
}
pub struct Generated {
    pub samples: Vec<Sample>,
    pub request_id: Option<String>,
    pub character_cost: Option<u64>,
}
#[async_trait]
pub trait VoiceProvider: Send + Sync {
    fn name(&self) -> &str;
    fn fixture(&self) -> bool;
    fn rates(&self) -> Result<Rates>;
    async fn check(&self, tier: &str, requests: &[Request]) -> Result<()>;
    async fn generate(&self, request: &Request) -> Result<Generated>;
    async fn check_save(&self) -> Result<()>;
    async fn save(&self, name: &str, description: &str, preview: &str) -> Result<String>;
    async fn verify_voice(&self, id: &str) -> Result<()>;
}

pub struct ElevenLabs {
    client: Client,
    base: String,
    fixture: bool,
}
fn valid_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 128
        && id
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'_'))
}
fn invalid() -> Error {
    Error::new(
        5,
        "INVALID_VOICE_RESPONSE",
        "ElevenLabs returned incomplete or unsupported data",
    )
}
fn uncertain() -> Error {
    Error::new(
        5,
        "SUBMISSION_UNCERTAIN",
        "ElevenLabs may have accepted the request. Do not resubmit automatically",
    )
}
impl ElevenLabs {
    pub fn from_env() -> Result<Self> {
        if std::env::var("NIMO_ALLOW_MOCK_PROVIDER").as_deref() == Ok("1") {
            let base = std::env::var("ELEVENLABS_BASE_URL").unwrap_or_default();
            let url = url::Url::parse(&base).map_err(|_| {
                Error::new(2, "UNTRUSTED_PROVIDER", "Expected a loopback mock server")
            })?;
            if url.scheme() != "http"
                || !matches!(url.host_str(), Some("127.0.0.1" | "[::1]"))
                || !url.username().is_empty()
                || url.password().is_some()
                || url.query().is_some()
                || url.fragment().is_some()
                || std::env::var("ELEVENLABS_API_KEY").as_deref() != Ok("test-key")
            {
                return Err(Error::new(
                    2,
                    "UNTRUSTED_PROVIDER",
                    "Voice fixtures require loopback HTTP and test-key",
                ));
            }
            return Self::build(url.as_str().trim_end_matches('/').into(), true);
        }
        Self::build(ORIGIN.into(), false)
    }
    fn build(base: String, fixture: bool) -> Result<Self> {
        Ok(Self {
            client: Client::builder()
                .redirect(Policy::none())
                .retry(reqwest::retry::never())
                .connect_timeout(Duration::from_secs(10))
                .timeout(Duration::from_secs(90))
                .build()
                .map_err(|_| invalid())?,
            base,
            fixture,
        })
    }
    async fn send(&self, path: &str, body: Option<Value>) -> Result<Response> {
        let key = if self.fixture {
            "test-key".into()
        } else {
            std::env::var("ELEVENLABS_API_KEY")
                .ok()
                .filter(|v| !v.trim().is_empty())
                .ok_or_else(|| {
                    Error::new(
                        5,
                        "CREDENTIALS_MISSING",
                        "Set ELEVENLABS_API_KEY in the environment",
                    )
                })?
        };
        let url = format!("{}/{}", self.base, path);
        let request = if let Some(data) = &body {
            self.client.post(url).json(data)
        } else {
            self.client.get(url)
        };
        let response = request
            .header("xi-api-key", key)
            .send()
            .await
            .map_err(|_| {
                if body.is_some() {
                    uncertain()
                } else {
                    Error::new(5, "PROVIDER_NETWORK", "ElevenLabs capability check failed")
                }
            })?;
        let status = response.status();
        if !status.is_success() {
            if body.is_some() && (status.is_server_error() || status.as_u16() == 408) {
                return Err(uncertain());
            }
            return Err(Error::new(
                5,
                if status.is_redirection() {
                    "UNSAFE_REDIRECT"
                } else {
                    "PROVIDER_HTTP"
                },
                format!(
                    "ElevenLabs returned HTTP {}. Check account permissions, limits or preview availability",
                    status.as_u16()
                ),
            ));
        }
        Ok(response)
    }
    async fn get(&self, path: &str) -> Result<Value> {
        serde_json::from_slice(&bounded(self.send(path, None).await?, 4 * 1024 * 1024).await?)
            .map_err(|_| invalid())
    }
    async fn capacity(&self, tier: Option<&str>, saving: bool) -> Result<()> {
        let account = self.get("user/subscription").await?;
        if tier.is_some_and(|t| account["tier"] != t) {
            return Err(unpriced());
        }
        if saving {
            let number = |k: &str| account[k].as_u64().ok_or_else(invalid);
            if number("voice_slots_used")? >= number("voice_limit")?
                || (!matches!(account.get("max_voice_add_edits"), Some(Value::Null))
                    && number("voice_add_edit_counter")? >= number("max_voice_add_edits")?)
            {
                return Err(Error::new(
                    4,
                    "VOICE_CAPACITY",
                    "No verified free voice slots or edit quota",
                ));
            }
        }
        Ok(())
    }
}
#[async_trait]
impl VoiceProvider for ElevenLabs {
    fn name(&self) -> &str {
        PROVIDER
    }
    fn fixture(&self) -> bool {
        self.fixture
    }
    fn rates(&self) -> Result<Rates> {
        Rates::reviewed()
    }
    async fn check(&self, tier: &str, requests: &[Request]) -> Result<()> {
        self.capacity(
            Some(tier),
            requests.iter().any(|r| matches!(r, Request::Design { .. })),
        )
        .await?;
        let models = self.get("models").await?;
        let model = models
            .as_array()
            .and_then(|models| {
                models
                    .iter()
                    .find(|m| m["model_id"] == SPEECH && m["can_do_text_to_speech"] == true)
            })
            .ok_or_else(|| Error::new(4, "VOICE_MODEL_UNAVAILABLE", "Eleven v4 is unavailable"))?;
        let mut checked = std::collections::BTreeSet::new();
        for req in requests {
            req.validate()?;
            if let Request::Speech {
                voice,
                language,
                text,
                ..
            } = req
            {
                if !model["languages"]
                    .as_array()
                    .is_some_and(|list| list.iter().any(|l| l["language_id"] == *language))
                    || model["maximum_text_length_per_request"]
                        .as_u64()
                        .is_none_or(|n| text.chars().count() as u64 > n)
                {
                    return Err(Error::new(
                        4,
                        "VOICE_CAPABILITY_UNVERIFIED",
                        "Unavailable speech language or input limit",
                    ));
                }
                if checked.insert(voice) {
                    self.verify_voice(voice).await?;
                }
            }
        }
        Ok(())
    }
    async fn verify_voice(&self, id: &str) -> Result<()> {
        if !valid_id(id) {
            return Err(invalid());
        }
        let voice = self.get(&format!("voices/{id}")).await?;
        if voice["voice_id"] != id
            || voice["category"] != "generated"
            || (!voice["sharing"]["rate"].is_null()
                && voice["sharing"]["rate"].as_f64() != Some(0.0))
        {
            return Err(Error::new(
                4,
                "VOICE_CAPABILITY_UNVERIFIED",
                "Expected an accessible designed voice without custom rates",
            ));
        }
        Ok(())
    }
    async fn check_save(&self) -> Result<()> {
        self.capacity(None, true).await
    }
    async fn save(&self, name: &str, description: &str, preview: &str) -> Result<String> {
        if !valid_id(preview) {
            return Err(invalid());
        }
        let body = json!({
            "voice_name":name, "voice_description":description, "generated_voice_id":preview
        });
        let response = self.send("text-to-voice", Some(body)).await?;
        let result: Value = serde_json::from_slice(
            &bounded(response, 4 * 1024 * 1024)
                .await
                .map_err(|_| uncertain())?,
        )
        .map_err(|_| uncertain())?;
        result["voice_id"]
            .as_str()
            .filter(|s| valid_id(s))
            .map(str::to_owned)
            .ok_or_else(uncertain)
    }
    async fn generate(&self, request: &Request) -> Result<Generated> {
        request.validate()?;
        let (path, data) = match request {
            Request::Design {
                description,
                passage,
            } => (
                "text-to-voice/design".to_string(),
                json!({"model_id":DESIGN,"voice_description":description,"text":passage,"auto_generate_text":false,"stream_previews":false,"should_enhance":false}),
            ),
            Request::Speech {
                voice,
                text,
                speed,
                language,
            } => (
                format!("text-to-speech/{voice}"),
                json!({"model_id":SPEECH,"text":text,"language_code":language,"voice_settings":{"speed":speed}}),
            ),
        };
        let response = self
            .send(&format!("{path}?output_format=mp3_44100_128"), Some(data))
            .await?;
        let header = |key: &str| {
            response
                .headers()
                .get(key)
                .and_then(|h| h.to_str().ok())
                .filter(|s| valid_id(s))
                .map(str::to_owned)
        };
        let request_id = header("request-id");
        let character_cost = header("character-cost").and_then(|s| s.parse().ok());
        let samples = if let Request::Design { passage, .. } = request {
            let data: Value = serde_json::from_slice(
                &bounded(response, 64 * 1024 * 1024)
                    .await
                    .map_err(|_| uncertain())?,
            )
            .map_err(|_| invalid())?;
            let list = data["previews"]
                .as_array()
                .filter(|v| (1..=3).contains(&v.len()))
                .ok_or_else(invalid)?;
            if data["text"] != *passage {
                return Err(invalid());
            }
            let mut ids = std::collections::BTreeSet::new();
            let mut previews = vec![];
            for item in list {
                let id = item["generated_voice_id"]
                    .as_str()
                    .filter(|s| valid_id(s) && ids.insert(*s))
                    .ok_or_else(invalid)?;
                let bytes = STANDARD
                    .decode(item["audio_base_64"].as_str().ok_or_else(invalid)?)
                    .map_err(|_| invalid())?;
                if bytes.is_empty()
                    || bytes.len() > MAX_MP3
                    || !matches!(
                        item["media_type"].as_str(),
                        Some("audio/mpeg" | "audio/mp3")
                    )
                {
                    return Err(invalid());
                }
                previews.push(Sample {
                    preview: Some(id.into()),
                    bytes,
                });
            }
            previews
        } else {
            if !response
                .headers()
                .get("content-type")
                .and_then(|h| h.to_str().ok())
                .is_some_and(|s| s.split(';').next() == Some("audio/mpeg"))
            {
                return Err(invalid());
            }
            vec![Sample {
                preview: None,
                bytes: bounded(response, MAX_MP3).await.map_err(|_| uncertain())?,
            }]
        };
        Ok(Generated {
            samples,
            request_id,
            character_cost,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reviewed_prices_fail_closed_and_include_all_directed_bytes() {
        let mut rates = Rates {
            tier: "fixture".into(),
            valid_until: chrono::Utc::now() + chrono::Duration::days(1),
            source: "TEST FIXTURE".into(),
            speech_usd_per_character: None,
            design_usd_per_character: None,
        };
        let text = "[warm] Hé…";
        let r = Request::Speech {
            voice: "test".into(),
            text: text.into(),
            speed: 1.0,
            language: "en".into(),
        };
        assert!(rates.bound(&r).is_err());
        rates.speech_usd_per_character = Some("0.000001".into());
        assert!(rates.bound(&r).is_err());
        rates.speech_usd_per_character = Some("0.00008".into());
        assert_eq!(rates.bound(&r).unwrap(), Usd(text.len() as u64 * 80));
        rates.valid_until = chrono::Utc::now() - chrono::Duration::days(1);
        assert!(rates.bound(&r).is_err());
    }
}
