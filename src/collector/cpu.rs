use std::collections::HashSet;
use std::fs;
use std::path::Path;

use crate::model::{CpuStats, HistoryBuf, HISTORY_LEN};
use crate::util::read_trimmed;

#[derive(Debug, Clone, Copy, Default)]
struct CpuTimes {
    user: u64,
    nice: u64,
    system: u64,
    idle: u64,
    iowait: u64,
    irq: u64,
    softirq: u64,
    steal: u64,
}

impl CpuTimes {
    fn total(self) -> u64 {
        self.user
            + self.nice
            + self.system
            + self.idle
            + self.iowait
            + self.irq
            + self.softirq
            + self.steal
    }

    fn idle_all(self) -> u64 {
        self.idle + self.iowait
    }

    fn kernel_all(self) -> u64 {
        self.system + self.irq + self.softirq
    }

    fn diff_pct(self, prev: Self) -> (f64, f64) {
        let dt = self.total().saturating_sub(prev.total());
        if dt == 0 {
            return (0.0, 0.0);
        }
        let didle = self.idle_all().saturating_sub(prev.idle_all());
        let dkern = self.kernel_all().saturating_sub(prev.kernel_all());
        let active = dt.saturating_sub(didle);
        let total_pct = ((active as f64 / dt as f64) * 100.0).clamp(0.0, 100.0);
        let kernel_pct = ((dkern as f64 / dt as f64) * 100.0).clamp(0.0, total_pct);
        (total_pct, kernel_pct)
    }
}

struct StaticCpuInfo {
    model_name: String,
    sockets: u32,
    physical_cores: u32,
    logical_processors: u32,
    base_speed_mhz: Option<f64>,
    virtualization: String,
    l1_cache_bytes: u64,
    l2_cache_bytes: u64,
    l3_cache_bytes: u64,
}

pub struct CpuCollector {
    static_info: StaticCpuInfo,
    prev_total: Option<CpuTimes>,
    prev_cores: Vec<CpuTimes>,
    history: HistoryBuf,
    kernel_history: HistoryBuf,
    per_core_history: Vec<HistoryBuf>,
}

impl CpuCollector {
    pub fn new() -> Self {
        let static_info = read_static_cpu_info();
        let n_logical = static_info.logical_processors.max(1) as usize;
        let mut collector = Self {
            static_info,
            prev_total: None,
            prev_cores: Vec::new(),
            history: HistoryBuf::new(HISTORY_LEN),
            kernel_history: HistoryBuf::new(HISTORY_LEN),
            per_core_history: (0..n_logical).map(|_| HistoryBuf::new(HISTORY_LEN)).collect(),
        };
        // Prime initial deltas so first render isn't empty
        if let Some((tot, cores, _)) = read_proc_stat() {
            collector.prev_total = Some(tot);
            collector.prev_cores = cores;
        }
        collector
    }

    pub fn sample(&mut self) -> CpuStats {
        let (curr_total, curr_cores, procs_running) = read_proc_stat().unwrap_or_default();
        let (util_pct, kernel_pct) = match self.prev_total {
            Some(prev) => curr_total.diff_pct(prev),
            None => (0.0, 0.0),
        };
        self.prev_total = Some(curr_total);

        if self.per_core_history.len() != curr_cores.len() && !curr_cores.is_empty() {
            self.per_core_history = (0..curr_cores.len())
                .map(|_| HistoryBuf::new(HISTORY_LEN))
                .collect();
        }

        let mut per_core_pct = Vec::with_capacity(curr_cores.len());
        for (i, &curr) in curr_cores.iter().enumerate() {
            let pct = self
                .prev_cores
                .get(i)
                .map(|&prev| curr.diff_pct(prev).0)
                .unwrap_or(0.0);
            per_core_pct.push(pct);
            if let Some(hist) = self.per_core_history.get_mut(i) {
                hist.push(pct);
            }
        }
        self.prev_cores = curr_cores;

        self.history.push(util_pct);
        self.kernel_history.push(kernel_pct);

        let current_speed_mhz = read_current_cpu_mhz(self.static_info.logical_processors)
            .or(self.static_info.base_speed_mhz)
            .unwrap_or(0.0);

        let (load_avg, load_running, total_threads) = read_loadavg();
        let processes = count_processes().max(procs_running).max(load_running);
        let open_handles = read_open_handles();
        let uptime_secs = read_uptime_secs();

        CpuStats {
            model_name: self.static_info.model_name.clone(),
            sockets: self.static_info.sockets,
            physical_cores: self.static_info.physical_cores,
            logical_processors: self.static_info.logical_processors,
            base_speed_mhz: self.static_info.base_speed_mhz,
            current_speed_mhz,
            virtualization: self.static_info.virtualization.clone(),
            l1_cache_bytes: self.static_info.l1_cache_bytes,
            l2_cache_bytes: self.static_info.l2_cache_bytes,
            l3_cache_bytes: self.static_info.l3_cache_bytes,
            utilization_pct: util_pct,
            kernel_pct,
            processes,
            total_threads,
            open_handles,
            uptime_secs,
            load_avg,
            history: self.history.clone(),
            kernel_history: self.kernel_history.clone(),
            per_core_pct,
            per_core_history: self.per_core_history.clone(),
        }
    }
}

