use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use crate::model::{GpuStats, HistoryBuf, HISTORY_LEN};
use crate::util::read_trimmed;

struct GpuHistory {
    h3d: HistoryBuf,
    hmem: HistoryBuf,
    henc: HistoryBuf,
    hdec: HistoryBuf,
    hvram: HistoryBuf,
}

impl GpuHistory {
    fn new() -> Self {
        Self {
            h3d: HistoryBuf::new(HISTORY_LEN),
            hmem: HistoryBuf::new(HISTORY_LEN),
            henc: HistoryBuf::new(HISTORY_LEN),
            hdec: HistoryBuf::new(HISTORY_LEN),
            hvram: HistoryBuf::new(HISTORY_LEN),
        }
    }
}

pub struct GpuCollector {
    has_nvidia_smi: bool,
    amd_cards: Vec<AmdCardStatic>,
    histories: HashMap<String, GpuHistory>,
}

struct AmdCardStatic {
    id: String,
    sys_device: PathBuf,
    hwmon_dir: Option<PathBuf>,
    name: String,
    driver: String,
    bus_id: String,
}

impl GpuCollector {
    pub fn new() -> Self {
        let has_nvidia_smi = Command::new("nvidia-smi")
            .arg("--version")
            .output()
            .map(|o| o.status.success())
            .unwrap_or(false);

        let amd_cards = discover_amd_cards();

        Self {
            has_nvidia_smi,
            amd_cards,
            histories: HashMap::new(),
        }
    }

    pub fn sample(&mut self) -> Vec<GpuStats> {
        let mut raw_gpus: Vec<GpuRawSample> = Vec::new();

        if self.has_nvidia_smi {
            raw_gpus.extend(query_nvidia_smi());
        }
        for card in &self.amd_cards {
            if let Some(sample) = query_amd_card(card) {
                raw_gpus.push(sample);
            }
        }

        let mut out = Vec::with_capacity(raw_gpus.len());
        for (idx, g) in raw_gpus.into_iter().enumerate() {
            let hist = self
                .histories
                .entry(g.id.clone())
                .or_insert_with(GpuHistory::new);

            let vram_pct = if g.vram_total_bytes > 0 {
                ((g.vram_used_bytes as f64 / g.vram_total_bytes as f64) * 100.0).clamp(0.0, 100.0)
            } else {
                0.0
            };

            hist.h3d.push(g.util_3d_pct);
            hist.hmem.push(g.util_mem_ctrl_pct);
            hist.henc.push(g.util_encode_pct);
            hist.hdec.push(g.util_decode_pct);
            hist.hvram.push(vram_pct);

            out.push(GpuStats {
                id: g.id,
                display_idx: idx,
                name: g.name,
                driver_version: g.driver_version,
                bus_id: g.bus_id,
                pcie_link: g.pcie_link,
                util_3d_pct: g.util_3d_pct,
                util_mem_ctrl_pct: g.util_mem_ctrl_pct,
                util_encode_pct: g.util_encode_pct,
                util_decode_pct: g.util_decode_pct,
                vram_used_bytes: g.vram_used_bytes,
                vram_total_bytes: g.vram_total_bytes,
                shared_used_bytes: g.shared_used_bytes,
                shared_total_bytes: g.shared_total_bytes,
                temp_c: g.temp_c,
                fan_pct: g.fan_pct,
                power_draw_w: g.power_draw_w,
                power_limit_w: g.power_limit_w,
                clock_gfx_mhz: g.clock_gfx_mhz,
                clock_mem_mhz: g.clock_mem_mhz,
                history_3d: hist.h3d.clone(),
                history_mem_ctrl: hist.hmem.clone(),
                history_encode: hist.henc.clone(),
                history_decode: hist.hdec.clone(),
                history_vram_pct: hist.hvram.clone(),
            });
        }
        out
    }
}

struct GpuRawSample {
    id: String,
    name: String,
    driver_version: String,
    bus_id: String,
    pcie_link: String,
    util_3d_pct: f64,
    util_mem_ctrl_pct: f64,
    util_encode_pct: f64,
    util_decode_pct: f64,
    vram_used_bytes: u64,
    vram_total_bytes: u64,
    shared_used_bytes: u64,
    shared_total_bytes: u64,
    temp_c: Option<f64>,
    fan_pct: Option<f64>,
    power_draw_w: Option<f64>,
    power_limit_w: Option<f64>,
    clock_gfx_mhz: Option<u64>,
    clock_mem_mhz: Option<u64>,
}

