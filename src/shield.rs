//! Bloqueador de anuncios y ajustes de seguridad de WebView2.
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use wry::WebView;

pub static ADBLOCK: AtomicBool = AtomicBool::new(true);
pub static STRICT: AtomicBool = AtomicBool::new(false);
pub static PERMISSIONS: AtomicBool = AtomicBool::new(true);

const HOSTS: &[&str] = &["doubleclick.net","googlesyndication.com","googleadservices.com","adservice.google.com","google-analytics.com",
    "googletagservices.com","adnxs.com","adsrvr.org","amazon-adsystem.com","criteo.com","criteo.net","taboola.com",
    "outbrain.com","pubmatic.com","rubiconproject.com","openx.net","moatads.com","scorecardresearch.com","quantserve.com","hotjar.com",
    "mixpanel.com","ads-twitter.com","analytics.tiktok.com","popads.net","propellerads.com","adsterra.com",
    "casalemedia.com","smartadserver.com","adform.net","bidswitch.net","teads.tv","mgid.com","revcontent.com","clarity.ms","exoclick.com"];

pub fn blocked(url: &str) -> bool {
    let rest = url.split_once("://").map_or("", |p| p.1);
    let (host, path) = rest.split_once('/').unwrap_or((rest, ""));
    let host = host.rsplit('@').next().unwrap_or("").split(':').next().unwrap_or("");
    HOSTS.iter().any(|h| host == *h || host.strip_suffix(h).is_some_and(|p| p.ends_with('.')))
        || (host.ends_with("youtube.com") && ["pagead/", "api/stats/ads"].iter().any(|p| path.starts_with(p)))
}

// YouTube sirve sus anuncios desde su propio dominio: se saltan y se ocultan desde la página.
pub const YOUTUBE: &str = r#"
if (/(^|\.)youtube\.com$/.test(location.hostname)) {
  const css = 'ytd-ad-slot-renderer,ytd-promoted-sparkles-web-renderer,#masthead-ad,ytd-in-feed-ad-layout-renderer,ytd-display-ad-renderer,.ytp-ad-overlay-container,.ytp-ad-text-overlay{display:none!important}';
  let saved = null;
  setInterval(() => {
    if (!document.getElementById('starlight-ads') && document.head) { const s = document.createElement('style'); s.id = 'starlight-ads'; s.textContent = css; document.head.append(s); }
    const v = document.querySelector('.html5-video-player video'), ad = document.querySelector('.html5-video-player.ad-showing');
    if (!v) return;
    if (ad) {
      if (!saved) saved = { muted: v.muted, rate: v.playbackRate };
      v.muted = true; v.playbackRate = 16;
      document.querySelector('.ytp-ad-skip-button,.ytp-ad-skip-button-modern,.ytp-skip-ad-button')?.click();
    } else if (saved) { v.muted = saved.muted; v.playbackRate = saved.rate; saved = null; }
  }, 300);
}
"#;

