//! Microsoft sign-in for Outlook.com: authorization code with PKCE and a loopback redirect (what MSAL calls an
//! interactive sign-in), then refresh tokens.
//!
//! Personal Microsoft accounts (outlook.com, hotmail, live) can read mail only over OAuth and Microsoft Graph; IMAP
//! with a password has been switched off there. The user registers their own (free) application and enters its
//! client ID during setup.
//!
//! The sign-in is kept in `msal-cache.bin`, encrypted with DPAPI, in the JSON format of the MSAL token cache that the
//! Node.js companion (msal-node) wrote: `Account` and `RefreshToken` entries are read from an existing cache, so an
//! installation that signed in with the Node.js companion keeps its sign-in, and they are written back in the same
//! shape. Access tokens are kept in memory only.

use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use base64::Engine;
use serde_json::{Map, Value, json};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

use crate::util::{base64url, random_bytes, sha256};

/// Personal Microsoft accounts only.
pub const AUTHORITY: &str = "https://login.microsoftonline.com/consumers";
pub const SCOPES: &str = "https://graph.microsoft.com/Mail.Read offline_access openid profile";
const ENVIRONMENT: &str = "login.microsoftonline.com";
/// The tenant of personal Microsoft accounts.
const CONSUMERS_TENANT: &str = "9188040d-6c67-4c5b-b112-36a304b66dad";
/// How long the browser sign-in may take.
pub const LOGIN_TIMEOUT: Duration = Duration::from_secs(5 * 60);

/// A failed token request.
#[derive(Debug, Clone)]
pub struct AuthError {
    /// The user has to sign in again (no account, `invalid_grant`, `interaction_required`).
    pub needs_login: bool,
    pub message: String,
}

impl std::fmt::Display for AuthError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}

impl AuthError {
    fn other(m: impl Into<String>) -> AuthError {
        AuthError {
            needs_login: false,
            message: m.into(),
        }
    }
}

pub type BoxFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// Something that hands out Graph access tokens.
pub trait TokenSource: Send + Sync {
    fn access_token(&self) -> BoxFuture<'_, Result<String, AuthError>>;
}

/// Where the token cache text is kept.
pub trait CacheStore: Send + Sync {
    fn load(&self) -> std::io::Result<Option<String>>;
    fn save(&self, text: &str) -> std::io::Result<()>;
}

/// `msal-cache.bin` in the data directory, DPAPI-encrypted.
pub struct DpapiCache;

impl CacheStore for DpapiCache {
    fn load(&self) -> std::io::Result<Option<String>> {
        crate::secrets::read_file(crate::secrets::MSAL_CACHE_FILE)
    }

    fn save(&self, text: &str) -> std::io::Result<()> {
        crate::secrets::write_file(crate::secrets::MSAL_CACHE_FILE, text)
    }
}

/// An in-memory cache (tests).
#[derive(Default)]
pub struct MemoryCache(pub Mutex<Option<String>>);

impl CacheStore for MemoryCache {
    fn load(&self) -> std::io::Result<Option<String>> {
        Ok(self.0.lock().unwrap().clone())
    }

    fn save(&self, text: &str) -> std::io::Result<()> {
        *self.0.lock().unwrap() = Some(text.to_string());
        Ok(())
    }
}

/// The signed-in account as read from the cache.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CachedAccount {
    pub home_account_id: String,
    pub username: String,
    pub refresh_token: String,
}

fn str_field<'a>(v: &'a Value, k: &str) -> &'a str {
    v.get(k).and_then(Value::as_str).unwrap_or("")
}

/// The first account of an MSAL cache and its refresh token (one for `client_id` preferred).
pub fn read_cache(text: &str, client_id: &str) -> Option<CachedAccount> {
    let cache: Value = serde_json::from_str(text).ok()?;
    let accounts = cache.get("Account")?.as_object()?;
    let rts = cache.get("RefreshToken")?.as_object()?;
    let (_, account) = accounts.iter().next()?;
    let home = str_field(account, "home_account_id").to_string();
    let for_account: Vec<&Value> = rts
        .values()
        .filter(|rt| str_field(rt, "home_account_id").eq_ignore_ascii_case(&home))
        .collect();
    let rt = for_account
        .iter()
        .find(|rt| str_field(rt, "client_id").eq_ignore_ascii_case(client_id))
        .or_else(|| for_account.first())?;
    let secret = str_field(rt, "secret");
    if secret.is_empty() {
        return None;
    }
    Some(CachedAccount {
        home_account_id: home,
        username: str_field(account, "username").to_string(),
        refresh_token: secret.to_string(),
    })
}

