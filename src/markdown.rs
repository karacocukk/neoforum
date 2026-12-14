use pulldown_cmark::{html, CowStr, Event, LinkType, Options, Parser, Tag, TagEnd};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{OnceLock, RwLock};

/// Converts bare `http(s)://` URLs in text events into autolinks without
/// touching code blocks, inline code, existing links, images, or raw HTML.
fn autolink_events<'a>(parser: Parser<'a>) -> Vec<Event<'a>> {
    let mut events = Vec::new();
    let mut pending = String::new();
    let mut in_link = 0usize;
    let mut in_image = 0usize;
    let mut in_code_block = 0usize;
    for event in parser {
        if let Event::Text(text) = &event {
            if in_link == 0 && in_image == 0 && in_code_block == 0 {
                pending.push_str(text);
                continue;
            }
        }
        if !pending.is_empty() {
            push_autolinked_text(&pending, &mut events);
            pending.clear();
        }
        match &event {
            Event::Start(Tag::Link { .. }) => in_link += 1,
            Event::End(TagEnd::Link) => in_link = in_link.saturating_sub(1),
            Event::Start(Tag::Image { .. }) => in_image += 1,
            Event::End(TagEnd::Image) => in_image = in_image.saturating_sub(1),
            Event::Start(Tag::CodeBlock(_)) => in_code_block += 1,
            Event::End(TagEnd::CodeBlock) => in_code_block = in_code_block.saturating_sub(1),
            _ => {}
        }
        events.push(event);
    }
    if !pending.is_empty() {
        push_autolinked_text(&pending, &mut events);
    }
    events
}

fn push_autolinked_text<'a>(text: &str, out: &mut Vec<Event<'a>>) {
    let mut remaining = text;
    while let Some((start, scheme_len)) = find_bare_url(remaining) {
        let (before, candidate) = remaining.split_at(start);
        if !before.is_empty() {
            out.push(Event::Text(CowStr::from(before.to_string())));
        }
        let url_len = bare_url_len(candidate);
        if url_len == 0 {
            out.push(Event::Text(CowStr::from(candidate.to_string())));
            return;
        }
        let (url, rest) = candidate.split_at(url_len);
        if url.len() > scheme_len {
            out.push(Event::Start(Tag::Link {
                link_type: LinkType::Autolink,
                dest_url: CowStr::from(url.to_string()),
                title: CowStr::from(""),
                id: CowStr::from(""),
            }));
            out.push(Event::Text(CowStr::from(url.to_string())));
            out.push(Event::End(TagEnd::Link));
        } else {
            out.push(Event::Text(CowStr::from(url.to_string())));
        }
        remaining = rest;
    }
    if !remaining.is_empty() {
        out.push(Event::Text(CowStr::from(remaining.to_string())));
    }
}

fn find_bare_url(text: &str) -> Option<(usize, usize)> {
    let mut best: Option<(usize, usize)> = None;
    for scheme in ["https://", "http://"] {
        let mut from = 0;
        while let Some(offset) = text[from..].find(scheme) {
            let index = from + offset;
            let boundary_ok = match text[..index].chars().next_back() {
                Some(ch) => !(ch.is_alphanumeric() || matches!(ch, '@' | '/' | '.')),
                None => true,
            };
            if boundary_ok {
                let earlier = match best {
                    None => true,
                    Some((best_index, _)) => index < best_index,
                };
                if earlier {
                    best = Some((index, scheme.len()));
                }
                break;
            }
            from = index + scheme.len();
        }
    }
    best
}

fn bare_url_len(text: &str) -> usize {
    let mut len = 0usize;
    for (index, ch) in text.char_indices() {
        if ch.is_whitespace() || matches!(ch, '<' | '>' | '"' | '`') {
            break;
        }
        len = index + ch.len_utf8();
    }
    loop {
        let current = &text[..len];
        let Some(last) = current.chars().next_back() else {
            break;
        };
        let trim = match last {
            '.' | ',' | ';' | ':' | '!' | '?' | '\'' => true,
            ')' => current.matches('(').count() < current.matches(')').count(),
            ']' => current.matches('[').count() < current.matches(']').count(),
            _ => false,
        };
        if !trim {
            break;
        }
        len -= last.len_utf8();
    }
    len
}

