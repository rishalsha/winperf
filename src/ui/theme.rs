use ratatui::style::Color;

pub const BG_BASE: Color = Color::Rgb(20, 22, 27);
pub const BG_SIDEBAR: Color = Color::Rgb(25, 28, 34);
pub const BG_SELECTED: Color = Color::Rgb(38, 45, 58);
pub const BG_HEADER: Color = Color::Rgb(28, 32, 40);

pub const TEXT_PRIMARY: Color = Color::Rgb(236, 240, 248);
pub const TEXT_MUTED: Color = Color::Rgb(148, 163, 184);
pub const TEXT_DIM: Color = Color::Rgb(100, 116, 139);

pub const BORDER_SUBTLE: Color = Color::Rgb(58, 66, 82);
pub const GRID_COLOR: Color = Color::Rgb(48, 55, 68);

// Windows Task Manager Resource Colors
pub const CPU_LINE: Color = Color::Rgb(56, 189, 248);
pub const CPU_FILL: Color = Color::Rgb(16, 82, 118);
pub const CPU_KERNEL: Color = Color::Rgb(14, 116, 144);

pub const MEM_LINE: Color = Color::Rgb(192, 132, 252);
pub const MEM_FILL: Color = Color::Rgb(91, 33, 142);
pub const MEM_MODIFIED: Color = Color::Rgb(250, 204, 21);
pub const MEM_STANDBY: Color = Color::Rgb(56, 189, 248);
pub const MEM_FREE: Color = Color::Rgb(51, 65, 85);

pub const DISK_LINE: Color = Color::Rgb(74, 222, 128);
pub const DISK_FILL: Color = Color::Rgb(20, 83, 45);
pub const DISK_WRITE: Color = Color::Rgb(250, 204, 21);

pub const NET_RX_LINE: Color = Color::Rgb(251, 146, 60);
pub const NET_RX_FILL: Color = Color::Rgb(124, 45, 18);
pub const NET_TX_LINE: Color = Color::Rgb(248, 113, 113);

pub const GPU_LINE: Color = Color::Rgb(96, 165, 250);
pub const GPU_FILL: Color = Color::Rgb(30, 58, 138);
pub const GPU_TEMP: Color = Color::Rgb(251, 191, 36);
