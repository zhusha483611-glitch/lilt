//! Native LAN snapshot transport. Conflict policy is applied by the caller.

use std::{net::SocketAddr, sync::Arc, time::Duration};

use async_tungstenite::tokio::TokioAdapter;
use async_tungstenite::{
    WebSocketStream,
    tokio::{accept_hdr_async, connect_async},
    tungstenite::{
        Message,
        client::IntoClientRequest,
        handshake::server::{ErrorResponse, Request, Response},
        http::StatusCode,
    },
};
use futures_util::{Sink, SinkExt, StreamExt};
use tokio::{
    net::{TcpListener, TcpStream},
    sync::{RwLock, broadcast, mpsc},
    task::JoinSet,
    time::{sleep, timeout},
};

use crate::model::data_sync::DataSyncSnapshot;

use super::protocol::{DataSyncWireMessage, encode_wire_message, parse_wire_message};

#[derive(Clone, Debug)]
pub struct RuntimeConfig {
    pub connection_code: String,
    pub reconnect_delay: Duration,
    pub connect_timeout: Duration,
    pub heartbeat_interval: Duration,
}

impl Default for RuntimeConfig {
    fn default() -> Self {
        Self {
            connection_code: String::new(),
            reconnect_delay: Duration::from_secs(3),
            connect_timeout: Duration::from_secs(30),
            heartbeat_interval: Duration::from_secs(30),
        }
    }
}

#[derive(Clone, Debug)]
pub struct HostConfig {
    pub bind_addr: SocketAddr,
    pub runtime: RuntimeConfig,
    pub initial_snapshot: DataSyncSnapshot,
}

#[derive(Clone, Debug)]
pub struct ClientConfig {
    pub endpoint: String,
    pub runtime: RuntimeConfig,
}

#[derive(Clone, Debug, PartialEq)]
pub enum RuntimeEvent {
    Connected,
    Disconnected,
    Snapshot(Box<DataSyncSnapshot>),
    Error(String),
}

#[derive(Debug)]
pub enum RuntimeError {
    Io(std::io::Error),
    WebSocket(async_tungstenite::tungstenite::Error),
    InvalidEndpoint(String),
    MissingConnectionCode,
    Protocol(String),
}

impl std::fmt::Display for RuntimeError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Io(error) => write!(f, "sync runtime I/O error: {error}"),
            Self::WebSocket(error) => write!(f, "sync runtime websocket error: {error}"),
            Self::InvalidEndpoint(endpoint) => write!(f, "invalid sync endpoint: {endpoint}"),
            Self::MissingConnectionCode => write!(f, "sync connection code is required"),
            Self::Protocol(error) => write!(f, "sync runtime protocol error: {error}"),
        }
    }
}

impl std::error::Error for RuntimeError {}
impl From<std::io::Error> for RuntimeError {
    fn from(error: std::io::Error) -> Self {
        Self::Io(error)
    }
}
impl From<async_tungstenite::tungstenite::Error> for RuntimeError {
    fn from(error: async_tungstenite::tungstenite::Error) -> Self {
        Self::WebSocket(error)
    }
}

enum Command {
    Snapshot(Box<DataSyncSnapshot>),
    Cancel,
}

pub struct RuntimeHandle {
    commands: mpsc::Sender<Command>,
    pub events: mpsc::Receiver<RuntimeEvent>,
    pub local_addr: Option<SocketAddr>,
}

impl RuntimeHandle {
    pub async fn send_snapshot(&self, snapshot: DataSyncSnapshot) -> Result<(), RuntimeError> {
        self.commands
            .send(Command::Snapshot(Box::new(snapshot)))
            .await
            .map_err(|_| RuntimeError::Protocol("runtime stopped".to_owned()))
    }

    pub async fn cancel(&self) -> Result<(), RuntimeError> {
        self.commands
            .send(Command::Cancel)
            .await
            .map_err(|_| RuntimeError::Protocol("runtime stopped".to_owned()))
    }
}

