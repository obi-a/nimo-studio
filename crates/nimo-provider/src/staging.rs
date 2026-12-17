//! Provider input delivery is independent of local media storage.
use crate::*;
use hmac::{Hmac, Mac};
use sha2::Sha256;
use std::{
    collections::BTreeMap,
    io::Read,
    path::{Path, PathBuf},
    sync::Mutex,
    time::Duration,
};
use url::Url;
pub enum DeliveredAsset {
    Inline { mime: String, bytes: Vec<u8> },
    HttpsUrl(String),
}
pub struct StagingInput {
    pub path: PathBuf,
    pub sha256: String,
    pub mime: String,
}
impl DeliveredAsset {
    pub fn image_part(self) -> Value {
        use base64::Engine;
        let url = match self {
            Self::Inline { mime, bytes } => format!(
                "data:{mime};base64,{}",
                base64::engine::general_purpose::STANDARD.encode(bytes)
            ),
            Self::HttpsUrl(url) => url,
        };
        json!({"type":"image_url","image_url":{"url":url}})
    }
}
#[async_trait]
pub trait AssetStager: Send + Sync {
    fn available(&self) -> bool {
        true
    }
    fn supports(&self, _model: &ModelCaps) -> bool {
        self.available()
    }
    fn description(&self) -> String;
    /// Read-only checks before any purchase or upload. No inline bytes enter the quote.
    fn preflight(
        &self,
        model: &ModelCaps,
        inputs: &[StagingInput],
        _request_bytes: usize,
    ) -> Result<()> {
        if let Some(limit) = model.raw["nimo_video_reference_contract"]["max_image_bytes"].as_u64()
        {
            for input in inputs {
                let bytes = approved_image(&input.path, &input.sha256, &input.mime, limit)?;
                validate_model_image(model, &bytes, &input.mime)?;
            }
        }
        Ok(())
    }
    async fn stage(&self, path: &Path, sha256: &str, mime: &str) -> Result<DeliveredAsset>;
}
/// Inline data URLs, only for the image API or a declared video delivery contract.
pub struct LocalStager;
#[async_trait]
impl AssetStager for LocalStager {
    fn supports(&self, model: &ModelCaps) -> bool {
        model.kind == ModelKind::Image || model.supports_inline_video_images()
    }
    fn description(&self) -> String {
        "local files; approved images sent inline as data URLs to supported image/video APIs (4 MiB per image; 16 MiB video JSON)".into()
    }
    fn preflight(
        &self,
        model: &ModelCaps,
        inputs: &[StagingInput],
        mut request_bytes: usize,
    ) -> Result<()> {
        for input in inputs {
            let bytes = approved_image(
                &input.path,
                &input.sha256,
                &input.mime,
                crate::video::MAX_INLINE_IMAGE_BYTES as u64,
            )?;
            validate_model_image(model, &bytes, &input.mime)?;
            // Base64 plus a conservative allowance for the MIME prefix, JSON keys, and frame type.
            request_bytes = request_bytes
                .saturating_add(bytes.len().div_ceil(3).saturating_mul(4))
                .saturating_add(256);
        }
        if request_bytes > crate::video::MAX_VIDEO_REQUEST_BYTES {
            return Err(Error::new(
                4,
                "VIDEO_REQUEST_TOO_LARGE",
                "Inline images and prompt exceed Nimo's 16 MiB video JSON limit",
            ));
        }
        Ok(())
    }
    async fn stage(&self, path: &Path, digest: &str, mime: &str) -> Result<DeliveredAsset> {
        let bytes = approved_image(
            path,
            digest,
            mime,
            crate::video::MAX_INLINE_IMAGE_BYTES as u64,
        )?;
        Ok(DeliveredAsset::Inline {
            mime: mime.into(),
            bytes,
        })
    }
}

