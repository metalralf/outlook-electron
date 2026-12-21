// No console window on Windows release builds (harmless elsewhere).
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod auth;
mod config;
mod graph;
mod mailwatch;
mod theme;

use auth::Auth;
use serde::Serialize;
use serde_json::Value;
use std::path::PathBuf;
use std::sync::Arc;
use tauri::{
    menu::{Menu, MenuItem},
    tray::TrayIconBuilder,
    AppHandle, Manager, State, WindowEvent,
};
use tauri_plugin_opener::OpenerExt;

type AuthState = Arc<Auth>;

#[derive(Serialize)]
struct Status {
    configured: bool,
    signed_in: bool,
    client_id: String,
    tenant: String,
    account: Option<String>,
    /// True when the client ID comes from OUTLOOK_CLIENT_ID (the setup screen can't change it).
    from_env: bool,
}

#[tauri::command]
async fn status(auth: State<'_, AuthState>) -> Result<Status, String> {
    let cfg = config::load();
    Ok(Status {
        configured: !cfg.client_id.is_empty(),
        signed_in: !cfg.client_id.is_empty() && auth.has_session().await,
        from_env: std::env::var("OUTLOOK_CLIENT_ID").is_ok_and(|v| !v.trim().is_empty()),
        client_id: cfg.client_id,
        tenant: cfg.tenant,
        account: cfg.account,
    })
}

fn looks_like_guid(s: &str) -> bool {
    let parts: Vec<&str> = s.split('-').collect();
    parts.iter().map(|p| p.len()).eq([8, 4, 4, 4, 12])
        && s.chars().all(|c| c == '-' || c.is_ascii_hexdigit())
}

#[tauri::command]
async fn save_config(
    auth: State<'_, AuthState>,
    client_id: String,
    tenant: String,
) -> Result<(), String> {
    let client_id = client_id.trim().to_string();
    let tenant = tenant.trim().to_string();
    if !looks_like_guid(&client_id) {
        return Err("The application (client) ID looks like 00000000-0000-0000-0000-000000000000.".into());
    }
    if !tenant.is_empty()
        && !tenant.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '.')
    {
        return Err("The tenant is a directory ID, a domain like contoso.com, or empty.".into());
    }
    let mut cfg = config::load();
    if cfg.client_id != client_id || cfg.tenant != tenant {
        auth.sign_out().await; // tokens belong to the old app registration
        cfg.account = None;
    }
    cfg.client_id = client_id;
    cfg.tenant = if tenant.is_empty() { config::DEFAULT_TENANT.into() } else { tenant };
    config::save(&cfg)
}

#[tauri::command]
async fn sign_in(app: AppHandle, auth: State<'_, AuthState>) -> Result<String, String> {
    let opener = app.clone();
    auth.sign_in(move |url| {
        opener.opener().open_url(url, None::<&str>).map_err(|e| e.to_string())
    })
    .await?;
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.set_focus();
    }
    let me = graph::json(
        &auth,
        &graph::Request {
            method: "GET",
            path: "/me?$select=displayName,mail,userPrincipalName",
            body: None,
            prefer: None,
        },
    )
    .await?;
    let account = me["mail"]
        .as_str()
        .filter(|s| !s.is_empty())
        .or(me["userPrincipalName"].as_str())
        .unwrap_or_default()
        .to_string();
    let mut cfg = config::load();
    cfg.account = Some(account.clone());
    let _ = config::save(&cfg);
    Ok(account)
}

#[tauri::command]
async fn sign_out(auth: State<'_, AuthState>) -> Result<(), String> {
    auth.sign_out().await;
    let mut cfg = config::load();
    cfg.account = None;
    config::save(&cfg)
}

#[tauri::command]
async fn graph(
    auth: State<'_, AuthState>,
    method: String,
    path: String,
    body: Option<Value>,
    prefer: Option<String>,
) -> Result<Value, String> {
    let req = graph::Request {
        method: &method,
        path: &path,
        body: body.as_ref(),
        prefer: prefer.as_deref(),
    };
    graph::json(&auth, &req).await
}

/// A file name that is safe to create: no path separators or control characters.
fn safe_name(name: &str) -> String {
    let cleaned: String = name
        .chars()
        .map(|c| if c == '/' || c == '\\' || c.is_control() { '_' } else { c })
        .collect();
    let cleaned = cleaned.trim().trim_start_matches('.').to_string();
    if cleaned.is_empty() { "attachment".into() } else { cleaned }
}

