use ratatui::style::{Color, Modifier, Style};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ThemeKind {
    MicaDark,
    Nord,
    OledDark,
}

impl ThemeKind {
    pub fn next(self) -> Self {
        match self {
            ThemeKind::MicaDark => ThemeKind::Nord,
            ThemeKind::Nord => ThemeKind::OledDark,
            ThemeKind::OledDark => ThemeKind::MicaDark,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            ThemeKind::MicaDark => "Mica Dark",
            ThemeKind::Nord => "Nord",
            ThemeKind::OledDark => "OLED Dark",
        }
    }

    pub fn key(self) -> &'static str {
        match self {
            ThemeKind::MicaDark => "mica",
            ThemeKind::Nord => "nord",
            ThemeKind::OledDark => "oled",
        }
    }

    pub fn from_key(s: &str) -> Option<Self> {
        match s.trim().to_lowercase().as_str() {
            "mica" | "micadark" | "mica-dark" => Some(ThemeKind::MicaDark),
            "nord" => Some(ThemeKind::Nord),
            "oled" | "oleddark" | "oled-dark" | "dark" => Some(ThemeKind::OledDark),
            _ => None,
        }
    }
}

#[allow(dead_code)]
#[derive(Clone, Copy, Debug)]
pub struct Theme {
    pub kind: ThemeKind,
    pub bg: Color,
    pub surface: Color,
    pub surface_alt: Color,
    pub header_bg: Color,
    pub selected_bg: Color,
    pub border: Color,
    pub border_focus: Color,
    pub grid_line: Color,

    pub text: Color,
    pub text_muted: Color,
    pub text_dim: Color,

    pub accent: Color,
    pub accent_soft: Color,
    pub badge_bg: Color,
    pub badge_fg: Color,

    // Signature Windows Task Manager resource colors
    pub cpu_line: Color,
    pub cpu_fill: Color,
    pub mem_line: Color,
    pub mem_fill: Color,
    pub disk_line: Color,
    pub disk_fill: Color,
    pub net_rx_line: Color,
    pub net_rx_fill: Color,
    pub net_tx_line: Color,
    pub gpu_line: Color,
    pub gpu_fill: Color,

    // Semantic colors
    pub ok: Color,
    pub warn: Color,
    pub danger: Color,

    // Heat-map tint steps (low -> med -> high -> hot)
    pub heat_1: Color,
    pub heat_2: Color,
    pub heat_3: Color,
    pub heat_4: Color,
}