#[cfg(target_os = "windows")]
pub fn protect(view: &WebView, on_icon: impl Fn(String) + 'static) {
    if let Err(e) = unsafe { favicon(view, std::rc::Rc::new(on_icon)) } { eprintln!("Sin iconos: {e}"); }
    if let Err(e) = unsafe { apply(view) } { eprintln!("Protección no disponible: {e}"); }
}
#[cfg(not(target_os = "windows"))]
pub fn protect(_: &WebView, _: impl Fn(String) + 'static) {}

#[cfg(target_os = "windows")]
unsafe fn apply(view: &WebView) -> windows::core::Result<()> {
    use webview2_com::{Microsoft::Web::WebView2::Win32::*, PermissionRequestedEventHandler, WebResourceRequestedEventHandler};
    use windows::core::{w, Interface, PWSTR};
    use wry::WebViewExtWindows;
    let core = view.controller().CoreWebView2()?;
    let env = core.cast::<ICoreWebView2_2>()?.Environment()?;

    core.AddWebResourceRequestedFilter(w!("*"), COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL)?;
    core.add_WebResourceRequested(&WebResourceRequestedEventHandler::create(Box::new(move |_, args| {
        let Some(args) = args else { return Ok(()) };
        let request = args.Request()?;
        let mut uri = PWSTR::null();
        request.Uri(&mut uri)?;
        let url = webview2_com::take_pwstr(uri);
        let _ = request.Headers()?.SetHeader(w!("Sec-GPC"), w!("1")); // "no vendan mis datos"
        let mut context = COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL;
        args.ResourceContext(&mut context)?;
        // Nunca se bloquea una página que el usuario abrió; los recursos reciben una respuesta vacía.
        if ADBLOCK.load(Relaxed) && context != COREWEBVIEW2_WEB_RESOURCE_CONTEXT_DOCUMENT && blocked(&url) {
            args.SetResponse(&env.CreateWebResourceResponse(None, 204, w!("No Content"), w!(""))?)?;
        }
        Ok(())
    })), &mut Default::default())?;

    // Cámara, micrófono, ubicación, notificaciones, portapapeles...
    core.add_PermissionRequested(&PermissionRequestedEventHandler::create(Box::new(|_, args| {
        if let (Some(args), true) = (args, PERMISSIONS.load(Relaxed)) { args.SetState(COREWEBVIEW2_PERMISSION_STATE_DENY)?; }
        Ok(())
    })), &mut Default::default())?;

    let profile = core.cast::<ICoreWebView2_13>()?.Profile()?.cast::<ICoreWebView2Profile3>()?;
    // Equilibrada por defecto: la estricta puede romper el inicio de sesión de Google y otros.
    profile.SetPreferredTrackingPreventionLevel(if STRICT.load(Relaxed) { COREWEBVIEW2_TRACKING_PREVENTION_LEVEL_STRICT } else { COREWEBVIEW2_TRACKING_PREVENTION_LEVEL_BALANCED })?;
    let settings = core.Settings()?.cast::<ICoreWebView2Settings4>()?;
    settings.SetIsPasswordAutosaveEnabled(false)?;
    settings.SetIsGeneralAutofillEnabled(false)?;
    core.Settings()?.SetAreHostObjectsAllowed(false)?;
    Ok(())
}

// Archivos que pueden ejecutar código al abrirlos.
pub fn dangerous(path: &str) -> bool {
    let ext = path.rsplit('.').next().unwrap_or("").to_ascii_lowercase();
    ["exe","msi","bat","cmd","com","scr","ps1","vbs","js","jse","wsf","hta","jar","reg","lnk","pif","cpl","msix"].contains(&ext.as_str())
}

// El icono lo entrega el propio WebView2, así no depende de que exista /favicon.ico.
#[cfg(target_os = "windows")]
unsafe fn favicon(view: &WebView, on_icon: std::rc::Rc<dyn Fn(String)>) -> windows::core::Result<()> {
    use webview2_com::{Microsoft::Web::WebView2::Win32::*, FaviconChangedEventHandler, GetFaviconCompletedHandler};
    use windows::core::Interface;
    use wry::WebViewExtWindows;
    let core = view.controller().CoreWebView2()?.cast::<ICoreWebView2_15>()?;
    let source = core.clone();
    core.add_FaviconChanged(&FaviconChangedEventHandler::create(Box::new(move |_, _| {
        let on_icon = on_icon.clone();
        source.GetFavicon(COREWEBVIEW2_FAVICON_IMAGE_FORMAT_PNG, &GetFaviconCompletedHandler::create(Box::new(move |_, stream| {
            let Some(stream) = stream else { return Ok(()) };
            let (mut data, mut chunk) = (Vec::new(), [0u8; 4096]);
            loop {
                let mut read = 0u32;
                let _ = stream.Read(chunk.as_mut_ptr().cast(), chunk.len() as u32, Some(&mut read));
                if read == 0 || data.len() > 200_000 { break; }
                data.extend_from_slice(&chunk[..read as usize]);
            }
            if !data.is_empty() { on_icon(format!("data:image/png;base64,{}", base64(&data))); }
            Ok(())
        })))
    })), &mut Default::default())?;
    Ok(())
}

#[cfg(target_os = "windows")]
fn base64(data: &[u8]) -> String {
    const T: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::new();
    for c in data.chunks(3) {
        let n = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
        for i in 0..4 { out.push(if i <= c.len() { T[(n >> (18 - 6 * i)) as usize & 63] as char } else { '=' }); }
    }
    out
}

#[cfg(target_os = "windows")]
pub fn scheme(view: &WebView, mode: &str) {
    use webview2_com::Microsoft::Web::WebView2::Win32::*;
    use windows::core::Interface;
    use wry::WebViewExtWindows;
    let level = match mode {
        "claro" => COREWEBVIEW2_PREFERRED_COLOR_SCHEME_LIGHT,
        "oscuro" => COREWEBVIEW2_PREFERRED_COLOR_SCHEME_DARK,
        _ => COREWEBVIEW2_PREFERRED_COLOR_SCHEME_AUTO,
    };
    unsafe {
        if let Ok(profile) = view.controller().CoreWebView2().and_then(|c| c.cast::<ICoreWebView2_13>()).and_then(|c| c.Profile()) {
            let _ = profile.SetPreferredColorScheme(level);
        }
    }
}
#[cfg(not(target_os = "windows"))]
pub fn scheme(_: &WebView, _: &str) {}

// Atajos reales del teclado, leídos por el propio navegador: una página no puede fingirlos.
#[cfg(target_os = "windows")]
pub fn keys(view: &WebView, send: impl Fn(&'static str) + 'static) {
    use webview2_com::{Microsoft::Web::WebView2::Win32::*, AcceleratorKeyPressedEventHandler};
    use wry::WebViewExtWindows;
    #[link(name = "user32")]
    extern "system" { fn GetKeyState(k: i32) -> i16; }
    let result = unsafe {
        view.controller().add_AcceleratorKeyPressed(&AcceleratorKeyPressedEventHandler::create(Box::new(move |_, args| {
            let Some(args) = args else { return Ok(()) };
            let mut kind = COREWEBVIEW2_KEY_EVENT_KIND_KEY_DOWN;
            args.KeyEventKind(&mut kind)?;
            if kind != COREWEBVIEW2_KEY_EVENT_KIND_KEY_DOWN && kind != COREWEBVIEW2_KEY_EVENT_KIND_SYSTEM_KEY_DOWN { return Ok(()); }
            let mut key = 0u32;
            args.VirtualKey(&mut key)?;
            let (ctrl, shift) = (GetKeyState(0x11) < 0, GetKeyState(0x10) < 0);
            if !ctrl { return Ok(()); }
            let cmd = match (key, shift) {
                (0x54, true) => "reopen", (0x54, false) => "new", (0x57, _) => "close", (0x53, _) => "compact", (0x45, _) => "split",
                (0x4C, _) => "url", (0x52, _) => "reload", (0x44, _) => "dup", (0x42, _) => "mark", (0x09, _) => "next", (0xBC, _) => "menu",
                _ => return Ok(()),
            };
            args.SetHandled(true)?;
            send(cmd);
            Ok(())
        })), &mut Default::default())
    };
    if let Err(e) = result { eprintln!("Atajos no disponibles: {e}"); }
}
#[cfg(not(target_os = "windows"))]
pub fn keys(_: &WebView, _: impl Fn(&'static str) + 'static) {}

#[cfg(target_os = "windows")]
pub fn clear_cache(view: &WebView) {
    use webview2_com::{Microsoft::Web::WebView2::Win32::*, ClearBrowsingDataCompletedHandler};
    use windows::core::Interface;
    use wry::WebViewExtWindows;
    unsafe {
        let profile = view.controller().CoreWebView2().and_then(|c| c.cast::<ICoreWebView2_13>()).and_then(|c| c.Profile()).and_then(|p| p.cast::<ICoreWebView2Profile2>());
        if let Ok(p) = profile {
            let kinds = COREWEBVIEW2_BROWSING_DATA_KINDS(COREWEBVIEW2_BROWSING_DATA_KINDS_DISK_CACHE.0 | COREWEBVIEW2_BROWSING_DATA_KINDS_CACHE_STORAGE.0);
            let _ = p.ClearBrowsingData(kinds, &ClearBrowsingDataCompletedHandler::create(Box::new(|_| Ok(()))));
        }
    }
}
#[cfg(not(target_os = "windows"))]
pub fn clear_cache(_: &WebView) {}