/// Writes the account and its refresh token into `existing` (other entries are kept), in msal-node's shape.
pub fn write_cache(existing: Option<&str>, client_id: &str, t: &TokenResponse) -> String {
    let mut cache: Map<String, Value> = existing
        .and_then(|s| serde_json::from_str::<Value>(s).ok())
        .and_then(|v| v.as_object().cloned())
        .unwrap_or_default();
    for section in [
        "Account",
        "IdToken",
        "AccessToken",
        "RefreshToken",
        "AppMetadata",
    ] {
        if !cache.get(section).is_some_and(Value::is_object) {
            cache.insert(section.into(), json!({}));
        }
    }
    let home = t.home_account_id.clone();
    let realm = t
        .tenant
        .clone()
        .unwrap_or_else(|| CONSUMERS_TENANT.to_string());
    // Only one account is kept: a new sign-in replaces the old one
    if let Some(accounts) = cache.get_mut("Account").and_then(Value::as_object_mut) {
        accounts.clear();
        accounts.insert(
            format!("{home}-{ENVIRONMENT}-{realm}").to_lowercase(),
            json!({
                "home_account_id": home,
                "environment": ENVIRONMENT,
                "realm": realm,
                "local_account_id": t.local_account_id,
                "username": t.username,
                "authority_type": "MSSTS",
                "client_info": t.client_info,
            }),
        );
    }
    if let (Some(rts), Some(rt)) = (
        cache.get_mut("RefreshToken").and_then(Value::as_object_mut),
        t.refresh_token.as_ref(),
    ) {
        rts.retain(|_, v| !str_field(v, "client_id").eq_ignore_ascii_case(client_id));
        rts.insert(
            format!("{home}-{ENVIRONMENT}-refreshtoken-{client_id}--").to_lowercase(),
            json!({
                "home_account_id": home,
                "environment": ENVIRONMENT,
                "credential_type": "RefreshToken",
                "client_id": client_id,
                "secret": rt,
            }),
        );
    }
    Value::Object(cache).to_string()
}

/// What the token endpoint answered.
#[derive(Clone, Debug, Default)]
pub struct TokenResponse {
    pub access_token: String,
    pub expires_in: u64,
    pub refresh_token: Option<String>,
    pub home_account_id: String,
    pub local_account_id: String,
    pub tenant: Option<String>,
    pub username: String,
    pub client_info: String,
}

fn b64url_json(s: &str) -> Option<Value> {
    let bytes = base64::engine::general_purpose::URL_SAFE_NO_PAD
        .decode(s.trim_end_matches('='))
        .ok()?;
    serde_json::from_slice(&bytes).ok()
}

fn parse_token_response(
    v: &Value,
    previous: Option<&CachedAccount>,
) -> Result<TokenResponse, AuthError> {
    let access_token = str_field(v, "access_token").to_string();
    if access_token.is_empty() {
        return Err(AuthError::other("the token endpoint sent no access token"));
    }
    let client_info = str_field(v, "client_info").to_string();
    let (uid, utid) = b64url_json(&client_info)
        .map(|ci| {
            (
                str_field(&ci, "uid").to_string(),
                str_field(&ci, "utid").to_string(),
            )
        })
        .unwrap_or_default();
    let claims = str_field(v, "id_token")
        .split('.')
        .nth(1)
        .and_then(b64url_json)
        .unwrap_or(Value::Null);
    let home_account_id = if !uid.is_empty() {
        format!("{uid}.{utid}")
    } else {
        previous
            .map(|p| p.home_account_id.clone())
            .unwrap_or_default()
    };
    let username = [
        str_field(&claims, "preferred_username"),
        str_field(&claims, "email"),
    ]
    .into_iter()
    .find(|s| !s.is_empty())
    .map(str::to_string)
    .or_else(|| previous.map(|p| p.username.clone()))
    .unwrap_or_default();
    let oid = str_field(&claims, "oid");
    Ok(TokenResponse {
        access_token,
        expires_in: v.get("expires_in").and_then(Value::as_u64).unwrap_or(3600),
        refresh_token: v
            .get("refresh_token")
            .and_then(Value::as_str)
            .map(str::to_string),
        local_account_id: if oid.is_empty() {
            uid.clone()
        } else {
            oid.to_string()
        },
        tenant: (!utid.is_empty()).then_some(utid),
        home_account_id,
        username,
        client_info,
    })
}

