use pilotav_lighting::Result;
use serde::Deserialize;
use socket2::SockRef;
use std::{
    env, fs, io,
    net::{Ipv4Addr, UdpSocket},
    path::Path,
};

#[derive(Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct Settings {
    bind: Option<String>,
    interface: Option<Ipv4Addr>,
    subnet: Option<String>,
    destination: Option<String>,
    protocol: Option<String>,
    priority: Option<u8>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Destination {
    Disabled,
    Unicast(Ipv4Addr),
    Multicast,
}
impl Destination {
    pub fn address(self, universe: u16) -> Option<Ipv4Addr> {
        match self {
            Self::Disabled => None,
            Self::Unicast(ip) => Some(ip),
            Self::Multicast => {
                let [high, low] = universe.to_be_bytes();
                Some(Ipv4Addr::new(239, 255, high, low))
            }
        }
    }
    pub fn label(self) -> Option<String> {
        match self {
            Self::Disabled => None,
            Self::Unicast(ip) => Some(ip.to_string()),
            Self::Multicast => Some("multicast".to_owned()),
        }
    }
}
pub struct Network {
    pub bind: String,
    pub interface: Ipv4Addr,
    pub subnet: Option<String>,
    pub dest: Destination,
    pub art: bool,
    pub priority: u8,
}
fn check_subnet(ip: Ipv4Addr, subnet: &str) -> Result<()> {
    let (base, prefix) = subnet
        .split_once('/')
        .ok_or("Expected IPv4 subnet in CIDR notation")?;
    let base = base
        .parse::<Ipv4Addr>()
        .map_err(|_| "Invalid lighting network")?;
    let prefix = prefix
        .parse::<u32>()
        .ok()
        .filter(|n| *n <= 32)
        .ok_or("Invalid IPv4 prefix")?;
    let mask = u32::MAX.checked_shl(32 - prefix).unwrap_or(0);
    if u32::from(ip) & mask != u32::from(base) {
        return Err(format!(
            "Interface {ip} is outside {subnet} or the network address is not canonical"
        ));
    }
    Ok(())
}
impl Network {
    pub fn load(dir: &Path) -> Result<Self> {
        let path = dir.join("network.json");
        let settings = match fs::read_to_string(&path) {
            Ok(text) => serde_json::from_str(text.trim_start_matches('\u{feff}'))
                .map_err(|e| format!("{}: {e}", path.display()))?,
            Err(e) if e.kind() == io::ErrorKind::NotFound => Settings::default(),
            Err(e) => return Err(format!("{}: {e}", path.display())),
        };
        Self::configure(settings, |k| env::var(format!("PILOTAV_{k}")).ok())
    }
    fn configure(s: Settings, env: impl Fn(&str) -> Option<String>) -> Result<Self> {
        let interface = match env("INTERFACE") {
            Some(v) => v
                .parse()
                .map_err(|_| "Invalid PILOTAV_INTERFACE IPv4 address")?,
            None => s.interface.unwrap_or(Ipv4Addr::UNSPECIFIED),
        };
        let subnet = env("SUBNET").or(s.subnet).filter(|s| !s.is_empty());
        if let Some(net) = &subnet {
            check_subnet(interface, net)?
        }
        let art = match env("PROTOCOL").or(s.protocol).as_deref().unwrap_or("sacn") {
            "artnet" => true,
            "sacn" => false,
            _ => return Err("Expected sacn or artnet".into()),
        };
        let dest = match env("DEST").or(s.destination).as_deref() {
            None | Some("" | "off") => Destination::Disabled,
            Some("multicast") => {
                if art || interface.is_unspecified() {
                    return Err(
                        "Multicast requires sACN and an explicit local IPv4 interface".into(),
                    );
                }
                Destination::Multicast
            }
            Some(addr) => {
                let ip = addr
                    .parse::<Ipv4Addr>()
                    .map_err(|_| "Expected destination IPv4 address, multicast or off")?;
                if ip.is_multicast() || ip.is_unspecified() || ip.is_broadcast() {
                    return Err(
                        "Use multicast for per-universe sACN or specify a unicast receiver".into(),
                    );
                }
                Destination::Unicast(ip)
            }
        };
        let priority = match env("PRIORITY") {
            Some(v) => v.parse().map_err(|_| "Invalid priority")?,
            None => s.priority.unwrap_or(100),
        };
        if priority > 200 {
            return Err("Priority must be 0–200".into());
        }
        Ok(Self {
            bind: env("BIND")
                .or(s.bind)
                .unwrap_or_else(|| "127.0.0.1:8731".into()),
            interface,
            subnet,
            art,
            dest,
            priority,
        })
    }
    pub fn socket(&self) -> io::Result<UdpSocket> {
        let udp = UdpSocket::bind((self.interface, 0))?;
        if self.dest == Destination::Multicast {
            // Binding the source address alone does not select multicast egress.
            let sock = SockRef::from(&udp);
            sock.set_multicast_if_v4(&self.interface)?;
            if sock.multicast_if_v4()? != self.interface {
                return Err(io::Error::other("Multicast interface mismatch"));
            }
            udp.set_multicast_ttl_v4(1)?;
        }
        udp.set_nonblocking(true)?;
        Ok(udp)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn universe_addresses() {
        for (u, ip) in [
            (1, "239.255.0.1"),
            (255, "239.255.0.255"),
            (256, "239.255.1.0"),
            (63999, "239.255.249.255"),
        ] {
            assert_eq!(Destination::Multicast.address(u).unwrap().to_string(), ip)
        }
    }
    #[test]
    fn interface_required_and_checked() {
        let config = || {
            serde_json::from_str(
                r#"{"interface":"192.0.2.10","subnet":"192.0.2.0/24","destination":"multicast"}"#,
            )
            .unwrap()
        };
        assert!(
            Network::configure(config(), |k| (k == "INTERFACE")
                .then(|| "198.51.100.2".into()))
            .is_err()
        );
        assert!(
            Network::configure(config(), |k| (k == "PROTOCOL").then(|| "artnet".into())).is_err()
        );
        assert!(
            Network::configure(Settings::default(), |k| (k == "DEST")
                .then(|| "multicast".into()))
            .is_err()
        );
        let local = Network::configure(config(), |k| match k {
            "INTERFACE" => Some("127.0.0.1".into()),
            "SUBNET" => Some("127.0.0.0/8".into()),
            _ => None,
        })
        .unwrap();
        let socket = local.socket().unwrap();
        assert_eq!(
            SockRef::from(&socket).multicast_if_v4().unwrap(),
            Ipv4Addr::LOCALHOST
        );
        assert_eq!(socket.multicast_ttl_v4().unwrap(), 1);
    }
}
