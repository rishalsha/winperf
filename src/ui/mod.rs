pub mod theme;
pub mod views;
pub mod widgets;

use ratatui::buffer::Buffer;
use ratatui::layout::{Constraint, Direction, Layout, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Borders, Paragraph, Widget};
use ratatui::Frame;

use crate::app::AppState;
use crate::model::{ResourceKind, SystemSnapshot, UpdateSpeed};
use crate::util::{
    format_bytes_iec, format_ghz, format_rate_bits_from_kbps, nice_net_ceiling_kbps,
};

use widgets::BrailleGraph;

pub struct SidebarEntry {
    pub kind: ResourceKind,
    pub title: String,
    pub line1: String,
    pub line2: String,
    pub accent: Color,
    pub fill: Color,
    pub spark: Vec<f64>,
    pub spark_secondary: Option<Vec<f64>>,
    pub spark_max: f64,
    pub sec_color: Color,
}

pub fn build_sidebar_entries(snap: &SystemSnapshot, show_virtual: bool) -> Vec<SidebarEntry> {
    let mut entries = Vec::new();

    // 1. CPU
    entries.push(SidebarEntry {
        kind: ResourceKind::Cpu,
        title: "CPU".to_string(),
        line1: format!(
            "{:.0}%  {}",
            snap.cpu.utilization_pct,
            format_ghz(snap.cpu.current_speed_mhz)
        ),
        line2: format!(
            "{}C/{}T  Load {:.2}",
            snap.cpu.physical_cores, snap.cpu.logical_processors, snap.cpu.load_avg[0]
        ),
        accent: theme::CPU_LINE,
        fill: theme::CPU_FILL,
        spark: snap.cpu.history.to_vec(),
        spark_secondary: None,
        spark_max: 100.0,
        sec_color: theme::CPU_KERNEL,
    });

    // 2. Memory
    let mem_pct =
        (snap.memory.in_use_bytes as f64 / snap.memory.total_bytes.max(1) as f64) * 100.0;
    let mem_gib = snap.memory.in_use_bytes as f64 / (1024.0 * 1024.0 * 1024.0);
    let tot_gib = snap.memory.total_bytes as f64 / (1024.0 * 1024.0 * 1024.0);
    entries.push(SidebarEntry {
        kind: ResourceKind::Memory,
        title: "Memory".to_string(),
        line1: format!("{:.1}/{:.1} GiB ({:.0}%)", mem_gib, tot_gib, mem_pct),
        line2: format!("Avail {}", format_bytes_iec(snap.memory.available_bytes)),
        accent: theme::MEM_LINE,
        fill: theme::MEM_FILL,
        spark: snap.memory.history_pct.to_vec(),
        spark_secondary: None,
        spark_max: 100.0,
        sec_color: theme::MEM_LINE,
    });

    // 3. Disks
    for d in &snap.disks {
        if d.is_virtual && !show_virtual {
            continue;
        }
        let title = if d.is_virtual {
            format!("Disk ({})", d.id)
        } else {
            format!("Disk {} ({})", d.display_idx, d.id)
        };
        let sub = if d.is_system_disk {
            "System".to_string()
        } else if let Some(m) = d.mount_points.first() {
            m.clone()
        } else {
            d.model.chars().take(18).collect()
        };
        entries.push(SidebarEntry {
            kind: ResourceKind::Disk(d.id.clone()),
            title,
            line1: format!("{}  {:.0}%", d.media_type, d.active_pct),
            line2: sub,
            accent: theme::DISK_LINE,
            fill: theme::DISK_FILL,
            spark: d.active_history.to_vec(),
            spark_secondary: None,
            spark_max: 100.0,
            sec_color: theme::DISK_WRITE,
        });
    }

    // 4. Networks
    for n in &snap.networks {
        if n.is_virtual && !show_virtual {
            continue;
        }
        let send_kbps = (n.tx_bytes_sec * 8.0) / 1000.0;
        let recv_kbps = (n.rx_bytes_sec * 8.0) / 1000.0;
        let peak = n
            .rx_history_kbps
            .max_val()
            .max(n.tx_history_kbps.max_val());
        let ceil = nice_net_ceiling_kbps(peak);
        entries.push(SidebarEntry {
            kind: ResourceKind::Network(n.iface.clone()),
            title: format!("{} ({})", n.kind_label, n.iface),
            line1: format!(
                "S:{} R:{}",
                format_rate_bits_from_kbps(send_kbps),
                format_rate_bits_from_kbps(recv_kbps)
            ),
            line2: if n.is_up {
                n.ipv4.first().cloned().unwrap_or_else(|| "Up".to_string())
            } else {
                "Disconnected".to_string()
            },
            accent: theme::NET_RX_LINE,
            fill: theme::NET_RX_FILL,
            spark: n.rx_history_kbps.to_vec(),
            spark_secondary: Some(n.tx_history_kbps.to_vec()),
            spark_max: ceil,
            sec_color: theme::NET_TX_LINE,
        });
    }

    // 5. GPUs
    for g in &snap.gpus {
        let temp_part = g
            .temp_c
            .map(|t| format!(" ({:.0}°C)", t))
            .unwrap_or_default();
        entries.push(SidebarEntry {
            kind: ResourceKind::Gpu(g.id.clone()),
            title: format!("GPU {}", g.display_idx),
            line1: format!("{:.0}%{}", g.util_3d_pct, temp_part),
            line2: g.name.clone(),
            accent: theme::GPU_LINE,
            fill: theme::GPU_FILL,
            spark: g.history_3d.to_vec(),
            spark_secondary: None,
            spark_max: 100.0,
            sec_color: theme::GPU_LINE,
        });
    }

    entries
}

