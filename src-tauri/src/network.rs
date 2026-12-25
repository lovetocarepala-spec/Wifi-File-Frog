use std::net::{IpAddr, Ipv4Addr};

/// Known hotspot gateway IPv4 addresses across all 5 supported platforms.
pub fn is_hotspot_ip(ip: Ipv4Addr) -> bool {
    let s = ip.to_string();
    s == "192.168.137.1" // Windows Mobile Hotspot
        || s == "10.42.0.1" // Linux NetworkManager hotspot
        || s == "192.168.2.1" // macOS Internet Sharing (bridge100)
        || s == "192.168.43.1" // Android Wi-Fi Hotspot
        || s == "172.20.10.1" // iOS Personal Hotspot
}

/// Detect all non-loopback IPv4 interfaces as (name, ip).
pub fn list_ipv4_interfaces() -> Vec<(String, Ipv4Addr)> {
    match local_ip_address::list_afinet_netifas() {
        Ok(ifaces) => ifaces
            .into_iter()
            .filter_map(|(name, addr)| match addr {
                IpAddr::V4(v4) if !v4.is_loopback() && !v4.is_link_local() && !v4.is_unspecified() => {
                    Some((name, v4))
                }
                _ => None,
            })
            .collect(),
        Err(_) => Vec::new(),
    }
}

/// Detect active non-loopback IPv4 address, prioritizing hotspot gateway interfaces.
pub fn detect_active_ip() -> Option<String> {
    let ifaces = list_ipv4_interfaces();

    // Priority 1: known macOS bridge100 interface
    for (name, ip) in &ifaces {
        if name == "bridge100" {
            return Some(ip.to_string());
        }
    }

    // Priority 2: known hotspot gateway IPs
    for (_, ip) in &ifaces {
        if is_hotspot_ip(*ip) {
            return Some(ip.to_string());
        }
    }

    // Priority 3: local-ip-address default route IP
    if let Ok(IpAddr::V4(v4)) = local_ip_address::local_ip() {
        if !v4.is_loopback() && !v4.is_link_local() {
            return Some(v4.to_string());
        }
    }

    // Priority 4: first private LAN IPv4
    for (_, ip) in &ifaces {
        if ip.is_private() {
            return Some(ip.to_string());
        }
    }

    ifaces.first().map(|(_, ip)| ip.to_string())
}

/// Check specifically if a hotspot gateway interface is currently up.
pub fn detect_hotspot_ip() -> Option<String> {
    let ifaces = list_ipv4_interfaces();
    for (name, ip) in &ifaces {
        if name == "bridge100" || is_hotspot_ip(*ip) {
            return Some(ip.to_string());
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recognizes_hotspot_gateways() {
        assert!(is_hotspot_ip(Ipv4Addr::new(192, 168, 137, 1)));
        assert!(is_hotspot_ip(Ipv4Addr::new(10, 42, 0, 1)));
        assert!(is_hotspot_ip(Ipv4Addr::new(192, 168, 43, 1)));
        assert!(is_hotspot_ip(Ipv4Addr::new(172, 20, 10, 1)));
        assert!(is_hotspot_ip(Ipv4Addr::new(192, 168, 2, 1)));
        assert!(!is_hotspot_ip(Ipv4Addr::new(192, 168, 1, 50)));
    }
}