impl super::service::SyncTransport for RuntimeHandle {
    fn send_snapshot(
        &mut self,
        snapshot: crate::model::data_sync::DataSyncSnapshot,
    ) -> Result<(), String> {
        // Callers of the synchronous transport run on the Tokio runtime; use
        // `block_in_place` to await the async channel send without starving
        // the runtime.
        tokio::task::block_in_place(|| {
            tokio::runtime::Handle::current().block_on(RuntimeHandle::send_snapshot(self, snapshot))
        })
        .map_err(|error| error.to_string())
    }
}

pub struct DataSyncRuntime;

impl DataSyncRuntime {
    pub async fn host(config: HostConfig) -> Result<RuntimeHandle, RuntimeError> {
        if config.runtime.connection_code.trim().is_empty() {
            return Err(RuntimeError::MissingConnectionCode);
        }
        let listener = TcpListener::bind(config.bind_addr).await?;
        let local_addr = listener.local_addr()?;
        let (commands, receiver) = mpsc::channel(16);
        let (events, event_receiver) = mpsc::channel(32);
        tokio::spawn(host_loop(
            listener,
            config.runtime,
            Some(config.initial_snapshot),
            receiver,
            events,
        ));
        Ok(RuntimeHandle {
            commands,
            events: event_receiver,
            local_addr: Some(local_addr),
        })
    }

    pub async fn client(config: ClientConfig) -> Result<RuntimeHandle, RuntimeError> {
        if config.runtime.connection_code.trim().is_empty() {
            return Err(RuntimeError::MissingConnectionCode);
        }
        let endpoint = config
            .endpoint
            .parse::<url::Url>()
            .map_err(|_| RuntimeError::InvalidEndpoint(config.endpoint.clone()))?;
        if endpoint.scheme() != "ws" && endpoint.scheme() != "wss" {
            return Err(RuntimeError::InvalidEndpoint(config.endpoint));
        }
        let (commands, receiver) = mpsc::channel(16);
        let (events, event_receiver) = mpsc::channel(32);
        tokio::spawn(client_loop(endpoint, config.runtime, receiver, events));
        Ok(RuntimeHandle {
            commands,
            events: event_receiver,
            local_addr: None,
        })
    }
}

async fn host_loop(
    listener: TcpListener,
    config: RuntimeConfig,
    current_snapshot: Option<DataSyncSnapshot>,
    mut commands: mpsc::Receiver<Command>,
    events: mpsc::Sender<RuntimeEvent>,
) {
    let (snapshots, _) = broadcast::channel::<(u64, DataSyncSnapshot)>(32);
    let current_snapshot = Arc::new(RwLock::new(current_snapshot));
    let mut peers = JoinSet::new();
    let mut handshakes = JoinSet::new();
    let mut next_peer_id = 0;
    loop {
        tokio::select! {
            command = commands.recv() => match command {
                Some(Command::Snapshot(snapshot)) => {
                    let snapshot = *snapshot;
                    *current_snapshot.write().await = Some(snapshot.clone());
                    let _ = snapshots.send((0, snapshot));
                }
                Some(Command::Cancel) | None => { handshakes.abort_all(); peers.abort_all(); return; }
            },
            accepted = listener.accept() => match accepted {
                Ok((stream, _)) => {
                    let code = config.connection_code.clone();
                    handshakes.spawn(authenticate(stream, code));
                }
                Err(error) => { let _ = events.send(RuntimeEvent::Error(error.to_string())).await; }
            },
            Some(result) = handshakes.join_next(), if !handshakes.is_empty() => match result {
                Ok(Ok(mut socket)) => {
                    let (receiver, initial_snapshot) =
                        subscribe_before_bootstrap(&snapshots, &current_snapshot).await;
                    if let Some(snapshot) = initial_snapshot
                        && let Ok(text) = encode_wire_message(&DataSyncWireMessage::Snapshot { snapshot: Box::new(snapshot) })
                        && socket.send(Message::Text(text.into())).await.is_err()
                    {
                        continue;
                    }
                    next_peer_id += 1;
                    let peer_id = next_peer_id;
                    let sender = snapshots.clone();
                    let peer_events = events.clone();
                    peers.spawn(peer_loop(socket, peer_id, sender, receiver, current_snapshot.clone(), peer_events));
                    let _ = events.send(RuntimeEvent::Connected).await;
                }
                Ok(Err(error)) => { let _ = events.send(RuntimeEvent::Error(error.to_string())).await; }
                Err(error) => { let _ = events.send(RuntimeEvent::Error(error.to_string())).await; }
            },
            Some(_) = peers.join_next(), if !peers.is_empty() => {}
        }
    }
}

