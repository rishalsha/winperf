use ratatui::buffer::Buffer;
use ratatui::layout::{Constraint, Direction, Layout, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Paragraph, Widget};

use crate::model::{
    CpuStats, CpuViewMode, DiskStats, GpuStats, GpuViewMode, MemoryStats, NetworkStats,
};
use crate::ui::theme;
use crate::ui::widgets::{
    render_big_stat, render_labeled_graph, render_memory_composition_bar, render_spec_rows,
    BrailleGraph,
};
use crate::util::{
    format_bytes_iec, format_bytes_si, format_ghz, format_rate_bits_from_kbps, format_rate_bytes,
    format_uptime, nice_disk_ceiling_bytes, nice_net_ceiling_kbps,
};

pub fn render_header(area: Rect, buf: &mut Buffer, title: &str, subtitle: &str, accent: Color) {
    if area.height < 2 || area.width < 10 {
        return;
    }
    let w = area.width as usize;
    let t_len = title.chars().count();
    let s_len = subtitle.chars().count();
    let max_sub = w.saturating_sub(t_len + 3);
    let sub_display = if s_len > max_sub && max_sub > 3 {
        format!("…{}", &subtitle[subtitle.len().saturating_sub(max_sub - 1)..])
    } else if s_len > max_sub {
        String::new()
    } else {
        subtitle.to_string()
    };
    let pad = w.saturating_sub(t_len + sub_display.chars().count());

    let line = Line::from(vec![
        Span::styled(
            title,
            Style::default()
                .fg(accent)
                .add_modifier(Modifier::BOLD),
        ),
        Span::raw(" ".repeat(pad)),
        Span::styled(sub_display, Style::default().fg(theme::TEXT_PRIMARY)),
    ]);

    Paragraph::new(line)
        .style(Style::default().bg(theme::BG_BASE))
        .render(Rect::new(area.x, area.y, area.width, 1), buf);

    // Subtle horizontal rule
    let rule = "─".repeat(w);
    Paragraph::new(Line::from(Span::styled(
        rule,
        Style::default().fg(theme::BORDER_SUBTLE),
    )))
    .style(Style::default().bg(theme::BG_BASE))
    .render(Rect::new(area.x, area.y + 1, area.width, 1), buf);
}

pub fn render_cpu_view(
    area: Rect,
    buf: &mut Buffer,
    cpu: &CpuStats,
    view_mode: CpuViewMode,
    show_kernel: bool,
) {
    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(2),
            Constraint::Min(10),
            Constraint::Length(9),
        ])
        .split(area);

    render_header(chunks[0], buf, "CPU", &cpu.model_name, theme::CPU_LINE);

    match view_mode {
        CpuViewMode::Overall => {
            let (data_buf0, data_buf1) = cpu.history.as_slices();
            let mut primary = Vec::with_capacity(data_buf0.len() + data_buf1.len());
            primary.extend_from_slice(data_buf0);
            primary.extend_from_slice(data_buf1);

            let (k0, k1) = cpu.kernel_history.as_slices();
            let mut kernel = Vec::with_capacity(k0.len() + k1.len());
            kernel.extend_from_slice(k0);
            kernel.extend_from_slice(k1);

            let mut graph = BrailleGraph::new(&primary, 100.0, theme::CPU_LINE, theme::CPU_FILL);
            if show_kernel {
                graph = graph.secondary(&kernel, theme::CPU_KERNEL, true);
            }
            let top_left = if show_kernel {
                "% Utilization (dashed: Kernel times)"
            } else {
                "% Utilization"
            };
            render_labeled_graph(
                chunks[1],
                buf,
                top_left,
                "100%",
                "60 seconds",
                "0",
                graph,
            );
        }
        CpuViewMode::LogicalProcessors => {
            render_cpu_logical_grid(chunks[1], buf, cpu);
        }
    }

    render_cpu_stats(chunks[2], buf, cpu, show_kernel);
}

