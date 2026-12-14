# TypeType Plugin: Rumble

A [TypeType](https://github.com/TypeType-Video/TypeType) WebAssembly plugin for **Rumble** search, channels, and live/VOD HLS playback using Rumble's public JSON endpoints (`service.php?api=7`, `oembed.json`, and `embedJS/u3`).

## Capabilities

- **Search**: Combines video search and channel autocomplete with verified badges, avatars and follower counts.
- **Channel**: Reads paginated uploads directly from the public channel grids and matches the full creator URL (`https://rumble.com/c/<slug>` and `https://rumble.com/user/<slug>`).
- **Video**: Resolves `https://rumble.com/v...` and `https://rumble.com/embed/...` links via `oembed.json` + `embedJS/u3` to direct HLS/MP4 streams (both VOD and live DVR).

TypeType 1.23 can show channel cards in search and up to 12 other recordings from the same creator on the watch page. Playback can proceed when optional creator metadata is unavailable.

## Build & Upload

```sh
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test
cargo build --release --target wasm32-unknown-unknown
./upload.sh
```