fn unused_path(dir: &std::path::Path, name: &str) -> PathBuf {
    let first = dir.join(name);
    if !first.exists() {
        return first;
    }
    let (stem, ext) = match name.rfind('.') {
        Some(i) if i > 0 => (&name[..i], &name[i..]),
        _ => (name, ""),
    };
    (1..)
        .map(|n| dir.join(format!("{stem} ({n}){ext}")))
        .find(|p| !p.exists())
        .unwrap()
}

/// Download an attachment into the Downloads folder and show it in the file manager.
#[tauri::command]
async fn save_attachment(
    app: AppHandle,
    auth: State<'_, AuthState>,
    message_id: String,
    attachment_id: String,
    name: String,
) -> Result<String, String> {
    let enc = |s: &str| url::form_urlencoded::byte_serialize(s.as_bytes()).collect::<String>();
    let path = format!(
        "/me/messages/{}/attachments/{}/$value",
        enc(&message_id),
        enc(&attachment_id)
    );
    let data = graph::bytes(&auth, &path).await?;
    let dir = dirs::download_dir()
        .or_else(dirs::home_dir)
        .ok_or("No Downloads folder")?;
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let target = unused_path(&dir, &safe_name(&name));
    std::fs::write(&target, data).map_err(|e| e.to_string())?;
    let _ = app.opener().reveal_item_in_dir(&target);
    Ok(target.display().to_string())
}

/// Links in mail open in the default browser (web and mail links only).
#[tauri::command]
fn open_url(app: AppHandle, url: String) -> Result<(), String> {
    let ok = url::Url::parse(&url)
        .map(|u| matches!(u.scheme(), "http" | "https"))
        .unwrap_or(false);
    if !ok {
        return Err("Only web links can be opened.".into());
    }
    app.opener().open_url(url, None::<&str>).map_err(|e| e.to_string())
}

#[tauri::command]
fn current_theme(cur: State<'_, theme::Current>) -> String {
    cur.0.lock().unwrap().clone()
}

fn show_main(app: &AppHandle) {
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.show();
        let _ = w.unminimize();
        let _ = w.set_focus();
    }
}

fn main() {
    let auth: AuthState = Arc::new(Auth::new());
    tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, _, _| show_main(app)))
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_notification::init())
        .manage(auth.clone())
        .manage(theme::Current::default())
        .invoke_handler(tauri::generate_handler![
            status,
            save_config,
            sign_in,
            sign_out,
            graph,
            save_attachment,
            open_url,
            current_theme
        ])
        .setup(move |app| {
            let handle = app.handle().clone();
            theme::follow(&handle);

            // Tray: closing the window keeps the app running so new-mail notifications go on.
            // OUTLOOK_NO_TRAY=1 makes closing the window quit instead.
            if std::env::var("OUTLOOK_NO_TRAY").is_err() {
                let show = MenuItem::with_id(app, "show", "Show Outlook Native", true, None::<&str>)?;
                let quit = MenuItem::with_id(app, "quit", "Quit", true, None::<&str>)?;
                let menu = Menu::with_items(app, &[&show, &quit])?;
                let mut tray = TrayIconBuilder::with_id("main")
                    .tooltip("Outlook Native")
                    .menu(&menu)
                    .on_menu_event(|app, event| match event.id.as_ref() {
                        "show" => show_main(app),
                        "quit" => app.exit(0),
                        _ => {}
                    });
                if let Some(icon) = app.default_window_icon() {
                    tray = tray.icon(icon.clone());
                }
                if tray.build(app).is_ok() {
                    if let Some(w) = app.get_webview_window("main") {
                        let w2 = w.clone();
                        w.on_window_event(move |e| {
                            if let WindowEvent::CloseRequested { api, .. } = e {
                                api.prevent_close();
                                let _ = w2.hide();
                            }
                        });
                    }
                }
            }

            mailwatch::start(handle, auth.clone());
            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("error while running Outlook Native");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn guid_check() {
        assert!(looks_like_guid("9e5f94bc-e8a4-4e73-b8be-63364c29d753"));
        assert!(!looks_like_guid("not-a-guid"));
        assert!(!looks_like_guid("9e5f94bc-e8a4-4e73-b8be-63364c29d75"));
    }

    #[test]
    fn attachment_names() {
        assert_eq!(safe_name("../../etc/passwd"), "_.._etc_passwd");
        assert_eq!(safe_name(".bashrc"), "bashrc");
        assert_eq!(safe_name("  "), "attachment");
        assert_eq!(safe_name("Report Q4.pdf"), "Report Q4.pdf");
    }
}
