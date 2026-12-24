//! 通过 B 站直播开放平台只读接收弹幕、礼物、SC 和舰长。
//!
//! 流程：用签名请求开启项目 → 拿到长连接地址 → 鉴权 → 收消息，两边各自定时心跳。
//! 断线自动重连；密钥、身份码等需要使用者修改的错误直接停下并说明。

use crate::clock::now_ms;
use crate::transcript::{InteractionKind, Reaction};
use hmac::{Hmac, KeyInit, Mac};
use md5::{Digest, Md5};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::Sha256;
use std::hash::{BuildHasher, RandomState};
use std::io::{self, Read};
use std::net::{TcpStream, ToSocketAddrs};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, channel};
use std::thread;
use std::time::{Duration, Instant};
use tungstenite::client::IntoClientRequest;
use tungstenite::stream::MaybeTlsStream;
use tungstenite::{Message, WebSocket};

const BASE_URL: &str = "https://live-open.biliapi.com";
const POLL: Duration = Duration::from_millis(250);
const TIMEOUT: Duration = Duration::from_secs(6);
const PROJECT_HEARTBEAT: Duration = Duration::from_secs(20);
const SOCKET_HEARTBEAT: Duration = Duration::from_secs(30);
/// 这么久没有任何数据就当作断线；服务端会回应每次心跳。
const SILENT_LIMIT: Duration = Duration::from_secs(75);
/// 用同一个项目重连几次后，重新开启项目。
const TRIES_PER_PROJECT: usize = 3;
const MAX_BODY: usize = 8 * 1024 * 1024;

/// 使用者自己申请的开发者密钥，以及主播的身份码。
#[derive(Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", default)]
pub struct Credentials {
    pub access_key_id: String,
    pub access_key_secret: String,
    pub app_id: String,
    pub auth_code: String,
}