async fn subscribe_before_bootstrap(
    snapshots: &broadcast::Sender<(u64, DataSyncSnapshot)>,
    current_snapshot: &Arc<RwLock<Option<DataSyncSnapshot>>>,
) -> (
    broadcast::Receiver<(u64, DataSyncSnapshot)>,
    Option<DataSyncSnapshot>,
) {
    let receiver = snapshots.subscribe();
    let initial_snapshot = current_snapshot.read().await.clone();
    (receiver, initial_snapshot)
}

async fn peer_loop(
    socket: WebSocketStream<TokioAdapter<TcpStream>>,
    peer_id: u64,
    snapshots: broadcast::Sender<(u64, DataSyncSnapshot)>,
    mut incoming_snapshots: broadcast::Receiver<(u64, DataSyncSnapshot)>,
    current_snapshot: Arc<RwLock<Option<DataSyncSnapshot>>>,
    events: mpsc::Sender<RuntimeEvent>,
) {
    let (mut writer, mut reader) = socket.split();
    loop {
        tokio::select! {
            message = reader.next() => match message {
                Some(Ok(Message::Text(text))) => match parse_wire_message(&text) {
                    Ok(DataSyncWireMessage::Snapshot { snapshot }) => {
                        let snapshot = *snapshot;
                        *current_snapshot.write().await = Some(snapshot.clone());
                        let _ = snapshots.send((peer_id, snapshot.clone()));
                        let _ = events.send(RuntimeEvent::Snapshot(Box::new(snapshot))).await;
                    }
                    Ok(DataSyncWireMessage::Ping) => {
                        let at = chrono::Utc::now().timestamp_millis() as f64;
                        if let Ok(text) = encode_wire_message(&DataSyncWireMessage::Pong { at }) {
                            let _ = writer.send(Message::Text(text.into())).await;
                        }
                    }
                    Ok(DataSyncWireMessage::Pong { .. }) => {}
                    Err(error) => { let _ = events.send(RuntimeEvent::Error(error.to_string())).await; }
                },
                Some(Ok(Message::Ping(payload))) => { let _ = writer.send(Message::Pong(payload)).await; }
                Some(Ok(_)) => {}
                Some(Err(error)) => { let _ = events.send(RuntimeEvent::Error(error.to_string())).await; break; }
                None => break,
            },
            snapshot = incoming_snapshots.recv() => match snapshot {
                Ok((source, snapshot)) if source != peer_id => {
                    if let Ok(text) = encode_wire_message(&DataSyncWireMessage::Snapshot { snapshot: Box::new(snapshot) })
                        && writer.send(Message::Text(text.into())).await.is_err()
                    {
                        break;
                    }
                }
                Ok(_) | Err(broadcast::error::RecvError::Lagged(_)) => {}
                Err(broadcast::error::RecvError::Closed) => break,
            }
        }
    }
    let _ = events.send(RuntimeEvent::Disconnected).await;
}

async fn authenticate(
    stream: TcpStream,
    code: String,
) -> Result<WebSocketStream<TokioAdapter<TcpStream>>, RuntimeError> {
    let socket = accept_hdr_async(stream, move |request: &Request, response: Response| {
        let url = url::Url::parse(&format!("http://localhost{}", request.uri())).ok();
        let valid = request.uri().path() == super::protocol::DATA_SYNC_SOCKET_PATH
            && url
                .as_ref()
                .and_then(|url| {
                    url.query_pairs()
                        .find(|(key, _)| key == "code")
                        .map(|(_, value)| value == code)
                })
                .unwrap_or(false);
        if valid {
            Ok(response)
        } else {
            let mut response = ErrorResponse::new(Some("Invalid connection code".to_owned()));
            *response.status_mut() = StatusCode::UNAUTHORIZED;
            Err(response)
        }
    })
    .await?;
    Ok(socket)
}

