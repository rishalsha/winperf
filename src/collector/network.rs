use std::collections::HashMap;
use std::ffi::CStr;
use std::fs;
use std::net::{Ipv4Addr, Ipv6Addr};
use std::path::Path;
use std::time::Instant;

use crate::model::{HistoryBuf, NetworkStats, HISTORY_LEN};
use crate::util::read_trimmed;

#[derive(Debug, Clone, Copy, Default)]
struct RawNetIo {
    rx_bytes: u64,
    rx_packets: u64,
    rx_errs: u64,
    rx_drop: u64,
    tx_bytes: u64,
    tx_packets: u64,
    tx_errs: u64,
    tx_drop: u64,
}

struct NetHistory {
    prev_io: Option<RawNetIo>,
    rx_history_kbps: HistoryBuf,
    tx_history_kbps: HistoryBuf,
}

impl NetHistory {
    fn new() -> Self {
        Self {
            prev_io: None,
            rx_history_kbps: HistoryBuf::new(HISTORY_LEN),
            tx_history_kbps: HistoryBuf::new(HISTORY_LEN),
        }
    }
}

pub struct NetworkCollector {
    prev_time: Option<Instant>,
    histories: HashMap<String, NetHistory>,
}

impl NetworkCollector {
    pub fn new() -> Self {
        let mut c = Self {
            prev_time: None,
            histories: HashMap::new(),
        };
        let now = Instant::now();
        for (iface, io) in read_proc_net_dev() {
            let mut h = NetHistory::new();
            h.prev_io = Some(io);
            c.histories.insert(iface, h);
        }
        c.prev_time = Some(now);
        c
    }

    pub fn sample(&mut self, now: Instant) -> Vec<NetworkStats> {
        let dt_secs = self
            .prev_time
            .map(|t| now.duration_since(t).as_secs_f64().max(0.05))
            .unwrap_or(1.0);
        self.prev_time = Some(now);

        let raw_map = read_proc_net_dev();
        let ip_map = read_interface_ips();

        let mut ifaces: Vec<String> = raw_map.keys().cloned().collect();
        ifaces.sort();

        let mut results = Vec::with_capacity(ifaces.len());
        for iface in ifaces {
            let curr = raw_map[&iface];
            let sys_dir = format!("/sys/class/net/{}", iface);
            let is_wifi = Path::new(&sys_dir).join("wireless").exists();
            let has_device_symlink = Path::new(&sys_dir).join("device").exists();
            let is_loopback = iface == "lo";
            let is_virtual = is_loopback
                || (!has_device_symlink
                    && !is_wifi
                    && (iface.starts_with("docker")
                        || iface.starts_with("veth")
                        || iface.starts_with("br-")
                        || iface.starts_with("virbr")
                        || iface.starts_with("tun")
                        || iface.starts_with("tap")
                        || iface.starts_with("wg")
                        || iface.starts_with("tailscale")));

            let kind_label = if is_loopback {
                "Loopback".to_string()
            } else if is_wifi {
                "Wi-Fi".to_string()
            } else if is_virtual {
                "Virtual".to_string()
            } else {
                "Ethernet".to_string()
            };

            let operstate = read_trimmed(&format!("{}/operstate", sys_dir)).unwrap_or_default();
            let is_up = operstate == "up" || (is_loopback && operstate == "unknown");

            let link_speed_mbps = read_trimmed(&format!("{}/speed", sys_dir))
                .and_then(|s| s.parse::<i64>().ok())
                .filter(|&v| v > 0)
                .map(|v| v as u64);

            let mac_address = read_trimmed(&format!("{}/address", sys_dir))
                .unwrap_or_else(|| "00:00:00:00:00:00".to_string());

            let entry = self
                .histories
                .entry(iface.clone())
                .or_insert_with(NetHistory::new);

            let (rx_bps, tx_bps, rx_pps, tx_pps) = match entry.prev_io {
                Some(prev) => {
                    let drx = curr.rx_bytes.saturating_sub(prev.rx_bytes) as f64;
                    let dtx = curr.tx_bytes.saturating_sub(prev.tx_bytes) as f64;
                    let drx_p = curr.rx_packets.saturating_sub(prev.rx_packets) as f64;
                    let dtx_p = curr.tx_packets.saturating_sub(prev.tx_packets) as f64;
                    (
                        drx / dt_secs,
                        dtx / dt_secs,
                        drx_p / dt_secs,
                        dtx_p / dt_secs,
                    )
                }
                None => (0.0, 0.0, 0.0, 0.0),
            };
            entry.prev_io = Some(curr);

            let rx_kbps = (rx_bps * 8.0) / 1000.0;
            let tx_kbps = (tx_bps * 8.0) / 1000.0;
            entry.rx_history_kbps.push(rx_kbps);
            entry.tx_history_kbps.push(tx_kbps);

            let (ipv4, ipv6) = ip_map.get(&iface).cloned().unwrap_or_default();

            results.push(NetworkStats {
                iface,
                kind_label,
                is_virtual,
                is_up,
                link_speed_mbps,
                mac_address,
                ipv4,
                ipv6,
                rx_bytes_sec: rx_bps,
                tx_bytes_sec: tx_bps,
                rx_packets_sec: rx_pps,
                tx_packets_sec: tx_pps,
                rx_errors: curr.rx_errs,
                tx_errors: curr.tx_errs,
                rx_drops: curr.rx_drop,
                tx_drops: curr.tx_drop,
                rx_history_kbps: entry.rx_history_kbps.clone(),
                tx_history_kbps: entry.tx_history_kbps.clone(),
            });
        }

        // Sort: active physical adapters first, then inactive physical, then virtual
        results.sort_by(|a, b| {
            a.is_virtual
                .cmp(&b.is_virtual)
                .then(b.is_up.cmp(&a.is_up))
                .then(a.iface.cmp(&b.iface))
        });

        results
    }
}