/// POST to the token endpoint.
async fn token_request(
    http: &reqwest::Client,
    authority: &str,
    form: &[(&str, &str)],
    previous: Option<&CachedAccount>,
) -> Result<TokenResponse, AuthError> {
    let body: String = form_urlencoded::Serializer::new(String::new())
        .extend_pairs(form)
        .finish();
    let res = http
        .post(format!("{authority}/oauth2/v2.0/token"))
        .header("content-type", "application/x-www-form-urlencoded")
        .body(body)
        .send()
        .await
        .map_err(|e| AuthError::other(e.to_string()))?;
    let status = res.status();
    let bytes = res
        .bytes()
        .await
        .map_err(|e| AuthError::other(e.to_string()))?;
    let v: Value = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
    if !status.is_success() {
        let error = str_field(&v, "error");
        let description = str_field(&v, "error_description");
        return Err(AuthError {
            needs_login: matches!(
                error,
                "invalid_grant" | "interaction_required" | "consent_required"
            ),
            message: if description.is_empty() {
                format!("{error} ({status})")
            } else {
                format!("{error}: {description}")
            },
        });
    }
    parse_token_response(&v, previous)
}

pub fn http_client() -> reqwest::Client {
    reqwest::Client::builder()
        .use_preconfigured_tls((*crate::sources::net::tls_config()).clone())
        .connect_timeout(Duration::from_secs(20))
        .timeout(Duration::from_secs(60))
        .build()
        .expect("HTTP client")
}

struct Cached {
    token: String,
    valid_until: std::time::Instant,
}

/// Access tokens from the stored refresh token.
pub struct MsalTokens {
    client_id: String,
    authority: String,
    cache: Arc<dyn CacheStore>,
    http: reqwest::Client,
    current: tokio::sync::Mutex<Option<Cached>>,
}

impl MsalTokens {
    pub fn new(client_id: &str, authority: &str, cache: Arc<dyn CacheStore>) -> MsalTokens {
        MsalTokens {
            client_id: client_id.to_string(),
            authority: authority.to_string(),
            cache,
            http: http_client(),
            current: tokio::sync::Mutex::new(None),
        }
    }

    async fn refresh(&self) -> Result<Cached, AuthError> {
        let text = self
            .cache
            .load()
            .map_err(|e| AuthError::other(e.to_string()))?;
        let Some(account) = text.as_deref().and_then(|t| read_cache(t, &self.client_id)) else {
            return Err(AuthError {
                needs_login: true,
                message: crate::t!("outlook.notSignedIn"),
            });
        };
        let t = token_request(
            &self.http,
            &self.authority,
            &[
                ("client_id", &self.client_id),
                ("grant_type", "refresh_token"),
                ("refresh_token", &account.refresh_token),
                ("scope", SCOPES),
                ("client_info", "1"),
            ],
            Some(&account),
        )
        .await?;
        // Microsoft rotates refresh tokens: keep the new one
        if t.refresh_token.is_some() {
            let _ = self
                .cache
                .save(&write_cache(text.as_deref(), &self.client_id, &t));
        }
        Ok(Cached {
            token: t.access_token,
            valid_until: std::time::Instant::now()
                + Duration::from_secs(t.expires_in.saturating_sub(300).max(60)),
        })
    }
}

impl TokenSource for MsalTokens {
    fn access_token(&self) -> BoxFuture<'_, Result<String, AuthError>> {
        Box::pin(async move {
            let mut cur = self.current.lock().await;
            if let Some(c) = cur.as_ref() {
                if c.valid_until > std::time::Instant::now() {
                    return Ok(c.token.clone());
                }
            }
            let fresh = self.refresh().await?;
            let token = fresh.token.clone();
            *cur = Some(fresh);
            Ok(token)
        })
    }
}

/// A fixed token (tests).
pub struct StaticToken(pub String);

impl TokenSource for StaticToken {
    fn access_token(&self) -> BoxFuture<'_, Result<String, AuthError>> {
        let t = self.0.clone();
        Box::pin(async move { Ok(t) })
    }
}

/// Is a stored sign-in present (account and refresh token)? Read-only.
pub fn signed_in(cache_text: Option<&str>) -> bool {
    let Some(v) = cache_text.and_then(|t| serde_json::from_str::<Value>(t).ok()) else {
        return false;
    };
    let non_empty = |k: &str| {
        v.get(k)
            .and_then(Value::as_object)
            .is_some_and(|m| !m.is_empty())
    };
    non_empty("Account") && non_empty("RefreshToken")
}

fn query_value(query: &str, name: &str) -> Option<String> {
    form_urlencoded::parse(query.as_bytes())
        .find(|(k, _)| k == name)
        .map(|(_, v)| v.into_owned())
}

