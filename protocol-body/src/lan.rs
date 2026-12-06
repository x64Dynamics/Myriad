use serde::{Deserialize, Serialize};
use std::net::{Ipv4Addr, SocketAddr, UdpSocket};
use std::time::{SystemTime, UNIX_EPOCH};
use tokio::sync::mpsc;

pub const LAN_MULTICAST_IP: Ipv4Addr = Ipv4Addr::new(224, 0, 2, 60);
pub const LAN_PORT: u16 = 4445;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LanWorldEntry {
    pub motd: String,
    pub address: String,
    pub port: u16,
    pub discovered_at_ms: u64,
}

pub fn format_lan_announcement(motd: &str, port: u16) -> String {
    format!("[MOTD]{}[/MOTD][AD]{}[/AD]", motd, port)
}

pub fn parse_lan_announcement(payload: &str, src_ip: &str, now_ms: u64) -> Option<LanWorldEntry> {
    let m_start = payload.find("[MOTD]")? + 6;
    let m_end = payload[m_start..].find("[/MOTD]")? + m_start;
    let motd = payload[m_start..m_end].trim().to_string();

    let a_start = payload.find("[AD]")? + 4;
    let a_end = payload[a_start..].find("[/AD]")? + a_start;
    let ad = payload[a_start..a_end].trim();

    let (address, port) = if let Some((host, port_str)) = ad.rsplit_once(':') {
        let port = port_str.parse::<u16>().ok()?;
        let clean_host = if host.is_empty() { src_ip } else { host };
        (format!("{}:{}", clean_host, port), port)
    } else {
        let port = ad.parse::<u16>().ok()?;
        (format!("{}:{}", src_ip, port), port)
    };

    Some(LanWorldEntry {
        motd,
        address,
        port,
        discovered_at_ms: now_ms,
    })
}

pub fn spawn_lan_listener(tx: mpsc::UnboundedSender<LanWorldEntry>) -> std::thread::JoinHandle<()> {
    std::thread::spawn(move || {
        let bind_addr: SocketAddr = ([0, 0, 0, 0], LAN_PORT).into();
        let Ok(sock) = UdpSocket::bind(bind_addr) else {
            // Port 4445 may already be bound on localhost by an external client; fail gracefully.
            return;
        };
        let _ = sock.join_multicast_v4(&LAN_MULTICAST_IP, &Ipv4Addr::UNSPECIFIED);
        let _ = sock.set_read_timeout(Some(std::time::Duration::from_millis(500)));

        let mut buf = [0u8; 2048];
        loop {
            if let Ok((len, src)) = sock.recv_from(&mut buf) {
                let text = String::from_utf8_lossy(&buf[..len]);
                let now = SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .map(|d| d.as_millis() as u64)
                    .unwrap_or(0);
                if let Some(entry) = parse_lan_announcement(&text, &src.ip().to_string(), now) {
                    if tx.send(entry).is_err() {
                        break;
                    }
                }
            } else if tx.is_closed() {
                break;
            }
        }
    })
}
