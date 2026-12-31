use axum::{
    extract::Request,
    http::{header, HeaderMap, HeaderValue, StatusCode},
    middleware::Next,
    response::{IntoResponse, Response},
};
use rand::{distr::Alphanumeric, RngExt};
use sha2::{Digest, Sha256};
use std::{
    collections::{HashMap, VecDeque},
    net::{IpAddr, SocketAddr},
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

pub const AUTH_CSRF_COOKIE: &str = "neoforum_auth_csrf";
pub const VISITOR_COOKIE: &str = "neoforum_visitor";

#[derive(Clone)]
pub(crate) struct CspNonce(pub(crate) String);

const CSP_HEADER_VALUE: &str = "default-src 'self'; script-src 'self' https://www.googletagmanager.com https://challenges.cloudflare.com; style-src 'self' 'unsafe-inline'; img-src 'self' https: data:; font-src 'self'; connect-src 'self' https://www.google-analytics.com https://region1.google-analytics.com https://analytics.google.com https://stats.g.doubleclick.net; frame-src https://challenges.cloudflare.com; frame-ancestors 'none'; object-src 'none'; base-uri 'none'; form-action 'self'";

pub fn normalize_ga_measurement_id(raw: &str) -> String {
    let trimmed = raw.trim().to_ascii_uppercase();
    if let Some(rest) = trimmed.strip_prefix("G-") {
        if rest.len() >= 4 && rest.len() <= 20 && rest.chars().all(|c| c.is_ascii_alphanumeric()) {
            return trimmed;
        }
    }
    String::new()
}

pub fn cookie_secure_flag() -> &'static str {
    if std::env::var("NEOFORUM_COOKIE_SECURE").as_deref() == Ok("1") {
        "; Secure"
    } else {
        ""
    }
}

pub fn cookie_name(base_name: &str) -> String {
    if cookie_secure_flag().is_empty() {
        base_name.to_string()
    } else {
        format!("__Secure-{base_name}")
    }
}

