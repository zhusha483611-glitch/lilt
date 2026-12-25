//! Browser (WASM) LAN sync runtime using the browser WebSocket API.
//!
//! Mirrors the native runtime's protocol: a host listens on a WebSocket server
//! only where the platform allows it (a browser cannot bind a server socket, so
//! the host side is reported as [`RuntimeError::Unsupported`]), and a client
//! connects to `ws://host/socket?code=...`, exchanges `snapshot`/`ping`/`pong`
//! messages and reconnects when disconnected.

use std::time::Duration;

use futures_channel::mpsc;
use futures_util::{SinkExt, StreamExt};
use gloo_net::websocket::Message;
use gloo_net::websocket::futures::WebSocket;

use crate::model::data_sync::DataSyncSnapshot;
use crate::sync::protocol::{
    DATA_SYNC_SOCKET_PATH, DataSyncWireMessage, encode_wire_message, parse_wire_message,
};

#[derive(Clone, Debug)]
pub struct BrowserRuntimeConfig {
    pub connection_code: String,
    pub reconnect_delay: Duration,
}

impl Default for BrowserRuntimeConfig {
    fn default() -> Self {
        Self {
            connection_code: String::new(),
            reconnect_delay: Duration::from_secs(3),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum BrowserRuntimeEvent {
    Connected,
    Disconnected,
    Snapshot(Box<DataSyncSnapshot>),
    Error(String),
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum BrowserRuntimeError {
    Unsupported,
    MissingConnectionCode,
    InvalidEndpoint(String),
    Transport(String),
}

impl std::fmt::Display for BrowserRuntimeError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Unsupported => formatter.write_str("浏览器环境不支持作为同步主机监听端口"),
            Self::MissingConnectionCode => formatter.write_str("同步连接码不能为空"),
            Self::InvalidEndpoint(endpoint) => write!(formatter, "无效的同步地址：{endpoint}"),
            Self::Transport(message) => formatter.write_str(message),
        }
    }
}

impl std::error::Error for BrowserRuntimeError {}

pub struct BrowserRuntimeHandle {
    snapshot_sender: mpsc::UnboundedSender<DataSyncSnapshot>,
    cancel_sender: mpsc::UnboundedSender<()>,
    pub events: mpsc::UnboundedReceiver<BrowserRuntimeEvent>,
}

impl BrowserRuntimeHandle {
    pub fn send_snapshot(&self, snapshot: DataSyncSnapshot) -> Result<(), BrowserRuntimeError> {
        self.snapshot_sender
            .unbounded_send(snapshot)
            .map_err(|_| BrowserRuntimeError::Transport("runtime stopped".to_owned()))
    }

    pub fn cancel(&self) -> Result<(), BrowserRuntimeError> {
        self.cancel_sender
            .unbounded_send(())
            .map_err(|_| BrowserRuntimeError::Transport("runtime stopped".to_owned()))
    }
}

impl crate::sync::service::SyncTransport for BrowserRuntimeHandle {
    fn send_snapshot(&mut self, snapshot: DataSyncSnapshot) -> Result<(), String> {
        BrowserRuntimeHandle::send_snapshot(self, snapshot).map_err(|error| error.to_string())
    }
}

pub struct BrowserSyncRuntime;

impl BrowserSyncRuntime {
    /// Host mode cannot bind a listening socket in a browser.
    pub fn host() -> Result<BrowserRuntimeHandle, BrowserRuntimeError> {
        Err(BrowserRuntimeError::Unsupported)
    }

    /// Build the client WebSocket URL from a host/port endpoint.
    pub fn client_url(host: &str, port: u16, code: &str) -> Result<String, BrowserRuntimeError> {
        if code.trim().is_empty() {
            return Err(BrowserRuntimeError::MissingConnectionCode);
        }
        let host = host.trim();
        if host.is_empty() {
            return Err(BrowserRuntimeError::InvalidEndpoint(host.to_owned()));
        }
        let base = if host.starts_with("ws://") || host.starts_with("wss://") {
            host.to_owned()
        } else if host.starts_with("http://") {
            host.replacen("http://", "ws://", 1)
        } else if host.starts_with("https://") {
            host.replacen("https://", "wss://", 1)
        } else {
            format!("ws://{host}:{port}")
        };
        let base = base.trim_end_matches('/').to_owned();
        let encoded_code =
            url::form_urlencoded::byte_serialize(code.as_bytes()).collect::<String>();
        Ok(format!("{base}{DATA_SYNC_SOCKET_PATH}?code={encoded_code}"))
    }

