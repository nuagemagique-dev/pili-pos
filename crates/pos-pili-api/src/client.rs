//! A small HTTP client for pili-api: bearer token, JSON, errors by
//! status.

use reqwest::header::{AUTHORIZATION, HeaderValue};
use serde::Serialize;
use serde::de::DeserializeOwned;

use crate::errors::{ApiError, Result};

/// Cheap to clone (`reqwest::Client` is an `Arc`).
#[derive(Clone)]
pub struct Client {
    http: reqwest::Client,
    base_url: String,
    token: String,
}

impl std::fmt::Debug for Client {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Client")
            .field("base_url", &self.base_url)
            .field("token", &"<redacted>")
            .finish_non_exhaustive()
    }
}

impl Client {
    pub fn new(
        http: reqwest::Client,
        base_url: impl Into<String>,
        token: impl Into<String>,
    ) -> Self {
        Self {
            http,
            base_url: base_url.into(),
            token: token.into(),
        }
    }

    /// The client of an installation's `pili_api` section, its token
    /// read from the file. `Err` holds the configuration problem (never
    /// the token).
    pub fn from_config(
        http: reqwest::Client,
        cfg: &pos_core::config::PiliApiConfig,
    ) -> std::result::Result<Self, String> {
        Ok(Self::new(http, cfg.url.clone(), cfg.token()?))
    }

    fn url(&self, path: &str) -> String {
        format!("{}{}", self.base_url.trim_end_matches('/'), path)
    }

    async fn send(&self, req: reqwest::RequestBuilder) -> Result<Vec<u8>> {
        let header = HeaderValue::from_str(&format!("Bearer {}", self.token)).map_err(|_| {
            ApiError::Config(
                "pili_api.token_file: the token has characters a header cannot hold".into(),
            )
        })?;
        let resp = req.header(AUTHORIZATION, header).send().await?;
        let status = resp.status();
        let body = resp.bytes().await?.to_vec();
        if status.as_u16() == 401 {
            return Err(ApiError::Unauthorized);
        }
        if !status.is_success() {
            return Err(ApiError::Api {
                status: status.as_u16(),
                body: String::from_utf8_lossy(&body).chars().take(500).collect(),
            });
        }
        Ok(body)
    }

    fn decode<T: DeserializeOwned>(body: &[u8]) -> Result<T> {
        if body.is_empty() {
            return Ok(serde_json::from_slice(b"null")?);
        }
        Ok(serde_json::from_slice(body)?)
    }

    pub async fn get_json<T: DeserializeOwned>(&self, path: &str) -> Result<T> {
        let body = self.send(self.http.get(self.url(path))).await?;
        Self::decode(&body)
    }

    pub async fn patch_json<B: Serialize, T: DeserializeOwned>(
        &self,
        path: &str,
        body: &B,
    ) -> Result<T> {
        let body = self
            .send(self.http.patch(self.url(path)).json(body))
            .await?;
        Self::decode(&body)
    }

    pub async fn post_json<B: Serialize, T: DeserializeOwned>(
        &self,
        path: &str,
        body: &B,
    ) -> Result<T> {
        let body = self.send(self.http.post(self.url(path)).json(body)).await?;
        Self::decode(&body)
    }

    /// A `PUT` of a JSON body the caller wrote itself (its exact bytes
    /// matter: `PUT /catalog`).
    pub async fn put_raw_json<T: DeserializeOwned>(&self, path: &str, body: Vec<u8>) -> Result<T> {
        let req = self
            .http
            .put(self.url(path))
            .header(reqwest::header::CONTENT_TYPE, "application/json")
            .body(body);
        let body = self.send(req).await?;
        Self::decode(&body)
    }

    pub async fn put_json<B: Serialize, T: DeserializeOwned>(
        &self,
        path: &str,
        body: &B,
    ) -> Result<T> {
        let body = self.send(self.http.put(self.url(path)).json(body)).await?;
        Self::decode(&body)
    }
}

/// `value` as one URL path segment: everything but an unreserved
/// character is percent-encoded, so an id from the wire cannot add
/// segments or a query.
pub(crate) fn path_segment(value: &str) -> String {
    use std::fmt::Write as _;
    let mut out = String::with_capacity(value.len());
    for b in value.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(char::from(b));
        } else {
            let _ = write!(out, "%{b:02X}");
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn path_segments_cannot_escape() {
        assert_eq!(path_segment("ord_9f2"), "ord_9f2");
        assert_eq!(path_segment("../x?y"), "..%2Fx%3Fy");
    }

    #[test]
    fn the_token_is_not_in_debug() {
        let c = Client::new(reqwest::Client::new(), "https://x", "s3cret");
        assert!(!format!("{c:?}").contains("s3cret"));
    }
}
