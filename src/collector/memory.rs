use std::collections::HashMap;
use std::fs;

use crate::model::{HistoryBuf, MemoryStats, HISTORY_LEN};

pub struct MemoryCollector {
    history_pct: HistoryBuf,
}

impl MemoryCollector {
    pub fn new() -> Self {
        Self {
            history_pct: HistoryBuf::new(HISTORY_LEN),
        }
    }

    pub fn sample(&mut self) -> MemoryStats {
        let map = read_meminfo();
        let get_kb = |k: &str| -> u64 { map.get(k).copied().unwrap_or(0) * 1024 };

        let total = get_kb("MemTotal").max(1);
        let free = get_kb("MemFree");
        let available = get_kb("MemAvailable");
        let buffers = get_kb("Buffers");
        let cached = get_kb("Cached");
        let s_reclaimable = get_kb("SReclaimable");
        let s_unreclaim = get_kb("SUnreclaim");
        let shmem = get_kb("Shmem");
        let dirty = get_kb("Dirty");
        let kernel_stack = get_kb("KernelStack");
        let page_tables = get_kb("PageTables");
        let committed = get_kb("Committed_AS");
        let commit_limit = get_kb("CommitLimit");
        let swap_total = get_kb("SwapTotal");
        let swap_free = get_kb("SwapFree");
        let swap_used = swap_total.saturating_sub(swap_free);
        let zswapped = get_kb("Zswapped");
        let hw_corrupted = get_kb("HardwareCorrupted");

        let reclaimable_cache = (buffers + cached + s_reclaimable).saturating_sub(shmem);
        let in_use = total
            .saturating_sub(free)
            .saturating_sub(reclaimable_cache)
            .min(total);
        let modified = dirty.min(reclaimable_cache);
        let standby = reclaimable_cache.saturating_sub(modified);

        let pct = ((in_use as f64 / total as f64) * 100.0).clamp(0.0, 100.0);
        self.history_pct.push(pct);

        let paged_pool = s_reclaimable + shmem;
        let non_paged_pool = s_unreclaim + kernel_stack + page_tables;

        MemoryStats {
            total_bytes: total,
            in_use_bytes: in_use,
            available_bytes: available,
            standby_bytes: standby,
            modified_bytes: modified,
            free_bytes: free,
            committed_bytes: committed,
            commit_limit_bytes: commit_limit,
            paged_pool_bytes: paged_pool,
            non_paged_pool_bytes: non_paged_pool,
            swap_total_bytes: swap_total,
            swap_used_bytes: swap_used,
            zram_used_bytes: zswapped,
            hardware_corrupted_bytes: hw_corrupted,
            mem_type_label: "System RAM".to_string(),
            history_pct: self.history_pct.clone(),
        }
    }
}

fn read_meminfo() -> HashMap<String, u64> {
    let mut map = HashMap::new();
    let Ok(content) = fs::read_to_string("/proc/meminfo") else {
        return map;
    };
    for line in content.lines() {
        if let Some((k, rest)) = line.split_once(':') {
            if let Some(num_str) = rest.split_whitespace().next() {
                if let Ok(val) = num_str.parse::<u64>() {
                    map.insert(k.trim().to_string(), val);
                }
            }
        }
    }
    map
}