/// Renders GitHub-flavored Markdown into XSS-safe HTML using pulldown-cmark + ammonia.
pub fn render_safe_markdown(input: &str) -> String {
    let mut options = Options::empty();
    options.insert(Options::ENABLE_TABLES);
    options.insert(Options::ENABLE_STRIKETHROUGH);
    options.insert(Options::ENABLE_TASKLISTS);

    let parser = Parser::new_ext(input, options);
    let events = autolink_events(parser);
    let mut raw_html = String::with_capacity(input.len() + 128);
    html::push_html(&mut raw_html, events.into_iter());

    let allowed_schemes: HashSet<&str> = ["http", "https", "mailto"].into_iter().collect();
    let clean = ammonia::Builder::default()
        .add_tags(&[
            "pre",
            "code",
            "table",
            "thead",
            "tbody",
            "tr",
            "th",
            "td",
            "blockquote",
        ])
        .add_tag_attributes("code", &["class"])
        .add_tag_attributes("img", &["width", "height"])
        .url_schemes(allowed_schemes)
        .link_rel(None)
        .clean(&raw_html)
        .to_string();

    let links_and_images = add_link_rel_and_image_dimensions(&clean);
    enhance_attribution_quotes(&links_and_images)
}

/// Removes `ugc` from absolute links whose origin matches the current forum origin.
pub fn adjust_link_rel_for_origin(html: &str, origin: &str) -> String {
    let Some((origin_scheme, origin_authority)) = split_origin(origin) else {
        return add_link_rel_and_image_dimensions(html);
    };
    let prepared = add_link_rel_and_image_dimensions(html);
    let mut out = String::with_capacity(prepared.len());
    let mut rest = prepared.as_str();

    while let Some(start) = rest.find("<a ") {
        out.push_str(&rest[..start]);
        rest = &rest[start..];
        let Some(end) = rest.find('>') else {
            out.push_str(rest);
            return out;
        };
        let mut tag = rest[..=end].to_string();
        rest = &rest[end + 1..];
        if let Some(href) = quoted_attribute(&tag, "href") {
            if is_same_origin(href, origin_scheme, origin_authority) {
                tag = tag
                    .replace(" rel=\"ugc nofollow noopener noreferrer\"", "")
                    .replace(" rel=\"noopener noreferrer ugc\"", "");
            } else if is_external_href(href) {
                if tag.contains(" rel=\"noopener noreferrer ugc\"") {
                    tag = tag.replace(
                        " rel=\"noopener noreferrer ugc\"",
                        " rel=\"ugc nofollow noopener noreferrer\"",
                    );
                } else if !has_tag_attribute(&tag, "rel") {
                    insert_tag_attribute(&mut tag, " rel=\"ugc nofollow noopener noreferrer\"");
                }
            }
        }
        out.push_str(&tag);
    }
    out.push_str(rest);
    out
}

/// Adds the forum mount prefix to local post images and versions migrated asset URLs
/// so a CDN's cached 404 response cannot keep hiding a restored image.
pub fn adjust_content_images_for_base_path(html: &str, base_path: &str, origin: &str) -> String {
    rewrite_post_images(html, base_path, origin, None, false)
}

/// Prepares post images for display: normalizes mount prefix and asset versioning,
/// replaces fallback `640x360` dimensions with real pixel dimensions for local uploads,
/// and promotes the opening post's first image for fast LCP (`fetchpriority="high"`).
pub fn enhance_post_images_for_display(
    html: &str,
    base_path: &str,
    origin: &str,
    uploads_dir: &Path,
    eager_first_image: bool,
) -> String {
    rewrite_post_images(
        html,
        base_path,
        origin,
        Some(uploads_dir),
        eager_first_image,
    )
}

