use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Borders, Paragraph, Widget};

use crate::ui::theme;

const BRAILLE_BASE: u32 = 0x2800;

#[inline]
fn braille_bit(dx: usize, dy: usize) -> u8 {
    match (dx, dy) {
        (0, 0) => 0x01,
        (0, 1) => 0x02,
        (0, 2) => 0x04,
        (0, 3) => 0x40,
        (1, 0) => 0x08,
        (1, 1) => 0x10,
        (1, 2) => 0x20,
        (1, 3) => 0x80,
        _ => 0,
    }
}

pub struct BrailleGraph<'a> {
    pub primary: &'a [f64],
    pub secondary: Option<&'a [f64]>,
    pub max_value: f64,
    pub primary_color: Color,
    pub fill_color: Color,
    pub secondary_color: Color,
    pub border_color: Color,
    pub show_grid: bool,
    pub dashed_secondary: bool,
    pub bg_color: Color,
}

impl<'a> BrailleGraph<'a> {
    pub fn new(primary: &'a [f64], max_value: f64, primary_color: Color, fill_color: Color) -> Self {
        Self {
            primary,
            secondary: None,
            max_value: max_value.max(1e-6),
            primary_color,
            fill_color,
            secondary_color: primary_color,
            border_color: primary_color,
            show_grid: true,
            dashed_secondary: true,
            bg_color: theme::BG_BASE,
        }
    }

    pub fn secondary(mut self, data: &'a [f64], color: Color, dashed: bool) -> Self {
        self.secondary = Some(data);
        self.secondary_color = color;
        self.dashed_secondary = dashed;
        self
    }

    pub fn border_color(mut self, color: Color) -> Self {
        self.border_color = color;
        self
    }

    pub fn show_grid(mut self, show: bool) -> Self {
        self.show_grid = show;
        self
    }

    pub fn bg_color(mut self, color: Color) -> Self {
        self.bg_color = color;
        self
    }
}