fn read_static_cpu_info() -> StaticCpuInfo {
    let cpuinfo = fs::read_to_string("/proc/cpuinfo").unwrap_or_default();
    let mut model_name = String::from("Unknown CPU");
    let mut logical_processors: u32 = 0;
    let mut physical_ids: HashSet<u32> = HashSet::new();
    let mut core_pairs: HashSet<(u32, u32)> = HashSet::new();
    let mut cur_phys_id: u32 = 0;
    let mut has_virt = false;
    let mut cpu_cores_field: Option<u32> = None;

    for line in cpuinfo.lines() {
        if let Some((k, v)) = line.split_once(':') {
            let k = k.trim();
            let v = v.trim();
            match k {
                "processor" => {
                    logical_processors += 1;
                }
                "model name" | "Hardware" if model_name == "Unknown CPU" => {
                    model_name = v.to_string();
                }
                "physical id" => {
                    if let Ok(id) = v.parse::<u32>() {
                        cur_phys_id = id;
                        physical_ids.insert(id);
                    }
                }
                "core id" => {
                    if let Ok(cid) = v.parse::<u32>() {
                        core_pairs.insert((cur_phys_id, cid));
                    }
                }
                "cpu cores" if cpu_cores_field.is_none() => {
                    cpu_cores_field = v.parse::<u32>().ok();
                }
                "flags" | "Features" => {
                    if v.split_whitespace().any(|f| f == "vmx" || f == "svm") {
                        has_virt = true;
                    }
                }
                _ => {}
            }
        }
    }

    let sockets = (physical_ids.len() as u32).max(1);
    let physical_cores = if !core_pairs.is_empty() {
        core_pairs.len() as u32
    } else if let Some(c) = cpu_cores_field {
        c * sockets
    } else {
        logical_processors.max(1)
    };

    let base_speed_mhz = read_trimmed("/sys/devices/system/cpu/cpu0/cpufreq/base_frequency")
        .and_then(|s| s.parse::<f64>().ok())
        .map(|khz| khz / 1000.0)
        .or_else(|| {
            read_trimmed("/sys/devices/system/cpu/cpu0/cpufreq/cpuinfo_max_freq")
                .and_then(|s| s.parse::<f64>().ok())
                .map(|khz| khz / 1000.0)
        });

    let (l1, l2, l3) = read_cpu_caches(logical_processors.max(1));

    StaticCpuInfo {
        model_name,
        sockets,
        physical_cores,
        logical_processors: logical_processors.max(1),
        base_speed_mhz,
        virtualization: if has_virt {
            "Enabled".to_string()
        } else {
            "Not supported".to_string()
        },
        l1_cache_bytes: l1,
        l2_cache_bytes: l2,
        l3_cache_bytes: l3,
    }
}

fn parse_size_str(s: &str) -> u64 {
    let s = s.trim();
    if let Some(num) = s.strip_suffix('K') {
        num.parse::<u64>().unwrap_or(0) * 1024
    } else if let Some(num) = s.strip_suffix('M') {
        num.parse::<u64>().unwrap_or(0) * 1024 * 1024
    } else {
        s.parse::<u64>().unwrap_or(0)
    }
}

fn read_cpu_caches(logical_cpus: u32) -> (u64, u64, u64) {
    // Deduplicate caches by (level, type, shared_cpu_list) across all logical CPUs
    let mut seen: HashSet<(u8, String, String)> = HashSet::new();
    let mut l1 = 0u64;
    let mut l2 = 0u64;
    let mut l3 = 0u64;

    for cpu in 0..logical_cpus {
        let base = format!("/sys/devices/system/cpu/cpu{}/cache", cpu);
        let Ok(entries) = fs::read_dir(&base) else {
            continue;
        };
        for entry in entries.flatten() {
            let p = entry.path();
            let name = entry.file_name();
            if !name.to_string_lossy().starts_with("index") {
                continue;
            }
            let level = read_trimmed(&p.join("level").to_string_lossy())
                .and_then(|v| v.parse::<u8>().ok())
                .unwrap_or(0);
            let ctype = read_trimmed(&p.join("type").to_string_lossy()).unwrap_or_default();
            let size_s = read_trimmed(&p.join("size").to_string_lossy()).unwrap_or_default();
            let shared =
                read_trimmed(&p.join("shared_cpu_list").to_string_lossy()).unwrap_or_default();
            if level == 0 || size_s.is_empty() {
                continue;
            }
            if seen.insert((level, ctype, shared)) {
                let bytes = parse_size_str(&size_s);
                match level {
                    1 => l1 += bytes,
                    2 => l2 += bytes,
                    3 => l3 += bytes,
                    _ => {}
                }
            }
        }
    }
    (l1, l2, l3)
}

