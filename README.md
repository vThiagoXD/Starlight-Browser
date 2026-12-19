# Starlight

A minimalist, fast and privacy-minded browser written in **Rust**. It uses the system
WebView2 (Microsoft Edge engine) for rendering and a small, framework-free HTML/CSS/JS
interface drawn by [`wry`](https://github.com/tauri-apps/wry) and [`tao`](https://github.com/tauri-apps/tao).

> Starlight is an independent hobby project. It is **not affiliated with** Zen Browser,
> Helium, Google, Microsoft, DuckDuckGo, Brave or Bing. Those names belong to their owners.
> The search-engine marks in the settings are small simplified drawings used only to
> identify each option.

## Features

- Floating sidebar that slides in from the edge, vertical tabs, pinned tabs, folders and split view
- Command bar (`Ctrl+T` / `Ctrl+L`), bookmarks, history and a downloads panel
- Home page without tabs: greeting, clock, wallpaper (with adjustable blur) and a local profile
- Light / dark / automatic mode, colour themes, six interface languages
- Mini media player (play/pause, seek, volume, previous/next)
- Performance profiles: tab suspension, reduced memory for hidden tabs, site isolation
- Built-in ad and tracker blocking (including YouTube ads), HTTPS upgrade, blocked executable downloads

## Build

Requirements: Windows 10/11, the [WebView2 Runtime](https://developer.microsoft.com/microsoft-edge/webview2/)
(already included in Windows 11) and a recent stable Rust toolchain.

```powershell
cargo build --release --locked
```

The executable is `target\release\starlight.exe`.

## Security model

What Starlight does:

- Web pages cannot send commands to the browser. Keyboard shortcuts are read by the browser
  itself; the only message a page may send is validated media information for the mini player.
- Browser UI panels cannot navigate to web pages and have developer tools disabled in release builds.
- Per-site process isolation, SmartScreen, tracking prevention (balanced by default), `Sec-GPC`,
  HTTPS upgrade, permission prompts denied by default, password/autofill saving disabled.
- Downloads of executable and script file types are blocked by default.
- Dependencies are pinned by `Cargo.lock`, audited with `cargo audit` in CI and kept up to date by Dependabot.

What it does **not** do:

- It has **not** had an independent security audit. Do not rely on it for high-risk accounts.
- It is not a hardened browser: security fixes for the web engine come from the installed WebView2 Runtime,
  so keep Windows / Edge updates enabled.
- Some websites (notably Google sign-in) may refuse embedded browsers.
- History, bookmarks and the local profile are stored unencrypted in your user profile
  (`%APPDATA%\.starlight-*.json`). Cookies live in the standard WebView2 profile folder.

Starlight has no telemetry and no accounts server: the "account" is a local name, colour and photo.
See [SECURITY.md](SECURITY.md) to report a vulnerability.

## Credits and licenses

- Starlight is released under the [MIT License](LICENSE).
- Interface font: [JetBrains Mono](https://github.com/JetBrains/JetBrainsMono), SIL Open Font License 1.1
  (`assets/JetBrainsMono-OFL.txt`).
- See [THIRD_PARTY.md](THIRD_PARTY.md) for the Rust dependencies.
