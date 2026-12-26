//! Rumble service implementation for TypeType.

use crate::api::{
    AutocompleteEnvelope, EmbedJsResponse, MediaSearchData, MediaSearchEnvelope, OEmbedResponse, SearchVideo,
    parse_timestamp,
};
use crate::links::{
    HOST, RumbleTarget, abs_url, channel_url, extract_embed_id, parse_url, percent_encode, resolve_kind,
};
use crate::protocol::{
    BAD_INPUT, Channel, ChannelItem, NOT_FOUND, Report, SearchPage, StreamFile, Streams, Subtitle, UNAVAILABLE, Video,
    VideoItem,
};
use std::collections::HashSet;

const BATCH_TIMEOUT_MS: u32 = 6_000;

pub trait Http {
    fn get(&self, url: &str) -> Result<String, Report>;
    fn get_all(&self, urls: &[String], timeout_ms: u32) -> Vec<Result<String, Report>>;
}

pub struct Service<H> {
    pub http: H,
}

impl<H: Http> Service<H> {
    pub fn resolve(&self, url: &str) -> &'static str {
        resolve_kind(url)
    }

    pub fn trending(&self, page: &str) -> Result<SearchPage, Report> {
        let number = page_number(page)?;
        let url = if number == 1 {
            format!("https://{HOST}/browse/live")
        } else {
            format!("https://{HOST}/browse/live?page={number}")
        };
        let result = self
            .http
            .get_all(&[url], 3500)
            .pop()
            .ok_or_else(|| Report::new(UNAVAILABLE, "missing live directory"))?;
        match result {
            Ok(body) => {
                let items = live_cards(&body);
                if !items.is_empty() || number > 1 {
                    let mut page = SearchPage {
                        items,
                        ..Default::default()
                    };
                    if !page.items.is_empty() && body.contains(&format!("href=\"/browse/live?page={}\"", number + 1)) {
                        page.next_page = (number + 1).to_string();
                    }
                    return Ok(page);
                }
            }
            Err(e) if number > 1 => return Err(e),
            Err(_) => {}
        }

        // Older directory layouts may not contain live cards.
        let urls = vec![
            format!("https://{HOST}/service.php?api=7&name=media.search&q=live&sort=date"),
            format!("https://{HOST}/service.php?api=7&name=media.search&q=live&sort=views"),
        ];
        let mut live_items = Vec::new();
        let mut fallback_items = Vec::new();
        let mut seen = HashSet::new();
        let mut last_err = None;

        for (req_url, resp) in urls.iter().zip(self.http.get_all(&urls, BATCH_TIMEOUT_MS)) {
            match resp {
                Ok(text) => {
                    if let Ok(env) = decode::<MediaSearchEnvelope>(req_url, &text) {
                        for v in env.data.items {
                            if !(v.object_type.is_empty() || v.object_type == "video") || v.url.is_empty() {
                                continue;
                            }
                            let item = map_search_video(v);
                            if seen.insert(item.url.clone()) {
                                if item.is_live {
                                    live_items.push(item);
                                } else {
                                    fallback_items.push(item);
                                }
                            }
                        }
                    }
                }
                Err(e) => last_err = Some(e),
            }
        }

        if live_items.is_empty() && fallback_items.is_empty() {
            if let Some(err) = last_err {
                return Err(err);
            }
            return Ok(SearchPage::default());
        }

        live_items.sort_by(|a, b| {
            b.view_count
                .cmp(&a.view_count)
                .then_with(|| b.published_at.cmp(&a.published_at))
        });

        let items = if !live_items.is_empty() {
            live_items
        } else {
            fallback_items
        };

        Ok(SearchPage {
            channels: Vec::new(),
            items,
            next_page: String::new(),
        })
    }

    pub fn search(&self, query: &str, page: &str) -> Result<SearchPage, Report> {
        let query = query.trim();
        if query.is_empty() {
            return Err(Report::new(BAD_INPUT, "empty query"));
        }
        let offset = if page.is_empty() {
            0
        } else {
            page.parse::<u32>()
                .ok()
                .filter(|n| *n > 0)
                .ok_or_else(|| Report::new(BAD_INPUT, "invalid search offset"))?
        };
        let mut url = format!(
            "https://{HOST}/service.php?api=7&name=media.search&q={}",
            percent_encode(query)
        );
        if offset > 0 {
            url.push_str(&format!("&offset={offset}"));
        }
        let mut urls = vec![url.clone()];
        if offset == 0 {
            urls.push(autocomplete_url(query));
        }
        let mut results = self.http.get_all(&urls, BATCH_TIMEOUT_MS).into_iter();
        let videos = results
            .next()
            .unwrap_or_else(|| Err(Report::new(UNAVAILABLE, "missing search response")))
            .and_then(|body| decode::<MediaSearchEnvelope>(&url, &body));
        let channels = results
            .next()
            .and_then(Result::ok)
            .map(|body| channel_cards(&body))
            .unwrap_or_default();
        let mut next_page = String::new();
        if let Ok(env) = &videos
            && env.data.has_more
            && !env.data.items.is_empty()
            && let Some(next) = offset.checked_add(env.data.items.len() as u32)
        {
            next_page = next.to_string();
        }
        let items = match videos {
            Ok(env) => env
                .data
                .items
                .into_iter()
                .filter(valid_video)
                .map(map_search_video)
                .collect(),
            Err(e) if channels.is_empty() => return Err(e),
            Err(_) => Vec::new(),
        };
        Ok(SearchPage {
            channels,
            items,
            next_page,
        })
    }

    pub fn channel(&self, url: &str, page: &str) -> Result<Channel, Report> {
        let Some(RumbleTarget::Channel { kind, slug }) = parse_url(url) else {
            return Err(Report::new(BAD_INPUT, "invalid channel URL"));
        };
        let number = page_number(page)?;
        let canonical = channel_url(kind, &slug);
        let listing = if number == 1 {
            canonical.clone()
        } else {
            format!("{canonical}?page={number}")
        };
        let urls = [listing, autocomplete_url(&slug)];
        let mut responses = self.http.get_all(&urls, BATCH_TIMEOUT_MS).into_iter();
        let body = responses
            .next()
            .unwrap_or_else(|| Err(Report::new(UNAVAILABLE, "missing channel response")))?;
        let mut channel = grid(&body, &canonical, |_| true);
        if let Some(Ok(json)) = responses.next()
            && let Ok(ac) = serde_json::from_str::<AutocompleteEnvelope>(&json)
            && let Some(c) = ac.data.channels.into_iter().find(|c| same_channel(&c.url, &canonical))
        {
            channel.name = if c.title.is_empty() { slug.clone() } else { c.title };
            channel.description = c.description.unwrap_or_default();
            channel.verified = c.verified_badge;
            channel.subscriber_count = c.followers;
            channel.banner_url = c.backsplash.as_deref().map(abs_url).unwrap_or_default();
            if let Some(icon) = c.thumb.filter(|s| !s.is_empty()) {
                channel.avatar_url = abs_url(&icon);
            }
        }
        for item in &mut channel.videos {
            if item.uploader_avatar_url.is_empty() {
                item.uploader_avatar_url.clone_from(&channel.avatar_url);
            }
            if item.uploader_name.is_empty() {
                item.uploader_name.clone_from(&channel.name);
            }
        }
        if channel.name.is_empty() {
            return Err(Report::new(NOT_FOUND, "channel not found"));
        }
        if body.contains(&format!("href=\"/{kind}/{slug}?page={}\"", number + 1)) {
            channel.next_page = (number + 1).to_string();
        }
        Ok(channel)
    }

    pub fn video(&self, url: &str) -> Result<Video, Report> {
        let (canonical_url, embed_id, oembed) = match parse_url(url) {
            Some(RumbleTarget::Embed { id }) => (format!("https://{HOST}/embed/{id}/"), id, None),
            Some(RumbleTarget::Video { url: clean_url }) => {
                let oe_url = format!(
                    "https://{HOST}/api/Media/oembed.json?url={}",
                    percent_encode(&clean_url)
                );
                let oe_body = self.http.get(&oe_url)?;
                let oe: OEmbedResponse = decode(&oe_url, &oe_body)?;
                let id = extract_embed_id(&oe.html)
                    .ok_or_else(|| Report::new(NOT_FOUND, format!("no embed ID for {clean_url}")))?;
                (clean_url, id, Some(oe))
            }
            _ => return Err(Report::new(BAD_INPUT, format!("not a Rumble video URL: {url}"))),
        };

        let ej_url = format!(
            "https://{HOST}/embedJS/u3/?request=video&ver=2&v={}",
            percent_encode(&embed_id)
        );
        let ej_body = self.http.get(&ej_url)?;
        if ej_body.trim() == "false" {
            return Err(Report::new(NOT_FOUND, format!("video not found: {embed_id}")));
        }
        let ej: EmbedJsResponse = decode(&ej_url, &ej_body)?;

        let streams = extract_streams(&ej);
        if streams.hls.is_empty() && streams.files.is_empty() {
            return Err(Report::new(NOT_FOUND, format!("no playable streams for {embed_id}")));
        }

        let title = if !ej.title.is_empty() {
            ej.title
        } else {
            oembed.as_ref().map(|o| o.title.clone()).unwrap_or_default()
        };
        let uploader_name = ej
            .author
            .as_ref()
            .map(|a| a.name.clone())
            .filter(|s| !s.is_empty())
            .or_else(|| oembed.as_ref().map(|o| o.author_name.clone()))
            .unwrap_or_default();
        let uploader_url = ej
            .author
            .as_ref()
            .map(|a| abs_url(&a.url))
            .filter(|s| !s.is_empty())
            .or_else(|| oembed.as_ref().map(|o| abs_url(&o.author_url)))
            .unwrap_or_default();
        let thumbnail_url =
            ej.i.filter(|s| !s.is_empty())
                .or_else(|| oembed.as_ref().map(|o| o.thumbnail_url.clone()))
                .unwrap_or_default();
        let duration_seconds = if ej.duration > 0 {
            ej.duration
        } else {
            oembed.as_ref().map(|o| o.duration).unwrap_or(0)
        };
        let is_live = ej.live == 2;
        let published_at = ej.pub_date.as_deref().map(parse_timestamp).unwrap_or(0);

        // Embed links have a different ID from the public watch page.
        let share_id = ej
            .share_url
            .as_deref()
            .and_then(|u| u.split_once("/share/"))
            .and_then(|(_, tail)| tail.split(['?', '#', '/']).next())
            .filter(|id| !id.is_empty());
        let mut feed = Channel::default();
        let mut votes = crate::api::Votes::default();
        let mut tags = Vec::new();
        let mut view_count = 0;
        if let Some(RumbleTarget::Channel { kind, slug }) = parse_url(&uploader_url) {
            let url = channel_url(kind, &slug);
            if let Some(Ok(body)) = self.http.get_all(std::slice::from_ref(&url), 2000).pop() {
                feed = grid(&body, &url, |v| {
                    let link = if v.url.is_empty() { &v.relative_url } else { &v.url };
                    let video_id = link.rsplit('/').next().and_then(|s| s.split(['-', '.']).next());
                    if abs_url(link) == canonical_url || (share_id.is_some() && video_id == share_id) {
                        votes = v.rumble_votes.take().unwrap_or_default();
                        tags = v
                            .tags
                            .take()
                            .unwrap_or_default()
                            .into_iter()
                            .filter(|t| t.chars().count() <= 100)
                            .take(50)
                            .collect();

                        view_count = if v.live && v.watching_now > 0 {
                            v.watching_now
                        } else {
                            v.views
                        };
                        return false;
                    }
                    true
                });
            }
        }
        feed.videos.truncate(12);
        Ok(Video {
            related: feed.videos,
            like_count: votes.num_votes_up.max(0),
            dislike_count: votes.num_votes_down.max(0),
            tags,
            subtitles: captions(ej.cc.as_ref()),
            item: VideoItem {
                url: canonical_url,
                title: title
                    .replace("&quot;", "\"")
                    .replace("&#039;", "'")
                    .replace("&#39;", "'")
                    .replace("&lt;", "<")
                    .replace("&gt;", ">")
                    .replace("&amp;", "&"),
                thumbnail_url,
                uploader_name,
                uploader_avatar_url: feed.avatar_url,
                view_count,
                uploader_url,
                duration_seconds: if is_live { 0 } else { duration_seconds },
                published_at,
                is_live,
                ..Default::default()
            },
            streams,
            ..Default::default()
        })
    }
}