pub fn is_valid_username(raw: &str) -> bool {
    let name = raw.trim();
    (3..=32).contains(&name.len())
        && name
            .bytes()
            .next()
            .is_some_and(|b| b.is_ascii_alphanumeric())
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

pub fn password_meets_policy(password: &str, user_inputs: &[&str]) -> bool {
    if password.len() < 12 || password.len() > 128 {
        return false;
    }
    u8::from(zxcvbn::zxcvbn(password, user_inputs).score()) >= 3
}

pub fn trust_proxy_enabled() -> bool {
    std::env::var("NEOFORUM_TRUST_PROXY").as_deref() == Ok("1")
}

pub fn generate_token() -> String {
    rand::rng()
        .sample_iter(Alphanumeric)
        .take(64)
        .map(char::from)
        .collect()
}

pub fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for (&x, &y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

pub fn cookie_value(headers: &HeaderMap, name: &str) -> Option<String> {
    headers
        .get_all(header::COOKIE)
        .iter()
        .filter_map(|v| v.to_str().ok())
        .flat_map(|s| s.split(';'))
        .find_map(|part| {
            let (k, v) = part.trim().split_once('=')?;
            (k == name).then(|| v.to_string())
        })
}

pub fn visitor_cookie_token(headers: &HeaderMap) -> Option<String> {
    cookie_value(headers, &cookie_name(VISITOR_COOKIE))
        .filter(|token| token.len() == 64 && token.bytes().all(|byte| byte.is_ascii_alphanumeric()))
}

pub fn hash_viewer_key(kind: &str, value: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(kind.as_bytes());
    hasher.update([0]);
    hasher.update(value.as_bytes());
    format!("{:x}", hasher.finalize())
}

pub fn pre_auth_csrf_token(headers: &HeaderMap) -> String {
    cookie_value(headers, &cookie_name(AUTH_CSRF_COOKIE))
        .filter(|t| t.len() >= 32 && t.bytes().all(|b| b.is_ascii_alphanumeric()))
        .unwrap_or_else(generate_token)
}

pub fn attach_pre_auth_csrf_cookie(
    mut response: Response,
    token: &str,
    cookie_path: &str,
) -> Response {
    let secure = cookie_secure_flag();
    let value = format!(
        "{}={token}; Path={cookie_path}; HttpOnly; SameSite=Strict; Max-Age=3600{secure}",
        cookie_name(AUTH_CSRF_COOKIE)
    );
    if let Ok(val) = HeaderValue::from_str(&value) {
        response.headers_mut().append(header::SET_COOKIE, val);
    }
    response
}

pub fn clear_pre_auth_csrf_cookie(mut response: Response, cookie_path: &str) -> Response {
    let secure = cookie_secure_flag();
    let value = format!(
        "{}=; Path={cookie_path}; HttpOnly; SameSite=Strict; Max-Age=0{secure}",
        cookie_name(AUTH_CSRF_COOKIE)
    );
    if let Ok(val) = HeaderValue::from_str(&value) {
        response.headers_mut().append(header::SET_COOKIE, val);
    }
    response
}

pub fn verify_pre_auth_csrf(headers: &HeaderMap, submitted: &str) -> bool {
    if submitted.is_empty() {
        return false;
    }
    match cookie_value(headers, &cookie_name(AUTH_CSRF_COOKIE)) {
        Some(cookie) if !cookie.is_empty() => {
            constant_time_eq(cookie.as_bytes(), submitted.as_bytes())
        }
        _ => false,
    }
}

fn parse_forwarded_ip(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    trimmed.parse::<IpAddr>().ok().map(|ip| ip.to_string())
}

pub fn client_ip(headers: &HeaderMap, peer: Option<SocketAddr>) -> String {
    client_ip_with_trust(headers, peer, trust_proxy_enabled())
}

fn client_ip_with_trust(
    headers: &HeaderMap,
    peer: Option<SocketAddr>,
    trust_proxy: bool,
) -> String {
    if trust_proxy {
        // Prefer X-Real-IP overwritten by the trusted reverse proxy (e.g. nginx $remote_addr).
        if let Some(real_ip) = headers
            .get("x-real-ip")
            .and_then(|v| v.to_str().ok())
            .and_then(parse_forwarded_ip)
        {
            return real_ip;
        }
        // Fallback to the rightmost valid IP in X-Forwarded-For (appended by the trusted proxy;
        // leftmost entries are client-controlled and spoofable).
        if let Some(xff) = headers
            .get("x-forwarded-for")
            .and_then(|v| v.to_str().ok())
            .and_then(|s| s.rsplit(',').find_map(parse_forwarded_ip))
        {
            return xff;
        }
    }
    peer.map(|addr| addr.ip().to_string())
        .unwrap_or_else(|| "unknown".into())
}

pub async fn security_headers_middleware(req: Request, next: Next) -> Response {
    let is_sensitive_method =
        req.method() != axum::http::Method::GET && req.method() != axum::http::Method::HEAD;
    let mut res = next.run(req).await;
    let csp_value = res
        .extensions()
        .get::<CspNonce>()
        .and_then(|nonce| {
            let (before, after) = CSP_HEADER_VALUE.split_once("script-src ")?;
            HeaderValue::from_str(&format!("{before}script-src 'nonce-{}' {after}", nonce.0)).ok()
        })
        .unwrap_or_else(|| HeaderValue::from_static(CSP_HEADER_VALUE));
    let headers = res.headers_mut();
    headers.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    headers.insert(header::X_FRAME_OPTIONS, HeaderValue::from_static("DENY"));
    headers.insert(
        header::REFERRER_POLICY,
        HeaderValue::from_static("no-referrer"),
    );
    headers.insert(
        header::HeaderName::from_static("permissions-policy"),
        HeaderValue::from_static("camera=(), microphone=(), geolocation=()"),
    );
    headers.insert(header::CONTENT_SECURITY_POLICY, csp_value);
    let is_sensitive_response = headers
        .get(header::CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .is_some_and(|value| {
            value.starts_with("text/html") || value.starts_with("application/json")
        })
        || headers.contains_key(header::SET_COOKIE)
        || is_sensitive_method;
    if is_sensitive_response {
        headers.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    }
    if !cookie_secure_flag().is_empty() {
        headers.insert(
            header::STRICT_TRANSPORT_SECURITY,
            HeaderValue::from_static("max-age=31536000; includeSubDomains"),
        );
    }
    res
}

struct RateBucket {
    entries: VecDeque<Instant>,
    window: Duration,
    last_seen: Instant,
}

type RateBuckets = HashMap<(String, &'static str), RateBucket>;
const MAX_RATE_BUCKETS: usize = 8192;

#[derive(Clone, Default)]
pub struct RateLimiter {
    buckets: Arc<Mutex<RateBuckets>>,
}

impl RateLimiter {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn check(
        &self,
        key: &str,
        scope: &'static str,
        max_requests: usize,
        window: Duration,
    ) -> Result<(), u64> {
        self.check_at(key, scope, max_requests, window, Instant::now())
    }

    fn check_at(
        &self,
        key: &str,
        scope: &'static str,
        max_requests: usize,
        window: Duration,
        now: Instant,
    ) -> Result<(), u64> {
        let mut map = self.buckets.lock().unwrap();
        if map.len() > 4096 {
            map.retain(|_, bucket| {
                while let Some(&front) = bucket.entries.front() {
                    if now.saturating_duration_since(front) >= bucket.window {
                        bucket.entries.pop_front();
                    } else {
                        break;
                    }
                }
                !bucket.entries.is_empty()
            });
            if map.len() >= MAX_RATE_BUCKETS {
                let mut by_age: Vec<((String, &'static str), Instant)> =
                    map.iter().map(|(k, b)| (k.clone(), b.last_seen)).collect();
                by_age.sort_by_key(|(_, seen)| *seen);
                let to_remove = map.len().saturating_sub(MAX_RATE_BUCKETS / 2);
                for (old_key, _) in by_age.into_iter().take(to_remove) {
                    map.remove(&old_key);
                }
            }
        }
        let bucket = map
            .entry((key.to_string(), scope))
            .or_insert_with(|| RateBucket {
                entries: VecDeque::new(),
                window,
                last_seen: now,
            });
        bucket.window = window;
        bucket.last_seen = now;
        while let Some(&front) = bucket.entries.front() {
            if now.saturating_duration_since(front) >= window {
                bucket.entries.pop_front();
            } else {
                break;
            }
        }
        if bucket.entries.len() >= max_requests {
            let oldest = bucket.entries.front().copied().unwrap_or(now);
            let remaining = window.saturating_sub(now.saturating_duration_since(oldest));
            return Err(remaining.as_secs().max(1));
        }
        bucket.entries.push_back(now);
        Ok(())
    }
}

pub fn rate_limited_response(retry_after_secs: u64, message: String) -> Response {
    let mut res = (StatusCode::TOO_MANY_REQUESTS, message).into_response();
    if let Ok(val) = HeaderValue::from_str(&retry_after_secs.to_string()) {
        res.headers_mut().insert(header::RETRY_AFTER, val);
    }
    res
}

const MAX_LOGO_BYTES: usize = 300 * 1024;

fn decode_base64_standard(input: &str, max_bytes: usize) -> Result<Vec<u8>, &'static str> {
    let clean: Vec<u8> = input.bytes().filter(|b| !b.is_ascii_whitespace()).collect();
    if clean.is_empty() || !clean.len().is_multiple_of(4) {
        return Err("invalid base64 length");
    }
    let mut out = Vec::with_capacity((clean.len() / 4) * 3);
    let val = |b: u8| -> Result<u8, &'static str> {
        match b {
            b'A'..=b'Z' => Ok(b - b'A'),
            b'a'..=b'z' => Ok(b - b'a' + 26),
            b'0'..=b'9' => Ok(b - b'0' + 52),
            b'+' => Ok(62),
            b'/' => Ok(63),
            _ => Err("invalid base64 character"),
        }
    };
    for chunk in clean.as_chunks::<4>().0 {
        let a = val(chunk[0])?;
        let b = val(chunk[1])?;
        out.push((a << 2) | (b >> 4));
        if chunk[2] != b'=' {
            let c = val(chunk[2])?;
            out.push((b << 4) | (c >> 2));
            if chunk[3] != b'=' {
                let d = val(chunk[3])?;
                out.push((c << 6) | d);
            }
        } else if chunk[3] != b'=' {
            return Err("invalid base64 padding");
        }
        if out.len() > max_bytes {
            return Err("image exceeds max size");
        }
    }
    Ok(out)
}

pub fn detect_safe_image_ext(bytes: &[u8]) -> Option<&'static str> {
    if bytes.len() >= 8 && bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        Some("png")
    } else if bytes.len() >= 3 && bytes.starts_with(&[0xFF, 0xD8, 0xFF]) {
        Some("jpg")
    } else if bytes.len() >= 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        Some("webp")
    } else {
        None
    }
}

fn reencode_strip_metadata(bytes: &[u8], ext: &str) -> Option<Vec<u8>> {
    let decoded = image::load_from_memory(bytes).ok()?;
    if decoded.width() == 0 || decoded.height() == 0 {
        return None;
    }
    match ext {
        "png" => {
            let mut out = std::io::Cursor::new(Vec::new());
            decoded.write_to(&mut out, image::ImageFormat::Png).ok()?;
            Some(out.into_inner())
        }
        "jpg" => {
            let mut out = std::io::Cursor::new(Vec::new());
            image::DynamicImage::ImageRgb8(decoded.to_rgb8())
                .write_to(&mut out, image::ImageFormat::Jpeg)
                .ok()?;
            Some(out.into_inner())
        }
        "webp" => {
            let rgba = decoded.to_rgba8();
            let encoder = webp::Encoder::from_rgba(rgba.as_raw(), rgba.width(), rgba.height());
            Some(encoder.encode(85.0).to_vec())
        }
        _ => None,
    }
}

fn save_uploaded_image(
    uploads_dir: &std::path::Path,
    data_url: &str,
    stem: &str,
) -> Result<String, &'static str> {
    let trimmed = data_url.trim();
    let (prefix, b64) = trimmed
        .split_once(";base64,")
        .ok_or("invalid image data URL")?;
    if !matches!(
        prefix,
        "data:image/png" | "data:image/jpeg" | "data:image/webp"
    ) {
        return Err("unsupported image mime type");
    }
    let raw_bytes = decode_base64_standard(b64, MAX_LOGO_BYTES)?;
    let ext = detect_safe_image_ext(&raw_bytes).ok_or("invalid image signature")?;
    if let Some((width, height)) =
        image_dimensions(&raw_bytes).or_else(|| header_dimensions(&raw_bytes))
    {
        if u64::from(width) * u64::from(height) > 80_000_000 {
            return Err("image resolution too large");
        }
    }
    let bytes = reencode_strip_metadata(&raw_bytes, ext).ok_or("invalid image data")?;
    std::fs::create_dir_all(uploads_dir).map_err(|_| "failed to create uploads directory")?;
    let filename = format!("{stem}.{ext}");
    let dest = uploads_dir.join(&filename);
    let temporary = uploads_dir.join(format!(".{filename}.{}.tmp", generate_token()));
    std::fs::write(&temporary, &bytes).map_err(|_| "failed to write uploaded image")?;
    if std::fs::rename(&temporary, &dest).is_err() {
        let _ = std::fs::remove_file(temporary);
        return Err("failed to finalize uploaded image");
    }
    let ts = chrono::Utc::now().timestamp_micros();
    Ok(format!("/static/uploads/{filename}?v={ts}"))
}

