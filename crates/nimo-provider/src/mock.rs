//! Deterministic provider for offline tests; all outputs retain fixture provenance.
use crate::*;
use std::sync::{
    Mutex,
    atomic::{AtomicUsize, Ordering},
};
pub struct MockProvider {
    pub image_bytes: Option<Vec<u8>>,
    pub image_submissions: Mutex<Vec<ImageRequest>>,
    pub chat_responses: Mutex<std::collections::VecDeque<ChatResponse>>,
    pub video_responses: Mutex<std::collections::VecDeque<Vec<u8>>>,
    pub video_polls: AtomicUsize,
    pub audio_bytes: Option<Vec<u8>>,
    pub models: Vec<ModelCaps>,
    pub video: Vec<u8>,
    pub submissions: Mutex<Vec<VideoRequest>>,
    pub video_submission_error: Option<Error>,
    /// Per-call faults indexed by the one-based submission number.
    pub video_submission_errors: std::collections::BTreeMap<usize, Error>,
    pub poll_status: String,
}
impl MockProvider {
    pub fn new(video: Vec<u8>) -> Self {
        Self {image_bytes:None,image_submissions:Mutex::new(vec![]),chat_responses:Mutex::new(Default::default()),video_responses:Mutex::new(Default::default()),video_polls:AtomicUsize::new(0),audio_bytes:None,models:vec![ModelCaps::from_raw(json!({"id":"fixture/video","supported_durations":[2,4,8],"supported_resolutions":["1080p","720p"],"supported_aspect_ratios":["16:9"],"max_input_references":16,"pricing_skus":{"per-video-second":"0.01"}}),ModelKind::Video).expect("static fixture")],video,submissions:Mutex::new(vec![]),video_submission_error:None,video_submission_errors:Default::default(),poll_status:"completed".into()}
    }
}
#[async_trait]
impl ModelProvider for MockProvider {
    fn name(&self) -> &str {
        "mock"
    }
    fn fixture(&self) -> bool {
        true
    }
    async fn list_models(&self, kind: ModelKind) -> Result<Vec<ModelCaps>> {
        Ok(self
            .models
            .iter()
            .filter(|m| m.kind == kind)
            .cloned()
            .collect())
    }
    async fn chat(&self, _: &ChatRequest) -> Result<ChatResponse> {
        if let Some(response) = self
            .chat_responses
            .lock()
            .map_err(|_| Error::new(10, "MOCK_LOCK", "Mock chat lock poisoned"))?
            .pop_front()
        {
            return Ok(response);
        }
        Ok(ChatResponse {
            id: "mock-chat".into(),
            message: json!({"role":"assistant","content":"Offline fixture director response"}),
            usage: json!({"cost":"0.00"}),
        })
    }
    async fn generate_image(&self, request: &ImageRequest) -> Result<ImageResult> {
        self.image_submissions
            .lock()
            .map_err(|_| Error::new(10, "MOCK_LOCK", "Mock image lock poisoned"))?
            .push(request.clone());
        self.image_bytes
            .as_ref()
            .map(|bytes| ImageResult {
                bytes: bytes.clone(),
                media_type: "image/png".into(),
                usage: json!({"cost":"0.001"}),
            })
            .ok_or_else(|| Error::new(5, "MOCK_UNCONFIGURED", "No image bytes configured"))
    }
    async fn synthesize_speech(&self, _: &SpeechRequest) -> Result<AudioResult> {
        if let Some(bytes) = &self.audio_bytes {
            return Ok(AudioResult {
                bytes: bytes.clone(),
                content_type: "audio/mpeg".into(),
                generation_id: Some("mock-speech".into()),
            });
        }
        Err(Error::new(
            5,
            "MOCK_UNCONFIGURED",
            "No audio bytes configured",
        ))
    }
    async fn submit_video(&self, request: &VideoRequest) -> Result<RemoteJob> {
        let mut jobs = self
            .submissions
            .lock()
            .map_err(|_| Error::new(10, "MOCK_LOCK", "Mock lock poisoned"))?;
        jobs.push(request.clone());
        if let Some(error) = self
            .video_submission_errors
            .get(&jobs.len())
            .or(self.video_submission_error.as_ref())
        {
            return Err(error.clone());
        }
        Ok(RemoteJob {
            id: format!("mock-video-{}", jobs.len()),
            generation_id: None,
            status: "pending".into(),
        })
    }
    async fn poll_video(&self, id: &str) -> Result<RemoteStatus> {
        self.video_polls.fetch_add(1, Ordering::SeqCst);
        Ok(RemoteStatus {
            id: id.into(),
            status: self.poll_status.clone(),
            generation_id: None,
            usage: json!({"cost":"0.01"}),
            error: None,
        })
    }
    async fn download_video(&self, _: &str, target: &Path) -> Result<()> {
        let response = self
            .video_responses
            .lock()
            .map_err(|_| Error::new(10, "MOCK_LOCK", "Mock video lock poisoned"))?
            .pop_front();
        nimo_core::fs::atomic_write(target, response.as_deref().unwrap_or(&self.video), false)
    }
    async fn usage(&self, _: &str) -> Result<Value> {
        Ok(json!({"cost":"0.01"}))
    }
}
