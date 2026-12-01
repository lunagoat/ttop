use std::collections::HashMap;
use std::ffi::CStr;
use std::fs;
use std::net::{Ipv4Addr, Ipv6Addr};
use std::path::Path;
use std::time::Instant;

use crate::util::RingBuffer;

#[derive(Clone, Debug)]
struct NetSample {
    rx_bytes: u64,
    tx_bytes: u64,
}

#[derive(Clone, Debug)]
pub struct NetworkInterfaceMetrics {
    pub name: String,
    pub display_label: String,
    pub conn_type: String,
    pub is_up: bool,
    pub ipv4: String,
    pub ipv6: String,
    pub rx_bytes_sec: f64,
    pub tx_bytes_sec: f64,
    pub total_rx_bytes: u64,
    pub total_tx_bytes: u64,
    pub rx_history: RingBuffer,
    pub tx_history: RingBuffer,
}

pub struct NetworkCollector {
    prev: HashMap<String, NetSample>,
    last_time: Instant,
    pub interfaces: Vec<NetworkInterfaceMetrics>,
    pub total_rx_bytes_sec: f64,
    pub total_tx_bytes_sec: f64,
}

impl NetworkCollector {
    pub fn new() -> Self {
        let mut c = Self {
            prev: HashMap::new(),
            last_time: Instant::now(),
            interfaces: Vec::new(),
            total_rx_bytes_sec: 0.0,
            total_tx_bytes_sec: 0.0,
        };
        c.update();
        c
    }

    pub fn update(&mut self) {
        let now = Instant::now();
        let dt = now.duration_since(self.last_time).as_secs_f64().max(0.05);
        self.last_time = now;

        let Ok(content) = fs::read_to_string("/proc/net/dev") else {
            return;
        };

        let ips = read_interface_ips();
        let mut current: HashMap<String, NetSample> = HashMap::new();

        for line in content.lines().skip(2) {
            let Some((iface_raw, rest)) = line.split_once(':') else {
                continue;
            };
            let name = iface_raw.trim().to_string();
            if name == "lo" || name.starts_with("veth") || name.starts_with("ipv6leak") {
                continue;
            }
            let fields: Vec<&str> = rest.split_whitespace().collect();
            if fields.len() < 10 {
                continue;
            }
            let rx_bytes = fields[0].parse::<u64>().unwrap_or(0);
            let tx_bytes = fields[8].parse::<u64>().unwrap_or(0);
            current.insert(name, NetSample { rx_bytes, tx_bytes });
        }

        // Ensure all discovered interfaces exist in self.interfaces
        let mut names: Vec<String> = current.keys().cloned().collect();
        names.sort_by(|a, b| iface_rank(a).cmp(&iface_rank(b)).then(a.cmp(b)));

        for name in &names {
            if !self.interfaces.iter().any(|i| i.name == *name) {
                let (conn_type, display_label) = classify_interface(name);
                self.interfaces.push(NetworkInterfaceMetrics {
                    name: name.clone(),
                    display_label,
                    conn_type,
                    is_up: false,
                    ipv4: String::from("—"),
                    ipv6: String::from("—"),
                    rx_bytes_sec: 0.0,
                    tx_bytes_sec: 0.0,
                    total_rx_bytes: 0,
                    total_tx_bytes: 0,
                    rx_history: RingBuffer::new(60),
                    tx_history: RingBuffer::new(60),
                });
            }
        }
        self.interfaces.retain(|i| current.contains_key(&i.name));

        let mut total_rx = 0.0;
        let mut total_tx = 0.0;

        for iface in &mut self.interfaces {
            let oper = fs::read_to_string(format!("/sys/class/net/{}/operstate", iface.name))
                .unwrap_or_default();
            let oper = oper.trim();
            let (v4, v6) = ips
                .get(&iface.name)
                .cloned()
                .unwrap_or_else(|| (String::from("—"), String::from("—")));
            iface.ipv4 = v4;
            iface.ipv6 = v6;
            iface.is_up = oper == "up" || (oper == "unknown" && iface.ipv4 != "—");

            if let Some(cur) = current.get(&iface.name) {
                iface.total_rx_bytes = cur.rx_bytes;
                iface.total_tx_bytes = cur.tx_bytes;
                if let Some(prev) = self.prev.get(&iface.name) {
                    let drx = cur.rx_bytes.saturating_sub(prev.rx_bytes) as f64 / dt;
                    let dtx = cur.tx_bytes.saturating_sub(prev.tx_bytes) as f64 / dt;
                    iface.rx_bytes_sec = drx;
                    iface.tx_bytes_sec = dtx;
                    iface.rx_history.push(drx * 8.0); // store bits/sec for graph
                    iface.tx_history.push(dtx * 8.0);

                    // Avoid double-counting VPN tunnels in global header sum
                    if iface.conn_type == "Wi-Fi" || iface.conn_type == "Ethernet" {
                        total_rx += drx;
                        total_tx += dtx;
                    }
                }
            }
        }

        // Sort active interfaces to the top
        self.interfaces.sort_by(|a, b| {
            b.is_up
                .cmp(&a.is_up)
                .then(iface_rank(&a.name).cmp(&iface_rank(&b.name)))
                .then(a.name.cmp(&b.name))
        });

        self.total_rx_bytes_sec = total_rx;
        self.total_tx_bytes_sec = total_tx;
        self.prev = current;
    }
}

