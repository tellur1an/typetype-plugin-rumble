//! URL parsing and canonical links for Rumble.

pub const HOST: &str = "rumble.com";

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RumbleTarget {
    Video { url: String },
    Embed { id: String },
    Channel { kind: &'static str, slug: String },
}

pub fn channel_url(kind: &str, slug: &str) -> String {
    format!("https://{HOST}/{kind}/{slug}")
}

pub fn abs_url(raw: &str) -> String {
    let s = raw.trim();
    if s.is_empty() {
        return String::new();
    }
    if s.starts_with("https://") || s.starts_with("http://") {
        s.to_string()
    } else if s.starts_with('/') {
        format!("https://{HOST}{s}")
    } else {
        format!("https://{HOST}/{s}")
    }
}

pub fn resolve_kind(url: &str) -> &'static str {
    match parse_url(url) {
        Some(RumbleTarget::Video { .. } | RumbleTarget::Embed { .. }) => "video",
        Some(RumbleTarget::Channel { .. }) => "channel",
        None => "unknown",
    }
}

pub fn parse_url(raw: &str) -> Option<RumbleTarget> {
    let trimmed = raw.trim();
    let rest = trimmed
        .strip_prefix("https://")
        .or_else(|| trimmed.strip_prefix("http://"))?;

    let (authority, path_and_query) = match rest.find(['/', '?', '#']) {
        Some(idx) => (&rest[..idx], &rest[idx..]),
        None => (rest, ""),
    };

    let host = authority
        .split('@')
        .next_back()
        .unwrap_or(authority)
        .split(':')
        .next()
        .unwrap_or(authority)
        .to_ascii_lowercase();

    if host != HOST && host != "www.rumble.com" {
        return None;
    }

    let path = path_and_query.split(['?', '#']).next().unwrap_or("");
    let segments: Vec<&str> = path.split('/').filter(|s| !s.is_empty()).collect();

    match segments.as_slice() {
        ["embed", id, ..] if is_valid_token(id) => Some(RumbleTarget::Embed { id: (*id).to_string() }),
        ["c", slug, ..] if is_valid_token(slug) => Some(RumbleTarget::Channel {
            kind: "c",
            slug: (*slug).to_string(),
        }),
        ["user", slug, ..] if is_valid_token(slug) => Some(RumbleTarget::Channel {
            kind: "user",
            slug: (*slug).to_string(),
        }),
        [seg] if seg.starts_with('v') && seg.len() >= 4 && seg != &"videos" => Some(RumbleTarget::Video {
            url: format!("https://{HOST}/{seg}"),
        }),
        _ => None,
    }
}

pub fn extract_embed_id(html: &str) -> Option<String> {
    let marker = "rumble.com/embed/";
    let idx = html.find(marker)?;
    let rest = &html[idx + marker.len()..];
    let id: String = rest
        .chars()
        .take_while(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
        .collect();
    if id.is_empty() { None } else { Some(id) }
}

pub fn percent_encode(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for b in input.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(b as char);
        } else {
            out.push('%');
            out.push(hex_digit(b >> 4));
            out.push(hex_digit(b & 0x0f));
        }
    }
    out
}

fn hex_digit(v: u8) -> char {
    match v {
        0..=9 => (b'0' + v) as char,
        _ => (b'A' + (v - 10)) as char,
    }
}

fn is_valid_token(s: &str) -> bool {
    !s.is_empty()
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_video_embed_and_channel_urls() {
        assert_eq!(
            parse_url("https://rumble.com/v7jdtku-bongino-weekend-report.html"),
            Some(RumbleTarget::Video {
                url: "https://rumble.com/v7jdtku-bongino-weekend-report.html".into(),
            })
        );
        assert_eq!(
            parse_url("https://rumble.com/embed/v7h7gnc/"),
            Some(RumbleTarget::Embed { id: "v7h7gnc".into() })
        );
        assert_eq!(
            parse_url("https://www.rumble.com/c/bongino"),
            Some(RumbleTarget::Channel {
                kind: "c",
                slug: "bongino".into(),
            })
        );
        assert_eq!(
            parse_url("https://rumble.com/user/DemoUser/videos"),
            Some(RumbleTarget::Channel {
                kind: "user",
                slug: "DemoUser".into(),
            })
        );
        assert_eq!(parse_url("https://rumble.com/videos"), None);
        assert_eq!(parse_url("https://example.com/c/bongino"), None);
    }

    #[test]
    fn extracts_embed_id_from_oembed_html() {
        let html = r#"<iframe src="https://rumble.com/embed/v7h7gnc/" width="1920"></iframe>"#;
        assert_eq!(extract_embed_id(html), Some("v7h7gnc".into()));
        assert_eq!(extract_embed_id("<div>none</div>"), None);
    }
}