fn rewrite_post_images(
    html: &str,
    base_path: &str,
    origin: &str,
    uploads_dir: Option<&Path>,
    eager_first_image: bool,
) -> String {
    let mut out = String::with_capacity(html.len() + 32);
    let mut rest = html;
    let mut image_index = 0usize;
    while let Some(start) = rest.find("<img ") {
        out.push_str(&rest[..start]);
        rest = &rest[start..];
        let Some(end) = rest.find('>') else {
            out.push_str(rest);
            return out;
        };
        let mut tag = rest[..=end].to_string();
        rest = &rest[end + 1..];
        let mut resolved_src_for_dims: Option<String> = None;
        if let Some(src) = quoted_attribute(&tag, "src").map(str::to_string) {
            let mut resolved_src = src.clone();
            if src.starts_with('/') && !src.starts_with("//") {
                let already_prefixed = base_path.is_empty()
                    || src == base_path
                    || src.strip_prefix(base_path).is_some_and(|suffix| {
                        suffix.starts_with('/')
                            || suffix.starts_with('?')
                            || suffix.starts_with('#')
                    });
                if !already_prefixed {
                    resolved_src = format!("{base_path}{src}");
                }
            }
            resolved_src = version_local_asset_image_url(&resolved_src, base_path, origin);
            if resolved_src != src {
                let needle = format!("src=\"{src}\"");
                let replacement = format!("src=\"{resolved_src}\"");
                if let Some(position) = tag.find(&needle) {
                    tag.replace_range(position..position + needle.len(), &replacement);
                }
            }
            resolved_src_for_dims = Some(resolved_src);
        }
        if let (Some(dir), Some(src)) = (uploads_dir, resolved_src_for_dims.as_deref()) {
            let uses_fallback_dims = quoted_attribute(&tag, "width") == Some("640")
                && quoted_attribute(&tag, "height") == Some("360");
            if uses_fallback_dims {
                if let Some((w, h)) = resolve_local_image_path(src, base_path, origin, dir)
                    .and_then(|path| cached_image_dimensions(&path))
                {
                    if w > 0 && h > 0 {
                        if let Some(pos) = tag.find("width=\"640\"") {
                            tag.replace_range(
                                pos..pos + "width=\"640\"".len(),
                                &format!("width=\"{w}\""),
                            );
                        }
                        if let Some(pos) = tag.find("height=\"360\"") {
                            tag.replace_range(
                                pos..pos + "height=\"360\"".len(),
                                &format!("height=\"{h}\""),
                            );
                        }
                    }
                }
            }
        }
        if eager_first_image && image_index == 0 {
            if let Some(pos) = tag.find(" loading=\"lazy\"") {
                tag.replace_range(pos..pos + " loading=\"lazy\"".len(), "");
            } else if let Some(pos) = tag.find("loading=\"lazy\" ") {
                tag.replace_range(pos..pos + "loading=\"lazy\" ".len(), "");
            }
            if !has_tag_attribute(&tag, "fetchpriority") {
                insert_tag_attribute(&mut tag, " fetchpriority=\"high\"");
            }
        }
        image_index += 1;
        out.push_str(&tag);
    }
    out.push_str(rest);
    out
}

fn image_dim_cache() -> &'static RwLock<HashMap<PathBuf, (u32, u32)>> {
    static CACHE: OnceLock<RwLock<HashMap<PathBuf, (u32, u32)>>> = OnceLock::new();
    CACHE.get_or_init(|| RwLock::new(HashMap::new()))
}

fn cached_image_dimensions(path: &Path) -> Option<(u32, u32)> {
    const MAX_CACHE_ENTRIES: usize = 4096;
    if let Ok(guard) = image_dim_cache().read() {
        if let Some(&dims) = guard.get(path) {
            return Some(dims);
        }
    }
    let dims = image::image_dimensions(path).ok()?;
    if dims.0 == 0 || dims.1 == 0 {
        return None;
    }
    if let Ok(mut guard) = image_dim_cache().write() {
        if guard.len() >= MAX_CACHE_ENTRIES {
            guard.clear();
        }
        guard.insert(path.to_path_buf(), dims);
    }
    Some(dims)
}

fn resolve_local_image_path(
    src: &str,
    base_path: &str,
    origin: &str,
    uploads_dir: &Path,
) -> Option<PathBuf> {
    let raw_path = if src.starts_with('/') && !src.starts_with("//") {
        src
    } else if let Some((origin_scheme, origin_authority)) = split_origin(origin) {
        if !is_same_origin(src, origin_scheme, origin_authority) {
            return None;
        }
        let after_scheme = src
            .split_once("://")
            .map(|(_, r)| r)
            .or_else(|| src.strip_prefix("//"))?;
        let slash_idx = after_scheme.find('/')?;
        &after_scheme[slash_idx..]
    } else {
        return None;
    };

    let clean_path = raw_path.split(['?', '#']).next().unwrap_or_default();
    let unprefixed = if !base_path.is_empty() {
        clean_path
            .strip_prefix(base_path)
            .filter(|rest| rest.starts_with('/'))
            .unwrap_or(clean_path)
    } else {
        clean_path
    };

    if let Some(id) = unprefixed.strip_prefix("/i/") {
        let (filename, _) = crate::security::resolve_short_attachment(uploads_dir, id)?;
        return Some(uploads_dir.join(filename));
    }

    if let Some(name) = unprefixed
        .strip_prefix("/static/uploads/")
        .or_else(|| unprefixed.strip_prefix("/uploads/"))
    {
        if is_safe_single_filename(name) {
            let candidate = uploads_dir.join(name);
            if candidate.is_file() {
                return Some(candidate);
            }
            let legacy = Path::new("static/uploads").join(name);
            if legacy.is_file() {
                return Some(legacy);
            }
        }
        return None;
    }

    if let Some(rel) = unprefixed.strip_prefix("/assets/") {
        if is_safe_relative_asset_path(rel) {
            let candidate = uploads_dir.join("assets").join(rel);
            if candidate.is_file() {
                return Some(candidate);
            }
            let legacy = Path::new("static/assets").join(rel);
            if legacy.is_file() {
                return Some(legacy);
            }
        }
        return None;
    }

    None
}

