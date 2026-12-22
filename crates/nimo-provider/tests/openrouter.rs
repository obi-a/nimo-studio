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
        performance_reference: None,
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
    for status in [400, 401, 402, 429, 500, 520] {
        let server = MockServer::start().await;
        Mock::given(method("POST"))
            .and(path("/videos"))
            .respond_with(
                ResponseTemplate::new(status)
                    .insert_header("retry-after", "2")
                    .insert_header("x-generation-id", "gen-fixture-error-123")
                    .set_body_json(json!({"error":{"message":"secret-private-payload"}})),
            )
            .expect(1)
            .mount(&server)
            .await;
        let p = OpenRouter::for_test(&server.uri()).unwrap();
        let e = p.submit_video(&video()).await.unwrap_err();
        assert_eq!(e.context["http_status"], status);
        assert!(!e.message.contains("secret-private-payload"));
        assert_eq!(e.context["submission_uncertain"], status >= 500);
        assert_eq!(e.context["reported_generation_id"], "gen-fixture-error-123");
        assert!(
            !serde_json::to_string(&e)
                .unwrap()
                .contains("secret-private-payload")
        );
    }
}
#[tokio::test]
async fn submission_diagnostics_exclude_unsafe_headers_and_raw_network_errors() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/videos"))
        .respond_with(
            ResponseTemplate::new(520)
                .insert_header("x-generation-id", "https://example.invalid/?token=private")
                .set_body_json(
                    json!({"error":{"message":"private prompt","generation_id":"private body"}}),
                ),
        )
        .expect(1)
        .mount(&server)
        .await;
    let provider = OpenRouter::for_test(&server.uri()).unwrap();
    let error = provider.submit_video(&video()).await.unwrap_err();
    assert!(error.context["reported_generation_id"].is_null());
    let diagnostic = serde_json::to_string(&error).unwrap();
    assert!(!diagnostic.contains("private prompt"));
    assert!(!diagnostic.contains("private body"));
    assert!(!diagnostic.contains("token=private"));
    assert!(!diagnostic.contains("example.invalid"));

    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    drop(listener);
    let provider = OpenRouter::for_test(&format!("http://{address}")).unwrap();
    let error = provider.submit_video(&video()).await.unwrap_err();
    assert_eq!(error.code, "SUBMISSION_UNCERTAIN");
    assert_eq!(error.context["submission_uncertain"], true);
    assert_eq!(error.context["transport"]["connect"], true);
    assert!(error.context["transport"]["elapsed_ms"].is_u64());
    assert!(
        !serde_json::to_string(&error)
            .unwrap()
            .contains(&address.to_string())
    );
}
#[tokio::test]
async fn blank_video_job_id_cannot_be_polled_or_retried() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/videos"))
        .respond_with(ResponseTemplate::new(202).set_body_json(
            json!({"id":"  ", "status":"pending","generation_id":"gen-fixture-only"}),
        ))
        .expect(1)
        .mount(&server)
        .await;
    let provider = OpenRouter::for_test(&server.uri()).unwrap();
    let error = provider.submit_video(&video()).await.unwrap_err();
    assert_eq!(error.code, "SUBMISSION_UNCERTAIN");
    assert_eq!(server.received_requests().await.unwrap().len(), 1);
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
        p.generate_image(&nimo_provider::ImageRequest {
            model: "test/image".into(),
            prompt: "Test".into(),
            input_references: vec![],
            n: 1,
            provider: json!({})
        })
        .await
        .unwrap()
        .bytes,
        include_bytes!("../../../templates/demo/reference.png")
    );
}