fn render_cpu_logical_grid(area: Rect, buf: &mut Buffer, cpu: &CpuStats) {
    let n = cpu.per_core_history.len().max(1);
    let cols = if n <= 2 {
        n
    } else if n <= 4 {
        2
    } else if n <= 8 {
        4
    } else if n <= 12 {
        4
    } else if n <= 16 {
        4
    } else {
        6
    };
    let rows = n.div_ceil(cols);

    let row_constraints: Vec<Constraint> =
        (0..rows).map(|_| Constraint::Ratio(1, rows as u32)).collect();
    let row_rects = Layout::default()
        .direction(Direction::Vertical)
        .constraints(row_constraints)
        .split(area);

    for r in 0..rows {
        let col_constraints: Vec<Constraint> =
            (0..cols).map(|_| Constraint::Ratio(1, cols as u32)).collect();
        let col_rects = Layout::default()
            .direction(Direction::Horizontal)
            .constraints(col_constraints)
            .split(row_rects[r]);

        for c in 0..cols {
            let idx = r * cols + c;
            if idx >= n {
                continue;
            }
            let cell_area = col_rects[c];
            if cell_area.width < 6 || cell_area.height < 4 {
                continue;
            }
            let padded = Rect::new(
                cell_area.x,
                cell_area.y,
                cell_area.width.saturating_sub(1),
                cell_area.height,
            );
            let pct = cpu.per_core_pct.get(idx).copied().unwrap_or(0.0);
            let hist = cpu.per_core_history[idx].to_vec();
            let graph = BrailleGraph::new(&hist, 100.0, theme::CPU_LINE, theme::CPU_FILL)
                .show_grid(false);

            let top_l = format!("CPU {}", idx);
            let top_r = format!("{:.0}%", pct);
            if padded.height >= 5 {
                render_labeled_graph(padded, buf, &top_l, &top_r, "", "", graph);
            } else {
                graph.render(padded, buf);
            }
        }
    }
}

fn render_cpu_stats(area: Rect, buf: &mut Buffer, cpu: &CpuStats, show_kernel: bool) {
    let cols = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([Constraint::Percentage(52), Constraint::Percentage(48)])
        .split(area);

    let left = cols[0];
    let left_rows = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(3),
            Constraint::Length(3),
            Constraint::Length(3),
        ])
        .split(left);

    let r0 = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([Constraint::Ratio(1, 2), Constraint::Ratio(1, 2)])
        .split(left_rows[0]);
    let util_str = if show_kernel {
        format!("{:.0}% (Kernel {:.0}%)", cpu.utilization_pct, cpu.kernel_pct)
    } else {
        format!("{:.0}%", cpu.utilization_pct)
    };
    render_big_stat(r0[0], buf, "Utilization", &util_str, theme::CPU_LINE);
    render_big_stat(
        r0[1],
        buf,
        "Speed",
        &format_ghz(cpu.current_speed_mhz),
        theme::TEXT_PRIMARY,
    );

    let r1 = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([
            Constraint::Ratio(1, 3),
            Constraint::Ratio(1, 3),
            Constraint::Ratio(1, 3),
        ])
        .split(left_rows[1]);
    render_big_stat(
        r1[0],
        buf,
        "Processes",
        &cpu.processes.to_string(),
        theme::TEXT_PRIMARY,
    );
    render_big_stat(
        r1[1],
        buf,
        "Threads",
        &cpu.total_threads.to_string(),
        theme::TEXT_PRIMARY,
    );
    render_big_stat(
        r1[2],
        buf,
        "Handles",
        &cpu.open_handles.to_string(),
        theme::TEXT_PRIMARY,
    );

    let r2 = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([Constraint::Ratio(1, 2), Constraint::Ratio(1, 2)])
        .split(left_rows[2]);
    render_big_stat(
        r2[0],
        buf,
        "Up time",
        &format_uptime(cpu.uptime_secs),
        theme::TEXT_PRIMARY,
    );
    render_big_stat(
        r2[1],
        buf,
        "Load avg (1/5/15m)",
        &format!(
            "{:.2}  {:.2}  {:.2}",
            cpu.load_avg[0], cpu.load_avg[1], cpu.load_avg[2]
        ),
        theme::TEXT_PRIMARY,
    );

    let base_spd = cpu
        .base_speed_mhz
        .map(format_ghz)
        .unwrap_or_else(|| "N/A".to_string());
    let specs = vec![
        ("Base speed", base_spd),
        ("Sockets", cpu.sockets.to_string()),
        ("Cores", cpu.physical_cores.to_string()),
        ("Logical processors", cpu.logical_processors.to_string()),
        ("Virtualization", cpu.virtualization.clone()),
        ("L1 cache", format_bytes_iec(cpu.l1_cache_bytes)),
        ("L2 cache", format_bytes_iec(cpu.l2_cache_bytes)),
        ("L3 cache", format_bytes_iec(cpu.l3_cache_bytes)),
    ];
    render_spec_rows(cols[1], buf, &specs);
}