/// The sign-in page's answer to the browser.
fn browser_page(ok: bool) -> String {
    let text = if ok {
        crate::t!("setup.outlook.browserDone")
    } else {
        crate::t!("setup.outlook.browserFailed")
    };
    let body = format!(
        "<!DOCTYPE html><html><head><meta charset=\"utf-8\"><title>Codehop</title></head><body style=\"font-family:sans-serif;margin:3em\"><p>{text}</p></body></html>"
    );
    format!(
        "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nCache-Control: no-store\r\nConnection: close\r\nContent-Length: {}\r\n\r\n{body}",
        body.len()
    )
}

/// Waits for the browser's redirect to the loopback address; returns the authorization code.
async fn wait_for_code(listener: TcpListener, state: &str) -> Result<String, AuthError> {
    loop {
        let (mut sock, _) = listener
            .accept()
            .await
            .map_err(|e| AuthError::other(e.to_string()))?;
        let mut buf = Vec::new();
        let mut tmp = [0u8; 4096];
        // the request head only
        while !buf.windows(4).any(|w| w == b"\r\n\r\n") && buf.len() < 16 * 1024 {
            match tokio::time::timeout(Duration::from_secs(10), sock.read(&mut tmp)).await {
                Ok(Ok(n)) if n > 0 => buf.extend_from_slice(&tmp[..n]),
                _ => break,
            }
        }
        let head = String::from_utf8_lossy(&buf);
        let target = head
            .lines()
            .next()
            .and_then(|l| l.split(' ').nth(1))
            .unwrap_or("/")
            .to_string();
        let query = target.split_once('?').map(|(_, q)| q).unwrap_or("");
        let code = query_value(query, "code");
        let error = query_value(query, "error");
        if code.is_none() && error.is_none() {
            // e.g. /favicon.ico
            let _ = sock
                .write_all(
                    b"HTTP/1.1 404 Not Found\r\nConnection: close\r\nContent-Length: 0\r\n\r\n",
                )
                .await;
            continue;
        }
        if query_value(query, "state").as_deref() != Some(state) {
            let _ = sock.write_all(browser_page(false).as_bytes()).await;
            return Err(AuthError::other(
                "the sign-in answer does not belong to this sign-in (state)",
            ));
        }
        let _ = sock
            .write_all(browser_page(code.is_some()).as_bytes())
            .await;
        let _ = sock.shutdown().await;
        return match (code, error) {
            (Some(c), _) => Ok(c),
            (None, Some(e)) => Err(AuthError::other(
                match query_value(query, "error_description") {
                    Some(d) => format!("{e}: {d}"),
                    None => e,
                },
            )),
            _ => unreachable!(),
        };
    }
}

/// One-time sign-in (during setup): opens the browser with Microsoft's sign-in page, receives the authorization code
/// on a loopback address, exchanges it (with the PKCE verifier) for tokens and stores the sign-in.
/// `open`: shows the sign-in address to the user (prints it and opens the browser). Returns the account name.
pub async fn login_interactive(
    client_id: &str,
    authority: &str,
    cache: &dyn CacheStore,
    open: &(dyn Fn(&str) + Send + Sync),
) -> Result<String, AuthError> {
    let listener = TcpListener::bind("127.0.0.1:0")
        .await
        .map_err(|e| AuthError::other(e.to_string()))?;
    let port = listener
        .local_addr()
        .map_err(|e| AuthError::other(e.to_string()))?
        .port();
    let redirect = format!("http://localhost:{port}");
    let verifier = base64url(&random_bytes(32));
    let challenge = base64url(&sha256(verifier.as_bytes()));
    let state = base64url(&random_bytes(16));
    let url = format!(
        "{authority}/oauth2/v2.0/authorize?{}",
        form_urlencoded::Serializer::new(String::new())
            .extend_pairs([
                ("client_id", client_id),
                ("response_type", "code"),
                ("redirect_uri", &redirect),
                ("response_mode", "query"),
                ("scope", SCOPES),
                ("code_challenge", &challenge),
                ("code_challenge_method", "S256"),
                ("state", &state),
                ("prompt", "select_account"),
                ("client_info", "1"),
            ])
            .finish()
    );
    open(&url);
    let code = tokio::time::timeout(LOGIN_TIMEOUT, wait_for_code(listener, &state))
        .await
        .map_err(|_| AuthError::other("the sign-in was not completed in time"))??;
    let t = token_request(
        &http_client(),
        authority,
        &[
            ("client_id", client_id),
            ("grant_type", "authorization_code"),
            ("code", &code),
            ("redirect_uri", &redirect),
            ("code_verifier", &verifier),
            ("scope", SCOPES),
            ("client_info", "1"),
        ],
        None,
    )
    .await?;
    let existing = cache.load().ok().flatten();
    cache
        .save(&write_cache(existing.as_deref(), client_id, &t))
        .map_err(|e| AuthError::other(e.to_string()))?;
    Ok(t.username)
}