fn approved_image(path: &Path, digest: &str, mime: &str, maximum: u64) -> Result<Vec<u8>> {
    if std::fs::metadata(path)?.len() > maximum {
        return Err(Error::new(
            4,
            "INLINE_INPUT_TOO_LARGE",
            "Approved image exceeds the selected delivery or model size limit",
        ));
    }
    let mut bytes = vec![];
    std::fs::File::open(path)?
        .take(maximum + 1)
        .read_to_end(&mut bytes)?;
    if bytes.len() as u64 > maximum || nimo_core::fs::hash_bytes(&bytes) != digest {
        return Err(Error::new(
            4,
            "REFERENCE_HASH_CHANGED",
            "Local image bytes changed or exceed delivery limits",
        ));
    }
    let format = image::guess_format(&bytes).map_err(|_| {
        Error::new(
            4,
            "INVALID_IMAGE",
            "Expected local PNG, JPEG, or WebP bytes",
        )
    })?;
    if !matches!(
        format,
        image::ImageFormat::Png | image::ImageFormat::Jpeg | image::ImageFormat::WebP
    ) || format.to_mime_type() != mime
    {
        return Err(Error::new(
            4,
            "INVALID_IMAGE",
            "Local image MIME does not match its bytes",
        ));
    }
    Ok(bytes)
}

fn validate_model_image(model: &ModelCaps, bytes: &[u8], mime: &str) -> Result<()> {
    if model.raw["nimo_video_reference_contract"].is_null() {
        return Ok(());
    }
    let mut reader = image::ImageReader::new(std::io::Cursor::new(bytes))
        .with_guessed_format()
        .map_err(|_| Error::new(4, "INVALID_IMAGE", "Cannot read approved image"))?;
    let mut limits = image::Limits::default();
    limits.max_alloc = Some(64 * 1024 * 1024);
    reader.limits(limits);
    let image = reader.decode().map_err(|_| {
        Error::new(
            4,
            "INVALID_IMAGE",
            "Approved video input cannot be decoded within Nimo's 64 MiB image allocation limit",
        )
    })?;
    let opaque =
        !image.color().has_alpha() || image.to_rgba8().pixels().all(|pixel| pixel.0[3] == 255);
    model.validate_video_image(image.width(), image.height(), mime, opaque)
}
pub struct MockStager;
#[async_trait]
impl AssetStager for MockStager {
    fn description(&self) -> String {
        "mock staging; no uploads".into()
    }
    async fn stage(&self, _: &Path, hash: &str, _: &str) -> Result<DeliveredAsset> {
        Ok(DeliveredAsset::HttpsUrl(format!(
            "https://fixtures.invalid/{hash}"
        )))
    }
}
#[derive(Default)]
pub struct UnavailableStager;
#[async_trait]
impl AssetStager for UnavailableStager {
    fn available(&self) -> bool {
        false
    }
    fn description(&self) -> String {
        "not configured".into()
    }
    async fn stage(&self, _: &Path, _: &str, _: &str) -> Result<DeliveredAsset> {
        Err(Error::new(
            4,
            "ASSET_STAGING_UNAVAILABLE",
            "No verified delivery route for these local inputs; choose a compatible provider transport or explicitly configure S3",
        ))
    }
}