pub fn render_memory_view(area: Rect, buf: &mut Buffer, mem: &MemoryStats) {
    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(2),
            Constraint::Min(9),
            Constraint::Length(3),
            Constraint::Length(8),
        ])
        .split(area);

    let total_str = format_bytes_iec(mem.total_bytes);
    render_header(
        chunks[0],
        buf,
        "Memory",
        &format!("{} {}", total_str, mem.mem_type_label),
        theme::MEM_LINE,
    );

    let hist = mem.history_pct.to_vec();
    let graph = BrailleGraph::new(&hist, 100.0, theme::MEM_LINE, theme::MEM_FILL);
    render_labeled_graph(
        chunks[1],
        buf,
        "Memory usage",
        &total_str,
        "60 seconds",
        "0",
        graph,
    );

    let comp_area = Rect::new(
        chunks[2].x,
        chunks[2].y,
        chunks[2].width,
        chunks[2].height.min(2),
    );
    render_memory_composition_bar(
        comp_area,
        buf,
        mem.in_use_bytes,
        mem.modified_bytes,
        mem.standby_bytes,
        mem.free_bytes,
        mem.total_bytes,
    );

    let cols = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([Constraint::Percentage(52), Constraint::Percentage(48)])
        .split(chunks[3]);

    let left_rows = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(3),
            Constraint::Length(3),
            Constraint::Length(2),
        ])
        .split(cols[0]);

    let r0 = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([Constraint::Ratio(1, 2), Constraint::Ratio(1, 2)])
        .split(left_rows[0]);
    let in_use_pct = (mem.in_use_bytes as f64 / mem.total_bytes.max(1) as f64) * 100.0;
    render_big_stat(
        r0[0],
        buf,
        "In use",
        &format!("{} ({:.0}%)", format_bytes_iec(mem.in_use_bytes), in_use_pct),
        theme::MEM_LINE,
    );
    render_big_stat(
        r0[1],
        buf,
        "Available",
        &format_bytes_iec(mem.available_bytes),
        theme::TEXT_PRIMARY,
    );

    let r1 = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([Constraint::Ratio(1, 2), Constraint::Ratio(1, 2)])
        .split(left_rows[1]);
    render_big_stat(
        r1[0],
        buf,
        "Committed",
        &format!(
            "{} / {}",
            format_bytes_iec(mem.committed_bytes),
            format_bytes_iec(mem.commit_limit_bytes)
        ),
        theme::TEXT_PRIMARY,
    );
    render_big_stat(
        r1[1],
        buf,
        "Cached (Standby)",
        &format_bytes_iec(mem.standby_bytes + mem.modified_bytes),
        theme::TEXT_PRIMARY,
    );

    let r2 = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([Constraint::Ratio(1, 2), Constraint::Ratio(1, 2)])
        .split(left_rows[2]);
    render_big_stat(
        r2[0],
        buf,
        "Paged pool",
        &format_bytes_iec(mem.paged_pool_bytes),
        theme::TEXT_PRIMARY,
    );
    render_big_stat(
        r2[1],
        buf,
        "Non-paged pool",
        &format_bytes_iec(mem.non_paged_pool_bytes),
        theme::TEXT_PRIMARY,
    );

    let specs = vec![
        ("Total physical", format_bytes_iec(mem.total_bytes)),
        ("Free (unused)", format_bytes_iec(mem.free_bytes)),
        ("Modified (dirty)", format_bytes_iec(mem.modified_bytes)),
        (
            "Swap used",
            format!(
                "{} / {}",
                format_bytes_iec(mem.swap_used_bytes),
                format_bytes_iec(mem.swap_total_bytes)
            ),
        ),
        ("Zswap compressed", format_bytes_iec(mem.zram_used_bytes)),
        (
            "Hardware corrupted",
            format_bytes_iec(mem.hardware_corrupted_bytes),
        ),
    ];
    render_spec_rows(cols[1], buf, &specs);
}

