//! Private S3-compatible uploads. Signed URLs exist only in memory, never in manifests.
use crate::*;
use hmac::{Hmac, Mac};
use sha2::Sha256;
use std::{collections::BTreeMap, path::Path, sync::Mutex, time::Duration};
use url::Url;
#[async_trait]
pub trait AssetStager: Send + Sync {
    fn available(&self) -> bool {
        true
    }
    fn description(&self) -> String;
    async fn stage(&self, path: &Path, sha256: &str, mime: &str) -> Result<String>;
}
pub struct MockStager;
#[async_trait]
impl AssetStager for MockStager {
    fn description(&self) -> String {
        "mock staging; no uploads".into()
    }
    async fn stage(&self, _: &Path, hash: &str, _: &str) -> Result<String> {
        Ok(format!("https://fixtures.invalid/{hash}"))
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
    async fn stage(&self, _: &Path, _: &str, _: &str) -> Result<String> {
        Err(Error::new(
            4,
            "ASSET_STAGING_UNAVAILABLE",
            "Configure a private S3-compatible bucket; video inline inputs are not assumed supported",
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
            "private S3 staging at {} (one-hour signed retrieval URL)",
            self.endpoint.host_str().unwrap_or("configured host")
        )
    }
    async fn stage(&self, path: &Path, hash: &str, mime: &str) -> Result<String> {
        let url = self.object(hash)?;
        if self
            .uploaded
            .lock()
            .map_err(|_| Error::new(10, "LOCK_POISONED", "Staging cache unavailable"))?
            .contains_key(hash)
        {
            return self.presign(url);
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
        self.presign(url)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn sigv4_encoding_and_hmac_vector() {
        assert_eq!(encode("a b/+"), "a%20b%2F%2B");
        assert_eq!(
            hex::encode(hmac(b"key", "The quick brown fox jumps over the lazy dog")),
            "f7bc83f430538424b13298e6aa6fb143ef4d59a14946175997479dbc2d1a3cd8"
        );
    }
}
