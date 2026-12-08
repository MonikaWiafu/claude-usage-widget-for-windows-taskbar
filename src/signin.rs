//! "Sign in to Claude…": the widget's own login, without Claude Code.
//!
//! This is the same browser sign-in Claude Code does (OAuth with PKCE and a
//! one-off `http://localhost:<port>/callback` redirect). The login is saved in
//! the widget's own folder in Claude Code's file format, so the usual
//! refresh and usage code in `api` works on it unchanged.

use crate::api;
use crate::http;
use serde_json::{json, Value};
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::PathBuf;
use std::time::{Duration, Instant};
use windows_sys::Win32::Security::Cryptography::{BCryptGenRandom, BCRYPT_USE_SYSTEM_PREFERRED_RNG};

const AUTHORIZE_URL: &str = "https://claude.ai/oauth/authorize";
const SCOPES: &str = "user:profile user:inference user:sessions:claude_code";
/// How long to wait for the browser to come back.
const TIMEOUT: Duration = Duration::from_secs(5 * 60);

/// Where the widget keeps its own login:
/// `%LOCALAPPDATA%\ClaudeUsageWidget\account`.
pub fn dir() -> PathBuf {
    let base = std::env::var_os("LOCALAPPDATA").map(PathBuf::from).unwrap_or_else(|| PathBuf::from("."));
    base.join("ClaudeUsageWidget").join("account")
}

fn random(n: usize) -> Result<Vec<u8>, String> {
    let mut buf = vec![0u8; n];
    let r = unsafe { BCryptGenRandom(std::ptr::null_mut(), buf.as_mut_ptr(), n as u32, BCRYPT_USE_SYSTEM_PREFERRED_RNG) };
    if r != 0 {
        return Err(format!("Couldn't make a random key (error {r:#x})."));
    }
    Ok(buf)
}

/// Base64url without padding.
fn b64url(data: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    let mut out = String::new();
    for c in data.chunks(3) {
        let n = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
        for i in 0..c.len() + 1 {
            out.push(T[(n >> (18 - 6 * i) & 63) as usize] as char);
        }
    }
    out
}

