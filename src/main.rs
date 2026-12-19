#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::time::{Duration, Instant};
mod shield;
use serde_json::{json, Value};
use tao::{
    dpi::{LogicalPosition, LogicalSize},
    event::{Event, WindowEvent},
    event_loop::{ControlFlow, EventLoopBuilder, EventLoopProxy},
    window::{Window, WindowBuilder},
};
use wry::{PageLoadEvent, Rect, WebView, WebViewBuilder};

const GAP: f64 = 8.0;
const TOP: f64 = 44.0;

// Recorta las esquinas de la ventana nativa que contiene cada página.
#[cfg(target_os = "windows")]
fn round(view: &WebView, w: f64, h: f64, scale: f64, hole: Option<(f64, f64)>, inset: f64, lift: f64) {
    use wry::WebViewExtWindows;
    #[link(name = "gdi32")]
    extern "system" { fn CreateRoundRectRgn(a: i32, b: i32, c: i32, d: i32, e: i32, f: i32) -> *mut core::ffi::c_void;
        fn CombineRgn(d: *mut core::ffi::c_void, a: *mut core::ffi::c_void, b: *mut core::ffi::c_void, mode: i32) -> i32;
        fn DeleteObject(o: *mut core::ffi::c_void) -> i32; }
    #[link(name = "user32")]
    extern "system" { fn SetWindowRgn(w: *mut core::ffi::c_void, r: *mut core::ffi::c_void, redraw: i32) -> i32; }
    let mut hwnd = windows::Win32::Foundation::HWND::default();
    unsafe {
        if view.controller().ParentWindow(&mut hwnd).is_ok() {
            let d = (24.0 * scale) as i32;
            let region = CreateRoundRectRgn((inset * scale) as i32, ((inset + lift) * scale) as i32, ((w - inset) * scale) as i32 + 1, ((h - inset) * scale) as i32 + 1, d, d);
            if let Some((from, to)) = hole {
                let r = (32.0 * scale) as i32;
                let cut = CreateRoundRectRgn((from * scale) as i32, (2.0 * scale) as i32, (to * scale) as i32 + 1, ((h - 2.0) * scale) as i32 + 1, r, r);
                CombineRgn(region, region, cut, 4); // RGN_DIFF
                DeleteObject(cut);
            }
            SetWindowRgn(hwnd.0 as _, region, 1);
        }
    }
}
#[cfg(not(target_os = "windows"))]
fn round(_: &WebView, _: f64, _: f64, _: f64, _: Option<(f64, f64)>, _: f64, _: f64) {}

// (clave, portada, prefijo de búsqueda)
const ENGINES: [(&str, &str, &str); 4] = [
    ("duckduckgo", "https://duckduckgo.com/", "https://duckduckgo.com/?q="),
    ("google", "https://www.google.com/", "https://www.google.com/search?q="),
    ("brave", "https://search.brave.com/", "https://search.brave.com/search?q="),
    ("bing", "https://www.bing.com/", "https://www.bing.com/search?q="),
];

fn font_css() -> String {
    let face = |weight: u32, bytes: &[u8]| format!("@font-face{{font-family:'JetBrains Mono';font-weight:{weight};src:url(data:font/woff2;base64,{}) format('woff2')}}", base64(bytes));
    face(400, include_bytes!("../assets/JetBrainsMono-Regular.woff2")) + &face(700, include_bytes!("../assets/JetBrainsMono-Bold.woff2"))
}

static ISOLATION: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(true);
static HWACCEL: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(true);

fn browser_args() -> String {
    use std::sync::atomic::Ordering::Relaxed;
    let mut args = String::from("--disable-features=msWebOOUI,msPdfOOUI --enable-smooth-scrolling");
    if ISOLATION.load(Relaxed) { args += " --site-per-process"; }
    if !HWACCEL.load(Relaxed) { args += " --disable-gpu"; }
    args
}

#[cfg(target_os = "windows")]
fn pick_image(owner: isize) -> Option<std::path::PathBuf> {
    #[repr(C)]
    struct Ofn { size: u32, owner: isize, inst: isize, filter: *const u16, custom: *mut u16, max_custom: u32, filter_index: u32, file: *mut u16, max_file: u32,
        title_buf: *mut u16, max_title: u32, dir: *const u16, title: *const u16, flags: u32, off: u16, ext: u16, def_ext: *const u16, cust: isize, hook: isize,
        template: *const u16, reserved: *mut core::ffi::c_void, reserved2: u32, flags_ex: u32 }
    #[link(name = "comdlg32")]
    extern "system" { fn GetOpenFileNameW(o: *mut Ofn) -> i32; }
    let wide = |s: &str| s.encode_utf16().chain(std::iter::once(0)).collect::<Vec<u16>>();
    let filter: Vec<u16> = "Imágenes\0*.png;*.jpg;*.jpeg;*.webp;*.gif;*.bmp\0\0".encode_utf16().collect();
    let (dir, title) = (wide(&downloads_dir().to_string_lossy()), wide("Elegir foto de perfil"));
    let mut buf = vec![0u16; 1024];
    let mut o = Ofn { size: std::mem::size_of::<Ofn>() as u32, owner, inst: 0, filter: filter.as_ptr(), custom: std::ptr::null_mut(), max_custom: 0, filter_index: 1,
        file: buf.as_mut_ptr(), max_file: 1024, title_buf: std::ptr::null_mut(), max_title: 0, dir: dir.as_ptr(), title: title.as_ptr(), flags: 0x1000 | 0x800 | 0x80000 | 0x8,
        off: 0, ext: 0, def_ext: std::ptr::null(), cust: 0, hook: 0, template: std::ptr::null(), reserved: std::ptr::null_mut(), reserved2: 0, flags_ex: 0 };
    unsafe { if GetOpenFileNameW(&mut o) == 0 { return None; } }
    let len = buf.iter().position(|&c| c == 0)?;
    Some(std::path::PathBuf::from(String::from_utf16_lossy(&buf[..len])))
}
#[cfg(not(target_os = "windows"))]
fn pick_image(_: isize) -> Option<std::path::PathBuf> { None }

// Trae los datos de las versiones anteriores (Brisa) sin pisar los nuevos.
fn migrate() {
    let dir = config_path().with_file_name("");
    for (old, new) in [(".brisa.json", ".starlight.json"), (".brisa-session.json", ".starlight-session.json"), (".brisa-data.json", ".starlight-data.json"), (".brisa-wall", ".starlight-wall")] {
        let (from, to) = (dir.join(old), dir.join(new));
        if from.exists() && !to.exists() { let _ = std::fs::rename(from, to); }
    }
}

// Solo imágenes en base64: nada más entra en el estilo de la página de inicio.
fn valid_image(data: &str) -> bool {
    ["data:image/png;base64,", "data:image/jpeg;base64,", "data:image/webp;base64,", "data:image/gif;base64,"]
        .iter().find_map(|p| data.strip_prefix(p)).is_some_and(|rest| rest.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'+' | b'/' | b'=')))
}

fn page(html: &str) -> String {
    html.replace("/*I18N*/", include_str!("i18n.js")).replace("/*FONT*/", &font_css())
}

fn mime(ext: &str) -> &'static str {
    match ext { "jpg" | "jpeg" => "image/jpeg", "png" => "image/png", "webp" => "image/webp", "gif" => "image/gif", _ => "image/bmp" }
}

fn base64(data: &[u8]) -> String {
    const T: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(data.len() * 4 / 3 + 4);
    for c in data.chunks(3) {
        let n = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
        for i in 0..4 { out.push(if i <= c.len() { T[(n >> (18 - 6 * i)) as usize & 63] as char } else { '=' }); }
    }
    out
}