pub fn render_app(f: &mut Frame<'_>, app: &mut AppState) {
    let full = f.area();
    let buf = f.buffer_mut();

    // Fill entire terminal background
    for y in full.y..full.y + full.height {
        for x in full.x..full.x + full.width {
            if let Some(c) = buf.cell_mut((x, y)) {
                c.set_char(' ');
                c.set_bg(theme::BG_BASE);
                c.set_fg(theme::TEXT_PRIMARY);
            }
        }
    }

    let root = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(2),
            Constraint::Min(10),
            Constraint::Length(1),
        ])
        .split(full);

    let Some(snap) = app.snapshot.as_ref() else {
        Paragraph::new("Collecting system performance telemetry...")
            .style(Style::default().fg(theme::TEXT_MUTED).bg(theme::BG_BASE))
            .render(root[1], buf);
        return;
    };

    render_top_bar(root[0], buf, snap, app);

    let entries = build_sidebar_entries(snap, app.show_virtual);
    app.sidebar_hitboxes.clear();

    if app.summary_mode {
        // Summary View: Full-width cards (like double-clicking Task Manager Performance tab!)
        render_sidebar_list(
            root[1],
            buf,
            &entries,
            &app.selected,
            &mut app.sidebar_scroll,
            &mut app.sidebar_hitboxes,
            true,
        );
    } else {
        let sidebar_w = 34u16.min(full.width / 3).max(24);
        let body = Layout::default()
            .direction(Direction::Horizontal)
            .constraints([Constraint::Length(sidebar_w), Constraint::Min(30)])
            .split(root[1]);

        render_sidebar_list(
            body[0],
            buf,
            &entries,
            &app.selected,
            &mut app.sidebar_scroll,
            &mut app.sidebar_hitboxes,
            false,
        );

        // Right main pane with comfortable padding
        let main_area = Rect::new(
            body[1].x + 1,
            body[1].y,
            body[1].width.saturating_sub(2),
            body[1].height,
        );
        app.main_pane_rect = main_area;
        render_main_pane(main_area, buf, snap, app);
    }

    render_footer(root[2], buf, app);
}