fn page_number(page: &str) -> Result<u32, Report> {
    Ok(if page.is_empty() {
        1
    } else {
        page.parse::<u32>()
            .ok()
            .filter(|n| *n >= 2 && *n < u32::MAX)
            .ok_or_else(|| Report::new(BAD_INPUT, "invalid page"))?
    })
}

fn live_cards(body: &str) -> Vec<VideoItem> {
    fn attr<'a>(card: &'a str, marker: &str, key: &str) -> Option<&'a str> {
        let tag = card.split_once(marker)?.1.split_once('>')?.0;
        Some(tag.split_once(key)?.1.split_once('"')?.0)
    }
    let mut seen = HashSet::new();
    body.split("videostream thumbnail__grid-item")
        .skip(1)
        .filter_map(|card| {
            if !card.contains("videostream__status--live") {
                return None;
            }
            let RumbleTarget::Video { url } = parse_url(&abs_url(attr(card, "videostream__link", "href=\"")?))? else {
                return None;
            };
            let title = attr(card, "thumbnail__title", "title=\"")?.trim();
            if title.is_empty() || !seen.insert(url.clone()) {
                return None;
            }
            let author = attr(card, "channel__link", "href=\"")
                .unwrap_or_default()
                .split('?')
                .next()
                .unwrap_or_default();
            let uploader_url = match parse_url(&abs_url(author)) {
                Some(RumbleTarget::Channel { kind, slug }) => channel_url(kind, &slug),
                _ => String::new(),
            };
            let viewers = card
                .split_once("videostream__number\">")
                .and_then(|(_, s)| s.split_once('<'))
                .map(|(v, _)| v.trim())
                .unwrap_or_default();
            let (n, scale) = if let Some(n) = viewers.strip_suffix('K') {
                (n, 1000.)
            } else if let Some(n) = viewers.strip_suffix('M') {
                (n, 1_000_000.)
            } else {
                (viewers, 1.)
            };
            Some(VideoItem {
                url,
                title: title.to_string(),
                is_live: true,
                uploader_url,
                uploader_name: attr(card, "channel__name", "title=\"").unwrap_or_default().to_string(),
                thumbnail_url: abs_url(attr(card, "thumbnail__image", "src=\"").unwrap_or_default()),
                uploader_avatar_url: abs_url(attr(card, "channel__image", "src=\"").unwrap_or_default()),
                view_count: (n.parse::<f64>().unwrap_or_default() * scale) as i64,
                ..Default::default()
            })
        })
        .take(100)
        .collect()
}

