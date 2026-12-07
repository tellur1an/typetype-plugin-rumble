//! Rumble service implementation for TypeType.

use crate::api::{
    AutocompleteEnvelope, EmbedJsResponse, MediaSearchEnvelope, OEmbedResponse, SearchVideo, parse_timestamp,
};
use crate::links::{
    HOST, RumbleTarget, abs_url, channel_url, extract_embed_id, parse_url, percent_encode, resolve_kind,
};
use crate::protocol::{
    BAD_INPUT, Channel, NOT_FOUND, Report, SearchPage, StreamFile, Streams, UNAVAILABLE, Video, VideoItem,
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
        if !page.is_empty() {
            return Ok(SearchPage::default());
        }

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
            items,
            next_page: String::new(),
        })
    }

    pub fn search(&self, query: &str, page: &str) -> Result<SearchPage, Report> {
        let query = query.trim();
        if query.is_empty() {
            return Err(Report::new(BAD_INPUT, "empty query"));
        }
        if !page.is_empty() {
            return Ok(SearchPage::default());
        }

        let url = format!(
            "https://{HOST}/service.php?api=7&name=media.search&q={}",
            percent_encode(query)
        );
        let body = self.http.get(&url)?;
        let env: MediaSearchEnvelope = decode(&url, &body)?;
        let items = env
            .data
            .items
            .into_iter()
            .filter(|v| (v.object_type.is_empty() || v.object_type == "video") && !v.url.is_empty())
            .map(map_search_video)
            .collect();
        Ok(SearchPage {
            items,
            next_page: String::new(),
        })
    }

    pub fn channel(&self, url: &str, page: &str) -> Result<Channel, Report> {
        let (kind, slug) = match parse_url(url) {
            Some(RumbleTarget::Channel { kind, slug }) => (kind, slug),
            _ => return Err(Report::new(BAD_INPUT, format!("not a Rumble channel URL: {url}"))),
        };

        let slug_lower = slug.to_ascii_lowercase();
        let ac_url = format!(
            "https://{HOST}/service.php?api=7&name=search.autocomplete&query={}",
            percent_encode(&slug)
        );
        let ac_body = self.http.get(&ac_url)?;
        let ac: AutocompleteEnvelope = decode(&ac_url, &ac_body)?;

        let matched = ac.data.channels.into_iter().find(|c| {
            c.slug.eq_ignore_ascii_case(&slug)
                || c.name.eq_ignore_ascii_case(&slug)
                || c.url
                    .trim_end_matches('/')
                    .rsplit('/')
                    .next()
                    .is_some_and(|s| s.eq_ignore_ascii_case(&slug))
        });

        let mut channel = if let Some(ch) = matched {
            let mut videos = Vec::new();
            if page.is_empty()
                && let Some(fv) = ch.featured_video
                && !fv.url.is_empty()
            {
                videos.push(map_search_video(fv));
            }
            Channel {
                url: if ch.url.is_empty() {
                    channel_url(kind, &slug)
                } else {
                    abs_url(&ch.url)
                },
                name: if ch.title.is_empty() { slug.clone() } else { ch.title },
                avatar_url: ch.thumb.unwrap_or_default(),
                description: ch.description.unwrap_or_default(),
                subscriber_count: ch.followers,
                banner_url: ch.backsplash.unwrap_or_default(),
                videos,
                next_page: String::new(),
            }
        } else {
            Channel {
                url: channel_url(kind, &slug),
                name: slug.clone(),
                ..Default::default()
            }
        };

        if page.is_empty() {
            let mut urls = vec![
                format!(
                    "https://{HOST}/service.php?api=7&name=media.search&q={}",
                    percent_encode(&slug)
                ),
                format!(
                    "https://{HOST}/service.php?api=7&name=media.search&q={}&sort=date",
                    percent_encode(&slug)
                ),
            ];
            if !channel.name.eq_ignore_ascii_case(&slug) {
                urls.push(format!(
                    "https://{HOST}/service.php?api=7&name=media.search&q={}",
                    percent_encode(&channel.name)
                ));
                urls.push(format!(
                    "https://{HOST}/service.php?api=7&name=media.search&q={}&sort=date",
                    percent_encode(&channel.name)
                ));
            }

            let mut seen: HashSet<String> = channel.videos.iter().map(|v| v.url.clone()).collect();
            let mut found_author = !channel.avatar_url.is_empty() || channel.subscriber_count > 0;

            for (req_url, resp) in urls.iter().zip(self.http.get_all(&urls, BATCH_TIMEOUT_MS)) {
                let Ok(text) = resp else { continue };
                let Ok(env) = decode::<MediaSearchEnvelope>(req_url, &text) else {
                    continue;
                };
                for v in env.data.items {
                    if !matches_channel(&v, &slug_lower) {
                        continue;
                    }
                    if !found_author && let Some(by) = &v.by {
                        if !by.name.is_empty() {
                            channel.name = by.name.clone();
                        }
                        if let Some(t) = &by.thumb {
                            channel.avatar_url = t.clone();
                        }
                        channel.subscriber_count = by.followers;
                        if !by.url.is_empty() {
                            channel.url = abs_url(&by.url);
                        }
                        found_author = true;
                    }
                    let item = map_search_video(v);
                    if !item.url.is_empty() && seen.insert(item.url.clone()) {
                        channel.videos.push(item);
                    }
                }
            }

            channel.videos.sort_by(|a, b| {
                b.is_live
                    .cmp(&a.is_live)
                    .then_with(|| b.published_at.cmp(&a.published_at))
            });

            if !found_author && channel.videos.is_empty() {
                return Err(Report::new(NOT_FOUND, format!("channel not found: {slug}")));
            }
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

        Ok(Video {
            item: VideoItem {
                url: canonical_url,
                title,
                thumbnail_url,
                uploader_name,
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

fn matches_channel(v: &SearchVideo, slug_lower: &str) -> bool {
    let Some(by) = &v.by else {
        return false;
    };
    let tail = by.relative_url.trim_end_matches('/').rsplit('/').next().unwrap_or("");
    if tail.eq_ignore_ascii_case(slug_lower) {
        return true;
    }
    by.url
        .trim_end_matches('/')
        .rsplit('/')
        .next()
        .is_some_and(|s| s.eq_ignore_ascii_case(slug_lower))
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
    let uploader_avatar_url = v.by.as_ref().and_then(|b| b.thumb.clone()).unwrap_or_default();

    VideoItem {
        url,
        title: v.title,
        thumbnail_url: v.thumb.unwrap_or_default(),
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
    fn channel_combines_autocomplete_and_filtered_search() {
        let http = FakeHttp::new()
            .on_get(
                "https://rumble.com/service.php?api=7&name=search.autocomplete&query=demo",
                r#"{"data":{"channels":[{"slug":"demo","title":"Demo Show","followers":1000,"url":"https://rumble.com/c/demo","featured_video":{"url":"https://rumble.com/v1-live.html","title":"Live Now","live":true,"watching_now":50,"by":{"name":"Demo Show","relative_url":"/c/demo"}}}]}}"#,
            )
            .on_get(
                "https://rumble.com/service.php?api=7&name=media.search&q=demo",
                r#"{"data":{"items":[{"url":"https://rumble.com/v2-vod.html","title":"VOD 1","duration":60,"by":{"name":"Demo Show","relative_url":"/c/demo"}},{"url":"https://rumble.com/v3-other.html","title":"Other","duration":60,"by":{"name":"Someone Else","relative_url":"/c/other"}}]}}"#,
            );
        let ch = Service { http }.channel("https://rumble.com/c/demo", "").unwrap();
        assert_eq!(ch.name, "Demo Show");
        assert_eq!(ch.subscriber_count, 1000);
        assert_eq!(ch.videos.len(), 2);
        assert!(ch.videos[0].is_live);
        assert_eq!(ch.videos[1].title, "VOD 1");
    }

    #[test]
    fn missing_embed_reports_not_found() {
        let http = FakeHttp::new().on_get("https://rumble.com/embedJS/u3/?request=video&ver=2&v=v0000", "false");
        let err = Service { http }.video("https://rumble.com/embed/v0000/").unwrap_err();
        assert_eq!(err.code, NOT_FOUND);
    }
}
