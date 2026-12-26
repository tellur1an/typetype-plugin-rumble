//! Rumble JSON API response structures and timestamp parsing.

use serde::{Deserialize, Deserializer};
use std::collections::BTreeMap;

#[derive(Deserialize, Default)]
#[serde(default)]
pub struct MediaSearchEnvelope {
    pub data: MediaSearchData,
}

#[derive(Deserialize, Default)]
#[serde(default)]
pub struct MediaSearchData {
    pub items: Vec<SearchVideo>,
    pub has_more: bool,
}

#[derive(Deserialize, Default)]
#[serde(default)]
pub struct SearchVideo {
    pub rumble_votes: Option<Votes>,
    pub tags: Option<Vec<String>>,
    pub object_type: String,
    pub url: String,
    pub relative_url: String,
    pub title: String,
    #[serde(deserialize_with = "de_i64")]
    pub duration: i64,
    pub thumb: Option<String>,
    pub upload_date: Option<String>,
    pub live: bool,
    #[serde(deserialize_with = "de_i64")]
    pub watching_now: i64,
    #[serde(deserialize_with = "de_i64")]
    pub views: i64,
    pub by: Option<VideoAuthor>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
pub struct Votes {
    pub num_votes_up: i64,
    pub num_votes_down: i64,
}

#[derive(Deserialize, Default)]
#[serde(default)]
pub struct VideoAuthor {
    pub verified_badge: bool,
    pub url: String,
    pub relative_url: String,
    pub thumb: Option<String>,
    pub name: String,
    pub title: String,
    #[serde(deserialize_with = "de_i64")]
    pub followers: i64,
}

#[derive(Deserialize, Default)]
#[serde(default)]
pub struct AutocompleteEnvelope {
    pub data: AutocompleteData,
}

#[derive(Deserialize, Default)]
#[serde(default)]
pub struct AutocompleteData {
    pub channels: Vec<AutocompleteChannel>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
pub struct AutocompleteChannel {
    pub verified_badge: bool,
    pub slug: String,
    pub name: String,
    pub title: String,
    pub description: Option<String>,
    pub thumb: Option<String>,
    pub backsplash: Option<String>,
    pub url: String,
    #[serde(deserialize_with = "de_i64")]
    pub followers: i64,
}

#[derive(Deserialize, Default)]
#[serde(default)]
pub struct OEmbedResponse {
    pub title: String,
    pub author_name: String,
    pub author_url: String,
    pub html: String,
    pub thumbnail_url: String,
    #[serde(deserialize_with = "de_i64")]
    pub duration: i64,
}

#[derive(Deserialize, Default)]
#[serde(default)]
pub struct EmbedJsResponse {
    pub cc: Option<serde_json::Value>,
    pub share_url: Option<String>,
    pub title: String,
    pub author: Option<EmbedAuthor>,
    #[serde(deserialize_with = "de_i64")]
    pub duration: i64,
    #[serde(rename = "pubDate")]
    pub pub_date: Option<String>,
    pub i: Option<String>,
    #[serde(deserialize_with = "de_i64")]
    pub live: i64,
    pub u: Option<EmbedLegacyStreams>,
    pub ua: Option<EmbedStreams>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
pub struct EmbedAuthor {
    pub name: String,
    pub url: String,
}

#[derive(Deserialize, Default)]
#[serde(default)]
pub struct EmbedLegacyStreams {
    pub hls: Option<EmbedStreamEntry>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
pub struct EmbedStreams {
    #[serde(deserialize_with = "de_stream_map")]
    pub hls: BTreeMap<String, EmbedStreamEntry>,
    #[serde(deserialize_with = "de_stream_map")]
    pub audio: BTreeMap<String, EmbedStreamEntry>,
    #[serde(deserialize_with = "de_stream_map")]
    pub mp4: BTreeMap<String, EmbedStreamEntry>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
pub struct EmbedStreamEntry {
    pub url: String,
    pub meta: Option<EmbedStreamMeta>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
pub struct EmbedStreamMeta {
    #[serde(deserialize_with = "de_i64")]
    pub h: i64,
    #[serde(deserialize_with = "de_i64")]
    pub size: i64,
}

/// Rumble sends `[]` instead of `{}` when a stream map (e.g. `mp4`) is empty.
fn de_stream_map<'de, D: Deserializer<'de>>(d: D) -> Result<BTreeMap<String, EmbedStreamEntry>, D::Error> {
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum MapOrSeq {
        Map(BTreeMap<String, EmbedStreamEntry>),
        #[expect(dead_code)]
        Seq(Vec<serde_json::Value>),
        Null,
    }
    match Option::<MapOrSeq>::deserialize(d)? {
        Some(MapOrSeq::Map(m)) => Ok(m),
        _ => Ok(BTreeMap::new()),
    }
}

fn de_i64<'de, D: Deserializer<'de>>(d: D) -> Result<i64, D::Error> {
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum NumOrStr {
        Int(i64),
        Uint(u64),
        Float(f64),
        Str(String),
        Null,
    }
    match Option::<NumOrStr>::deserialize(d)? {
        Some(NumOrStr::Int(n)) => Ok(n),
        Some(NumOrStr::Uint(n)) => Ok(i64::try_from(n).unwrap_or(i64::MAX)),
        Some(NumOrStr::Float(f)) => Ok(f as i64),
        Some(NumOrStr::Str(s)) => Ok(s.trim().parse::<i64>().unwrap_or(0)),
        Some(NumOrStr::Null) | None => Ok(0),
    }
}

/// Parses ISO-8601 (`2026-12-05T12:00:00+00:00` / `Z`) timestamps to Unix milliseconds.
pub fn parse_timestamp(s: &str) -> i64 {
    let b = s.as_bytes();
    if b.len() < 19 || !b.is_ascii() {
        return 0;
    }
    let Some(year) = s[0..4].parse::<i64>().ok() else {
        return 0;
    };
    let Some(month) = s[5..7].parse::<i64>().ok() else {
        return 0;
    };
    let Some(day) = s[8..10].parse::<i64>().ok() else {
        return 0;
    };
    let Some(hour) = s[11..13].parse::<i64>().ok() else {
        return 0;
    };
    let Some(min) = s[14..16].parse::<i64>().ok() else {
        return 0;
    };
    let Some(sec) = s[17..19].parse::<i64>().ok() else {
        return 0;
    };
    if year < 1970 || !(1..=12).contains(&month) || !(1..=31).contains(&day) {
        return 0;
    }
    (days_from_civil(year, month, day) * 86_400 + hour * 3_600 + min * 60 + sec) * 1_000
}

fn days_from_civil(year: i64, month: i64, day: i64) -> i64 {
    let y = if month <= 2 { year - 1 } else { year };
    let era = y.div_euclid(400);
    let yoe = y.rem_euclid(400);
    let m = if month > 2 { month - 3 } else { month + 9 };
    let doy = (153 * m + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_timestamps_and_empty_stream_arrays() {
        assert_eq!(parse_timestamp("2026-12-05T12:00:00+00:00"), 1_796_472_000_000);
        let ej: EmbedJsResponse = serde_json::from_str(
            r#"{"title":"Live","live":2,"ua":{"mp4":[],"hls":{"auto":{"url":"https://rumble.com/live-hls-dvr/x/playlist.m3u8"}}}}"#,
        )
        .unwrap();
        assert_eq!(ej.live, 2);
        assert!(ej.ua.as_ref().unwrap().mp4.is_empty());
        assert_eq!(
            ej.ua.unwrap().hls["auto"].url,
            "https://rumble.com/live-hls-dvr/x/playlist.m3u8"
        );
    }
}
