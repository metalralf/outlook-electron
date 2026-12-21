//! New-mail desktop notifications: checks the Inbox every minute (Graph's push notifications
//! need a public web server, which a desktop app doesn't have).

use crate::{auth::Auth, graph};
use serde_json::Value;
use std::collections::VecDeque;
use std::sync::Arc;
use std::time::Duration;
use tauri::{AppHandle, Emitter};
use tauri_plugin_notification::NotificationExt;

const QUERY: &str = "/me/mailFolders/inbox/messages?$top=25&$orderby=receivedDateTime desc\
                     &$select=id,subject,from,isRead,receivedDateTime";

fn interval() -> Duration {
    let secs = std::env::var("OUTLOOK_POLL_SECONDS")
        .ok()
        .and_then(|s| s.parse::<u64>().ok())
        .unwrap_or(60)
        .max(15);
    Duration::from_secs(secs)
}

pub fn start(app: AppHandle, auth: Arc<Auth>) {
    tauri::async_runtime::spawn(async move {
        // Ids already seen; None until the first successful check sets the baseline
        // (so starting the app doesn't announce the whole Inbox).
        let mut seen: Option<VecDeque<String>> = None;
        loop {
            if auth.has_session().await {
                let req = graph::Request { method: "GET", path: QUERY, body: None, prefer: None };
                match graph::json(&auth, &req).await {
                    Ok(v) => check(&app, &v, &mut seen),
                    Err(e) if e == crate::auth::SIGN_IN_REQUIRED => {
                        seen = None;
                        let _ = app.emit("signed-out", ());
                    }
                    Err(_) => {} // offline or throttled: try again next round
                }
            } else {
                seen = None;
            }
            tokio::time::sleep(interval()).await;
        }
    });
}

fn check(app: &AppHandle, page: &Value, seen: &mut Option<VecDeque<String>>) {
    let msgs = page["value"].as_array().cloned().unwrap_or_default();
    let Some(known) = seen.as_mut() else {
        *seen = Some(msgs.iter().filter_map(|m| m["id"].as_str().map(String::from)).collect());
        return;
    };
    let fresh: Vec<&Value> = msgs
        .iter()
        .filter(|m| m["id"].as_str().is_some_and(|id| !known.iter().any(|k| k == id)))
        .collect();
    if fresh.is_empty() {
        return;
    }
    for m in &fresh {
        known.push_back(m["id"].as_str().unwrap_or_default().to_string());
    }
    while known.len() > 500 {
        known.pop_front();
    }
    let _ = app.emit("mail-changed", ());

    let unread: Vec<&&Value> = fresh.iter().filter(|m| m["isRead"] == false).collect();
    if unread.len() > 3 {
        notify(app, &format!("{} new messages", unread.len()), "");
        return;
    }
    for m in unread {
        let from = m["from"]["emailAddress"]["name"]
            .as_str()
            .filter(|s| !s.is_empty())
            .or(m["from"]["emailAddress"]["address"].as_str())
            .unwrap_or("New message");
        let subject = m["subject"].as_str().filter(|s| !s.is_empty()).unwrap_or("(no subject)");
        notify(app, from, subject);
    }
}

fn notify(app: &AppHandle, title: &str, body: &str) {
    let _ = app
        .notification()
        .builder()
        .title(title)
        .body(body)
        .icon("outlook-native")
        .show();
}
