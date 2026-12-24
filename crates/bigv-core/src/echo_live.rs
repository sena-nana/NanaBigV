//! Echo-Live WebSocket 文本输入。只作增强源：连接失败不影响主播语音链路。

use serde_json::{Value, json};
use std::io;
use std::net::{TcpStream, ToSocketAddrs};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::Duration;
use tungstenite::{Message, WebSocket, client::IntoClientRequest};

pub const DEFAULT_URL: &str = "ws://127.0.0.1:3000";
const POLL: Duration = Duration::from_millis(250);
const CONNECT_TIMEOUT: Duration = Duration::from_secs(5);

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EchoLiveEvent {
    Connected,
    Text(String),
    /// 收到但没有可用文本的消息，附原因。
    Discarded(String),
    /// 连接结束；`None` 表示由操作者断开。
    Closed(Option<String>),
}

/// 一条后台连接。丢弃时断开。
pub struct EchoLiveConnection {
    stop: Arc<AtomicBool>,
}

impl EchoLiveConnection {
    pub fn open(url: String, on_event: impl Fn(EchoLiveEvent) + Send + 'static) -> Self {
        let stop = Arc::new(AtomicBool::new(false));
        let stopped = Arc::clone(&stop);
        thread::spawn(move || {
            let result = run(&url, &stopped, &on_event);
            on_event(EchoLiveEvent::Closed(result.err()));
        });
        Self { stop }
    }
}

impl Drop for EchoLiveConnection {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

fn run(url: &str, stop: &AtomicBool, on_event: &impl Fn(EchoLiveEvent)) -> Result<(), String> {
    let mut socket = connect(url)?;
    on_event(EchoLiveEvent::Connected);
    hello(&mut socket)?;
    while !stop.load(Ordering::Relaxed) {
        match socket.read() {
            Ok(Message::Text(raw)) => match parse(&raw) {
                Incoming::Text(text) => on_event(EchoLiveEvent::Text(text)),
                Incoming::Ping => hello(&mut socket)?,
                Incoming::Ignored(reason) => on_event(EchoLiveEvent::Discarded(reason)),
            },
            Ok(Message::Close(_)) => return Err("Echo-Live 关闭了连接".into()),
            Ok(_) => {}
            Err(tungstenite::Error::Io(error))
                if matches!(
                    error.kind(),
                    io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut
                ) => {}
            Err(error) => return Err(format!("Echo-Live 连接中断：{error}")),
        }
    }
    let _ = socket.close(None);
    let _ = socket.flush();
    Ok(())
}

fn connect(url: &str) -> Result<WebSocket<TcpStream>, String> {
    let request = url
        .into_client_request()
        .map_err(|error| format!("Echo-Live 地址无效：{error}"))?;
    let uri = request.uri().clone();
    if uri.scheme_str() != Some("ws") {
        return Err("Echo-Live 地址必须以 ws:// 开头".into());
    }
    let host = uri.host().ok_or("Echo-Live 地址缺少主机名")?;
    let port = uri.port_u16().unwrap_or(80);
    let addresses = (host.trim_matches(['[', ']']), port)
        .to_socket_addrs()
        .map_err(|error| format!("Echo-Live 地址无法解析：{error}"))?;
    let mut last = "没有可用地址".to_string();
    for address in addresses {
        match TcpStream::connect_timeout(&address, CONNECT_TIMEOUT) {
            Ok(stream) => {
                // 握手用较长超时，之后用短超时轮询停止标记。
                stream
                    .set_read_timeout(Some(CONNECT_TIMEOUT))
                    .map_err(|error| error.to_string())?;
                let (socket, _) = tungstenite::client(request, &stream)
                    .map_err(|error| format!("Echo-Live 握手失败：{error}"))
                    .map(|(socket, response)| (socket.get_ref().try_clone(), response))?;
                let stream = socket.map_err(|error| error.to_string())?;
                // Windows 上复制出来的句柄各自记超时，必须设在之后真正读取的那个上。
                stream
                    .set_read_timeout(Some(POLL))
                    .map_err(|error| error.to_string())?;
                return Ok(WebSocket::from_raw_socket(
                    stream,
                    tungstenite::protocol::Role::Client,
                    None,
                ));
            }
            Err(error) => last = error.to_string(),
        }
    }
    Err(format!("无法连接 Echo-Live：{last}"))
}

fn hello(socket: &mut WebSocket<TcpStream>) -> Result<(), String> {
    socket
        .send(Message::text(json!({ "action": "hello" }).to_string()))
        .map_err(|error| format!("Echo-Live 发送失败：{error}"))
}

#[derive(Debug, PartialEq, Eq)]
enum Incoming {
    Text(String),
    Ping,
    Ignored(String),
}

fn parse(raw: &str) -> Incoming {
    let Ok(envelope) = serde_json::from_str::<Value>(raw) else {
        return Incoming::Ignored("消息不是合法 JSON".into());
    };
    match envelope["action"].as_str() {
        Some("message_data") => {}
        Some("ping") => return Incoming::Ping,
        Some(action) => return Incoming::Ignored(format!("未使用的消息类型：{action}")),
        None => return Incoming::Ignored("消息缺少 action".into()),
    }
    let data = &envelope["data"];
    let text = data["messages"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|item| item["message"].as_str())
        .map(str::trim)
        .filter(|message| !message.is_empty())
        .collect::<Vec<_>>()
        .join("\n");
    if text.is_empty() {
        return Incoming::Ignored("message_data 没有文本".into());
    }
    match data["username"].as_str().map(str::trim) {
        Some(name) if !name.is_empty() => Incoming::Text(format!("{name}：{text}")),
        _ => Incoming::Text(text),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpListener;
    use std::sync::mpsc;

    #[test]
    fn message_data_is_joined_with_speaker() {
        let raw = r#"{"action":"message_data","data":{"username":" 主播 ","messages":[{"message":"你好"},{"message":" "},{"message":"开播了"}]}}"#;
        assert_eq!(parse(raw), Incoming::Text("主播：你好\n开播了".into()));
    }

    #[test]
    fn unusable_messages_are_explained() {
        assert!(matches!(parse("nope"), Incoming::Ignored(_)));
        assert!(matches!(
            parse(r#"{"action":"shutup"}"#),
            Incoming::Ignored(_)
        ));
        assert!(matches!(
            parse(r#"{"action":"message_data","data":{"messages":[]}}"#),
            Incoming::Ignored(_)
        ));
        assert_eq!(parse(r#"{"action":"ping"}"#), Incoming::Ping);
    }

    #[test]
    fn connection_says_hello_receives_text_and_stops() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("ws://{}", listener.local_addr().unwrap());
        let server = thread::spawn(move || {
            let (stream, _) = listener.accept().unwrap();
            let mut socket = tungstenite::accept(stream).unwrap();
            let greeting = socket.read().unwrap().into_text().unwrap();
            assert!(greeting.contains("hello"));
            socket
                .send(Message::text(
                    r#"{"action":"message_data","data":{"messages":[{"message":"测试"}]}}"#,
                ))
                .unwrap();
            // 等客户端主动断开。
            while socket.read().is_ok() {}
        });

        let (sender, events) = mpsc::channel();
        let connection = EchoLiveConnection::open(url, move |event| {
            let _ = sender.send(event);
        });
        let next = || events.recv_timeout(Duration::from_secs(5)).unwrap();
        assert_eq!(next(), EchoLiveEvent::Connected);
        assert_eq!(next(), EchoLiveEvent::Text("测试".into()));
        drop(connection);
        assert_eq!(next(), EchoLiveEvent::Closed(None));
        server.join().unwrap();
    }
}
