//! Opt-in, single-shot audio delivery for OpenRouter Wan. No host fallback.
//! https://openrouter.ai/docs/api_reference/videos#reference-urls
//! https://tmp0.cc/ (API, Files and Signed links)
use crate::openrouter::bounded;
use nimo_core::{Error, Result, fs::hash_bytes};
use reqwest::{Client, RequestBuilder, redirect::Policy};
use serde_json::{Value, json};
use std::{fmt, time::Duration};
use url::Url;

const API: &str = "https://tmp0.cc/api";
pub const LIMIT: usize = 15_000_000;
pub const MODE: &str = "approved-performance-tmp0-v1";
pub const DISCLOSURE: &str = "Single approved original-fiction line sent to tmp0.cc with one-hour expiry, eight-download limit and early deletion request. Host and link holders can read it. OpenRouter and Alibaba receive a signed link, prompt and visual references. Native output is for review only. No new voice purchase or take selection.";

#[derive(Clone)]
pub struct Reference(String);

impl fmt::Debug for Reference {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Reference([redacted])")
    }
}

impl Reference {
    pub(crate) fn part(&self) -> Value {
        json!({"type":"audio_url","audio_url":{"url":self.0}})
    }
}

pub struct Lease {
    client: Client,
    id: String,
    token: String,
}

fn failure(detail: &str) -> Error {
    Error::new(5, "AUDIO_DELIVERY_FAILED", detail)
}

async fn json_response(request: RequestBuilder) -> Result<Value> {
    let response = request
        .send()
        .await
        .map_err(|_| failure("Audio host connection failed"))?;
    if !response.status().is_success() {
        return Err(failure(&format!(
            "Audio host returned HTTP {}",
            response.status().as_u16()
        )));
    }
    serde_json::from_slice(&bounded(response, 65536).await?)
        .map_err(|_| failure("Malformed audio host reply"))
}

fn identifier(value: &Value, length: usize) -> Result<String> {
    value
        .as_str()
        .filter(|x| x.len() == length && x.bytes().all(|b| b.is_ascii_alphanumeric()))
        .map(String::from)
        .ok_or_else(|| failure("Unexpected temporary file identifier"))
}

fn signed_url(reply: &Value, id: &str) -> Result<String> {
    let raw = reply["signedUrl"].as_str().unwrap_or_default();
    let url = Url::parse(raw).map_err(|_| failure("Missing signed download URL"))?;
    if raw.len() > 1500
        || url.origin().ascii_serialization() != "https://tmp0.cc"
        || !url.username().is_empty()
        || url.password().is_some()
        || url.fragment().is_some()
        || url.path() != format!("/api/v1/signed/download/{id}")
        || !url.query_pairs().any(|(k, v)| k == "sig" && !v.is_empty())
        || reply["fileId"] != id
        || reply["expiresIn"]
            .as_u64()
            .is_none_or(|s| s == 0 || s > 1800)
    {
        return Err(failure("Unexpected download host, scope or lifetime"));
    }
    Ok(raw.into())
}

fn check_bytes(bytes: &[u8], expected: &str) -> Result<()> {
    if bytes.is_empty() || bytes.len() > LIMIT || hash_bytes(bytes) != expected {
        return Err(failure(
            "Recording differs from the approved bytes or exceeds 15 MB",
        ));
    }
    Ok(())
}

// tmp0 can disable scanning service-wide. Never interpret an arbitrary SKIPPED,
// error, or unknown scan result as clean. Require the full v2 metadata for the
// exact locally decoded recording, then verify the signed download separately.
fn verify_metadata(info: &Value, id: &str, expected: &str, size: usize) -> Result<bool> {
    if info["fileId"] != id
        || info["fileHash"] != expected
        || info["fileSize"] != size
        || info["maxDownloads"] != 8
        || info["downloadCount"] != 0
        || info["clientEncrypted"] != false
        || info["contentType"] != "audio/mpeg"
        || info["detectedMimeType"] != "audio/mpeg"
        || info["mimeTypeMismatch"] != false
        || info["executable"] != false
        || info["isolated"] != false
        || info["riskLevel"] != "low"
    {
        return Err(failure(
            "Temporary file failed MP3, identity, risk or download limit checks",
        ));
    }
    match info["scanStatus"].as_str() {
        Some("CLEAN") => Ok(true),
        Some("SKIPPED") if info["scanResult"] == "Scanning disabled" => Ok(false),
        _ => Err(failure("Audio host scan failed or did not finish")),
    }
}