fn read_proc_net_dev() -> HashMap<String, RawNetIo> {
    let mut map = HashMap::new();
    let Ok(content) = fs::read_to_string("/proc/net/dev") else {
        return map;
    };
    for line in content.lines().skip(2) {
        let Some((iface_part, stats_part)) = line.split_once(':') else {
            continue;
        };
        let iface = iface_part.trim().to_string();
        let nums: Vec<u64> = stats_part
            .split_whitespace()
            .filter_map(|s| s.parse().ok())
            .collect();
        if nums.len() < 12 {
            continue;
        }
        map.insert(
            iface,
            RawNetIo {
                rx_bytes: nums[0],
                rx_packets: nums[1],
                rx_errs: nums[2],
                rx_drop: nums[3],
                tx_bytes: nums[8],
                tx_packets: nums[9],
                tx_errs: nums[10],
                tx_drop: nums[11],
            },
        );
    }
    map
}

fn read_interface_ips() -> HashMap<String, (Vec<String>, Vec<String>)> {
    let mut map: HashMap<String, (Vec<String>, Vec<String>)> = HashMap::new();
    let mut ifap: *mut libc::ifaddrs = std::ptr::null_mut();

    unsafe {
        if libc::getifaddrs(&mut ifap) != 0 || ifap.is_null() {
            return map;
        }
        let mut cur = ifap;
        while !cur.is_null() {
            let ifa = &*cur;
            if !ifa.ifa_name.is_null() && !ifa.ifa_addr.is_null() {
                let name = CStr::from_ptr(ifa.ifa_name).to_string_lossy().to_string();
                let family = (*ifa.ifa_addr).sa_family as i32;
                let entry = map.entry(name).or_default();

                if family == libc::AF_INET {
                    let sin = &*(ifa.ifa_addr as *const libc::sockaddr_in);
                    let ip = Ipv4Addr::from(u32::from_be(sin.sin_addr.s_addr)).to_string();
                    if !entry.0.contains(&ip) {
                        entry.0.push(ip);
                    }
                } else if family == libc::AF_INET6 {
                    let sin6 = &*(ifa.ifa_addr as *const libc::sockaddr_in6);
                    let ip = Ipv6Addr::from(sin6.sin6_addr.s6_addr).to_string();
                    if !entry.1.contains(&ip) {
                        entry.1.push(ip);
                    }
                }
            }
            cur = ifa.ifa_next;
        }
        libc::freeifaddrs(ifap);
    }

    map
}
