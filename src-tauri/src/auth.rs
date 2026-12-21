//! Microsoft sign-in: OAuth 2.0 authorization code flow with PKCE, as a public client.
//!
//! The sign-in page opens in the system browser (so existing browser sessions, passkeys and
//! company SSO work) and redirects back to a one-shot listener on http://localhost:<port>.
//! Entra ignores the port for localhost redirect URIs, so the app registration only needs
//! `http://localhost` under "Mobile and desktop applications".
//!
//! The refresh token is kept in the desktop keyring (Secret Service: GNOME Keyring, KWallet);
//! if no keyring is running it falls back to a file readable only by the user.

use crate::config;
use base64::engine::general_purpose::URL_SAFE_NO_PAD as B64;
use base64::Engine;
use rand::RngCore;
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::time::{Duration, Instant};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::Mutex;

pub const SCOPES: &str = "offline_access openid profile User.Read Mail.ReadWrite Mail.Send";
const KEYRING_SERVICE: &str = "outlook-native";
const KEYRING_USER: &str = "refresh-token";
const SIGN_IN_TIMEOUT: Duration = Duration::from_secs(300);

/// Returned to the UI when the user has to sign in (again).
pub const SIGN_IN_REQUIRED: &str = "sign-in-required";

pub struct Auth {
    pub http: reqwest::Client,
    /// Access token and when it stops being usable. The lock also serialises refreshes.
    token: Mutex<Option<(String, Instant)>>,
}

#[derive(Deserialize)]
struct TokenResponse {
    access_token: String,
    #[serde(default)]
    expires_in: u64,
    refresh_token: Option<String>,
}

#[derive(Deserialize)]
struct TokenError {
    error: String,
    #[serde(default)]
    error_description: String,
}

impl Auth {
    pub fn new() -> Self {
        let http = reqwest::Client::builder()
            .user_agent(concat!("outlook-native/", env!("CARGO_PKG_VERSION")))
            .timeout(Duration::from_secs(60))
            .build()
            .expect("HTTP client");
        Auth { http, token: Mutex::new(None) }
    }

    pub async fn has_session(&self) -> bool {
        self.token.lock().await.is_some() || load_refresh_token().await.is_some()
    }

    /// A valid access token, refreshing it when it's about to expire.
    pub async fn access_token(&self) -> Result<String, String> {
        let mut guard = self.token.lock().await;
        if let Some((token, until)) = guard.as_ref() {
            if Instant::now() < *until {
                return Ok(token.clone());
            }
        }
        let refresh = load_refresh_token().await.ok_or(SIGN_IN_REQUIRED)?;
        let cfg = config::load();
        let form = [
            ("client_id", cfg.client_id.as_str()),
            ("grant_type", "refresh_token"),
            ("refresh_token", refresh.as_str()),
            ("scope", SCOPES),
        ];
        match self.token_request(&cfg.tenant, &form).await {
            Ok(t) => Ok(self.keep(&mut guard, t).await),
            Err((code, msg)) => {
                // invalid_grant: refresh token revoked/expired, or the user must consent/MFA again.
                if code == "invalid_grant" || code == "interaction_required" {
                    *guard = None;
                    clear_refresh_token().await;
                    Err(SIGN_IN_REQUIRED.to_string())
                } else {
                    Err(msg)
                }
            }
        }
    }

    /// Forget the cached access token (after Graph rejected it).
    pub async fn invalidate(&self) {
        *self.token.lock().await = None;
    }

    pub async fn sign_out(&self) {
        *self.token.lock().await = None;
        clear_refresh_token().await;
    }

    async fn keep(&self, slot: &mut Option<(String, Instant)>, t: TokenResponse) -> String {
        if let Some(rt) = &t.refresh_token {
            store_refresh_token(rt.clone()).await;
        }
        // Renew a few minutes early so a request never goes out with an expiring token.
        let life = Duration::from_secs(t.expires_in.max(300) - 240);
        *slot = Some((t.access_token.clone(), Instant::now() + life));
        t.access_token
    }