impl Lease {
    /// Keep both capabilities in memory only. This client never receives a provider key.
    pub async fn upload(bytes: &[u8], expected: &str) -> Result<(Self, Reference, bool)> {
        check_bytes(bytes, expected)?;
        let client = Client::builder()
            .redirect(Policy::none())
            .timeout(Duration::from_secs(35))
            .build()
            .map_err(|_| failure("Cannot initialize audio delivery"))?;
        // The filename is deliberately generic. Do not transmit local paths or asset IDs.
        let boundary = format!("nimo-{}", &expected[..32]);
        let mut body = Vec::new();
        for (key, value) in [("expires", "1h"), ("maxDownloads", "8")] {
            body.extend_from_slice(format!("--{boundary}\r\nContent-Disposition: form-data; name=\"{key}\"\r\n\r\n{value}\r\n").as_bytes());
        }
        body.extend_from_slice(format!("--{boundary}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"dialogue.mp3\"\r\nContent-Type: audio/mpeg\r\n\r\n").as_bytes());
        body.extend_from_slice(bytes);
        body.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());
        let reply = json_response(
            client
                .post(format!("{API}/v2/upload"))
                .header(
                    "Content-Type",
                    format!("multipart/form-data; boundary={boundary}"),
                )
                .body(body),
        )
        .await?;
        let lease = Self {
            client,
            id: identifier(&reply["fileId"], 12)?,
            token: identifier(&reply["deleteToken"], 32)?,
        };
        match lease.verify(&reply, expected, bytes.len()).await {
            Ok((reference, scanned)) => Ok((lease, reference, scanned)),
            Err(e) => {
                if lease.delete().await.is_err() {
                    return Err(failure(
                        "Could not verify delivery or confirm early deletion. Check temporary hosting before retrying",
                    ));
                }
                Err(e)
            }
        }
    }

    async fn verify(
        &self,
        upload: &Value,
        expected: &str,
        size: usize,
    ) -> Result<(Reference, bool)> {
        if upload["success"] != true
            || upload["sha256"] != expected
            || upload["fileInfo"]["expires"] != "1h"
            || upload["fileInfo"]["maxDownloads"] != 8
        {
            return Err(failure(
                "Upload digest, expiry or download limit did not match",
            ));
        }
        let metadata = || json_response(self.client.get(format!("{API}/v2/files/{}", self.id)));
        let mut info = metadata().await?;
        for _ in 0..11 {
            if info["scanStatus"] != "PENDING" {
                break;
            }
            tokio::time::sleep(Duration::from_secs(2)).await;
            info = metadata().await?;
        }
        let scanned = verify_metadata(&info, &self.id, expected, size)?;
        let reply = json_response(
            self.client
                .post(format!("{API}/v1/signed/generate"))
                .json(&json!({"fileId":self.id,"ttl":1800,"oneTimeUse":false,"ipBinding":false})),
        )
        .await?;
        let url = signed_url(&reply, &self.id)?;
        let response = self
            .client
            .get(&url)
            .send()
            .await
            .map_err(|_| failure("Could not retrieve staged audio"))?;
        if !response.status().is_success() {
            return Err(failure("Signed download failed"));
        }
        check_bytes(&bounded(response, LIMIT).await?, expected)?;
        Ok((Reference(url), scanned))
    }

    pub async fn delete(self) -> Result<()> {
        let reply = json_response(
            self.client
                .delete(format!("{API}/file/{}", self.id))
                .query(&[("token", self.token)]),
        )
        .await?;
        if reply["success"] != true {
            return Err(failure("Audio host did not confirm deletion"));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn require_exact_low_risk_mp3_when_host_scanning_is_disabled() {
        let mut info = json!({
            "fileId":"fixture", "fileHash":"approved", "fileSize":42,
            "clientEncrypted":false, "maxDownloads":8, "downloadCount":0,
            "contentType":"audio/mpeg", "detectedMimeType":"audio/mpeg",
            "mimeTypeMismatch":false, "executable":false, "isolated":false,
            "riskLevel":"low", "scanStatus":"SKIPPED", "scanResult":"Scanning disabled"
        });
        let verify = |value: &Value| verify_metadata(value, "fixture", "approved", 42);
        assert!(!verify(&info).unwrap());
        for (key, value) in [
            ("scanResult", json!("unknown")),
            ("scanStatus", json!("INFECTED")),
            ("scanStatus", json!("PENDING")),
            ("scanStatus", json!("ERROR")),
            ("fileHash", json!("changed")),
            ("fileSize", json!(100)),
            ("fileId", json!("another")),
            ("executable", json!(true)),
            ("isolated", json!(true)),
            ("mimeTypeMismatch", json!(true)),
            ("detectedMimeType", json!("text/html")),
            ("riskLevel", Value::Null),
            ("maxDownloads", json!(0)),
            ("downloadCount", json!(1)),
            ("clientEncrypted", json!(true)),
        ] {
            let mut changed = info.clone();
            changed[key] = value;
            assert!(verify(&changed).is_err(), "{key}");
        }
        info["scanStatus"] = json!("CLEAN");
        assert!(verify(&info).unwrap());
        info["isolated"] = json!(true);
        assert!(verify(&info).is_err());
    }

    #[tokio::test]
    async fn signed_reference_is_sent_once_and_never_serialized_in_a_plan() {
        use crate::{ModelProvider, VideoRequest, openrouter::OpenRouter};
        use wiremock::{
            Mock, MockServer, ResponseTemplate,
            matchers::{method, path},
        };
        let server = MockServer::start().await;
        Mock::given(method("POST"))
            .and(path("/videos"))
            .respond_with(
                ResponseTemplate::new(202)
                    .set_body_json(json!({"id":"fixture","status":"pending"})),
            )
            .expect(1)
            .mount(&server)
            .await;
        let provider = OpenRouter::for_test(&server.uri()).unwrap();
        let mut request = VideoRequest {
            model: "alibaba/wan-3.0".into(),
            prompt: "TEST FIXTURE".into(),
            duration: 9,
            resolution: "1080p".into(),
            aspect_ratio: "16:9".into(),
            frame_images: vec![],
            input_references: vec![
                json!({"type":"image_url","image_url":{"url":"data:image/jpeg;base64,AAAA"}}),
            ],
            generate_audio: false,
            performance_reference: Some(Reference(
                "https://example.invalid/fixture?sig=hidden".into(),
            )),
        };
        assert!(!serde_json::to_string(&request).unwrap().contains("hidden"));
        assert!(!format!("{request:?}").contains("hidden"));
        assert!(provider.submit_video(&request).await.is_err());
        request.generate_audio = true;
        provider.submit_video(&request).await.unwrap();
        let wire: Value = server.received_requests().await.unwrap()[0]
            .body_json()
            .unwrap();
        assert_eq!(wire["input_references"].as_array().unwrap().len(), 2);
        assert_eq!(
            wire["input_references"][1]["audio_url"]["url"],
            "https://example.invalid/fixture?sig=hidden"
        );
        assert_eq!(wire["generate_audio"], true);
    }
    #[test]
    fn only_exact_signed_download_for_the_verified_file() {
        let id = "abcdefghijkl";
        let mut reply = json!({"fileId":id,"expiresIn":1800,"signedUrl":"https://tmp0.cc/api/v1/signed/download/abcdefghijkl?sig=private-fixture"});
        let reference = Reference(signed_url(&reply, id).unwrap());
        assert_eq!(reference.part()["type"], "audio_url");
        assert!(!format!("{reference:?}").contains("private-fixture"));
        for url in [
            "http://tmp0.cc/api/v1/signed/download/abcdefghijkl?sig=x",
            "https://tmp0.cc.example.org/api/v1/signed/download/abcdefghijkl?sig=x",
            "https://tmp0.cc/api/v1/signed/download/xxxxxxxxxxxx?sig=x",
            "file:///fixture",
        ] {
            reply["signedUrl"] = json!(url);
            assert!(signed_url(&reply, id).is_err());
        }
    }
    #[test]
    fn changed_audio_is_rejected_before_transfer() {
        let fixture = b"TEST FIXTURE";
        let hash = hash_bytes(fixture);
        check_bytes(fixture, &hash).unwrap();
        assert!(check_bytes(b"changed", &hash).is_err());
    }
}
