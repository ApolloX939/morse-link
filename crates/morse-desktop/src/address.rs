//! The server's address, as typed by the user.

use tokio_tungstenite::tungstenite::http::Uri;

const DEFAULT_PORT: u16 = 7373;

/// Completes an address into a WebSocket URL, or returns `None` if it can't be one.
pub fn server_url(input: &str) -> Option<String> {
    let text = input.trim();
    let is_bare = !text.contains("://");
    let full = if is_bare {
        format!("ws://{text}")
    } else {
        text.to_owned()
    };
    let uri: Uri = full.parse().ok()?;
    let scheme = uri.scheme_str().filter(|s| ["ws", "wss"].contains(s))?;
    let authority = uri.authority()?;
    let host = Some(authority.host()).filter(|h| !h.is_empty())?;
    // The port reads as missing if it is not a valid number.
    let after_host = authority.as_str().strip_prefix(host)?;
    let port = match authority.port_u16() {
        Some(port) => format!(":{port}"),
        None if !after_host.is_empty() => return None,
        None if is_bare => format!(":{DEFAULT_PORT}"),
        None => String::new(),
    };
    let path = Some(uri.path()).filter(|p| !["", "/"].contains(p));
    Some(format!("{scheme}://{host}{port}{}", path.unwrap_or("/ws")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn completes_what_was_typed() {
        for (input, url) in [
            (" 192.168.1.5 ", "ws://192.168.1.5:7373/ws"),
            ("192.168.1.5:9000", "ws://192.168.1.5:9000/ws"),
            ("[::1]", "ws://[::1]:7373/ws"),
            ("ws://pi.local/", "ws://pi.local/ws"),
            ("wss://example.com/morse", "wss://example.com/morse"),
        ] {
            assert_eq!(server_url(input).as_deref(), Some(url), "{input}");
        }
    }

    #[test]
    fn rejects_what_can_not_be_a_server() {
        for input in [
            "",
            "  ",
            "http://example.com",
            "two words",
            "ws://",
            "host:99999",
            "host:x",
            "me@host",
        ] {
            assert_eq!(server_url(input), None, "{input}");
        }
    }
}