fn url_encode(s: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

fn url_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < b.len() {
        match b[i] {
            b'+' => out.push(b' '),
            b'%' if i + 2 < b.len() => {
                match u8::from_str_radix(std::str::from_utf8(&b[i + 1..i + 3]).unwrap_or("zz"), 16) {
                    Ok(v) => {
                        out.push(v);
                        i += 2;
                    }
                    Err(_) => out.push(b'%'),
                }
            }
            c => out.push(c),
        }
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// The value of `key` in a query string.
fn query_param(query: &str, key: &str) -> Option<String> {
    query.split('&').find_map(|kv| {
        let (k, v) = kv.split_once('=').unwrap_or((kv, ""));
        (url_decode(k) == key).then(|| url_decode(v))
    })
}

/// Listens on localhost (IPv4, plus IPv6 on the same port when it's free,
/// since browsers may resolve `localhost` to either).
fn listen() -> Result<(Vec<TcpListener>, u16), String> {
    let v4 = TcpListener::bind("127.0.0.1:0").map_err(|e| format!("Couldn't open a local port: {e}"))?;
    let port = v4.local_addr().map_err(|e| e.to_string())?.port();
    let mut all = vec![v4];
    if let Ok(v6) = TcpListener::bind(("::1", port)) {
        all.push(v6);
    }
    for l in &all {
        l.set_nonblocking(true).map_err(|e| e.to_string())?;
    }
    Ok((all, port))
}

fn respond(mut s: TcpStream, ok: bool, text: &str) {
    let title = if ok { "Signed in" } else { "Sign-in failed" };
    let body = format!(
        "<!doctype html><meta charset=utf-8><title>Claude Usage Widget</title>\
         <body style=\"font-family:Segoe UI,sans-serif;text-align:center;padding-top:15vh\">\
         <h2>{title}</h2><p>{text}</p></body>"
    );
    let _ = write!(
        s,
        "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
}

/// Waits for the browser's `/callback?code=…&state=…` and returns the code.
fn wait_for_code(listeners: &[TcpListener], state: &str) -> Result<String, String> {
    let start = Instant::now();
    loop {
        if start.elapsed() > TIMEOUT {
            return Err("Sign-in timed out. Try again from the widget's menu.".into());
        }
        let conn = listeners.iter().find_map(|l| l.accept().ok());
        let Some((mut s, _)) = conn else {
            std::thread::sleep(Duration::from_millis(100));
            continue;
        };
        let _ = s.set_nonblocking(false);
        let _ = s.set_read_timeout(Some(Duration::from_secs(5)));
        let mut buf = vec![0u8; 8192];
        let n = s.read(&mut buf).unwrap_or(0);
        let req = String::from_utf8_lossy(&buf[..n]);
        // "GET /callback?code=…&state=… HTTP/1.1"
        let target = req.lines().next().and_then(|l| l.split(' ').nth(1)).unwrap_or("");
        let (path, query) = target.split_once('?').unwrap_or((target, ""));
        if path != "/callback" {
            // e.g. the browser asking for /favicon.ico
            let _ = write!(s, "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
            continue;
        }
        if query_param(query, "state").as_deref() != Some(state) {
            respond(s, false, "This sign-in link doesn't match. Try again from the widget's menu.");
            continue;
        }
        if let Some(code) = query_param(query, "code").filter(|c| !c.is_empty()) {
            respond(s, true, "You can close this tab. Your usage will show in the taskbar in a moment.");
            return Ok(code);
        }
        let why = query_param(query, "error_description")
            .or_else(|| query_param(query, "error"))
            .unwrap_or_else(|| "No sign-in code came back.".into());
        respond(s, false, &why);
        return Err(format!("Sign-in was cancelled or failed: {why}"));
    }
}

/// Runs the whole browser sign-in (blocking; call it off the UI thread).
/// Returns the account's email (or a fallback name) once the login is saved.
pub fn sign_in() -> Result<String, String> {
    let verifier = b64url(&random(32)?);
    let challenge = b64url(&crate::update::sha256(verifier.as_bytes()).ok_or("Couldn't hash the sign-in key.")?);
    let state = b64url(&random(32)?);
    let (listeners, port) = listen()?;
    let redirect = format!("http://localhost:{port}/callback");
    let url = format!(
        "{AUTHORIZE_URL}?code=true&client_id={}&response_type=code&redirect_uri={}&scope={}\
         &code_challenge={challenge}&code_challenge_method=S256&state={state}",
        api::CLIENT_ID,
        url_encode(&redirect),
        url_encode(SCOPES),
    );
    crate::open_url(&url);

    let code = wait_for_code(&listeners, &state)?;
    drop(listeners);

    let body = json!({
        "grant_type": "authorization_code",
        "code": code,
        "redirect_uri": redirect,
        "client_id": api::CLIENT_ID,
        "code_verifier": verifier,
        "state": state,
    });
    let resp = http::request(
        "POST",
        api::TOKEN_HOST,
        api::TOKEN_PATH,
        "Content-Type: application/json\r\nAccept: application/json",
        Some(body.to_string().as_bytes()),
    )?;
    if resp.status != 200 {
        return Err(format!("Claude didn't accept the sign-in (HTTP {}). Try again.", resp.status));
    }
    let r: Value = serde_json::from_slice(&resp.body).map_err(|_| "Bad sign-in response.".to_string())?;
    save(&r)
}

/// Writes the token response as `.credentials.json` (and the email as
/// `.claude.json`, which gives the account its name in the menu).
fn save(r: &Value) -> Result<String, String> {
    let access = r["access_token"].as_str().ok_or("Bad sign-in response (no token).")?;
    let now = api::now_ms();
    let mut o = json!({ "accessToken": access });
    if let Some(rt) = r["refresh_token"].as_str() {
        o["refreshToken"] = json!(rt);
    }
    if let Some(sec) = r["expires_in"].as_i64() {
        o["expiresAt"] = json!(now + sec * 1000);
    }
    let scope = r["scope"].as_str().unwrap_or(SCOPES);
    o["scopes"] = json!(scope.split(' ').filter(|s| !s.is_empty()).collect::<Vec<_>>());
    if let Some(sec) = r["refresh_token_expires_in"].as_i64() {
        o["refreshTokenExpiresAt"] = json!(now + sec * 1000);
    }

    let dir = dir();
    std::fs::create_dir_all(&dir).map_err(|e| format!("Couldn't create {}: {e}", dir.display()))?;
    let path = dir.join(".credentials.json");
    let tmp = path.with_extension("json.tmp");
    std::fs::write(&tmp, serde_json::to_vec(&json!({ "claudeAiOauth": o })).unwrap())
        .and_then(|_| std::fs::rename(&tmp, &path))
        .map_err(|e| format!("Couldn't save the login: {e}"))?;

    let email = r["account"]["email_address"].as_str().unwrap_or("").to_string();
    if !email.is_empty() {
        let _ = std::fs::write(
            dir.join(".claude.json"),
            json!({ "oauthAccount": { "emailAddress": email } }).to_string(),
        );
    }
    Ok(if email.is_empty() { "your Claude account".into() } else { email })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64url() {
        assert_eq!(b64url(b""), "");
        assert_eq!(b64url(b"f"), "Zg");
        assert_eq!(b64url(b"fo"), "Zm8");
        assert_eq!(b64url(b"foo"), "Zm9v");
        assert_eq!(b64url(&[0xfb, 0xff]), "-_8");
    }

    #[test]
    fn query() {
        let q = "code=ab%2Bc%23d&state=xyz&e=";
        assert_eq!(query_param(q, "code").as_deref(), Some("ab+c#d"));
        assert_eq!(query_param(q, "state").as_deref(), Some("xyz"));
        assert_eq!(query_param(q, "e").as_deref(), Some(""));
        assert_eq!(query_param(q, "nope"), None);
        assert_eq!(url_decode("100%"), "100%");
        assert_eq!(url_encode("http://localhost:1/callback"), "http%3A%2F%2Flocalhost%3A1%2Fcallback");
    }
}