fn media_url(url: &str) -> bool {
    url.strip_prefix("https://")
        .and_then(|s| s.split_once('/'))
        .is_some_and(|(host, _)| {
            !host.contains('@')
                && (host == "rumble.com" || host.ends_with(".rumble.com") || host.ends_with(".rumble.cloud"))
        })
}

fn captions(cc: Option<&serde_json::Value>) -> Vec<Subtitle> {
    let Some(map) = cc.and_then(|v| v.as_object()) else {
        return Vec::new();
    };
    map.iter()
        .filter_map(|(key, v)| {
            let path = v.get("path")?.as_str()?;
            if !media_url(path) || !path.split('?').next()?.ends_with(".vtt") {
                return None;
            }
            let language = key.strip_suffix("-auto").unwrap_or(key);
            Some(Subtitle {
                url: path.to_owned(),
                language: language.to_owned(),
                name: v
                    .get("language")
                    .and_then(|v| v.as_str())
                    .unwrap_or(language)
                    .to_owned(),
                mime_type: "text/vtt",
                auto_generated: key.ends_with("-auto"),
            })
        })
        .take(64)
        .collect()
}

fn autocomplete_url(query: &str) -> String {
    format!(
        "https://{HOST}/service.php?api=7&name=search.autocomplete&query={}",
        percent_encode(query)
    )
}

