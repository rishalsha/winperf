use std::collections::{HashMap, HashSet};
use std::ffi::CString;
use std::fs;
use std::path::Path;
use std::time::Instant;

use crate::model::{DiskStats, HistoryBuf, HISTORY_LEN};
use crate::util::read_trimmed;

#[derive(Debug, Clone, Copy, Default)]
struct RawDiskIo {
    reads_completed: u64,
    sectors_read: u64,
    read_ms: u64,
    writes_completed: u64,
    sectors_written: u64,
    write_ms: u64,
    io_ms: u64,
}

struct DiskHistory {
    prev_io: Option<RawDiskIo>,
    active_history: HistoryBuf,
    read_history: HistoryBuf,
    write_history: HistoryBuf,
}

impl DiskHistory {
    fn new() -> Self {
        Self {
            prev_io: None,
            active_history: HistoryBuf::new(HISTORY_LEN),
            read_history: HistoryBuf::new(HISTORY_LEN),
            write_history: HistoryBuf::new(HISTORY_LEN),
        }
    }
}

struct StaticDiskMeta {
    id: String,
    model: String,
    media_type: String,
    is_virtual: bool,
    capacity_bytes: u64,
    formatted_bytes: u64,
    used_bytes: u64,
    mount_points: Vec<String>,
    is_system_disk: bool,
    has_swap: bool,
}

pub struct DiskCollector {
    prev_time: Option<Instant>,
    histories: HashMap<String, DiskHistory>,
}

impl DiskCollector {
    pub fn new() -> Self {
        let mut c = Self {
            prev_time: None,
            histories: HashMap::new(),
        };
        // Prime initial IO counters
        let now = Instant::now();
        let io_map = read_proc_diskstats();
        for (dev, io) in io_map {
            let mut h = DiskHistory::new();
            h.prev_io = Some(io);
            c.histories.insert(dev, h);
        }
        c.prev_time = Some(now);
        c
    }

    pub fn sample(&mut self, now: Instant) -> Vec<DiskStats> {
        let dt_secs = self
            .prev_time
            .map(|t| now.duration_since(t).as_secs_f64().max(0.05))
            .unwrap_or(1.0);
        let dt_ms = dt_secs * 1000.0;
        self.prev_time = Some(now);

        let io_map = read_proc_diskstats();
        let metas = discover_disks();

        let mut result = Vec::with_capacity(metas.len());
        let mut phys_idx = 0usize;
        let mut virt_idx = 0usize;

        for meta in metas {
            let display_idx = if meta.is_virtual {
                let i = 100 + virt_idx;
                virt_idx += 1;
                i
            } else {
                let i = phys_idx;
                phys_idx += 1;
                i
            };

            let curr = io_map.get(&meta.id).copied().unwrap_or_default();
            let entry = self
                .histories
                .entry(meta.id.clone())
                .or_insert_with(DiskHistory::new);

            let (active_pct, avg_resp_ms, read_bps, write_bps) = match entry.prev_io {
                Some(prev) => {
                    let d_io_ms = curr.io_ms.saturating_sub(prev.io_ms) as f64;
                    let d_reads = curr.reads_completed.saturating_sub(prev.reads_completed);
                    let d_writes = curr.writes_completed.saturating_sub(prev.writes_completed);
                    let d_read_ms = curr.read_ms.saturating_sub(prev.read_ms) as f64;
                    let d_write_ms = curr.write_ms.saturating_sub(prev.write_ms) as f64;
                    let d_sec_r = curr.sectors_read.saturating_sub(prev.sectors_read) as f64;
                    let d_sec_w = curr.sectors_written.saturating_sub(prev.sectors_written) as f64;

                    let active = ((d_io_ms / dt_ms) * 100.0).clamp(0.0, 100.0);
                    let total_ops = d_reads + d_writes;
                    let avg_resp = if total_ops > 0 {
                        (d_read_ms + d_write_ms) / total_ops as f64
                    } else {
                        0.0
                    };
                    let r_bps = (d_sec_r * 512.0) / dt_secs;
                    let w_bps = (d_sec_w * 512.0) / dt_secs;
                    (active, avg_resp, r_bps, w_bps)
                }
                None => (0.0, 0.0, 0.0, 0.0),
            };
            entry.prev_io = Some(curr);
            entry.active_history.push(active_pct);
            entry.read_history.push(read_bps);
            entry.write_history.push(write_bps);

            result.push(DiskStats {
                id: meta.id,
                display_idx,
                model: meta.model,
                media_type: meta.media_type,
                is_virtual: meta.is_virtual,
                capacity_bytes: meta.capacity_bytes,
                formatted_bytes: meta.formatted_bytes,
                used_bytes: meta.used_bytes,
                mount_points: meta.mount_points,
                is_system_disk: meta.is_system_disk,
                has_swap: meta.has_swap,
                active_pct,
                avg_response_ms: avg_resp_ms,
                read_bytes_sec: read_bps,
                write_bytes_sec: write_bps,
                active_history: entry.active_history.clone(),
                read_history: entry.read_history.clone(),
                write_history: entry.write_history.clone(),
            });
        }

        result
    }
}

