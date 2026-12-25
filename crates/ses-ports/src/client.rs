//! Async HTTP client shared by the desktop shell and every suite's UI
//! (feature `client`). It signs requests with the access token and, on a 401,
//! trades the refresh token for a new pair once and retries.

use std::sync::{Arc, Mutex};

use reqwest::Method;
use serde::{Serialize, de::DeserializeOwned};

use crate::auth::{LoginRequest, LoginResponse, RefreshRequest, TokenPair};
use crate::roles::Principal;

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{message}")]
pub struct ApiError {
    pub status: u16,
    pub message: String,
}

impl ApiError {
    fn network(e: impl std::fmt::Display) -> Self {
        Self {
            status: 0,
            message: format!("Could not reach the SES server: {e}"),
        }
    }
}

type TokenSink = Arc<dyn Fn(Option<&TokenPair>) + Send + Sync>;

struct Inner {
    base: Mutex<String>,
    http: reqwest::Client,
    tokens: Mutex<Option<TokenPair>>,
    on_change: Mutex<Option<TokenSink>>,
    /// Only one refresh runs at a time. Refresh tokens rotate, so two
    /// overlapping refreshes would make the server treat the second as a replay.
    refreshing: tokio::sync::Mutex<()>,
}

#[derive(Clone)]
pub struct ApiClient {
    inner: Arc<Inner>,
}

impl PartialEq for ApiClient {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.inner, &other.inner)
    }
}

impl ApiClient {
    pub fn new(base_url: impl Into<String>) -> Self {
        Self {
            inner: Arc::new(Inner {
                base: Mutex::new(normalize(base_url.into())),
                http: reqwest::Client::new(),
                tokens: Mutex::new(None),
                on_change: Mutex::new(None),
                refreshing: tokio::sync::Mutex::new(()),
            }),
        }
    }

    pub fn base_url(&self) -> String {
        self.inner.base.lock().unwrap().clone()
    }

    pub fn set_base_url(&self, url: impl Into<String>) {
        *self.inner.base.lock().unwrap() = normalize(url.into());
    }

    pub fn tokens(&self) -> Option<TokenPair> {
        self.inner.tokens.lock().unwrap().clone()
    }

    /// Called whenever the token pair changes (`None` after sign-out), so the
    /// shell can persist the refresh token.
    pub fn on_tokens_changed(&self, sink: impl Fn(Option<&TokenPair>) + Send + Sync + 'static) {
        *self.inner.on_change.lock().unwrap() = Some(Arc::new(sink));
    }

    pub fn set_tokens(&self, tokens: Option<TokenPair>) {
        *self.inner.tokens.lock().unwrap() = tokens.clone();
        let sink = self.inner.on_change.lock().unwrap().clone();
        if let Some(sink) = sink {
            sink(tokens.as_ref());
        }
    }

    pub async fn login(&self, email: &str, password: &str) -> Result<Principal, ApiError> {
        let body = LoginRequest {
            email: email.to_string(),
            password: password.to_string(),
        };
        let response = self
            .send_once(
                Method::POST,
                "/api/auth/login",
                Some(encode(&body)?),
                None,
                None,
            )
            .await?;
        let login: LoginResponse = decode(response).await?;
        self.set_tokens(Some(login.tokens));
        Ok(login.principal)
    }

    /// Use a stored refresh token to sign in again, returning who it is.
    pub async fn resume(&self, refresh: String) -> Result<Principal, ApiError> {
        self.set_tokens(Some(TokenPair {
            access: String::new(),
            refresh,
            access_expires_in_secs: 0,
        }));
        self.refresh().await?;
        self.get("/api/auth/me").await
    }

    async fn refresh(&self) -> Result<(), ApiError> {
        let Some(current) = self.tokens() else {
            return Err(ApiError {
                status: 401,
                message: "Please sign in again.".into(),
            });
        };
        let body = RefreshRequest {
            refresh: current.refresh,
        };
        match self
            .send_once(
                Method::POST,
                "/api/auth/refresh",
                Some(encode(&body)?),
                None,
                None,
            )
            .await
        {
            Ok(response) => {
                let pair: TokenPair = decode(response).await?;
                self.set_tokens(Some(pair));
                Ok(())
            }
            Err(e) => {
                if e.status == 401 {
                    self.set_tokens(None);
                }
                Err(e)
            }
        }
    }

