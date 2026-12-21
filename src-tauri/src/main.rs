// Outlook for Linux: Outlook on the web in a Tauri window (system WebKitGTK, no bundled Chromium).
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use tauri::{
    menu::{Menu, MenuItem},
    tray::TrayIconBuilder,
    webview::NewWindowResponse,
    AppHandle, Manager, Url, WebviewUrl, WebviewWindow, WebviewWindowBuilder, WindowEvent,
};
use tauri_plugin_opener::OpenerExt;

const MAIN: &str = "main";

/// Work/school accounts. Override with OUTLOOK_URL, e.g. https://outlook.live.com/mail/ for personal accounts.
const DEFAULT_URL: &str = "https://outlook.office.com/mail/";

/// Outlook on the web treats WebKitGTK's own user agent as a "legacy browser" and serves the
/// light version, so present as Firefox on Linux, which Microsoft lists as supported.
const DEFAULT_USER_AGENT: &str =
    "Mozilla/5.0 (X11; Linux x86_64; rv:146.0) Gecko/20100101 Firefox/146.0";

/// Domains that stay inside the app: Outlook itself, Microsoft sign-in, and Microsoft's CDNs.
/// Everything else (links in emails, etc.) opens in the default browser.
/// Add your company's own sign-in domain (ADFS, Okta, ...) with OUTLOOK_EXTRA_HOSTS=sso.example.com,...
const INTERNAL_SUFFIXES: &[&str] = &[
    "outlook.office.com",
    "outlook.office365.com",
    "outlook.live.com",
    "outlook.cloud.microsoft",
    "office.com",
    "office.net",
    "office365.com",
    "microsoftonline.com",
    "microsoft.com",
    "live.com",
    "msauth.net",
    "msftauth.net",
    "msauthimages.net",
    "msidentity.com",
    "cloud.microsoft",
    "static.microsoft",
];

fn extra_hosts() -> Vec<String> {
    std::env::var("OUTLOOK_EXTRA_HOSTS")
        .unwrap_or_default()
        .split(',')
        .map(|h| h.trim().to_lowercase())
        .filter(|h| !h.is_empty())
        .collect()
}

fn is_internal(url: &Url) -> bool {
    match url.scheme() {
        // Data, blob and about: pages are part of the page itself.
        "about" | "blob" | "data" => return true,
        "https" => {}
        _ => return false,
    }
    let Some(host) = url.host_str().map(str::to_lowercase) else {
        return false;
    };
    let matches = |suffix: &str| host == suffix || host.ends_with(&format!(".{suffix}"));
    INTERNAL_SUFFIXES.iter().any(|s| matches(s)) || extra_hosts().iter().any(|s| matches(s))
}

fn open_external(app: &AppHandle, url: &Url) {
    // Only hand ordinary links and mail addresses to the desktop.
    if matches!(url.scheme(), "http" | "https" | "mailto") {
        let _ = app.opener().open_url(url.as_str(), None::<&str>);
    }
}

fn show_main(app: &AppHandle) {
    if let Some(w) = app.get_webview_window(MAIN) {
        let _ = w.unminimize();
        let _ = w.show();
        let _ = w.set_focus();
    }
}

fn toggle_main(app: &AppHandle) {
    if let Some(w) = app.get_webview_window(MAIN) {
        if w.is_visible().unwrap_or(false) {
            let _ = w.hide();
        } else {
            show_main(app);
        }
    }
}

/// WebKitGTK denies permission requests that nobody answers. Allow desktop notifications
/// (new mail, calendar reminders) and nothing else.
#[cfg(target_os = "linux")]
fn allow_notifications(window: &WebviewWindow) -> tauri::Result<()> {
    window.with_webview(|wv| {
        use webkit2gtk::glib::prelude::*;
        use webkit2gtk::{NotificationPermissionRequest, PermissionRequestExt, WebViewExt};
        wv.inner().connect_permission_request(|_, request| {
            if request.is::<NotificationPermissionRequest>() {
                request.allow();
                true
            } else {
                false
            }
        });
    })
}

#[cfg(not(target_os = "linux"))]
fn allow_notifications(_window: &WebviewWindow) -> tauri::Result<()> {
    Ok(())
}

fn build_main_window(app: &AppHandle) -> tauri::Result<WebviewWindow> {
    let start = std::env::var("OUTLOOK_URL").unwrap_or_else(|_| DEFAULT_URL.to_string());
    let start: Url = start.parse().expect("OUTLOOK_URL is not a valid URL");
    let user_agent =
        std::env::var("OUTLOOK_USER_AGENT").unwrap_or_else(|_| DEFAULT_USER_AGENT.to_string());

    let nav_app = app.clone();
    let popup_app = app.clone();
    let title_app = app.clone();

    let window = WebviewWindowBuilder::new(app, MAIN, WebviewUrl::External(start))
        .title("Outlook")
        .inner_size(1280.0, 860.0)
        .min_inner_size(800.0, 560.0)
        .user_agent(&user_agent)
        // Links that would leave Outlook/Microsoft sign-in go to the default browser.
        .on_navigation(move |url| {
            if is_internal(url) {
                true
            } else {
                open_external(&nav_app, url);
                false
            }
        })
        // target=_blank links (most links inside emails) and pop-outs.
        .on_new_window(move |url, _features| {
            if !is_internal(&url) {
                open_external(&popup_app, &url);
            }
            // Keep everything in one window; internal pop-outs (e.g. "open in new window")
            // simply don't open rather than spawning extra webviews.
            NewWindowResponse::Deny
        })
        // Mirror Outlook's page title (it shows the folder and unread count) in the window title.
        .on_document_title_changed(move |_window, title| {
            if let Some(w) = title_app.get_webview_window(MAIN) {
                let _ = w.set_title(&title);
            }
        })
        .build()?;

    allow_notifications(&window)?;

    // Closing the window hides it to the tray so new-mail notifications keep coming.
    let hide_handle = window.clone();
    window.on_window_event(move |event| {
        if let WindowEvent::CloseRequested { api, .. } = event {
            api.prevent_close();
            let _ = hide_handle.hide();
        }
    });

    Ok(window)
}

fn build_tray(app: &AppHandle) -> tauri::Result<()> {
    let toggle = MenuItem::with_id(app, "toggle", "Show / Hide Outlook", true, None::<&str>)?;
    let reload = MenuItem::with_id(app, "reload", "Reload", true, None::<&str>)?;
    let quit = MenuItem::with_id(app, "quit", "Quit", true, None::<&str>)?;
    let menu = Menu::with_items(app, &[&toggle, &reload, &quit])?;

    TrayIconBuilder::with_id("tray")
        .icon(app.default_window_icon().cloned().expect("missing app icon"))
        .tooltip("Outlook")
        .menu(&menu)
        .on_menu_event(|app, event| match event.id().as_ref() {
            "toggle" => toggle_main(app),
            "reload" => {
                if let Some(w) = app.get_webview_window(MAIN) {
                    let _ = w.eval("location.reload()");
                }
            }
            "quit" => app.exit(0),
            _ => {}
        })
        .build(app)?;
    Ok(())
}

fn main() {
    tauri::Builder::default()
        // Launching it again just brings the existing window forward.
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| show_main(app)))
        .plugin(tauri_plugin_opener::init())
        .setup(|app| {
            let handle = app.handle().clone();
            build_main_window(&handle)?;
            build_tray(&handle)?;
            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("error while running Outlook for Linux");
}
