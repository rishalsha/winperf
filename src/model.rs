use std::collections::VecDeque;

pub const HISTORY_LEN: usize = 60;

#[derive(Debug, Clone)]
pub struct HistoryBuf {
    data: VecDeque<f64>,
    cap: usize,
}

impl HistoryBuf {
    pub fn new(cap: usize) -> Self {
        let mut data = VecDeque::with_capacity(cap);
        for _ in 0..cap {
            data.push_back(0.0);
        }
        Self { data, cap }
    }

    pub fn push(&mut self, val: f64) {
        if self.data.len() >= self.cap {
            self.data.pop_front();
        }
        self.data.push_back(val);
    }

    pub fn as_slices(&self) -> (&[f64], &[f64]) {
        self.data.as_slices()
    }

    pub fn to_vec(&self) -> Vec<f64> {
        self.data.iter().copied().collect()
    }

    pub fn max_val(&self) -> f64 {
        self.data.iter().copied().fold(0.0_f64, f64::max)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UpdateSpeed {
    High,   // 500ms
    Normal, // 1000ms
    Low,    // 2000ms
    Paused,
}

impl UpdateSpeed {
    pub fn label(self) -> &'static str {
        match self {
            UpdateSpeed::High => "High (0.5s)",
            UpdateSpeed::Normal => "Normal (1.0s)",
            UpdateSpeed::Low => "Low (2.0s)",
            UpdateSpeed::Paused => "Paused",
        }
    }

    pub fn faster(self) -> Self {
        match self {
            UpdateSpeed::Paused => UpdateSpeed::Low,
            UpdateSpeed::Low => UpdateSpeed::Normal,
            UpdateSpeed::Normal => UpdateSpeed::High,
            UpdateSpeed::High => UpdateSpeed::High,
        }
    }

    pub fn slower(self) -> Self {
        match self {
            UpdateSpeed::High => UpdateSpeed::Normal,
            UpdateSpeed::Normal => UpdateSpeed::Low,
            UpdateSpeed::Low => UpdateSpeed::Paused,
            UpdateSpeed::Paused => UpdateSpeed::Paused,
        }
    }

    pub fn millis(self) -> Option<u64> {
        match self {
            UpdateSpeed::High => Some(500),
            UpdateSpeed::Normal => Some(1000),
            UpdateSpeed::Low => Some(2000),
            UpdateSpeed::Paused => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CpuViewMode {
    Overall,
    LogicalProcessors,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GpuViewMode {
    MultiEngine,
    Combined,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ResourceKind {
    Cpu,
    Memory,
    Disk(String),
    Network(String),
    Gpu(String),
}

#[derive(Debug, Clone)]
pub struct CpuStats {
    pub model_name: String,
    pub sockets: u32,
    pub physical_cores: u32,
    pub logical_processors: u32,
    pub base_speed_mhz: Option<f64>,
    pub current_speed_mhz: f64,
    pub virtualization: String,
    pub l1_cache_bytes: u64,
    pub l2_cache_bytes: u64,
    pub l3_cache_bytes: u64,

    pub utilization_pct: f64,
    pub kernel_pct: f64,
    pub processes: u64,
    pub total_threads: u64,
    pub open_handles: u64,
    pub uptime_secs: u64,
    pub load_avg: [f64; 3],

    pub history: HistoryBuf,
    pub kernel_history: HistoryBuf,
    pub per_core_pct: Vec<f64>,
    pub per_core_history: Vec<HistoryBuf>,
}

#[derive(Debug, Clone)]
pub struct MemoryStats {
    pub total_bytes: u64,
    pub in_use_bytes: u64,
    pub available_bytes: u64,
    pub standby_bytes: u64, // Cached + Buffers + SReclaimable - Shmem
    pub modified_bytes: u64, // Dirty
    pub free_bytes: u64,
    pub committed_bytes: u64,
    pub commit_limit_bytes: u64,
    pub paged_pool_bytes: u64,     // Slab reclaimable + Shmem
    pub non_paged_pool_bytes: u64, // SUnreclaim + KernelStack + PageTables
    pub swap_total_bytes: u64,
    pub swap_used_bytes: u64,
    pub zram_used_bytes: u64,
    pub hardware_corrupted_bytes: u64,
    pub mem_type_label: String,
    pub history_pct: HistoryBuf,
}

#[derive(Debug, Clone)]
pub struct DiskStats {
    pub id: String,          // e.g. "sdc"
    pub display_idx: usize,  // Disk 0, Disk 1...
    pub model: String,
    pub media_type: String,  // SSD / HDD / NVMe / ZRAM
    pub is_virtual: bool,
    pub capacity_bytes: u64,
    pub formatted_bytes: u64,
    pub used_bytes: u64,
    pub mount_points: Vec<String>,
    pub is_system_disk: bool,
    pub has_swap: bool,

    pub active_pct: f64,
    pub avg_response_ms: f64,
    pub read_bytes_sec: f64,
    pub write_bytes_sec: f64,

    pub active_history: HistoryBuf,
    pub read_history: HistoryBuf,
    pub write_history: HistoryBuf,
}

#[derive(Debug, Clone)]
pub struct NetworkStats {
    pub iface: String,       // e.g. "enp42s0"
    pub kind_label: String,  // "Ethernet" / "Wi-Fi" / "Loopback" / "Virtual"
    pub is_virtual: bool,
    pub is_up: bool,
    pub link_speed_mbps: Option<u64>,
    pub mac_address: String,
    pub ipv4: Vec<String>,
    pub ipv6: Vec<String>,

    pub rx_bytes_sec: f64,
    pub tx_bytes_sec: f64,
    pub rx_packets_sec: f64,
    pub tx_packets_sec: f64,
    pub rx_errors: u64,
    pub tx_errors: u64,
    pub rx_drops: u64,
    pub tx_drops: u64,

    pub rx_history_kbps: HistoryBuf,
    pub tx_history_kbps: HistoryBuf,
}

#[derive(Debug, Clone)]
pub struct GpuStats {
    pub id: String,
    pub display_idx: usize,
    pub name: String,
    pub driver_version: String,
    pub bus_id: String,
    pub pcie_link: String,

    pub util_3d_pct: f64,
    pub util_mem_ctrl_pct: f64,
    pub util_encode_pct: f64,
    pub util_decode_pct: f64,

    pub vram_used_bytes: u64,
    pub vram_total_bytes: u64,
    pub shared_used_bytes: u64,
    pub shared_total_bytes: u64,

    pub temp_c: Option<f64>,
    pub fan_pct: Option<f64>,
    pub power_draw_w: Option<f64>,
    pub power_limit_w: Option<f64>,
    pub clock_gfx_mhz: Option<u64>,
    pub clock_mem_mhz: Option<u64>,

    pub history_3d: HistoryBuf,
    pub history_mem_ctrl: HistoryBuf,
    pub history_encode: HistoryBuf,
    pub history_decode: HistoryBuf,
    pub history_vram_pct: HistoryBuf,
}

#[derive(Debug, Clone)]
pub struct SystemSnapshot {
    pub hostname: String,
    pub kernel: String,
    pub cpu: CpuStats,
    pub memory: MemoryStats,
    pub disks: Vec<DiskStats>,
    pub networks: Vec<NetworkStats>,
    pub gpus: Vec<GpuStats>,
}