fn render_top_bar(area: Rect, buf: &mut Buffer, snap: &SystemSnapshot, app: &AppState) {
    let w = area.width as usize;
    let speed_badge = match app.update_speed {
        UpdateSpeed::Paused => Span::styled(
            " ⏸ PAUSED ",
            Style::default()
                .fg(Color::Black)
                .bg(Color::Rgb(250, 204, 21))
                .add_modifier(Modifier::BOLD),
        ),
        spd => Span::styled(
            format!(" ● {} ", spd.label()),
            Style::default().fg(theme::TEXT_MUTED).bg(theme::BG_HEADER),
        ),
    };

    let host_info = format!(" {} • Linux {} ", snap.hostname, snap.kernel);

    let left_spans = vec![
        Span::styled(
            " Task Manager ",
            Style::default()
                .fg(theme::TEXT_PRIMARY)
                .bg(theme::BG_HEADER)
                .add_modifier(Modifier::BOLD),
        ),
        Span::styled("│", Style::default().fg(theme::BORDER_SUBTLE).bg(theme::BG_HEADER)),
        Span::styled(
            " Performance ",
            Style::default()
                .fg(theme::CPU_LINE)
                .bg(theme::BG_SELECTED)
                .add_modifier(Modifier::BOLD),
        ),
        Span::styled("│ ", Style::default().fg(theme::BORDER_SUBTLE).bg(theme::BG_HEADER)),
        speed_badge,
    ];

    let left_len: usize = left_spans.iter().map(|s| s.content.chars().count()).sum();
    let right_len = host_info.chars().count();
    let pad = w.saturating_sub(left_len + right_len);

    let mut all_spans = left_spans;
    if pad > 0 {
        all_spans.push(Span::styled(
            " ".repeat(pad),
            Style::default().bg(theme::BG_HEADER),
        ));
    }
    if left_len + right_len <= w {
        all_spans.push(Span::styled(
            host_info,
            Style::default().fg(theme::TEXT_DIM).bg(theme::BG_HEADER),
        ));
    }

    Paragraph::new(Line::from(all_spans))
        .style(Style::default().bg(theme::BG_HEADER))
        .render(Rect::new(area.x, area.y, area.width, 1), buf);

    Paragraph::new(Line::from(Span::styled(
        "─".repeat(w),
        Style::default().fg(theme::BORDER_SUBTLE),
    )))
    .style(Style::default().bg(theme::BG_BASE))
    .render(Rect::new(area.x, area.y + 1, area.width, 1), buf);
}