/// Opens a URL in the default browser.
pub fn open_browser(url: &str) {
    #[cfg(windows)]
    {
        let _ = std::process::Command::new("rundll32.exe")
            .args(["url.dll,FileProtocolHandler", url])
            .spawn();
    }
    #[cfg(not(windows))]
    {
        let _ = std::process::Command::new("xdg-open").arg(url).spawn();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn jwt(claims: Value) -> String {
        format!("e30.{}.sig", base64url(claims.to_string().as_bytes()))
    }

    #[test]
    fn cache_round_trip_in_msal_shape() {
        let v = json!({
            "access_token": "at",
            "expires_in": 3600,
            "refresh_token": "rt-1",
            "client_info": base64url(br#"{"uid":"00000000-0000-0000-aaaa-bbbbbbbbbbbb","utid":"9188040d-6c67-4c5b-b112-36a304b66dad"}"#),
            "id_token": jwt(json!({ "preferred_username": "me@outlook.com", "oid": "oid-1" })),
        });
        let t = parse_token_response(&v, None).unwrap();
        assert_eq!(t.username, "me@outlook.com");
        assert_eq!(
            t.home_account_id,
            "00000000-0000-0000-aaaa-bbbbbbbbbbbb.9188040d-6c67-4c5b-b112-36a304b66dad"
        );
        let text = write_cache(
            Some(r#"{"AppMetadata":{"x":{"client_id":"c"}}}"#),
            "Client-Id",
            &t,
        );
        assert!(signed_in(Some(&text)));
        let acc = read_cache(&text, "client-id").unwrap();
        assert_eq!(acc.refresh_token, "rt-1");
        assert_eq!(acc.username, "me@outlook.com");
        let cache: Value = serde_json::from_str(&text).unwrap();
        assert!(
            cache["AppMetadata"]["x"].is_object(),
            "other entries are kept"
        );
        let key = cache["RefreshToken"]
            .as_object()
            .unwrap()
            .keys()
            .next()
            .unwrap()
            .clone();
        assert!(
            key.ends_with("-login.microsoftonline.com-refreshtoken-client-id--"),
            "{key}"
        );
        // A rotated refresh token replaces the old one
        let t2 = TokenResponse {
            refresh_token: Some("rt-2".into()),
            ..t
        };
        let text2 = write_cache(Some(&text), "client-id", &t2);
        assert_eq!(
            read_cache(&text2, "client-id").unwrap().refresh_token,
            "rt-2"
        );
        let cache2: Value = serde_json::from_str(&text2).unwrap();
        assert_eq!(cache2["RefreshToken"].as_object().unwrap().len(), 1);
    }

    #[test]
    fn reads_a_cache_written_by_msal_node() {
        // The shape msal-node 2+ writes (values shortened)
        let text = r#"{"Account":{"uid.utid-login.microsoftonline.com-9188040d-6c67-4c5b-b112-36a304b66dad":{"home_account_id":"uid.utid","environment":"login.microsoftonline.com","realm":"9188040d-6c67-4c5b-b112-36a304b66dad","local_account_id":"oid","username":"someone@outlook.com","authority_type":"MSSTS"}},"IdToken":{},"AccessToken":{},"RefreshToken":{"uid.utid-login.microsoftonline.com-refreshtoken-0f1e2d3c-4b5a-6978-8796-a5b4c3d2e1f0--":{"home_account_id":"uid.utid","environment":"login.microsoftonline.com","credential_type":"RefreshToken","client_id":"0f1e2d3c-4b5a-6978-8796-a5b4c3d2e1f0","secret":"M.C5_BAY.0.U.-refresh"}},"AppMetadata":{}}"#;
        let acc = read_cache(text, "0f1e2d3c-4b5a-6978-8796-a5b4c3d2e1f0").unwrap();
        assert_eq!(acc.username, "someone@outlook.com");
        assert_eq!(acc.refresh_token, "M.C5_BAY.0.U.-refresh");
        assert!(signed_in(Some(text)));
        assert!(!signed_in(Some(r#"{"Account":{},"RefreshToken":{}}"#)));
        assert!(!signed_in(None));
        assert!(read_cache("{}", "x").is_none());
    }
}