pub fn render_disk_view(area: Rect, buf: &mut Buffer, disk: &DiskStats) {
    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(2),
            Constraint::Percentage(45),
            Constraint::Percentage(30),
            Constraint::Length(7),
        ])
        .split(area);

    let title = if disk.is_virtual {
        format!("Disk ({})", disk.id)
    } else {
        format!("Disk {} ({})", disk.display_idx, disk.id)
    };
    render_header(chunks[0], buf, &title, &disk.model, theme::DISK_LINE);

    // Graph 1: Active time %
    let active_hist = disk.active_history.to_vec();
    let g_active = BrailleGraph::new(&active_hist, 100.0, theme::DISK_LINE, theme::DISK_FILL);
    render_labeled_graph(
        chunks[1],
        buf,
        "Active time",
        "100%",
        "60 seconds",
        "0",
        g_active,
    );

    // Graph 2: Disk transfer rate (Read solid + Write dashed)
    let read_hist = disk.read_history.to_vec();
    let write_hist = disk.write_history.to_vec();
    let peak = disk
        .read_history
        .max_val()
        .max(disk.write_history.max_val());
    let ceil = nice_disk_ceiling_bytes(peak);
    let g_xfer = BrailleGraph::new(&read_hist, ceil, theme::DISK_LINE, theme::DISK_FILL)
        .secondary(&write_hist, theme::DISK_WRITE, true);
    render_labeled_graph(
        chunks[2],
        buf,
        "Disk transfer rate (solid: Read, dashed: Write)",
        &format_rate_bytes(ceil),
        "60 seconds",
        "0",
        g_xfer,
    );

    // Bottom stats
    let cols = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([Constraint::Percentage(50), Constraint::Percentage(50)])
        .split(chunks[3]);

    let left_rows = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Length(3), Constraint::Length(3)])
        .split(cols[0]);

    let r0 = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([Constraint::Ratio(1, 2), Constraint::Ratio(1, 2)])
        .split(left_rows[0]);
    render_big_stat(
        r0[0],
        buf,
        "Active time",
        &format!("{:.0}%", disk.active_pct),
        theme::DISK_LINE,
    );
    render_big_stat(
        r0[1],
        buf,
        "Average response time",
        &format!("{:.1} ms", disk.avg_response_ms),
        theme::TEXT_PRIMARY,
    );

    let r1 = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([Constraint::Ratio(1, 2), Constraint::Ratio(1, 2)])
        .split(left_rows[1]);
    render_big_stat(
        r1[0],
        buf,
        "Read speed",
        &format_rate_bytes(disk.read_bytes_sec),
        theme::DISK_LINE,
    );
    render_big_stat(
        r1[1],
        buf,
        "Write speed",
        &format_rate_bytes(disk.write_bytes_sec),
        theme::DISK_WRITE,
    );

    let mnts = if disk.mount_points.is_empty() {
        "Unmounted".to_string()
    } else {
        disk.mount_points.join(", ")
    };
    let formatted_str = if disk.formatted_bytes > 0 {
        format!(
            "{} ({} used)",
            format_bytes_si(disk.formatted_bytes),
            format_bytes_si(disk.used_bytes)
        )
    } else {
        "N/A".to_string()
    };
    let specs = vec![
        ("Capacity", format_bytes_si(disk.capacity_bytes)),
        ("Formatted", formatted_str),
        (
            "System disk",
            if disk.is_system_disk { "Yes" } else { "No" }.to_string(),
        ),
        (
            "Page / Swap",
            if disk.has_swap { "Yes" } else { "No" }.to_string(),
        ),
        ("Type", disk.media_type.clone()),
        ("Mount points", mnts),
    ];
    render_spec_rows(cols[1], buf, &specs);
}