fn same_channel(raw: &str, canonical: &str) -> bool {
    abs_url(raw).trim_end_matches('/').eq_ignore_ascii_case(canonical)
}

fn channel_cards(body: &str) -> Vec<ChannelItem> {
    let Ok(ac) = serde_json::from_str::<AutocompleteEnvelope>(body) else {
        return Vec::new();
    };
    ac.data
        .channels
        .into_iter()
        .filter_map(|ch| {
            let url = abs_url(&ch.url);
            let RumbleTarget::Channel { kind, slug } = parse_url(&url)? else {
                return None;
            };
            Some(ChannelItem {
                url: channel_url(kind, &slug),
                name: if ch.title.is_empty() { slug } else { ch.title },
                avatar_url: ch.thumb.as_deref().map(abs_url).unwrap_or_default(),
                description: ch.description.unwrap_or_default(),
                subscriber_count: ch.followers,
                verified: ch.verified_badge,
            })
        })
        .collect()
}

fn valid_video(v: &SearchVideo) -> bool {
    (v.object_type.is_empty() || v.object_type == "video")
        && !v.title.trim().is_empty()
        && (!v.url.is_empty() || !v.relative_url.is_empty())
}

// Rumble splits uploads into grids around the shorts row. Ignore other widgets,
// reposts and similarly named /user/ accounts on a /c/ page (and vice versa).
fn grid(body: &str, url: &str, mut include: impl FnMut(&mut SearchVideo) -> bool) -> Channel {
    let mut channel = Channel {
        url: url.to_owned(),
        ..Default::default()
    };
    let mut seen = HashSet::new();
    for section in body.split("<rum-videos-grid").skip(1) {
        let Some((_, script)) = section.split_once("<script type=\"application/json\">") else {
            continue;
        };
        let Some((json, _)) = script.split_once("</script>") else {
            continue;
        };
        let Ok(data) = serde_json::from_str::<MediaSearchData>(json) else {
            continue;
        };
        for mut v in data.items.into_iter().filter(valid_video) {
            let Some(by) = &v.by else { continue };
            if !same_channel(if by.url.is_empty() { &by.relative_url } else { &by.url }, url) {
                continue;
            }
            channel.verified |= by.verified_badge;
            channel.subscriber_count = channel.subscriber_count.max(by.followers);
            let show = include(&mut v);
            let item = map_search_video(v);
            if channel.name.is_empty() {
                channel.name = item.uploader_name.clone();
            }
            if channel.avatar_url.is_empty() {
                channel.avatar_url = item.uploader_avatar_url.clone();
            }
            if show && seen.insert(item.url.clone()) {
                channel.videos.push(item);
            }
        }
    }
    channel
        .videos
        .sort_by_key(|v| std::cmp::Reverse((v.is_live, v.published_at)));
    channel
}