fn is_safe_single_filename(name: &str) -> bool {
    !name.is_empty()
        && !name.starts_with('.')
        && !name.contains('/')
        && !name.contains('\\')
        && !name.contains("..")
        && !name.contains('\0')
}

fn is_safe_relative_asset_path(rel: &str) -> bool {
    !rel.is_empty()
        && !rel.starts_with('/')
        && !rel.contains('\\')
        && !rel.contains('\0')
        && rel
            .split('/')
            .all(|seg| !seg.is_empty() && seg != "." && seg != "..")
}

/// Adds a stable cache key to same-origin `/assets/` images after their files change routes.
pub fn version_local_asset_image_url(value: &str, base_path: &str, origin: &str) -> String {
    let Some((origin_scheme, origin_authority)) = split_origin(origin) else {
        return value.to_string();
    };
    let is_local = (value.starts_with('/') && !value.starts_with("//"))
        || is_same_origin(value, origin_scheme, origin_authority);
    if !is_local || value.contains("nf_asset_v=") {
        return value.to_string();
    }
    let path_start = if let Some((_, rest)) = value.split_once("://") {
        rest.find('/')
            .map(|index| index + (value.len() - rest.len()))
            .unwrap_or(value.len())
    } else if let Some(rest) = value.strip_prefix("//") {
        rest.find('/').map(|index| index + 2).unwrap_or(value.len())
    } else {
        0
    };
    let path = value[path_start..]
        .split(['?', '#'])
        .next()
        .unwrap_or_default();
    let assets_prefix = if base_path.is_empty() {
        "/assets/".to_string()
    } else {
        format!("{}/assets/", base_path.trim_end_matches('/'))
    };
    if !path.starts_with(&assets_prefix) {
        return value.to_string();
    }

    let fragment_start = value.find('#').unwrap_or(value.len());
    let (before_fragment, fragment) = value.split_at(fragment_start);
    let separator = if before_fragment.contains('?') {
        '&'
    } else {
        '?'
    };
    format!("{before_fragment}{separator}nf_asset_v=1{fragment}")
}

fn split_origin(value: &str) -> Option<(&str, &str)> {
    let (scheme, rest) = value.trim().split_once("://")?;
    let authority = rest.split(['/', '?', '#']).next()?;
    if authority.is_empty() {
        None
    } else {
        Some((scheme, authority))
    }
}

fn is_same_origin(href: &str, origin_scheme: &str, origin_authority: &str) -> bool {
    if let Some((scheme, authority)) = split_origin(href) {
        return scheme.eq_ignore_ascii_case(origin_scheme)
            && authority.eq_ignore_ascii_case(origin_authority);
    }
    if let Some(authority_path) = href.strip_prefix("//") {
        let authority = authority_path
            .split(['/', '?', '#'])
            .next()
            .unwrap_or_default();
        return authority.eq_ignore_ascii_case(origin_authority);
    }
    false
}

fn is_external_href(href: &str) -> bool {
    let href = href.trim_start().to_ascii_lowercase();
    href.starts_with("http://") || href.starts_with("https://") || href.starts_with("//")
}

fn add_link_rel_and_image_dimensions(html: &str) -> String {
    let mut out = String::with_capacity(html.len() + 64);
    let mut rest = html;

    while let Some(start) = rest.find('<') {
        out.push_str(&rest[..start]);
        rest = &rest[start..];

        let is_link = rest.starts_with("<a ");
        let is_image = rest.starts_with("<img ");
        if !is_link && !is_image {
            out.push('<');
            rest = &rest[1..];
            continue;
        }

        let Some(end) = rest.find('>') else {
            out.push_str(rest);
            return out;
        };
        let mut tag = rest[..=end].to_string();
        rest = &rest[end + 1..];

        if is_link {
            if let Some(href) = quoted_attribute(&tag, "href") {
                if is_external_href(href) && !has_tag_attribute(&tag, "rel") {
                    insert_tag_attribute(&mut tag, " rel=\"ugc nofollow noopener noreferrer\"");
                }
            }
        } else {
            if !has_tag_attribute(&tag, "loading") {
                insert_tag_attribute(&mut tag, " loading=\"lazy\"");
            }
            if !has_tag_attribute(&tag, "width") {
                insert_tag_attribute(&mut tag, " width=\"640\"");
            }
            if !has_tag_attribute(&tag, "height") {
                insert_tag_attribute(&mut tag, " height=\"360\"");
            }
        }
        out.push_str(&tag);
    }

    out.push_str(rest);
    out
}

fn insert_tag_attribute(tag: &mut String, attribute: &str) {
    let insert_at = if tag.ends_with("/>") {
        tag.len() - 2
    } else {
        tag.len() - 1
    };
    tag.insert_str(insert_at, attribute);
}