fn parse_nv_f64(s: &str) -> Option<f64> {
    let t = s.trim();
    if t.is_empty() || t.eq_ignore_ascii_case("[N/A]") || t.eq_ignore_ascii_case("N/A") {
        None
    } else {
        t.parse::<f64>().ok()
    }
}

fn parse_nv_u64(s: &str) -> Option<u64> {
    parse_nv_f64(s).map(|v| v.max(0.0) as u64)
}

fn query_nvidia_smi() -> Vec<GpuRawSample> {
    let output = Command::new("nvidia-smi")
        .args([
            "--query-gpu=name,utilization.gpu,utilization.memory,utilization.encoder,utilization.decoder,memory.used,memory.total,temperature.gpu,fan.speed,power.draw,power.limit,clocks.current.graphics,clocks.current.memory,driver_version,pcie.link.gen.current,pcie.link.width.current,pci.bus_id",
            "--format=csv,noheader,nounits",
        ])
        .output();

    let Ok(out) = output else {
        return Vec::new();
    };
    if !out.status.success() {
        return Vec::new();
    }

    let text = String::from_utf8_lossy(&out.stdout);
    let mut gpus = Vec::new();
    for line in text.lines() {
        let cols: Vec<&str> = line.split(',').map(|c| c.trim()).collect();
        if cols.len() < 17 {
            continue;
        }
        let bus_id = cols[16].to_string();
        let pcie_gen = cols[14];
        let pcie_width = cols[15];
        let pcie_link = if !pcie_gen.is_empty() && !pcie_width.is_empty() {
            format!("PCIe Gen{} x{}", pcie_gen, pcie_width)
        } else {
            "PCIe".to_string()
        };

        gpus.push(GpuRawSample {
            id: format!("nv-{}", bus_id),
            name: cols[0].to_string(),
            driver_version: cols[13].to_string(),
            bus_id,
            pcie_link,
            util_3d_pct: parse_nv_f64(cols[1]).unwrap_or(0.0).clamp(0.0, 100.0),
            util_mem_ctrl_pct: parse_nv_f64(cols[2]).unwrap_or(0.0).clamp(0.0, 100.0),
            util_encode_pct: parse_nv_f64(cols[3]).unwrap_or(0.0).clamp(0.0, 100.0),
            util_decode_pct: parse_nv_f64(cols[4]).unwrap_or(0.0).clamp(0.0, 100.0),
            vram_used_bytes: parse_nv_u64(cols[5]).unwrap_or(0) * 1024 * 1024,
            vram_total_bytes: parse_nv_u64(cols[6]).unwrap_or(0) * 1024 * 1024,
            shared_used_bytes: 0,
            shared_total_bytes: 0,
            temp_c: parse_nv_f64(cols[7]),
            fan_pct: parse_nv_f64(cols[8]),
            power_draw_w: parse_nv_f64(cols[9]),
            power_limit_w: parse_nv_f64(cols[10]),
            clock_gfx_mhz: parse_nv_u64(cols[11]),
            clock_mem_mhz: parse_nv_u64(cols[12]),
        });
    }
    gpus
}

fn discover_amd_cards() -> Vec<AmdCardStatic> {
    let mut cards = Vec::new();
    let Ok(entries) = fs::read_dir("/sys/class/drm") else {
        return cards;
    };

    let mut card_names: Vec<String> = entries
        .flatten()
        .filter_map(|e| {
            let n = e.file_name().to_string_lossy().to_string();
            if n.starts_with("card") && !n.contains('-') {
                Some(n)
            } else {
                None
            }
        })
        .collect();
    card_names.sort();

    for card in card_names {
        let dev_path = PathBuf::from(format!("/sys/class/drm/{}/device", card));
        let vendor = read_trimmed(&dev_path.join("vendor").to_string_lossy()).unwrap_or_default();
        if vendor != "0x1002" {
            continue;
        }
        if !dev_path.join("gpu_busy_percent").exists() {
            continue;
        }

        let uevent = fs::read_to_string(dev_path.join("uevent")).unwrap_or_default();
        let mut driver = "amdgpu".to_string();
        let mut bus_id = card.clone();
        for line in uevent.lines() {
            if let Some(v) = line.strip_prefix("DRIVER=") {
                driver = v.to_string();
            } else if let Some(v) = line.strip_prefix("PCI_SLOT_NAME=") {
                bus_id = v.to_string();
            }
        }

        let name = lookup_lspci_name(&bus_id).unwrap_or_else(|| "AMD Radeon Graphics".to_string());
        let hwmon_dir = find_first_hwmon(&dev_path);

        cards.push(AmdCardStatic {
            id: format!("amd-{}", card),
            sys_device: dev_path,
            hwmon_dir,
            name,
            driver,
            bus_id,
        });
    }

    cards
}