fn map_search_video(v: SearchVideo) -> VideoItem {
    let url = if !v.url.is_empty() {
        abs_url(&v.url)
    } else {
        abs_url(&v.relative_url)
    };
    let uploader_name =
        v.by.as_ref()
            .map(|b| {
                if !b.name.is_empty() {
                    b.name.clone()
                } else {
                    b.title.clone()
                }
            })
            .unwrap_or_default();
    let uploader_url =
        v.by.as_ref()
            .map(|b| {
                if !b.url.is_empty() {
                    abs_url(&b.url)
                } else {
                    abs_url(&b.relative_url)
                }
            })
            .unwrap_or_default();
    let uploader_avatar_url =
        v.by.as_ref()
            .and_then(|b| b.thumb.as_deref())
            .map(abs_url)
            .unwrap_or_default();

    VideoItem {
        url,
        title: v.title,
        thumbnail_url: v.thumb.as_deref().map(abs_url).unwrap_or_default(),
        uploader_name,
        uploader_url,
        uploader_avatar_url,
        duration_seconds: if v.live { 0 } else { v.duration },
        view_count: if v.live && v.watching_now > 0 {
            v.watching_now
        } else {
            v.views
        },
        published_at: v.upload_date.as_deref().map(parse_timestamp).unwrap_or(0),
        is_live: v.live,
        short_description: String::new(),
    }
}

