use std::fmt;
use std::io::Read;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Sender;
use std::time::Duration;

use egui::Context;
use serde_json::{Value, json};
use tungstenite::Message;
use url::Url;

use crate::config::AppConfig;
use crate::events::{ApiTag, AppEvent, WsStatus};

#[derive(Debug, Clone)]
pub struct ApiError {
    pub message: String,
    pub status: u16,
}

impl ApiError {
    pub fn network() -> Self {
        Self {
            message: "Could not reach the server.".to_string(),
            status: 0,
        }
    }

    pub fn is_unauthorized(&self) -> bool {
        self.status == 401
    }
}

impl fmt::Display for ApiError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

pub fn normalize_server_url(input: &str) -> String {
    let trimmed = input.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    let with_scheme = if trimmed.starts_with("http://") || trimmed.starts_with("https://") {
        trimmed.to_string()
    } else {
        format!("http://{trimmed}")
    };
    with_scheme.trim_end_matches('/').to_string()
}

pub fn default_server_url() -> String {
    std::env::var("DISCORD_MUSIC_SERVER").unwrap_or_default()
}

fn parse_error_response(response: ureq::Response) -> ApiError {
    let status = response.status();
    let message = response
        .into_json::<Value>()
        .ok()
        .and_then(|value| {
            value
                .get("error")
                .and_then(Value::as_str)
                .map(str::to_string)
        })
        .unwrap_or_else(|| format!("Request failed ({status})."));
    ApiError { message, status }
}

fn agent_with_timeout(timeout: Duration) -> ureq::Agent {
    ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_secs(5).min(timeout))
        .timeout(timeout)
        .user_agent("DiscordMusicRemoteNative/0.1")
        .build()
}

/// Try master-password login, then fall back to treating the input as a token.
pub fn login(server_url: &str, secret: &str) -> Result<String, String> {
    let base = normalize_server_url(server_url);
    if base.is_empty() {
        return Err("Enter the server address, e.g. http://192.168.1.126:8765.".to_string());
    }
    let agent = agent_with_timeout(Duration::from_secs(10));
    let login_status;
    match agent
        .post(&format!("{base}/api/login"))
        .send_json(json!({ "password": secret }))
    {
        Ok(response) => {
            let data = response.into_json::<Value>().ok();
            if let Some(token) = data
                .as_ref()
                .and_then(|value| value.get("token"))
                .and_then(Value::as_str)
                .filter(|token| !token.is_empty())
            {
                return Ok(token.to_string());
            }
            login_status = Some(500);
        }
        Err(ureq::Error::Status(code, _)) => {
            if code == 429 {
                return Err("Too many attempts. Try again later.".to_string());
            }
            login_status = Some(code);
        }
        Err(ureq::Error::Transport(_)) => {
            return Err(
                "Could not reach the server. Check the address and that the bot is running."
                    .to_string(),
            );
        }
    }

    match agent
        .get(&format!("{base}/api/me"))
        .set("Authorization", &format!("Bearer {secret}"))
        .call()
    {
        Ok(_) => Ok(secret.to_string()),
        Err(ureq::Error::Status(code, response)) => {
            if code == 401 {
                if login_status == Some(404) {
                    Err("That access token was not accepted.".to_string())
                } else {
                    Err("Incorrect password or access token.".to_string())
                }
            } else {
                Err(parse_error_response(response).message)
            }
        }
        Err(ureq::Error::Transport(_)) => Err(
            "Could not reach the server. Check the address and that the bot is running."
                .to_string(),
        ),
    }
}

#[derive(Clone)]
pub struct ApiClient {
    pub base_url: String,
    pub token: String,
    pub session_id: String,
    agent: ureq::Agent,
}

impl ApiClient {
    pub fn new(config: &AppConfig) -> Self {
        Self {
            base_url: normalize_server_url(&config.server_url),
            token: config.token.clone(),
            session_id: config.session_id.clone(),
            agent: ureq::AgentBuilder::new()
                .timeout_connect(Duration::from_secs(5))
                .timeout(Duration::from_secs(30))
                .user_agent("DiscordMusicRemoteNative/0.1")
                .build(),
        }
    }

