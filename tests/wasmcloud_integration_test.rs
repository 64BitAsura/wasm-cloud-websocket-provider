// Integration tests for wasmCloud WebSocket provider
// Tests basic provider functionality and wasmCloud integration patterns

use anyhow::Result;
use bytes::Bytes;
use std::collections::HashMap;
use std::sync::Arc;

use wasmcloud_provider_messaging_websocket::{BrokerMessage, WebSocketMessagingProvider};

/// Test provider initialization with default configuration
#[tokio::test]
async fn test_provider_initialization() -> Result<()> {
    let provider = WebSocketMessagingProvider::new();

    // Verify provider initializes successfully
    let sessions = provider.list_sessions().await;
    assert_eq!(sessions.len(), 0, "New provider should have no sessions");

    Ok(())
}

/// Test provider initialization from configuration map
#[tokio::test]
async fn test_provider_from_config() -> Result<()> {
    let mut config = HashMap::new();
    config.insert("MODE".to_string(), "client".to_string());
    config.insert("URI".to_string(), "ws://localhost:8080".to_string());
    config.insert("CONNECT_TIMEOUT_SEC".to_string(), "10".to_string());

    let provider = WebSocketMessagingProvider::from_config(config)?;

    // Verify provider was created successfully
    let sessions = provider.list_sessions().await;
    assert_eq!(sessions.len(), 0);

    Ok(())
}

/// Test message creation and structure
#[test]
fn test_broker_message_creation() {
    let message = BrokerMessage {
        subject: "test.message".to_string(),
        body: Bytes::from("Hello, wasmCloud!"),
        reply_to: Some("reply.channel".to_string()),
    };

    assert_eq!(message.subject, "test.message");
    assert_eq!(message.body, Bytes::from("Hello, wasmCloud!"));
    assert_eq!(message.reply_to, Some("reply.channel".to_string()));
}

/// Test provider shutdown
#[tokio::test]
async fn test_provider_shutdown() -> Result<()> {
    let provider = WebSocketMessagingProvider::new();

    // Shutdown should succeed even without any active connections
    provider.shutdown().await?;

    Ok(())
}

/// Test server mode configuration
#[tokio::test]
async fn test_server_mode_config() -> Result<()> {
    let mut config = HashMap::new();
    config.insert("MODE".to_string(), "server".to_string());
    config.insert("URI".to_string(), "127.0.0.1:0".to_string()); // Port 0 = random available port

    let mut provider = WebSocketMessagingProvider::from_config(config)?;
    provider.start_server_if_needed().await?;

    // Verify server is running
    let addr = provider.get_server_addr().await;
    assert!(addr.is_some(), "Server mode should have an address");

    // Verify no clients connected initially
    let clients = provider.list_ws_clients().await?;
    assert_eq!(clients.len(), 0, "No clients should be connected initially");

    // Clean up
    provider.shutdown().await?;

    Ok(())
}

/// Test concurrent provider access (wasmCloud pattern)
#[tokio::test]
async fn test_concurrent_provider_access() -> Result<()> {
    let provider = Arc::new(WebSocketMessagingProvider::new());

    // Simulate multiple components accessing the provider concurrently
    let mut handles = vec![];

    for i in 0..5 {
        let provider_clone = Arc::clone(&provider);
        let handle = tokio::spawn(async move {
            let sessions = provider_clone.list_sessions().await;
            (i, sessions.len())
        });
        handles.push(handle);
    }

    // Wait for all tasks to complete
    for handle in handles {
        let (_id, count) = handle.await?;
        assert_eq!(count, 0);
    }

    Ok(())
}

/// Test session listing across modes
#[tokio::test]
async fn test_session_listing() -> Result<()> {
    let provider = WebSocketMessagingProvider::new();

    // Test empty session list
    let sessions = provider.list_sessions().await;
    assert!(sessions.is_empty(), "New provider should have no sessions");

    Ok(())
}

/// Test configuration validation
#[tokio::test]
async fn test_invalid_config_handling() -> Result<()> {
    let mut config = HashMap::new();
    config.insert("MODE".to_string(), "invalid_mode".to_string());

    // Invalid mode should use default (client)
    let result = WebSocketMessagingProvider::from_config(config);

    // Provider creation should succeed with default fallback
    assert!(
        result.is_ok(),
        "Provider should handle invalid config gracefully"
    );

    Ok(())
}