fn render_sidebar_list(
    area: Rect,
    buf: &mut Buffer,
    entries: &[SidebarEntry],
    selected: &ResourceKind,
    scroll: &mut usize,
    hitboxes: &mut Vec<(Rect, ResourceKind)>,
    wide_summary: bool,
) {
    let block = Block::default()
        .borders(Borders::RIGHT)
        .border_style(Style::default().fg(theme::BORDER_SUBTLE).bg(theme::BG_SIDEBAR))
        .style(Style::default().bg(theme::BG_SIDEBAR));
    let inner = if wide_summary {
        area
    } else {
        let i = block.inner(area);
        block.render(area, buf);
        i
    };

    if inner.height < 4 || inner.width < 16 {
        return;
    }

    let card_h: u16 = 4;
    let visible_cards = (inner.height / card_h).max(1) as usize;

    // Ensure selected item stays within visible scroll window
    if let Some(sel_idx) = entries.iter().position(|e| &e.kind == selected) {
        if sel_idx < *scroll {
            *scroll = sel_idx;
        } else if sel_idx >= *scroll + visible_cards {
            *scroll = sel_idx + 1 - visible_cards;
        }
    }
    let max_scroll = entries.len().saturating_sub(visible_cards);
    if *scroll > max_scroll {
        *scroll = max_scroll;
    }

    for (vis_i, entry) in entries.iter().skip(*scroll).take(visible_cards).enumerate() {
        let card_rect = Rect::new(
            inner.x,
            inner.y + (vis_i as u16) * card_h,
            inner.width,
            card_h,
        );
        let is_selected = &entry.kind == selected;
        let bg = if is_selected {
            theme::BG_SELECTED
        } else if wide_summary {
            theme::BG_BASE
        } else {
            theme::BG_SIDEBAR
        };

        // Paint card background
        for y in card_rect.y..card_rect.y + card_rect.height {
            for x in card_rect.x..card_rect.x + card_rect.width {
                if let Some(c) = buf.cell_mut((x, y)) {
                    c.set_char(' ');
                    c.set_bg(bg);
                }
            }
        }

        // Left selection accent bar
        if is_selected {
            for y in card_rect.y..card_rect.y + card_rect.height {
                if let Some(c) = buf.cell_mut((card_rect.x, y)) {
                    c.set_char('▌');
                    c.set_fg(entry.accent);
                    c.set_bg(bg);
                }
            }
        }

        let spark_w: u16 = if wide_summary {
            (card_rect.width / 3).clamp(16, 40)
        } else {
            11
        };
        let spark_area = Rect::new(card_rect.x + 1, card_rect.y, spark_w, 3);
        let mut spark = BrailleGraph::new(&entry.spark, entry.spark_max, entry.accent, entry.fill)
            .show_grid(false)
            .border_color(if is_selected {
                entry.accent
            } else {
                theme::BORDER_SUBTLE
            })
            .bg_color(bg);
        if let Some(sec) = &entry.spark_secondary {
            spark = spark.secondary(sec, entry.sec_color, true);
        }
        spark.render(spark_area, buf);

        let text_x = spark_area.x + spark_area.width + 1;
        let text_w = card_rect
            .width
            .saturating_sub(spark_area.width + 2);
        let text_area = Rect::new(text_x, card_rect.y, text_w, 3);

        let trunc = |s: &str| -> String {
            let maxc = text_w as usize;
            if s.chars().count() > maxc && maxc > 1 {
                let mut t: String = s.chars().take(maxc - 1).collect();
                t.push('…');
                t
            } else {
                s.to_string()
            }
        };

        let lines = vec![
            Line::from(Span::styled(
                trunc(&entry.title),
                Style::default()
                    .fg(if is_selected {
                        entry.accent
                    } else {
                        theme::TEXT_PRIMARY
                    })
                    .bg(bg)
                    .add_modifier(Modifier::BOLD),
            )),
            Line::from(Span::styled(
                trunc(&entry.line1),
                Style::default().fg(theme::TEXT_PRIMARY).bg(bg),
            )),
            Line::from(Span::styled(
                trunc(&entry.line2),
                Style::default().fg(theme::TEXT_MUTED).bg(bg),
            )),
        ];
        Paragraph::new(lines)
            .style(Style::default().bg(bg))
            .render(text_area, buf);

        hitboxes.push((card_rect, entry.kind.clone()));
    }

    // Scroll indicator if list overflows
    if entries.len() > visible_cards {
        let ind = format!(
            " {}-{}/{} ",
            *scroll + 1,
            (*scroll + visible_cards).min(entries.len()),
            entries.len()
        );
        let ind_x = inner.x + inner.width.saturating_sub(ind.len() as u16);
        let ind_y = inner.y + inner.height - 1;
        Paragraph::new(Span::styled(
            ind,
            Style::default().fg(theme::TEXT_DIM).bg(theme::BG_SIDEBAR),
        ))
        .render(Rect::new(ind_x, ind_y, inner.width, 1), buf);
    }
}