impl Theme {
    pub fn from_kind(kind: ThemeKind) -> Self {
        match kind {
            ThemeKind::MicaDark => Self {
                kind,
                bg: Color::Rgb(17, 19, 24),
                surface: Color::Rgb(24, 28, 36),
                surface_alt: Color::Rgb(29, 34, 44),
                header_bg: Color::Rgb(30, 35, 46),
                selected_bg: Color::Rgb(36, 52, 74),
                border: Color::Rgb(45, 53, 68),
                border_focus: Color::Rgb(76, 194, 255),
                grid_line: Color::Rgb(42, 49, 63),

                text: Color::Rgb(240, 244, 250),
                text_muted: Color::Rgb(152, 164, 184),
                text_dim: Color::Rgb(95, 107, 126),

                accent: Color::Rgb(76, 194, 255),
                accent_soft: Color::Rgb(28, 54, 74),
                badge_bg: Color::Rgb(21, 57, 74),
                badge_fg: Color::Rgb(96, 212, 255),

                cpu_line: Color::Rgb(56, 189, 248),
                cpu_fill: Color::Rgb(26, 78, 108),
                mem_line: Color::Rgb(167, 139, 250),
                mem_fill: Color::Rgb(67, 52, 112),
                disk_line: Color::Rgb(52, 211, 153),
                disk_fill: Color::Rgb(24, 84, 65),
                net_rx_line: Color::Rgb(34, 211, 238),
                net_rx_fill: Color::Rgb(20, 79, 94),
                net_tx_line: Color::Rgb(251, 191, 36),
                gpu_line: Color::Rgb(74, 222, 128),
                gpu_fill: Color::Rgb(28, 86, 54),

                ok: Color::Rgb(74, 222, 128),
                warn: Color::Rgb(251, 191, 36),
                danger: Color::Rgb(248, 113, 113),

                // Windows 11 Task Manager subtle warm amber heat shading
                heat_1: Color::Rgb(40, 37, 29),
                heat_2: Color::Rgb(66, 52, 28),
                heat_3: Color::Rgb(98, 63, 28),
                heat_4: Color::Rgb(128, 56, 32),
            },
            ThemeKind::Nord => Self {
                kind,
                bg: Color::Rgb(29, 34, 43),
                surface: Color::Rgb(37, 43, 55),
                surface_alt: Color::Rgb(43, 50, 64),
                header_bg: Color::Rgb(46, 54, 68),
                selected_bg: Color::Rgb(59, 76, 98),
                border: Color::Rgb(67, 76, 94),
                border_focus: Color::Rgb(136, 192, 208),
                grid_line: Color::Rgb(58, 66, 82),

                text: Color::Rgb(236, 239, 244),
                text_muted: Color::Rgb(175, 185, 202),
                text_dim: Color::Rgb(118, 129, 149),

                accent: Color::Rgb(136, 192, 208),
                accent_soft: Color::Rgb(50, 71, 84),
                badge_bg: Color::Rgb(49, 69, 82),
                badge_fg: Color::Rgb(143, 188, 187),

                cpu_line: Color::Rgb(136, 192, 208),
                cpu_fill: Color::Rgb(58, 86, 102),
                mem_line: Color::Rgb(180, 142, 173),
                mem_fill: Color::Rgb(84, 66, 84),
                disk_line: Color::Rgb(163, 190, 140),
                disk_fill: Color::Rgb(70, 86, 64),
                net_rx_line: Color::Rgb(143, 188, 187),
                net_rx_fill: Color::Rgb(58, 84, 86),
                net_tx_line: Color::Rgb(235, 203, 139),
                gpu_line: Color::Rgb(163, 190, 140),
                gpu_fill: Color::Rgb(68, 88, 62),

                ok: Color::Rgb(163, 190, 140),
                warn: Color::Rgb(235, 203, 139),
                danger: Color::Rgb(191, 97, 106),

                heat_1: Color::Rgb(52, 54, 48),
                heat_2: Color::Rgb(76, 68, 48),
                heat_3: Color::Rgb(106, 76, 52),
                heat_4: Color::Rgb(132, 68, 64),
            },
            ThemeKind::OledDark => Self {
                kind,
                bg: Color::Rgb(0, 0, 0),
                surface: Color::Rgb(14, 16, 20),
                surface_alt: Color::Rgb(20, 23, 29),
                header_bg: Color::Rgb(18, 21, 28),
                selected_bg: Color::Rgb(26, 46, 70),
                border: Color::Rgb(38, 44, 56),
                border_focus: Color::Rgb(82, 200, 255),
                grid_line: Color::Rgb(32, 37, 48),

                text: Color::Rgb(248, 250, 252),
                text_muted: Color::Rgb(156, 166, 182),
                text_dim: Color::Rgb(92, 102, 118),

                accent: Color::Rgb(82, 200, 255),
                accent_soft: Color::Rgb(18, 44, 62),
                badge_bg: Color::Rgb(14, 42, 58),
                badge_fg: Color::Rgb(96, 214, 255),

                cpu_line: Color::Rgb(56, 189, 248),
                cpu_fill: Color::Rgb(22, 70, 98),
                mem_line: Color::Rgb(178, 148, 255),
                mem_fill: Color::Rgb(66, 48, 110),
                disk_line: Color::Rgb(52, 211, 153),
                disk_fill: Color::Rgb(20, 76, 58),
                net_rx_line: Color::Rgb(34, 211, 238),
                net_rx_fill: Color::Rgb(16, 70, 84),
                net_tx_line: Color::Rgb(251, 191, 36),
                gpu_line: Color::Rgb(74, 222, 128),
                gpu_fill: Color::Rgb(22, 78, 46),

                ok: Color::Rgb(74, 222, 128),
                warn: Color::Rgb(251, 191, 36),
                danger: Color::Rgb(248, 113, 113),

                heat_1: Color::Rgb(34, 30, 20),
                heat_2: Color::Rgb(60, 46, 20),
                heat_3: Color::Rgb(92, 56, 20),
                heat_4: Color::Rgb(126, 48, 24),
            },
        }
    }

    /// Windows Task Manager-style warm heat shading for resource columns.
    /// `score` is roughly 0..100 intensity.
    pub fn heat_cell(&self, score: f64, is_selected: bool) -> Style {
        if is_selected {
            let fg = if score >= 25.0 {
                self.warn
            } else {
                self.text
            };
            return Style::default()
                .bg(self.selected_bg)
                .fg(fg)
                .add_modifier(if score >= 15.0 {
                    Modifier::BOLD
                } else {
                    Modifier::empty()
                });
        }

        if score >= 45.0 {
            Style::default()
                .bg(self.heat_4)
                .fg(self.text)
                .add_modifier(Modifier::BOLD)
        } else if score >= 20.0 {
            Style::default()
                .bg(self.heat_3)
                .fg(self.text)
                .add_modifier(Modifier::BOLD)
        } else if score >= 6.0 {
            Style::default().bg(self.heat_2).fg(self.text)
        } else if score >= 1.5 {
            Style::default().bg(self.heat_1).fg(self.text)
        } else {
            Style::default().fg(self.text_muted)
        }
    }
}
