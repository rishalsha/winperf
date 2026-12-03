# winperf

A terminal user interface (TUI) inspired by the **Windows Task Manager → Performance** tab, built for **Linux** in Rust with `ratatui` and `crossterm`.

`winperf` renders live 60-second Braille time-series charts with dotted gridlines, stippled area shading, per-resource sidebar sparklines, and detailed hardware telemetry for **CPU**, **Memory**, **Disks**, **Network adapters**, and **GPUs**.

## Features

- **Left Sidebar with Mini Sparklines**: Selectable cards for CPU, Memory, physical/virtual Disks, Network interfaces, and GPUs with signature per-category colors and live summaries.
- **CPU View**:
  - **Overall utilization** (default) with optional **Kernel times** dashed overlay (`t`).
  - **Logical processors** multi-core grid (`v` or right-click) showing individual core histories.
  - Displays utilization, current frequency (GHz), processes, threads, open file handles, uptime, 1/5/15m load averages, base speed, sockets, physical cores, logical processors, virtualization (`vmx`/`svm`), and L1/L2/L3 cache totals.
- **Memory View**:
  - 60-second usage chart + segmented **Memory composition** bar (**In use**, **Modified**, **Standby**, **Free**).
  - Displays In use, Available, Committed (`Committed_AS / CommitLimit`), Cached (Standby), Paged pool (`SReclaimable + Shmem`), Non-paged pool (`SUnreclaim + KernelStack + PageTables`), swap, and zswap stats.
- **Disk View**:
  - Dual charts for **Active time (%)** and **Disk transfer rate** (solid **Read** + dashed **Write** with dynamic ceiling scaling).
  - Resolves `/dev/mapper/*` (`dm-*`) slaves back to underlying physical disks to display mount points, formatted/used capacity, system disk status (`/` or `/boot`), swap presence, media type (`SSD`, `SSD (NVMe)`, `HDD`, `ZRAM`), and average response time (`ms`).
- **Network View**:
  - Auto-scaled **Throughput** graph (solid **Receive** + dashed **Send**) in `Kbps` / `Mbps` / `Gbps`.
  - Shows packets/s, drops/errors, adapter name, connection type (`Ethernet` / `Wi-Fi` / `Virtual` / `Loopback`), link speed, MAC address, and IPv4/IPv6 addresses (via `libc::getifaddrs`).
- **GPU View**:
  - Supports **NVIDIA** GPUs (via `nvidia-smi`) and **AMD** GPUs (via `/sys/class/drm/card*/device/` `amdgpu` sysfs/hwmon).
  - **Multi-Engine 2×2 grid** (`3D / Compute`, `Memory Controller`, `Video Encode / Decode`, `Dedicated GPU memory`) toggleable with **Combined** view (`v`), plus temperature, power draw, core/memory clocks, fan speed, driver version, and PCIe link details.
- **Summary Mode**: Compact full-width card view (`s` or `Enter`), mirroring Task Manager's double-click summary mode.
- **Background Collector Thread**: Telemetry polling runs off the UI thread so keyboard and mouse interactions stay responsive.

## Installation

### From crates.io

```bash
cargo install winperf
```

### From source

```bash
git clone https://github.com/rishalsha/winperf.git
cd winperf
cargo build --release
cargo install --path .
```

### Runtime Notes

- **OS**: Linux (`/proc` and `/sys` telemetry).
- **NVIDIA GPU metrics**: Requires `nvidia-smi` in `PATH` (optional; skipped automatically if absent).
- **AMD GPU metrics**: Reads `amdgpu` sysfs/hwmon attributes and optionally uses `lspci` for friendly device names.
- **Terminal**: Any modern terminal emulator with UTF-8 Braille support and 24-bit RGB color (e.g., Ghostty, Kitty, Alacritty, Foot, Windows Terminal, GNOME Terminal).

## Controls

| Input | Action |
| --- | --- |
| `↑` / `↓`, `j` / `k`, `Tab` / `Shift+Tab`, `1`–`9` | Select resource in sidebar |
| **Left-click** sidebar card / **Scroll wheel** | Select resource |
| `v` or **Right-click** main graph | Toggle graph view (CPU: Overall ↔ Logical CPUs; GPU: Multi-Engine ↔ Combined) |
| `t` | Toggle CPU kernel times overlay |
| `Space` or `p` | Pause / Resume telemetry updates |
| `+` / `-` | Adjust update speed (`High 0.5s`, `Normal 1.0s`, `Low 2.0s`, `Paused`) |
| `d` | Show / hide virtual devices (`zram*`, `lo`, `docker*`, `veth*`, etc.) |
| `s` or `Enter` | Toggle Summary View |
| `r` | Force immediate refresh |
| `q`, `Esc`, or `Ctrl+C` | Quit (or exit Summary View with `Esc`) |

## Project Structure

- `src/main.rs` — Terminal setup/teardown, panic-safe restore hook, event loop, and unit/render tests
- `src/app.rs` — Application state, keyboard/mouse handlers, selection and view toggles
- `src/model.rs` — `HistoryBuf` ring buffer and resource data models
- `src/util.rs` — IEC/SI byte, bit-rate, GHz, uptime, and dynamic axis-ceiling formatters
- `src/collector/` — Background Linux telemetry collectors (`cpu`, `memory`, `disk`, `network`, `gpu`)
- `src/ui/` — Ratatui theme, custom `BrailleGraph` & composition bar widgets, sidebar, and resource views

## License

MIT — see [LICENSE](LICENSE).
