// Outlook for Linux: Outlook on the web in a Tauri window, rendered by Chromium (CEF).
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use tauri::{
    menu::{Menu, MenuItem},
    tray::TrayIconBuilder,
    webview::{NewWindowResponse, PermissionKind, PermissionResponse},
    AppHandle, Manager, Url, WebviewUrl, WebviewWindow, WebviewWindowBuilder, WindowEvent,
};
use tauri_plugin_opener::OpenerExt;

const MAIN: &str = "main";

/// Work/school accounts. Override with OUTLOOK_URL, e.g. https://outlook.live.com/mail/ for personal accounts.
const DEFAULT_URL: &str = "https://outlook.office.com/mail/";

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

/// Light/dark: follow the desktop's colour preference (the freedesktop portal setting that GNOME,
/// KDE and others publish) and keep following it when it changes. WebKit maps the GTK dark
/// preference to CSS `prefers-color-scheme`, which Outlook uses when its theme is set to follow
/// the system. (Chromium's own detection doesn't always see the desktop setting inside CEF.) OUTLOOK_THEME=light / dark forces one.
#[cfg(target_os = "linux")]
mod color_scheme {
    use gio::glib::{prelude::*, Variant, VariantTy};
    use gio::prelude::*;
    use tauri::{AppHandle, Manager, Theme};

    const PORTAL: &str = "org.freedesktop.portal.Desktop";
    const PATH: &str = "/org/freedesktop/portal/desktop";
    const IFACE: &str = "org.freedesktop.portal.Settings";
    const NAMESPACE: &str = "org.freedesktop.appearance";
    const KEY: &str = "color-scheme";

    /// Portal values: 0 = no preference, 1 = prefer dark, 2 = prefer light.
    fn to_theme(value: &Variant) -> Option<Theme> {
        let mut v = value.clone();
        while v.type_() == VariantTy::VARIANT {
            v = v.as_variant()?;
        }
        match v.get::<u32>()? {
            1 => Some(Theme::Dark),
            2 => Some(Theme::Light),
            _ => None,
        }
    }

    /// Some(..) when the portal answered (its value may still be "no preference").
    fn read(conn: &gio::DBusConnection) -> Option<Option<Theme>> {
        let args = (NAMESPACE, KEY).to_variant();
        // ReadOne (newer portals), then the deprecated Read.
        for method in ["ReadOne", "Read"] {
            if let Ok(reply) = conn.call_sync(
                Some(PORTAL),
                PATH,
                IFACE,
                method,
                Some(&args),
                None,
                gio::DBusCallFlags::NONE,
                2000,
                None::<&gio::Cancellable>,
            ) {
                return Some(to_theme(&reply.child_value(0)));
            }
        }
        None
    }

    /// GNOME's own setting, used when no portal answers (if the schema is installed).
    fn gnome_settings() -> Option<gio::Settings> {
        let schema = "org.gnome.desktop.interface";
        let found = gio::SettingsSchemaSource::default()?.lookup(schema, true)?;
        found.has_key(KEY).then(|| gio::Settings::new(schema))
    }

    fn gsettings_theme(settings: &gio::Settings) -> Option<Theme> {
        match settings.string(KEY).as_str() {
            "prefer-dark" => Some(Theme::Dark),
            "prefer-light" => Some(Theme::Light),
            _ => None,
        }
    }

    /// No portal: follow GNOME's setting directly, live.
    fn follow_gsettings(app: &AppHandle) {
        let Some(settings) = gnome_settings() else {
            return;
        };
        apply(&app, gsettings_theme(&settings));
        let app = app.clone();
        settings.connect_changed(Some(KEY), move |s, _| apply(&app, gsettings_theme(s)));
        std::mem::forget(settings);
    }

    /// Every window's web content follows it (the CEF runtime maps a window's theme to
    /// Chromium's colour scheme; no theme means "follow the system").
    fn apply(app: &AppHandle, theme: Option<Theme>) {
        app.set_theme(theme);
        for window in app.webview_windows().values() {
            let _ = window.set_theme(theme);
        }
    }

