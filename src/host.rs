//! Calls into the TypeType server through its guarded HTTP host functions.

use crate::protocol::{BAD_INPUT, BLOCKED, NOT_FOUND, Report, UNAVAILABLE};
use crate::service::Http;
use extism_pdk::{Json, host_fn};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Serialize)]
struct FetchRequest<'a> {
    url: &'a str,
    headers: BTreeMap<&'static str, &'static str>,
    #[serde(rename = "timeoutMs", skip_serializing_if = "Option::is_none")]
    timeout_ms: Option<u32>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct FetchResponse {
    status: u16,
    body: String,
    error: Option<FetchError>,
}

#[derive(Deserialize, Default, Clone)]
#[serde(default)]
struct FetchError {
    code: String,
    detail: String,
}

#[host_fn]
extern "ExtismHost" {
    fn tt_http_fetch(req: Json<FetchRequest<'_>>) -> Json<FetchResponse>;
    fn tt_http_fetch_all(reqs: Json<Vec<FetchRequest<'_>>>) -> Json<Vec<FetchResponse>>;
}

pub struct ServerHttp;

impl Http for ServerHttp {
    fn get(&self, url: &str) -> Result<String, Report> {
        let req = get_request(url, None);
        let Json(res) = unsafe { tt_http_fetch(Json(req)) }.map_err(|e| Report::new(UNAVAILABLE, e.to_string()))?;
        answer(url, res)
    }

    fn get_all(&self, urls: &[String], timeout_ms: u32) -> Vec<Result<String, Report>> {
        if urls.is_empty() {
            return Vec::new();
        }
        let reqs = urls.iter().map(|u| get_request(u, Some(timeout_ms))).collect();
        match unsafe { tt_http_fetch_all(Json(reqs)) } {
            Ok(Json(res)) if res.len() == urls.len() => urls.iter().zip(res).map(|(u, r)| answer(u, r)).collect(),
            Ok(Json(mut res)) => {
                let r = res.pop().unwrap_or_default();
                urls.iter()
                    .map(|u| {
                        answer(
                            u,
                            FetchResponse {
                                error: r.error.clone(),
                                ..Default::default()
                            },
                        )
                    })
                    .collect()
            }
            Err(e) => urls
                .iter()
                .map(|_| Err(Report::new(UNAVAILABLE, e.to_string())))
                .collect(),
        }
    }
}

fn get_request(url: &str, timeout_ms: Option<u32>) -> FetchRequest<'_> {
    let mut headers = BTreeMap::new();
    headers.insert("Accept", "application/json");
    FetchRequest {
        url,
        headers,
        timeout_ms,
    }
}

fn answer(url: &str, res: FetchResponse) -> Result<String, Report> {
    if let Some(e) = res.error {
        let code = match e.code.as_str() {
            "timeout" | "network" | "too_large" | "too_many_requests" => UNAVAILABLE,
            _ => BAD_INPUT,
        };
        return Err(Report::new(code, format!("{url}: {} {}", e.code, e.detail)));
    }
    status(url, res.status)?;
    Ok(res.body)
}

pub fn status(url: &str, code: u16) -> Result<(), Report> {
    match code {
        200..=299 => Ok(()),
        400 | 404 | 410 => Err(Report::new(NOT_FOUND, format!("{url}: HTTP {code}"))),
        401 | 403 | 451 => Err(Report::new(BLOCKED, format!("{url}: HTTP {code}"))),
        _ => Err(Report::new(UNAVAILABLE, format!("{url}: HTTP {code}"))),
    }
}