pub fn save_uploaded_logo(
    uploads_dir: &std::path::Path,
    data_url: &str,
) -> Result<String, &'static str> {
    save_uploaded_image(uploads_dir, data_url, "forum-logo")
}

pub fn save_uploaded_avatar(
    uploads_dir: &std::path::Path,
    user_id: i64,
    data_url: &str,
) -> Result<String, &'static str> {
    save_uploaded_image(uploads_dir, data_url, &format!("avatar-{user_id}"))
}

pub struct AttachmentSaveOptions {
    pub max_bytes: usize,
    pub convert_webp: bool,
    pub max_dimension: u32,
}

fn image_dimensions(bytes: &[u8]) -> Option<(u32, u32)> {
    image::ImageReader::new(std::io::Cursor::new(bytes))
        .with_guessed_format()
        .ok()?
        .into_dimensions()
        .ok()
}

/// Read canvas dimensions straight from PNG, JPEG, and WebP headers.
///
/// Decoders may require more than a header to report dimensions, so this
/// fallback keeps the 80-megapixel guard effective for header-only or
/// truncated files before any pixel buffer is allocated.
fn header_dimensions(bytes: &[u8]) -> Option<(u32, u32)> {
    if bytes.len() >= 24 && bytes.starts_with(b"\x89PNG\r\n\x1a\n") && &bytes[12..16] == b"IHDR" {
        let width = u32::from_be_bytes([bytes[16], bytes[17], bytes[18], bytes[19]]);
        let height = u32::from_be_bytes([bytes[20], bytes[21], bytes[22], bytes[23]]);
        return Some((width, height));
    }
    if bytes.len() >= 4 && bytes[0] == 0xFF && bytes[1] == 0xD8 {
        let mut i = 2;
        while i + 9 <= bytes.len() {
            if bytes[i] != 0xFF {
                i += 1;
                continue;
            }
            let marker = bytes[i + 1];
            if marker == 0xD8 || marker == 0x01 || (0xD0..=0xD7).contains(&marker) {
                i += 2;
                continue;
            }
            if marker == 0xDA || marker == 0xD9 {
                break;
            }
            let length = usize::from(u16::from_be_bytes([bytes[i + 2], bytes[i + 3]]));
            if length < 2 {
                break;
            }
            if (0xC0..=0xC3).contains(&marker) && i + 9 <= bytes.len() {
                let height = u32::from(u16::from_be_bytes([bytes[i + 5], bytes[i + 6]]));
                let width = u32::from(u16::from_be_bytes([bytes[i + 7], bytes[i + 8]]));
                return Some((width, height));
            }
            i += 2 + length;
        }
        return None;
    }
    let is_webp = bytes.len() >= 30 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WEBP";
    if is_webp && &bytes[12..16] == b"VP8X" {
        let width = 1 + u32::from_le_bytes([bytes[24], bytes[25], bytes[26], 0]);
        let height = 1 + u32::from_le_bytes([bytes[27], bytes[28], bytes[29], 0]);
        return Some((width, height));
    }
    if is_webp && &bytes[12..16] == b"VP8 " {
        let width = u16::from_le_bytes([bytes[26], bytes[27]]) & 0x3FFF;
        let height = u16::from_le_bytes([bytes[28], bytes[29]]) & 0x3FFF;
        return Some((u32::from(width), u32::from(height)));
    }
    None
}

