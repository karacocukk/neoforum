use axum::{
    extract::Request,
    http::{header, HeaderMap, HeaderValue, StatusCode},
    middleware::Next,
    response::{IntoResponse, Response},
};
use rand::{distr::Alphanumeric, RngExt};
use std::{
    collections::{HashMap, VecDeque},
    net::SocketAddr,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

pub const AUTH_CSRF_COOKIE: &str = "neoforum_auth_csrf";

const CSP_HEADER_VALUE: &str = "default-src 'self'; script-src 'self' 'unsafe-inline' https://unpkg.com; style-src 'self' 'unsafe-inline'; img-src 'self' https: data:; font-src 'self'; connect-src 'self'; frame-ancestors 'none'; base-uri 'self'; form-action 'self'";

pub fn cookie_secure_flag() -> &'static str {
    if std::env::var("NEOFORUM_COOKIE_SECURE").as_deref() == Ok("1") {
        "; Secure"
    } else {
        ""
    }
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

pub fn pre_auth_csrf_token(headers: &HeaderMap) -> String {
    cookie_value(headers, AUTH_CSRF_COOKIE)
        .filter(|t| t.len() >= 32 && t.bytes().all(|b| b.is_ascii_alphanumeric()))
        .unwrap_or_else(generate_token)
}

pub fn attach_pre_auth_csrf_cookie(mut response: Response, token: &str) -> Response {
    let secure = cookie_secure_flag();
    let value = format!(
        "{AUTH_CSRF_COOKIE}={token}; Path=/; HttpOnly; SameSite=Strict; Max-Age=3600{secure}"
    );
    if let Ok(val) = HeaderValue::from_str(&value) {
        response.headers_mut().append(header::SET_COOKIE, val);
    }
    response
}

pub fn clear_pre_auth_csrf_cookie(mut response: Response) -> Response {
    let secure = cookie_secure_flag();
    let value =
        format!("{AUTH_CSRF_COOKIE}=; Path=/; HttpOnly; SameSite=Strict; Max-Age=0{secure}");
    if let Ok(val) = HeaderValue::from_str(&value) {
        response.headers_mut().append(header::SET_COOKIE, val);
    }
    response
}

pub fn verify_pre_auth_csrf(headers: &HeaderMap, submitted: &str) -> bool {
    if submitted.is_empty() {
        return false;
    }
    match cookie_value(headers, AUTH_CSRF_COOKIE) {
        Some(cookie) if !cookie.is_empty() => {
            constant_time_eq(cookie.as_bytes(), submitted.as_bytes())
        }
        _ => false,
    }
}

pub fn client_ip(headers: &HeaderMap, peer: Option<SocketAddr>) -> String {
    if trust_proxy_enabled() {
        if let Some(xff) = headers
            .get("x-forwarded-for")
            .and_then(|v| v.to_str().ok())
            .and_then(|s| s.split(',').next())
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            return xff.to_string();
        }
        if let Some(real_ip) = headers
            .get("x-real-ip")
            .and_then(|v| v.to_str().ok())
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            return real_ip.to_string();
        }
    }
    peer.map(|addr| addr.ip().to_string())
        .unwrap_or_else(|| "unknown".into())
}

pub async fn security_headers_middleware(req: Request, next: Next) -> Response {
    let mut res = next.run(req).await;
    let headers = res.headers_mut();
    headers.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    headers.insert(header::X_FRAME_OPTIONS, HeaderValue::from_static("DENY"));
    headers.insert(
        header::REFERRER_POLICY,
        HeaderValue::from_static("strict-origin-when-cross-origin"),
    );
    headers.insert(
        header::HeaderName::from_static("permissions-policy"),
        HeaderValue::from_static("camera=(), microphone=(), geolocation=()"),
    );
    headers.insert(
        header::CONTENT_SECURITY_POLICY,
        HeaderValue::from_static(CSP_HEADER_VALUE),
    );
    if !cookie_secure_flag().is_empty() {
        headers.insert(
            header::STRICT_TRANSPORT_SECURITY,
            HeaderValue::from_static("max-age=31536000; includeSubDomains"),
        );
    }
    res
}

type RateBuckets = HashMap<(String, &'static str), VecDeque<Instant>>;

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
            map.retain(|_, entries| {
                while let Some(&front) = entries.front() {
                    if now.saturating_duration_since(front) >= window {
                        entries.pop_front();
                    } else {
                        break;
                    }
                }
                !entries.is_empty()
            });
        }
        let entries = map.entry((key.to_string(), scope)).or_default();
        while let Some(&front) = entries.front() {
            if now.saturating_duration_since(front) >= window {
                entries.pop_front();
            } else {
                break;
            }
        }
        if entries.len() >= max_requests {
            let oldest = entries.front().copied().unwrap_or(now);
            let remaining = window.saturating_sub(now.saturating_duration_since(oldest));
            return Err(remaining.as_secs().max(1));
        }
        entries.push_back(now);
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

#[cfg(test)]
mod tests {
    use super::{constant_time_eq, RateLimiter};
    use std::time::{Duration, Instant};

    #[test]
    fn compares_tokens_in_constant_time() {
        assert!(constant_time_eq(b"secret-token-123", b"secret-token-123"));
        assert!(!constant_time_eq(b"secret-token-123", b"secret-token-124"));
        assert!(!constant_time_eq(b"short", b"much-longer"));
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
}