async fn client_loop(
    endpoint: url::Url,
    config: RuntimeConfig,
    mut commands: mpsc::Receiver<Command>,
    events: mpsc::Sender<RuntimeEvent>,
) {
    let mut pending = None;
    loop {
        let mut url = endpoint.clone();
        url.query_pairs_mut()
            .append_pair("code", &config.connection_code);
        let request = match url.to_string().into_client_request() {
            Ok(request) => request,
            Err(error) => {
                let _ = events.send(RuntimeEvent::Error(error.to_string())).await;
                return;
            }
        };
        let connected = tokio::select! {
            result = timeout(config.connect_timeout, connect_async(request)) => Some(result),
            command = commands.recv() => match command {
                Some(Command::Snapshot(snapshot)) => {
                    pending = Some(*snapshot);
                    None
                }
                Some(Command::Cancel) | None => return,
            }
        };
        let Some(connected) = connected else {
            continue;
        };
        let mut socket = match connected {
            Ok(Ok((socket, _))) => {
                let _ = events.send(RuntimeEvent::Connected).await;
                socket
            }
            Ok(Err(error)) => {
                let _ = events.send(RuntimeEvent::Error(error.to_string())).await;
                if !wait_to_reconnect(config.reconnect_delay, &mut commands, &mut pending).await {
                    return;
                }
                continue;
            }
            Err(_) => {
                let _ = events.send(RuntimeEvent::Disconnected).await;
                if !wait_to_reconnect(config.reconnect_delay, &mut commands, &mut pending).await {
                    return;
                }
                continue;
            }
        };
        let mut heartbeat = tokio::time::interval(config.heartbeat_interval);
        heartbeat.tick().await;
        if let Some(snapshot) = pending.take()
            && send_snapshot(&mut socket, snapshot.clone()).await.is_err()
        {
            pending = Some(snapshot);
            let _ = events.send(RuntimeEvent::Disconnected).await;
            if !wait_to_reconnect(config.reconnect_delay, &mut commands, &mut pending).await {
                return;
            }
            continue;
        }
        loop {
            tokio::select! {
                command = commands.recv() => match command {
                    Some(Command::Snapshot(snapshot)) => {
                        let snapshot = *snapshot;
                        if send_snapshot(&mut socket, snapshot.clone()).await.is_err() {
                            pending = Some(snapshot);
                            break;
                        }
                    }
                    Some(Command::Cancel) | None => { let _ = socket.close(None).await; return; }
                },
                message = socket.next() => match message {
                    Some(Ok(message)) => if let Some(snapshot) = decode_snapshot(message, &events).await { let _ = events.send(RuntimeEvent::Snapshot(Box::new(snapshot))).await; },
                    _ => break,
                },
                _ = heartbeat.tick() => {
                    if let Ok(text) = encode_wire_message(&DataSyncWireMessage::Ping)
                        && socket.send(Message::Text(text.into())).await.is_err()
                    {
                        break;
                    }
                }
            }
        }
        let _ = events.send(RuntimeEvent::Disconnected).await;
        if !wait_to_reconnect(config.reconnect_delay, &mut commands, &mut pending).await {
            return;
        }
    }
}

async fn wait_to_reconnect(
    delay: Duration,
    commands: &mut mpsc::Receiver<Command>,
    pending: &mut Option<DataSyncSnapshot>,
) -> bool {
    let timer = sleep(delay);
    tokio::pin!(timer);
    loop {
        tokio::select! {
            _ = &mut timer => return true,
            command = commands.recv() => match command {
                Some(Command::Snapshot(snapshot)) => *pending = Some(*snapshot),
                Some(Command::Cancel) | None => return false,
            }
        }
    }
}