/// Re-encode a PNG/JPEG to lossy WebP (quality ~82), optionally downscaling so
/// the longest edge stays within `max_dimension` (0 disables resizing).
/// Returns None when the image cannot be decoded so the caller can keep the
/// original bytes.
fn convert_to_webp(bytes: &[u8], max_dimension: u32) -> Option<Vec<u8>> {
    let mut image = image::load_from_memory(bytes).ok()?.to_rgba8();
    let (width, height) = image.dimensions();
    if width == 0 || height == 0 {
        return None;
    }
    let longest = width.max(height);
    if max_dimension > 0 && longest > max_dimension {
        let scale = max_dimension as f64 / longest as f64;
        let target_w = ((width as f64) * scale).round().max(1.0) as u32;
        let target_h = ((height as f64) * scale).round().max(1.0) as u32;
        image = image::imageops::resize(
            &image,
            target_w,
            target_h,
            image::imageops::FilterType::Triangle,
        );
    }
    let encoder = webp::Encoder::from_rgba(image.as_raw(), image.width(), image.height());
    let encoded = encoder.encode(82.0);
    Some(encoded.to_vec())
}

#[derive(Debug)]
pub struct SavedAttachment {
    pub short_url: String,
    pub file_url: String,
}

/// Resolve a short attachment id (the 10-char token used in `/i/{id}`) to the
/// stored file name and mime type. Rejects anything outside `[A-Za-z0-9]`.
pub fn resolve_short_attachment(
    uploads_dir: &std::path::Path,
    id: &str,
) -> Option<(String, &'static str)> {
    if !(6..=32).contains(&id.len()) || !id.chars().all(|c| c.is_ascii_alphanumeric()) {
        return None;
    }
    for (ext, mime) in [
        ("webp", "image/webp"),
        ("png", "image/png"),
        ("jpg", "image/jpeg"),
    ] {
        let name = format!("a-{id}.{ext}");
        if uploads_dir.join(&name).is_file() {
            return Some((name, mime));
        }
    }
    None
}