pub fn render_network_view(area: Rect, buf: &mut Buffer, net: &NetworkStats) {
    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(2),
            Constraint::Min(10),
            Constraint::Length(8),
        ])
        .split(area);

    let state_tag = if net.is_up { "Connected" } else { "Disconnected" };
    render_header(
        chunks[0],
        buf,
        &net.kind_label,
        &format!("{} ({})", net.iface, state_tag),
        theme::NET_RX_LINE,
    );

    let rx_hist = net.rx_history_kbps.to_vec();
    let tx_hist = net.tx_history_kbps.to_vec();
    let peak = net
        .rx_history_kbps
        .max_val()
        .max(net.tx_history_kbps.max_val());
    let ceil = nice_net_ceiling_kbps(peak);

    let graph = BrailleGraph::new(&rx_hist, ceil, theme::NET_RX_LINE, theme::NET_RX_FILL)
        .secondary(&tx_hist, theme::NET_TX_LINE, true);
    render_labeled_graph(
        chunks[1],
        buf,
        "Throughput (solid: Receive, dashed: Send)",
        &format_rate_bits_from_kbps(ceil),
        "60 seconds",
        "0",
        graph,
    );

    let cols = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([Constraint::Percentage(46), Constraint::Percentage(54)])
        .split(chunks[2]);

    let left_rows = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Length(3), Constraint::Length(3)])
        .split(cols[0]);

    let r0 = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([Constraint::Ratio(1, 2), Constraint::Ratio(1, 2)])
        .split(left_rows[0]);
    let send_kbps = (net.tx_bytes_sec * 8.0) / 1000.0;
    let recv_kbps = (net.rx_bytes_sec * 8.0) / 1000.0;
    render_big_stat(
        r0[0],
        buf,
        "Send",
        &format_rate_bits_from_kbps(send_kbps),
        theme::NET_TX_LINE,
    );
    render_big_stat(
        r0[1],
        buf,
        "Receive",
        &format_rate_bits_from_kbps(recv_kbps),
        theme::NET_RX_LINE,
    );

    let r1 = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([Constraint::Ratio(1, 2), Constraint::Ratio(1, 2)])
        .split(left_rows[1]);
    render_big_stat(
        r1[0],
        buf,
        "Packets/s (Rx / Tx)",
        &format!("{:.0} / {:.0}", net.rx_packets_sec, net.tx_packets_sec),
        theme::TEXT_PRIMARY,
    );
    render_big_stat(
        r1[1],
        buf,
        "Drops / Errors",
        &format!(
            "{} / {}",
            net.rx_drops + net.tx_drops,
            net.rx_errors + net.tx_errors
        ),
        theme::TEXT_PRIMARY,
    );

    let link_spd = net
        .link_speed_mbps
        .map(|s| {
            if s >= 1000 {
                format!("{:.1} Gbps", s as f64 / 1000.0)
            } else {
                format!("{} Mbps", s)
            }
        })
        .unwrap_or_else(|| "N/A".to_string());
    let ipv4_str = if net.ipv4.is_empty() {
        "None".to_string()
    } else {
        net.ipv4.join(", ")
    };
    let ipv6_str = net
        .ipv6
        .first()
        .cloned()
        .unwrap_or_else(|| "None".to_string());

    let specs = vec![
        ("Adapter name", net.iface.clone()),
        ("Connection type", net.kind_label.clone()),
        ("Link speed", link_spd),
        ("MAC address", net.mac_address.clone()),
        ("IPv4 address", ipv4_str),
        ("IPv6 address", ipv6_str),
    ];
    render_spec_rows(cols[1], buf, &specs);
}

