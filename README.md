# TypeType Plugin: Rumble

A [TypeType](https://github.com/TypeType-Video/TypeType) WebAssembly plugin for **Rumble** search, channels, and live/VOD HLS playback using Rumble's public JSON endpoints (`service.php?api=7`, `oembed.json`, and `embedJS/u3`).

## Capabilities

- **Search**: Searches Rumble videos via `service.php?api=7&name=media.search`.
- **Channel**: Fetches channel metadata and featured/live video via `search.autocomplete`, combined with channel-filtered `media.search` results (`https://rumble.com/c/<slug>` and `https://rumble.com/user/<slug>`).
- **Video**: Resolves `https://rumble.com/v...` and `https://rumble.com/embed/...` links via `oembed.json` + `embedJS/u3` to direct HLS/MP4 streams (both VOD and live DVR).

## Build & Upload

```sh
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test
cargo build --release --target wasm32-unknown-unknown
./upload.sh
```