pub fn save_post_attachment(
    uploads_dir: &std::path::Path,
    data_url: &str,
    options: &AttachmentSaveOptions,
) -> Result<SavedAttachment, &'static str> {
    let trimmed = data_url.trim();
    let (prefix, b64) = trimmed
        .split_once(";base64,")
        .ok_or("invalid image data URL")?;
    if !matches!(
        prefix,
        "data:image/png" | "data:image/jpeg" | "data:image/webp"
    ) {
        return Err("unsupported image mime type");
    }
    let mut bytes = decode_base64_standard(b64, options.max_bytes)?;
    let mut ext = detect_safe_image_ext(&bytes).ok_or("invalid image signature")?;
    if let Some((width, height)) = image_dimensions(&bytes).or_else(|| header_dimensions(&bytes)) {
        // Read only the format header and reject absurd canvases before any
        // full decode, whether or not WebP conversion is enabled.
        if u64::from(width) * u64::from(height) > 80_000_000 {
            return Err("image resolution too large");
        }
    }
    if options.convert_webp {
        match convert_to_webp(&bytes, options.max_dimension) {
            Some(converted) if !converted.is_empty() => {
                bytes = converted;
                ext = "webp";
            }
            _ => tracing::warn!("webp conversion failed; keeping the original image"),
        }
    } else if let Some(cleaned) = reencode_strip_metadata(&bytes, ext) {
        bytes = cleaned;
    }
    std::fs::create_dir_all(uploads_dir).map_err(|_| "failed to create uploads directory")?;
    let mut short_id = String::new();
    let mut filename = String::new();
    for _ in 0..8 {
        let candidate: String = rand::rng()
            .sample_iter(Alphanumeric)
            .take(10)
            .map(char::from)
            .collect();
        let candidate_name = format!("a-{candidate}.{ext}");
        if !uploads_dir.join(&candidate_name).exists() {
            short_id = candidate;
            filename = candidate_name;
            break;
        }
    }
    if short_id.is_empty() {
        return Err("failed to allocate attachment name");
    }
    let dest = uploads_dir.join(&filename);
    let temporary = uploads_dir.join(format!(".{filename}.{}.tmp", generate_token()));
    std::fs::write(&temporary, &bytes).map_err(|_| "failed to write uploaded image")?;
    if std::fs::rename(&temporary, &dest).is_err() {
        let _ = std::fs::remove_file(temporary);
        return Err("failed to finalize uploaded image");
    }
    Ok(SavedAttachment {
        short_url: format!("/i/{short_id}"),
        file_url: format!("/static/uploads/{filename}"),
    })
}

pub fn remove_uploaded_avatar(uploads_dir: &std::path::Path, user_id: i64) {
    for ext in ["png", "jpg", "webp"] {
        let _ = std::fs::remove_file(uploads_dir.join(format!("avatar-{user_id}.{ext}")));
    }
}

pub fn extract_host(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    let rest = trimmed
        .strip_prefix("https://")
        .or_else(|| trimmed.strip_prefix("http://"))
        .unwrap_or(trimmed);
    let authority = rest
        .split(['/', '?', '#', '\\'])
        .next()
        .unwrap_or("")
        .rsplit('@')
        .next()
        .unwrap_or("")
        .trim();
    let host = if let Some(v6) = authority.strip_prefix('[') {
        v6.split(']').next().unwrap_or("")
    } else {
        authority.split(':').next().unwrap_or("")
    };
    let lower = host
        .trim_end_matches(['.', ',', ';', ':', ')', ']', '>', '"', '\''])
        .to_ascii_lowercase();
    let normalized = lower.strip_prefix("www.").unwrap_or(&lower);
    if normalized.is_empty() || !normalized.contains('.') {
        None
    } else {
        Some(normalized.to_string())
    }
}

/// Returns true if Markdown/plain text contains an external URL or domain link
/// pointing outside `own_host`. Used to hold first posts from brand-new accounts
/// in the moderation approval queue.
pub fn contains_external_link(text: &str, own_host: Option<&str>) -> bool {
    let own = own_host.and_then(extract_host).unwrap_or_default();
    let is_external = |candidate: &str| -> bool {
        let Some(host) = extract_host(candidate) else {
            return false;
        };
        if own.is_empty() {
            return true;
        }
        host != own && !host.ends_with(&format!(".{own}"))
    };

    let lower = text.to_ascii_lowercase();
    for needle in ["http://", "https://", "www."] {
        let mut search = lower.as_str();
        while let Some(pos) = search.find(needle) {
            let slice = &search[pos..];
            let end = slice
                .find(|c: char| c.is_whitespace() || matches!(c, ')' | ']' | '>' | '"' | '\''))
                .unwrap_or(slice.len());
            if is_external(&slice[..end]) {
                return true;
            }
            search = &slice[needle.len()..];
        }
    }

    // Markdown links such as [anchor](spam.example/path) without scheme
    let mut rest = lower.as_str();
    while let Some(pos) = rest.find("](") {
        let after = &rest[pos + 2..];
        let end = after.find(')').unwrap_or(after.len());
        let target = after[..end].trim();
        if !target.starts_with('/')
            && !target.starts_with('#')
            && !target.starts_with("mailto:")
            && is_external(target)
        {
            return true;
        }
        rest = &after[end..];
    }

    false
}

