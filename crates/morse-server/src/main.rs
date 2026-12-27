//! Usage:
//!   morse-server [ADDRESS] [KEY_FILE]   run the relay
//!   morse-server keygen [KEY_FILE]      create a key and print its public half

use std::env;
use std::error::Error;
use std::fs::{self, OpenOptions};
use std::io::{ErrorKind, Write};

use morse_core::secure::PrivateKey;
use morse_server::{Timing, app};
use tokio::net::TcpListener;

const DEFAULT_ADDRESS: &str = "0.0.0.0:7373";
const DEFAULT_KEY_FILE: &str = "server.key";

#[tokio::main]
async fn main() -> Result<(), Box<dyn Error>> {
    let mut arguments = env::args().skip(1);
    let first = arguments.next().unwrap_or_else(|| DEFAULT_ADDRESS.into());
    let key_file = arguments.next().unwrap_or_else(|| DEFAULT_KEY_FILE.into());
    if first == "keygen" {
        keygen(&key_file)
    } else {
        run(&first, &key_file).await
    }
}

fn keygen(key_file: &str) -> Result<(), Box<dyn Error>> {
    let key = PrivateKey::generate();
    let mut options = OpenOptions::new();
    // Replacing a key would lock out every app built with the old one.
    options.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let mut file = options
        .open(key_file)
        .map_err(|e| format!("can't create {key_file}: {e}"))?;
    writeln!(file, "{}", key.to_hex())?;
    println!("{}", key.public());
    Ok(())
}

async fn run(address: &str, key_file: &str) -> Result<(), Box<dyn Error>> {
    let key = load_key(key_file)?;
    let public = key.public();
    let listener = TcpListener::bind(address).await?;
    println!("Relaying Morse on ws://{}/ws", listener.local_addr()?);
    println!("Public key: {public}");
    tokio::select! {
        result = axum::serve(listener, app(Timing::default(), key)) => result?,
        result = tokio::signal::ctrl_c() => result?,
    }
    Ok(())
}

fn load_key(key_file: &str) -> Result<PrivateKey, String> {
    let text = fs::read_to_string(key_file).map_err(|e| match e.kind() {
        ErrorKind::NotFound => {
            format!("{key_file} does not exist. Create it with: morse-server keygen {key_file}")
        }
        _ => format!("can't read {key_file}: {e}"),
    })?;
    PrivateKey::from_hex(&text).map_err(|e| format!("{key_file}: {e}"))
}