fn sample_at(data: &[f64], t: f64) -> f64 {
    if data.is_empty() {
        return 0.0;
    }
    if data.len() == 1 {
        return data[0];
    }
    let pos = t * (data.len() - 1) as f64;
    let i0 = (pos.floor() as usize).min(data.len() - 1);
    let i1 = (i0 + 1).min(data.len() - 1);
    let frac = pos - i0 as f64;
    data[i0] * (1.0 - frac) + data[i1] * frac
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum DotLayer {
    Empty = 0,
    Grid = 1,
    Fill = 2,
    Secondary = 3,
    Primary = 4,
}

impl<'a> Widget for BrailleGraph<'a> {
    fn render(self, area: Rect, buf: &mut Buffer) {
        if area.width < 3 || area.height < 3 {
            return;
        }

        let block = Block::default()
            .borders(Borders::ALL)
            .border_style(Style::default().fg(self.border_color).bg(self.bg_color))
            .style(Style::default().bg(self.bg_color));
        let inner = block.inner(area);
        block.render(area, buf);

        if inner.width == 0 || inner.height == 0 {
            return;
        }

        let w = inner.width as usize;
        let h = inner.height as usize;
        let px_w = w * 2;
        let px_h = h * 4;

        let mut masks = vec![0u8; w * h];
        let mut layers = vec![DotLayer::Empty; w * h];

        let mut set_dot = |px: usize, py: usize, layer: DotLayer| {
            if px >= px_w || py >= px_h {
                return;
            }
            let cx = px / 2;
            let cy = py / 4;
            let dx = px % 2;
            let dy = py % 4;
            let idx = cy * w + cx;
            // If a higher-priority curve touches this cell, keep higher priority color and add dot
            masks[idx] |= braille_bit(dx, dy);
            if layer > layers[idx] {
                layers[idx] = layer;
            }
        };

        // 1. Subtle Windows Task Manager gridlines
        if self.show_grid && w >= 6 && h >= 3 {
            let v_steps = 6usize;
            let h_steps = 4usize;
            for s in 1..v_steps {
                let gx = (px_w * s) / v_steps;
                for py in (0..px_h).step_by(3) {
                    set_dot(gx, py, DotLayer::Grid);
                }
            }
            for s in 1..h_steps {
                let gy = (px_h * s) / h_steps;
                for px in (0..px_w).step_by(3) {
                    set_dot(px, gy, DotLayer::Grid);
                }
            }
        }

        // Helper to map value -> py (0 is top, px_h - 1 is bottom)
        let val_to_py = |val: f64| -> usize {
            let norm = (val / self.max_value).clamp(0.0, 1.0);
            let y_float = (1.0 - norm) * (px_h.saturating_sub(1)) as f64;
            (y_float.round() as usize).min(px_h - 1)
        };

        // 2. Primary curve + translucent area fill
        let mut prev_py: Option<usize> = None;
        for px in 0..px_w {
            let t = if px_w > 1 {
                px as f64 / (px_w - 1) as f64
            } else {
                1.0
            };
            let val = sample_at(self.primary, t);
            let py = val_to_py(val);

            // Area fill below curve (sparse stipple)
            if val > 0.0 {
                for fy in (py + 1)..px_h {
                    if (px + fy) % 2 == 0 && fy % 2 == 0 {
                        set_dot(px, fy, DotLayer::Fill);
                    }
                }
            }

            // Connect vertically from prev_py to py for continuous crisp line
            if let Some(ppy) = prev_py {
                let (lo, hi) = if ppy <= py { (ppy, py) } else { (py, ppy) };
                for y in lo..=hi {
                    set_dot(px, y, DotLayer::Primary);
                }
            } else {
                set_dot(px, py, DotLayer::Primary);
            }
            prev_py = Some(py);
        }

        // 3. Optional secondary curve (e.g., Write / Send / Kernel)
        if let Some(sec) = self.secondary {
            let mut prev_sec_py: Option<usize> = None;
            for px in 0..px_w {
                let t = if px_w > 1 {
                    px as f64 / (px_w - 1) as f64
                } else {
                    1.0
                };
                let val = sample_at(sec, t);
                let py = val_to_py(val);

                let draw_pixel = !self.dashed_secondary || (px % 4 != 3);
                if draw_pixel {
                    if let Some(ppy) = prev_sec_py {
                        let (lo, hi) = if ppy <= py { (ppy, py) } else { (py, ppy) };
                        for y in lo..=hi {
                            set_dot(px, y, DotLayer::Secondary);
                        }
                    } else {
                        set_dot(px, py, DotLayer::Secondary);
                    }
                }
                prev_sec_py = Some(py);
            }
        }

        // 4. Write cells to buffer
        for cy in 0..h {
            for cx in 0..w {
                let idx = cy * w + cx;
                let mask = masks[idx];
                let ch = if mask == 0 {
                    ' '
                } else {
                    char::from_u32(BRAILLE_BASE + mask as u32).unwrap_or(' ')
                };
                let fg = match layers[idx] {
                    DotLayer::Empty => self.bg_color,
                    DotLayer::Grid => theme::GRID_COLOR,
                    DotLayer::Fill => self.fill_color,
                    DotLayer::Secondary => self.secondary_color,
                    DotLayer::Primary => self.primary_color,
                };
                if let Some(cell) = buf.cell_mut((inner.x + cx as u16, inner.y + cy as u16)) {
                    cell.set_char(ch);
                    cell.set_fg(fg);
                    cell.set_bg(self.bg_color);
                }
            }
        }
    }
}

/// Renders a Windows Task Manager graph section with top axis labels, the Braille graph, and bottom axis labels.
pub fn render_labeled_graph(
    area: Rect,
    buf: &mut Buffer,
    top_left: &str,
    top_right: &str,
    bottom_left: &str,
    bottom_right: &str,
    graph: BrailleGraph<'_>,
) {
    if area.height < 5 || area.width < 10 {
        return;
    }

    let top_area = Rect::new(area.x, area.y, area.width, 1);
    let graph_area = Rect::new(area.x, area.y + 1, area.width, area.height - 2);
    let bot_area = Rect::new(area.x, area.y + area.height - 1, area.width, 1);

    render_lr_line(top_area, buf, top_left, top_right, theme::TEXT_MUTED);
    graph.render(graph_area, buf);
    render_lr_line(bot_area, buf, bottom_left, bottom_right, theme::TEXT_DIM);
}

pub fn render_lr_line(area: Rect, buf: &mut Buffer, left: &str, right: &str, color: Color) {
    if area.height == 0 || area.width == 0 {
        return;
    }
    let w = area.width as usize;
    let l_len = left.chars().count();
    let r_len = right.chars().count();
    let pad = w.saturating_sub(l_len + r_len);
    let line = if l_len + r_len <= w {
        Line::from(vec![
            Span::styled(left, Style::default().fg(color)),
            Span::raw(" ".repeat(pad)),
            Span::styled(right, Style::default().fg(color)),
        ])
    } else {
        Line::from(Span::styled(left, Style::default().fg(color)))
    };
    Paragraph::new(line)
        .style(Style::default().bg(theme::BG_BASE))
        .render(area, buf);
}

/// Renders a key-value pair stacked vertically (like Task Manager's big metric blocks: label on top, bold value below)
pub fn render_big_stat(
    area: Rect,
    buf: &mut Buffer,
    label: &str,
    value: &str,
    value_color: Color,
) {
    if area.height < 2 || area.width < 4 {
        return;
    }
    let lines = vec![
        Line::from(Span::styled(label, Style::default().fg(theme::TEXT_MUTED))),
        Line::from(Span::styled(
            value,
            Style::default()
                .fg(value_color)
                .add_modifier(Modifier::BOLD),
        )),
    ];
    Paragraph::new(lines)
        .style(Style::default().bg(theme::BG_BASE))
        .render(area, buf);
}

/// Renders compact `Key:    Value` specification rows on the bottom-right panel.
pub fn render_spec_rows(area: Rect, buf: &mut Buffer, rows: &[(&str, String)]) {
    if area.height == 0 || area.width < 8 {
        return;
    }
    let key_w = 21usize.min((area.width as usize) / 2);
    let mut lines = Vec::with_capacity(rows.len());
    for (k, v) in rows {
        let mut k_str = format!("{}:", k);
        if k_str.len() < key_w {
            k_str.push_str(&" ".repeat(key_w - k_str.len()));
        } else {
            k_str.push(' ');
        }
        lines.push(Line::from(vec![
            Span::styled(k_str, Style::default().fg(theme::TEXT_MUTED)),
            Span::styled(
                v.as_str(),
                Style::default()
                    .fg(theme::TEXT_PRIMARY)
                    .add_modifier(Modifier::BOLD),
            ),
        ]));
    }
    Paragraph::new(lines)
        .style(Style::default().bg(theme::BG_BASE))
        .render(area, buf);
}

/// Renders the segmented Memory Composition Bar (`In use | Modified | Standby | Free`).
pub fn render_memory_composition_bar(
    area: Rect,
    buf: &mut Buffer,
    in_use: u64,
    modified: u64,
    standby: u64,
    _free: u64,
    total: u64,
) {
    if area.height < 2 || area.width < 12 || total == 0 {
        return;
    }

    let label_area = Rect::new(area.x, area.y, area.width, 1);
    let bar_area = Rect::new(area.x, area.y + 1, area.width, 1);

    Paragraph::new(Line::from(vec![
        Span::styled("Memory composition   ", Style::default().fg(theme::TEXT_MUTED)),
        Span::styled("■ ", Style::default().fg(theme::MEM_LINE)),
        Span::styled("In use  ", Style::default().fg(theme::TEXT_DIM)),
        Span::styled("■ ", Style::default().fg(theme::MEM_MODIFIED)),
        Span::styled("Modified  ", Style::default().fg(theme::TEXT_DIM)),
        Span::styled("■ ", Style::default().fg(theme::MEM_STANDBY)),
        Span::styled("Standby  ", Style::default().fg(theme::TEXT_DIM)),
        Span::styled("■ ", Style::default().fg(theme::MEM_FREE)),
        Span::styled("Free", Style::default().fg(theme::TEXT_DIM)),
    ]))
    .style(Style::default().bg(theme::BG_BASE))
    .render(label_area, buf);

    let w = bar_area.width as usize;
    let frac = |v: u64| -> usize { ((v as f64 / total as f64) * w as f64).round() as usize };
    let mut n_in_use = frac(in_use).max(if in_use > 0 { 1 } else { 0 });
    let n_mod = frac(modified).max(if modified > 0 { 1 } else { 0 });
    let mut n_standby = frac(standby).max(if standby > 0 { 1 } else { 0 });
    if n_in_use + n_mod + n_standby > w {
        let excess = (n_in_use + n_mod + n_standby) - w;
        if n_standby > excess {
            n_standby -= excess;
        } else {
            n_in_use = n_in_use.saturating_sub(excess);
        }
    }
    let n_free = w.saturating_sub(n_in_use + n_mod + n_standby);

    for i in 0..w {
        let color = if i < n_in_use {
            theme::MEM_LINE
        } else if i < n_in_use + n_mod {
            theme::MEM_MODIFIED
        } else if i < n_in_use + n_mod + n_standby {
            theme::MEM_STANDBY
        } else {
            theme::MEM_FREE
        };
        if let Some(cell) = buf.cell_mut((bar_area.x + i as u16, bar_area.y)) {
            cell.set_char('█');
            cell.set_fg(color);
            cell.set_bg(theme::BG_BASE);
        }
    }
    let _ = n_free;
}
