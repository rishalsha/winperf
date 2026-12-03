//! `winperf` — a Windows Task Manager Performance tab TUI for Linux.
//!
//! Collects live telemetry from `/proc`, `/sys`, `libc`, and GPU drivers on a
//! background thread and renders 60-second Braille graphs with Ratatui.

mod app;
mod collector;
mod model;
mod ui;
mod util;

use std::io::{self, Stdout};
use std::time::Duration;

use crossterm::event::{self, DisableMouseCapture, EnableMouseCapture, Event, KeyEventKind};
use crossterm::execute;
use crossterm::terminal::{
    disable_raw_mode, enable_raw_mode, EnterAlternateScreen, LeaveAlternateScreen,
};
use ratatui::backend::CrosstermBackend;
use ratatui::Terminal;

use app::AppState;
use collector::{spawn_collector_thread, CollectorCmd};
use model::UpdateSpeed;

fn setup_terminal() -> io::Result<Terminal<CrosstermBackend<Stdout>>> {
    enable_raw_mode()?;
    let mut stdout = io::stdout();
    execute!(stdout, EnterAlternateScreen, EnableMouseCapture)?;
    let backend = CrosstermBackend::new(stdout);
    Terminal::new(backend)
}

fn restore_terminal(terminal: &mut Terminal<CrosstermBackend<Stdout>>) {
    let _ = disable_raw_mode();
    let _ = execute!(
        terminal.backend_mut(),
        LeaveAlternateScreen,
        DisableMouseCapture
    );
    let _ = terminal.show_cursor();
}

fn main() -> io::Result<()> {
    // Install panic hook to ensure terminal is always restored on panic
    let orig_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let _ = disable_raw_mode();
        let mut stdout = io::stdout();
        let _ = execute!(stdout, LeaveAlternateScreen, DisableMouseCapture);
        orig_hook(info);
    }));

    let (snap_rx, cmd_tx) = spawn_collector_thread(UpdateSpeed::Normal);
    let mut app = AppState::new(cmd_tx.clone());
    let mut terminal = setup_terminal()?;

    let res = run_loop(&mut terminal, &mut app, &snap_rx);

    let _ = cmd_tx.send(CollectorCmd::Shutdown);
    restore_terminal(&mut terminal);
    res
}

