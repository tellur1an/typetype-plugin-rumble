# Writing a TypeType plugin

A TypeType plugin adds a video service to a TypeType server. It is a WebAssembly module that the server runs in a
sandbox (Extism). Every app (web, Android, TV, Kodi) then shows the service with no app update. This repository is
a working plugin with fake data: change it into the service you want, step by step, and check each step with the
commands below.

## Rules that are never optional

- The plugin reads public data only. No account, no login, no cookies, no paywall or DRM workaround, nothing that
  breaks the service's terms.
- Ask for the fewest hosts that work. Every host goes in the manifest and the server admin approves each one.
- Never panic and never block: return an error report instead. A panic ends the call as `plugin_error`, and
  repeated failures pause the plugin on the server.
- No secrets in the code or the manifest. Settings are visible to the admin.
- Keep the license free (an SPDX id) and the repository public: the index only lists public, attested builds.
  The template itself is MIT-0, so the plugin may take any free license its author chooses.

## What is in this repository

- `src/lib.rs`: the exported functions and the manifest.
- `src/service.rs`: the service itself, with the fake catalog to replace, and its unit tests.
- `src/protocol.rs`: the protocol v1 types. Do not change their JSON shape: the server reads exactly these fields.
- `.github/workflows/release.yml`: on a `v*` tag, tests, builds the `.wasm`, checks it with the server engine,
  attests the build and publishes the release. It must stay on GitHub Actions: only they sign the attestation the
  index checks.
- `.woodpecker/ci.yaml`: the same checks on every push and pull request, for the template's own Woodpecker CI. Keep
  it if you use Woodpecker, otherwise delete it or port it to your own CI.

## First changes

1. In `Cargo.toml`, set `name`, `description` and `license`. Put the crate name, with `-` replaced by `_`, in
   `CRATE` in `.github/workflows/release.yml` and in the `.wasm` path of `.woodpecker/ci.yaml`.
2. In `src/lib.rs`, set the manifest `id` (a reversed domain you control, or `io.github.<you>.<service>`),
   `name`, `description`, `license` and `homepage` (https).
3. In `src/service.rs`, set `HOST` and replace `catalog()` with real requests.

## The manifest

`manifest()` in `src/lib.rs` is what the server reads before anything else. The `info` export returns it.

- `id`, `version` (taken from `Cargo.toml`), `api` (always `1`), `name` (at most 60 characters), `description`
  (at most 500), `license` (SPDX), `homepage` (optional, https).
- `capabilities`: the functions the plugin answers, from `search`, `video`, `channel`, `comments`, `trending`.
  Declare only what you export.
- `network`, three lists of host names (`example.org`), wildcards (`*.example.org`) or `setting:<key>` to take the
  hosts from a list setting, at most 64 entries each:
  - `fetch`: hosts the plugin may call;
  - `media`: hosts of the images and video files it returns (the server relays them); `*` means any public host
    and the admin sees it as such;
  - `urls`: hosts of the links the plugin owns; the server sends it every link on these hosts. At least one.
- `settings` (optional, at most 16): `{key, label, description, type, default}` with `type` one of `string`,
  `list`, `bool`. Read them with `extism_pdk::config::get(key)`: a string comes as it is, a list or a bool as JSON.
- `tests` (at most 8): calls the server runs before it activates a version, such as
  `{"function": "search", "input": {"query": "example"}, "nonEmpty": true}`. They must pass against the real
  service.

## The functions

Each export takes one JSON object and returns `{"ok": value}` or `{"error": {"code": ..., "detail": ...}}`
(`Envelope` in `src/protocol.rs`). `page` is an opaque string: return `nextPage` and the server gives it back for
the next page; empty means the first page, an empty `nextPage` means the last.

| Export | Input | Returns |
| --- | --- | --- |
| `info` | nothing | the manifest |
| `search` | `{query, page}` | `SearchPage {items, nextPage}` |
| `video` | `{url}` | `Video`: the item fields, `description`, counts, `tags`, `category`, `license`, `streams {hls, dash, files}`, `subtitles` |
| `channel` | `{url, page}` | `Channel {url, name, avatarUrl, description, subscriberCount, bannerUrl, videos, nextPage}` |
| `comments` | `{url, page}` | `CommentPage {comments, nextPage, disabled}` |
| `trending` | `{page}` | `SearchPage` |
| `resolve_url` | `{url}` | `{kind}` with `video`, `channel` or `unknown`; optional, without it every link is a video |

