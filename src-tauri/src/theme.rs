//! Light/dark: follows the desktop's colour preference (the freedesktop portal setting that
//! GNOME, KDE and others publish), live. OUTLOOK_THEME=light / dark forces one.
//!
//! The window theme drives WebKitGTK's `prefers-color-scheme`; the UI also gets a `theme`
//! event ("light", "dark" or "" for no preference) so it never depends on that mapping alone.

use std::sync::Mutex;
use tauri::{AppHandle, Emitter, Manager, Theme};

#[derive(Default)]
pub struct Current(pub Mutex<String>);

fn apply(app: &AppHandle, theme: Option<Theme>) {
    let name = match theme {
        Some(Theme::Dark) => "dark",
        Some(Theme::Light) => "light",
        _ => "",
    };
    *app.state::<Current>().0.lock().unwrap() = name.to_string();
    for window in app.webview_windows().values() {
        let _ = window.set_theme(theme);
    }
    let _ = app.emit("theme", name);
}

#[cfg(target_os = "linux")]
mod linux {
    use gio::glib::{prelude::*, Variant, VariantTy};
    use gio::prelude::*;
    use tauri::{AppHandle, Theme};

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

    fn gsettings_theme(settings: &gio::Settings) -> Option<Theme> {
        match settings.string(KEY).as_str() {
            "prefer-dark" => Some(Theme::Dark),
            "prefer-light" => Some(Theme::Light),
            _ => None,
        }
    }

    /// No portal: follow GNOME's own setting, if its schema is installed.
    fn follow_gsettings(app: &AppHandle) {
        let schema = "org.gnome.desktop.interface";
        let Some(found) = gio::SettingsSchemaSource::default().and_then(|s| s.lookup(schema, true))
        else {
            return;
        };
        if !found.has_key(KEY) {
            return;
        }
        let settings = gio::Settings::new(schema);
        super::apply(app, gsettings_theme(&settings));
        let app = app.clone();
        settings.connect_changed(Some(KEY), move |s, _| super::apply(&app, gsettings_theme(s)));
        std::mem::forget(settings);
    }

    pub fn follow(app: &AppHandle) {
        let Ok(conn) = gio::bus_get_sync(gio::BusType::Session, None::<&gio::Cancellable>) else {
            return follow_gsettings(app);
        };
        let Some(initial) = read(&conn) else {
            return follow_gsettings(app);
        };
        super::apply(app, initial);
        let app = app.clone();
        conn.signal_subscribe(
            Some(PORTAL),
            Some(IFACE),
            Some("SettingChanged"),
            Some(PATH),
            None,
            gio::DBusSignalFlags::NONE,
            move |_, _, _, _, _, params| {
                let ns = params.child_value(0);
                let key = params.child_value(1);
                if ns.str() == Some(NAMESPACE) && key.str() == Some(KEY) {
                    super::apply(&app, to_theme(&params.child_value(2)));
                }
            },
        );
        std::mem::forget(conn);
    }
}

pub fn follow(app: &AppHandle) {
    match std::env::var("OUTLOOK_THEME").as_deref() {
        Ok("dark") => return apply(app, Some(Theme::Dark)),
        Ok("light") => return apply(app, Some(Theme::Light)),
        _ => {}
    }
    #[cfg(target_os = "linux")]
    linux::follow(app);
}
