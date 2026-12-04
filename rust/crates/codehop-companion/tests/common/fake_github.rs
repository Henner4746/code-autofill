//! A fake GitHub release API and asset server on 127.0.0.1 for the updater tests:
//!
//!   GET /repos/Henner4746/code-autofill/releases/latest   the release JSON (or a configured error answer)
//!   GET /assets/<name>                                    the bytes of an asset
//!
//! The release lists every asset with a `browser_download_url` on this server. Every request is recorded with its
//! path and User-Agent. Manifests are signed with a test key (ring's Ed25519), never with the release key.
#![allow(dead_code)]

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

use base64::Engine;
use ring::signature::{Ed25519KeyPair, KeyPair};
use serde_json::{Value, json};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

pub const LATEST: &str = "/repos/Henner4746/code-autofill/releases/latest";

/// A test signing key from a fixed seed.
pub struct TestKey(Ed25519KeyPair);

impl TestKey {
    pub fn new(seed: u8) -> TestKey {
        TestKey(Ed25519KeyPair::from_seed_unchecked(&[seed; 32]).unwrap())
    }

    pub fn public(&self) -> [u8; 32] {
        self.0.public_key().as_ref().try_into().unwrap()
    }

    /// Standard Base64 of the signature, as `update.json.sig` holds it.
    pub fn sign(&self, bytes: &[u8]) -> String {
        base64::engine::general_purpose::STANDARD.encode(self.0.sign(bytes).as_ref())
    }
}

/// `update.json` for a companion file.
pub fn manifest(version: &str, name: &str, size: u64, sha256: &str) -> Vec<u8> {
    serde_json::to_vec_pretty(&json!({
        "schema": 1,
        "version": version,
        "released": "2026-12-04T12:00:00Z",
        "files": {
            "companion-windows-x64": { "name": name, "size": size, "sha256": sha256 }
        }
    }))
    .unwrap()
}

#[derive(Clone, Debug)]
pub struct Seen {
    pub path: String,
    pub user_agent: String,
}

#[derive(Default)]
pub struct State {
    pub assets: BTreeMap<String, Vec<u8>>,
    pub prerelease: bool,
    pub draft: bool,
    /// Instead of the release: status and extra headers.
    pub api_error: Option<(u16, Vec<(String, String)>)>,
    pub seen: Vec<Seen>,
}

#[derive(Clone)]
pub struct FakeGitHub {
    pub state: Arc<Mutex<State>>,
    pub port: u16,
}

impl FakeGitHub {
    pub async fn start() -> FakeGitHub {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let g = FakeGitHub {
            state: Arc::new(Mutex::new(State::default())),
            port,
        };
        let s = g.clone();
        tokio::spawn(async move {
            loop {
                let Ok((sock, _)) = listener.accept().await else {
                    continue;
                };
                let s = s.clone();
                tokio::spawn(async move { s.connection(sock).await });
            }
        });
        g
    }

    pub fn api_url(&self) -> String {
        format!("http://127.0.0.1:{}{LATEST}", self.port)
    }

    /// A release of `version` whose program is `exe`, signed with `key`.
    pub fn publish(&self, key: &TestKey, version: &str, exe: &[u8]) {
        let m = manifest(
            version,
            "codehop-companion.exe",
            exe.len() as u64,
            &codehop_core::update::sha256_hex(exe),
        );
        self.publish_raw(key.sign(&m).into_bytes(), m, exe.to_vec());
    }

    /// A release with the given manifest, signature and program bytes.
    pub fn publish_raw(&self, sig: Vec<u8>, manifest: Vec<u8>, exe: Vec<u8>) {
        let mut s = self.state.lock().unwrap();
        s.assets.clear();
        s.assets.insert("update.json".into(), manifest);
        s.assets.insert("update.json.sig".into(), sig);
        s.assets.insert("codehop-companion.exe".into(), exe);
    }

    pub fn seen(&self) -> Vec<Seen> {
        self.state.lock().unwrap().seen.clone()
    }

    pub fn downloads_of(&self, name: &str) -> usize {
        let path = format!("/assets/{name}");
        self.seen().iter().filter(|s| s.path == path).count()
    }

    fn release_json(&self, s: &State) -> Value {
        let assets: Vec<Value> = s
            .assets
            .iter()
            .map(|(name, bytes)| {
                json!({
                    "name": name,
                    "size": bytes.len(),
                    "browser_download_url": format!("http://127.0.0.1:{}/assets/{name}", self.port),
                })
            })
            .collect();
        json!({
            "tag_name": "v2.0.1",
            "draft": s.draft,
            "prerelease": s.prerelease,
            "assets": assets,
        })
    }

    async fn connection(&self, mut sock: TcpStream) {
        let mut buf = Vec::new();
        let mut chunk = [0u8; 4096];
        while !buf.windows(4).any(|w| w == b"\r\n\r\n") {
            match sock.read(&mut chunk).await {
                Ok(0) | Err(_) => return,
                Ok(n) => buf.extend_from_slice(&chunk[..n]),
            }
        }
        let text = String::from_utf8_lossy(&buf).into_owned();
        let mut lines = text.lines();
        let target = lines
            .next()
            .and_then(|l| l.split(' ').nth(1))
            .unwrap_or("")
            .to_string();
        let user_agent = lines
            .find_map(|l| {
                l.split_once(':')
                    .filter(|(k, _)| k.eq_ignore_ascii_case("user-agent"))
                    .map(|(_, v)| v.trim().to_string())
            })
            .unwrap_or_default();
        let (status, headers, body) = {
            let mut s = self.state.lock().unwrap();
            s.seen.push(Seen {
                path: target.clone(),
                user_agent,
            });
            if target == LATEST {
                match &s.api_error {
                    Some((status, headers)) => (
                        *status,
                        headers.clone(),
                        b"{\"message\":\"API rate limit exceeded\"}".to_vec(),
                    ),
                    None => (
                        200,
                        Vec::new(),
                        self.release_json(&s).to_string().into_bytes(),
                    ),
                }
            } else if let Some(name) = target.strip_prefix("/assets/") {
                match s.assets.get(name) {
                    Some(b) => (200, Vec::new(), b.clone()),
                    None => (404, Vec::new(), b"Not Found".to_vec()),
                }
            } else {
                (404, Vec::new(), b"Not Found".to_vec())
            }
        };
        let mut head = format!(
            "HTTP/1.1 {status} X\r\nContent-Length: {}\r\nConnection: close\r\n",
            body.len()
        );
        for (k, v) in headers {
            head.push_str(&format!("{k}: {v}\r\n"));
        }
        head.push_str("\r\n");
        let _ = sock.write_all(head.as_bytes()).await;
        let _ = sock.write_all(&body).await;
        let _ = sock.shutdown().await;
    }
}
