# TypeType Plugin: Rumble

A [TypeType](https://github.com/TypeType-Video/TypeType) WebAssembly plugin for **Rumble** search, channels, and live/VOD HLS playback using Rumble's public JSON endpoints (`service.php?api=7`, `oembed.json`, and `embedJS/u3`).

## Capabilities

- **Trending** uses the paginated public live directory, with a search fallback if the first page is unavailable.
- **Search**: Combines paginated video search and channel autocomplete with verified badges, avatars and follower counts.
- **Channel**: Reads paginated uploads directly from the public channel grids and matches the full creator URL (`https://rumble.com/c/<slug>` and `https://rumble.com/user/<slug>`).
- **Video**: Resolves `https://rumble.com/v...` and `https://rumble.com/embed/...` links via `oembed.json` + `embedJS/u3` to direct HLS/MP4 streams (both VOD and live DVR).

Watch pages include WebVTT captions and separate AAC audio when available. Videos found in the creator’s recent uploads also show votes, tags and view counts. Up to 12 other uploads appear as related videos. Playback can proceed when optional creator metadata is unavailable.

## Build & Upload

```sh
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test
cargo build --release --target wasm32-unknown-unknown
./upload.sh
```