fn wall_path() -> std::path::PathBuf {
    config_path().with_file_name(".starlight-wall")
}

fn config_path() -> std::path::PathBuf {
    let base = std::env::var_os("APPDATA").or_else(|| std::env::var_os("HOME")).unwrap_or_default();
    std::path::PathBuf::from(base).join(".starlight.json")
}

fn session_path() -> std::path::PathBuf {
    config_path().with_file_name(".starlight-session.json")
}

fn data_path() -> std::path::PathBuf {
    config_path().with_file_name(".starlight-data.json")
}

fn load_data() -> Value {
    std::fs::read_to_string(data_path()).ok().and_then(|s| serde_json::from_str::<Value>(&s).ok())
        .filter(|d| d["history"].is_array() && d["marks"].is_array())
        .unwrap_or_else(|| json!({ "history": [], "marks": [] }))
}

fn load_config() -> Value {
    let mut c = json!({ "engine": "duckduckgo", "accent": "#d0d0d5", "width": 250, "right": false, "anim": true, "autohide": true, "theme": "gris", "sleep": 5, "restore": true, "startHome": true, "showHome": true, "zoom": 100, "blockExe": true, "adblock": true, "https": true, "permissions": true, "wipeExit": false, "mode": "oscuro", "welcomed": false, "account": null, "hLogo": true, "hSearch": true, "hGreeting": true, "hClock": "normal", "wall": "none", "gearHide": false, "urlFull": false, "tracking": "balanced", "font": "mono", "lowMem": true, "isolation": true, "hwAccel": true, "profile": "equilibrado", "lang": "es", "tabAnim": "up", "wallBlur": 0 });
    if let Some(saved) = std::fs::read_to_string(config_path()).ok().and_then(|s| serde_json::from_str::<Value>(&s).ok()) {
        for (k, v) in c.as_object_mut().unwrap() {
            if let Some(n) = saved.get(k) { *v = n.clone(); }
        }
    }
    c["width"] = json!(c["width"].as_f64().unwrap_or(250.0).clamp(160.0, 450.0));
    c
}
const SPACES: usize = 3;

// Atajos, inyectados en la barra lateral y en cada página.
const KEYS: &str = r#"
addEventListener('keydown', e => {
  if (!(e.ctrlKey || e.metaKey)) return;
  const k = e.shiftKey && e.key.toLowerCase() === 't' ? 'reopen' : { ',':'menu', t:'new', w:'close', s:'compact', e:'split', l:'url', r:'reload', d:'dup', b:'mark', Tab:'next' }[e.key.length === 1 ? e.key.toLowerCase() : e.key];
  if (!k) return;
  e.preventDefault();
  window.ipc.postMessage(k);
}, true);
"#;

const PAGE: &str = r#"
addEventListener('DOMContentLoaded', () => document.documentElement.style.scrollBehavior = 'smooth');
"#;

#[cfg(target_os = "windows")]
fn raise(view: &WebView) {
    use wry::WebViewExtWindows;
    #[link(name = "user32")]
    extern "system" { fn SetWindowPos(w: *mut core::ffi::c_void, after: isize, x: i32, y: i32, cx: i32, cy: i32, flags: u32) -> i32; }
    let mut hwnd = windows::Win32::Foundation::HWND::default();
    unsafe {
        if view.controller().ParentWindow(&mut hwnd).is_ok() {
            SetWindowPos(hwnd.0 as _, 0, 0, 0, 0, 0, 0x0001 | 0x0002); // al frente, sin mover
        }
    }
}
#[cfg(not(target_os = "windows"))]
fn raise(_: &WebView) {}

fn downloads_dir() -> std::path::PathBuf {
    std::path::PathBuf::from(std::env::var_os("USERPROFILE").or_else(|| std::env::var_os("HOME")).unwrap_or_default()).join("Downloads")
}

#[cfg(target_os = "windows")]
fn set_muted(view: &WebView, muted: bool) {
    use webview2_com::Microsoft::Web::WebView2::Win32::ICoreWebView2_8;
    use windows::core::Interface;
    use wry::WebViewExtWindows;
    unsafe {
        if let Ok(core) = view.controller().CoreWebView2().and_then(|c| c.cast::<ICoreWebView2_8>()) {
            let _ = core.SetIsMuted(muted);
        }
    }
}
#[cfg(not(target_os = "windows"))]
fn set_muted(_: &WebView, _: bool) {}

#[cfg(target_os = "windows")]
fn cursor(window: &Window) -> Option<(f64, f64, bool)> {
    use tao::platform::windows::WindowExtWindows;
    #[repr(C)]
    struct Point { x: i32, y: i32 }
    #[link(name = "user32")]
    extern "system" {
        fn GetCursorPos(p: *mut Point) -> i32;
        fn ScreenToClient(w: isize, p: *mut Point) -> i32;
        fn GetAsyncKeyState(k: i32) -> i16;
    }
    let mut p = Point { x: 0, y: 0 };
    unsafe {
        if GetCursorPos(&mut p) == 0 || ScreenToClient(window.hwnd() as isize, &mut p) == 0 { return None; }
        Some((p.x as f64 / window.scale_factor(), p.y as f64 / window.scale_factor(), GetAsyncKeyState(1) < 0))
    }
}
#[cfg(not(target_os = "windows"))]
fn cursor(_: &Window) -> Option<(f64, f64, bool)> { None }

#[cfg(target_os = "windows")]
fn foreground(window: &Window) -> bool {
    use tao::platform::windows::WindowExtWindows;
    #[link(name = "user32")]
    extern "system" { fn GetForegroundWindow() -> isize; }
    unsafe { GetForegroundWindow() == window.hwnd() as isize }
}
#[cfg(not(target_os = "windows"))]
fn foreground(_: &Window) -> bool { true }

enum Msg {
    Media(u32, String),
    Secure(u32, String),
    Icon(u32, String),
    Panel(String),
    Download(String, bool),
    Ui(String),
    Key(String),
    Title(u32, String),
    Url(u32, String),
    Open(String),
}

struct Tab {
    id: u32,
    space: usize,
    title: String,
    url: String,
    pinned: bool,
    folder: String,
    home: String,
    icon: String,
    muted: bool,
    view: Option<WebView>, // None = suspendida, sin gastar memoria
    seen: Instant,
}

// Pide a WebView2 que las páginas ocultas usen menos memoria.
#[cfg(target_os = "windows")]
fn low_memory(view: &WebView, low: bool) {
    use webview2_com::Microsoft::Web::WebView2::Win32::*;
    use windows::core::Interface;
    use wry::WebViewExtWindows;
    let level = if low { COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_LOW } else { COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_NORMAL };
    unsafe {
        if let Ok(core) = view.controller().CoreWebView2().and_then(|c| c.cast::<ICoreWebView2_19>()) {
            let _ = core.SetMemoryUsageTargetLevel(level);
        }
    }
}
#[cfg(not(target_os = "windows"))]
fn low_memory(_: &WebView, _: bool) {}

#[cfg(target_os = "windows")]
fn playing_audio(view: &WebView) -> bool {
    use webview2_com::Microsoft::Web::WebView2::Win32::ICoreWebView2_8;
    use windows::core::Interface;
    use wry::WebViewExtWindows;
    let mut playing = windows::Win32::Foundation::BOOL::default();
    unsafe {
        if let Ok(core) = view.controller().CoreWebView2().and_then(|c| c.cast::<ICoreWebView2_8>()) {
            let _ = core.IsDocumentPlayingAudio(&mut playing);
        }
    }
    playing.as_bool()
}
#[cfg(not(target_os = "windows"))]
fn playing_audio(_: &WebView) -> bool { false }