#[cfg(test)]
mod tests {
    use super::{
        client_ip_with_trust, constant_time_eq, cookie_name, cookie_secure_flag,
        decode_base64_standard, detect_safe_image_ext, generate_token, is_valid_username,
        password_meets_policy, resolve_short_attachment, save_post_attachment, save_uploaded_logo,
        AttachmentSaveOptions, RateLimiter, MAX_RATE_BUCKETS,
    };
    use axum::http::{HeaderMap, HeaderValue};
    use std::net::SocketAddr;
    use std::time::{Duration, Instant};

    fn base64_encode(data: &[u8]) -> String {
        const TABLE: &[u8; 64] =
            b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
        let mut out = String::new();
        for chunk in data.chunks(3) {
            let b1 = chunk[0] as u32;
            let b2 = *chunk.get(1).unwrap_or(&0) as u32;
            let b3 = *chunk.get(2).unwrap_or(&0) as u32;
            let n = (b1 << 16) | (b2 << 8) | b3;
            out.push(TABLE[(n >> 18) as usize & 63] as char);
            out.push(TABLE[(n >> 12) as usize & 63] as char);
            out.push(if chunk.len() > 1 {
                TABLE[(n >> 6) as usize & 63] as char
            } else {
                '='
            });
            out.push(if chunk.len() > 2 {
                TABLE[n as usize & 63] as char
            } else {
                '='
            });
        }
        out
    }

    #[test]
    fn validates_uploaded_image_magic_bytes_and_rejects_svg() {
        // Minimal 1x1 PNG header bytes in base64
        let png_b64 = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==";
        let bytes = decode_base64_standard(png_b64, 1024 * 1024).expect("valid base64");
        assert_eq!(detect_safe_image_ext(&bytes), Some("png"));
        assert_eq!(
            detect_safe_image_ext(b"<svg><script>alert(1)</script></svg>"),
            None
        );
    }

