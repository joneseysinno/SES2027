//! Public static files: the drafting window's wasm package (ADR 0025).
//!
//! The desktop app's webview loads these as an ES module from the server.
//! Its page has another origin and a module import cannot carry the bearer
//! token, so the route is public and answers with CORS. Nothing here is
//! private: it is the same code for every office.

use axum::Router;
use axum::extract::Path;
use axum::http::{HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::get;

/// (file name, MIME type, bytes). Built by `scripts/build-wgpu-web.sh`.
const WGPU_WEB: &[(&str, &str, &[u8])] = &[
    (
        "ses_wgpu_web.js",
        "text/javascript; charset=utf-8",
        include_bytes!("../../ses-wgpu-web/pkg/ses_wgpu_web.js"),
    ),
    (
        "ses_wgpu_web_bg.wasm",
        // application/wasm lets the browser compile while it downloads.
        "application/wasm",
        include_bytes!("../../ses-wgpu-web/pkg/ses_wgpu_web_bg.wasm"),
    ),
];

pub fn routes() -> Router {
    Router::new().route("/assets/wgpu/{file}", get(wgpu_web))
}

async fn wgpu_web(Path(file): Path<String>) -> Response {
    let Some((_, mime, bytes)) = WGPU_WEB.iter().find(|(name, _, _)| *name == file) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let mut res = (*bytes).into_response();
    let h = res.headers_mut();
    h.insert(header::CONTENT_TYPE, HeaderValue::from_static(mime));
    h.insert(
        header::ACCESS_CONTROL_ALLOW_ORIGIN,
        HeaderValue::from_static("*"),
    );
    // A new build changes the bytes; the server restarts with it.
    h.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-cache"));
    res
}