#[tokio::test]
async fn image_endpoint_bounds_include_inputs_and_cache_for_offline_quotes() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/images/models"))
        .respond_with(
            ResponseTemplate::new(200).set_body_json(json!({"data":[{"id":"test/image"}]})),
        )
        .mount(&server)
        .await;
    Mock::given(method("GET")).and(path("/images/models/test/image/endpoints"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({"id":"test/image","endpoints":[
            {"supported_parameters":{"input_references":{"type":"range","min":0,"max":3}},"pricing":[{"billable":"output_image","unit":"image","cost_usd":0.05}]},
            {"supported_parameters":{"input_references":{"type":"range","min":0,"max":2}},"pricing":[{"billable":"output_image","unit":"image","cost_usd":0.04},{"billable":"input_reference","unit":"image","cost_usd":0.02}]}
        ]}))).expect(1).mount(&server).await;
    let provider = OpenRouter::for_test(&server.uri()).unwrap();
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("film");
    nimo_core::scaffold::create(
        "Image pricing TEST FIXTURE",
        "empty",
        Some(&root),
        false,
        false,
    )
    .unwrap();
    let project = nimo_core::Project::load(&root).unwrap();
    let value = nimo_provider::refresh_model(&provider, &project, ModelKind::Image, "test/image")
        .await
        .unwrap();
    let model: nimo_provider::ModelCaps = serde_json::from_value(value).unwrap();
    assert_eq!(model.reference_limit, Some(2));
    assert_eq!(
        model.quote_image_with_references(2).unwrap().to_string(),
        "0.080000"
    );
    let cached = nimo_provider::catalog(&provider, &project, ModelKind::Image, false)
        .await
        .unwrap();
    assert!(cached["models"][0]["raw"]["nimo_pricing_bound"].is_string());
}

#[tokio::test]
async fn image_billing_schema_drift_and_unknown_units_remain_blockers() {
    for pricing in [
        json!([]),
        json!([{"billable":"output_image","unit":"token","cost_usd":0.001}]),
        json!([{"billable":"output_image","unit":"megapixel","cost_usd":0.01}]),
        json!([{"billable":"output_image","unit":"image","cost_usd":0.01},{"billable":"unknown","unit":"image","cost_usd":0.001}]),
    ] {
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/images/models/test/image/endpoints"))
            .respond_with(
                ResponseTemplate::new(200)
                    .set_body_json(json!({"endpoints":[{"pricing":pricing}]})),
            )
            .mount(&server)
            .await;
        let model =
            nimo_provider::ModelCaps::from_raw(json!({"id":"test/image"}), ModelKind::Image)
                .unwrap();
        assert!(
            OpenRouter::for_test(&server.uri())
                .unwrap()
                .bounded_model(&model)
                .await
                .is_err()
        );
    }
}

#[tokio::test]
async fn current_video_catalog_and_inline_reference_and_frame_requests_use_exact_bytes() {
    use nimo_provider::staging::{AssetStager, LocalStager};
    use wiremock::matchers::body_json;
    let server = MockServer::start().await;
    Mock::given(method("GET")).and(path("/videos/models"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({"data":[{
            "id":"alibaba/wan-3.0","canonical_slug":"alibaba/wan-3.0-20260824",
            "supported_durations":[6],"supported_resolutions":["1080p"],"supported_aspect_ratios":["16:9"],
            "supported_frame_images":["first_frame","last_frame"],
            "pricing_skus":{
                "duration_seconds_480p":"0.05","duration_seconds_720p":"0.1","duration_seconds_1080p":"0.2",
                "input_video_seconds_480p":"0.05","input_video_seconds_720p":"0.1","input_video_seconds_1080p":"0.2"
            }
        }]}))).expect(1).mount(&server).await;
    let provider = OpenRouter::for_test(&server.uri()).unwrap();
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("fixture-film");
    nimo_core::scaffold::create(
        "Inline video TEST FIXTURE",
        "empty",
        Some(&root),
        false,
        false,
    )
    .unwrap();
    let project = nimo_core::Project::load(&root).unwrap();
    Mock::given(method("GET"))
        .and(path("/models/alibaba/wan-3.0/endpoints"))
        .respond_with(ResponseTemplate::new(200).set_body_json(
            json!({"data":{"endpoints":[{"model_id":"alibaba/wan-3.0","tag":"alibaba"}]}}),
        ))
        .expect(1)
        .mount(&server)
        .await;
    let selected =
        nimo_provider::refresh_model(&provider, &project, ModelKind::Video, "alibaba/wan-3.0")
            .await
            .unwrap();
    let model: nimo_provider::ModelCaps = serde_json::from_value(selected.clone()).unwrap();
    assert_eq!(model.reference_limit, Some(10));
    assert!(LocalStager.supports(&model));
    assert_eq!(
        model
            .quote_video_with_inputs(6, "1080p", "16:9", 2)
            .unwrap()
            .to_string(),
        "1.200000"
    );
    let cached = nimo_provider::catalog(&provider, &project, ModelKind::Video, false)
        .await
        .unwrap();
    assert_eq!(cached["models"][0], selected);
    assert_eq!(
        cached["models"][0]["raw"]["nimo_video_endpoint_bound"]["endpoint_tag"],
        "alibaba"
    );
    let bytes = include_bytes!("../../../templates/demo/reference.png");
    let image = dir.path().join("TEST-FIXTURE.png");
    std::fs::write(&image, bytes).unwrap();
    let part = LocalStager
        .stage(&image, &nimo_core::fs::hash_bytes(bytes), "image/png")
        .await
        .unwrap()
        .image_part();
    let encoded = part["image_url"]["url"]
        .as_str()
        .unwrap()
        .strip_prefix("data:image/png;base64,")
        .unwrap();
    assert_eq!(
        base64::engine::general_purpose::STANDARD
            .decode(encoded)
            .unwrap(),
        bytes
    );
    for frame in [false, true] {
        let mut request = video();
        request.model = model.id.clone();
        request.duration = 6;
        request.resolution = "1080p".into();
        if frame {
            let mut first = part.clone();
            first["frame_type"] = json!("first_frame");
            request.frame_images = vec![first];
        } else {
            request.input_references = vec![part.clone(), part.clone()];
        }
        Mock::given(method("POST"))
            .and(path("/videos"))
            .and(header("authorization", "Bearer test-key"))
            .and(body_json(serde_json::to_value(&request).unwrap()))
            .respond_with(
                ResponseTemplate::new(202)
                    .set_body_json(json!({"id":"fixture-job","status":"pending"})),
            )
            .expect(1)
            .mount(&server)
            .await;
        assert_eq!(
            provider.submit_video(&request).await.unwrap().id,
            "fixture-job"
        );
    }
}