struct Host {
    window: Window,
    #[cfg(target_os = "linux")]
    fixed: gtk::Fixed,
}

impl Host {
    fn new(window: Window) -> Self {
        #[cfg(target_os = "linux")]
        let fixed = {
            use gtk::prelude::*;
            use tao::platform::unix::WindowExtUnix;
            let fixed = gtk::Fixed::new();
            window.default_vbox().unwrap().pack_start(&fixed, true, true, 0);
            fixed.show_all();
            fixed
        };
        Host {
            window,
            #[cfg(target_os = "linux")]
            fixed,
        }
    }

    fn build(&self, b: WebViewBuilder) -> wry::Result<WebView> {
        #[cfg(target_os = "windows")]
        let b = {
            use wry::WebViewBuilderExtWindows;
            b.with_additional_browser_args(browser_args())
        };
        #[cfg(target_os = "linux")]
        {
            use wry::WebViewBuilderExtUnix;
            b.build_gtk(&self.fixed)
        }
        #[cfg(not(target_os = "linux"))]
        {
            b.build_as_child(&self.window)
        }
    }

    fn size(&self) -> LogicalSize<f64> {
        self.window.inner_size().to_logical(self.window.scale_factor())
    }
}

fn rect(x: f64, y: f64, w: f64, h: f64) -> Rect {
    Rect {
        position: LogicalPosition::new(x, y).into(),
        size: LogicalSize::new(w.max(1.0), h.max(1.0)).into(),
    }
}

struct App {
    host: Host,
    ui: WebView,
    proxy: EventLoopProxy<Msg>,
    tabs: Vec<Tab>,
    active: [u32; SPACES],
    space: usize,
    next_id: u32,
    hover: bool,
    switched: Option<Instant>,
    open_up: bool,
    tab_count: usize,
    ghost: Option<(WebView, Instant, f64, f64, f64)>,
    quit: bool,
    dl_away: Option<Instant>,
    shown: u32,
    from: f64,
    media: Option<(u32, Value)>,
    away: Option<Instant>,
    ctx: bool,
    menu_hold: Option<Instant>,
    prev_menu: bool,
    photo_files: Vec<(std::path::PathBuf, String)>,
    swept: Instant,
    palette: u8,
    closed: Vec<String>,
    saved: String,
    data: Value,
    panel: Option<WebView>,
    panel_h: f64,
    panel_ready: bool,
    panel_anim: Option<(Instant, bool)>,
    panel_rect: (f64, f64, f64, f64),
    split: Option<u32>,
    cfg: Value,
    menu: bool,
    x: f64,
    to: f64,
    start: Instant,
}

impl App {
    fn current(&self) -> Option<&Tab> {
        self.tabs.iter().find(|t| t.id == self.active[self.space])
    }

    fn engine(&self) -> (&'static str, &'static str, &'static str) {
        *ENGINES.iter().find(|e| self.cfg["engine"] == e.0).unwrap_or(&ENGINES[0])
    }

    fn width(&self) -> f64 {
        self.cfg["width"].as_f64().unwrap_or(250.0).clamp(160.0, 450.0)
    }

    fn target(&self) -> f64 {
        if self.compact() { GAP } else { self.width() }
    }

    fn shields(&self) {
        use std::sync::atomic::Ordering::Relaxed;
        shield::ADBLOCK.store(self.cfg["adblock"] != false, Relaxed);
        shield::PERMISSIONS.store(self.cfg["permissions"] != false, Relaxed);
        shield::STRICT.store(self.cfg["tracking"] == "strict", Relaxed);
    }

    // Sin pestañas, la barra lateral se queda fija.
    fn auto(&self) -> bool {
        cfg!(windows) && self.cfg["autohide"] == true
    }

    fn compact(&self) -> bool {
        self.auto() && !self.hover
    }

    // Muestra la barra al tocar el borde y la oculta un momento después de salir.
    fn watch_cursor(&mut self) -> bool {
        if !self.auto() || !foreground(&self.host.window) { return false; }
        let Some((x, y, pressed)) = cursor(&self.host.window) else { return false };
        let s = self.host.size();
        let d = if self.cfg["right"] == true { s.width - x } else { x };
        if !self.hover {
            if !pressed && y > TOP && y < s.height && (-2.0..=12.0).contains(&d) {
                self.hover = true;
                return true;
            }
        } else if pressed || self.ctx || self.palette == 3 || d <= self.width() + 14.0 && y >= 0.0 && y <= s.height {
            self.away = None;
        } else if self.away.get_or_insert_with(Instant::now).elapsed() >= Duration::from_millis(170) {
            (self.hover, self.away) = (false, None);
            return true;
        }
        false
    }

    // El panel de descargas se abre al pasar por la cajita y se cierra al salir.
    fn watch_downloads(&mut self) -> bool {
        if self.palette != 3 { self.dl_away = None; return false; }
        let Some((x, y, _)) = cursor(&self.host.window) else { return false };
        let s = self.host.size();
        let (px, py, w, _) = self.panel_rect;
        let inside = if self.cfg["right"] == true { x >= px - 4.0 } else { x <= px + w + 4.0 } && y >= py - 14.0 && y <= s.height;
        if inside { self.dl_away = None; return false; }
        if self.dl_away.get_or_insert_with(Instant::now).elapsed() >= Duration::from_millis(130) {
            (self.palette, self.dl_away) = (0, None);
            return true;
        }
        false
    }

    fn apply_mode(&self) {
        let mode = self.cfg["mode"].as_str().unwrap_or("oscuro");
        self.host.window.set_theme(match mode { "claro" => Some(tao::window::Theme::Light), "oscuro" => Some(tao::window::Theme::Dark), _ => None });
        for v in self.tabs.iter().filter_map(|t| t.view.as_ref()) { shield::scheme(v, mode); }
    }

    fn report(&mut self, id: u32, data: Value) {
        let text = |k: &str| data[k].as_str().unwrap_or("").chars().take(120).collect::<String>();
        let data = if data.is_object() {
            json!({ "title": text("title"), "artist": text("artist"), "playing": data["playing"] == true,
                "time": data["time"].as_f64().unwrap_or(0.0), "duration": data["duration"].as_f64().unwrap_or(0.0), "volume": data["volume"].as_f64().unwrap_or(1.0).clamp(0.0, 1.0) })
        } else { Value::Null };
        let current = self.media.as_ref().map(|m| m.0);
        if data.is_null() {
            if current == Some(id) { self.media = None; }
        } else if current.is_none() || current == Some(id) || data["playing"] == true {
            self.media = Some((id, data));
        }
        self.send_player();
    }

    fn send_player(&mut self) {
        let alive = |id| self.tabs.iter().any(|t| t.id == id && t.view.is_some());
        if self.media.as_ref().is_some_and(|m| !alive(m.0)) { self.media = None; }
        let state = self.media.as_ref().map(|(id, data)| {
            let muted = self.tabs.iter().any(|t| t.id == *id && t.muted);
            json!({ "id": id, "muted": muted, "data": data })
        });
        let _ = self.ui.evaluate_script(&format!("player({})", json!(state)));
    }