fn parse_cpu_line(parts: &[&str]) -> Option<CpuTimes> {
    if parts.len() < 5 {
        return None;
    }
    let get = |idx: usize| -> u64 { parts.get(idx).and_then(|s| s.parse().ok()).unwrap_or(0) };
    Some(CpuTimes {
        user: get(1),
        nice: get(2),
        system: get(3),
        idle: get(4),
        iowait: get(5),
        irq: get(6),
        softirq: get(7),
        steal: get(8),
    })
}

fn read_proc_stat() -> Option<(CpuTimes, Vec<CpuTimes>, u64)> {
    let content = fs::read_to_string("/proc/stat").ok()?;
    let mut total = CpuTimes::default();
    let mut cores = Vec::new();
    let mut procs_running = 0u64;

    for line in content.lines() {
        if line.starts_with("cpu ") {
            let parts: Vec<&str> = line.split_whitespace().collect();
            if let Some(t) = parse_cpu_line(&parts) {
                total = t;
            }
        } else if line.starts_with("cpu") {
            let parts: Vec<&str> = line.split_whitespace().collect();
            if let Some(t) = parse_cpu_line(&parts) {
                cores.push(t);
            }
        } else if let Some(rest) = line.strip_prefix("procs_running ") {
            procs_running = rest.trim().parse().unwrap_or(0);
        }
    }
    Some((total, cores, procs_running))
}

fn read_current_cpu_mhz(logical_cpus: u32) -> Option<f64> {
    let mut sum_khz = 0.0;
    let mut count = 0usize;
    for cpu in 0..logical_cpus {
        let p = format!("/sys/devices/system/cpu/cpu{}/cpufreq/scaling_cur_freq", cpu);
        if let Some(val) = read_trimmed(&p).and_then(|s| s.parse::<f64>().ok()) {
            sum_khz += val;
            count += 1;
        }
    }
    if count > 0 {
        return Some((sum_khz / count as f64) / 1000.0);
    }

    // Fallback: /proc/cpuinfo "cpu MHz"
    let content = fs::read_to_string("/proc/cpuinfo").ok()?;
    let mut sum_mhz = 0.0;
    let mut mhz_count = 0usize;
    for line in content.lines() {
        if let Some(rest) = line.strip_prefix("cpu MHz") {
            if let Some((_, v)) = rest.split_once(':') {
                if let Ok(mhz) = v.trim().parse::<f64>() {
                    sum_mhz += mhz;
                    mhz_count += 1;
                }
            }
        }
    }
    if mhz_count > 0 {
        Some(sum_mhz / mhz_count as f64)
    } else {
        None
    }
}

fn read_loadavg() -> ([f64; 3], u64, u64) {
    let Some(s) = read_trimmed("/proc/loadavg") else {
        return ([0.0; 3], 0, 0);
    };
    let parts: Vec<&str> = s.split_whitespace().collect();
    let l1 = parts.first().and_then(|x| x.parse().ok()).unwrap_or(0.0);
    let l5 = parts.get(1).and_then(|x| x.parse().ok()).unwrap_or(0.0);
    let l15 = parts.get(2).and_then(|x| x.parse().ok()).unwrap_or(0.0);
    let (running, total_threads) = parts
        .get(3)
        .and_then(|x| x.split_once('/'))
        .map(|(r, t)| (r.parse().unwrap_or(0), t.parse().unwrap_or(0)))
        .unwrap_or((0, 0));
    ([l1, l5, l15], running, total_threads)
}

fn count_processes() -> u64 {
    let Ok(entries) = fs::read_dir(Path::new("/proc")) else {
        return 0;
    };
    entries
        .flatten()
        .filter(|e| {
            e.file_name()
                .to_str()
                .map(|s| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit()))
                .unwrap_or(false)
        })
        .count() as u64
}

fn read_open_handles() -> u64 {
    read_trimmed("/proc/sys/fs/file-nr")
        .and_then(|s| s.split_whitespace().next().and_then(|n| n.parse().ok()))
        .unwrap_or(0)
}

fn read_uptime_secs() -> u64 {
    read_trimmed("/proc/uptime")
        .and_then(|s| s.split_whitespace().next().and_then(|n| n.parse::<f64>().ok()))
        .map(|f| f as u64)
        .unwrap_or(0)
}
