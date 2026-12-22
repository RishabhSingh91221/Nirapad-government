//! Cloudflare R2 (S3-compatible) adapter with AWS Signature Version 4. HTTP goes through
//! `HttpTransport`, so tests use a fake. This code has not been run against a live bucket.

use async_trait::async_trait;
use hmac::{Hmac, Mac};
use sha2::{Digest, Sha256};
use std::sync::{Arc, Mutex};

use super::{validate_key, ObjectStore, StorageError};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OutRequest {
    pub method: String,
    pub url: String,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InResponse {
    pub status: u16,
    pub body: Vec<u8>,
}

#[async_trait]
pub trait HttpTransport: Send + Sync {
    async fn send(&self, req: OutRequest) -> Result<InResponse, StorageError>;
}

#[derive(Clone)]
pub struct R2Config {
    /// e.g. https://<account-id>.r2.cloudflarestorage.com
    pub endpoint: String,
    pub bucket: String,
    pub access_key: String,
    pub secret_key: String,
    pub region: String,
}

impl R2Config {
    pub fn host(&self) -> String {
        self.endpoint
            .trim_start_matches("https://")
            .trim_start_matches("http://")
            .trim_end_matches('/')
            .to_string()
    }
}

type HmacSha256 = Hmac<Sha256>;

fn hmac(key: &[u8], msg: &[u8]) -> Vec<u8> {
    let mut m = HmacSha256::new_from_slice(key).expect("hmac accepts any key length");
    m.update(msg);
    m.finalize().into_bytes().to_vec()
}

/// SigV4 signing key: HMAC chain over date, region, service and "aws4_request".
pub fn signing_key(secret: &str, date: &str, region: &str, service: &str) -> Vec<u8> {
    let k_date = hmac(format!("AWS4{secret}").as_bytes(), date.as_bytes());
    let k_region = hmac(&k_date, region.as_bytes());
    let k_service = hmac(&k_region, service.as_bytes());
    hmac(&k_service, b"aws4_request")
}

/// RFC 3986 percent-encoding as SigV4 requires. `/` is kept only when `keep_slash`.
pub fn uri_encode(s: &str, keep_slash: bool) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        let unreserved = b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~');
        if unreserved || (keep_slash && b == b'/') {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

/// Converts unix seconds to (YYYYMMDD, YYYYMMDDTHHMMSSZ).
pub fn amz_times(unix: i64) -> (String, String) {
    let days = unix.div_euclid(86_400);
    let secs = unix.rem_euclid(86_400);
    // Civil-from-days (Howard Hinnant's algorithm).
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = if m <= 2 { y + 1 } else { y };
    let date = format!("{y:04}{m:02}{d:02}");
    let (hh, mm, ss) = (secs / 3600, (secs % 3600) / 60, secs % 60);
    (date.clone(), format!("{date}T{hh:02}{mm:02}{ss:02}Z"))
}

pub struct R2Store {
    cfg: R2Config,
    transport: Arc<dyn HttpTransport>,
}

impl R2Store {
    pub fn new(cfg: R2Config, transport: Arc<dyn HttpTransport>) -> Self {
        Self { cfg, transport }
    }

    fn object_path(&self, key: &str) -> String {
        format!("/{}/{}", self.cfg.bucket, uri_encode(key, true))
    }

    fn url(&self, key: &str) -> String {
        format!(
            "{}{}",
            self.cfg.endpoint.trim_end_matches('/'),
            self.object_path(key)
        )
    }

    /// Headers for a request signed with the Authorization header (PUT, GET, DELETE).
    fn sign_headers(
        &self,
        method: &str,
        key: &str,
        payload: &[u8],
        now: i64,
    ) -> Vec<(String, String)> {
        let (date, amz) = amz_times(now);
        let payload_hash = hex::encode(Sha256::digest(payload));
        let host = self.cfg.host();
        let canonical = format!(
            "{method}\n{}\n\nhost:{host}\nx-amz-content-sha256:{payload_hash}\nx-amz-date:{amz}\n\nhost;x-amz-content-sha256;x-amz-date\n{payload_hash}",
            self.object_path(key)
        );
        let scope = format!("{date}/{}/s3/aws4_request", self.cfg.region);
        let to_sign = format!(
            "AWS4-HMAC-SHA256\n{amz}\n{scope}\n{}",
            hex::encode(Sha256::digest(canonical.as_bytes()))
        );
        let key_bytes = signing_key(&self.cfg.secret_key, &date, &self.cfg.region, "s3");
        let sig = hex::encode(hmac(&key_bytes, to_sign.as_bytes()));
        let auth = format!(
            "AWS4-HMAC-SHA256 Credential={}/{scope}, SignedHeaders=host;x-amz-content-sha256;x-amz-date, Signature={sig}",
            self.cfg.access_key
        );
        vec![
            ("host".into(), host),
            ("x-amz-content-sha256".into(), payload_hash),
            ("x-amz-date".into(), amz),
            ("authorization".into(), auth),
        ]
    }

    pub fn now_unix() -> i64 {
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs() as i64)
            .unwrap_or(0)
    }
}

#[async_trait]
impl ObjectStore for R2Store {
    async fn put(&self, key: &str, bytes: &[u8], content_type: &str) -> Result<(), StorageError> {
        validate_key(key)?;
        let mut headers = self.sign_headers("PUT", key, bytes, Self::now_unix());
        headers.push(("content-type".into(), content_type.into()));
        let resp = self
            .transport
            .send(OutRequest {
                method: "PUT".into(),
                url: self.url(key),
                headers,
                body: bytes.to_vec(),
            })
            .await?;
        if (200..300).contains(&resp.status) {
            Ok(())
        } else {
            Err(StorageError::Transport)
        }
    }

    async fn get(&self, key: &str) -> Result<Vec<u8>, StorageError> {
        validate_key(key)?;
        let headers = self.sign_headers("GET", key, b"", Self::now_unix());
        let resp = self
            .transport
            .send(OutRequest {
                method: "GET".into(),
                url: self.url(key),
                headers,
                body: vec![],
            })
            .await?;
        match resp.status {
            200..=299 => Ok(resp.body),
            404 => Err(StorageError::NotFound),
            _ => Err(StorageError::Transport),
        }
    }

    async fn delete(&self, key: &str) -> Result<(), StorageError> {
        validate_key(key)?;
        let headers = self.sign_headers("DELETE", key, b"", Self::now_unix());
        let resp = self
            .transport
            .send(OutRequest {
                method: "DELETE".into(),
                url: self.url(key),
                headers,
                body: vec![],
            })
            .await?;
        match resp.status {
            200..=299 => Ok(()),
            404 => Err(StorageError::NotFound),
            _ => Err(StorageError::Transport),
        }
    }

    fn presign_get(&self, key: &str, ttl_secs: u64, now: i64) -> Result<String, StorageError> {
        validate_key(key)?;
        let (date, amz) = amz_times(now);
        let scope = format!("{date}/{}/s3/aws4_request", self.cfg.region);
        let credential = format!("{}/{scope}", self.cfg.access_key);
        let mut query = [
            ("X-Amz-Algorithm", "AWS4-HMAC-SHA256".to_string()),
            ("X-Amz-Credential", credential),
            ("X-Amz-Date", amz.clone()),
            ("X-Amz-Expires", ttl_secs.to_string()),
            ("X-Amz-SignedHeaders", "host".to_string()),
        ];
        query.sort_by(|a, b| a.0.cmp(b.0));
        let canonical_query = query
            .iter()
            .map(|(k, v)| format!("{}={}", uri_encode(k, false), uri_encode(v, false)))
            .collect::<Vec<_>>()
            .join("&");
        let canonical = format!(
            "GET\n{}\n{canonical_query}\nhost:{}\n\nhost\nUNSIGNED-PAYLOAD",
            self.object_path(key),
            self.cfg.host()
        );
        let to_sign = format!(
            "AWS4-HMAC-SHA256\n{amz}\n{scope}\n{}",
            hex::encode(Sha256::digest(canonical.as_bytes()))
        );
        let key_bytes = signing_key(&self.cfg.secret_key, &date, &self.cfg.region, "s3");
        let sig = hex::encode(hmac(&key_bytes, to_sign.as_bytes()));
        Ok(format!(
            "{}?{canonical_query}&X-Amz-Signature={sig}",
            self.url(key)
        ))
    }
}

/// In-memory transport for tests: records requests and answers from a fixed map.
#[derive(Default)]
pub struct FakeTransport {
    pub sent: Mutex<Vec<OutRequest>>,
    objects: Mutex<std::collections::HashMap<String, Vec<u8>>>,
}

#[async_trait]
impl HttpTransport for FakeTransport {
    async fn send(&self, req: OutRequest) -> Result<InResponse, StorageError> {
        self.sent.lock().unwrap().push(req.clone());
        let mut objects = self.objects.lock().unwrap();
        match req.method.as_str() {
            "PUT" => {
                objects.insert(req.url.clone(), req.body.clone());
                Ok(InResponse {
                    status: 200,
                    body: vec![],
                })
            }
            "GET" => match objects.get(&req.url) {
                Some(b) => Ok(InResponse {
                    status: 200,
                    body: b.clone(),
                }),
                None => Ok(InResponse {
                    status: 404,
                    body: vec![],
                }),
            },
            "DELETE" => match objects.remove(&req.url) {
                Some(_) => Ok(InResponse {
                    status: 204,
                    body: vec![],
                }),
                None => Ok(InResponse {
                    status: 404,
                    body: vec![],
                }),
            },
            _ => Ok(InResponse {
                status: 405,
                body: vec![],
            }),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cfg() -> R2Config {
        R2Config {
            endpoint: "https://acct.r2.cloudflarestorage.com".into(),
            bucket: "nirapad-media".into(),
            access_key: "AKIDEXAMPLE".into(),
            secret_key: "wJalrXUtnFEMI/K7MDENG+bPxRfiCYEXAMPLEKEY".into(),
            region: "auto".into(),
        }
    }

    #[test]
    fn sigv4_signing_key_matches_aws_reference_vector() {
        // Reference values from the AWS Signature Version 4 documentation (IAM example).
        let k = signing_key(
            "wJalrXUtnFEMI/K7MDENG+bPxRfiCYEXAMPLEKEY",
            "20150830",
            "us-east-1",
            "iam",
        );
        assert_eq!(
            hex::encode(k),
            "c4afb1cc5771d871763a393e44b703571b55cc28424d1a5e86da6ed3c154a4b9"
        );
    }

    #[test]
    fn amz_time_formatting() {
        assert_eq!(amz_times(0), ("19700101".into(), "19700101T000000Z".into()));
        // 2015-08-30T12:36:00Z
        assert_eq!(
            amz_times(1_440_938_160),
            ("20150830".into(), "20150830T123600Z".into())
        );
    }

    #[test]
    fn uri_encoding_rules() {
        assert_eq!(uri_encode("a b/c~d", true), "a%20b/c~d");
        assert_eq!(uri_encode("a/b", false), "a%2Fb");
    }

    #[tokio::test]
    async fn put_get_delete_through_fake_transport_are_signed() {
        let t = Arc::new(FakeTransport::default());
        let s = R2Store::new(cfg(), t.clone());
        s.put("media/a.jpg", b"img", "image/jpeg").await.unwrap();
        {
            let sent = t.sent.lock().unwrap();
            let put = &sent[0];
            assert_eq!(put.method, "PUT");
            assert_eq!(
                put.url,
                "https://acct.r2.cloudflarestorage.com/nirapad-media/media/a.jpg"
            );
            let auth = put.headers.iter().find(|h| h.0 == "authorization").unwrap();
            assert!(auth
                .1
                .starts_with("AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/"));
            assert!(auth.1.contains("/auto/s3/aws4_request"));
        }
        assert_eq!(s.get("media/a.jpg").await.unwrap(), b"img");
        s.delete("media/a.jpg").await.unwrap();
        assert_eq!(
            s.get("media/a.jpg").await.unwrap_err(),
            StorageError::NotFound
        );
        assert_eq!(
            s.put("../x", b"", "x").await.unwrap_err(),
            StorageError::InvalidKey
        );
    }

    #[test]
    fn presigned_link_has_expiry_and_64_hex_signature() {
        let t = Arc::new(FakeTransport::default());
        let s = R2Store::new(cfg(), t);
        let url = s.presign_get("media/a.jpg", 300, 1_440_938_160).unwrap();
        assert!(url.contains("X-Amz-Expires=300"));
        assert!(url.contains("X-Amz-Date=20150830T123600Z"));
        let sig = url.rsplit("X-Amz-Signature=").next().unwrap();
        assert_eq!(sig.len(), 64);
        assert!(sig.chars().all(|c| c.is_ascii_hexdigit()));
        // Deterministic for the same inputs.
        assert_eq!(
            url,
            s.presign_get("media/a.jpg", 300, 1_440_938_160).unwrap()
        );
    }
}

/// Production transport: HTTPS through rustls. Used only when the R2 settings are present.
pub struct ReqwestTransport {
    client: reqwest::Client,
}

impl ReqwestTransport {
    pub fn new() -> Result<Self, StorageError> {
        let client = reqwest::Client::builder()
            .use_rustls_tls()
            .https_only(true)
            .timeout(std::time::Duration::from_secs(60))
            .build()
            .map_err(|_| StorageError::Transport)?;
        Ok(Self { client })
    }
}

#[async_trait]
impl HttpTransport for ReqwestTransport {
    async fn send(&self, req: OutRequest) -> Result<InResponse, StorageError> {
        let method = reqwest::Method::from_bytes(req.method.as_bytes())
            .map_err(|_| StorageError::Transport)?;
        let mut builder = self.client.request(method, &req.url).body(req.body);
        for (k, v) in &req.headers {
            builder = builder.header(k.as_str(), v.as_str());
        }
        let resp = builder.send().await.map_err(|_| StorageError::Transport)?;
        let status = resp.status().as_u16();
        let body = resp
            .bytes()
            .await
            .map_err(|_| StorageError::Transport)?
            .to_vec();
        Ok(InResponse { status, body })
    }
}