async fn send_snapshot<S>(socket: &mut S, snapshot: DataSyncSnapshot) -> Result<(), RuntimeError>
where
    S: Sink<Message, Error = async_tungstenite::tungstenite::Error> + Unpin,
{
    let text = encode_wire_message(&DataSyncWireMessage::Snapshot {
        snapshot: Box::new(snapshot),
    })
    .map_err(|error| RuntimeError::Protocol(error.to_string()))?;
    socket.send(Message::Text(text.into())).await?;
    Ok(())
}

async fn decode_snapshot(
    message: Message,
    events: &mpsc::Sender<RuntimeEvent>,
) -> Option<DataSyncSnapshot> {
    let Message::Text(text) = message else {
        return None;
    };
    match parse_wire_message(&text) {
        Ok(DataSyncWireMessage::Snapshot { snapshot }) => Some(*snapshot),
        Ok(DataSyncWireMessage::Ping | DataSyncWireMessage::Pong { .. }) => None,
        Err(error) => {
            let _ = events.send(RuntimeEvent::Error(error.to_string())).await;
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn snapshot(revision: f64) -> DataSyncSnapshot {
        DataSyncSnapshot {
            revision,
            source_id: "host-device".to_owned(),
            source_name: "Host".to_owned(),
            updated_at: revision,
            data: super::super::snapshot::default_snapshot(),
        }
    }

    fn runtime_config() -> RuntimeConfig {
        RuntimeConfig {
            connection_code: "A1B2C3".to_owned(),
            reconnect_delay: Duration::from_millis(30),
            connect_timeout: Duration::from_secs(1),
            heartbeat_interval: Duration::from_secs(30),
        }
    }

    #[tokio::test]
    async fn host_authenticates_clients_and_forwards_snapshots() {
        let mut host = DataSyncRuntime::host(HostConfig {
            bind_addr: "127.0.0.1:0".parse().unwrap(),
            runtime: runtime_config(),
            initial_snapshot: snapshot(1.0),
        })
        .await
        .unwrap();
        let endpoint = format!("ws://{}/socket", host.local_addr.unwrap());
        let mut client = DataSyncRuntime::client(ClientConfig {
            endpoint,
            runtime: runtime_config(),
        })
        .await
        .unwrap();

        assert_eq!(
            tokio::time::timeout(Duration::from_secs(1), client.events.recv())
                .await
                .unwrap(),
            Some(RuntimeEvent::Connected)
        );
        assert_eq!(
            tokio::time::timeout(Duration::from_secs(1), client.events.recv())
                .await
                .unwrap(),
            Some(RuntimeEvent::Snapshot(Box::new(snapshot(1.0))))
        );
        let incoming = snapshot(2.0);
        client.send_snapshot(incoming.clone()).await.unwrap();
        assert_eq!(
            tokio::time::timeout(Duration::from_secs(1), host.events.recv())
                .await
                .unwrap(),
            Some(RuntimeEvent::Connected)
        );
        assert_eq!(
            tokio::time::timeout(Duration::from_secs(1), host.events.recv())
                .await
                .unwrap(),
            Some(RuntimeEvent::Snapshot(Box::new(incoming.clone())))
        );

        let mut second_client = DataSyncRuntime::client(ClientConfig {
            endpoint: format!("ws://{}/socket", host.local_addr.unwrap()),
            runtime: runtime_config(),
        })
        .await
        .unwrap();
        assert_eq!(
            tokio::time::timeout(Duration::from_secs(1), second_client.events.recv())
                .await
                .unwrap(),
            Some(RuntimeEvent::Connected)
        );
        assert_eq!(
            tokio::time::timeout(Duration::from_secs(1), second_client.events.recv())
                .await
                .unwrap(),
            Some(RuntimeEvent::Snapshot(Box::new(incoming)))
        );

        client.cancel().await.unwrap();
        second_client.cancel().await.unwrap();
        host.cancel().await.unwrap();
    }

    #[tokio::test]
    async fn host_rejects_wrong_connection_code() {
        let host = DataSyncRuntime::host(HostConfig {
            bind_addr: "127.0.0.1:0".parse().unwrap(),
            runtime: runtime_config(),
            initial_snapshot: snapshot(0.0),
        })
        .await
        .unwrap();
        let endpoint = format!("ws://{}/socket?code=WRONG", host.local_addr.unwrap());
        let result = async_tungstenite::tokio::connect_async(endpoint).await;
        assert!(result.is_err());
        let wrong_path = format!("ws://{}/other?code=A1B2C3", host.local_addr.unwrap());
        assert!(
            async_tungstenite::tokio::connect_async(wrong_path)
                .await
                .is_err()
        );
        host.cancel().await.unwrap();
    }

    #[tokio::test]
    async fn client_sends_json_ping_at_configured_heartbeat_interval() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            let (stream, _) = listener.accept().await.unwrap();
            let mut socket = async_tungstenite::tokio::accept_async(stream)
                .await
                .unwrap();
            loop {
                let Some(Ok(Message::Text(text))) = socket.next().await else {
                    continue;
                };
                if matches!(parse_wire_message(&text), Ok(DataSyncWireMessage::Ping)) {
                    return;
                }
            }
        });
        let mut client = DataSyncRuntime::client(ClientConfig {
            endpoint: format!("ws://{address}/socket"),
            runtime: RuntimeConfig {
                heartbeat_interval: Duration::from_millis(10),
                ..runtime_config()
            },
        })
        .await
        .unwrap();
        assert_eq!(
            tokio::time::timeout(Duration::from_secs(1), client.events.recv())
                .await
                .unwrap(),
            Some(RuntimeEvent::Connected)
        );
        tokio::time::timeout(Duration::from_secs(1), server)
            .await
            .unwrap()
            .unwrap();
        client.cancel().await.unwrap();
    }

    #[tokio::test]
    async fn client_cancellation_interrupts_reconnect_wait() {
        let unused = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = unused.local_addr().unwrap();
        drop(unused);
        let mut client = DataSyncRuntime::client(ClientConfig {
            endpoint: format!("ws://{address}/socket"),
            runtime: RuntimeConfig {
                reconnect_delay: Duration::from_secs(30),
                ..runtime_config()
            },
        })
        .await
        .unwrap();
        assert!(matches!(
            tokio::time::timeout(Duration::from_secs(5), client.events.recv())
                .await
                .unwrap(),
            Some(RuntimeEvent::Error(_)) | Some(RuntimeEvent::Disconnected)
        ));

        tokio::time::timeout(Duration::from_secs(5), client.cancel())
            .await
            .unwrap()
            .unwrap();
    }

    #[tokio::test]
    async fn client_reconnects_when_host_becomes_available() {
        let unused = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = unused.local_addr().unwrap();
        drop(unused);
        let mut client = DataSyncRuntime::client(ClientConfig {
            endpoint: format!("ws://{address}/socket"),
            runtime: runtime_config(),
        })
        .await
        .unwrap();
        assert!(matches!(
            tokio::time::timeout(Duration::from_secs(5), client.events.recv())
                .await
                .unwrap(),
            Some(RuntimeEvent::Error(_)) | Some(RuntimeEvent::Disconnected)
        ));

        let host = DataSyncRuntime::host(HostConfig {
            bind_addr: address,
            runtime: runtime_config(),
            initial_snapshot: snapshot(0.0),
        })
        .await
        .unwrap();
        assert_eq!(
            tokio::time::timeout(Duration::from_secs(5), client.events.recv())
                .await
                .unwrap(),
            Some(RuntimeEvent::Connected)
        );

        client.cancel().await.unwrap();
        host.cancel().await.unwrap();
    }

    #[tokio::test]
    async fn client_sends_latest_snapshot_queued_while_reconnecting() {
        let unused = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = unused.local_addr().unwrap();
        drop(unused);
        let mut client = DataSyncRuntime::client(ClientConfig {
            endpoint: format!("ws://{address}/socket"),
            runtime: RuntimeConfig {
                reconnect_delay: Duration::from_millis(100),
                ..runtime_config()
            },
        })
        .await
        .unwrap();
        assert!(matches!(
            tokio::time::timeout(Duration::from_secs(5), client.events.recv())
                .await
                .unwrap(),
            Some(RuntimeEvent::Error(_)) | Some(RuntimeEvent::Disconnected)
        ));

        client.send_snapshot(snapshot(2.0)).await.unwrap();
        client.send_snapshot(snapshot(3.0)).await.unwrap();
        let mut host = DataSyncRuntime::host(HostConfig {
            bind_addr: address,
            runtime: runtime_config(),
            initial_snapshot: snapshot(1.0),
        })
        .await
        .unwrap();
        assert_eq!(
            tokio::time::timeout(Duration::from_secs(5), host.events.recv())
                .await
                .unwrap(),
            Some(RuntimeEvent::Connected)
        );
        assert_eq!(
            tokio::time::timeout(Duration::from_secs(5), host.events.recv())
                .await
                .unwrap(),
            Some(RuntimeEvent::Snapshot(Box::new(snapshot(3.0))))
        );
        client.cancel().await.unwrap();
        host.cancel().await.unwrap();
    }

    #[tokio::test]
    async fn host_and_client_reject_blank_connection_codes() {
        let blank_config = RuntimeConfig {
            connection_code: "   ".to_owned(),
            ..runtime_config()
        };
        let host_error = DataSyncRuntime::host(HostConfig {
            bind_addr: "127.0.0.1:0".parse().unwrap(),
            runtime: blank_config.clone(),
            initial_snapshot: snapshot(1.0),
        })
        .await
        .err()
        .unwrap();
        assert!(matches!(host_error, RuntimeError::MissingConnectionCode));

        let client_error = DataSyncRuntime::client(ClientConfig {
            endpoint: "ws://127.0.0.1:1/socket".to_owned(),
            runtime: blank_config,
        })
        .await
        .err()
        .unwrap();
        assert!(matches!(client_error, RuntimeError::MissingConnectionCode));
    }

    #[tokio::test]
    async fn bootstrap_subscription_captures_updates_during_snapshot_read() {
        let (snapshots, _) = broadcast::channel(4);
        let current_snapshot = Arc::new(RwLock::new(Some(snapshot(1.0))));
        let mut current = current_snapshot.write().await;
        let task = tokio::spawn({
            let current_snapshot = current_snapshot.clone();
            let snapshots = snapshots.clone();
            async move { subscribe_before_bootstrap(&snapshots, &current_snapshot).await }
        });

        while snapshots.receiver_count() == 0 {
            tokio::task::yield_now().await;
        }
        let changed = snapshot(2.0);
        *current = Some(changed.clone());
        snapshots.send((7, changed.clone())).unwrap();
        drop(current);

        let (mut receiver, initial_snapshot) = task.await.unwrap();
        assert_eq!(initial_snapshot, Some(changed.clone()));
        assert_eq!(receiver.recv().await.unwrap(), (7, changed));
    }

    #[tokio::test]
    async fn pending_websocket_handshake_does_not_block_host_or_cancel() {
        let host = DataSyncRuntime::host(HostConfig {
            bind_addr: "127.0.0.1:0".parse().unwrap(),
            runtime: runtime_config(),
            initial_snapshot: snapshot(1.0),
        })
        .await
        .unwrap();
        let raw = TcpStream::connect(host.local_addr.unwrap()).await.unwrap();
        tokio::time::sleep(Duration::from_millis(20)).await;

        let mut client = DataSyncRuntime::client(ClientConfig {
            endpoint: format!("ws://{}/socket", host.local_addr.unwrap()),
            runtime: runtime_config(),
        })
        .await
        .unwrap();
        assert_eq!(
            tokio::time::timeout(Duration::from_secs(1), client.events.recv())
                .await
                .unwrap(),
            Some(RuntimeEvent::Connected)
        );
        assert_eq!(
            tokio::time::timeout(Duration::from_secs(1), client.events.recv())
                .await
                .unwrap(),
            Some(RuntimeEvent::Snapshot(Box::new(snapshot(1.0))))
        );
        tokio::time::timeout(Duration::from_secs(1), host.cancel())
            .await
            .unwrap()
            .unwrap();
        client.cancel().await.unwrap();
        drop(raw);
    }
}