fn iface_rank(name: &str) -> u8 {
    if name.starts_with("wl") {
        0
    } else if name.starts_with("en") || name.starts_with("eth") {
        1
    } else if name.starts_with("tailscale") || name.starts_with("wg") || name.starts_with("proton") || name.starts_with("tun") {
        2
    } else {
        3
    }
}

fn classify_interface(name: &str) -> (String, String) {
    let wireless = Path::new("/sys/class/net").join(name).join("wireless");
    if wireless.exists() || name.starts_with("wl") {
        ("Wi-Fi".to_string(), format!("Wi-Fi ({})", name))
    } else if name.starts_with("en") || name.starts_with("eth") {
        ("Ethernet".to_string(), format!("Ethernet ({})", name))
    } else if name.starts_with("tailscale") || name.starts_with("proton") || name.starts_with("wg") || name.starts_with("tun") {
        ("VPN / Tunnel".to_string(), format!("VPN ({})", name))
    } else if name.starts_with("docker") || name.starts_with("br-") || name.starts_with("virbr") {
        ("Bridge".to_string(), format!("Bridge ({})", name))
    } else {
        ("Network".to_string(), name.to_string())
    }
}

fn read_interface_ips() -> HashMap<String, (String, String)> {
    let mut map: HashMap<String, (String, String)> = HashMap::new();
    unsafe {
        let mut ifap: *mut libc::ifaddrs = std::ptr::null_mut();
        if libc::getifaddrs(&mut ifap) != 0 {
            return map;
        }
        let mut cur = ifap;
        while !cur.is_null() {
            let ifa = &*cur;
            if !ifa.ifa_name.is_null() && !ifa.ifa_addr.is_null() {
                if let Ok(name) = CStr::from_ptr(ifa.ifa_name).to_str() {
                    let family = (*ifa.ifa_addr).sa_family as i32;
                    let entry = map
                        .entry(name.to_string())
                        .or_insert_with(|| (String::from("—"), String::from("—")));
                    if family == libc::AF_INET {
                        let sin = &*(ifa.ifa_addr as *const libc::sockaddr_in);
                        let ip = Ipv4Addr::from(u32::from_be(sin.sin_addr.s_addr));
                        if entry.0 == "—" {
                            entry.0 = ip.to_string();
                        }
                    } else if family == libc::AF_INET6 {
                        let sin6 = &*(ifa.ifa_addr as *const libc::sockaddr_in6);
                        let ip = Ipv6Addr::from(sin6.sin6_addr.s6_addr);
                        // Prefer non-link-local if available, fallback to link-local
                        if entry.1 == "—" || !ip.is_unicast_link_local() {
                            entry.1 = ip.to_string();
                        }
                    }
                }
            }
            cur = ifa.ifa_next;
        }
        libc::freeifaddrs(ifap);
    }
    map
}