    // El comando y el número se validan: nada de la página llega como código.
    fn control(&self, value: &str) {
        let (cmd, number) = value.split_once(':').unwrap_or((value, "0"));
        if !["toggle", "next", "prev", "seek", "volume"].contains(&cmd) { return; }
        let number = number.parse::<f64>().ok().filter(|n| n.is_finite()).unwrap_or(0.0);
        let view = self.media.as_ref().and_then(|m| self.tabs.iter().find(|t| t.id == m.0)).and_then(|t| t.view.as_ref());
        if let Some(v) = view { let _ = v.evaluate_script(&format!("window.__starlightMedia && __starlightMedia('{cmd}', {number})")); }
    }

    fn save_session(&mut self) {
        let list: Vec<Value> = self.tabs.iter()
            .map(|t| json!({ "url": t.url, "pinned": t.pinned, "folder": t.folder, "home": t.home, "icon": t.icon, "muted": t.muted, "space": t.space, "title": t.title }))
            .collect();
        let text = json!(list).to_string();
        if text != self.saved && std::fs::write(session_path(), &text).is_ok() { self.saved = text; }
    }

    fn restore(&mut self) {
        let list: Vec<Value> = std::fs::read_to_string(session_path()).ok()
            .and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default();
        for v in list {
            let url = v["url"].as_str().unwrap_or("");
            if !url.starts_with("http") || (self.cfg["restore"] == false && v["pinned"] != true) { continue; }
            self.push_tab(url, None);
            if let Some(t) = self.tabs.last_mut() {
                t.pinned = v["pinned"] == true;
                t.home = v["home"].as_str().unwrap_or(url).into();
                t.icon = v["icon"].as_str().unwrap_or("").into();
                t.muted = v["muted"] == true;
                t.folder = v["folder"].as_str().unwrap_or("").into();
                t.title = v["title"].as_str().unwrap_or("").into();
            }
        }
        self.space = 0;
    }

    // 180 ms con desaceleración cúbica.
    fn tick(&mut self) {
        let target = self.target();
        if self.to != target {
            (self.from, self.to, self.start) = (self.x, target, Instant::now());
        }
        let p = if self.cfg["anim"] == false { 1.0 } else { (self.start.elapsed().as_secs_f64() / if self.to > self.from { 0.22 } else { 0.14 }).min(1.0) };
        self.x = if p >= 1.0 { target } else { self.from + (target - self.from) * (1.0 - (1.0 - p).powi(3)) };
    }

    // Recorta cada página visible: esquinas y hueco por donde asoma la barra.
    fn holes(&self) {
        let s = self.host.size();
        let (auto, width, scale) = (self.auto(), self.width(), self.host.window.scale_factor());
        let right = self.cfg["right"] == true;
        let left = if right { GAP } else if auto { GAP } else { width };
        let full = s.width - if auto { GAP } else { width } - GAP;
        let h = (s.height - TOP - GAP).max(1.0);
        let cur = self.active[self.space];
        let split = self.split.filter(|&i| i != cur);
        let half = (full - GAP) / 2.0;
        let p = ((self.x - GAP) / (width - GAP)).clamp(0.0, 1.0);
        let shift = (1.0 - p) * (width + 40.0);
        let hole_w = width - 4.0;
        for t in &self.tabs {
            let Some(v) = &t.view else { continue };
            let (bx, bw) = if t.id == cur {
                (left, if split.is_some() { half } else { full })
            } else if split == Some(t.id) {
                (left + half + GAP, half)
            } else {
                continue;
            };
            let from = if right { s.width - 10.0 - hole_w + shift } else { 10.0 - shift };
            let hole = (auto && p > 0.0).then(|| (from - bx, from + hole_w - bx));
            // Al cambiar de pestaña, la nueva se abre desde un poco más adentro.
            let t_in = self.switched.map_or(1.0, |s| (s.elapsed().as_secs_f64() / 0.22).min(1.0));
            let (mut inset, mut lift) = (0.0, 0.0);
            if t.id == cur {
                match self.cfg["tabAnim"].as_str().unwrap_or("up") {
                    "none" => {}
                    "up" if self.open_up => lift = h * (1.0 - t_in).powi(3), // sube desde abajo, rápido
                    _ => inset = 16.0 * (1.0 - t_in).powi(3),
                }
            }
            round(v, bw.max(1.0), h, scale, hole, inset, lift);
        }
    }

    fn set(&mut self, pair: &str) {
        let Some((k, v)) = pair.split_once('=') else { return };
        if self.cfg.get(k).is_none() { return; }
        self.cfg[k] = serde_json::from_str(v).unwrap_or_else(|_| json!(v));
        if let Err(e) = std::fs::write(config_path(), self.cfg.to_string()) {
            eprintln!("No se pudo guardar la configuración: {e}");
        }
    }

    fn window_title(&self, note: &str) {
        self.host.window.set_title(&format!("Starlight · {note}"));
    }

    fn zoom(&self) -> f64 {
        self.cfg["zoom"].as_f64().unwrap_or(100.0) / 100.0
    }

    fn make_view(&self, id: u32, url: &str) -> Option<WebView> {
        let (p1, p2, p3, p4) = (self.proxy.clone(), self.proxy.clone(), self.proxy.clone(), self.proxy.clone());
        let builder = WebViewBuilder::new()
            .with_hotkeys_zoom(true)
            .with_devtools(cfg!(debug_assertions))
            .with_navigation_handler({
                let p = self.proxy.clone();
                let https = self.cfg["https"] != false;
                move |u| {
                    let local = ["http://localhost", "http://127.", "http://192.168.", "http://10."].iter().any(|l| u.starts_with(l));
                    if !https || local || !u.starts_with("http://") { return true; }
                    let _ = p.send_event(Msg::Secure(id, u.replacen("http://", "https://", 1)));
                    false
                }
            })
            .with_initialization_script(if self.cfg["adblock"] != false { shield::YOUTUBE } else { "" })
            .with_download_started_handler({
                let p = self.proxy.clone();
                let guard = self.cfg["blockExe"] != false;
                move |_, path| {
                    let name = path.to_string_lossy().into_owned();
                    let stop = guard && shield::dangerous(&name);
                    let name = if stop { format!("{name} (bloqueado)") } else { name };
                    let _ = p.send_event(Msg::Download(name, stop));
                    !stop
                }
            })
            .with_download_completed_handler({
                let p = self.proxy.clone();
                move |_, path, ok| {
                    if let (Some(path), true) = (path, ok) { let _ = p.send_event(Msg::Download(path.to_string_lossy().into_owned(), true)); }
                }
            })
            .with_initialization_script(PAGE)
            .with_initialization_script(include_str!("media.js"))
            // Las páginas web solo pueden pedir atajos, nunca comandos de la UI.
            .with_ipc_handler(move |r| {
                let body = r.body();
                if let Some(data) = body.strip_prefix("media:") {
                    if data.len() < 4000 { let _ = p1.send_event(Msg::Media(id, data.to_string())); }
                    return;
                }
            })
            .with_document_title_changed_handler(move |t| { let _ = p2.send_event(Msg::Title(id, t)); })
            .with_on_page_load_handler(move |e, u| {
                if matches!(e, PageLoadEvent::Finished) { let _ = p3.send_event(Msg::Url(id, u)); }
            })
            .with_new_window_req_handler(move |u| {
                let _ = p4.send_event(Msg::Open(u));
                false
            });
        let view = self.host.build(builder).map_err(|e| eprintln!("No se pudo abrir la página: {e}")).ok();
        if let Some(v) = &view {
            let _ = v.zoom(self.zoom());
            let p = self.proxy.clone();
            shield::scheme(v, self.cfg["mode"].as_str().unwrap_or("oscuro"));
            let keys = self.proxy.clone();
            shield::keys(v, move |cmd| { let _ = keys.send_event(Msg::Key(cmd.to_string())); });
            shield::protect(v, move |icon| { let _ = p.send_event(Msg::Icon(id, icon)); });
            let _ = v.load_url(url);
        }
        view
    }