    pub async fn logout(&self) {
        let _ = self.send(Method::POST, "/api/auth/logout", None).await;
        self.set_tokens(None);
    }

    pub async fn get<T: DeserializeOwned>(&self, path: &str) -> Result<T, ApiError> {
        decode(self.send(Method::GET, path, None).await?).await
    }

    /// GET with no bearer token and no refresh retry. Used for public/dev probes.
    pub async fn get_public<T: DeserializeOwned>(&self, path: &str) -> Result<T, ApiError> {
        decode(self.send_once(Method::GET, path, None, None, None).await?).await
    }

    pub async fn post<B: Serialize, T: DeserializeOwned>(
        &self,
        path: &str,
        body: &B,
    ) -> Result<T, ApiError> {
        decode(self.send(Method::POST, path, Some(encode(body)?)).await?).await
    }

    /// POST raw bytes (a file). `content_type` is sent as-is, not JSON.
    pub async fn post_raw<T: DeserializeOwned>(
        &self,
        path: &str,
        content_type: &str,
        bytes: Vec<u8>,
    ) -> Result<T, ApiError> {
        decode(
            self.send_typed(Method::POST, path, Some(bytes), Some(content_type))
                .await?,
        )
        .await
    }

    /// PATCH raw bytes: one piece of a file.
    pub async fn patch_bytes<T: DeserializeOwned>(&self, path: &str, bytes: Vec<u8>) -> Result<T, ApiError> {
        decode(
            self.send_typed(Method::PATCH, path, Some(bytes), Some("application/octet-stream"))
                .await?,
        )
        .await
    }

    /// POST for endpoints that answer `204 No Content`.
    pub async fn post_unit<B: Serialize>(&self, path: &str, body: &B) -> Result<(), ApiError> {
        self.send(Method::POST, path, Some(encode(body)?))
            .await
            .map(|_| ())
    }

    pub async fn post_empty<T: DeserializeOwned>(&self, path: &str) -> Result<T, ApiError> {
        decode(self.send(Method::POST, path, Some(b"{}".to_vec())).await?).await
    }

    pub async fn patch<B: Serialize, T: DeserializeOwned>(
        &self,
        path: &str,
        body: &B,
    ) -> Result<T, ApiError> {
        decode(self.send(Method::PATCH, path, Some(encode(body)?)).await?).await
    }

    pub async fn put<B: Serialize, T: DeserializeOwned>(
        &self,
        path: &str,
        body: &B,
    ) -> Result<T, ApiError> {
        decode(self.send(Method::PUT, path, Some(encode(body)?)).await?).await
    }

    /// DELETE for endpoints that answer with the updated record.
    pub async fn delete_json<T: DeserializeOwned>(&self, path: &str) -> Result<T, ApiError> {
        decode(self.send(Method::DELETE, path, None).await?).await
    }

    pub async fn delete(&self, path: &str) -> Result<(), ApiError> {
        self.send(Method::DELETE, path, None).await.map(|_| ())
    }

    /// POST a file as it is (a PDF, a picture), answered with JSON.
    pub async fn post_bytes<T: DeserializeOwned>(
        &self,
        path: &str,
        content_type: &str,
        bytes: Vec<u8>,
    ) -> Result<T, ApiError> {
        let access = self.tokens().map(|t| t.access);
        let url = format!("{}{}", self.base_url(), path);
        let send = |access: Option<String>| {
            let mut request = self
                .inner
                .http
                .request(Method::POST, url.clone())
                .header(reqwest::header::CONTENT_TYPE, content_type.to_string())
                .body(bytes.clone());
            if let Some(token) = access.filter(|t| !t.is_empty()) {
                request = request.bearer_auth(token);
            }
            request.send()
        };
        let mut response = send(access.clone()).await.map_err(ApiError::network)?;
        if response.status().as_u16() == 401 && self.tokens().is_some() {
            {
                let _one_at_a_time = self.inner.refreshing.lock().await;
                if self.tokens().map(|t| t.access) == access {
                    self.refresh().await?;
                }
            }
            response = send(self.tokens().map(|t| t.access)).await.map_err(ApiError::network)?;
        }
        if !response.status().is_success() {
            let status = response.status().as_u16();
            let text = response.text().await.unwrap_or_default();
            let message = serde_json::from_str::<serde_json::Value>(&text)
                .ok()
                .and_then(|v| v.get("error").and_then(|e| e.as_str().map(str::to_string)))
                .unwrap_or_else(|| format!("The server answered {status}."));
            return Err(ApiError { status, message });
        }
        decode(response).await
    }

