pub mod db;
pub mod i18n;
pub mod mail;
pub mod markdown;
pub mod models;
pub mod ops;
pub mod permissions;
pub mod security;
pub mod web;

pub use web::context::AppState;
pub use web::routes::build_router;

/// Normalizes an optional mount path such as `"social"` or `"/social/"` into `""` (root) or `"/social"`.
pub fn normalize_base_path(raw: &str) -> String {
    let trimmed = raw.trim().trim_matches('/');
    if trimmed.is_empty()
        || trimmed
            .chars()
            .any(|c| c.is_control() || c.is_whitespace() || c == '?' || c == '#')
    {
        return String::new();
    }
    format!("/{trimmed}")
}

/// Prefixes a root-relative path with `base_path`, leaving external URLs and already-prefixed paths untouched.
pub fn prefix_url(base_path: &str, path: &str) -> String {
    if path.is_empty() {
        return if base_path.is_empty() {
            "/".into()
        } else {
            format!("{base_path}/")
        };
    }
    if path.starts_with("http://")
        || path.starts_with("https://")
        || path.starts_with("data:")
        || path.starts_with("mailto:")
        || path.starts_with('#')
    {
        return path.to_string();
    }
    if base_path.is_empty() {
        return if path.starts_with('/') {
            path.to_string()
        } else {
            format!("/{path}")
        };
    }
    let normalized_path = if path.starts_with('/') {
        path.to_string()
    } else {
        format!("/{path}")
    };
    if normalized_path == base_path
        || normalized_path
            .strip_prefix(base_path)
            .is_some_and(|rest| rest.starts_with('/') || rest.starts_with('?'))
    {
        normalized_path
    } else {
        format!("{base_path}{normalized_path}")
    }
}

#[cfg(test)]
mod url_tests {
    use super::{normalize_base_path, prefix_url};

    #[test]
    fn normalizes_and_prefixes_subpath_urls() {
        assert_eq!(normalize_base_path(""), "");
        assert_eq!(normalize_base_path("/"), "");
        assert_eq!(normalize_base_path("social/"), "/social");
        assert_eq!(normalize_base_path("/social"), "/social");
        assert_eq!(normalize_base_path("/a/b/"), "/a/b");

        assert_eq!(prefix_url("", "/forums"), "/forums");
        assert_eq!(prefix_url("/social", "/"), "/social/");
        assert_eq!(prefix_url("/social", "/forums"), "/social/forums");
        assert_eq!(prefix_url("/social", "/social/forums"), "/social/forums");
        assert_eq!(
            prefix_url("/social", "https://getneotiler.com"),
            "https://getneotiler.com"
        );
    }
}