    async fn token_request(
        &self,
        tenant: &str,
        form: &[(&str, &str)],
    ) -> Result<TokenResponse, (String, String)> {
        let url = format!("https://login.microsoftonline.com/{tenant}/oauth2/v2.0/token");
        let resp = self
            .http
            .post(url)
            .form(form)
            .send()
            .await
            .map_err(|e| ("network".to_string(), format!("Can't reach Microsoft sign-in: {e}")))?;
        let ok = resp.status().is_success();
        let body = resp.bytes().await.map_err(|e| ("network".to_string(), e.to_string()))?;
        if ok {
            serde_json::from_slice(&body).map_err(|e| ("parse".to_string(), e.to_string()))
        } else {
            let err: TokenError = serde_json::from_slice(&body).unwrap_or(TokenError {
                error: "unknown".into(),
                error_description: String::from_utf8_lossy(&body).into_owned(),
            });
            Err((err.error, err.error_description))
        }
    }

    /// Interactive sign-in in the system browser. `open` opens a URL there.
    pub async fn sign_in(&self, open: impl Fn(&str) -> Result<(), String>) -> Result<(), String> {
        let cfg = config::load();
        if cfg.client_id.is_empty() {
            return Err("No application (client) ID is set yet.".into());
        }
        let verifier = random_b64(48);
        let challenge = B64.encode(Sha256::digest(verifier.as_bytes()));
        let state = random_b64(24);

        let v4 = TcpListener::bind("127.0.0.1:0").await.map_err(|e| e.to_string())?;
        let port = v4.local_addr().map_err(|e| e.to_string())?.port();
        // Browsers may resolve "localhost" to ::1 first; listen there too when possible.
        let v6 = TcpListener::bind(("::1", port)).await.ok();
        let redirect = format!("http://localhost:{port}");

        let mut url = url::Url::parse(&format!(
            "https://login.microsoftonline.com/{}/oauth2/v2.0/authorize",
            cfg.tenant
        ))
        .map_err(|e| e.to_string())?;
        url.query_pairs_mut()
            .append_pair("client_id", &cfg.client_id)
            .append_pair("response_type", "code")
            .append_pair("redirect_uri", &redirect)
            .append_pair("response_mode", "query")
            .append_pair("scope", SCOPES)
            .append_pair("code_challenge", &challenge)
            .append_pair("code_challenge_method", "S256")
            .append_pair("state", &state)
            .append_pair("prompt", "select_account");
        open(url.as_str())?;

        let params = tokio::time::timeout(SIGN_IN_TIMEOUT, wait_for_redirect(&v4, v6.as_ref()))
            .await
            .map_err(|_| "Sign-in timed out. Try again.".to_string())??;

        let get = |k: &str| params.iter().find(|(n, _)| n == k).map(|(_, v)| v.clone());
        if let Some(err) = get("error") {
            let desc = get("error_description").unwrap_or_default();
            return Err(format!("{err}: {desc}"));
        }
        if get("state").as_deref() != Some(state.as_str()) {
            return Err("Sign-in answer didn't match this request; try again.".into());
        }
        let code = get("code").ok_or("Sign-in didn't return a code.")?;
        let form = [
            ("client_id", cfg.client_id.as_str()),
            ("grant_type", "authorization_code"),
            ("code", code.as_str()),
            ("redirect_uri", redirect.as_str()),
            ("code_verifier", verifier.as_str()),
            ("scope", SCOPES),
        ];
        let t = self
            .token_request(&cfg.tenant, &form)
            .await
            .map_err(|(code, msg)| format!("{code}: {msg}"))?;
        let mut guard = self.token.lock().await;
        self.keep(&mut guard, t).await;
        Ok(())
    }
}

fn random_b64(bytes: usize) -> String {
    let mut buf = vec![0u8; bytes];
    rand::thread_rng().fill_bytes(&mut buf);
    B64.encode(buf)
}

/// Accept connections until one carries the OAuth answer (code or error) in its query.
async fn wait_for_redirect(
    v4: &TcpListener,
    v6: Option<&TcpListener>,
) -> Result<Vec<(String, String)>, String> {
    loop {
        let (mut stream, _) = match v6 {
            Some(v6) => tokio::select! { r = v4.accept() => r, r = v6.accept() => r },
            None => v4.accept().await,
        }
        .map_err(|e| e.to_string())?;
        let Some(target) = read_request_target(&mut stream).await else { continue };
        let parsed = url::Url::parse(&format!("http://localhost{target}"));
        let params: Vec<(String, String)> = match parsed {
            Ok(u) => u.query_pairs().map(|(k, v)| (k.into_owned(), v.into_owned())).collect(),
            Err(_) => Vec::new(),
        };
        let answered = params.iter().any(|(k, _)| k == "code" || k == "error");
        if !answered {
            let _ = stream
                .write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")
                .await;
            continue;
        }
        let ok = params.iter().any(|(k, _)| k == "code");
        let msg = if ok {
            "You're signed in. You can close this tab and go back to Outlook Native."
        } else {
            "Sign-in didn't complete. Go back to Outlook Native to see why."
        };
        let html = format!(
            "<!DOCTYPE html><meta charset=utf-8><title>Outlook Native</title>\
             <body style=\"font:16px system-ui;margin:4em auto;max-width:32em;text-align:center\">\
             <p>{msg}</p></body>"
        );
        let resp = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\n\
             Connection: close\r\nCache-Control: no-store\r\n\r\n{html}",
            html.len()
        );
        let _ = stream.write_all(resp.as_bytes()).await;
        let _ = stream.shutdown().await;
        return Ok(params);
    }
}

