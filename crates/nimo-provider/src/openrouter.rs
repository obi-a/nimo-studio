use crate::*;
use base64::Engine;
use reqwest::{Client, Method, Response, redirect::Policy};
use std::{
    io::Write,
    time::{Duration, Instant},
};
use url::Url;

const REQUEST_TIMEOUT: Duration = Duration::from_secs(120);
const VIDEO_SUBMISSION_TIMEOUT: Duration = Duration::from_secs(300);

pub struct OpenRouter {
    client: Client,
    base: Url,
    key: Option<String>,
    mock: bool,
}
impl OpenRouter {
    pub fn from_env() -> Result<Self> {
        let base =
            std::env::var("OPENROUTER_BASE_URL").unwrap_or("https://openrouter.ai/api/v1/".into());
        let key = std::env::var("OPENROUTER_API_KEY").ok();
        let url = Url::parse(&format!("{}/", base.trim_end_matches('/')))
            .map_err(|_| Error::new(2, "UNTRUSTED_PROVIDER", "Invalid provider base URL"))?;
        let mock = std::env::var("NIMO_ALLOW_MOCK_PROVIDER").as_deref() == Ok("1");
        if mock {
            if key.as_deref() != Some("test-key")
                || ![Some("localhost"), Some("127.0.0.1"), Some("[::1]")].contains(&url.host_str())
            {
                return Err(Error::new(
                    2,
                    "UNTRUSTED_PROVIDER",
                    "Mock mode requires a loopback server and OPENROUTER_API_KEY=test-key",
                ));
            }
        } else if url.scheme() != "https"
            || url.path() != "/api/v1/"
            || !((url.host_str() == Some("openrouter.ai")
                && url.port_or_known_default() == Some(443))
                || std::env::var("NIMO_TRUSTED_OPENROUTER_ORIGINS")
                    .ok()
                    .is_some_and(|origins| {
                        origins
                            .split(',')
                            .any(|origin| origin.trim() == url.origin().ascii_serialization())
                    }))
        {
            return Err(Error::new(
                2,
                "UNTRUSTED_PROVIDER",
                "Only the official HTTPS OpenRouter origin is trusted for real credentials",
            ));
        }
        if !url.username().is_empty()
            || url.password().is_some()
            || url.query().is_some()
            || url.fragment().is_some()
        {
            return Err(Error::new(
                2,
                "UNTRUSTED_PROVIDER",
                "Provider URL must not include credentials, query, or fragment",
            ));
        }
        Self::build(url, key, mock)
    }
    pub fn for_test(base: &str) -> Result<Self> {
        Self::build(
            Url::parse(&format!("{}/", base.trim_end_matches('/')))
                .map_err(|_| Error::new(2, "INVALID_TEST_URL", "Invalid mock URL"))?,
            Some("test-key".into()),
            true,
        )
    }
    fn build(base: Url, key: Option<String>, mock: bool) -> Result<Self> {
        Ok(Self {
            client: Client::builder()
                .redirect(Policy::none())
                .connect_timeout(Duration::from_secs(10))
                .timeout(REQUEST_TIMEOUT)
                .build()
                .map_err(|_| Error::new(5, "HTTP_CLIENT", "Unable to initialize TLS client"))?,
            base,
            key,
            mock,
        })
    }
    fn url(&self, segments: &[&str]) -> Result<Url> {
        let mut url = self.base.clone();
        {
            let mut path = url
                .path_segments_mut()
                .map_err(|_| Error::new(2, "INVALID_BASE_URL", "Invalid API base"))?;
            path.pop_if_empty();
            for part in segments {
                path.push(part);
            }
        }
        Ok(url)
    }
    fn request(&self, method: Method, url: Url) -> reqwest::RequestBuilder {
        // Inline references can make this POST much larger than status requests.
        let video_submission = method == Method::POST && url.path().ends_with("/videos");
        let request = self.client.request(method, url);
        if video_submission {
            request.timeout(VIDEO_SUBMISSION_TIMEOUT)
        } else {
            request
        }
    }
    async fn send(
        &self,
        method: Method,
        url: Url,
        body: Option<Value>,
        paid: bool,
    ) -> Result<Response> {
        if paid && self.key.is_none() {
            return Err(Error::new(
                5,
                "CREDENTIALS_MISSING",
                "Set OPENROUTER_API_KEY in the environment",
            ));
        }
        let mut request = self.request(method, url);
        if let Some(key) = &self.key {
            request = request.bearer_auth(key);
        }
        if let Some(body) = body {
            request = request.json(&body);
        }
        let started = Instant::now();
        let response = request.send().await.map_err(|error| {
            Error::new(
                5,
                if paid {
                    "SUBMISSION_UNCERTAIN"
                } else {
                    "PROVIDER_NETWORK"
                },
                if paid {
                    "Chargeable request outcome is uncertain; do not resubmit automatically"
                } else {
                    "Provider connection failed; polling/download may be resumed"
                },
            )
            .context(json!({
                "submission_uncertain": paid,
                "transport": {
                    "timeout": error.is_timeout(),
                    "connect": error.is_connect(),
                    "request": error.is_request(),
                    "body": error.is_body(),
                    "decode": error.is_decode(),
                    "elapsed_ms": started.elapsed().as_millis().min(u128::from(u64::MAX)) as u64
                }
            }))
        })?;
        let status = response.status();
        if !status.is_success() {
            let retry = response
                .headers()
                .get("retry-after")
                .and_then(|v| v.to_str().ok())
                .and_then(|s| s.parse::<u64>().ok());
            let generation_id = response
                .headers()
                .get("x-generation-id")
                .and_then(|value| value.to_str().ok())
                .filter(|value| {
                    value.starts_with("gen-")
                        && value.len() <= 128
                        && value.len() > 4
                        && value
                            .bytes()
                            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
                });
            return Err(Error::new(5,if status.is_redirection(){"UNSAFE_REDIRECT"}else{"PROVIDER_HTTP"},format!("OpenRouter returned HTTP {}; response body withheld to protect private inputs",status.as_u16())).context(json!({"http_status":status.as_u16(),"retry_after_seconds":retry,"submission_uncertain":paid && status.is_server_error(),"reported_generation_id":generation_id})));
        }
        Ok(response)
    }
    async fn json(
        &self,
        method: Method,
        segments: &[&str],
        body: Option<Value>,
        paid: bool,
    ) -> Result<Value> {
        let response = self.send(method, self.url(segments)?, body, paid).await?;
        let bytes = match bounded(response, 128 * 1024 * 1024).await {
            Ok(bytes) => bytes,
            // Even a 2xx response can lose the job ID during body transfer.
            Err(error) if paid && segments == ["videos"] => {
                return Err(Error::new(
                    5,
                    "SUBMISSION_UNCERTAIN",
                    "Video submission response could not be read. Do not resubmit automatically",
                )
                .context(json!({"submission_uncertain":true,"response_error":error.code})));
            }
            Err(error) => return Err(error),
        };
        serde_json::from_slice(&bytes).map_err(|_|Error::new(5,if paid{"SUBMISSION_UNCERTAIN"}else{"PROVIDER_SCHEMA"},"Provider returned malformed JSON; chargeable requests must not be repeated blindly"))
    }
}
#[test]
fn only_video_submission_extends_the_request_deadline() {
    let provider = OpenRouter::for_test("http://127.0.0.1:1/api/v1").unwrap();
    let deadline = |method, path: &[&str]| {
        provider
            .request(method, provider.url(path).unwrap())
            .build()
            .unwrap()
            .timeout()
            .copied()
            .unwrap_or(REQUEST_TIMEOUT)
            .as_secs()
    };
    assert_eq!(deadline(Method::POST, &["videos"]), 300);
    assert_eq!(deadline(Method::GET, &["videos", "id"]), 120);
    assert_eq!(deadline(Method::GET, &["videos", "id", "content"]), 120);
    assert_eq!(deadline(Method::POST, &["images"]), 120);
}