    pub fn request(
        &self,
        method: &str,
        path: &str,
        body: Option<Value>,
        timeout: Option<Duration>,
    ) -> Result<Value, ApiError> {
        let url = format!("{}{}", self.base_url, path);
        let mut request = match method {
            "GET" => self.agent.get(&url),
            "POST" => self.agent.post(&url),
            "DELETE" => self.agent.delete(&url),
            _ => self.agent.get(&url),
        };
        request = request
            .set("Authorization", &format!("Bearer {}", self.token))
            .set("X-Client-Session", &self.session_id);
        if let Some(timeout) = timeout {
            request = request.timeout(timeout);
        }
        let result = if method == "POST" {
            match body {
                Some(value) => request.send_json(value),
                None => request
                    .set("Content-Type", "application/json")
                    .send_string("{}"),
            }
        } else {
            request.call()
        };
        match result {
            Ok(response) => Ok(response.into_json::<Value>().unwrap_or(Value::Null)),
            Err(ureq::Error::Status(_, response)) => Err(parse_error_response(response)),
            Err(ureq::Error::Transport(_)) => Err(ApiError::network()),
        }
    }

    pub fn get(&self, path: &str) -> Result<Value, ApiError> {
        self.request("GET", path, None, None)
    }

    pub fn post(&self, path: &str, body: Option<Value>) -> Result<Value, ApiError> {
        self.request("POST", path, body, None)
    }

    pub fn me(&self) -> Result<Value, ApiError> {
        self.request("GET", "/api/me", None, Some(Duration::from_secs(4)))
    }

    pub fn ws_url(&self, lyrics_enabled: bool) -> Result<String, String> {
        let mut url =
            Url::parse(&format!("{}/api/ws", self.base_url)).map_err(|err| err.to_string())?;
        let scheme = if url.scheme() == "https" { "wss" } else { "ws" };
        url.set_scheme(scheme)
            .map_err(|_| "invalid websocket scheme".to_string())?;
        url.query_pairs_mut()
            .append_pair("token", &self.token)
            .append_pair("client", &self.session_id)
            .append_pair("lyrics", if lyrics_enabled { "1" } else { "0" });
        Ok(url.to_string())
    }
}

pub fn spawn_login(tx: Sender<AppEvent>, ctx: Context, server_url: String, secret: String) {
    std::thread::spawn(move || {
        let result = login(&server_url, &secret);
        let _ = tx.send(AppEvent::LoginDone { server_url, result });
        ctx.request_repaint();
    });
}

pub fn spawn_import_queue(
    tx: Sender<AppEvent>,
    ctx: Context,
    client: ApiClient,
    ids: String,
    mode: String,
    title: String,
    timeout: Option<Duration>,
) {
    std::thread::spawn(move || {
        let import = client.request(
            "POST",
            "/api/queue/import",
            Some(json!({ "ids": ids, "mode": mode, "title": title })),
            timeout,
        );
        let result = match import {
            Err(err) if err.status == 404 || err.status == 405 => {
                // Older server builds do not expose /api/queue/import.
                // Fall back to the legacy clear + /api/play ID-chain flow.
                let mut clear_error = None;
                if mode == "replace" {
                    if let Err(err) = client.request(
                        "POST",
                        "/api/queue/clear",
                        Some(json!({})),
                        None,
                    ) {
                        if !err
                            .message
                            .to_ascii_lowercase()
                            .contains("already empty")
                        {
                            clear_error = Some(err);
                        }
                    }
                }
                if let Some(err) = clear_error {
                    Err(err)
                } else {
                    client.request(
                        "POST",
                        "/api/play",
                        Some(json!({ "query": ids })),
                        timeout,
                    )
                }
            }
            other => other,
        };
        let _ = tx.send(AppEvent::ApiDone {
            tag: ApiTag::ImportQueue { mode, title },
            result,
        });
        ctx.request_repaint();
    });
}

pub fn spawn_api(
    tx: Sender<AppEvent>,
    ctx: Context,
    client: ApiClient,
    method: &'static str,
    path: String,
    body: Option<Value>,
    tag: ApiTag,
    timeout: Option<Duration>,
) {
    std::thread::spawn(move || {
        let result = client.request(method, &path, body, timeout);
        let _ = tx.send(AppEvent::ApiDone { tag, result });
        ctx.request_repaint();
    });
}