fn extract_streams(ej: &EmbedJsResponse) -> Streams {
    let hls = ej
        .ua
        .as_ref()
        .and_then(|ua| {
            ua.hls
                .get("auto")
                .map(|e| e.url.clone())
                .filter(|s| !s.is_empty())
                .or_else(|| ua.hls.values().find(|e| !e.url.is_empty()).map(|e| e.url.clone()))
        })
        .or_else(|| {
            ej.u.as_ref()
                .and_then(|u| u.hls.as_ref())
                .map(|e| e.url.clone())
                .filter(|s| !s.is_empty())
        })
        .unwrap_or_default();

    let mut files = Vec::new();
    if let Some(ua) = &ej.ua {
        for (res, entry) in &ua.mp4 {
            if entry.url.is_empty() {
                continue;
            }
            let height = entry
                .meta
                .as_ref()
                .map(|m| m.h)
                .filter(|h| *h > 0)
                .unwrap_or_else(|| res.parse::<i64>().unwrap_or(0));
            files.push(StreamFile {
                url: entry.url.clone(),
                mime_type: "video/mp4",
                kind: "muxed",
                height,
                fps: 0,
                content_length: entry.meta.as_ref().map(|m| m.size).unwrap_or(0),
            });
        }
    }

    if (!hls.is_empty() || !files.is_empty())
        && let Some(ua) = &ej.ua
    {
        for entry in ua
            .audio
            .values()
            .filter(|e| media_url(&e.url) && e.url.split('?').next().is_some_and(|s| s.ends_with(".aac")))
            .take(64usize.saturating_sub(files.len()))
        {
            files.push(StreamFile {
                url: entry.url.clone(),
                mime_type: "audio/aac",
                kind: "audio",
                height: 0,
                fps: 0,
                content_length: entry.meta.as_ref().map(|m| m.size).unwrap_or_default(),
            });
        }
    }
    Streams {
        hls,
        dash: String::new(),
        files,
    }
}