pub(crate) async fn bounded(mut response: Response, max: usize) -> Result<Vec<u8>> {
    if response.content_length().is_some_and(|n| n > max as u64) {
        return Err(Error::new(
            5,
            "DOWNLOAD_TOO_LARGE",
            "Provider response exceeds size limit",
        ));
    }
    let mut bytes = vec![];
    while let Some(chunk) = response
        .chunk()
        .await
        .map_err(|_| Error::new(5, "PROVIDER_NETWORK", "Response transfer interrupted"))?
    {
        if bytes.len().saturating_add(chunk.len()) > max {
            return Err(Error::new(
                5,
                "DOWNLOAD_TOO_LARGE",
                "Provider response exceeds size limit",
            ));
        }
        bytes.extend_from_slice(&chunk);
    }
    Ok(bytes)
}
#[async_trait]
impl ModelProvider for OpenRouter {
    async fn bounded_model(&self, model: &ModelCaps) -> Result<ModelCaps> {
        if self.mock && !matches!(model.kind, ModelKind::Image | ModelKind::Video) {
            return Ok(model.clone());
        }
        if model.kind == ModelKind::Video {
            let parts = model.id.split('/').collect::<Vec<_>>();
            if parts.len() != 2 {
                return Err(Error::new(
                    4,
                    "MODEL_ID_UNSUPPORTED",
                    "Expected an owner/model video slug",
                ));
            }
            let value = self
                .json(
                    Method::GET,
                    &["models", parts[0], parts[1], "endpoints"],
                    None,
                    false,
                )
                .await?;
            let endpoints = value.pointer("/data/endpoints").and_then(Value::as_array)
                .filter(|endpoints| endpoints.len() == 1)
                .ok_or_else(|| Error::new(6,"PRICING_BOUND_UNVERIFIED","Video catalog pricing requires exactly one published endpoint; multiple or missing endpoint bounds remain unsupported"))?;
            let endpoint = &endpoints[0];
            if endpoint["model_id"] != model.id
                || endpoint["tag"].as_str().is_none_or(str::is_empty)
            {
                return Err(Error::new(
                    6,
                    "PRICING_BOUND_UNVERIFIED",
                    "Video endpoint identity is unverified",
                ));
            }
            let mut bounded = model.clone();
            bounded.raw["nimo_video_endpoint_bound"] = json!({
                "method":"maximum explicit video SKU across settings for the sole published endpoint, plus image fees; no discounts",
                "endpoint_tag":endpoint["tag"],"model_id":model.id
            });
            return Ok(bounded);
        }
        if model.kind == ModelKind::Image {
            let parts = model.id.split('/').collect::<Vec<_>>();
            if parts.len() != 2 {
                return Err(Error::new(
                    4,
                    "MODEL_ID_UNSUPPORTED",
                    "Expected an owner/model image slug",
                ));
            }
            let value = self
                .json(
                    Method::GET,
                    &["images", "models", parts[0], parts[1], "endpoints"],
                    None,
                    false,
                )
                .await?;
            let endpoints = value["endpoints"]
                .as_array()
                .filter(|e| !e.is_empty())
                .ok_or_else(|| {
                    Error::new(
                        6,
                        "PRICING_BOUND_UNVERIFIED",
                        "No image endpoint pricing records",
                    )
                })?;
            let mut bounded = model.clone();
            let mut prices = vec![];
            let mut reference_limit = usize::MAX;
            for endpoint in endpoints {
                let lines = endpoint["pricing"]
                    .as_array()
                    .filter(|l| !l.is_empty())
                    .ok_or_else(|| {
                        Error::new(
                            6,
                            "PRICING_BOUND_UNVERIFIED",
                            "An image endpoint has no billing components",
                        )
                    })?;
                if !lines.iter().any(|l| l["billable"] == "output_image") {
                    return Err(Error::new(
                        6,
                        "PRICING_BOUND_UNVERIFIED",
                        "Image output pricing is missing",
                    ));
                }
                let descriptor = &endpoint["supported_parameters"]["input_references"];
                let count = if descriptor["type"] == "range" {
                    descriptor["max"]
                        .as_u64()
                        .and_then(|n| usize::try_from(n).ok())
                        .unwrap_or(0)
                } else {
                    0
                };
                reference_limit = reference_limit.min(count);
                prices.push(Value::Array(lines.clone()));
            }
            bounded.reference_limit = Some(reference_limit);
            bounded.raw["nimo_image_pricing"] = json!(prices);
            bounded.raw["nimo_pricing_bound"] = json!(
                "maximum across all image endpoints, summing explicit image-unit billing components"
            );
            bounded.quote_image_with_references(reference_limit)?;
            return Ok(bounded);
        }
        if model.kind != ModelKind::Text {
            return Err(Error::new(
                6,
                "PRICING_BOUND_UNVERIFIED",
                "This modality needs verified endpoint billing units before paid use",
            ));
        }
        let parts = model.id.split('/').collect::<Vec<_>>();
        if parts.len() != 2 {
            return Err(Error::new(
                4,
                "MODEL_ID_UNSUPPORTED",
                "Expected owner/model slug",
            ));
        }
        let value = self
            .json(
                Method::GET,
                &["models", parts[0], parts[1], "endpoints"],
                None,
                false,
            )
            .await?;
        let endpoints = value
            .pointer("/data/endpoints")
            .and_then(Value::as_array)
            .filter(|e| !e.is_empty())
            .ok_or_else(|| {
                Error::new(
                    6,
                    "PRICING_BOUND_UNVERIFIED",
                    "No endpoint prices available",
                )
            })?;
        let mut maximum = std::collections::BTreeMap::from([
            ("prompt", "0".to_owned()),
            ("completion", "0".to_owned()),
            ("request", "0".to_owned()),
        ]);
        for endpoint in endpoints {
            for key in ["prompt", "completion", "request"] {
                let price = endpoint["pricing"][key]
                    .as_str()
                    .or_else(|| if key == "request" { Some("0") } else { None })
                    .ok_or_else(|| {
                        Error::new(
                            6,
                            "PRICING_BOUND_UNVERIFIED",
                            "Endpoint token prices are missing",
                        )
                    })?;
                if nimo_core::money::price_times(price, 1_000_000)?
                    > nimo_core::money::price_times(&maximum[key], 1_000_000)?
                {
                    maximum.insert(key, price.into());
                }
            }
            if let Some(price) = endpoint["pricing"]["internal_reasoning"].as_str()
                && nimo_core::money::price_times(price, 1_000_000)?.0 > 0
            {
                return Err(Error::new(
                    6,
                    "PRICING_BOUND_UNVERIFIED",
                    "Separate reasoning billing has no verified cap",
                ));
            }
        }
        let mut bounded = model.clone();
        bounded.raw["pricing"] = json!(maximum);
        bounded.raw["nimo_pricing_bound"] = json!("maximum across all discovered text endpoints");
        Ok(bounded)
    }
    fn endpoint(&self) -> String {
        format!(
            "OpenRouter API at {}",
            self.base.origin().ascii_serialization()
        )
    }
    fn name(&self) -> &str {
        "openrouter"
    }
    fn fixture(&self) -> bool {
        self.mock
    }
    async fn list_models(&self, kind: ModelKind) -> Result<Vec<ModelCaps>> {
        let mut url = match kind {
            ModelKind::Video => self.url(&["videos", "models"]),
            ModelKind::Image => self.url(&["images", "models"]),
            _ => self.url(&["models"]),
        }?;
        if matches!(kind, ModelKind::Speech | ModelKind::Text) {
            url.query_pairs_mut()
                .append_pair("output_modalities", kind.name());
        }
        let value: Value = serde_json::from_slice(
            &bounded(
                self.send(Method::GET, url, None, false).await?,
                16 * 1024 * 1024,
            )
            .await?,
        )
        .map_err(|_| Error::new(5, "PROVIDER_SCHEMA", "Invalid model catalog"))?;
        value["data"]
            .as_array()
            .ok_or_else(|| Error::new(5, "PROVIDER_SCHEMA", "Model catalog has no data array"))?
            .iter()
            .cloned()
            .map(|raw| {
                if kind == ModelKind::Video {
                    crate::video::openrouter_model(raw)
                } else {
                    ModelCaps::from_raw(raw, kind)
                }
            })
            .collect()
    }
    async fn chat(&self, request: &ChatRequest) -> Result<ChatResponse> {
        let response = self
            .json(
                Method::POST,
                &["chat", "completions"],
                Some(serde_json::to_value(request)?),
                true,
            )
            .await?;
        Ok(ChatResponse {
            id: response["id"]
                .as_str()
                .ok_or_else(|| {
                    Error::new(
                        5,
                        "SUBMISSION_UNCERTAIN",
                        "Chat response missing generation ID",
                    )
                })?
                .into(),
            message: response
                .pointer("/choices/0/message")
                .cloned()
                .ok_or_else(|| Error::new(5, "PROVIDER_SCHEMA", "Chat response missing message"))?,
            usage: response["usage"].clone(),
        })
    }
    async fn generate_image(&self, request: &ImageRequest) -> Result<ImageResult> {
        let response = self
            .json(
                Method::POST,
                &["images"],
                Some(serde_json::to_value(request)?),
                true,
            )
            .await?;
        let item = response
            .pointer("/data/0")
            .ok_or_else(|| Error::new(5, "PROVIDER_SCHEMA", "Image response has no output"))?;
        let bytes = base64::engine::general_purpose::STANDARD
            .decode(item["b64_json"].as_str().ok_or_else(|| {
                Error::new(5, "PROVIDER_SCHEMA", "Image response has no base64 bytes")
            })?)
            .map_err(|_| Error::new(5, "PROVIDER_SCHEMA", "Invalid image base64"))?;
        if bytes.is_empty() || bytes.len() > 32 * 1024 * 1024 {
            return Err(Error::new(
                5,
                "INVALID_IMAGE",
                "Image is empty or oversized",
            ));
        }
        let format = image::guess_format(&bytes).map_err(|_| {
            Error::new(
                5,
                "INVALID_IMAGE",
                "Provider output is not a supported raster image",
            )
        })?;
        let dimensions = image::ImageReader::with_format(std::io::Cursor::new(&bytes), format)
            .into_dimensions()
            .map_err(|_| {
                Error::new(
                    5,
                    "INVALID_IMAGE",
                    "Provider output has an invalid image header",
                )
            })?;
        if u64::from(dimensions.0) * u64::from(dimensions.1) > 100_000_000 {
            return Err(Error::new(
                5,
                "INVALID_IMAGE",
                "Provider image dimensions exceed safety limit",
            ));
        }
        Ok(ImageResult {
            bytes,
            media_type: format.to_mime_type().into(),
            usage: response["usage"].clone(),
        })
    }
    async fn synthesize_speech(&self, request: &SpeechRequest) -> Result<AudioResult> {
        let response = self
            .send(
                Method::POST,
                self.url(&["audio", "speech"])?,
                Some(serde_json::to_value(request)?),
                true,
            )
            .await?;
        let content_type = response
            .headers()
            .get("content-type")
            .and_then(|v| v.to_str().ok())
            .unwrap_or("")
            .to_owned();
        let generation_id = response
            .headers()
            .get("x-generation-id")
            .and_then(|v| v.to_str().ok())
            .map(str::to_owned);
        let bytes = bounded(response, 64 * 1024 * 1024).await?;
        if bytes.is_empty() || !content_type.starts_with("audio/") {
            return Err(Error::new(
                5,
                "INVALID_AUDIO",
                "Speech endpoint did not return audio bytes",
            ));
        }
        Ok(AudioResult {
            bytes,
            content_type,
            generation_id,
        })
    }
    async fn submit_video(&self, request: &VideoRequest) -> Result<RemoteJob> {
        if !request.frame_images.is_empty() && !request.input_references.is_empty() {
            return Err(Error::new(
                4,
                "AMBIGUOUS_INPUT_MODE",
                "Choose frame images or identity/style references, not both",
            ));
        }
        // Video quotes cover text and still images only. Keep the wire format
        // within that bound even for callers constructing VideoRequest directly.
        for part in request.frame_images.iter().chain(&request.input_references) {
            if part["type"] != "image_url"
                || !part["image_url"]["url"].as_str().is_some_and(|url| {
                    url.starts_with("data:image/") || url.starts_with("https://")
                })
                || part.get("video_url").is_some()
                || part.get("audio_url").is_some()
            {
                return Err(Error::new(
                    4,
                    "UNSUPPORTED_VIDEO_INPUT",
                    "Only still image references and frames are covered by the video quote",
                ));
            }
        }
        let mut body = serde_json::to_value(request)?;
        if let Some(reference) = &request.performance_reference {
            if request.model != "alibaba/wan-3.0"
                || !request.generate_audio
                || !request.frame_images.is_empty()
                || !(1..=10).contains(&request.input_references.len())
            {
                return Err(Error::new(
                    4,
                    "UNSUPPORTED_VIDEO_INPUT",
                    "A performance review requires Wan 3.0 image references and audio output",
                ));
            }
            body["input_references"]
                .as_array_mut()
                .expect("nonempty reference list")
                .push(reference.part());
        }
        if serde_json::to_vec(&body)?.len() > crate::video::MAX_VIDEO_REQUEST_BYTES {
            return Err(Error::new(
                4,
                "VIDEO_REQUEST_TOO_LARGE",
                "Video request exceeds Nimo's 16 MiB JSON limit; no request was submitted",
            ));
        }
        let value = self
            .json(Method::POST, &["videos"], Some(body), true)
            .await?;
        let result: RemoteJob = serde_json::from_value(value).map_err(|_| {
            Error::new(
                5,
                "SUBMISSION_UNCERTAIN",
                "Video submission response has no usable remote job identity",
            )
        })?;
        if result.id.trim().is_empty() {
            return Err(Error::new(5, "SUBMISSION_UNCERTAIN", "Empty remote job ID"));
        }
        Ok(result)
    }
    async fn poll_video(&self, id: &str) -> Result<RemoteStatus> {
        let value = self.json(Method::GET, &["videos", id], None, false).await?;
        let mut status: RemoteStatus = serde_json::from_value(value)
            .map_err(|_| Error::new(5, "PROVIDER_SCHEMA", "Invalid video status"))?;
        status.error = status
            .error
            .map(|_| "Provider reported a generation failure; private response withheld".into());
        Ok(status)
    }
    async fn download_video(&self, id: &str, target: &Path) -> Result<()> {
        let mut url = self.url(&["videos", id, "content"])?;
        url.query_pairs_mut().append_pair("index", "0");
        let mut response = self.send(Method::GET, url, None, false).await?;
        if response
            .content_length()
            .is_some_and(|n| n > 512 * 1024 * 1024)
        {
            return Err(Error::new(5, "DOWNLOAD_TOO_LARGE", "Video exceeds 512 MiB"));
        }
        let parent = target
            .parent()
            .ok_or_else(|| Error::new(2, "UNSAFE_PATH", "Output needs a parent"))?;
        nimo_core::storage::ensure_capacity(
            parent,
            response.content_length().unwrap_or(512 * 1024 * 1024),
        )?;
        std::fs::create_dir_all(parent)?;
        let mut file = tempfile::NamedTempFile::new_in(parent)?;
        let mut count = 0u64;
        while let Some(chunk) = response.chunk().await.map_err(|_| {
            Error::new(
                5,
                "DOWNLOAD_INTERRUPTED",
                "Download interrupted; resume the existing remote job",
            )
        })? {
            count += chunk.len() as u64;
            if count > 512 * 1024 * 1024 {
                return Err(Error::new(5, "DOWNLOAD_TOO_LARGE", "Video exceeds 512 MiB"));
            }
            file.write_all(&chunk)?;
        }
        if count == 0 {
            return Err(Error::new(5, "EMPTY_DOWNLOAD", "Remote output is empty"));
        }
        file.as_file().sync_all()?;
        file.persist_noclobber(target)
            .map_err(|e| Error::new(5, "OUTPUT_CONFLICT", e.to_string()))?;
        Ok(())
    }
    async fn usage(&self, id: &str) -> Result<Value> {
        let mut url = self.url(&["generation"])?;
        url.query_pairs_mut().append_pair("id", id);
        let bytes = bounded(self.send(Method::GET, url, None, false).await?, 1024 * 1024).await?;
        let value: Value = serde_json::from_slice(&bytes)?;
        Ok(value["data"].clone())
    }
}