    fn push_tab(&mut self, url: &str, view: Option<WebView>) {
        let id = self.next_id;
        self.next_id += 1;
        self.tabs.push(Tab { id, space: self.space, title: "Nueva pestaña".into(), url: url.into(), pinned: false, folder: String::new(), home: String::new(), icon: String::new(), muted: false, view, seen: Instant::now() });
        self.active[self.space] = id;
    }

    fn view(&self) -> Option<&WebView> {
        self.current().and_then(|t| t.view.as_ref())
    }

    fn new_tab(&mut self, url: &str) {
        let view = self.make_view(self.next_id, url);
        self.push_tab(url, view);
    }

    // Carga las páginas visibles que estén suspendidas.
    fn wake(&mut self) {
        let shown = [Some(self.active[self.space]), self.split];
        for i in 0..self.tabs.len() {
            if !shown.contains(&Some(self.tabs[i].id)) { continue; }
            self.tabs[i].seen = Instant::now();
            if self.tabs[i].view.is_none() && !self.tabs[i].url.starts_with("starlight:") {
                let view = self.make_view(self.tabs[i].id, &self.tabs[i].url);
                self.tabs[i].view = view;
            }
        }
    }

    // Libera la memoria de las pestañas que llevan un rato sin verse.
    fn suspend(&mut self) {
        let minutes = self.cfg["sleep"].as_u64().unwrap_or(5);
        if minutes == 0 { return; }
        let shown = [Some(self.active[self.space]), self.split];
        for t in &mut self.tabs {
            if shown.contains(&Some(t.id)) || t.view.as_ref().is_some_and(playing_audio) {
                t.seen = Instant::now();
            } else if t.seen.elapsed() >= Duration::from_secs(minutes * 60) {
                t.view = None;
            }
        }
    }

    fn save_data(&self) {
        if let Err(e) = std::fs::write(data_path(), self.data.to_string()) { eprintln!("No se pudo guardar: {e}"); }
    }

    fn remember(&mut self, url: &str, title: &str) {
        if !url.starts_with("http") { return; }
        if let Some(h) = self.data["history"].as_array_mut() {
            h.retain(|e| e["url"] != url);
            h.insert(0, json!({ "url": url, "title": title }));
            h.truncate(300);
        }
        self.save_data();
    }

    fn mark(&mut self) {
        let Some((url, title)) = self.current().map(|t| (t.url.clone(), t.title.clone())) else { return };
        if let Some(m) = self.data["marks"].as_array_mut() {
            let before = m.len();
            m.retain(|e| e["url"] != url.as_str());
            if m.len() == before { m.insert(0, json!({ "url": url, "title": title })); }
        }
        self.save_data();
    }

    fn open_panel(&mut self, kind: u8) {
        self.menu = false;
        self.palette = kind;
        let tabs: Vec<Value> = self.tabs.iter().map(|t| json!({ "id": t.id, "title": t.title, "url": t.url })).collect();
        let q = if kind == 2 { self.current().filter(|t| !t.url.starts_with("starlight:")).map(|t| t.url.clone()).unwrap_or_default() } else { String::new() };
        let data = json!({ "kind": kind, "q": q, "active": self.active[self.space], "closed": !self.closed.is_empty(), "tabs": tabs, "theme": self.cfg["theme"], "lang": self.cfg["lang"], "font": self.cfg["font"], "mode": self.cfg["mode"], "zoom": self.cfg["zoom"], "account": self.cfg["account"],
            "marks": self.data["marks"], "history": self.data["history"], "downloads": self.data["downloads"].as_array().cloned().unwrap_or_default() });
        self.layout();
        if let Some(p) = &self.panel {
            let _ = p.evaluate_script(&format!("show({data})"));
        }
    }

    fn download(&mut self, path: String, done: bool) {
        if !self.data["downloads"].is_array() { self.data["downloads"] = json!([]); }
        let name = std::path::Path::new(&path).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        if let Some(list) = self.data["downloads"].as_array_mut() {
            list.retain(|d| d["path"] != path.as_str());
            list.insert(0, json!({ "name": name, "path": path, "done": done }));
            list.truncate(30);
        }
        self.save_data();
    }

    fn show_file(&self, index: usize) {
        let Some(path) = self.data["downloads"][index]["path"].as_str() else { return };
        if path.contains('"') { return; }
        #[cfg(target_os = "windows")]
        {
            use std::os::windows::process::CommandExt;
            let _ = std::process::Command::new("explorer").raw_arg(format!("/select,\"{path}\"")).spawn();
        }
        #[cfg(not(target_os = "windows"))]
        let _ = path;
    }

    fn close(&mut self, id: u32) {
        let Some(i) = self.tabs.iter().position(|t| t.id == id) else { return };
        let space = self.tabs[i].space;
        if self.tabs[i].pinned {
            self.tabs[i].view = None;
            if !self.tabs[i].home.is_empty() { self.tabs[i].url = self.tabs[i].home.clone(); }
            if self.split == Some(id) { self.split = None; }
            if self.active[space] == id {
                self.active[space] = self.tabs.iter().rev().find(|t| t.space == space && !t.pinned).map_or(0, |t| t.id);
                let _ = self.ui.focus();
            }
            return;
        }
        self.closed.push(self.tabs[i].url.clone());
        if self.cfg["tabAnim"] != "none" && self.cfg["anim"] != false && self.active[space] == id && !self.menu {
            if let Some(view) = self.tabs[i].view.take() {
                let s = self.host.size();
                let (auto, width) = (self.auto(), self.width());
                let left = if self.cfg["right"] == true || auto { GAP } else { width };
                self.ghost = Some((view, Instant::now(), left, s.width - if auto { GAP } else { width } - GAP, s.height - TOP - GAP));
            }
        }
        self.tabs.remove(i);
        if self.split == Some(id) { self.split = None; }
        if self.active[space] == id {
            self.active[space] = self.tabs.iter().rev().find(|t| t.space == space).map_or(0, |t| t.id);
            if self.active[space] == 0 { let _ = self.ui.focus(); }
        }
    }

    fn animate_ghost(&mut self) {
        let Some((view, start, x, w, h)) = self.ghost.take() else { return };
        let t = start.elapsed().as_secs_f64() / 0.2;
        if t >= 1.0 { return; }
        let _ = view.set_bounds(rect(x, TOP, w, h));
        round(&view, w.max(1.0), h.max(1.0), self.host.window.scale_factor(), None, 0.0, h * t * t);
        let _ = view.set_visible(true);
        raise(&view);
        self.ghost = Some((view, start, x, w, h));
    }

    fn next(&mut self) {
        let ids: Vec<u32> = self.tabs.iter().filter(|t| t.space == self.space).map(|t| t.id).collect();
        if let Some(i) = ids.iter().position(|&i| i == self.active[self.space]) {
            self.active[self.space] = ids[(i + 1) % ids.len()];
        }
    }

    fn toggle_split(&mut self) {
        if self.split.take().is_some() || self.current().is_none() { return; }
        let cur = self.active[self.space];
        self.split = self.tabs.iter().rev().find(|t| t.space == self.space && t.id != cur).map(|t| t.id);
    }