pub fn render_gpu_view(area: Rect, buf: &mut Buffer, gpu: &GpuStats, view_mode: GpuViewMode) {
    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(2),
            Constraint::Min(10),
            Constraint::Length(8),
        ])
        .split(area);

    render_header(
        chunks[0],
        buf,
        &format!("GPU {}", gpu.display_idx),
        &gpu.name,
        theme::GPU_LINE,
    );

    match view_mode {
        GpuViewMode::MultiEngine => {
            let v_halves = Layout::default()
                .direction(Direction::Vertical)
                .constraints([Constraint::Percentage(50), Constraint::Percentage(50)])
                .split(chunks[1]);

            let top_pair = Layout::default()
                .direction(Direction::Horizontal)
                .constraints([Constraint::Percentage(50), Constraint::Percentage(50)])
                .split(v_halves[0]);
            let bot_pair = Layout::default()
                .direction(Direction::Horizontal)
                .constraints([Constraint::Percentage(50), Constraint::Percentage(50)])
                .split(v_halves[1]);

            let pad = |r: Rect| Rect::new(r.x, r.y, r.width.saturating_sub(1), r.height);

            let h3d = gpu.history_3d.to_vec();
            render_labeled_graph(
                pad(top_pair[0]),
                buf,
                "3D / Compute",
                &format!("{:.0}%", gpu.util_3d_pct),
                "",
                "",
                BrailleGraph::new(&h3d, 100.0, theme::GPU_LINE, theme::GPU_FILL),
            );

            let hmem = gpu.history_mem_ctrl.to_vec();
            render_labeled_graph(
                top_pair[1],
                buf,
                "Memory Controller",
                &format!("{:.0}%", gpu.util_mem_ctrl_pct),
                "",
                "",
                BrailleGraph::new(&hmem, 100.0, theme::GPU_LINE, theme::GPU_FILL),
            );

            let henc = gpu.history_encode.to_vec();
            let hdec = gpu.history_decode.to_vec();
            render_labeled_graph(
                pad(bot_pair[0]),
                buf,
                "Video Encode / Decode",
                &format!("{:.0}% / {:.0}%", gpu.util_encode_pct, gpu.util_decode_pct),
                "60 seconds",
                "0",
                BrailleGraph::new(&henc, 100.0, theme::GPU_LINE, theme::GPU_FILL)
                    .secondary(&hdec, theme::DISK_WRITE, true),
            );

            let hvram = gpu.history_vram_pct.to_vec();
            let vram_label = if gpu.vram_total_bytes > 0 {
                format!(
                    "{} / {}",
                    format_bytes_iec(gpu.vram_used_bytes),
                    format_bytes_iec(gpu.vram_total_bytes)
                )
            } else {
                "N/A".to_string()
            };
            render_labeled_graph(
                bot_pair[1],
                buf,
                "Dedicated GPU memory",
                &vram_label,
                "60 seconds",
                "0",
                BrailleGraph::new(&hvram, 100.0, theme::GPU_LINE, theme::GPU_FILL),
            );
        }
        GpuViewMode::Combined => {
            let h3d = gpu.history_3d.to_vec();
            render_labeled_graph(
                chunks[1],
                buf,
                "Overall GPU Utilization (3D / Compute)",
                "100%",
                "60 seconds",
                "0",
                BrailleGraph::new(&h3d, 100.0, theme::GPU_LINE, theme::GPU_FILL),
            );
        }
    }

    let cols = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([Constraint::Percentage(52), Constraint::Percentage(48)])
        .split(chunks[2]);

    let left_rows = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Length(3), Constraint::Length(3)])
        .split(cols[0]);

    let r0 = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([Constraint::Ratio(1, 2), Constraint::Ratio(1, 2)])
        .split(left_rows[0]);
    render_big_stat(
        r0[0],
        buf,
        "Utilization",
        &format!("{:.0}%", gpu.util_3d_pct),
        theme::GPU_LINE,
    );
    let temp_str = gpu
        .temp_c
        .map(|t| format!("{:.0} °C", t))
        .unwrap_or_else(|| "N/A".to_string());
    render_big_stat(r0[1], buf, "GPU Temperature", &temp_str, theme::GPU_TEMP);

    let r1 = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([Constraint::Ratio(1, 2), Constraint::Ratio(1, 2)])
        .split(left_rows[1]);
    let vram_str = if gpu.vram_total_bytes > 0 {
        format!(
            "{} / {}",
            format_bytes_iec(gpu.vram_used_bytes),
            format_bytes_iec(gpu.vram_total_bytes)
        )
    } else {
        "N/A".to_string()
    };
    render_big_stat(
        r1[0],
        buf,
        "Dedicated GPU memory",
        &vram_str,
        theme::TEXT_PRIMARY,
    );
    let shared_str = if gpu.shared_total_bytes > 0 {
        format!(
            "{} / {}",
            format_bytes_iec(gpu.shared_used_bytes),
            format_bytes_iec(gpu.shared_total_bytes)
        )
    } else if let (Some(p), Some(lim)) = (gpu.power_draw_w, gpu.power_limit_w) {
        format!("{:.0} / {:.0} W", p, lim)
    } else if let Some(p) = gpu.power_draw_w {
        format!("{:.1} W", p)
    } else {
        "N/A".to_string()
    };
    let shared_lbl = if gpu.shared_total_bytes > 0 {
        "Shared GPU memory"
    } else {
        "Power draw"
    };
    render_big_stat(r1[1], buf, shared_lbl, &shared_str, theme::TEXT_PRIMARY);

    let clk_gfx = gpu
        .clock_gfx_mhz
        .map(|m| format!("{} MHz", m))
        .unwrap_or_else(|| "N/A".to_string());
    let clk_mem = gpu
        .clock_mem_mhz
        .map(|m| format!("{} MHz", m))
        .unwrap_or_else(|| "N/A".to_string());
    let fan_str = gpu
        .fan_pct
        .map(|f| format!("{:.0}%", f))
        .unwrap_or_else(|| "Integrated / Passive".to_string());

    let specs = vec![
        ("Driver version", gpu.driver_version.clone()),
        ("PCIe link", gpu.pcie_link.clone()),
        ("Core clock", clk_gfx),
        ("Memory clock", clk_mem),
        ("Fan speed", fan_str),
        ("PCI location", gpu.bus_id.clone()),
    ];
    render_spec_rows(cols[1], buf, &specs);
}
