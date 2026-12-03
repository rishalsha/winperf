use std::sync::mpsc::Sender;

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers, MouseButton, MouseEvent, MouseEventKind};
use ratatui::layout::Rect;

use crate::collector::CollectorCmd;
use crate::model::{CpuViewMode, GpuViewMode, ResourceKind, SystemSnapshot, UpdateSpeed};
use crate::ui::build_sidebar_entries;

pub struct AppState {
    pub snapshot: Option<SystemSnapshot>,
    pub selected: ResourceKind,
    pub update_speed: UpdateSpeed,
    pub prev_active_speed: UpdateSpeed,
    pub cpu_view: CpuViewMode,
    pub gpu_view: GpuViewMode,
    pub show_kernel_times: bool,
    pub show_virtual: bool,
    pub summary_mode: bool,
    pub sidebar_scroll: usize,
    pub sidebar_hitboxes: Vec<(Rect, ResourceKind)>,
    pub main_pane_rect: Rect,
    pub should_quit: bool,
    cmd_tx: Sender<CollectorCmd>,
}

impl AppState {
    pub fn new(cmd_tx: Sender<CollectorCmd>) -> Self {
        Self {
            snapshot: None,
            selected: ResourceKind::Cpu,
            update_speed: UpdateSpeed::Normal,
            prev_active_speed: UpdateSpeed::Normal,
            cpu_view: CpuViewMode::Overall,
            gpu_view: GpuViewMode::MultiEngine,
            show_kernel_times: false,
            show_virtual: false,
            summary_mode: false,
            sidebar_scroll: 0,
            sidebar_hitboxes: Vec::new(),
            main_pane_rect: Rect::default(),
            should_quit: false,
            cmd_tx,
        }
    }

    pub fn update_snapshot(&mut self, snap: SystemSnapshot) {
        self.snapshot = Some(snap);
        self.ensure_valid_selection();
    }

    fn ensure_valid_selection(&mut self) {
        let Some(snap) = &self.snapshot else {
            return;
        };
        let entries = build_sidebar_entries(snap, self.show_virtual);
        if !entries.iter().any(|e| e.kind == self.selected) {
            self.selected = entries
                .first()
                .map(|e| e.kind.clone())
                .unwrap_or(ResourceKind::Cpu);
        }
    }

    fn move_selection(&mut self, delta: isize) {
        let Some(snap) = &self.snapshot else {
            return;
        };
        let entries = build_sidebar_entries(snap, self.show_virtual);
        if entries.is_empty() {
            return;
        }
        let cur = entries
            .iter()
            .position(|e| e.kind == self.selected)
            .unwrap_or(0) as isize;
        let next = (cur + delta).rem_euclid(entries.len() as isize) as usize;
        self.selected = entries[next].kind.clone();
    }

    fn jump_to_index(&mut self, idx: usize) {
        let Some(snap) = &self.snapshot else {
            return;
        };
        let entries = build_sidebar_entries(snap, self.show_virtual);
        if let Some(entry) = entries.get(idx) {
            self.selected = entry.kind.clone();
        }
    }

    fn toggle_pause(&mut self) {
        if self.update_speed == UpdateSpeed::Paused {
            self.update_speed = self.prev_active_speed;
        } else {
            self.prev_active_speed = self.update_speed;
            self.update_speed = UpdateSpeed::Paused;
        }
        let _ = self.cmd_tx.send(CollectorCmd::SetSpeed(self.update_speed));
    }

    fn set_speed(&mut self, spd: UpdateSpeed) {
        self.update_speed = spd;
        if spd != UpdateSpeed::Paused {
            self.prev_active_speed = spd;
        }
        let _ = self.cmd_tx.send(CollectorCmd::SetSpeed(spd));
    }

    fn toggle_graph_view(&mut self) {
        match &self.selected {
            ResourceKind::Cpu => {
                self.cpu_view = match self.cpu_view {
                    CpuViewMode::Overall => CpuViewMode::LogicalProcessors,
                    CpuViewMode::LogicalProcessors => CpuViewMode::Overall,
                };
            }
            ResourceKind::Gpu(_) => {
                self.gpu_view = match self.gpu_view {
                    GpuViewMode::MultiEngine => GpuViewMode::Combined,
                    GpuViewMode::Combined => GpuViewMode::MultiEngine,
                };
            }
            _ => {}
        }
    }

    pub fn handle_key(&mut self, key: KeyEvent) {
        if key.modifiers.contains(KeyModifiers::CONTROL) && key.code == KeyCode::Char('c') {
            self.should_quit = true;
            return;
        }

        match key.code {
            KeyCode::Char('q') | KeyCode::Esc => {
                if self.summary_mode && key.code == KeyCode::Esc {
                    self.summary_mode = false;
                } else {
                    self.should_quit = true;
                }
            }
            KeyCode::Up | KeyCode::Char('k') | KeyCode::BackTab => self.move_selection(-1),
            KeyCode::Down | KeyCode::Char('j') | KeyCode::Tab => self.move_selection(1),
            KeyCode::PageUp => self.move_selection(-4),
            KeyCode::PageDown => self.move_selection(4),
            KeyCode::Home => self.jump_to_index(0),
            KeyCode::Char(c @ '1'..='9') => {
                let idx = (c as usize) - ('1' as usize);
                self.jump_to_index(idx);
            }
            KeyCode::Char('v') => self.toggle_graph_view(),
            KeyCode::Char('t') => self.show_kernel_times = !self.show_kernel_times,
            KeyCode::Char(' ') | KeyCode::Char('p') => self.toggle_pause(),
            KeyCode::Char('+') | KeyCode::Char('=') => {
                let next = self.update_speed.faster();
                self.set_speed(next);
            }
            KeyCode::Char('-') | KeyCode::Char('_') => {
                let next = self.update_speed.slower();
                self.set_speed(next);
            }
            KeyCode::Char('d') => {
                self.show_virtual = !self.show_virtual;
                self.ensure_valid_selection();
            }
            KeyCode::Char('s') | KeyCode::Enter => {
                self.summary_mode = !self.summary_mode;
            }
            KeyCode::Char('r') => {
                let _ = self.cmd_tx.send(CollectorCmd::RefreshNow);
            }
            _ => {}
        }
    }

    pub fn handle_mouse(&mut self, mouse: MouseEvent) {
        let col = mouse.column;
        let row = mouse.row;
        match mouse.kind {
            MouseEventKind::Down(MouseButton::Left) => {
                for (rect, kind) in &self.sidebar_hitboxes {
                    if col >= rect.x
                        && col < rect.x + rect.width
                        && row >= rect.y
                        && row < rect.y + rect.height
                    {
                        self.selected = kind.clone();
                        if self.summary_mode {
                            self.summary_mode = false;
                        }
                        return;
                    }
                }
            }
            MouseEventKind::Down(MouseButton::Right) => {
                let r = self.main_pane_rect;
                if col >= r.x && col < r.x + r.width && row >= r.y && row < r.y + r.height {
                    self.toggle_graph_view();
                }
            }
            MouseEventKind::ScrollUp => self.move_selection(-1),
            MouseEventKind::ScrollDown => self.move_selection(1),
            _ => {}
        }
    }
}