fn decode<T: serde::de::DeserializeOwned>(url: &str, body: &str) -> Result<T, Report> {
    serde_json::from_str(body).map_err(|e| Report::new(UNAVAILABLE, format!("{url}: {e}")))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    struct FakeHttp {
        gets: HashMap<String, String>,
    }

    impl FakeHttp {
        fn new() -> Self {
            Self { gets: HashMap::new() }
        }
        fn on_get(mut self, url: &str, body: &str) -> Self {
            self.gets.insert(url.to_string(), body.to_string());
            self
        }
    }

    impl Http for FakeHttp {
        fn get(&self, url: &str) -> Result<String, Report> {
            self.gets
                .get(url)
                .cloned()
                .ok_or_else(|| Report::new(NOT_FOUND, url.to_string()))
        }
        fn get_all(&self, urls: &[String], _timeout_ms: u32) -> Vec<Result<String, Report>> {
            urls.iter().map(|u| self.get(u)).collect()
        }
    }

    #[test]
    fn search_maps_videos() {
        let http = FakeHttp::new().on_get(
            "https://rumble.com/service.php?api=7&name=media.search&q=demo",
            r#"{"data":{"items":[{"object_type":"video","url":"https://rumble.com/v1234-demo.html","title":"Demo Video","duration":120,"views":500,"upload_date":"2026-12-05T12:00:00+00:00","by":{"name":"DemoCh","url":"https://rumble.com/c/demo"}}]}}"#,
        );
        let page = Service { http }.search("demo", "").unwrap();
        assert_eq!(page.items.len(), 1);
        assert_eq!(page.items[0].title, "Demo Video");
        assert_eq!(page.items[0].uploader_url, "https://rumble.com/c/demo");
    }

    #[test]
    fn video_resolves_oembed_and_embedjs() {
        let http = FakeHttp::new()
            .on_get(
                "https://rumble.com/api/Media/oembed.json?url=https%3A%2F%2Frumble.com%2Fv1234-demo.html",
                r#"{"title":"Demo","html":"<iframe src=\"https://rumble.com/embed/v9999/\"></iframe>"}"#,
            )
            .on_get(
                "https://rumble.com/embedJS/u3/?request=video&ver=2&v=v9999",
                r#"{"title":"Demo Video","author":{"name":"DemoCh","url":"https://rumble.com/c/demo"},"duration":120,"live":0,"ua":{"hls":{"auto":{"url":"https://rumble.com/hls-vod/abc/playlist.m3u8"}}}}"#,
            );
        let v = Service { http }.video("https://rumble.com/v1234-demo.html").unwrap();
        assert_eq!(v.item.title, "Demo Video");
        assert_eq!(v.streams.hls, "https://rumble.com/hls-vod/abc/playlist.m3u8");
        assert!(!v.item.is_live);
    }

    #[test]
    fn channel_reads_exact_owner_from_both_grids() {
        let http = FakeHttp::new()
            .on_get("https://rumble.com/c/demo",r#"
                <rum-videos-grid><script type="application/json">{"items":[
                    {"url":"/v1-live.html","title":"Live Now","live":true,"by":{"relative_url":"/c/demo","name":"Demo Show"}}
                ]}</script></rum-videos-grid>
                <rum-videos-grid><script type="application/json">{"items":[
                    {"relative_url":"/v2-vod.html","title":"VOD 1","by":{"relative_url":"/c/demo"}},
                    {"relative_url":"/v2-vod.html","title":"Duplicate","by":{"relative_url":"/c/demo"}},
                    {"url":"/v3-other.html","title":"Wrong","by":{"relative_url":"/user/demo"}}
                ]}</script></rum-videos-grid><a href="/c/demo?page=2">"#)
            .on_get("https://rumble.com/service.php?api=7&name=search.autocomplete&query=demo",
                r#"{"data":{"channels":[{"title":"Demo Show","followers":1000,"url":"https://rumble.com/c/demo","thumb":"/icon.png"}]}}"#);
        let ch = Service { http }.channel("https://rumble.com/c/demo", "").unwrap();
        assert_eq!(ch.name, "Demo Show");
        assert_eq!(ch.subscriber_count, 1000);
        assert_eq!(ch.next_page, "2");
        assert_eq!(ch.videos.len(), 2);
        assert!(ch.videos[0].is_live);
        assert_eq!(ch.videos[1].title, "VOD 1");
        assert_eq!(ch.videos[1].uploader_avatar_url, "https://rumble.com/icon.png");
    }

    #[test]
    fn embed_uses_creator_icon_and_excludes_current_watch_link() {
        let http = FakeHttp::new()
            .on_get("https://rumble.com/embedJS/u3/?request=video&ver=2&v=vabc",
                r#"{"title":"A &amp; B","author":{"url":"/c/demo"},"share_url":"https://rumble.com/share/v123?src=x","ua":{"hls":{"auto":{"url":"https://rumble.com/a.m3u8"}}}}"#)
            .on_get("https://rumble.com/c/demo",r#"<rum-videos-grid><script type="application/json">{"items":[
                {"url":"/v123-current.html","title":"Current","tags":["Dogs"],"rumble_votes":{"num_votes_up":8,"num_votes_down":1},"views":95,"by":{"url":"/c/demo","thumb":"/avatar.png"}},
                {"url":"/v456-next.html","title":"Next","by":{"url":"/c/demo"}}
            ]}</script></rum-videos-grid>"#);
        let v = Service { http }.video("https://rumble.com/embed/vabc/").unwrap();
        assert_eq!(v.item.title, "A & B");
        assert_eq!(v.item.view_count, 95);
        assert_eq!((v.like_count, v.dislike_count), (8, 1));
        assert_eq!(v.tags, ["Dogs"]);
        assert_eq!(v.item.uploader_avatar_url, "https://rumble.com/avatar.png");
        assert_eq!(v.related.len(), 1);
        assert_eq!(v.related[0].title, "Next");
    }

    #[test]
    fn live_directory_paginates_and_removes_tracking() {
        let card = r#"<div class="videostream thumbnail__grid-item">
                <span class="videostream__number">1.2K</span>
                <div class="videostream__status--live"></div>
                <a class="videostream__link" href="/vabc-news.html?track=x"></a>
                <h3 class="thumbnail__title" title="News"></h3>
                <a class="channel__link" href="/c/news?track=z"></a></div>"#;
        let body = format!(r#"{card}{card}<a href="/browse/live?page=3">Next</a>"#);
        let http = FakeHttp::new().on_get("https://rumble.com/browse/live?page=2", &body);
        let page = Service { http }.trending("2").unwrap();
        assert_eq!(page.items.len(), 1);
        assert_eq!(page.items[0].view_count, 1200);
        assert_eq!(page.items[0].url, "https://rumble.com/vabc-news.html");
        assert_eq!(page.items[0].uploader_url, "https://rumble.com/c/news");
        assert_eq!(page.next_page, "3");
    }

    #[test]
    fn search_offsets_count_filtered_rows_and_stop_at_end() {
        let http = FakeHttp::new()
            .on_get(
                "https://rumble.com/service.php?api=7&name=media.search&q=x",
                r#"{"data":{"has_more":true,"items":[{},{"title":"A","url":"/vabc.html"}]}}"#,
            )
            .on_get(
                "https://rumble.com/service.php?api=7&name=media.search&q=x&offset=2",
                r#"{"data":{"items":[{"title":"B","url":"/vdef.html"}]}}"#,
            );
        let svc = Service { http };
        let p = svc.search("x", "").unwrap();
        assert_eq!(p.next_page, "2");
        let last = svc.search("x", &p.next_page).unwrap();
        assert_eq!(last.items[0].title, "B");
        assert!(last.next_page.is_empty());
        assert_eq!(svc.search("x", "-1").unwrap_err().code, BAD_INPUT);
    }

    #[test]
    fn optional_tracks_are_filtered_and_audio_alone_is_not_video() {
        let http=FakeHttp::new().on_get("https://rumble.com/embedJS/u3/?request=video&ver=2&v=vabc",r#"{
            "title":"Demo","cc":{"en-auto":{"language":"English (auto)","path":"https://hugh.cdn.rumble.cloud/a.vtt"},"bad":{"path":"https://example.org/x.vtt"}},
            "ua":{"hls":{"auto":{"url":"https://rumble.com/demo.m3u8"}},"audio":{"192":{"url":"https://hugh.cdn.rumble.cloud/a.aac","meta":{"size":123}}}}}"#);
        let v = Service { http }.video("https://rumble.com/embed/vabc/").unwrap();
        assert_eq!(v.subtitles.len(), 1);
        assert!(v.subtitles[0].auto_generated);
        assert_eq!(v.subtitles[0].language, "en");
        assert_eq!(v.streams.files[0].kind, "audio");
        let ej: EmbedJsResponse =
            serde_json::from_str(r#"{"ua":{"audio":{"192":{"url":"https://rumble.com/a.aac"}}}}"#).unwrap();
        assert!(extract_streams(&ej).files.is_empty());
    }

    #[test]
    fn missing_embed_reports_not_found() {
        let http = FakeHttp::new().on_get(
            "https://rumble.com/embedJS/u3/?request=video&ver=2&v=vzzzzzzzzzzzzzz",
            "false",
        );
        let err = Service { http }
            .video("https://rumble.com/embed/vzzzzzzzzzzzzzz/")
            .unwrap_err();
        assert_eq!(err.code, NOT_FOUND);
    }
}