fn has_tag_attribute(tag: &str, name: &str) -> bool {
    let inner = tag
        .trim_start_matches('<')
        .trim_end_matches('>')
        .trim_end_matches('/');
    let Some((_, mut rest)) = inner.split_once(char::is_whitespace) else {
        return false;
    };
    while !rest.is_empty() {
        rest = rest.trim_start();
        if rest.is_empty() {
            break;
        }
        let name_end = rest
            .find(|c: char| c.is_whitespace() || c == '=')
            .unwrap_or(rest.len());
        let attr_name = &rest[..name_end];
        let matched = attr_name.eq_ignore_ascii_case(name);
        rest = rest[name_end..].trim_start();
        if let Some(after_eq) = rest.strip_prefix('=') {
            let after_eq = after_eq.trim_start();
            if let Some(quoted) = after_eq.strip_prefix('"') {
                rest = quoted.split_once('"').map(|(_, r)| r).unwrap_or("");
            } else if let Some(quoted) = after_eq.strip_prefix('\'') {
                rest = quoted.split_once('\'').map(|(_, r)| r).unwrap_or("");
            } else {
                rest = after_eq
                    .find(char::is_whitespace)
                    .map(|idx| &after_eq[idx..])
                    .unwrap_or("");
            }
        }
        if matched {
            return true;
        }
    }
    false
}

fn quoted_attribute<'a>(tag: &'a str, name: &str) -> Option<&'a str> {
    let inner = tag
        .trim_start_matches('<')
        .trim_end_matches('>')
        .trim_end_matches('/');
    let (_, mut rest) = inner.split_once(char::is_whitespace)?;
    while !rest.is_empty() {
        rest = rest.trim_start();
        if rest.is_empty() {
            break;
        }
        let name_end = rest
            .find(|c: char| c.is_whitespace() || c == '=')
            .unwrap_or(rest.len());
        let attr_name = &rest[..name_end];
        let matched = attr_name.eq_ignore_ascii_case(name);
        rest = rest[name_end..].trim_start();
        if let Some(after_eq) = rest.strip_prefix('=') {
            let after_eq = after_eq.trim_start();
            if let Some(quoted) = after_eq.strip_prefix('"') {
                let (val, remainder) = quoted.split_once('"')?;
                if matched {
                    return Some(val);
                }
                rest = remainder;
            } else if let Some(quoted) = after_eq.strip_prefix('\'') {
                let (val, remainder) = quoted.split_once('\'')?;
                if matched {
                    return Some(val);
                }
                rest = remainder;
            } else {
                let end = after_eq.find(char::is_whitespace).unwrap_or(after_eq.len());
                if matched {
                    return Some(&after_eq[..end]);
                }
                rest = &after_eq[end..];
            }
        }
    }
    None
}

fn find_matching_blockquote_end(s: &str) -> Option<usize> {
    let mut depth = 1usize;
    let mut pos = 0usize;
    while pos < s.len() {
        let next_open = s[pos..].find("<blockquote>").map(|i| pos + i);
        let next_close = s[pos..].find("</blockquote>").map(|i| pos + i);
        match (next_open, next_close) {
            (Some(o), Some(c)) if o < c => {
                depth += 1;
                pos = o + "<blockquote>".len();
            }
            (_, Some(c)) => {
                depth -= 1;
                if depth == 0 {
                    return Some(c);
                }
                pos = c + "</blockquote>".len();
            }
            _ => return None,
        }
    }
    None
}

/// Converts sanitized `<blockquote><p><strong>User said:</strong> ...` blocks into
/// structured quote cards with a distinct grey attribution header bar.
fn enhance_attribution_quotes(html: &str) -> String {
    let mut out = String::with_capacity(html.len() + 128);
    let mut rest = html;

    while let Some(bq_start) = rest.find("<blockquote>") {
        out.push_str(&rest[..bq_start]);
        let after_open = &rest[bq_start + "<blockquote>".len()..];
        let Some(bq_end) = find_matching_blockquote_end(after_open) else {
            out.push_str("<blockquote>");
            rest = after_open;
            break;
        };
        let inner = &after_open[..bq_end];
        let trimmed = inner.trim();

        if let Some(after_p) = trimmed.strip_prefix("<p><strong>") {
            if let Some(strong_end) = after_p.find("</strong>") {
                let heading = &after_p[..strong_end];
                if heading.ends_with("said:") {
                    let body_rest = after_p[strong_end + "</strong>".len()..].trim_start();
                    let body_rest = body_rest
                        .strip_prefix("<br>")
                        .or_else(|| body_rest.strip_prefix("<br/>"))
                        .or_else(|| body_rest.strip_prefix("<br />"))
                        .unwrap_or(body_rest)
                        .trim_start();
                    let nested_body = enhance_attribution_quotes(body_rest);
                    out.push_str(
                        "<blockquote class=\"nf-quote\" data-nosnippet><div class=\"nf-quote-head\"><span>",
                    );
                    out.push_str(heading);
                    out.push_str("</span><span class=\"nf-quote-up\" aria-hidden=\"true\">&#8593;</span></div><div class=\"nf-quote-body\"><p>");
                    out.push_str(&nested_body);
                    out.push_str("</div></blockquote>");
                    rest = &after_open[bq_end + "</blockquote>".len()..];
                    continue;
                }
            }
        }

        let nested_inner = enhance_attribution_quotes(inner);
        out.push_str("<blockquote class=\"nf-quote\" data-nosnippet><div class=\"nf-quote-body\">");
        out.push_str(&nested_inner);
        out.push_str("</div></blockquote>");
        rest = &after_open[bq_end + "</blockquote>".len()..];
    }

    out.push_str(rest);
    out
}

