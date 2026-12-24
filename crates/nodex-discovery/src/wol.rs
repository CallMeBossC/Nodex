use std::net::{Ipv4Addr, SocketAddrV4, UdpSocket};

use anyhow::{anyhow, Context, Result};

pub fn parse_mac(mac_str: &str) -> Result<[u8; 6]> {
    let parts: Vec<&str> = mac_str
        .trim()
        .split([':', '-'])
        .filter(|s| !s.is_empty())
        .collect();
    if parts.len() != 6 {
        return Err(anyhow!("invalid MAC address format: {mac_str}"));
    }
    let mut out = [0u8; 6];
    for (i, part) in parts.iter().enumerate() {
        out[i] = u8::from_str_radix(part, 16)
            .with_context(|| format!("invalid hex byte '{part}' in MAC '{mac_str}'"))?;
    }
    Ok(out)
}

pub fn build_magic_packet(mac: [u8; 6]) -> [u8; 102] {
    let mut pkt = [0u8; 102];
    pkt[0..6].fill(0xFF);
    for i in 0..16 {
        let start = 6 + i * 6;
        pkt[start..start + 6].copy_from_slice(&mac);
    }
    pkt
}

pub fn send_wol(mac_str: &str, broadcast_addr: Option<Ipv4Addr>) -> Result<()> {
    let mac = parse_mac(mac_str)?;
    let packet = build_magic_packet(mac);
    let socket = UdpSocket::bind(SocketAddrV4::new(Ipv4Addr::UNSPECIFIED, 0))
        .context("bind UDP socket for WOL")?;
    socket
        .set_broadcast(true)
        .context("enable UDP broadcast for WOL")?;
    let target = SocketAddrV4::new(broadcast_addr.unwrap_or(Ipv4Addr::BROADCAST), 9);
    socket
        .send_to(&packet, target)
        .with_context(|| format!("send WOL packet to {target}"))?;
    Ok(())
}