    fn command(&mut self, cmd: &str, id: u32, value: &str) {
        if ["new", "url", "select", "space", "go", "next"].contains(&cmd) { self.menu = false; }
        if ["select", "space", "next", "menu"].contains(&cmd) { self.palette = 0; }
        match cmd {
            "menu" => { self.menu = !self.menu; if self.menu { let _ = self.ui.focus(); } }
            "set" => {
                self.set(value);
                self.shields();
                if value.starts_with("mode=") { self.apply_mode(); }
                if value.starts_with("zoom=") {
                    for v in self.tabs.iter().filter_map(|t| t.view.as_ref()) { let _ = v.zoom(self.zoom()); }
                }
            }
            "cleardl" => { self.data["downloads"] = json!([]); self.save_data(); }
            "new" => self.open_panel(1),
            "url" => { let kind = if self.current().is_some() { 2 } else { 1 }; self.open_panel(kind); }
            "downloads" => if !(self.palette == 3 && self.panel_ready) { self.open_panel(3) },
            "home" => {
                let id = self.active[self.space];
                if let Some(t) = self.tabs.iter_mut().find(|t| t.id == id) {
                    (t.view, t.url, t.title) = (None, "starlight:inicio".into(), "Inicio".into());
                }
            }
            "tofolder" => if let Some(t) = self.tabs.iter_mut().find(|t| t.id == id) { t.folder = value.into(); },
            "rename" => if let Some((old, new)) = value.split_once('\n') {
                for t in self.tabs.iter_mut().filter(|t| t.folder == old) { t.folder = new.into(); }
            },
            "file" => self.show_file(id as usize),
            "folder" => { let _ = std::process::Command::new(if cfg!(windows) { "explorer" } else { "xdg-open" }).arg(downloads_dir()).spawn(); }
            "ctx" => self.ctx = id == 1,
            "photos" => {
                let mut files: Vec<_> = std::fs::read_dir(downloads_dir()).into_iter().flatten().flatten()
                    .filter_map(|e| {
                        let ext = e.path().extension()?.to_string_lossy().to_ascii_lowercase();
                        let meta = e.metadata().ok()?;
                        (["png", "jpg", "jpeg", "webp", "gif", "bmp"].contains(&ext.as_str()) && meta.len() < 12_000_000).then(|| (meta.modified().ok(), e.path(), ext, meta.len()))
                    }).collect();
                files.sort_by(|a, b| b.0.cmp(&a.0));
                files.truncate(12);
                self.photo_files = files.iter().map(|f| (f.1.clone(), f.2.clone())).collect();
                let list: Vec<Value> = files.iter().map(|(_, path, ext, len)| {
                    let data = (*len < 900_000).then(|| std::fs::read(path).ok().map(|b| format!("data:{};base64,{}", mime(ext), base64(&b)))).flatten();
                    json!({ "name": path.file_name().map(|n| n.to_string_lossy().into_owned()), "size": len, "data": data })
                }).collect();
                let _ = self.ui.evaluate_script(&format!("photos({})", json!(list)));
            }
            "photo" => if let Some((path, ext)) = self.photo_files.get(id as usize) {
                if let Ok(bytes) = std::fs::read(path) {
                    let _ = self.ui.evaluate_script(&format!("cropPhoto({})", json!(format!("data:{};base64,{}", mime(ext), base64(&bytes)))));
                }
            }
            "sleepall" => {
                let shown = [Some(self.active[self.space]), self.split];
                for t in self.tabs.iter_mut().filter(|t| !shown.contains(&Some(t.id))) { t.view = None; }
            }
            "restart" => {
                if let Ok(exe) = std::env::current_exe() { let _ = std::process::Command::new(exe).spawn(); }
                self.quit = true;
            }
            "clearcache" => if let Some(v) = self.tabs.iter().find_map(|t| t.view.as_ref()).or(Some(&self.ui)) { shield::clear_cache(v); },
            "pickphoto" => {
                #[cfg(target_os = "windows")]
                let owner = { use tao::platform::windows::WindowExtWindows; self.host.window.hwnd() as isize };
                #[cfg(not(target_os = "windows"))]
                let owner = 0;
                if let Some(path) = pick_image(owner) {
                    let ext = path.extension().map(|e| e.to_string_lossy().to_ascii_lowercase()).unwrap_or_default();
                    if let Ok(bytes) = std::fs::read(&path).map(|b| if b.len() < 12_000_000 { b } else { vec![] }) {
                        if !bytes.is_empty() { let _ = self.ui.evaluate_script(&format!("cropPhoto({})", json!(format!("data:{};base64,{}", mime(&ext), base64(&bytes))))); }
                    }
                }
            }
            "ready" => {
                let wall = std::fs::read_to_string(wall_path()).unwrap_or_default();
                let _ = self.ui.evaluate_script(&format!("wallpaper({})", json!(wall)));
            }
            "wall" => if valid_image(value) && value.len() < 3_500_000 {
                let _ = std::fs::write(wall_path(), value);
            },
            "zoomstep" => {
                let z = (self.cfg["zoom"].as_i64().unwrap_or(100) + if value == "+" { 10 } else { -10 }).clamp(30, 300);
                self.set(&format!("zoom={z}"));
                for v in self.tabs.iter().filter_map(|t| t.view.as_ref()) { let _ = v.zoom(self.zoom()); }
                if let Some(p) = &self.panel { let _ = p.evaluate_script(&format!("setZoom({z})")); }
            }
            "fullscreen" => {
                let on = self.host.window.fullscreen().is_none();
                self.host.window.set_fullscreen(on.then_some(tao::window::Fullscreen::Borderless(None)));
            }
            "print" => if let Some(v) = self.view() { let _ = v.evaluate_script("print()"); },
            "newwindow" => { if let Ok(exe) = std::env::current_exe() { let _ = std::process::Command::new(exe).spawn(); } }
            "quit" => self.quit = true,
            "account" => {
                self.menu = true;
                let _ = self.ui.focus();
                let _ = self.ui.evaluate_script("openCat('Cuenta')");
            }
            "media" => self.control(value),
            "mark" => {
                self.mark();
                let saved = self.current().is_some_and(|t| self.data["marks"].as_array().is_some_and(|m| m.iter().any(|e| e["url"] == t.url.as_str())));
                self.window_title(if saved { "Guardado en marcadores" } else { "Quitado de marcadores" });
            }
            "mute" => {
                let id = if id == 0 { self.active[self.space] } else { id };
                if let Some(t) = self.tabs.iter_mut().find(|t| t.id == id) { t.muted = !t.muted; }
            }
            "more" => self.open_panel(4),
            "sleep" => {
                let shown = [Some(self.active[self.space]), self.split];
                if let Some(t) = self.tabs.iter_mut().find(|t| t.id == id && !shown.contains(&Some(t.id))) { t.view = None; }
            }
            "wipe" => { self.data["history"] = json!([]); self.save_data(); }
            "esc" => { self.palette = 0; self.menu = false; }
            "hover" => self.hover = id == 1,
            "leave" => self.hover = false,
            "compact" => { let v = self.cfg["autohide"] != true; self.set(&format!("autohide={v}")); self.hover = false; }
            "dup" => {
                let id = if id == 0 { self.active[self.space] } else { id };
                if let Some(url) = self.tabs.iter().find(|t| t.id == id).map(|t| t.url.clone()) { self.new_tab(&url); }
            }
            "reopen" => if let Some(url) = self.closed.pop() { self.new_tab(&url); },
            "select" => self.active[self.space] = id,
            "close" => self.close(if id == 0 { self.active[self.space] } else { id }),
            "pin" => if let Some(t) = self.tabs.iter_mut().find(|t| t.id == id) {
                t.pinned = !t.pinned;
                t.home = if t.pinned { t.url.clone() } else { String::new() };
            },
            "space" if (id as usize) < SPACES => {
                self.space = id as usize;
                self.split = None;
            }
            "go" => if let Some(url) = to_url(value, self.engine().2) {
                let id = self.active[self.space];
                match self.tabs.iter_mut().find(|t| t.id == id && self.palette != 1) {
                    Some(t) => match &t.view {
                        Some(v) => { let _ = v.load_url(&url); }
                        None => t.url = url,
                    },
                    None => self.new_tab(&url),
                }
                self.palette = 0;
                self.wake();
                if let Some(v) = self.view() { let _ = v.focus(); }
            },
            "resize" => if let Ok(w) = value.parse::<f64>() {
                self.cfg["width"] = json!(w.clamp(160.0, 450.0).round());
                (self.x, self.to) = (self.target(), self.target());
            },
            "back" => if let Some(v) = self.view() { let _ = v.evaluate_script("history.back()"); },
            "forward" => if let Some(v) = self.view() { let _ = v.evaluate_script("history.forward()"); },
            "reload" => if let Some(v) = self.view() { let _ = v.evaluate_script("location.reload()"); },
            "next" => self.next(),
            "split" => self.toggle_split(),
            _ => {}
        }
    }