pub struct S3Stager {
    endpoint: Url,
    bucket: String,
    region: String,
    access: String,
    secret: String,
    token: Option<String>,
    client: reqwest::Client,
    uploaded: Mutex<BTreeMap<String, String>>,
}
fn encode(text: &str) -> String {
    text.bytes()
        .map(|b| {
            if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) {
                (b as char).to_string()
            } else {
                format!("%{b:02X}")
            }
        })
        .collect()
}
fn hmac(key: &[u8], message: &str) -> Vec<u8> {
    let mut mac = Hmac::<Sha256>::new_from_slice(key).expect("HMAC accepts any key length");
    mac.update(message.as_bytes());
    mac.finalize().into_bytes().to_vec()
}
impl S3Stager {
    pub fn from_config(config: &Value) -> Result<Option<Self>> {
        let setting = |name: &str| {
            config
                .get(name)
                .and_then(|v| v.get("value"))
                .and_then(Value::as_str)
                .map(str::to_owned)
        };
        let bucket = std::env::var("NIMO_S3_BUCKET")
            .ok()
            .or_else(|| setting("staging.bucket"));
        let Some(bucket) = bucket else {
            return Ok(None);
        };
        if bucket.is_empty()
            || bucket.len() > 63
            || !bucket
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b".-".contains(&b))
            || bucket.contains("..")
        {
            return Err(Error::new(2, "INVALID_STAGING", "Invalid S3 bucket name"));
        }
        let region = std::env::var("NIMO_S3_REGION")
            .ok()
            .or_else(|| setting("staging.region"))
            .unwrap_or("us-east-1".into());
        let endpoint = std::env::var("NIMO_S3_ENDPOINT")
            .ok()
            .or_else(|| setting("staging.endpoint"))
            .unwrap_or_else(|| format!("https://s3.{region}.amazonaws.com"));
        let endpoint = Url::parse(&endpoint)
            .map_err(|_| Error::new(2, "INVALID_STAGING", "Invalid S3 endpoint"))?;
        if endpoint.scheme() != "https"
            || endpoint.host_str().is_none()
            || !endpoint.username().is_empty()
            || endpoint.password().is_some()
            || endpoint.query().is_some()
            || endpoint.fragment().is_some()
            || endpoint.path() != "/"
        {
            return Err(Error::new(
                2,
                "INVALID_STAGING",
                "S3 endpoint must be an HTTPS origin without credentials or path",
            ));
        }
        let access = std::env::var("NIMO_S3_ACCESS_KEY_ID").map_err(|_| {
            Error::new(
                4,
                "ASSET_STAGING_UNAVAILABLE",
                "Set NIMO_S3_ACCESS_KEY_ID in the environment",
            )
        })?;
        let secret = std::env::var("NIMO_S3_SECRET_ACCESS_KEY").map_err(|_| {
            Error::new(
                4,
                "ASSET_STAGING_UNAVAILABLE",
                "Set NIMO_S3_SECRET_ACCESS_KEY in the environment",
            )
        })?;
        Ok(Some(Self {
            endpoint,
            bucket,
            region,
            access,
            secret,
            token: std::env::var("NIMO_S3_SESSION_TOKEN").ok(),
            client: reqwest::Client::builder()
                .redirect(reqwest::redirect::Policy::none())
                .timeout(Duration::from_secs(60))
                .build()
                .map_err(|_| Error::new(5, "HTTP_CLIENT", "Cannot create staging client"))?,
            uploaded: Mutex::new(Default::default()),
        }))
    }
    fn key(&self, date: &str) -> Vec<u8> {
        let key = hmac(format!("AWS4{}", self.secret).as_bytes(), date);
        let key = hmac(&key, &self.region);
        let key = hmac(&key, "s3");
        hmac(&key, "aws4_request")
    }
    fn object(&self, hash: &str) -> Result<Url> {
        if hash.len() != 64 || !hash.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err(Error::new(2, "INVALID_HASH", "Expected SHA-256"));
        }
        let mut url = self.endpoint.clone();
        url.set_path(&format!("/{}/nimo/{hash}", self.bucket));
        Ok(url)
    }
    fn host(&self) -> Result<String> {
        self.endpoint
            .host_str()
            .map(|host| {
                if let Some(port) = self.endpoint.port() {
                    format!("{host}:{port}")
                } else {
                    host.into()
                }
            })
            .ok_or_else(|| Error::new(2, "INVALID_STAGING", "No staging host"))
    }
    fn presign(&self, mut url: Url) -> Result<String> {
        let now = chrono::Utc::now();
        let date = now.format("%Y%m%d").to_string();
        let timestamp = now.format("%Y%m%dT%H%M%SZ").to_string();
        let scope = format!("{date}/{}/s3/aws4_request", self.region);
        let mut query = BTreeMap::from([
            ("X-Amz-Algorithm", "AWS4-HMAC-SHA256".into()),
            ("X-Amz-Credential", format!("{}/{scope}", self.access)),
            ("X-Amz-Date", timestamp.clone()),
            ("X-Amz-Expires", "3600".into()),
            ("X-Amz-SignedHeaders", "host".into()),
        ]);
        if let Some(token) = &self.token {
            query.insert("X-Amz-Security-Token", token.clone());
        }
        let query = query
            .into_iter()
            .map(|(k, v)| format!("{}={}", encode(k), encode(&v)))
            .collect::<Vec<_>>()
            .join("&");
        let canonical = format!(
            "GET\n{}\n{query}\nhost:{}\n\nhost\nUNSIGNED-PAYLOAD",
            url.path(),
            self.host()?
        );
        let signature = hex::encode(hmac(
            &self.key(&date),
            &format!(
                "AWS4-HMAC-SHA256\n{timestamp}\n{scope}\n{}",
                nimo_core::fs::hash_bytes(canonical.as_bytes())
            ),
        ));
        url.set_query(Some(&format!("{query}&X-Amz-Signature={signature}")));
        Ok(url.to_string())
    }
}
#[async_trait]
impl AssetStager for S3Stager {
    fn description(&self) -> String {
        format!(
            "private S3 staging at {} bucket {} region {} (one-hour signed retrieval URL)",
            self.endpoint.origin().ascii_serialization(),
            self.bucket,
            self.region
        )
    }
    async fn stage(&self, path: &Path, hash: &str, mime: &str) -> Result<DeliveredAsset> {
        let url = self.object(hash)?;
        if self
            .uploaded
            .lock()
            .map_err(|_| Error::new(10, "LOCK_POISONED", "Staging cache unavailable"))?
            .contains_key(hash)
        {
            return self.presign(url).map(DeliveredAsset::HttpsUrl);
        }
        let bytes = std::fs::read(path)?;
        if bytes.len() > 32 * 1024 * 1024 || nimo_core::fs::hash_bytes(&bytes) != hash {
            return Err(Error::new(
                4,
                "REFERENCE_HASH_CHANGED",
                "Staging asset is oversized or its hash changed",
            ));
        }
        let now = chrono::Utc::now();
        let date = now.format("%Y%m%d").to_string();
        let timestamp = now.format("%Y%m%dT%H%M%SZ").to_string();
        let scope = format!("{date}/{}/s3/aws4_request", self.region);
        let mut headers = BTreeMap::from([
            ("host", self.host()?),
            ("x-amz-content-sha256", hash.into()),
            ("x-amz-date", timestamp.clone()),
        ]);
        if let Some(token) = &self.token {
            headers.insert("x-amz-security-token", token.clone());
        }
        let canonical_headers = headers
            .iter()
            .map(|(k, v)| format!("{k}:{v}\n"))
            .collect::<String>();
        let signed_headers = headers.keys().copied().collect::<Vec<_>>().join(";");
        let canonical = format!(
            "PUT\n{}\n\n{canonical_headers}\n{signed_headers}\n{hash}",
            url.path()
        );
        let signature = hex::encode(hmac(
            &self.key(&date),
            &format!(
                "AWS4-HMAC-SHA256\n{timestamp}\n{scope}\n{}",
                nimo_core::fs::hash_bytes(canonical.as_bytes())
            ),
        ));
        let authorization = format!(
            "AWS4-HMAC-SHA256 Credential={}/{scope}, SignedHeaders={signed_headers}, Signature={signature}",
            self.access
        );
        let mut request = self
            .client
            .put(url.clone())
            .body(bytes)
            .header("authorization", authorization)
            .header("content-type", mime);
        for (key, value) in headers {
            request = request.header(key, value);
        }
        let response = request.send().await.map_err(|_| {
            Error::new(
                5,
                "STAGING_FAILED",
                "Private upload failed; no generation was submitted",
            )
        })?;
        if !response.status().is_success() {
            return Err(Error::new(
                4,
                "ASSET_STAGING_UNAVAILABLE",
                format!(
                    "Staging upload returned HTTP {}",
                    response.status().as_u16()
                ),
            ));
        }
        self.uploaded
            .lock()
            .map_err(|_| Error::new(10, "LOCK_POISONED", "Staging cache unavailable"))?
            .insert(hash.into(), url.to_string());
        self.presign(url).map(DeliveredAsset::HttpsUrl)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[tokio::test]
    async fn local_images_need_no_cloud_storage_and_reject_changed_or_mislabeled_bytes() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("fixture.png");
        let bytes = include_bytes!("../../../templates/demo/reference.png");
        std::fs::write(&path, bytes).unwrap();
        let digest = nimo_core::fs::hash_bytes(bytes);
        let delivered = LocalStager
            .stage(&path, &digest, "image/png")
            .await
            .unwrap()
            .image_part();
        let url = delivered["image_url"]["url"].as_str().unwrap();
        assert!(url.starts_with("data:image/png;base64,"));
        assert!(
            LocalStager
                .stage(&path, &digest, "image/jpeg")
                .await
                .is_err()
        );
        std::fs::write(&path, b"changed").unwrap();
        assert!(
            LocalStager
                .stage(&path, &digest, "image/png")
                .await
                .is_err()
        );
        let video = ModelCaps::from_raw(json!({"id":"fixture/video"}), ModelKind::Video).unwrap();
        assert!(
            !LocalStager.supports(&video),
            "Video inline delivery is not inferred from image API support"
        );
    }
    #[tokio::test]
    async fn inline_video_preflight_bounds_files_and_combined_payload_without_uploading() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("TEST-FIXTURE.png");
        let bytes = include_bytes!("../../../templates/demo/reference.png");
        std::fs::write(&path, bytes).unwrap();
        let input = StagingInput {
            path: path.clone(),
            sha256: nimo_core::fs::hash_bytes(bytes),
            mime: "image/png".into(),
        };
        let model =
            crate::video::openrouter_model(json!({"id":"fixture/video","max_input_references":2}))
                .unwrap();
        assert!(LocalStager.supports(&model));
        LocalStager
            .preflight(&model, std::slice::from_ref(&input), 1024)
            .unwrap();
        assert_eq!(
            LocalStager
                .preflight(
                    &model,
                    std::slice::from_ref(&input),
                    crate::video::MAX_VIDEO_REQUEST_BYTES
                )
                .unwrap_err()
                .code,
            "VIDEO_REQUEST_TOO_LARGE"
        );
        let large = dir.path().join("oversized-TEST-FIXTURE.png");
        std::fs::File::create(&large)
            .unwrap()
            .set_len(crate::video::MAX_INLINE_IMAGE_BYTES as u64 + 1)
            .unwrap();
        let error = LocalStager
            .stage(&large, "irrelevant", "image/png")
            .await
            .err()
            .unwrap();
        assert_eq!(error.code, "INLINE_INPUT_TOO_LARGE");
        std::fs::write(path, b"changed private fixture input").unwrap();
        assert_eq!(
            LocalStager
                .preflight(&model, &[input], 1024)
                .unwrap_err()
                .code,
            "REFERENCE_HASH_CHANGED"
        );
    }
    #[test]
    fn sigv4_encoding_and_hmac_vector() {
        assert_eq!(encode("a b/+"), "a%20b%2F%2B");
        assert_eq!(
            hex::encode(hmac(b"key", "The quick brown fox jumps over the lazy dog")),
            "f7bc83f430538424b13298e6aa6fb143ef4d59a14946175997479dbc2d1a3cd8"
        );
    }
}
