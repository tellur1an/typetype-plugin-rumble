//! The TypeType plugin protocol, version 1: what the server sends and what it accepts back.

use serde::{Deserialize, Serialize};

#[derive(Deserialize)]
pub struct UrlRequest {
    pub url: String,
    #[serde(default)]
    pub page: String,
}

#[derive(Deserialize)]
pub struct SearchRequest {
    pub query: String,
    #[serde(default)]
    pub page: String,
}

#[derive(Deserialize)]
pub struct PageRequest {
    #[serde(default)]
    pub page: String,
}

#[derive(Serialize, Debug)]
pub struct Resolved {
    pub kind: &'static str,
}

#[derive(Serialize, Default, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct VideoItem {
    pub url: String,
    pub title: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub thumbnail_url: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub uploader_name: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub uploader_url: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub uploader_avatar_url: String,
    pub duration_seconds: i64,
    pub view_count: i64,
    #[serde(skip_serializing_if = "is_zero")]
    pub published_at: i64,
    pub is_live: bool,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub short_description: String,
}

#[derive(Serialize, Default, Debug)]
#[serde(rename_all = "camelCase")]
pub struct ChannelItem {
    pub url: String,
    pub name: String,
    pub avatar_url: String,
    pub description: String,
    pub subscriber_count: i64,
    pub verified: bool,
}

#[derive(Serialize, Default, Debug)]
#[serde(rename_all = "camelCase")]
pub struct SearchPage {
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub channels: Vec<ChannelItem>,
    pub items: Vec<VideoItem>,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub next_page: String,
}

#[derive(Serialize, Default, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Video {
    #[serde(flatten)]
    pub item: VideoItem,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub description: String,
    pub like_count: i64,
    pub dislike_count: i64,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub tags: Vec<String>,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub category: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub license: String,
    pub streams: Streams,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub related: Vec<VideoItem>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub subtitles: Vec<Subtitle>,
}

#[derive(Serialize, Default, Debug)]
pub struct Streams {
    #[serde(skip_serializing_if = "String::is_empty")]
    pub hls: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub dash: String,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub files: Vec<StreamFile>,
}

#[derive(Serialize, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct StreamFile {
    pub url: String,
    pub mime_type: &'static str,
    pub kind: &'static str,
    pub height: i64,
    pub fps: i64,
    pub content_length: i64,
}

#[derive(Serialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Subtitle {
    pub url: String,
    pub language: String,
    pub name: String,
    pub mime_type: &'static str,
    pub auto_generated: bool,
}

#[derive(Serialize, Default, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Channel {
    pub verified: bool,
    pub url: String,
    pub name: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub avatar_url: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub description: String,
    pub subscriber_count: i64,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub banner_url: String,
    pub videos: Vec<VideoItem>,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub next_page: String,
}

#[derive(Serialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Comment {
    pub id: String,
    pub author_name: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub author_url: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub author_avatar_url: String,
    pub text: String,
    #[serde(skip_serializing_if = "is_zero")]
    pub published_at: i64,
    pub reply_count: i64,
}

#[derive(Serialize, Default, Debug)]
#[serde(rename_all = "camelCase")]
pub struct CommentPage {
    pub comments: Vec<Comment>,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub next_page: String,
    pub disabled: bool,
}

/// A failure the plugin reports. The server turns the code into the error the apps show; only admins see the
/// detail.
#[derive(Serialize, Debug, PartialEq)]
pub struct Report {
    pub code: &'static str,
    pub detail: String,
}

pub const NOT_FOUND: &str = "not_found";
pub const BLOCKED: &str = "blocked";
pub const UNAVAILABLE: &str = "unavailable";
pub const BAD_INPUT: &str = "bad_input";

impl Report {
    pub fn new(code: &'static str, detail: impl Into<String>) -> Self {
        Report {
            code,
            detail: detail.into(),
        }
    }
}

/// What every exported function writes: `{"ok": ...}` or `{"error": ...}`.
#[derive(Serialize, Debug)]
#[serde(rename_all = "lowercase")]
pub enum Envelope<T> {
    Ok(T),
    Error(Report),
}

impl<T> From<Result<T, Report>> for Envelope<T> {
    fn from(r: Result<T, Report>) -> Self {
        match r {
            Ok(v) => Envelope::Ok(v),
            Err(e) => Envelope::Error(e),
        }
    }
}

fn is_zero(n: &i64) -> bool {
    *n == 0
}
