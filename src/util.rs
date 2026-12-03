pub fn format_bytes_iec(bytes: u64) -> String {
    const KIB: f64 = 1024.0;
    const MIB: f64 = KIB * 1024.0;
    const GIB: f64 = MIB * 1024.0;
    const TIB: f64 = GIB * 1024.0;
    let b = bytes as f64;
    if b >= TIB {
        format!("{:.1} TiB", b / TIB)
    } else if b >= GIB {
        format!("{:.1} GiB", b / GIB)
    } else if b >= MIB {
        format!("{:.1} MiB", b / MIB)
    } else if b >= KIB {
        format!("{:.0} KiB", b / KIB)
    } else {
        format!("{} B", bytes)
    }
}

pub fn format_bytes_si(bytes: u64) -> String {
    const KB: f64 = 1000.0;
    const MB: f64 = KB * 1000.0;
    const GB: f64 = MB * 1000.0;
    const TB: f64 = GB * 1000.0;
    let b = bytes as f64;
    if b >= TB {
        format!("{:.1} TB", b / TB)
    } else if b >= GB {
        format!("{:.0} GB", b / GB)
    } else if b >= MB {
        format!("{:.1} MB", b / MB)
    } else if b >= KB {
        format!("{:.0} KB", b / KB)
    } else {
        format!("{} B", bytes)
    }
}

pub fn format_rate_bytes(bytes_per_sec: f64) -> String {
    const KB: f64 = 1024.0;
    const MB: f64 = KB * 1024.0;
    const GB: f64 = MB * 1024.0;
    if bytes_per_sec >= GB {
        format!("{:.1} GB/s", bytes_per_sec / GB)
    } else if bytes_per_sec >= MB {
        format!("{:.1} MB/s", bytes_per_sec / MB)
    } else if bytes_per_sec >= KB {
        format!("{:.0} KB/s", bytes_per_sec / KB)
    } else {
        format!("{:.0} B/s", bytes_per_sec)
    }
}

pub fn format_rate_bits_from_kbps(kbps: f64) -> String {
    if kbps >= 1_000_000.0 {
        format!("{:.2} Gbps", kbps / 1_000_000.0)
    } else if kbps >= 1_000.0 {
        format!("{:.1} Mbps", kbps / 1_000.0)
    } else {
        format!("{:.0} Kbps", kbps)
    }
}

/// Returns a Windows Task Manager-like clean Y-axis ceiling for network (in Kbps).
pub fn nice_net_ceiling_kbps(max_kbps: f64) -> f64 {
    let steps = [
        100.0,
        500.0,
        1_000.0,
        5_000.0,
        10_000.0,
        50_000.0,
        100_000.0,
        500_000.0,
        1_000_000.0,
        2_500_000.0,
        10_000_000.0,
    ];
    for &s in &steps {
        if max_kbps <= s * 0.92 {
            return s;
        }
    }
    (max_kbps * 1.15).max(100.0)
}

/// Returns a Windows Task Manager-like clean Y-axis ceiling for disk transfer (in bytes/s).
pub fn nice_disk_ceiling_bytes(max_bytes: f64) -> f64 {
    const KB: f64 = 1024.0;
    const MB: f64 = KB * 1024.0;
    const GB: f64 = MB * 1024.0;
    let steps = [
        100.0 * KB,
        500.0 * KB,
        1.0 * MB,
        5.0 * MB,
        10.0 * MB,
        50.0 * MB,
        100.0 * MB,
        500.0 * MB,
        1.0 * GB,
        5.0 * GB,
        10.0 * GB,
    ];
    for &s in &steps {
        if max_bytes <= s * 0.92 {
            return s;
        }
    }
    (max_bytes * 1.15).max(100.0 * KB)
}

pub fn format_uptime(secs: u64) -> String {
    let days = secs / 86400;
    let hours = (secs % 86400) / 3600;
    let mins = (secs % 3600) / 60;
    let s = secs % 60;
    format!("{}:{:02}:{:02}:{:02}", days, hours, mins, s)
}

pub fn format_ghz(mhz: f64) -> String {
    format!("{:.2} GHz", mhz / 1000.0)
}

pub fn read_trimmed(path: &str) -> Option<String> {
    std::fs::read_to_string(path)
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
}