fn find_first_hwmon(dev_path: &Path) -> Option<PathBuf> {
    let entries = fs::read_dir(dev_path.join("hwmon")).ok()?;
    for entry in entries.flatten() {
        if entry.file_name().to_string_lossy().starts_with("hwmon") {
            return Some(entry.path());
        }
    }
    None
}

fn lookup_lspci_name(bus_id: &str) -> Option<String> {
    let out = Command::new("lspci").args(["-s", bus_id]).output().ok()?;
    if !out.status.success() {
        return None;
    }
    let s = String::from_utf8_lossy(&out.stdout);
    let line = s.lines().next()?;
    let after_colon = line.split_once(": ")?.1;
    // Strip "(rev ..)"
    let clean = after_colon
        .split(" (rev ")
        .next()
        .unwrap_or(after_colon)
        .replace("Advanced Micro Devices, Inc. [AMD/ATI] ", "AMD ")
        .replace("[Radeon Vega Series / Radeon Vega Mobile Series]", "Radeon Vega Graphics");
    Some(clean.trim().to_string())
}

fn query_amd_card(card: &AmdCardStatic) -> Option<GpuRawSample> {
    let d = &card.sys_device;
    let util_3d_pct = read_trimmed(&d.join("gpu_busy_percent").to_string_lossy())
        .and_then(|s| s.parse::<f64>().ok())
        .unwrap_or(0.0)
        .clamp(0.0, 100.0);

    let util_vcn = read_trimmed(&d.join("vcn_busy_percent").to_string_lossy())
        .and_then(|s| s.parse::<f64>().ok())
        .unwrap_or(0.0)
        .clamp(0.0, 100.0);

    let vram_used_bytes = read_trimmed(&d.join("mem_info_vram_used").to_string_lossy())
        .and_then(|s| s.parse::<u64>().ok())
        .unwrap_or(0);
    let vram_total_bytes = read_trimmed(&d.join("mem_info_vram_total").to_string_lossy())
        .and_then(|s| s.parse::<u64>().ok())
        .unwrap_or(0);
    let shared_used_bytes = read_trimmed(&d.join("mem_info_gtt_used").to_string_lossy())
        .and_then(|s| s.parse::<u64>().ok())
        .unwrap_or(0);
    let shared_total_bytes = read_trimmed(&d.join("mem_info_gtt_total").to_string_lossy())
        .and_then(|s| s.parse::<u64>().ok())
        .unwrap_or(0);

    let mem_pct = if vram_total_bytes > 0 {
        ((vram_used_bytes as f64 / vram_total_bytes as f64) * 100.0).clamp(0.0, 100.0)
    } else {
        0.0
    };

    let (temp_c, power_draw_w, clock_gfx_mhz) = if let Some(hw) = &card.hwmon_dir {
        let t = read_trimmed(&hw.join("temp1_input").to_string_lossy())
            .and_then(|s| s.parse::<f64>().ok())
            .map(|mc| mc / 1000.0);
        let p = read_trimmed(&hw.join("power1_input").to_string_lossy())
            .or_else(|| read_trimmed(&hw.join("power1_average").to_string_lossy()))
            .and_then(|s| s.parse::<f64>().ok())
            .map(|uw| uw / 1_000_000.0);
        let clk = read_trimmed(&hw.join("freq1_input").to_string_lossy())
            .and_then(|s| s.parse::<u64>().ok())
            .map(|hz| hz / 1_000_000);
        (t, p, clk)
    } else {
        (None, None, None)
    };

    let link_spd = read_trimmed(&d.join("current_link_speed").to_string_lossy()).unwrap_or_default();
    let link_w = read_trimmed(&d.join("current_link_width").to_string_lossy()).unwrap_or_default();
    let pcie_link = if !link_spd.is_empty() && !link_w.is_empty() {
        format!("{} x{}", link_spd, link_w)
    } else {
        "Integrated / PCIe".to_string()
    };

    Some(GpuRawSample {
        id: card.id.clone(),
        name: card.name.clone(),
        driver_version: card.driver.clone(),
        bus_id: card.bus_id.clone(),
        pcie_link,
        util_3d_pct,
        util_mem_ctrl_pct: mem_pct,
        util_encode_pct: util_vcn,
        util_decode_pct: util_vcn,
        vram_used_bytes,
        vram_total_bytes,
        shared_used_bytes,
        shared_total_bytes,
        temp_c,
        fan_pct: None,
        power_draw_w,
        power_limit_w: None,
        clock_gfx_mhz,
        clock_mem_mhz: None,
    })
}
