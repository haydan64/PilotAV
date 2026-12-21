use super::*;
use std::io::{self, IsTerminal};
use std::net::IpAddr;

pub fn interactive() -> bool {
    env::var_os("PILOTAV_SHOW").is_none()
}
pub fn address(value: &str) -> Option<SocketAddr> {
    let s = value.trim();
    let s = s
        .strip_prefix("http://")
        .unwrap_or(s)
        .split(['/', '#', '?'])
        .next()?;
    if s.eq_ignore_ascii_case("localhost") {
        return Some(([127, 0, 0, 1], 8731).into());
    }
    let ip = if let Some(port) = s.strip_prefix("localhost:") {
        SocketAddr::from(([127, 0, 0, 1], port.parse().ok()?))
    } else if let Ok(ip) = s.parse::<IpAddr>() {
        SocketAddr::new(ip, 8731)
    } else {
        s.parse().ok()?
    };
    (ip.port() != 0 && !ip.ip().is_unspecified() && !ip.ip().is_multicast()).then_some(ip)
}
pub async fn host() -> Result<SocketAddr> {
    if let Ok(host) = env::var("PILOTAV_SHOW") {
        return address(&host).ok_or_else(|| "Invalid Show Engine address".into());
    }
    let bind = if cfg!(debug_assertions) && env::var_os("PILOTAV_TEST_LOOPBACK").is_some() {
        "127.0.0.1:8734"
    } else {
        "0.0.0.0:8734"
    };
    let socket = tokio::net::UdpSocket::bind(bind).await?;
    println!(
        "  Available for pairing. In Show Engine open Playback and select Connect computer.\n  Enter this computer's AV network IP there. Waiting on UDP 8734."
    );
    loop {
        let mut buf = [0; 64];
        let (size, from) = socket.recv_from(&mut buf).await?;
        if let Ok(text) = std::str::from_utf8(&buf[..size])
            && let Some(s) = text.strip_prefix("PilotAV/1 invite ")
            && let Ok(port) = s.parse::<u16>()
            && port != 0
        {
            return Ok(SocketAddr::new(from.ip(), port));
        }
    }
}
pub fn finish(e: &str) {
    eprintln!("  Playback stopped. {e}");
    if interactive() && io::stdin().is_terminal() {
        println!("Press Enter to close.");
        let _ = io::stdin().read_line(&mut String::new());
    }
}
#[test]
fn accepts_console_links() {
    for s in [
        "192.0.2.42",
        "http://192.0.2.42:8731/#Playback",
        " 192.0.2.42:8731 ",
    ] {
        assert_eq!(address(s).unwrap().to_string(), "192.0.2.42:8731")
    }
    for s in ["", "https://192.0.2.42", "192.0.2.42:0", "bad"] {
        assert!(address(s).is_none())
    }
}