    fn layout(&mut self) {
        let s = self.host.size();
        let _ = self.ui.set_bounds(rect(0.0, 0.0, s.width, s.height));
        let right = self.cfg["right"] == true;
        // Con la barra automática la página no se mueve: la barra flota sobre ella.
        let auto = self.auto();
        let width = self.width();
        let x = if auto { GAP } else { width };
        let (w, h) = (s.width - x - GAP, s.height - TOP - GAP);
        let left = if right { GAP } else { x };
        let cur = self.active[self.space];
        let split = self.split.filter(|&i| i != cur);
        let half = (w - GAP) / 2.0;
        for t in &self.tabs {
            let Some(v) = &t.view else { continue };
            low_memory(v, self.cfg["lowMem"] != false && t.id != cur && split != Some(t.id));
            set_muted(v, t.muted);
            let bounds = if self.menu || self.menu_hold.is_some() {
                None
            } else if t.id == cur {
                Some((left, if split.is_some() { half } else { w }))
            } else if split == Some(t.id) {
                Some((left + half + GAP, half))
            } else {
                None
            };
            if let Some((bx, bw)) = bounds {
                let _ = v.set_bounds(rect(bx, TOP, bw, h));

            }
            let _ = v.set_visible(bounds.is_some());
        }
        self.holes();
        self.place_panel();
    }

    fn place_panel(&mut self) {
        let s = self.host.size();
        let anim = self.cfg["anim"] != false;
        if self.palette == 0 && self.panel_ready {
            self.panel_ready = false;
            self.panel_anim = anim.then(|| (Instant::now(), false));
            if let Some(p) = &self.panel { let _ = p.evaluate_script("hide()"); }
        }
        if self.palette > 0 {
            let w = (s.width - 40.0).min(match self.palette { 3 => 340.0, 4 => 320.0, _ => 620.0 });
            let h = self.panel_h.min(s.height - 80.0);
            let side = self.width();
            let (px, py) = match self.palette {
                4 => (s.width - w - GAP, TOP),
                3 => (if self.cfg["right"] == true { s.width - side - w - 8.0 } else { side + 4.0 }, s.height - h - 16.0),
                _ => ((s.width - w) / 2.0, s.height * 0.2),
            };
            self.panel_rect = (px, py, w, h);
        }
        // Al abrir crece y al cerrar se recoge.
        let mut factor = 1.0;
        if let Some((start, opening)) = self.panel_anim {
            let t = (start.elapsed().as_secs_f64() / if opening { 0.16 } else { 0.11 }).min(1.0);
            let e = 1.0 - (1.0 - t).powi(3);
            factor = if opening { 0.55 + 0.45 * e } else { 1.0 - 0.8 * e };
            if t >= 1.0 { self.panel_anim = None; }
        }
        let visible = (self.palette > 0 && self.panel_ready) || self.panel_anim.is_some_and(|a| !a.1);
        let Some(p) = &self.panel else { return };
        let (x, y, w, h) = self.panel_rect;
        let shown = (h * factor).max(1.0);
        let _ = p.set_bounds(rect(x, y, w, shown));
        round(p, w, shown, self.host.window.scale_factor(), None, 0.0, 0.0);
        let _ = p.set_visible(visible);
        if visible { raise(p); }
    }

    fn render(&self) {
        let tabs: Vec<Value> = self.tabs.iter().filter(|t| t.space == self.space)
            .map(|t| json!({ "id": t.id, "title": t.title, "pinned": t.pinned, "folder": t.folder, "url": t.url, "asleep": t.view.is_none(), "icon": t.icon, "muted": t.muted }))
            .collect();
        let state = json!({
            "tabs": tabs,
            "active": self.active[self.space],
            "space": self.space,
            "cfg": self.cfg,
            "menu": self.menu,
            "x": self.x,
            "empty": self.current().is_none_or(|t| t.url.starts_with("starlight:")),
            "compact": self.compact(),
            "auto": self.auto(),
            "dl": self.data["downloads"].as_array().map_or(0, |l| l.iter().filter(|d| d["done"] == false).count()),
            "palette": self.palette,
            "url": self.current().map(|t| t.url.as_str()).unwrap_or(""),
        });
        let js = format!("render({state})");
        let _ = self.ui.evaluate_script(&js);
    }
}

fn to_url(input: &str, search: &str) -> Option<String> {
    let s = input.trim();
    if s.is_empty() { return None; }
    if s.starts_with("https://") || s.starts_with("http://") { return Some(s.into()); }
    if !s.contains(' ') && (s.contains('.') || s.starts_with("localhost")) {
        let scheme = if s.starts_with("localhost") { "http" } else { "https" };
        return Some(format!("{scheme}://{s}"));
    }
    let q: String = s.bytes().map(|b| match b {
        b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' => (b as char).to_string(),
        _ => format!("%{b:02X}"),
    }).collect();
    Some(format!("{search}{q}"))
}

