use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::{Color, Style};
use ratatui::widgets::Widget;

/// Braille dot bit mapping for a 2x4 cell:
/// (0,0)=0x01  (1,0)=0x08
/// (0,1)=0x02  (1,1)=0x10
/// (0,2)=0x04  (1,2)=0x20
/// (0,3)=0x40  (1,3)=0x80
const BRAILLE_BITS: [[u8; 2]; 4] = [
    [0x01, 0x08],
    [0x02, 0x10],
    [0x04, 0x20],
    [0x40, 0x80],
];

/// Windows Task Manager-style high-resolution Braille area graph with subtle gridlines.
pub struct AreaGraph<'a> {
    pub data: &'a [f64],
    pub secondary: Option<&'a [f64]>,
    pub max_value: f64,
    pub line_color: Color,
    pub fill_color: Color,
    pub secondary_color: Color,
    pub grid_color: Color,
    pub bg_color: Color,
    pub show_grid: bool,
    pub top_right_label: Option<String>,
    pub top_left_label: Option<String>,
    pub label_color: Color,
}

impl<'a> AreaGraph<'a> {
    pub fn new(data: &'a [f64], max_value: f64, line_color: Color, fill_color: Color) -> Self {
        Self {
            data,
            secondary: None,
            max_value: max_value.max(0.001),
            line_color,
            fill_color,
            secondary_color: Color::Yellow,
            grid_color: Color::DarkGray,
            bg_color: Color::Reset,
            show_grid: true,
            top_right_label: None,
            top_left_label: None,
            label_color: Color::Gray,
        }
    }

    pub fn secondary(mut self, data: &'a [f64], color: Color) -> Self {
        self.secondary = Some(data);
        self.secondary_color = color;
        self
    }

    pub fn grid(mut self, show: bool, color: Color) -> Self {
        self.show_grid = show;
        self.grid_color = color;
        self
    }

    pub fn bg(mut self, color: Color) -> Self {
        self.bg_color = color;
        self
    }

    pub fn labels(mut self, left: Option<String>, right: Option<String>, color: Color) -> Self {
        self.top_left_label = left;
        self.top_right_label = right;
        self.label_color = color;
        self
    }
}

fn sample_interpolated(data: &[f64], px: usize, total_px: usize) -> f64 {
    if data.is_empty() {
        return 0.0;
    }
    if data.len() == 1 || total_px <= 1 {
        return data[data.len() - 1];
    }
    let pos = (px as f64 / (total_px - 1) as f64) * (data.len() - 1) as f64;
    let lo = (pos.floor() as usize).min(data.len() - 1);
    let hi = (lo + 1).min(data.len() - 1);
    let frac = pos - lo as f64;
    data[lo] * (1.0 - frac) + data[hi] * frac
}