impl Credentials {
    pub fn is_ready(&self) -> bool {
        [
            &self.access_key_id,
            &self.access_key_secret,
            &self.app_id,
            &self.auth_code,
        ]
        .iter()
        .all(|value| !value.trim().is_empty())
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BilibiliEvent {
    /// 已进入直播间，附主播昵称。
    Connected(String),
    /// 断线，正在自动重连，附原因。
    Reconnecting(String),
    Reaction(Reaction),
    /// 不再重试；`None` 表示主动断开。
    Closed(Option<String>),
}

/// 一条后台连接。丢弃时断开，并关闭已开启的项目。
pub struct BilibiliConnection {
    stop: Arc<AtomicBool>,
    done: Receiver<()>,
}

impl BilibiliConnection {
    pub fn open(
        credentials: Credentials,
        on_event: impl Fn(BilibiliEvent) + Send + 'static,
    ) -> Self {
        Self::open_at(BASE_URL.into(), credentials, on_event)
    }

    fn open_at(
        base: String,
        credentials: Credentials,
        on_event: impl Fn(BilibiliEvent) + Send + 'static,
    ) -> Self {
        let stop = Arc::new(AtomicBool::new(false));
        let stopped = Arc::clone(&stop);
        let (finished, done) = channel();
        thread::spawn(move || {
            let result = run(&base, &credentials, &stopped, &on_event);
            on_event(BilibiliEvent::Closed(result.err()));
            let _ = finished.send(());
        });
        Self { stop, done }
    }

    /// 断开并等项目关闭；应用退出前使用，最多等几秒。
    pub fn close(self) {
        self.stop.store(true, Ordering::Relaxed);
        let _ = self.done.recv_timeout(TIMEOUT);
    }
}

impl Drop for BilibiliConnection {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

/// 出错之后怎么办。
#[derive(Debug, PartialEq, Eq)]
enum Failure {
    /// 需要使用者修改设置。
    Fatal(String),
    /// 网络问题，项目仍然有效。
    Reconnect(String),
    /// 项目已失效，要重新开启。
    Restart(String),
}

fn run(
    base: &str,
    credentials: &Credentials,
    stop: &AtomicBool,
    on_event: &impl Fn(BilibiliEvent),
) -> Result<(), String> {
    let api = Api::new(base, credentials)?;
    let mut project: Option<Project> = None;
    let mut failures = 0usize;
    let result = loop {
        if stop.load(Ordering::Relaxed) {
            break Ok(());
        }
        let current = match &project {
            Some(current) => Ok(current),
            None => api.start().map(|started| &*project.insert(started)),
        };
        let connected_at = Instant::now();
        let outcome = current.and_then(|project| {
            let mut announce = || on_event(BilibiliEvent::Connected(project.anchor.clone()));
            receive(&api, project, failures, stop, &mut announce, on_event)
        });
        // 稳定连接过一段时间，之前的失败不再累计。
        if connected_at.elapsed() > Duration::from_secs(60) {
            failures = 0;
        }
        let reason = match outcome {
            Ok(()) => break Ok(()),
            Err(Failure::Fatal(reason)) => break Err(reason),
            Err(Failure::Reconnect(reason)) => {
                failures += 1;
                if failures.is_multiple_of(TRIES_PER_PROJECT)
                    && let Some(project) = project.take()
                {
                    api.end(&project.id);
                }
                reason
            }
            Err(Failure::Restart(reason)) => {
                failures += 1;
                if let Some(project) = project.take() {
                    api.end(&project.id);
                }
                reason
            }
        };
        on_event(BilibiliEvent::Reconnecting(reason));
        wait(retry_after(failures), stop);
    };
    if let Some(project) = project {
        api.end(&project.id);
    }
    result
}

fn retry_after(failures: usize) -> Duration {
    const SECONDS: [u64; 5] = [1, 2, 5, 10, 30];
    Duration::from_secs(SECONDS[failures.saturating_sub(1).min(SECONDS.len() - 1)])
}

fn wait(duration: Duration, stop: &AtomicBool) {
    let until = Instant::now() + duration;
    while Instant::now() < until && !stop.load(Ordering::Relaxed) {
        thread::sleep(POLL.min(duration));
    }
}

// ---- 项目接口 ----

#[derive(Debug)]
struct Project {
    id: String,
    anchor: String,
    auth_body: String,
    links: Vec<String>,
}

struct Api {
    base: String,
    key: String,
    secret: String,
    code: String,
    app_id: u64,
    http: reqwest::blocking::Client,
}

impl Api {
    fn new(base: &str, credentials: &Credentials) -> Result<Self, String> {
        Ok(Self {
            base: base.into(),
            key: credentials.access_key_id.trim().into(),
            secret: credentials.access_key_secret.trim().into(),
            code: credentials.auth_code.trim().into(),
            app_id: credentials
                .app_id
                .trim()
                .parse()
                .map_err(|_| "项目 ID 应当是一串数字")?,
            http: reqwest::blocking::Client::builder()
                .timeout(TIMEOUT)
                .build()
                .map_err(|error| format!("创建 HTTP 客户端失败：{error}"))?,
        })
    }

    fn start(&self) -> Result<Project, Failure> {
        let body = json!({"code": self.code, "app_id": self.app_id});
        let response = self
            .post("/v2/app/start", &body)
            .map_err(Failure::Reconnect)?;
        let code = response["code"].as_i64().unwrap_or(-1);
        if code != 0 {
            let reason = explain(code, response["message"].as_str().unwrap_or_default());
            // 服务端暂时异常、冷却中、上一次的项目还没结束、连接数超限：等一会儿再试。
            return Err(if matches!(code, 5000..=5002 | 7001 | 7002 | 7010) {
                Failure::Restart(reason)
            } else {
                Failure::Fatal(reason)
            });
        }
        let data = &response["data"];
        let text = |value: &Value| value.as_str().unwrap_or_default().to_string();
        let project = Project {
            id: text(&data["game_info"]["game_id"]),
            anchor: text(&data["anchor_info"]["uname"]),
            auth_body: text(&data["websocket_info"]["auth_body"]),
            links: data["websocket_info"]["wss_link"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|link| link.as_str().map(String::from))
                .collect(),
        };
        if project.auth_body.is_empty() || project.links.is_empty() {
            self.end(&project.id);
            return Err(Failure::Fatal("开放平台没有返回弹幕服务器地址".into()));
        }
        Ok(project)
    }

    fn heartbeat(&self, id: &str) -> Result<(), Failure> {
        // 未上架的项目可能没有场次 id，此时不需要心跳。
        if id.is_empty() {
            return Ok(());
        }
        let response = self
            .post("/v2/app/heartbeat", &json!({"game_id": id}))
            .map_err(Failure::Reconnect)?;
        match response["code"].as_i64() {
            Some(0) => Ok(()),
            Some(code) => Err(Failure::Restart(explain(
                code,
                response["message"].as_str().unwrap_or_default(),
            ))),
            None => Err(Failure::Reconnect("开放平台返回了无法识别的内容".into())),
        }
    }

    /// 关闭失败不影响使用者，服务端会在心跳停止后自行回收。
    fn end(&self, id: &str) {
        if !id.is_empty() {
            let _ = self.post(
                "/v2/app/end",
                &json!({"app_id": self.app_id, "game_id": id}),
            );
        }
    }

    fn post(&self, path: &str, body: &Value) -> Result<Value, String> {
        let body = body.to_string();
        let mut request = self
            .http
            .post(format!("{}{path}", self.base))
            .header("Accept", "application/json")
            .header("Content-Type", "application/json");
        for (name, value) in
            signed_headers(&self.key, &self.secret, &body, now_ms() / 1_000, &nonce())
        {
            request = request.header(name, value);
        }
        let response = request
            .body(body)
            .send()
            .map_err(|error| format!("无法连接开放平台：{}", error.without_url()))?;
        let status = response.status();
        if !status.is_success() {
            return Err(format!("开放平台返回 HTTP {}", status.as_u16()));
        }
        response
            .json()
            .map_err(|_| "开放平台返回了无法识别的内容".to_string())
    }
}

fn explain(code: i64, message: &str) -> String {
    match code {
        4001 => "Access Key ID 无效，请核对（4001）".into(),
        4002 => "签名不对，请核对 Access Key Secret（4002）".into(),
        4003 => "电脑时间不准，请校准后重试（4003）".into(),
        5004 | 5005 => format!("开放平台限制了这个直播间（{code}）"),
        7001 => "上一次连接正在收尾，稍后自动重试（7001）".into(),
        7002 => "这个项目已经连着直播间，可能在别处打开了，稍后自动重试（7002）".into(),
        7007 => "身份码错误，请重新获取后填写（7007）".into(),
        7010 => "同一个项目在这个直播间打开得太多，稍后自动重试（7010）".into(),
        8002 => "项目 ID 不对，或密钥没有这个项目的权限（8002）".into(),
        _ => format!("开放平台：{message}（{code}）"),
    }
}

/// 开放平台要求的请求头：六个 `x-bili-` 字段按名称排序后签名。
fn signed_headers(
    key: &str,
    secret: &str,
    body: &str,
    timestamp: u64,
    nonce: &str,
) -> Vec<(&'static str, String)> {
    let mut headers = vec![
        ("x-bili-accesskeyid", key.to_string()),
        ("x-bili-content-md5", hex(&Md5::digest(body))),
        ("x-bili-signature-method", "HMAC-SHA256".to_string()),
        ("x-bili-signature-nonce", nonce.to_string()),
        ("x-bili-signature-version", "1.0".to_string()),
        ("x-bili-timestamp", timestamp.to_string()),
    ];
    let signing = headers
        .iter()
        .map(|(name, value)| format!("{name}:{value}"))
        .collect::<Vec<_>>()
        .join("\n");
    // HMAC 接受任意长度的密钥，这里不会失败。
    let mut mac = Hmac::<Sha256>::new_from_slice(secret.as_bytes()).expect("HMAC 密钥");
    mac.update(signing.as_bytes());
    headers.push(("Authorization", hex(&mac.finalize().into_bytes())));
    headers
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// 每次请求不同即可，不承担保密作用。
fn nonce() -> String {
    let random = || RandomState::new().hash_one(now_ms());
    format!("{:016x}{:016x}", random(), random())
}

// ---- 长连接 ----

type Socket = WebSocket<MaybeTlsStream<TcpStream>>;

const OP_HEARTBEAT: u32 = 2;
const OP_MESSAGE: u32 = 5;
const OP_AUTH: u32 = 7;
const OP_AUTH_REPLY: u32 = 8;

fn receive(
    api: &Api,
    project: &Project,
    attempt: usize,
    stop: &AtomicBool,
    announce: &mut impl FnMut(),
    on_event: &impl Fn(BilibiliEvent),
) -> Result<(), Failure> {
    let link = &project.links[attempt % project.links.len()];
    let mut socket = connect(link).map_err(Failure::Reconnect)?;
    send(&mut socket, OP_AUTH, project.auth_body.as_bytes())?;
    let mut last_data = Instant::now();
    let mut last_beat = Instant::now();
    let mut last_project_beat = Instant::now();
    while !stop.load(Ordering::Relaxed) {
        match socket.read() {
            Ok(Message::Binary(raw)) => {
                last_data = Instant::now();
                for (operation, body) in unpack(&raw).map_err(Failure::Reconnect)? {
                    match operation {
                        OP_AUTH_REPLY => {
                            if body["code"].as_i64() != Some(0) {
                                return Err(Failure::Restart("弹幕服务器鉴权失败".into()));
                            }
                            send(&mut socket, OP_HEARTBEAT, b"")?;
                            last_beat = Instant::now();
                            announce();
                        }
                        OP_MESSAGE => match understand(&body) {
                            Incoming::Reaction(reaction) => {
                                on_event(BilibiliEvent::Reaction(reaction));
                            }
                            Incoming::Ended(id) if id == project.id => {
                                return Err(Failure::Restart("开放平台结束了本次连接".into()));
                            }
                            Incoming::Ended(_) | Incoming::Other => {}
                        },
                        _ => {}
                    }
                }
            }
            Ok(Message::Close(_)) => {
                return Err(Failure::Reconnect("弹幕服务器关闭了连接".into()));
            }
            Ok(_) => {}
            Err(tungstenite::Error::Io(error))
                if matches!(
                    error.kind(),
                    io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut
                ) => {}
            Err(error) => return Err(Failure::Reconnect(format!("弹幕连接中断：{error}"))),
        }
        if last_data.elapsed() > SILENT_LIMIT {
            return Err(Failure::Reconnect("弹幕服务器没有响应".into()));
        }
        if last_beat.elapsed() >= SOCKET_HEARTBEAT {
            send(&mut socket, OP_HEARTBEAT, b"")?;
            last_beat = Instant::now();
        }
        if last_project_beat.elapsed() >= PROJECT_HEARTBEAT {
            last_project_beat = Instant::now();
            // 偶尔一次网络失败不影响正在收弹幕的连接，下次再试。
            if let Err(Failure::Restart(reason)) = api.heartbeat(&project.id) {
                return Err(Failure::Restart(reason));
            }
        }
    }
    let _ = socket.close(None);
    let _ = socket.flush();
    Ok(())
}

fn connect(link: &str) -> Result<Socket, String> {
    let request = link
        .into_client_request()
        .map_err(|error| format!("弹幕服务器地址无效：{error}"))?;
    let uri = request.uri();
    let host = uri.host().ok_or("弹幕服务器地址缺少主机名")?;
    let port = uri.port_u16().unwrap_or(if uri.scheme_str() == Some("ws") {
        80
    } else {
        443
    });
    let addresses = (host, port)
        .to_socket_addrs()
        .map_err(|error| format!("弹幕服务器地址无法解析：{error}"))?;
    let mut last = "没有可用地址".to_string();
    for address in addresses {
        let stream = match TcpStream::connect_timeout(&address, TIMEOUT) {
            Ok(stream) => stream,
            Err(error) => {
                last = error.to_string();
                continue;
            }
        };
        // 握手用较长超时，之后用短超时轮询停止标记。
        stream
            .set_read_timeout(Some(TIMEOUT))
            .and_then(|()| stream.set_write_timeout(Some(TIMEOUT)))
            .map_err(|error| error.to_string())?;
        let (mut socket, _) = tungstenite::client_tls(request, stream)
            .map_err(|error| format!("弹幕服务器握手失败：{error}"))?;
        // 设在真正读取的句柄上：Windows 上复制出来的句柄各自记超时。
        let stream = match socket.get_mut() {
            MaybeTlsStream::Plain(stream) => stream,
            MaybeTlsStream::Rustls(stream) => &mut stream.sock,
            _ => return Err("不支持的加密方式".into()),
        };
        stream
            .set_read_timeout(Some(POLL))
            .map_err(|error| error.to_string())?;
        return Ok(socket);
    }
    Err(format!("无法连接弹幕服务器：{last}"))
}

fn send(socket: &mut Socket, operation: u32, body: &[u8]) -> Result<(), Failure> {
    socket
        .send(Message::binary(pack(operation, body)))
        .map_err(|error| Failure::Reconnect(format!("弹幕连接中断：{error}")))
}

const HEADER: usize = 16;

/// 包头：总长 u32、头长 u16、版本 u16、操作 u32、序号 u32，大端。
fn pack(operation: u32, body: &[u8]) -> Vec<u8> {
    let mut packet = Vec::with_capacity(HEADER + body.len());
    packet.extend(((HEADER + body.len()) as u32).to_be_bytes());
    packet.extend((HEADER as u16).to_be_bytes());
    packet.extend(1u16.to_be_bytes());
    packet.extend(operation.to_be_bytes());
    packet.extend(1u32.to_be_bytes());
    packet.extend(body);
    packet
}

/// 拆出一帧里的所有消息。一帧可以连着放多个包，压缩包里又套着多个包。
fn unpack(raw: &[u8]) -> Result<Vec<(u32, Value)>, String> {
    let mut messages = Vec::new();
    unpack_into(raw, true, &mut messages)?;
    Ok(messages)
}

fn unpack_into(
    mut raw: &[u8],
    compressed_allowed: bool,
    messages: &mut Vec<(u32, Value)>,
) -> Result<(), String> {
    let broken = || "弹幕服务器返回了无法识别的数据".to_string();
    while !raw.is_empty() {
        let long = |at: usize| {
            raw.get(at..at + 4)
                .and_then(|bytes| bytes.try_into().ok())
                .map(u32::from_be_bytes)
        };
        let short = |at: usize| {
            raw.get(at..at + 2)
                .and_then(|bytes| bytes.try_into().ok())
                .map(u16::from_be_bytes)
        };
        let (Some(size), Some(header), Some(version), Some(operation)) =
            (long(0), short(4), short(6), long(8))
        else {
            return Err(broken());
        };
        let (size, header) = (size as usize, header as usize);
        if header < HEADER || size < header || size > raw.len() {
            return Err(broken());
        }
        let body = &raw[header..size];
        raw = &raw[size..];
        match (operation, version) {
            (OP_MESSAGE, 2 | 3) if compressed_allowed => {
                let mut plain = Vec::new();
                let limit = MAX_BODY as u64;
                if version == 2 {
                    flate2::read::ZlibDecoder::new(body)
                        .take(limit)
                        .read_to_end(&mut plain)
                } else {
                    brotli_decompressor::Decompressor::new(body, 4096)
                        .take(limit)
                        .read_to_end(&mut plain)
                }
                .map_err(|_| broken())?;
                unpack_into(&plain, false, messages)?;
            }
            (OP_MESSAGE | OP_AUTH_REPLY, 0 | 1) => {
                // 单条消息不是 JSON 时跳过，不中断整条连接。
                if let Ok(value) = serde_json::from_slice(body) {
                    messages.push((operation, value));
                }
            }
            _ => {}
        }
    }
    Ok(())
}

#[derive(Debug, PartialEq, Eq)]
enum Incoming {
    Reaction(Reaction),
    Ended(String),
    Other,
}

fn understand(message: &Value) -> Incoming {
    let data = &message["data"];
    let text = |value: &Value| value.as_str().unwrap_or_default().trim().to_string();
    let count = |value: &Value| value.as_u64().unwrap_or(1).max(1);
    let reaction = match message["cmd"].as_str().unwrap_or_default() {
        "LIVE_OPEN_PLATFORM_DM" => Reaction {
            name: text(&data["uname"]),
            kind: InteractionKind::Danmaku,
            text: text(&data["msg"]),
            amount: None,
        },
        "LIVE_OPEN_PLATFORM_SEND_GIFT" => {
            // 单价的单位是千分之一元；打折后的实付价在 r_price。
            let number = count(&data["gift_num"]);
            let price = data["r_price"]
                .as_u64()
                .filter(|price| *price > 0)
                .or_else(|| data["price"].as_u64())
                .unwrap_or_default();
            let total = price as f64 * number as f64 / 1_000.0;
            let paid = data["paid"].as_bool().unwrap_or(false) && total > 0.0;
            Reaction {
                name: text(&data["uname"]),
                kind: InteractionKind::Gift,
                text: format!("{} x{number}", text(&data["gift_name"])),
                amount: paid.then(|| yuan(total)),
            }
        }
        "LIVE_OPEN_PLATFORM_SUPER_CHAT" => Reaction {
            name: text(&data["uname"]),
            kind: InteractionKind::SuperChat,
            text: text(&data["message"]),
            amount: data["rmb"].as_f64().map(yuan),
        },
        "LIVE_OPEN_PLATFORM_GUARD" => {
            let level = match data["guard_level"].as_u64() {
                Some(1) => "总督",
                Some(2) => "提督",
                _ => "舰长",
            };
            // 单位通常是“月”；是别的内容时直接用它，不看数量。
            let length = match text(&data["guard_unit"]).as_str() {
                "" => String::new(),
                "月" => format!(" x{}月", count(&data["guard_num"])),
                other => format!(" {other}"),
            };
            Reaction {
                name: text(&data["user_info"]["uname"]),
                kind: InteractionKind::Membership,
                text: format!("开通了{level}{length}"),
                amount: None,
            }
        }
        "LIVE_OPEN_PLATFORM_INTERACTION_END" => return Incoming::Ended(text(&data["game_id"])),
        _ => return Incoming::Other,
    };
    if reaction.text.is_empty() {
        Incoming::Other
    } else {
        Incoming::Reaction(reaction)
    }
}

/// `¥30` 或 `¥0.1`。
fn yuan(value: f64) -> String {
    format!("¥{}", (value * 100.0).round() / 100.0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{BufRead, BufReader, Write};
    use std::net::TcpListener;
    use std::sync::Mutex;

    fn credentials() -> Credentials {
        Credentials {
            access_key_id: "key".into(),
            access_key_secret: "secret".into(),
            app_id: "123".into(),
            auth_code: "CODE".into(),
        }
    }

    fn versioned(version: u16, operation: u32, body: &[u8]) -> Vec<u8> {
        let mut packet = pack(operation, body);
        packet[6..8].copy_from_slice(&version.to_be_bytes());
        packet
    }

    fn danmaku(text: &str) -> Vec<u8> {
        json!({"cmd": "LIVE_OPEN_PLATFORM_DM", "data": {"uname": "甲", "msg": text}})
            .to_string()
            .into_bytes()
    }

    fn zlib(raw: &[u8]) -> Vec<u8> {
        let mut encoder =
            flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::default());
        encoder.write_all(raw).unwrap();
        encoder.finish().unwrap()
    }

    #[test]
    fn requests_are_signed_as_documented() {
        let headers = signed_headers("key", "secret", r#"{"a":1}"#, 1_700_000_000, "nonce");
        let find = |name: &str| {
            let header = headers.iter().find(|(key, _)| *key == name);
            header.map(|(_, value)| value.as_str()).unwrap()
        };
        // 期望值由 Python 的 hashlib / hmac 独立算出。
        assert_eq!(
            find("x-bili-content-md5"),
            "bb6cb5c68df4652941caf652a366f2d8"
        );
        assert_eq!(
            find("Authorization"),
            "1b3af3839249c3486cf5d15156511e2978530d18cf5536e0d5c047cc98802837"
        );
        assert_ne!(nonce(), nonce());
    }

    #[test]
    fn frames_hold_several_and_compressed_packets() {
        let inner = [
            versioned(0, OP_MESSAGE, &danmaku("一")),
            versioned(0, OP_MESSAGE, &danmaku("二")),
        ]
        .concat();
        let frame = [
            versioned(2, OP_MESSAGE, &zlib(&inner)),
            versioned(1, 3, &[0, 0, 0, 1]),
            versioned(0, OP_MESSAGE, b"not json"),
            versioned(1, OP_AUTH_REPLY, br#"{"code":0}"#),
        ]
        .concat();
        let messages = unpack(&frame).unwrap();
        let operations: Vec<_> = messages.iter().map(|(operation, _)| *operation).collect();
        assert_eq!(operations, [OP_MESSAGE, OP_MESSAGE, OP_AUTH_REPLY]);
        assert_eq!(messages[1].1["data"]["msg"], "二");
    }

    #[test]
    fn broken_frames_are_errors_not_panics() {
        let good = pack(OP_MESSAGE, b"{}");
        for raw in [
            &good[..10],
            &good[..17],
            &[0u8; 16][..],
            &versioned(2, OP_MESSAGE, b"zzzz"),
        ] {
            assert!(unpack(raw).is_err());
        }
    }

    #[test]
    fn every_kind_of_reaction_is_understood() {
        let read = |cmd: &str, data: Value| match understand(
            &json!({"cmd": format!("LIVE_OPEN_PLATFORM_{cmd}"), "data": data}),
        ) {
            Incoming::Reaction(reaction) => {
                (reaction.name, reaction.kind, reaction.text, reaction.amount)
            }
            other => panic!("{other:?}"),
        };
        assert_eq!(
            read(
                "SEND_GIFT",
                json!({"uname": "乙", "gift_name": "小花花", "gift_num": 3, "price": 100, "r_price": 100, "paid": true})
            ),
            (
                "乙".into(),
                InteractionKind::Gift,
                "小花花 x3".into(),
                Some("¥0.3".into())
            )
        );
        assert_eq!(
            read(
                "SUPER_CHAT",
                json!({"uname": "丙", "message": "加油", "rmb": 30})
            )
            .3
            .as_deref(),
            Some("¥30")
        );
        assert_eq!(
            read(
                "GUARD",
                json!({"user_info": {"uname": "丁"}, "guard_level": 2, "guard_num": 1, "guard_unit": "月"})
            )
            .2,
            "开通了提督 x1月"
        );
        assert_eq!(
            understand(&json!({"cmd": "LIVE_OPEN_PLATFORM_LIKE", "data": {}})),
            Incoming::Other
        );
    }

    #[test]
    fn a_secure_link_fails_cleanly_without_a_tls_server() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let link = format!("wss://{}/sub", listener.local_addr().unwrap());
        let server = thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let _ = stream.write_all(b"plain text\r\n");
        });
        let error = connect(&link).err().unwrap();
        assert!(error.contains("握手失败"), "{error}");
        server.join().unwrap();
    }

    /// 本地的开放平台：HTTP 接口加弹幕服务器。`start` 依次给出每次开启项目的结果。
    struct Platform {
        base: String,
        calls: Arc<Mutex<Vec<String>>>,
    }

    fn platform(
        start: impl Fn(usize) -> Value + Send + 'static,
        serve: impl Fn(usize, WebSocket<TcpStream>) + Send + Sync + 'static,
    ) -> Platform {
        let sockets = TcpListener::bind("127.0.0.1:0").unwrap();
        let link = format!("ws://{}/sub", sockets.local_addr().unwrap());
        let serve = Arc::new(serve);
        thread::spawn(move || {
            for (index, stream) in sockets.incoming().enumerate() {
                let serve = Arc::clone(&serve);
                let socket = tungstenite::accept(stream.unwrap()).unwrap();
                thread::spawn(move || serve(index, socket));
            }
        });
        let http = TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", http.local_addr().unwrap());
        let calls = Arc::new(Mutex::new(Vec::new()));
        let seen = Arc::clone(&calls);
        thread::spawn(move || {
            let mut starts = 0;
            for stream in http.incoming() {
                let mut reader = BufReader::new(stream.unwrap());
                let mut line = String::new();
                reader.read_line(&mut line).unwrap();
                let path = line.split(' ').nth(1).unwrap_or_default().to_string();
                let (mut size, mut signed) = (0, false);
                loop {
                    let mut header = String::new();
                    reader.read_line(&mut header).unwrap();
                    let header = header.trim().to_ascii_lowercase();
                    if header.is_empty() {
                        break;
                    }
                    if let Some(value) = header.strip_prefix("content-length:") {
                        size = value.trim().parse().unwrap();
                    }
                    signed |= header.starts_with("authorization:");
                }
                let mut body = vec![0; size];
                reader.read_exact(&mut body).unwrap();
                assert!(signed);
                seen.lock().unwrap().push(path.clone());
                let reply = if path.ends_with("/start") {
                    starts += 1;
                    let mut reply = start(starts);
                    if reply["code"] == 0 {
                        reply["data"] = json!({
                            "game_info": {"game_id": format!("game-{starts}")},
                            "websocket_info": {"auth_body": "{\"token\":1}", "wss_link": [link]},
                            "anchor_info": {"uname": "主播甲"},
                        });
                    }
                    reply
                } else {
                    json!({"code": 0})
                }
                .to_string();
                let mut stream = reader.into_inner();
                let _ = write!(
                    stream,
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{reply}",
                    reply.len()
                );
            }
        });
        Platform { base, calls }
    }

    fn authenticate(socket: &mut WebSocket<TcpStream>) {
        let auth = socket.read().unwrap().into_data();
        assert_eq!(&auth[HEADER..], b"{\"token\":1}");
        assert_eq!(auth[8..12], OP_AUTH.to_be_bytes());
        let reply = versioned(1, OP_AUTH_REPLY, br#"{"code":0}"#);
        socket.send(Message::binary(reply)).unwrap();
    }

    fn listen(platform: &Platform) -> (BilibiliConnection, Receiver<BilibiliEvent>) {
        let (sender, events) = channel();
        let connection =
            BilibiliConnection::open_at(platform.base.clone(), credentials(), move |event| {
                let _ = sender.send(event);
            });
        (connection, events)
    }

    fn next(events: &Receiver<BilibiliEvent>) -> BilibiliEvent {
        events.recv_timeout(Duration::from_secs(10)).unwrap()
    }

    fn said(event: BilibiliEvent) -> String {
        match event {
            BilibiliEvent::Reaction(reaction) => reaction.text,
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn danmaku_keep_coming_after_a_dropped_connection() {
        let platform = platform(
            |_| json!({"code": 0}),
            |index, mut socket| {
                authenticate(&mut socket);
                let text = format!("第 {index} 次");
                let inner = versioned(0, OP_MESSAGE, &danmaku(&text));
                let packet = versioned(2, OP_MESSAGE, &zlib(&inner));
                socket.send(Message::binary(packet)).unwrap();
                if index > 0 {
                    while socket.read().is_ok() {}
                }
            },
        );
        let (connection, events) = listen(&platform);
        assert_eq!(next(&events), BilibiliEvent::Connected("主播甲".into()));
        assert_eq!(said(next(&events)), "第 0 次");
        assert!(matches!(next(&events), BilibiliEvent::Reconnecting(_)));
        assert_eq!(next(&events), BilibiliEvent::Connected("主播甲".into()));
        assert_eq!(said(next(&events)), "第 1 次");
        connection.close();
        assert_eq!(next(&events), BilibiliEvent::Closed(None));
        let calls = platform.calls.lock().unwrap();
        assert_eq!(
            *calls,
            ["/v2/app/start", "/v2/app/end"],
            "断线不重新开启项目"
        );
    }

    #[test]
    fn an_ended_project_is_started_again() {
        let platform = platform(
            |_| json!({"code": 0}),
            |index, mut socket| {
                authenticate(&mut socket);
                if index == 0 {
                    let end = json!({"cmd": "LIVE_OPEN_PLATFORM_INTERACTION_END", "data": {"game_id": "game-1"}});
                    let packet = versioned(0, OP_MESSAGE, end.to_string().as_bytes());
                    socket.send(Message::binary(packet)).unwrap();
                }
                while socket.read().is_ok() {}
            },
        );
        let (connection, events) = listen(&platform);
        assert!(matches!(next(&events), BilibiliEvent::Connected(_)));
        assert!(matches!(next(&events), BilibiliEvent::Reconnecting(_)));
        assert!(matches!(next(&events), BilibiliEvent::Connected(_)));
        connection.close();
        let calls = platform.calls.lock().unwrap();
        let starts = calls.iter().filter(|call| call.ends_with("start")).count();
        assert_eq!(starts, 2);
    }

    #[test]
    fn a_wrong_code_stops_and_explains() {
        let platform = platform(|_| json!({"code": 7007, "message": "x"}), |_, _| {});
        let (_connection, events) = listen(&platform);
        let BilibiliEvent::Closed(Some(reason)) = next(&events) else {
            panic!("应当直接停下");
        };
        assert!(reason.contains("身份码"), "{reason}");
    }

    #[test]
    fn a_bad_project_id_never_reaches_the_network() {
        let bad = Credentials {
            app_id: "abc".into(),
            ..credentials()
        };
        assert!(Api::new(BASE_URL, &bad).is_err());
        assert!(!Credentials::default().is_ready() && credentials().is_ready());
    }
}