fn read_proc_diskstats() -> HashMap<String, RawDiskIo> {
    let mut map = HashMap::new();
    let Ok(content) = fs::read_to_string("/proc/diskstats") else {
        return map;
    };
    for line in content.lines() {
        let parts: Vec<&str> = line.split_whitespace().collect();
        if parts.len() < 14 {
            continue;
        }
        let name = parts[2].to_string();
        let parse = |i: usize| -> u64 { parts.get(i).and_then(|s| s.parse().ok()).unwrap_or(0) };
        map.insert(
            name,
            RawDiskIo {
                reads_completed: parse(3),
                sectors_read: parse(5),
                read_ms: parse(6),
                writes_completed: parse(7),
                sectors_written: parse(9),
                write_ms: parse(10),
                io_ms: parse(12),
            },
        );
    }
    map
}

fn resolve_base_disk(dev_name: &str, known_disks: &HashSet<String>) -> Option<String> {
    let clean = dev_name.trim_start_matches("/dev/");
    if known_disks.contains(clean) {
        return Some(clean.to_string());
    }
    // Check partitions like sdc1 -> sdc, nvme0n1p1 -> nvme0n1, mmcblk0p1 -> mmcblk0
    for disk in known_disks {
        if clean.starts_with(disk.as_str()) {
            let suffix = &clean[disk.len()..];
            if suffix.starts_with('p') && suffix[1..].bytes().all(|b| b.is_ascii_digit()) {
                return Some(disk.clone());
            }
            if suffix.bytes().all(|b| b.is_ascii_digit()) {
                return Some(disk.clone());
            }
        }
    }
    // Resolve /dev/mapper/* or dm-* via /sys/block/dm-*/slaves
    let resolved_name = if let Ok(canon) = fs::canonicalize(format!("/dev/{}", clean)) {
        canon
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or(clean)
            .to_string()
    } else {
        clean.to_string()
    };

    if resolved_name.starts_with("dm-") {
        let slaves_dir = format!("/sys/block/{}/slaves", resolved_name);
        if let Ok(entries) = fs::read_dir(&slaves_dir) {
            for entry in entries.flatten() {
                if let Some(slave) = entry.file_name().to_str() {
                    if let Some(base) = resolve_base_disk(slave, known_disks) {
                        return Some(base);
                    }
                }
            }
        }
    }
    None
}

fn statvfs_bytes(mount: &str) -> Option<(u64, u64)> {
    let c_path = CString::new(mount).ok()?;
    let mut stat: libc::statvfs = unsafe { std::mem::zeroed() };
    let rc = unsafe { libc::statvfs(c_path.as_ptr(), &mut stat) };
    if rc != 0 {
        return None;
    }
    let frsize = stat.f_frsize as u64;
    let total = (stat.f_blocks as u64).saturating_mul(frsize);
    let avail = (stat.f_bavail as u64).saturating_mul(frsize);
    let used = total.saturating_sub(avail);
    Some((total, used))
}

