//! Calls to Microsoft Graph on behalf of the signed-in user.
//!
//! The UI never sees a token: it asks for a path under /me and gets JSON back.

use crate::auth::{Auth, SIGN_IN_REQUIRED};
use reqwest::{Method, StatusCode};
use serde_json::Value;
use std::time::Duration;

pub const BASE: &str = "https://graph.microsoft.com/v1.0";

/// Only the user's own data (/me/...) is reachable, by relative path or full nextLink URL.
fn resolve(path: &str) -> Result<String, String> {
    let rel = path.strip_prefix(BASE).unwrap_or(path);
    if !(rel == "/me" || rel.starts_with("/me/") || rel.starts_with("/me?")) || rel.contains("..") {
        return Err(format!("Not an allowed Graph path: {path}"));
    }
    Ok(format!("{BASE}{rel}"))
}

pub struct Request<'a> {
    pub method: &'a str,
    pub path: &'a str,
    pub body: Option<&'a Value>,
    /// Value for Graph's `Prefer` header, e.g. `outlook.body-content-type="html"`.
    pub prefer: Option<&'a str>,
}

/// One Graph call, retried once after a stale token (401) or throttling (429/503).
async fn send(auth: &Auth, req: &Request<'_>) -> Result<reqwest::Response, String> {
    let url = resolve(req.path)?;
    let method = Method::from_bytes(req.method.as_bytes()).map_err(|e| e.to_string())?;
    let mut retried = false;
    loop {
        let token = auth.access_token().await?;
        let mut rb = auth.http.request(method.clone(), &url).bearer_auth(token);
        if let Some(body) = req.body {
            rb = rb.json(body);
        } else if method == Method::POST {
            rb = rb.header("Content-Length", "0");
        }
        if let Some(p) = req.prefer {
            rb = rb.header("Prefer", p);
        }
        let resp = rb.send().await.map_err(|e| format!("Can't reach Microsoft Graph: {e}"))?;
        let status = resp.status();
        if !retried && status == StatusCode::UNAUTHORIZED {
            retried = true;
            auth.invalidate().await;
            continue;
        }
        if !retried
            && (status == StatusCode::TOO_MANY_REQUESTS || status == StatusCode::SERVICE_UNAVAILABLE)
        {
            retried = true;
            let wait = resp
                .headers()
                .get("Retry-After")
                .and_then(|v| v.to_str().ok())
                .and_then(|v| v.parse::<u64>().ok())
                .unwrap_or(5)
                .min(30);
            tokio::time::sleep(Duration::from_secs(wait)).await;
            continue;
        }
        if status == StatusCode::UNAUTHORIZED {
            return Err(SIGN_IN_REQUIRED.into());
        }
        if !status.is_success() {
            let body: Value = resp.json().await.unwrap_or(Value::Null);
            let code = body["error"]["code"].as_str().unwrap_or("");
            let msg = body["error"]["message"].as_str().unwrap_or("");
            return Err(format!("Graph {} {}: {}", status.as_u16(), code, msg).trim().to_string());
        }
        return Ok(resp);
    }
}

pub async fn json(auth: &Auth, req: &Request<'_>) -> Result<Value, String> {
    let resp = send(auth, req).await?;
    let bytes = resp.bytes().await.map_err(|e| e.to_string())?;
    if bytes.is_empty() {
        return Ok(Value::Null);
    }
    serde_json::from_slice(&bytes).map_err(|e| e.to_string())
}

pub async fn bytes(auth: &Auth, path: &str) -> Result<Vec<u8>, String> {
    let req = Request { method: "GET", path, body: None, prefer: None };
    let resp = send(auth, &req).await?;
    Ok(resp.bytes().await.map_err(|e| e.to_string())?.to_vec())
}

#[cfg(test)]
mod tests {
    use super::resolve;

    #[test]
    fn only_me_paths() {
        assert!(resolve("/me/mailFolders").is_ok());
        assert!(resolve("/me?$select=mail").is_ok());
        assert!(resolve("https://graph.microsoft.com/v1.0/me/messages?$skip=50").is_ok());
        assert!(resolve("/users/someone@example.com/messages").is_err());
        assert!(resolve("/meetings").is_err());
        assert!(resolve("/me/../users").is_err());
        assert!(resolve("https://evil.example/v1.0/me").is_err());
    }
}
