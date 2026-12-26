use std::env;
use std::error::Error;

use morse_server::{Timing, app};
use tokio::net::TcpListener;

const DEFAULT_ADDRESS: &str = "0.0.0.0:7373";

#[tokio::main]
async fn main() -> Result<(), Box<dyn Error>> {
    let address = env::args().nth(1).unwrap_or_else(|| DEFAULT_ADDRESS.into());
    let listener = TcpListener::bind(&address).await?;
    println!("Relaying Morse on ws://{}/ws", listener.local_addr()?);
    tokio::select! {
        result = axum::serve(listener, app(Timing::default())) => result?,
        result = tokio::signal::ctrl_c() => result?,
    }
    Ok(())
}
