use super::*;
use std::io::{self, IsTerminal, Write};
use std::net::{IpAddr, Ipv4Addr};

pub fn interactive() -> bool {
    env::var_os("PILOTAV_SHOW").is_none()
}
fn input(label: &str) -> Result<String> {
    print!("{label} ");
    io::stdout().flush()?;
    let mut line = String::new();
    if io::stdin().read_line(&mut line)? == 0 {
        return Err("Input closed".into());
    }
    let value = line.trim();
    if value.eq_ignore_ascii_case("q") {
        return Err("Setup cancelled".into());
    }
    Ok(value.into())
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
fn default_host() -> SocketAddr {
    let mut folders = vec![PathBuf::from(setting("DATA", "pilotav-data"))];
    if let Ok(exe) = env::current_exe() {
        for dir in exe.ancestors().skip(1).take(3) {
            folders.push(dir.join("pilotav-data"))
        }
    }
    folders
        .iter()
        .find_map(|dir| {
            let v: Value =
                serde_json::from_slice(&std::fs::read(dir.join("network.json")).ok()?).ok()?;
            let mut addr: SocketAddr = v["bind"].as_str()?.parse().ok()?;
            if addr.ip().is_unspecified() {
                addr.set_ip(Ipv4Addr::LOCALHOST.into())
            }
            // Never suggest a remote machine just because a config was copied here.
            std::net::UdpSocket::bind((addr.ip(), 0)).ok()?;
            Some(addr)
        })
        .unwrap_or_else(|| ([127, 0, 0, 1], 8731).into())
}
async fn probe(host: SocketAddr) -> Result<()> {
    let stream = TcpStream::connect(host).await?;
    let (mut sender, conn) =
        hyper::client::conn::http1::handshake(hyper_util::rt::TokioIo::new(stream)).await?;
    tokio::spawn(async move {
        let _ = conn.await;
    });
    let response = sender
        .send_request(
            Request::get("/")
                .header("host", host.to_string())
                .body(Full::new(Bytes::new()))?,
        )
        .await?;
    let body = http_body_util::Limited::new(response.into_body(), 512 * 1024)
        .collect()
        .await?
        .to_bytes();
    if !String::from_utf8_lossy(&body).contains("id=\"mediaDevices\"") {
        return Err("The server does not appear to be a compatible PilotAV Show Engine".into());
    }
    Ok(())
}
pub async fn host() -> Result<SocketAddr> {
    let mut default = setting("SHOW", &default_host().to_string());
    if !interactive() {
        return address(&default)
            .ok_or_else(|| "Check PILOTAV_SHOW. Use an IP address and port.".into());
    }
    println!(
        "\n  1 / 2   Find the Show Engine\n  Paste the console URL or type its IP address. Enter accepts the default."
    );
    loop {
        let s = input(&format!("  Show Engine [{default}] >"))?;
        let Some(addr) = address(if s.is_empty() { &default } else { &s }) else {
            println!("  Try an IP like 192.0.2.42 or an address like 192.0.2.42:8731.");
            continue;
        };
        default = addr.to_string();
        match timeout(Duration::from_secs(3), probe(addr)).await {
            Ok(Ok(())) => {
                println!("  Connected to PilotAV at {addr}");
                return Ok(addr);
            }
            Ok(Err(e)) => println!("  Cannot reach PilotAV at {addr}. {e}"),
            Err(_) => println!("  Timed out reaching {addr}."),
        }
        println!(
            "  Check that Show Engine is running and use the address shown on its Playback tab."
        );
    }
}
pub fn open(url: &str) {
    let launcher = if cfg!(windows) {
        "explorer.exe"
    } else if cfg!(target_os = "macos") {
        "open"
    } else {
        "xdg-open"
    };
    if std::process::Command::new(launcher)
        .arg(url)
        .spawn()
        .is_err()
    {
        println!("  Open this link manually in Chrome or Edge.")
    }
}
pub fn adapter() -> Result<String> {
    if let Ok(mode) = env::var("PILOTAV_VIDEO_OUT") {
        return Ok(mode);
    }
    if !interactive() {
        return Ok(String::new());
    }
    println!(
        "\n  2 / 2   Video output\n  1   Display only (windowed or fullscreen)\n  2   Display + virtual camera\n  3   Display + OMT\n  4   Display + SRT\n  Additional outputs need separate drivers or runtimes."
    );
    loop {
        match input("  Choose [1] >")?.to_lowercase().as_str() {
            "" | "1" | "display" => return Ok(String::new()),
            "2" | "camera" => return Ok("camera".into()),
            "3" | "omt" => return Ok("omt".into()),
            s if s == "4" || s.starts_with("srt:") => {
                let dest = if s == "4" {
                    input("  SRT receiver IP:port >")?
                } else {
                    s[4..].into()
                };
                if let Ok(addr) = dest.parse::<SocketAddr>()
                    && addr.port() != 0
                {
                    return Ok(format!("srt:{addr}"));
                }
                println!("  Enter a receiver IP and port, for example 192.0.2.50:9000.")
            }
            _ => println!("  Choose 1, 2, 3 or 4."),
        }
    }
}
pub fn finish(e: &str) {
    eprintln!("\n  Playback stopped. {e}");
    if interactive() && io::stdin().is_terminal() {
        let _ = input("  Press Enter to close.");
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
