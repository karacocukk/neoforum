use pulldown_cmark::{html, Options, Parser};
use std::collections::HashSet;

/// Renders GitHub-flavored Markdown into XSS-safe HTML using pulldown-cmark + ammonia.
pub fn render_safe_markdown(input: &str) -> String {
    let mut options = Options::empty();
    options.insert(Options::ENABLE_TABLES);
    options.insert(Options::ENABLE_STRIKETHROUGH);
    options.insert(Options::ENABLE_TASKLISTS);

    let parser = Parser::new_ext(input, options);
    let mut raw_html = String::with_capacity(input.len() + 128);
    html::push_html(&mut raw_html, parser);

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
        .url_schemes(allowed_schemes)
        .link_rel(Some("noopener noreferrer ugc"))
        .clean(&raw_html)
        .to_string();

    enhance_attribution_quotes(&clean)
}

/// Converts sanitized `<blockquote><p><strong>User said:</strong> ...` blocks into
/// structured quote cards with a distinct grey attribution header bar.
fn enhance_attribution_quotes(html: &str) -> String {
    let mut out = String::with_capacity(html.len() + 128);
    let mut rest = html;

    while let Some(bq_start) = rest.find("<blockquote>") {
        out.push_str(&rest[..bq_start]);
        let after_open = &rest[bq_start + "<blockquote>".len()..];
        let Some(bq_end) = after_open.find("</blockquote>") else {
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
                    out.push_str(
                        "<blockquote class=\"nf-quote\"><div class=\"nf-quote-head\"><span>",
                    );
                    out.push_str(heading);
                    out.push_str("</span><span class=\"nf-quote-up\" aria-hidden=\"true\">&#8593;</span></div><div class=\"nf-quote-body\"><p>");
                    out.push_str(body_rest);
                    out.push_str("</div></blockquote>");
                    rest = &after_open[bq_end + "</blockquote>".len()..];
                    continue;
                }
            }
        }

        out.push_str("<blockquote class=\"nf-quote\"><div class=\"nf-quote-body\">");
        out.push_str(inner);
        out.push_str("</div></blockquote>");
        rest = &after_open[bq_end + "</blockquote>".len()..];
    }

    out.push_str(rest);
    out
}

/// Produces a clean plain-text excerpt for HTMX hover previews and search snippets.
pub fn plain_snippet(markdown: &str, max_chars: usize) -> String {
    let html_str = render_safe_markdown(markdown);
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
    let decoded = collapsed
        .replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'");

    if decoded.chars().count() <= max_chars {
        decoded
    } else {
        let cut: String = decoded.chars().take(max_chars).collect();
        format!("{}...", cut.trim_end())
    }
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
    use super::render_safe_markdown;

    #[test]
    fn strips_scripts_and_unsafe_links_while_hardening_external_links() {
        let html = render_safe_markdown(
            "Hello <script>alert(1)</script> [click](javascript:alert(2)) [docs](https://example.com)",
        );
        assert!(!html.contains("<script"));
        assert!(!html.contains("javascript:"));
        assert!(html.contains("href=\"https://example.com\""));
        assert!(html.contains("rel=\"noopener noreferrer ugc\""));
    }
}