/// Truncates already-decoded plain text at a word boundary without re-parsing Markdown.
pub fn truncate_plain_text(decoded: &str, max_chars: usize) -> String {
    if decoded.chars().count() <= max_chars {
        decoded.to_string()
    } else {
        let content_limit = max_chars.saturating_sub(3);
        let cut: String = decoded.chars().take(content_limit).collect();
        let cut = cut
            .rfind(char::is_whitespace)
            .filter(|index| *index > content_limit / 2)
            .map(|index| &cut[..index])
            .unwrap_or(&cut);
        format!("{}...", cut.trim_end())
    }
}

/// Produces a clean plain-text excerpt for HTMX hover previews and search snippets.
pub fn plain_snippet(markdown: &str, max_chars: usize) -> String {
    truncate_plain_text(&plain_text(markdown), max_chars)
}

/// Converts Markdown content to collapsed, decoded plain text without truncating it.
pub fn plain_text(markdown: &str) -> String {
    html_to_plain_text(&render_safe_markdown(markdown))
}

/// Converts rendered post HTML to plain text suitable for structured data and meta descriptions,
/// omitting quoted reply blocks (`<blockquote>`) and filename-like image alt attributes.
pub fn schema_plain_text_from_html(html: &str) -> String {
    html_to_plain_text(&strip_quote_blocks(html))
}

fn html_to_plain_text(html: &str) -> String {
    let html_str = image_alt_text_in_text(html).replace(
        "<span class=\"nf-quote-up\" aria-hidden=\"true\">&#8593;</span>",
        "",
    );
    let mut out = String::with_capacity(html_str.len());
    let mut in_tag = false;
    for ch in html_str.chars() {
        match ch {
            '<' => {
                in_tag = true;
                out.push(' ');
            }
            '>' => in_tag = false,
            _ if !in_tag => out.push(ch),
            _ => {}
        }
    }
    let collapsed = out.split_whitespace().collect::<Vec<_>>().join(" ");
    collapsed
        .replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&nbsp;", " ")
        .replace("&#8593;", "")
}

/// Removes top-level and nested `<blockquote>...</blockquote>` regions from sanitized HTML.
pub(crate) fn strip_quote_blocks(html: &str) -> String {
    let mut out = String::with_capacity(html.len());
    let mut rest = html;

    while let Some(start) = find_blockquote_open(rest) {
        out.push_str(&rest[..start]);
        let after_start = &rest[start..];
        let Some(tag_end) = after_start.find('>') else {
            return out;
        };
        let after_open = &after_start[tag_end + 1..];
        let Some(close_pos) = find_matching_any_blockquote_end(after_open) else {
            return out;
        };
        out.push(' ');
        rest = &after_open[close_pos + "</blockquote>".len()..];
    }

    out.push_str(rest);
    out
}

fn find_blockquote_open(s: &str) -> Option<usize> {
    let mut search_from = 0usize;
    while let Some(rel) = s[search_from..].find("<blockquote") {
        let idx = search_from + rel;
        let next = s.as_bytes().get(idx + "<blockquote".len()).copied();
        if matches!(next, Some(b'>' | b' ' | b'\t' | b'\n' | b'\r')) {
            return Some(idx);
        }
        search_from = idx + "<blockquote".len();
    }
    None
}

fn find_matching_any_blockquote_end(s: &str) -> Option<usize> {
    let mut depth = 1usize;
    let mut pos = 0usize;
    while pos < s.len() {
        let next_open = find_blockquote_open(&s[pos..]).map(|i| pos + i);
        let next_close = s[pos..].find("</blockquote>").map(|i| pos + i);
        match (next_open, next_close) {
            (Some(o), Some(c)) if o < c => {
                let tag_end = s[o..].find('>')? + o;
                depth += 1;
                pos = tag_end + 1;
            }
            (_, Some(c)) => {
                depth -= 1;
                if depth == 0 {
                    return Some(c);
                }
                pos = c + "</blockquote>".len();
            }
            _ => return None,
        }
    }
    None
}

