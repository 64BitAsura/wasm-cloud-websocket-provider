use std::collections::HashMap;
use std::net::SocketAddr;
use std::sync::Arc;

use anyhow::{Context, Result};
use axum::{
    extract::{
        ws::{Message, WebSocket},
        State, WebSocketUpgrade,
    },
    response::IntoResponse,
    routing::get,
    Router,
};
use futures::{SinkExt, StreamExt};
use tokio::sync::RwLock;
use tokio::task::JoinHandle;
use tracing::{debug, error, info};
use uuid::Uuid;

use crate::BrokerMessage;

/// Callback type for handling incoming messages from WebSocket clients
type MessageCallback = Arc<dyn Fn(String, BrokerMessage) -> Result<()> + Send + Sync>;

/// State shared across all WebSocket connections
#[derive(Clone)]
pub struct ServerState {
    /// Connected clients: session_id -> sender channel
    clients: Arc<RwLock<HashMap<String, tokio::sync::mpsc::UnboundedSender<Message>>>>,
    /// Callback for handling incoming messages
    on_message: MessageCallback,
}

impl ServerState {
    /// Create a new server state with a message handler
    pub fn new<F>(on_message: F) -> Self
    where
        F: Fn(String, BrokerMessage) -> Result<()> + Send + Sync + 'static,
    {
        Self {
            clients: Arc::new(RwLock::new(HashMap::new())),
            on_message: Arc::new(on_message),
        }
    }

    /// Register a new client connection
    async fn register_client(
        &self,
        session_id: String,
        tx: tokio::sync::mpsc::UnboundedSender<Message>,
    ) {
        let mut clients = self.clients.write().await;
        clients.insert(session_id.clone(), tx);
        info!("Client registered: {}", session_id);
    }

    /// Unregister a client connection
    async fn unregister_client(&self, session_id: &str) {
        let mut clients = self.clients.write().await;
        clients.remove(session_id);
        info!("Client unregistered: {}", session_id);
    }

    /// Send a message to a specific client
    pub async fn send_to_client(&self, session_id: &str, message: Message) -> Result<()> {
        let clients = self.clients.read().await;
        if let Some(tx) = clients.get(session_id) {
            tx.send(message)
                .context("Failed to send message to client")?;
            Ok(())
        } else {
            anyhow::bail!("Client not found: {}", session_id)
        }
    }

    /// Broadcast a message to all connected clients
    pub async fn broadcast(&self, message: Message) -> Result<()> {
        let clients = self.clients.read().await;
        for (_session_id, tx) in clients.iter() {
            let _ = tx.send(message.clone());
        }
        Ok(())
    }

    /// List all connected client session IDs
    pub async fn list_client_sessions(&self) -> Vec<String> {
        let clients = self.clients.read().await;
        clients.keys().cloned().collect()
    }

    /// Handle incoming message from a client
    fn handle_message(&self, session_id: &str, text: &str) -> Result<()> {
        // Parse the message
        let msg: serde_json::Value =
            serde_json::from_str(text).context("Failed to parse message as JSON")?;

        let broker_msg = BrokerMessage {
            subject: msg["subject"].as_str().unwrap_or("unknown").to_string(),
            body: bytes::Bytes::from(msg["body"].as_str().unwrap_or("").as_bytes().to_vec()),
            reply_to: Some(session_id.to_string()),
        };

        (self.on_message)(session_id.to_string(), broker_msg)
    }
}

/// WebSocket upgrade handler
async fn ws_handler(ws: WebSocketUpgrade, State(state): State<ServerState>) -> impl IntoResponse {
    ws.on_upgrade(move |socket| handle_socket(socket, state))
}

/// Handle a single WebSocket connection
async fn handle_socket(socket: WebSocket, state: ServerState) {
    let session_id = Uuid::new_v4().to_string();
    info!("New WebSocket connection: {}", session_id);

    let (mut ws_tx, mut ws_rx) = socket.split();

    // Create a channel for sending messages to this client
    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();

    // Register the client
    state.register_client(session_id.clone(), tx).await;

    // Spawn a task to forward messages from the channel to the WebSocket
    let session_id_for_tx = session_id.clone();
    let tx_task = tokio::spawn(async move {
        while let Some(msg) = rx.recv().await {
            if let Err(e) = ws_tx.send(msg).await {
                error!(
                    "Failed to send message to client {}: {}",
                    session_id_for_tx, e
                );
                break;
            }
        }
    });

    // Handle incoming messages from the WebSocket
    let session_id_for_rx = session_id.clone();
    let state_for_rx = state.clone();
    while let Some(msg_result) = ws_rx.next().await {
        match msg_result {
            Ok(Message::Text(text)) => {
                debug!("Received message from {}: {}", session_id_for_rx, text);
                if let Err(e) = state_for_rx.handle_message(&session_id_for_rx, &text) {
                    error!("Failed to handle message: {}", e);
                }
            }
            Ok(Message::Binary(data)) => {
                debug!(
                    "Received binary message from {}: {} bytes",
                    session_id_for_rx,
                    data.len()
                );
                // Binary messages could be handled similarly if needed
            }
            Ok(Message::Close(_)) => {
                info!("Client {} closed connection", session_id_for_rx);
                break;
            }
            Err(e) => {
                error!("WebSocket error for {}: {}", session_id_for_rx, e);
                break;
            }
            _ => {}
        }
    }

    // Cleanup
    tx_task.abort();
    state.unregister_client(&session_id).await;
}

/// Start the WebSocket server
pub async fn start_server(
    bind_addr: &str,
    state: ServerState,
) -> Result<(SocketAddr, JoinHandle<Result<()>>)> {
    // Parse bind address
    let addr: SocketAddr = bind_addr.parse().context("Failed to parse bind address")?;

    // Create router
    let app = Router::new()
        .route("/ws", get(ws_handler))
        .with_state(state);

    // Start server
    let listener = tokio::net::TcpListener::bind(addr)
        .await
        .context("Failed to bind server")?;

    let actual_addr = listener
        .local_addr()
        .context("Failed to get local address")?;

    info!("WebSocket server listening on {}", actual_addr);

    // Spawn server task
    let handle =
        tokio::spawn(async move { axum::serve(listener, app).await.context("Server error") });

    Ok((actual_addr, handle))
}