Streams: give `hls` (a master playlist) or `dash` (an MPD) when the service has one, else `files` with `kind`
`muxed`, `video` or `audio`, `mimeType`, `height`, `fps` and `contentLength`. Use absolute https URLs on hosts listed in
`network.media`.

## Errors

Report who is at fault with one of these codes. The apps show the matching message and name your plugin:

| Code | When | Apps show |
| --- | --- | --- |
| `not_found` | the video, channel or page does not exist | `upstream_not_found` |
| `blocked` | the service refuses (401, 403, 451, region) | `upstream_blocked` |
| `unavailable` | the service is down, slow or answers 5xx | `upstream_unavailable` (retryable) |
| `bad_input` | the request makes no sense for this service | `plugin_bad_input` |
| `unsupported` | the service has no such thing | `plugin_unsupported` |

Any other code, or output that does not match the protocol, becomes `plugin_invalid_output`. The `detail` is only
for the admin: put the URL and the status in it.

## Calling the service

The only network access is the host function `tt_http_fetch` (and `tt_http_fetch_all` for up to 8 requests at
once). Declare them with `#[host_fn] extern "ExtismHost"`:

- request `{method, url, headers, body, timeoutMs}` (GET by default, `timeoutMs` only shortens the 10 s limit);
- response `{status, url, headers, body}` or `{error: {code, detail}}` with `timeout`, `network`, `too_large`,
  `too_many_redirects`, `too_many_requests`, `private_address`, `bad_url` or `bad_request`.

Limits per call: 10 s in total, 24 requests, 4 MiB per response, 3 redirects, public addresses only, and only the
hosts of `network.fetch`. Map a fetch error to `unavailable`, and an HTTP status as in the table above.
`tt_kv_get` and `tt_kv_set` (`{key, value, ttlSeconds}`, at most one day) keep small values between calls, such as
a token the service hands out to every visitor.

## Check every step

```sh
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test
cargo build --release --target wasm32-unknown-unknown
```

Then run the plugin in the same engine and limits as the server, with the `typetype-plugin` tool from
TypeType-Server-Go:

```sh
git clone --depth 1 --branch dev https://github.com/TypeType-Video/TypeType-Server-Go
(cd TypeType-Server-Go && go build -o ../typetype-plugin ./cmd/typetype-plugin)
WASM=target/wasm32-unknown-unknown/release/<crate>.wasm
./typetype-plugin validate $WASM            # the manifest and the hosts, as the admin will see them
./typetype-plugin test $WASM                # the manifest tests, against the real service
./typetype-plugin run $WASM search "query"  # any function: search, video, channel, comments, trending, resolve
./typetype-plugin run -settings settings.json -v $WASM video "https://..."
./typetype-plugin protocol                  # every function, type and limit, from the server's own types
```

`-settings` takes a JSON object of setting values, `-v` prints the plugin logs. Before you call the work done,
run `test` and one `run` of every capability against the real service, and check that a missing video gives
`upstream_not_found`.

## Try it in a TypeType server

As an admin of your own server, send the build to `POST /admin/plugins/upload` with `{"wasm": "<base64>"}`. The
first answer is `409 plugin_approval_required` with the hosts to approve: send the same body again with
`"approve": <that policy>`. The service then shows in every app. A `409 plugin_host_taken` means another plugin in
service already owns the links of one of your `network.urls` hosts: disable it, or claim other hosts.

## Publish

1. For an icon in the catalog, add a square PNG named `icon.png` at the root: 64 to 512 pixels wide, at most
   64 KiB. Never SVG, which the index refuses. Without it, the catalog shows a neutral puzzle piece.
2. Push to a public repository. Set `version` in `Cargo.toml`, then push the tag `v<version>`: the CI attests the
   build and publishes a release with the `.wasm`.
3. Open a pull request on TypeType-Video/TypeType-Plugins that adds `community/<name>.toml`, as its
   `CONTRIBUTING.md` says, with the files `tools/build_index.py --tool ./typetype-plugin` generates.
4. The index CI checks the attestation, the manifest and the tests again. A new version is a new
   `[[versions]]` block; keep the older ones.