fn is_filename_image_alt(alt: &str) -> bool {
    let trimmed = alt.trim();
    let Some((stem, ext)) = trimmed.rsplit_once('.') else {
        return false;
    };
    if stem.trim().is_empty() {
        return false;
    }
    matches!(
        ext.to_ascii_lowercase().as_str(),
        "png" | "jpg" | "jpeg" | "webp" | "gif" | "avif" | "heic" | "heif" | "bmp" | "svg"
    )
}

fn image_alt_text_in_text(html: &str) -> String {
    let mut out = String::with_capacity(html.len());
    let mut rest = html;
    while let Some(start) = rest.find("<img ") {
        out.push_str(&rest[..start]);
        rest = &rest[start..];
        let Some(end) = rest.find('>') else {
            out.push_str(rest);
            return out;
        };
        let tag = &rest[..=end];
        if let Some(alt) = quoted_attribute(tag, "alt") {
            if !is_filename_image_alt(alt) {
                out.push_str(alt);
                out.push(' ');
            }
        }
        rest = &rest[end + 1..];
    }
    out.push_str(rest);
    out
}

/// Converts a thread title into a clean ASCII URL slug.
pub fn slugify(title: &str) -> String {
    let mut slug = String::new();
    let mut last_dash = false;
    for ch in title.to_lowercase().chars() {
        let mapped = match ch {
            'ç' => 'c',
            'ğ' => 'g',
            'ı' => 'i',
            'ö' => 'o',
            'ş' => 's',
            'ü' => 'u',
            c if c.is_ascii_alphanumeric() => c,
            _ => '-',
        };
        if mapped == '-' {
            if !last_dash && !slug.is_empty() {
                slug.push('-');
                last_dash = true;
            }
        } else {
            slug.push(mapped);
            last_dash = false;
        }
    }
    let trimmed = slug.trim_matches('-');
    if trimmed.is_empty() {
        "discussion".to_string()
    } else {
        trimmed
            .chars()
            .take(72)
            .collect::<String>()
            .trim_end_matches('-')
            .to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::{adjust_link_rel_for_origin, plain_snippet, plain_text, render_safe_markdown};

    #[test]
    fn strips_scripts_and_unsafe_links_while_hardening_external_links() {
        let html = render_safe_markdown(
            "Hello <script>alert(1)</script> [click](javascript:alert(2)) [docs](https://example.com) [local](/local)",
        );
        assert!(!html.contains("<script"));
        assert!(!html.contains("javascript:"));
        assert!(html.contains("href=\"https://example.com\""));
        assert!(html.contains("rel=\"ugc nofollow noopener noreferrer\""));
        assert!(html.contains("href=\"/local\""));
        assert!(!html.contains("href=\"/local\" rel="));
    }

    #[test]
    fn adds_lazy_image_dimensions_and_keeps_known_dimensions() {
        let html = render_safe_markdown(
            "![default](/image.png)\n\n<img src=\"/known.png\" width=\"800\" height=\"600\">",
        );
        assert!(html.contains("loading=\"lazy\""));
        assert!(html.contains("width=\"640\""));
        assert!(html.contains("height=\"360\""));
        assert!(html.contains("src=\"/known.png\" width=\"800\" height=\"600\" loading=\"lazy\""));
    }

    #[test]
    fn removes_user_content_rel_from_same_origin_absolute_links() {
        let html = render_safe_markdown(
            "[internal](https://forum.example.test/path) [external](https://elsewhere.test/path)",
        );
        let html = adjust_link_rel_for_origin(&html, "https://forum.example.test/social");
        assert!(html.contains("href=\"https://forum.example.test/path\""));
        assert!(!html.contains("href=\"https://forum.example.test/path\" rel="));
        assert!(html.contains("rel=\"ugc nofollow noopener noreferrer\""));
    }

    #[test]
    fn plain_text_strips_markdown_and_truncates_at_word_boundary_space() {
        assert_eq!(plain_snippet("**Hello**  forum", 10), "Hello...");
        assert_eq!(plain_snippet("A short title", 5), "A...");
    }

    #[test]
    fn plain_text_omits_decorative_quote_arrow_entity() {
        let quoted = "> **karacocukk said:**\n> First line\n\nReply body";
        let html = render_safe_markdown(quoted);
        assert!(html.contains("<blockquote class=\"nf-quote\" data-nosnippet>"));
        let text = plain_text(quoted);
        assert!(!text.contains("&#8593;"));
        assert!(text.contains("karacocukk said:"));
        assert!(text.contains("First line"));
        assert!(text.contains("Reply body"));
    }

    #[test]
    fn autolinks_bare_urls_and_trims_trailing_punctuation() {
        let html = render_safe_markdown(
            "See https://getneotiler.com/#pricing and https://example.com/a_(b).",
        );
        assert!(html.contains("href=\"https://getneotiler.com/#pricing\""));
        assert!(html.contains(">https://getneotiler.com/#pricing</a>"));
        assert!(
            html.contains("href=\"https://example.com/a_(b)\""),
            "balanced parentheses href missing: {html}"
        );
        assert!(html.contains(">https://example.com/a_(b)</a>."));
    }

    #[test]
    fn does_not_autolink_code_or_existing_links() {
        let html = render_safe_markdown(
            "`https://code.example` and [docs](https://docs.example) and <https://angle.example>",
        );
        assert!(html.contains("<code>https://code.example</code>"));
        assert_eq!(html.matches("href=\"https://docs.example\"").count(), 1);
        assert_eq!(html.matches("href=\"https://angle.example\"").count(), 1);
        assert!(!html.contains("href=\"https://code.example\""));
        let fenced = render_safe_markdown("```\nhttps://fenced.example\n```");
        assert!(!fenced.contains("href=\"https://fenced.example\""));
    }

    #[test]
    fn external_link_rel_cannot_be_bypassed_via_title_attribute() {
        let html = render_safe_markdown("[spam](https://evil.example \" rel=x\")");
        assert!(
            html.contains("rel=\"ugc nofollow noopener noreferrer\""),
            "expected hardened rel attribute, got: {html}"
        );
        let origin_adjusted = adjust_link_rel_for_origin(&html, "https://forum.example");
        assert!(origin_adjusted.contains("rel=\"ugc nofollow noopener noreferrer\""));
    }

    #[test]
    fn nested_blockquotes_produce_balanced_html() {
        let md = "> **alice said:**\n> Outer text\n>\n>> Inner nested quote\n>\n> After inner";
        let html = render_safe_markdown(md);
        assert_eq!(
            html.matches("<blockquote").count(),
            html.matches("</blockquote>").count(),
            "unbalanced blockquote tags: {html}"
        );
        assert_eq!(html.matches("<blockquote").count(), 2);
        assert!(html.contains("Inner nested quote"));
        assert!(html.contains("After inner"));
    }

    #[test]
    fn plain_text_omits_filename_image_alt_but_keeps_descriptive_alt() {
        let md = "Thanks for the feedback ![Ekran Resmi 2026-12-12 10.52.14.png](/social/i/abc) and ![IMG_1234.JPG](/uploads/a.jpg) plus ![window tiling demo](/uploads/demo.webp)";
        let text = plain_text(md);
        assert_eq!(text, "Thanks for the feedback and plus window tiling demo");
        assert!(!text.contains("Ekran Resmi"));
        assert!(!text.contains("IMG_1234"));
    }

    #[test]
    fn schema_plain_text_strips_quoted_blocks_and_filename_alts() {
        let md = "> **karacocukk said:**\n> Quoted OP line\n>\n>> Nested quote\n\nActual reply text ![Screenshot 2026.PNG](/social/i/xyz)";
        let html = render_safe_markdown(md);
        let text = super::schema_plain_text_from_html(&html);
        assert_eq!(text, "Actual reply text");
    }

    #[test]
    fn enhance_post_images_resolves_real_dimensions_and_promotes_first_image() {
        let dir = std::env::temp_dir().join(format!(
            "neoforum_md_img_{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let img = image::RgbaImage::from_pixel(120, 200, image::Rgba([20, 40, 80, 255]));
        img.save(dir.join("a-portrait1.png")).unwrap();

        let rendered = render_safe_markdown(
            "![portrait](/i/portrait1)\n\n![fallback](/uploads/not-on-disk.png)",
        );
        let enhanced = super::enhance_post_images_for_display(
            &rendered,
            "/social",
            "https://example.test",
            &dir,
            true,
        );
        let _ = std::fs::remove_dir_all(&dir);

        assert!(enhanced.contains("src=\"/social/i/portrait1\""));
        assert!(enhanced.contains("width=\"120\""));
        assert!(enhanced.contains("height=\"200\""));
        assert!(enhanced.contains("fetchpriority=\"high\""));
        // Second image keeps fallback dimensions and lazy loading.
        assert!(enhanced.contains("src=\"/social/uploads/not-on-disk.png\""));
        assert!(enhanced.contains("width=\"640\""));
        assert!(enhanced.contains("height=\"360\""));
        assert_eq!(enhanced.matches("loading=\"lazy\"").count(), 1);
    }
}
