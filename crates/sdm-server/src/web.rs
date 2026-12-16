//! Serves the phone PWA, embedded into the binary at build time.

use std::net::SocketAddr;
use std::sync::Arc;

use axum::extract::{ConnectInfo, Path, State};
use axum::http::{header, HeaderValue, StatusCode, Uri};
use axum::response::{IntoResponse, Response};
use rust_embed::RustEmbed;
use sdm_tailscale::is_tailscale_ip;

use crate::hub::Hub;

#[derive(RustEmbed)]
#[folder = "../../apps/phone/dist"]
struct PhoneApp;

const CSP: &str = "default-src 'self'; script-src 'self'; style-src 'self' 'unsafe-inline'; \
img-src 'self' data: blob:; font-src 'self'; connect-src 'self'; manifest-src 'self'; \
worker-src 'self'; base-uri 'none'; form-action 'none'; frame-ancestors 'none'";

pub async fn static_file(uri: Uri) -> Response {
    let path = uri.path().trim_start_matches('/');
    let path = if path.is_empty() { "index.html" } else { path };
    let (file, served) = match PhoneApp::get(path) {
        Some(f) => (f, path),
        // Client-side routes fall back to the app shell; missing assets are real 404s.
        None if !path.starts_with("assets/") && !path.contains('.') => match PhoneApp::get("index.html") {
            Some(f) => (f, "index.html"),
            None => return not_built(),
        },
        None => return StatusCode::NOT_FOUND.into_response(),
    };
    let mime = mime_guess::from_path(served).first_or_octet_stream();
    let cache = if served.starts_with("assets/") {
        "public, max-age=31536000, immutable"
    } else {
        // index.html, sw.js and the manifest must always revalidate so updates land.
        "no-cache"
    };
    let mut res = (StatusCode::OK, file.data.into_owned()).into_response();
    let h = res.headers_mut();
    if let Ok(v) = HeaderValue::from_str(mime.as_ref()) {
        h.insert(header::CONTENT_TYPE, v);
    }
    h.insert(header::CACHE_CONTROL, HeaderValue::from_static(cache));
    h.insert(header::CONTENT_SECURITY_POLICY, HeaderValue::from_static(CSP));
    h.insert(header::X_CONTENT_TYPE_OPTIONS, HeaderValue::from_static("nosniff"));
    h.insert(header::REFERRER_POLICY, HeaderValue::from_static("no-referrer"));
    h.insert(header::STRICT_TRANSPORT_SECURITY, HeaderValue::from_static("max-age=31536000"));
    res
}

/// Key icons. They reveal which apps are installed, so only approved phones get them.
pub async fn user_icon(
    State(hub): State<Arc<Hub>>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    Path(name): Path<String>,
) -> Response {
    let Some(mime) = icon_mime(&name) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let ip = crate::ws::canonical(peer.ip());
    let allowed = if ip.is_loopback() {
        hub.options.allow_loopback
    } else if !is_tailscale_ip(ip) {
        false
    } else if hub.options.approve_all {
        true
    } else {
        match hub.identify.identify(ip).await {
            Ok(id) => hub.is_approved(&id.node_id),
            Err(_) => false,
        }
    };
    if !allowed {
        return StatusCode::FORBIDDEN.into_response();
    }
    let Ok(bytes) = tokio::fs::read(hub.paths.icons().join(&name)).await else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let mut res = (StatusCode::OK, bytes).into_response();
    let h = res.headers_mut();
    h.insert(header::CONTENT_TYPE, HeaderValue::from_static(mime));
    // Names carry a content hash, so an icon never changes under the same URL.
    h.insert(header::CACHE_CONTROL, HeaderValue::from_static("private, max-age=31536000, immutable"));
    h.insert(header::X_CONTENT_TYPE_OPTIONS, HeaderValue::from_static("nosniff"));
    res
}

/// Same rule as `sdm_discovery::icons::icon_mime` (kept here so the server does not
/// depend on the discovery crate): `[a-z0-9-]+` with `.png` or `.jpg`.
fn icon_mime(name: &str) -> Option<&'static str> {
    let (stem, mime) = if let Some(s) = name.strip_suffix(".png") {
        (s, "image/png")
    } else {
        (name.strip_suffix(".jpg")?, "image/jpeg")
    };
    let ok = !stem.is_empty()
        && stem.len() <= 80
        && stem.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-');
    ok.then_some(mime)
}

fn not_built() -> Response {
    (StatusCode::SERVICE_UNAVAILABLE, "The phone app was not built. Run `npm run build` in apps/phone.").into_response()
}