fn sleep_with_stop(stop: &AtomicBool, duration: Duration) {
    let chunks = duration.as_millis().div_ceil(50) as u64;
    for _ in 0..chunks {
        if stop.load(Ordering::Relaxed) {
            break;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
}

pub fn spawn_ws(
    tx: Sender<AppEvent>,
    ctx: Context,
    client: ApiClient,
    lyrics_enabled: bool,
    generation: u64,
    stop: Arc<AtomicBool>,
) {
    std::thread::spawn(move || {
        let mut attempts: u32 = 0;
        while !stop.load(Ordering::Relaxed) {
            let status = if attempts == 0 {
                WsStatus::Connecting
            } else {
                WsStatus::Reconnecting
            };
            let _ = tx.send(AppEvent::WsStatus { generation, status });
            ctx.request_repaint();

            let url = match client.ws_url(lyrics_enabled) {
                Ok(url) => url,
                Err(_) => {
                    let _ = tx.send(AppEvent::WsStatus {
                        generation,
                        status: WsStatus::Offline,
                    });
                    ctx.request_repaint();
                    return;
                }
            };

            match tungstenite::connect(url.as_str()) {
                Ok((mut socket, _)) => {
                    attempts = 0;
                    let _ = tx.send(AppEvent::WsStatus {
                        generation,
                        status: WsStatus::Online,
                    });
                    ctx.request_repaint();
                    loop {
                        if stop.load(Ordering::Relaxed) {
                            let _ = socket.close(None);
                            return;
                        }
                        match socket.read() {
                            Ok(Message::Text(text)) => {
                                if let Ok(value) = serde_json::from_str::<Value>(text.as_str()) {
                                    let _ = tx.send(AppEvent::WsMessage { generation, value });
                                    ctx.request_repaint();
                                }
                            }
                            Ok(Message::Ping(payload)) => {
                                let _ = socket.send(Message::Pong(payload));
                            }
                            Ok(Message::Close(_)) => break,
                            Ok(_) => {}
                            Err(_) => break,
                        }
                    }
                    if stop.load(Ordering::Relaxed) {
                        return;
                    }
                    let _ = tx.send(AppEvent::WsStatus {
                        generation,
                        status: WsStatus::Offline,
                    });
                    ctx.request_repaint();
                    if let Err(err) = client.me() {
                        if err.is_unauthorized() {
                            let _ = tx.send(AppEvent::AuthExpired { generation });
                            ctx.request_repaint();
                            return;
                        }
                    }
                }
                Err(_) => {
                    if stop.load(Ordering::Relaxed) {
                        return;
                    }
                    if let Err(err) = client.me() {
                        if err.is_unauthorized() {
                            let _ = tx.send(AppEvent::AuthExpired { generation });
                            ctx.request_repaint();
                            return;
                        }
                    }
                }
            }

            attempts += 1;
            let exp = (attempts.saturating_sub(1)).min(4);
            let delay_ms = 600u64.saturating_mul(1u64 << exp).min(6000);
            let _ = tx.send(AppEvent::WsStatus {
                generation,
                status: WsStatus::Reconnecting,
            });
            ctx.request_repaint();
            sleep_with_stop(&stop, Duration::from_millis(delay_ms));
        }
    });
}

pub fn spawn_cover_fetch(tx: Sender<AppEvent>, ctx: Context, url: String) {
    std::thread::spawn(move || {
        let agent = agent_with_timeout(Duration::from_secs(20));
        let result = match agent.get(&url).set("User-Agent", "Mozilla/5.0").call() {
            Ok(response) => {
                let mut bytes = Vec::new();
                let mut reader = response.into_reader().take(8 * 1024 * 1024);
                reader
                    .read_to_end(&mut bytes)
                    .map(|_| bytes)
                    .map_err(|err| err.to_string())
            }
            Err(_) => Err("cover unavailable".to_string()),
        };
        let _ = tx.send(AppEvent::CoverDone { url, result });
        ctx.request_repaint();
    });
}