fn main() -> wry::Result<()> {
    let event_loop = EventLoopBuilder::<Msg>::with_user_event().build();
    let proxy = event_loop.create_proxy();
    let window = WindowBuilder::new()
        .with_title("Starlight")
        .with_window_icon(tao::window::Icon::from_rgba(include_bytes!("../assets/icon.rgba").to_vec(), 64, 64).ok())
        .with_theme(Some(tao::window::Theme::Dark))
        .with_inner_size(LogicalSize::new(1280.0, 800.0))
        .with_min_inner_size(LogicalSize::new(700.0, 450.0))
        .build(&event_loop)
        .expect("no se pudo crear la ventana");
    {
        use std::sync::atomic::Ordering::Relaxed;
        let startup = load_config();
        ISOLATION.store(startup["isolation"] != false, Relaxed);
        HWACCEL.store(startup["hwAccel"] != false, Relaxed);
    }
    migrate();
    let host = Host::new(window);

    let p = proxy.clone();
    let ui = host.build(
        WebViewBuilder::new()
            .with_html(page(include_str!("ui.html")))
            .with_navigation_handler(|u| !(u.starts_with("http:") || u.starts_with("https:") || u.starts_with("file:")))
            .with_new_window_req_handler(|_| false)
            .with_devtools(cfg!(debug_assertions))
            .with_initialization_script(KEYS)
            .with_ipc_handler(move |r| {
                let body = r.body().clone();
                let msg = if body.starts_with('{') { Msg::Ui(body) } else { Msg::Key(body) };
                let _ = p.send_event(msg);
            }),
    )?;

    let mut app = App { host, ui, proxy, tabs: vec![], active: [0; SPACES], space: 0, next_id: 1, hover: false, switched: None, open_up: false, tab_count: 0, ghost: None, quit: false, dl_away: None, shown: 0, from: 0.0, media: None, away: None, ctx: false, menu_hold: None, prev_menu: false, photo_files: vec![], swept: Instant::now(), palette: 0, closed: vec![], saved: String::new(), data: load_data(), panel: None, panel_h: 70.0, panel_ready: false, panel_anim: None, panel_rect: (0.0, 0.0, 1.0, 1.0), split: None, cfg: load_config(), menu: false, x: 0.0, to: 0.0, start: Instant::now() };
    app.x = app.width();
    app.to = app.x;
    let p = app.proxy.clone();
    app.panel = app.host.build(
        WebViewBuilder::new()
            .with_html(page(include_str!("panel.html")))
            .with_navigation_handler(|u| !(u.starts_with("http:") || u.starts_with("https:") || u.starts_with("file:")))
            .with_new_window_req_handler(|_| false)
            .with_devtools(cfg!(debug_assertions))
            .with_visible(false)
            .with_background_color((43, 43, 47, 255))
            .with_ipc_handler(move |r| { let _ = p.send_event(Msg::Panel(r.body().clone())); }),
    ).ok();
    app.shields();
    app.apply_mode();
    app.restore();
    app.wake();
    app.layout();

    event_loop.run(move |event, _, flow| {
        match event {
            Event::WindowEvent { event: WindowEvent::CloseRequested, .. } => {
                if app.cfg["wipeExit"] == true {
                    if let Some(v) = app.tabs.iter().find_map(|t| t.view.as_ref()).or(Some(&app.ui)) { let _ = v.clear_all_browsing_data(); }
                    app.data["history"] = json!([]);
                    app.save_data();
                }
                *flow = ControlFlow::Exit
            }
            Event::WindowEvent { event: WindowEvent::Resized(_), .. } => app.layout(),
            Event::NewEvents(tao::event::StartCause::ResumeTimeReached { .. }) if app.swept.elapsed() >= Duration::from_secs(30) => {
                app.swept = Instant::now();
                app.suspend();
            }
            Event::MainEventsCleared => {
                if app.menu_hold.is_some_and(|t| t.elapsed() >= Duration::from_millis(220)) { app.menu_hold = None; app.layout(); }
                if app.ghost.is_some() { app.animate_ghost(); }
                if let Some(start) = app.switched {
                    if start.elapsed() >= Duration::from_millis(220) { app.switched = None; }
                    app.holes();
                }
                if app.watch_downloads() { app.layout(); app.render(); }
                if app.watch_cursor() {
                    app.tick();
                    app.layout();
                    app.render();
                }
                if app.panel_anim.is_some() { app.place_panel(); }
                if app.x != app.target() {
                    app.tick();
                    if app.auto() {
                        app.holes();
                    } else {
                        app.layout();
                    }
                }
            }
            Event::UserEvent(Msg::Media(id, data)) => {
                // Llega cada segundo: solo actualiza el reproductor.
                app.report(id, serde_json::from_str(&data).unwrap_or_default());
                return;
            }
            Event::UserEvent(msg) => {
                match msg {
                    Msg::Media(..) => {}
                    Msg::Panel(body) => {
                        let v: Value = serde_json::from_str(&body).unwrap_or_default();
                        let value = v["v"].as_str().unwrap_or("");
                        match v["c"].as_str().unwrap_or("") {
                            "zoomstep" => app.command("zoomstep", 0, value),
                            "height" => {
                                app.panel_h = value.parse().unwrap_or(70.0);
                                if app.palette > 0 && !app.panel_ready {
                                    app.panel_ready = true;
                                    app.panel_anim = (app.cfg["anim"] != false).then(|| (Instant::now(), true));
                                    app.place_panel();
                                    if let Some(p) = &app.panel {
                                        let _ = p.focus();
                                        let _ = p.evaluate_script("focusInput()");
                                    }
                                }
                            }
                            "esc" => app.palette = 0,
                            c @ ("go" | "select" | "file" | "folder") => {
                                app.command(c, v["id"].as_u64().unwrap_or(0) as u32, value);
                                app.palette = 0;
                            }
                            c @ ("new" | "downloads" | "reopen" | "split" | "mute" | "menu" | "mark" | "dup" | "compact" | "wipe" | "fullscreen" | "print" | "newwindow" | "quit" | "set" | "account") => {
                                app.palette = 0;
                                app.command(c, 0, value);
                            }
                            _ => {}
                        }
                    }
                    Msg::Icon(id, url) => {
                        if url.starts_with("http") || url.starts_with("data:image/") {
                            if let Some(t) = app.tabs.iter_mut().find(|t| t.id == id) { t.icon = url; }
                        }
                    }
                    Msg::Secure(id, url) => {
                        if let Some(v) = app.tabs.iter().find(|t| t.id == id).and_then(|t| t.view.as_ref()) { let _ = v.load_url(&url); }
                    }
                    Msg::Download(path, done) => app.download(path, done),
                    Msg::Ui(body) => {
                        let v: Value = serde_json::from_str(&body).unwrap_or_default();
                        let cmd = v["c"].as_str().unwrap_or("");
                        app.command(cmd, v["id"].as_u64().unwrap_or(0) as u32, v["v"].as_str().unwrap_or(""));
                    }
                    Msg::Key(k) => {
                        if k == "esc" && app.palette == 0 && !app.menu { return; }
                        if ["menu", "esc", "leave", "reopen", "dup", "mark", "new", "close", "compact", "split", "url", "reload", "next"].contains(&k.as_str()) {
                            app.command(&k, 0, "");
                        }
                    }
                    Msg::Title(id, title) => {
                        if let Some(t) = app.tabs.iter_mut().find(|t| t.id == id) { t.title = title; }
                    }
                    Msg::Url(id, url) => {
                        let mut title = String::new();
                        if let Some(t) = app.tabs.iter_mut().find(|t| t.id == id) {
                            t.url = url.clone();
                            title = t.title.clone();
                        }
                        app.remember(&url, &title);
                    }
                    Msg::Open(url) => if url.starts_with("http") { app.new_tab(&url) },
                }
                if app.prev_menu && !app.menu && app.cfg["anim"] != false { app.menu_hold = Some(Instant::now()); }
                app.prev_menu = app.menu;
                app.wake();
                let current = app.active[app.space];
                let grew = app.tabs.len() > app.tab_count;
                app.tab_count = app.tabs.len();
                if current != app.shown {
                    app.shown = current;
                    app.open_up = grew;
                    app.switched = (app.cfg["anim"] != false && app.cfg["tabAnim"] != "none").then(Instant::now);
                }
                app.tick();
                app.layout();
                app.render();
                app.send_player();
                app.save_session();
                if app.quit { *flow = ControlFlow::Exit; return; }
            }
            _ => {}
        }
        if *flow != ControlFlow::Exit {
            *flow = if app.x != app.target() || app.panel_anim.is_some() || app.switched.is_some() || app.ghost.is_some() || app.menu_hold.is_some() {
                ControlFlow::WaitUntil(Instant::now() + Duration::from_millis(16))
            } else {
                ControlFlow::WaitUntil(Instant::now() + if app.auto() || app.palette == 3 { Duration::from_millis(70) } else { Duration::from_secs(30) })
            };
        }
    })
}