#[tokio::test]
async fn unquoted_multimedia_inputs_never_reach_video_submission() {
    let server = MockServer::start().await;
    let provider = OpenRouter::for_test(&server.uri()).unwrap();
    for input in [
        json!({"type":"video_url","video_url":{"url":"https://example.invalid/video"}}),
        json!({"type":"audio_url","audio_url":{"url":"https://example.invalid/audio"}}),
        json!({"type":"image_url","image_url":{"url":"data:video/mp4;base64,AAAA"}}),
        json!({"type":"image_url","image_url":{"url":"https://example.invalid/image"},"video_url":{"url":"https://example.invalid/video"}}),
    ] {
        for frame in [true, false] {
            let mut request = video();
            if frame {
                request.frame_images.push(input.clone());
            } else {
                request.input_references.push(input.clone());
            }
            assert_eq!(
                provider.submit_video(&request).await.unwrap_err().code,
                "UNSUPPORTED_VIDEO_INPUT"
            );
        }
    }
    assert!(server.received_requests().await.unwrap().is_empty());
}

#[tokio::test]
async fn oversized_video_json_is_rejected_before_any_http_submission() {
    let server = MockServer::start().await;
    let provider = OpenRouter::for_test(&server.uri()).unwrap();
    let mut request = video();
    request.input_references = vec![
        json!({"type":"image_url","image_url":{"url":format!("data:image/png;base64,{}", "x".repeat(nimo_provider::video::MAX_VIDEO_REQUEST_BYTES))}}),
    ];
    assert_eq!(
        provider.submit_video(&request).await.unwrap_err().code,
        "VIDEO_REQUEST_TOO_LARGE"
    );
    assert!(server.received_requests().await.unwrap().is_empty());
}

#[tokio::test]
async fn video_minimum_catalog_prices_do_not_certify_ambiguous_endpoint_bounds() {
    for endpoints in [
        json!([]),
        json!([{"model_id":"test/video","tag":"one"},{"model_id":"test/video","tag":"two"}]),
        json!([{"model_id":"other/video","tag":"one"}]),
        json!([{"model_id":"test/video"}]),
    ] {
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/models/test/video/endpoints"))
            .respond_with(
                ResponseTemplate::new(200).set_body_json(json!({"data":{"endpoints":endpoints}})),
            )
            .mount(&server)
            .await;
        let model = nimo_provider::ModelCaps::from_raw(
            json!({"id":"test/video","pricing_skus":{"duration_seconds":"0.01"}}),
            ModelKind::Video,
        )
        .unwrap();
        assert_eq!(
            OpenRouter::for_test(&server.uri())
                .unwrap()
                .bounded_model(&model)
                .await
                .unwrap_err()
                .code,
            "PRICING_BOUND_UNVERIFIED"
        );
        assert!(
            server
                .received_requests()
                .await
                .unwrap()
                .iter()
                .all(|r| r.method == "GET")
        );
    }
}
