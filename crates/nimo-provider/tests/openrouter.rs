use base64::Engine;
use nimo_provider::{
    ChatRequest, ModelKind, ModelProvider, SpeechRequest, VideoRequest, openrouter::OpenRouter,
};
use serde_json::json;
use wiremock::{
    Mock, MockServer, ResponseTemplate,
    matchers::{header, method, path},
};
fn video() -> VideoRequest {
    VideoRequest {
        model: "test/video".into(),
        prompt: "Original test scene".into(),
        duration: 2,
        resolution: "720p".into(),
        aspect_ratio: "16:9".into(),
        frame_images: vec![],
        input_references: vec![],
        generate_audio: false,
    }
}
#[tokio::test]
async fn video_lifecycle_discovery_and_raw_audio() {
    let server = MockServer::start().await;
    Mock::given(method("GET")).and(path("/videos/models")).respond_with(ResponseTemplate::new(200).set_body_json(json!({"data":[{"id":"test/video","supported_durations":[2],"supported_resolutions":["720p"],"supported_aspect_ratios":["16:9"],"max_input_references":3,"pricing_skus":{"per-video-second":"0.02"}}]}))).mount(&server).await;
    Mock::given(method("POST"))
        .and(path("/videos"))
        .and(header("authorization", "Bearer test-key"))
        .respond_with(
            ResponseTemplate::new(202).set_body_json(json!({"id":"job-1","status":"pending"})),
        )
        .expect(1)
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/videos/job-1"))
        .respond_with(
            ResponseTemplate::new(200)
                .set_body_json(json!({"id":"job-1","status":"completed","usage":{"cost":"0.04"}})),
        )
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/videos/job-1/content"))
        .respond_with(ResponseTemplate::new(200).set_body_bytes(b"fixture-media-bytes"))
        .mount(&server)
        .await;
    Mock::given(method("POST"))
        .and(path("/audio/speech"))
        .respond_with(
            ResponseTemplate::new(200)
                .insert_header("content-type", "audio/mpeg")
                .insert_header("x-generation-id", "speech-1")
                .set_body_bytes(b"ID3fixture"),
        )
        .mount(&server)
        .await;
    let provider = OpenRouter::for_test(&server.uri()).unwrap();
    let models = provider.list_models(ModelKind::Video).await.unwrap();
    assert_eq!(
        models[0]
            .quote_video(2, "720p", "16:9")
            .unwrap()
            .to_string(),
        "0.040000"
    );
    let job = provider.submit_video(&video()).await.unwrap();
    assert_eq!(job.id, "job-1");
    assert_eq!(
        provider.poll_video(&job.id).await.unwrap().status,
        "completed"
    );
    let dir = tempfile::tempdir().unwrap();
    let target = dir.path().join("video.mp4");
    provider.download_video(&job.id, &target).await.unwrap();
    assert_eq!(std::fs::read(target).unwrap(), b"fixture-media-bytes");
    let audio = provider
        .synthesize_speech(&SpeechRequest {
            model: "test/speech".into(),
            input: "Exact dialogue".into(),
            voice: Some("voice".into()),
            instructions: None,
            response_format: "mp3".into(),
            input_references: vec![],
            provider: json!({}),
        })
        .await
        .unwrap();
    assert_eq!(audio.bytes, b"ID3fixture");
    assert_eq!(audio.generation_id.as_deref(), Some("speech-1"));
}
#[tokio::test]
async fn errors_do_not_retry_chargeable_submissions() {
    for status in [400, 401, 402, 429, 500] {
        let server = MockServer::start().await;
        Mock::given(method("POST"))
            .and(path("/videos"))
            .respond_with(
                ResponseTemplate::new(status)
                    .insert_header("retry-after", "2")
                    .set_body_json(json!({"error":{"message":"secret-private-payload"}})),
            )
            .expect(1)
            .mount(&server)
            .await;
        let p = OpenRouter::for_test(&server.uri()).unwrap();
        let e = p.submit_video(&video()).await.unwrap_err();
        assert_eq!(e.context["http_status"], status);
        assert!(!e.message.contains("secret-private-payload"));
    }
}
#[tokio::test]
async fn malformed_acceptance_and_redirects_fail_closed() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/videos"))
        .respond_with(ResponseTemplate::new(202).set_body_string("not-json"))
        .expect(1)
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/videos/job/content"))
        .respond_with(
            ResponseTemplate::new(302).insert_header("location", "http://169.254.169.254/private"),
        )
        .mount(&server)
        .await;
    let p = OpenRouter::for_test(&server.uri()).unwrap();
    assert_eq!(
        p.submit_video(&video()).await.unwrap_err().code,
        "SUBMISSION_UNCERTAIN"
    );
    let dir = tempfile::tempdir().unwrap();
    assert_eq!(
        p.download_video("job", &dir.path().join("output.mp4"))
            .await
            .unwrap_err()
            .code,
        "UNSAFE_REDIRECT"
    );
    assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 0);
}
#[tokio::test]
async fn chat_tools_and_image_bytes_use_typed_contracts() {
    let server = MockServer::start().await;
    Mock::given(method("POST")).and(path("/chat/completions")).respond_with(ResponseTemplate::new(200).set_body_json(json!({"id":"chat-1","choices":[{"message":{"role":"assistant","content":"Review proposal"}}],"usage":{"cost":"0.01"}}))).mount(&server).await;
    Mock::given(method("POST")).and(path("/images")).respond_with(ResponseTemplate::new(200).set_body_json(json!({"data":[{"b64_json":base64::engine::general_purpose::STANDARD.encode(include_bytes!("../../../templates/demo/reference.png")),"media_type":"image/png"}],"usage":{"cost":"0.02"}}))).mount(&server).await;
    let p = OpenRouter::for_test(&server.uri()).unwrap();
    let response = p
        .chat(&ChatRequest {
            model: "test/text".into(),
            messages: vec![json!({"role":"user","content":"Propose"})],
            tools: vec![],
            max_tokens: 128,
            provider: json!({}),
        })
        .await
        .unwrap();
    assert_eq!(response.message["content"], "Review proposal");
    assert_eq!(
        p.generate_image(&json!({"model":"test/image","prompt":"Test"}))
            .await
            .unwrap()
            .bytes,
        include_bytes!("../../../templates/demo/reference.png")
    );
}