/// The request target ("/?code=...") of an HTTP request, read up to the end of its headers.
async fn read_request_target(stream: &mut TcpStream) -> Option<String> {
    let mut buf = Vec::with_capacity(4096);
    let mut chunk = [0u8; 2048];
    while !buf.windows(4).any(|w| w == b"\r\n\r\n") && buf.len() < 32 * 1024 {
        let n = tokio::time::timeout(Duration::from_secs(10), stream.read(&mut chunk))
            .await
            .ok()?
            .ok()?;
        if n == 0 {
            break;
        }
        buf.extend_from_slice(&chunk[..n]);
    }
    let text = String::from_utf8_lossy(&buf);
    let line = text.lines().next()?;
    let mut parts = line.split_whitespace();
    (parts.next()? == "GET").then(|| parts.next().map(str::to_string))?
}

// ---- refresh token storage -------------------------------------------------------------

fn fallback_file() -> std::path::PathBuf {
    config::dir().join("refresh-token")
}

async fn store_refresh_token(token: String) {
    let _ = tokio::task::spawn_blocking(move || {
        let in_keyring = keyring::Entry::new(KEYRING_SERVICE, KEYRING_USER)
            .and_then(|e| e.set_password(&token))
            .is_ok();
        if in_keyring {
            let _ = std::fs::remove_file(fallback_file());
        } else {
            write_private(&fallback_file(), token.as_bytes());
        }
    })
    .await;
}

async fn load_refresh_token() -> Option<String> {
    tokio::task::spawn_blocking(|| {
        keyring::Entry::new(KEYRING_SERVICE, KEYRING_USER)
            .and_then(|e| e.get_password())
            .ok()
            .or_else(|| std::fs::read_to_string(fallback_file()).ok())
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
    })
    .await
    .ok()
    .flatten()
}

async fn clear_refresh_token() {
    let _ = tokio::task::spawn_blocking(|| {
        if let Ok(e) = keyring::Entry::new(KEYRING_SERVICE, KEYRING_USER) {
            let _ = e.delete_credential();
        }
        let _ = std::fs::remove_file(fallback_file());
    })
    .await;
}

fn write_private(path: &std::path::Path, data: &[u8]) {
    use std::io::Write;
    use std::os::unix::fs::OpenOptionsExt;
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    if let Ok(mut f) = std::fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .mode(0o600)
        .open(path)
    {
        let _ = f.write_all(data);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn loopback_listener_returns_the_oauth_answer() {
        let v4 = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = v4.local_addr().unwrap().port();
        let client = tokio::spawn(async move {
            // A stray request (browsers ask for a favicon) gets a 404 and is skipped.
            for target in ["/favicon.ico", "/?code=abc%2F1&state=s1"] {
                let mut s = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
                let req = format!("GET {target} HTTP/1.1\r\nHost: localhost\r\n\r\n");
                s.write_all(req.as_bytes()).await.unwrap();
                let mut resp = String::new();
                s.read_to_string(&mut resp).await.unwrap();
                assert!(resp.starts_with(if target.contains("code") { "HTTP/1.1 200" } else { "HTTP/1.1 404" }));
            }
        });
        let params = wait_for_redirect(&v4, None).await.unwrap();
        client.await.unwrap();
        assert!(params.contains(&("code".into(), "abc/1".into())));
        assert!(params.contains(&("state".into(), "s1".into())));
    }

    #[test]
    fn pkce_challenge_is_base64url_sha256() {
        // RFC 7636 appendix B test vector.
        let v = "dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk";
        assert_eq!(B64.encode(Sha256::digest(v.as_bytes())), "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM");
    }
}