fn render_main_pane(area: Rect, buf: &mut Buffer, snap: &SystemSnapshot, app: &AppState) {
    match &app.selected {
        ResourceKind::Cpu => {
            views::render_cpu_view(area, buf, &snap.cpu, app.cpu_view, app.show_kernel_times);
        }
        ResourceKind::Memory => {
            views::render_memory_view(area, buf, &snap.memory);
        }
        ResourceKind::Disk(id) => {
            if let Some(d) = snap.disks.iter().find(|d| &d.id == id) {
                views::render_disk_view(area, buf, d);
            } else if let Some(d) = snap.disks.first() {
                views::render_disk_view(area, buf, d);
            }
        }
        ResourceKind::Network(iface) => {
            if let Some(n) = snap.networks.iter().find(|n| &n.iface == iface) {
                views::render_network_view(area, buf, n);
            } else if let Some(n) = snap.networks.first() {
                views::render_network_view(area, buf, n);
            }
        }
        ResourceKind::Gpu(id) => {
            if let Some(g) = snap.gpus.iter().find(|g| &g.id == id) {
                views::render_gpu_view(area, buf, g, app.gpu_view);
            } else if let Some(g) = snap.gpus.first() {
                views::render_gpu_view(area, buf, g, app.gpu_view);
            }
        }
    }
}

fn render_footer(area: Rect, buf: &mut Buffer, app: &AppState) {
    let view_tag = match &app.selected {
        ResourceKind::Cpu => match app.cpu_view {
            crate::model::CpuViewMode::Overall => "Overall",
            crate::model::CpuViewMode::LogicalProcessors => "Logical CPUs",
        },
        ResourceKind::Gpu(_) => match app.gpu_view {
            crate::model::GpuViewMode::MultiEngine => "Multi-Engine",
            crate::model::GpuViewMode::Combined => "Combined",
        },
        _ => "Default",
    };

    let spans = vec![
        Span::styled(" ↑↓/Click", Style::default().fg(theme::CPU_LINE).bg(theme::BG_HEADER)),
        Span::styled(" Select  ", Style::default().fg(theme::TEXT_MUTED).bg(theme::BG_HEADER)),
        Span::styled("v", Style::default().fg(theme::CPU_LINE).bg(theme::BG_HEADER)),
        Span::styled(format!(" View({})  ", view_tag), Style::default().fg(theme::TEXT_MUTED).bg(theme::BG_HEADER)),
        Span::styled("t", Style::default().fg(theme::CPU_LINE).bg(theme::BG_HEADER)),
        Span::styled(
            format!(" Kernel({})  ", if app.show_kernel_times { "On" } else { "Off" }),
            Style::default().fg(theme::TEXT_MUTED).bg(theme::BG_HEADER),
        ),
        Span::styled("Space", Style::default().fg(theme::CPU_LINE).bg(theme::BG_HEADER)),
        Span::styled(" Pause  ", Style::default().fg(theme::TEXT_MUTED).bg(theme::BG_HEADER)),
        Span::styled("+/-", Style::default().fg(theme::CPU_LINE).bg(theme::BG_HEADER)),
        Span::styled(" Speed  ", Style::default().fg(theme::TEXT_MUTED).bg(theme::BG_HEADER)),
        Span::styled("d", Style::default().fg(theme::CPU_LINE).bg(theme::BG_HEADER)),
        Span::styled(
            format!(" Virtual({})  ", if app.show_virtual { "On" } else { "Off" }),
            Style::default().fg(theme::TEXT_MUTED).bg(theme::BG_HEADER),
        ),
        Span::styled("s", Style::default().fg(theme::CPU_LINE).bg(theme::BG_HEADER)),
        Span::styled(" Summary  ", Style::default().fg(theme::TEXT_MUTED).bg(theme::BG_HEADER)),
        Span::styled("q", Style::default().fg(theme::CPU_LINE).bg(theme::BG_HEADER)),
        Span::styled(" Quit", Style::default().fg(theme::TEXT_MUTED).bg(theme::BG_HEADER)),
    ];

    Paragraph::new(Line::from(spans))
        .style(Style::default().bg(theme::BG_HEADER))
        .render(area, buf);
}
