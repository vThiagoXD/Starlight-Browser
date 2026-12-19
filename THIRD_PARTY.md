# Third-party software

Starlight is built with the following components. Exact versions are pinned in `Cargo.lock`.

| Component | License |
|---|---|
| tao, wry (Tauri project) | MIT OR Apache-2.0 |
| webview2-com, windows (Microsoft windows-rs) | MIT OR Apache-2.0 |
| serde_json | MIT OR Apache-2.0 |
| gtk-rs crates (Linux builds only) | MIT |
| JetBrains Mono (font, embedded) | SIL OFL 1.1 — `assets/JetBrainsMono-OFL.txt` |

To list the full license set of every transitive crate, run `cargo install cargo-license` and then `cargo license`.