fn discover_disks() -> Vec<StaticDiskMeta> {
    let Ok(entries) = fs::read_dir("/sys/block") else {
        return Vec::new();
    };

    let mut disk_names: Vec<String> = Vec::new();
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().to_string();
        if name.starts_with("loop")
            || name.starts_with("ram")
            || name.starts_with("dm-")
            || name.starts_with("sr")
        {
            continue;
        }
        disk_names.push(name);
    }
    disk_names.sort();

    let known_set: HashSet<String> = disk_names.iter().cloned().collect();

    // Map mounts to base disks
    let mut mounts_by_disk: HashMap<String, Vec<(String, String)>> = HashMap::new();
    if let Ok(mounts) = fs::read_to_string("/proc/mounts") {
        for line in mounts.lines() {
            let parts: Vec<&str> = line.split_whitespace().collect();
            if parts.len() < 3 {
                continue;
            }
            let src = parts[0];
            let mnt = parts[1];
            if !src.starts_with("/dev/") {
                continue;
            }
            if let Some(base) = resolve_base_disk(src, &known_set) {
                mounts_by_disk
                    .entry(base)
                    .or_default()
                    .push((src.to_string(), mnt.to_string()));
            }
        }
    }

    // Map swaps to base disks
    let mut swap_disks: HashSet<String> = HashSet::new();
    if let Ok(swaps) = fs::read_to_string("/proc/swaps") {
        for line in swaps.lines().skip(1) {
            if let Some(src) = line.split_whitespace().next() {
                if src.starts_with("/dev/") {
                    if let Some(base) = resolve_base_disk(src, &known_set) {
                        swap_disks.insert(base);
                    }
                } else if src.starts_with('/') {
                    // Swapfile on a mounted fs -> mark root disk if present
                    for (disk, mnts) in &mounts_by_disk {
                        if mnts.iter().any(|(_, m)| m == "/") {
                            swap_disks.insert(disk.clone());
                        }
                    }
                }
            }
        }
    }

    let mut disks = Vec::new();
    for name in disk_names {
        let base = Path::new("/sys/block").join(&name);
        let sectors = read_trimmed(&base.join("size").to_string_lossy())
            .and_then(|s| s.parse::<u64>().ok())
            .unwrap_or(0);
        let capacity_bytes = sectors * 512;
        if capacity_bytes == 0 {
            continue;
        }

        let is_virtual = name.starts_with("zram");
        let model = if is_virtual {
            "Compressed ZRAM Swap".to_string()
        } else {
            read_trimmed(&base.join("device/model").to_string_lossy())
                .unwrap_or_else(|| name.clone())
        };

        let media_type = if is_virtual {
            "ZRAM".to_string()
        } else if name.starts_with("nvme") {
            "SSD (NVMe)".to_string()
        } else {
            let rot = read_trimmed(&base.join("queue/rotational").to_string_lossy())
                .and_then(|s| s.parse::<u8>().ok())
                .unwrap_or(0);
            if rot == 1 {
                "HDD".to_string()
            } else {
                "SSD".to_string()
            }
        };

        let mut mount_points = Vec::new();
        let mut is_system_disk = false;
        let mut formatted_bytes = 0u64;
        let mut used_bytes = 0u64;
        let mut seen_sources: HashSet<String> = HashSet::new();

        if let Some(mnts) = mounts_by_disk.get(&name) {
            for (src, mnt) in mnts {
                if mnt == "/" || mnt == "/boot" {
                    is_system_disk = true;
                }
                if !mount_points.contains(mnt) {
                    mount_points.push(mnt.clone());
                }
                if seen_sources.insert(src.clone()) {
                    if let Some((tot, used)) = statvfs_bytes(mnt) {
                        formatted_bytes += tot;
                        used_bytes += used;
                    }
                }
            }
        }

        disks.push(StaticDiskMeta {
            id: name.clone(),
            model,
            media_type,
            is_virtual,
            capacity_bytes,
            formatted_bytes,
            used_bytes,
            mount_points,
            is_system_disk,
            has_swap: swap_disks.contains(&name),
        });
    }

    // Sort physical disks first (system disk first among them, or alphabetical), virtual last
    disks.sort_by(|a, b| {
        a.is_virtual
            .cmp(&b.is_virtual)
            .then(b.is_system_disk.cmp(&a.is_system_disk))
            .then(a.id.cmp(&b.id))
    });

    disks
}