impl<'a> Widget for AreaGraph<'a> {
    fn render(self, area: Rect, buf: &mut Buffer) {
        if area.width == 0 || area.height == 0 {
            return;
        }

        let w = area.width as usize;
        let h = area.height as usize;
        let px_w = w * 2;
        let px_h = h * 4;

        // Precompute primary curve Y in pixel coordinates (0 = top, px_h-1 = bottom)
        let mut primary_y = vec![px_h; px_w];
        for px in 0..px_w {
            let val = sample_interpolated(self.data, px, px_w).clamp(0.0, self.max_value);
            let norm = val / self.max_value;
            let y = if val <= 0.0001 {
                px_h // flat on bottom
            } else {
                let from_bottom = (norm * (px_h - 1) as f64).round() as usize;
                (px_h - 1).saturating_sub(from_bottom)
            };
            primary_y[px] = y;
        }

        let secondary_y: Option<Vec<usize>> = self.secondary.map(|sec| {
            let mut ys = vec![px_h; px_w];
            for px in 0..px_w {
                let val = sample_interpolated(sec, px, px_w).clamp(0.0, self.max_value);
                let norm = val / self.max_value;
                ys[px] = if val <= 0.0001 {
                    px_h
                } else {
                    let from_bottom = (norm * (px_h - 1) as f64).round() as usize;
                    (px_h - 1).saturating_sub(from_bottom)
                };
            }
            ys
        });

        // Subtle grid coordinates (in cell coordinates)
        let h_step = (h / 4).max(2);
        let v_step = (w / 6).max(6);

        for cy in 0..h {
            let is_h_grid = self.show_grid && cy > 0 && cy < h && cy % h_step == 0;
            for cx in 0..w {
                let is_v_grid = self.show_grid && cx > 0 && cx < w && cx % v_step == 0;

                let mut bits: u8 = 0;
                let mut has_edge = false;
                let mut has_fill = false;
                let mut has_sec = false;

                for dy in 0..4 {
                    let py = cy * 4 + dy;
                    for dx in 0..2 {
                        let px = cx * 2 + dx;
                        let curve_y = primary_y[px];

                        if curve_y < px_h {
                            if py == curve_y || (py == curve_y + 1 && curve_y + 1 < px_h) {
                                bits |= BRAILLE_BITS[dy][dx];
                                has_edge = true;
                            } else if py > curve_y {
                                // Subtle diagonal stipple inside the filled region for a clean translucent feel
                                if (px + py) % 2 == 0 || py == px_h - 1 {
                                    bits |= BRAILLE_BITS[dy][dx];
                                }
                                has_fill = true;
                            }
                        }

                        if let Some(ref sec) = secondary_y {
                            let sy = sec[px];
                            if sy < px_h && py == sy {
                                // Dashed secondary curve (like Windows Task Manager Send line)
                                if (px / 2) % 2 == 0 {
                                    bits |= BRAILLE_BITS[dy][dx];
                                    has_sec = true;
                                }
                            }
                        }
                    }
                }

                let cell = &mut buf[(area.x + cx as u16, area.y + cy as u16)];
                if self.bg_color != Color::Reset {
                    cell.set_bg(self.bg_color);
                }

                if bits != 0 {
                    let ch = char::from_u32(0x2800 + bits as u32).unwrap_or(' ');
                    let fg = if has_sec && !has_edge {
                        self.secondary_color
                    } else if has_edge {
                        self.line_color
                    } else if has_fill {
                        self.fill_color
                    } else {
                        self.line_color
                    };
                    cell.set_char(ch).set_fg(fg);
                } else if is_h_grid && is_v_grid {
                    cell.set_char('┼').set_fg(self.grid_color);
                } else if is_h_grid {
                    cell.set_char('┈').set_fg(self.grid_color);
                } else if is_v_grid {
                    cell.set_char('┊').set_fg(self.grid_color);
                } else {
                    cell.set_char(' ');
                }
            }
        }

        // Optional crisp corner overlay labels (e.g. "100%" top-right)
        if let Some(ref left) = self.top_left_label {
            if area.width > left.len() as u16 + 2 {
                buf.set_string(
                    area.x + 1,
                    area.y,
                    left,
                    Style::default().fg(self.label_color).bg(self.bg_color),
                );
            }
        }
        if let Some(ref right) = self.top_right_label {
            let len = right.len() as u16;
            if area.width > len + 2 {
                buf.set_string(
                    area.x + area.width - len - 1,
                    area.y,
                    right,
                    Style::default().fg(self.label_color).bg(self.bg_color),
                );
            }
        }
    }
}

/// Compact Braille mini-sparkline for the Performance sidebar resource cards.
pub struct MiniSparkline<'a> {
    pub data: &'a [f64],
    pub max_value: f64,
    pub line_color: Color,
    pub fill_color: Color,
    pub bg_color: Color,
}

impl<'a> Widget for MiniSparkline<'a> {
    fn render(self, area: Rect, buf: &mut Buffer) {
        AreaGraph::new(self.data, self.max_value, self.line_color, self.fill_color)
            .grid(false, Color::Reset)
            .bg(self.bg_color)
            .render(area, buf);
    }
}

/// Segmented horizontal bar (used for Windows Task Manager's Memory Composition & VRAM).
pub struct CompositionBar<'a> {
    pub segments: &'a [(f64, Color)],
    pub total: f64,
    pub empty_color: Color,
}

impl<'a> Widget for CompositionBar<'a> {
    fn render(self, area: Rect, buf: &mut Buffer) {
        if area.width == 0 || area.height == 0 || self.total <= 0.0 {
            return;
        }
        let w = area.width as usize;
        let mut cursor = 0usize;

        for (val, color) in self.segments {
            if cursor >= w {
                break;
            }
            let frac = (*val / self.total).clamp(0.0, 1.0);
            let cols = (frac * w as f64).round() as usize;
            let end = (cursor + cols).min(w);
            for x in cursor..end {
                for y in 0..area.height {
                    buf[(area.x + x as u16, area.y + y)]
                        .set_char('█')
                        .set_fg(*color);
                }
            }
            cursor = end;
        }

        for x in cursor..w {
            for y in 0..area.height {
                buf[(area.x + x as u16, area.y + y)]
                    .set_char('░')
                    .set_fg(self.empty_color);
            }
        }
    }
}
