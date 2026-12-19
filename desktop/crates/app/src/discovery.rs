//! Finds Jellyfin servers on the LAN with Jellyfin's UDP discovery (port 7359).

use serde::Deserialize;
use std::net::UdpSocket;
use std::time::{Duration, Instant};

#[derive(Debug, Clone, Deserialize, PartialEq)]
#[serde(rename_all = "PascalCase")]
pub struct FoundServer {
    pub address: String,
    pub id: String,
    pub name: String,
}

/// Broadcasts a discovery request and collects replies for `wait`. Blocking; run off the UI thread.
pub fn discover(wait: Duration) -> Vec<FoundServer> {
    let Ok(sock) = UdpSocket::bind("0.0.0.0:0") else { return vec![] };
    let _ = sock.set_broadcast(true);
    let _ = sock.set_read_timeout(Some(Duration::from_millis(200)));
    if sock.send_to(b"who is JellyfinServer?", "255.255.255.255:7359").is_err() {
        return vec![];
    }
    let deadline = Instant::now() + wait;
    let mut found: Vec<FoundServer> = Vec::new();
    let mut buf = [0u8; 2048];
    while Instant::now() < deadline {
        if let Ok((n, _)) = sock.recv_from(&mut buf)
            && let Ok(s) = serde_json::from_slice::<FoundServer>(&buf[..n])
            && !found.iter().any(|f| f.id == s.id)
        {
            found.push(s);
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_reply() {
        let s: FoundServer = serde_json::from_str(
            r#"{"Address":"http://192.168.1.5:8096","Id":"abc","Name":"jellyfin","EndpointAddress":null}"#,
        )
        .unwrap();
        assert_eq!(s.address, "http://192.168.1.5:8096");
    }
}
