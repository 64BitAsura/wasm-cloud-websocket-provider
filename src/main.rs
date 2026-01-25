use anyhow::Result;

use wasmcloud_provider_messaging_websocket::WebSocketMessagingProvider;

#[tokio::main]
async fn main() -> Result<()> {
    // Run the provider using the SDK-based initialization
    WebSocketMessagingProvider::run().await?;
    
    eprintln!("WebSocket provider exiting");
    Ok(())
}
