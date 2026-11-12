//! Deterministic provider for offline tests; all outputs retain fixture provenance.
use crate::*;
use std::sync::Mutex;
pub struct MockProvider {
    pub models: Vec<ModelCaps>,
    pub video: Vec<u8>,
    pub submissions: Mutex<Vec<VideoRequest>>,
    pub poll_status: String,
}
impl MockProvider {
    pub fn new(video: Vec<u8>) -> Self {
        Self {models:vec![ModelCaps::from_raw(json!({"id":"fixture/video","supported_durations":[2,4,8],"supported_resolutions":["1080p","720p"],"supported_aspect_ratios":["16:9"],"max_input_references":16,"pricing_skus":{"per-video-second":"0.01"}}),ModelKind::Video).expect("static fixture")],video,submissions:Mutex::new(vec![]),poll_status:"completed".into()}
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
        Ok(ChatResponse {
            id: "mock-chat".into(),
            message: json!({"role":"assistant","content":"Offline fixture director response"}),
            usage: json!({"cost":"0.00"}),
        })
    }
    async fn generate_image(&self, _: &Value) -> Result<ImageResult> {
        Err(Error::new(
            5,
            "MOCK_UNCONFIGURED",
            "No image bytes configured",
        ))
    }
    async fn synthesize_speech(&self, _: &SpeechRequest) -> Result<AudioResult> {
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
        Ok(RemoteJob {
            id: format!("mock-video-{}", jobs.len()),
            generation_id: None,
            status: "pending".into(),
        })
    }
    async fn poll_video(&self, id: &str) -> Result<RemoteStatus> {
        Ok(RemoteStatus {
            id: id.into(),
            status: self.poll_status.clone(),
            generation_id: None,
            usage: json!({"cost":"0.01"}),
            error: None,
        })
    }
    async fn download_video(&self, _: &str, target: &Path) -> Result<()> {
        nimo_core::fs::atomic_write(target, &self.video, false)
    }
    async fn usage(&self, _: &str) -> Result<Value> {
        Ok(json!({"cost":"0.01"}))
    }
}