    pub async fn get_bytes(&self, path: &str) -> Result<Vec<u8>, ApiError> {
        let response = self.send(Method::GET, path, None).await?;
        response
            .bytes()
            .await
            .map(|b| b.to_vec())
            .map_err(ApiError::network)
    }

    async fn send(
        &self,
        method: Method,
        path: &str,
        body: Option<Vec<u8>>,
    ) -> Result<reqwest::Response, ApiError> {
        self.send_typed(method, path, body, None).await
    }

    async fn send_typed(
        &self,
        method: Method,
        path: &str,
        body: Option<Vec<u8>>,
        content_type: Option<&str>,
    ) -> Result<reqwest::Response, ApiError> {
        let access = self.tokens().map(|t| t.access);
        match self
            .send_once(
                method.clone(),
                path,
                body.clone(),
                access.as_deref(),
                content_type,
            )
            .await
        {
            Err(e) if e.status == 401 && self.tokens().is_some() => {
                {
                    let _one_at_a_time = self.inner.refreshing.lock().await;
                    // If another request already refreshed while we waited,
                    // just use its new token.
                    let current = self.tokens().map(|t| t.access);
                    if current == access {
                        self.refresh().await?;
                    }
                }
                let access = self.tokens().map(|t| t.access);
                self.send_once(method, path, body, access.as_deref(), content_type)
                    .await
            }
            other => other,
        }
    }

    async fn send_once(
        &self,
        method: Method,
        path: &str,
        body: Option<Vec<u8>>,
        access: Option<&str>,
        content_type: Option<&str>,
    ) -> Result<reqwest::Response, ApiError> {
        let url = format!("{}{}", self.base_url(), path);
        let mut request = self.inner.http.request(method, url);
        if let Some(token) = access.filter(|t| !t.is_empty()) {
            request = request.bearer_auth(token);
        }
        if let Some(bytes) = body {
            request = request
                .header(
                    reqwest::header::CONTENT_TYPE,
                    content_type.unwrap_or("application/json"),
                )
                .body(bytes);
        }
        let response = request.send().await.map_err(ApiError::network)?;
        if response.status().is_success() {
            return Ok(response);
        }
        let status = response.status().as_u16();
        let text = response.text().await.unwrap_or_default();
        let message = serde_json::from_str::<serde_json::Value>(&text)
            .ok()
            .and_then(|v| v.get("error").and_then(|e| e.as_str().map(str::to_string)))
            .unwrap_or_else(|| format!("The server answered {status}."));
        Err(ApiError { status, message })
    }
}

fn normalize(url: String) -> String {
    url.trim().trim_end_matches('/').to_string()
}

fn encode<B: Serialize>(body: &B) -> Result<Vec<u8>, ApiError> {
    serde_json::to_vec(body).map_err(|e| ApiError {
        status: 0,
        message: format!("Could not encode the request: {e}"),
    })
}

async fn decode<T: DeserializeOwned>(response: reqwest::Response) -> Result<T, ApiError> {
    let bytes = response.bytes().await.map_err(ApiError::network)?;
    serde_json::from_slice(&bytes).map_err(|e| {
        let preview = String::from_utf8_lossy(&bytes);
        let preview = preview
            .chars()
            .take(120)
            .collect::<String>()
            .replace('\n', "\\n");
        ApiError {
            status: 0,
            message: format!("The server's answer could not be read: {e} (body: {preview})"),
        }
    })
}