    #[test]
    fn converts_post_attachments_to_lossy_webp_when_enabled() {
        let png_b64 = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==";
        let dir = std::env::temp_dir().join(format!("neo-attach-{}", generate_token()));
        let data_url = format!("data:image/png;base64,{png_b64}");
        let saved = save_post_attachment(
            &dir,
            &data_url,
            &AttachmentSaveOptions {
                max_bytes: 1024 * 1024,
                convert_webp: true,
                max_dimension: 1920,
            },
        )
        .expect("attachment saved");
        assert!(
            saved.short_url.starts_with("/i/"),
            "expected a short url, got {}",
            saved.short_url
        );
        assert!(
            saved.file_url.contains(".webp"),
            "expected a webp file, got {}",
            saved.file_url
        );
        let filename = saved.file_url.rsplit('/').next().expect("filename");
        let bytes = std::fs::read(dir.join(filename)).expect("saved file");
        assert_eq!(&bytes[0..4], b"RIFF");
        assert_eq!(&bytes[8..12], b"WEBP");
        let short_id = saved.short_url.trim_start_matches("/i/");
        let resolved = resolve_short_attachment(&dir, short_id).expect("short id resolves");
        assert_eq!(resolved.0, filename);
        assert_eq!(resolved.1, "image/webp");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn rejects_post_attachments_over_the_configured_size() {
        let png_b64 = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==";
        let dir = std::env::temp_dir().join(format!("neo-attach-{}", generate_token()));
        let data_url = format!("data:image/png;base64,{png_b64}");
        let error = save_post_attachment(
            &dir,
            &data_url,
            &AttachmentSaveOptions {
                max_bytes: 8,
                convert_webp: false,
                max_dimension: 1920,
            },
        )
        .expect_err("oversized attachment must be rejected");
        assert_eq!(error, "image exceeds max size");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn downscales_post_attachments_to_the_configured_dimension() {
        let mut image = image::RgbaImage::new(40, 20);
        for (x, y, px) in image.enumerate_pixels_mut() {
            *px = image::Rgba([(x * 5) as u8, (y * 10) as u8, 128, 255]);
        }
        let mut png = Vec::new();
        image::DynamicImage::ImageRgba8(image)
            .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
            .expect("png encode");
        let data_url = format!("data:image/png;base64,{}", base64_encode(&png));
        let dir = std::env::temp_dir().join(format!("neo-attach-{}", generate_token()));
        let saved = save_post_attachment(
            &dir,
            &data_url,
            &AttachmentSaveOptions {
                max_bytes: 1024 * 1024,
                convert_webp: true,
                max_dimension: 8,
            },
        )
        .expect("attachment saved");
        let filename = saved.file_url.rsplit('/').next().expect("filename");
        let bytes = std::fs::read(dir.join(filename)).expect("saved file");
        let decoded = image::load_from_memory(&bytes).expect("webp decode");
        assert_eq!(decoded.width(), 8);
        assert_eq!(decoded.height(), 4);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn oversized_images_are_rejected_even_without_webp_conversion() {
        // A JPEG header declares a 90-megapixel canvas without scan data, so
        // the guard must read it from the header and reject it before decoding.
        let mut jpeg = vec![0xFF, 0xD8, 0xFF, 0xC0, 0x00, 0x11, 0x08];
        jpeg.extend_from_slice(&9_000u16.to_be_bytes());
        jpeg.extend_from_slice(&10_000u16.to_be_bytes());
        jpeg.extend_from_slice(&[0x03, 0x01, 0x11, 0x00, 0x02, 0x11, 0x01, 0x03, 0x11, 0x01]);
        jpeg.extend_from_slice(&[0xFF, 0xD9]);
        let data_url = format!("data:image/jpeg;base64,{}", base64_encode(&jpeg));
        let dir = std::env::temp_dir().join(format!("neo-attach-{}", generate_token()));
        let err = save_post_attachment(
            &dir,
            &data_url,
            &AttachmentSaveOptions {
                max_bytes: 4 * 1024 * 1024,
                convert_webp: false,
                max_dimension: 0,
            },
        )
        .expect_err("oversized image must be rejected");
        assert_eq!(err, "image resolution too large");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn short_attachment_ids_reject_path_traversal() {
        let dir = std::env::temp_dir().join(format!("neo-attach-{}", generate_token()));
        std::fs::create_dir_all(&dir).expect("temp dir");
        let png = decode_base64_standard(
            "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==",
            1024 * 1024,
        )
        .expect("png bytes");
        std::fs::write(dir.join("a-abc123XY89.png"), png).expect("seed file");

        assert!(resolve_short_attachment(&dir, "abc123XY89").is_some());
        assert!(resolve_short_attachment(&dir, "../etc").is_none());
        assert!(resolve_short_attachment(&dir, "abc/def").is_none());
        assert!(resolve_short_attachment(&dir, "a").is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn compares_tokens_in_constant_time() {
        assert!(constant_time_eq(b"secret-token-123", b"secret-token-123"));
        assert!(!constant_time_eq(b"secret-token-123", b"secret-token-124"));
        assert!(!constant_time_eq(b"short", b"much-longer"));
    }

    #[test]
    fn password_policy_rejects_common_and_contextual_passwords_but_allows_passphrases() {
        assert!(!password_meets_policy("passwordpassword123!", &[]));
        assert!(!password_meets_policy("ForumName!2026", &["ForumName"]));
        assert!(password_meets_policy("Hawk-River-Lantern-Quartz!37", &[]));
        assert!(!password_meets_policy("short", &[]));
        assert!(!password_meets_policy(&"x".repeat(129), &[]));
    }

    #[test]
    fn password_policy_accepts_64_and_128_byte_passphrases_without_character_rules() {
        let sixty_four = "cedar lantern quartz harbor meadow velvet pebble compass orchard";
        assert_eq!(sixty_four.len(), 64);
        assert!(password_meets_policy(sixty_four, &[]));

        let one_twenty_eight = format!("{sixty_four} {sixty_four}")
            .chars()
            .take(128)
            .collect::<String>();
        assert_eq!(one_twenty_eight.len(), 128);
        assert!(password_meets_policy(&one_twenty_eight, &[]));
        assert!(!password_meets_policy(&format!("{one_twenty_eight}a"), &[]));
    }

    #[test]
    fn secure_cookie_names_use_the_secure_prefix() {
        let name = cookie_name("neoforum_session");
        if cookie_secure_flag().is_empty() {
            assert_eq!(name, "neoforum_session");
        } else {
            assert_eq!(name, "__Secure-neoforum_session");
        }
    }

    #[test]
    fn rate_limiter_blocks_after_limit_and_recovers_after_window() {
        let limiter = RateLimiter::new();
        let start = Instant::now();
        let window = Duration::from_secs(60);

        assert!(limiter
            .check_at("127.0.0.1", "auth", 2, window, start)
            .is_ok());
        assert!(limiter
            .check_at(
                "127.0.0.1",
                "auth",
                2,
                window,
                start + Duration::from_secs(5)
            )
            .is_ok());

        let blocked = limiter.check_at(
            "127.0.0.1",
            "auth",
            2,
            window,
            start + Duration::from_secs(10),
        );
        assert!(blocked.is_err());
        assert!(blocked.unwrap_err() >= 49);

        // Separate scope or IP stays unaffected
        assert!(limiter
            .check_at(
                "127.0.0.1",
                "search",
                2,
                window,
                start + Duration::from_secs(10)
            )
            .is_ok());
        assert!(limiter
            .check_at(
                "10.0.0.2",
                "auth",
                2,
                window,
                start + Duration::from_secs(10)
            )
            .is_ok());

        // Recovers once the first entry ages out of the sliding window
        assert!(limiter
            .check_at(
                "127.0.0.1",
                "auth",
                2,
                window,
                start + Duration::from_secs(61)
            )
            .is_ok());
    }

    #[test]
    fn client_ip_prefers_real_ip_and_rightmost_xff_only_when_proxy_trusted() {
        let peer: SocketAddr = "127.0.0.1:43210".parse().unwrap();
        let mut headers = HeaderMap::new();
        headers.insert(
            "x-forwarded-for",
            HeaderValue::from_static("10.0.0.99, 198.51.100.42"),
        );
        headers.insert("x-real-ip", HeaderValue::from_static("203.0.113.7"));

        assert_eq!(
            client_ip_with_trust(&headers, Some(peer), false),
            "127.0.0.1"
        );
        assert_eq!(
            client_ip_with_trust(&headers, Some(peer), true),
            "203.0.113.7"
        );

        headers.remove("x-real-ip");
        assert_eq!(
            client_ip_with_trust(&headers, Some(peer), true),
            "198.51.100.42"
        );

        headers.insert("x-forwarded-for", HeaderValue::from_static("not-an-ip"));
        assert_eq!(
            client_ip_with_trust(&headers, Some(peer), true),
            "127.0.0.1"
        );
    }

    #[test]
    fn rate_limiter_preserves_long_window_buckets_during_short_window_cleanup() {
        let limiter = RateLimiter::new();
        let start = Instant::now();
        let long_window = Duration::from_secs(900);
        let short_window = Duration::from_secs(60);

        assert!(limiter
            .check_at("victim-ip", "forgot_pw", 1, long_window, start)
            .is_ok());
        assert!(limiter
            .check_at(
                "victim-ip",
                "forgot_pw",
                1,
                long_window,
                start + Duration::from_secs(1)
            )
            .is_err());

        // Trigger cleanup (> 4096 buckets) using a 60s scope at +120s.
        let later = start + Duration::from_secs(120);
        for idx in 0..4100 {
            let key = format!("192.0.2.{}", idx);
            let _ = limiter.check_at(&key, "search", 60, short_window, later);
        }

        // The 900s bucket must still be active at +120s.
        assert!(limiter
            .check_at("victim-ip", "forgot_pw", 1, long_window, later)
            .is_err());
        assert!(limiter.buckets.lock().unwrap().len() <= MAX_RATE_BUCKETS);
    }

    #[test]
    fn username_validation_rejects_homoglyphs_and_invalid_shapes() {
        assert!(is_valid_username("karacocukk"));
        assert!(is_valid_username("a_b-9"));
        assert!(!is_valid_username("ab"));
        assert!(!is_valid_username("_leading"));
        assert!(!is_valid_username("with space"));
        // Cyrillic 'а' (U+0430) homoglyph must be rejected
        assert!(!is_valid_username("k\u{0430}racocukk"));
        assert!(!is_valid_username(&"a".repeat(33)));
    }

    #[test]
    fn uploaded_logo_reencodes_and_strips_trailing_metadata() {
        let mut png = Vec::new();
        let img = image::RgbaImage::from_pixel(4, 4, image::Rgba([12, 34, 56, 255]));
        image::DynamicImage::ImageRgba8(img)
            .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
            .expect("png encode");
        // Append non-pixel trailing bytes that a raw passthrough write would retain.
        png.extend_from_slice(b"GPS_EXIF_SECRET_MARKER");
        let data_url = format!("data:image/png;base64,{}", base64_encode(&png));
        let dir = std::env::temp_dir().join(format!("neo-logo-exif-{}", generate_token()));
        let saved_url = save_uploaded_logo(&dir, &data_url).expect("logo saved");
        assert!(saved_url.starts_with("/static/uploads/forum-logo.png"));
        let stored = std::fs::read(dir.join("forum-logo.png")).expect("read saved logo");
        assert!(
            !stored
                .windows(b"GPS_EXIF_SECRET_MARKER".len())
                .any(|w| w == b"GPS_EXIF_SECRET_MARKER"),
            "uploaded image retained trailing non-pixel bytes"
        );
        let decoded = image::load_from_memory(&stored).expect("valid reencoded png");
        assert_eq!(decoded.width(), 4);
        assert_eq!(decoded.height(), 4);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn external_link_detector_flags_spam_links_and_allows_own_host() {
        use super::contains_external_link;
        assert!(contains_external_link(
            "Check https://luckywinz.dev/bonus now",
            Some("https://getneotiler.com")
        ));
        assert!(contains_external_link(
            "Visit http://www.bydfi.com/trade",
            Some("https://getneotiler.com")
        ));
        assert!(contains_external_link(
            "Try www.casino-example.net",
            Some("getneotiler.com")
        ));
        assert!(contains_external_link(
            "[bonus](evilgetneotiler.com/promo)",
            Some("https://getneotiler.com")
        ));
        assert!(!contains_external_link(
            "See https://getneotiler.com/blog/macos-dock-window-previews/",
            Some("https://getneotiler.com")
        ));
        assert!(!contains_external_link(
            "See [guide](/social/threads/test.1/) or #top",
            Some("https://getneotiler.com")
        ));
        assert!(!contains_external_link(
            "No links here, just macOS 27.3 discussion.",
            Some("https://getneotiler.com")
        ));
    }
}