fn run_loop(
    terminal: &mut Terminal<CrosstermBackend<Stdout>>,
    app: &mut AppState,
    snap_rx: &std::sync::mpsc::Receiver<model::SystemSnapshot>,
) -> io::Result<()> {
    loop {
        // Drain any pending snapshots and keep the newest
        let mut got_new = false;
        while let Ok(snap) = snap_rx.try_recv() {
            app.update_snapshot(snap);
            got_new = true;
        }
        if got_new || app.snapshot.is_none() {
            terminal.draw(|f| ui::render_app(f, app))?;
        }

        if event::poll(Duration::from_millis(50))? {
            let mut needs_redraw = false;
            loop {
                match event::read()? {
                    Event::Key(key) if key.kind == KeyEventKind::Press => {
                        app.handle_key(key);
                        needs_redraw = true;
                    }
                    Event::Mouse(mouse) => {
                        app.handle_mouse(mouse);
                        needs_redraw = true;
                    }
                    Event::Resize(_, _) => {
                        needs_redraw = true;
                    }
                    _ => {}
                }
                if !event::poll(Duration::from_millis(0))? {
                    break;
                }
            }
            if app.should_quit {
                break;
            }
            if needs_redraw {
                terminal.draw(|f| ui::render_app(f, app))?;
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc;
    use std::thread;
    use std::time::Duration;

    use ratatui::backend::TestBackend;
    use ratatui::Terminal;

    use crate::app::AppState;
    use crate::collector::SystemCollector;
    use crate::model::{CpuViewMode, GpuViewMode, HistoryBuf, ResourceKind};
    use crate::ui::render_app;
    use crate::util::{
        format_bytes_iec, format_rate_bits_from_kbps, format_uptime, nice_disk_ceiling_bytes,
        nice_net_ceiling_kbps,
    };

    #[test]
    fn history_buf_keeps_capacity() {
        let mut h = HistoryBuf::new(5);
        for i in 1..=8 {
            h.push(i as f64);
        }
        assert_eq!(h.to_vec(), vec![4.0, 5.0, 6.0, 7.0, 8.0]);
        assert_eq!(h.max_val(), 8.0);
    }

    #[test]
    fn formatters_produce_expected_units() {
        assert_eq!(format_bytes_iec(1536 * 1024 * 1024), "1.5 GiB");
        assert_eq!(format_rate_bits_from_kbps(500.0), "500 Kbps");
        assert_eq!(format_rate_bits_from_kbps(12_500.0), "12.5 Mbps");
        assert_eq!(format_uptime(90061), "1:01:01:01");
        assert_eq!(nice_net_ceiling_kbps(40.0), 100.0);
        assert_eq!(nice_disk_ceiling_bytes(200_000.0), 500.0 * 1024.0);
    }

    #[test]
    fn live_collector_and_tui_render_all_views() {
        let mut collector = SystemCollector::new();
        thread::sleep(Duration::from_millis(60));
        let snap = collector.sample();

        assert!(snap.cpu.logical_processors >= 1);
        assert!(snap.memory.total_bytes > 0);
        assert!(!snap.networks.is_empty());

        let (tx, _rx) = mpsc::channel();
        let mut app = AppState::new(tx);
        app.update_snapshot(snap.clone());

        let backend = TestBackend::new(120, 36);
        let mut terminal = Terminal::new(backend).unwrap();

        let buf_text = |term: &Terminal<TestBackend>| -> String {
            let buf = term.backend().buffer();
            let mut out = String::new();
            for y in 0..buf.area.height {
                for x in 0..buf.area.width {
                    out.push_str(buf.cell((x, y)).map(|c| c.symbol()).unwrap_or(" "));
                }
                out.push('\n');
            }
            out
        };

        // 1. CPU Overall + Kernel times
        app.selected = ResourceKind::Cpu;
        app.cpu_view = CpuViewMode::Overall;
        app.show_kernel_times = true;
        terminal.draw(|f| render_app(f, &mut app)).unwrap();
        let cpu_txt = buf_text(&terminal);
        println!("=== CPU VIEW ===\n{}", cpu_txt);
        assert!(cpu_txt.contains("CPU"));
        assert!(cpu_txt.contains("Utilization"));

        // 2. CPU Logical Processors
        app.cpu_view = CpuViewMode::LogicalProcessors;
        terminal.draw(|f| render_app(f, &mut app)).unwrap();
        let cpu_grid_txt = buf_text(&terminal);
        assert!(cpu_grid_txt.contains("CPU 0"));

        // 3. Memory
        app.selected = ResourceKind::Memory;
        terminal.draw(|f| render_app(f, &mut app)).unwrap();
        let mem_txt = buf_text(&terminal);
        println!("=== MEMORY VIEW ===\n{}", mem_txt);
        assert!(mem_txt.contains("Memory composition"));

        // 4. Disk
        if let Some(d) = snap.disks.first() {
            app.selected = ResourceKind::Disk(d.id.clone());
            terminal.draw(|f| render_app(f, &mut app)).unwrap();
            let disk_txt = buf_text(&terminal);
            assert!(disk_txt.contains("Active time"));
            assert!(disk_txt.contains("Disk transfer rate"));
        }

        // 5. Network
        if let Some(n) = snap.networks.first() {
            app.selected = ResourceKind::Network(n.iface.clone());
            terminal.draw(|f| render_app(f, &mut app)).unwrap();
            let net_txt = buf_text(&terminal);
            assert!(net_txt.contains("Throughput"));
        }

        // 6. GPU MultiEngine + Combined
        if let Some(g) = snap.gpus.first() {
            app.selected = ResourceKind::Gpu(g.id.clone());
            app.gpu_view = GpuViewMode::MultiEngine;
            terminal.draw(|f| render_app(f, &mut app)).unwrap();
            let gpu_txt = buf_text(&terminal);
            println!("=== GPU VIEW ===\n{}", gpu_txt);
            assert!(gpu_txt.contains("3D / Compute"));
            app.gpu_view = GpuViewMode::Combined;
            terminal.draw(|f| render_app(f, &mut app)).unwrap();
        }

        // 7. Summary mode on compact 80x24 terminal (select CPU so top cards are visible)
        let small_backend = TestBackend::new(80, 24);
        let mut small_term = Terminal::new(small_backend).unwrap();
        app.selected = ResourceKind::Cpu;
        app.sidebar_scroll = 0;
        app.summary_mode = true;
        small_term.draw(|f| render_app(f, &mut app)).unwrap();

        let sum_txt = buf_text(&small_term);
        assert!(sum_txt.contains("CPU"));
        assert!(sum_txt.contains("Memory"));
    }
}