    pub fn client(
        endpoint: String,
        config: BrowserRuntimeConfig,
    ) -> Result<BrowserRuntimeHandle, BrowserRuntimeError> {
        if config.connection_code.trim().is_empty() {
            return Err(BrowserRuntimeError::MissingConnectionCode);
        }
        if !(endpoint.starts_with("ws://") || endpoint.starts_with("wss://")) {
            return Err(BrowserRuntimeError::InvalidEndpoint(endpoint));
        }
        let (snapshot_sender, snapshot_receiver) = mpsc::unbounded();
        let (cancel_sender, cancel_receiver) = mpsc::unbounded();
        let (event_sender, events) = mpsc::unbounded();
        wasm_bindgen_futures::spawn_local(client_loop(
            endpoint,
            config,
            snapshot_receiver,
            cancel_receiver,
            event_sender,
        ));
        Ok(BrowserRuntimeHandle {
            snapshot_sender,
            cancel_sender,
            events,
        })
    }
}

async fn sleep_ms(ms: u32) {
    let promise = js_sys::Promise::new(&mut |resolve, _reject| {
        let _ = web_sys::window().map(|window| {
            let _ =
                window.set_timeout_with_callback_and_timeout_and_arguments_0(&resolve, ms as i32);
        });
    });
    let _ = wasm_bindgen_futures::JsFuture::from(promise).await;
}

async fn client_loop(
    endpoint: String,
    config: BrowserRuntimeConfig,
    mut snapshot_receiver: mpsc::UnboundedReceiver<DataSyncSnapshot>,
    mut cancel_receiver: mpsc::UnboundedReceiver<()>,
    events: mpsc::UnboundedSender<BrowserRuntimeEvent>,
) {
    use futures_util::future::{Either, select};

    loop {
        if cancel_receiver.try_recv().ok().is_some() {
            return;
        }
        let socket = match WebSocket::open(&endpoint) {
            Ok(socket) => socket,
            Err(error) => {
                let _ = events.unbounded_send(BrowserRuntimeEvent::Error(format!("{error:?}")));
                sleep_ms(config.reconnect_delay.as_millis() as u32).await;
                continue;
            }
        };
        let (mut writer, mut reader) = socket.split();
        let _ = events.unbounded_send(BrowserRuntimeEvent::Connected);
        loop {
            let cancel_fut = cancel_receiver.next();
            let snapshot_fut = snapshot_receiver.next();
            let message_fut = reader.next();
            futures_util::pin_mut!(cancel_fut, snapshot_fut, message_fut);
            let control = select(cancel_fut, snapshot_fut);
            futures_util::pin_mut!(control);
            let message_or_control = select(message_fut, control);
            match message_or_control.await {
                Either::Right((Either::Left((_, _)), _)) => {
                    let _ = writer.close().await;
                    return;
                }
                Either::Right((Either::Right((snapshot, _)), _)) => match snapshot {
                    Some(snapshot) => {
                        if let Ok(text) = encode_wire_message(&DataSyncWireMessage::Snapshot {
                            snapshot: Box::new(snapshot),
                        }) && writer.send(Message::Text(text)).await.is_err()
                        {
                            break;
                        }
                    }
                    None => return,
                },
                Either::Left((message, _)) => match message {
                    Some(Ok(Message::Text(text))) => match parse_wire_message(&text) {
                        Ok(DataSyncWireMessage::Snapshot { snapshot }) => {
                            let _ = events.unbounded_send(BrowserRuntimeEvent::Snapshot(snapshot));
                        }
                        Ok(DataSyncWireMessage::Ping) => {
                            let at = js_sys::Date::now();
                            if let Ok(text) = encode_wire_message(&DataSyncWireMessage::Pong { at })
                            {
                                let _ = writer.send(Message::Text(text)).await;
                            }
                        }
                        Ok(DataSyncWireMessage::Pong { .. }) => {}
                        Err(error) => {
                            let _ = events
                                .unbounded_send(BrowserRuntimeEvent::Error(error.to_string()));
                        }
                    },
                    Some(Ok(Message::Bytes(_))) => {}
                    Some(Err(error)) => {
                        let _ =
                            events.unbounded_send(BrowserRuntimeEvent::Error(format!("{error:?}")));
                        break;
                    }
                    None => break,
                },
            }
        }
        let _ = events.unbounded_send(BrowserRuntimeEvent::Disconnected);
        sleep_ms(config.reconnect_delay.as_millis() as u32).await;
    }
}
