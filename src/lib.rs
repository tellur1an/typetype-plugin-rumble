//! Rumble plugin for TypeType: search, channels, and live/VOD HLS playback.

mod api;
pub mod links;
pub mod protocol;
pub mod service;

#[cfg(target_arch = "wasm32")]
mod host;

#[cfg(target_arch = "wasm32")]
mod exports {
    use crate::host::ServerHttp;
    use crate::protocol::{Channel, Envelope, PageRequest, Resolved, SearchPage, SearchRequest, UrlRequest, Video};
    use crate::service::Service;
    use extism_pdk::{FnResult, Json, plugin_fn};
    use serde_json::Value;

    fn service() -> Service<ServerHttp> {
        Service { http: ServerHttp }
    }

    #[plugin_fn]
    pub fn info() -> FnResult<Json<Envelope<Value>>> {
        Ok(Json(Envelope::Ok(crate::manifest())))
    }

    #[plugin_fn]
    pub fn resolve_url(Json(req): Json<UrlRequest>) -> FnResult<Json<Envelope<Resolved>>> {
        Ok(Json(Envelope::Ok(Resolved {
            kind: service().resolve(&req.url),
        })))
    }

    #[plugin_fn]
    pub fn search(Json(req): Json<SearchRequest>) -> FnResult<Json<Envelope<SearchPage>>> {
        Ok(Json(service().search(&req.query, &req.page).into()))
    }

    #[plugin_fn]
    pub fn video(Json(req): Json<UrlRequest>) -> FnResult<Json<Envelope<Video>>> {
        Ok(Json(service().video(&req.url).into()))
    }

    #[plugin_fn]
    pub fn channel(Json(req): Json<UrlRequest>) -> FnResult<Json<Envelope<Channel>>> {
        Ok(Json(service().channel(&req.url, &req.page).into()))
    }

    #[plugin_fn]
    pub fn trending(Json(req): Json<PageRequest>) -> FnResult<Json<Envelope<SearchPage>>> {
        Ok(Json(service().trending(&req.page).into()))
    }
}

/// The manifest the server reads before it runs anything else.
pub fn manifest() -> serde_json::Value {
    serde_json::json!({
        "id": "com.tellur1an.rumble",
        "version": env!("CARGO_PKG_VERSION"),
        "api": 1,
        "name": "Rumble",
        "description": "Rumble videos, livestreams, channels, and search.",
        "license": "MIT",
        "homepage": "https://github.com/tellur1an/typetype-plugin-rumble",
        "capabilities": ["search", "video", "channel", "trending"],
        "network": {
            "fetch": ["rumble.com"],
            "media": ["rumble.com", "*.rumble.com", "*.cdn.rumble.cloud", "*.rumble.cloud"],
            "urls": ["rumble.com", "www.rumble.com"]
        },
        "tests": [
            {"function": "trending", "input": {}, "nonEmpty": true},
            {"function": "search", "input": {"query": "news"}, "nonEmpty": true}
        ]
    })
}

#[cfg(test)]
mod tests {
    #[test]
    fn manifest_declares_capabilities_and_hosts() {
        let m = crate::manifest();
        assert_eq!(m["id"], "com.tellur1an.rumble");
        assert_eq!(m["version"], env!("CARGO_PKG_VERSION"));
        assert_eq!(
            m["capabilities"],
            serde_json::json!(["search", "video", "channel", "trending"])
        );
    }
}