    pub fn follow(app: &AppHandle) {
        match std::env::var("OUTLOOK_THEME").as_deref() {
            Ok("dark") => return apply(app, Some(Theme::Dark)),
            Ok("light") => return apply(app, Some(Theme::Light)),
            _ => {}
        }
        let Ok(conn) = gio::bus_get_sync(gio::BusType::Session, None::<&gio::Cancellable>) else {
            return follow_gsettings(app);
        };
        // Portal answered: use it (it also covers KDE and others). Otherwise GNOME's setting.
        match read(&conn) {
            Some(t) => apply(&app, t),
            None => return follow_gsettings(app),
        }
        let app = app.clone();
        #[allow(deprecated)] // keeps the subscription for the life of the app
        conn.signal_subscribe(
            Some(PORTAL),
            Some(IFACE),
            Some("SettingChanged"),
            Some(PATH),
            Some(NAMESPACE),
            gio::DBusSignalFlags::NONE,
            move |_, _, _, _, _, params| {
                let (ns, key) = (params.child_value(0), params.child_value(1));
                if ns.str() == Some(NAMESPACE) && key.str() == Some(KEY) {
                    // "No preference" falls back to the GTK theme (None).
                    apply(&app, to_theme(&params.child_value(2)));
                }
            },
        );
        // Keep the connection (and the subscription) alive for the life of the app.
        std::mem::forget(conn);
    }
}

#[cfg(not(target_os = "linux"))]
mod color_scheme {
    pub fn follow(_app: &tauri::AppHandle) {}
}

/// Opens Chromium's own graphics report (is GPU rendering actually on?) in a separate window.
fn open_gpu_info(app: &AppHandle) {
    if let Some(w) = app.get_webview_window("gpu") {
        let _ = w.show();
        let _ = w.set_focus();
        return;
    }
    let url: Url = "chrome://gpu".parse().expect("valid url");
    let _ = WebviewWindowBuilder::new(app, "gpu", WebviewUrl::External(url))
        .title("Outlook for Linux: graphics info")
        .inner_size(900.0, 700.0)
        .build();
}

fn build_main_window(app: &AppHandle) -> tauri::Result<WebviewWindow> {
    let start = std::env::var("OUTLOOK_URL").unwrap_or_else(|_| DEFAULT_URL.to_string());
    let start: Url = start.parse().expect("OUTLOOK_URL is not a valid URL");
    // Chromium is a browser Outlook supports, so its own user agent is used unless overridden.
    let user_agent = std::env::var("OUTLOOK_USER_AGENT").ok();

    let nav_app = app.clone();
    let popup_app = app.clone();
    let title_app = app.clone();

    let mut builder = WebviewWindowBuilder::new(app, MAIN, WebviewUrl::External(start))
        .title("Outlook")
        .inner_size(1280.0, 860.0)
        .min_inner_size(800.0, 560.0);
    if let Some(ua) = &user_agent {
        builder = builder.user_agent(ua);
    }
    let window = builder
        // New-mail and reminder notifications; anything else gets Chromium's default answer.
        .on_permission_request(|_, kind| match kind {
            PermissionKind::Notifications => PermissionResponse::Allow,
            _ => PermissionResponse::Default,
        })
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
    let gpu = MenuItem::with_id(app, "gpu", "Graphics info", true, None::<&str>)?;
    let quit = MenuItem::with_id(app, "quit", "Quit", true, None::<&str>)?;
    let menu = Menu::with_items(app, &[&toggle, &reload, &gpu, &quit])?;

    TrayIconBuilder::with_id("tray")
        .icon(
            app.default_window_icon()
                .cloned()
                .expect("missing app icon"),
        )
        .tooltip("Outlook")
        .menu(&menu)
        .on_menu_event(|app, event| match event.id().as_ref() {
            "toggle" => toggle_main(app),
            "reload" => {
                if let Some(w) = app.get_webview_window(MAIN) {
                    let _ = w.eval("location.reload()");
                }
            }
            "gpu" => open_gpu_info(app),
            "quit" => app.exit(0),
            _ => {}
        })
        .build(app)?;
    Ok(())
}

#[tauri_runtime_cef::cef_entry_point]
fn main() {
    let runtime = tauri_runtime_cef::Cef::default()
        // Stay signed in to Outlook across restarts.
        .persist_session_cookies(true);
    tauri::Builder::default()
        .runtime(runtime)
        // Launching it again just brings the existing window forward.
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
            show_main(app)
        }))
        .plugin(tauri_plugin_opener::init())
        .setup(|app| {
            let handle = app.handle().clone();
            build_main_window(&handle)?;
            color_scheme::follow(&handle);
            build_tray(&handle)?;
            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("error while running Outlook for Linux");
}
