use std::collections::VecDeque;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use anyhow::Result;
use chrono::Local;
use nodex_protocol::{DisplayDescriptor, InputEvent, KeyCode, MouseButton};

use crate::{CapturedFrame, DisplayRect, InputInjector, ScreenCapturer};

pub const VIRTUAL_DISPLAY_ID: u32 = 9999;

pub fn virtual_display_descriptor(width: u32, height: u32) -> DisplayDescriptor {
    DisplayDescriptor {
        id: VIRTUAL_DISPLAY_ID,
        name: "NodeX 虚拟回环测试画布 (60fps)".to_string(),
        origin_x: 0,
        origin_y: 0,
        width,
        height,
        logical_width: width,
        logical_height: height,
        is_primary: true,
        is_virtual: true,
    }
}

#[derive(Debug, Clone)]
pub struct VirtualInputState {
    pub cursor_x: f32,
    pub cursor_y: f32,
    pub mouse_move_count: u64,
    pub left_down: bool,
    pub right_down: bool,
    pub last_click_at: Option<Instant>,
    pub last_click_pos: (f32, f32),
    pub click_count: u64,
    pub scroll_accum_y: f32,
    pub recent_keys: VecDeque<String>,
    pub key_event_count: u64,
    pub last_key_event: Option<(KeyCode, bool)>,
}

impl Default for VirtualInputState {
    fn default() -> Self {
        Self {
            cursor_x: 0.5,
            cursor_y: 0.5,
            mouse_move_count: 0,
            left_down: false,
            right_down: false,
            last_click_at: None,
            last_click_pos: (0.5, 0.5),
            click_count: 0,
            scroll_accum_y: 0.0,
            recent_keys: VecDeque::new(),
            key_event_count: 0,
            last_key_event: None,
        }
    }
}

impl VirtualInputState {
    pub fn apply(&mut self, event: &InputEvent) {
        match event {
            InputEvent::MouseMove { norm_x, norm_y } => {
                self.cursor_x = norm_x.clamp(0.0, 1.0);
                self.cursor_y = norm_y.clamp(0.0, 1.0);
                self.mouse_move_count += 1;
            }
            InputEvent::MouseButton { button, pressed } => {
                match button {
                    MouseButton::Left => self.left_down = *pressed,
                    MouseButton::Right => self.right_down = *pressed,
                    _ => {}
                }
                if *pressed {
                    self.click_count += 1;
                    self.last_click_at = Some(Instant::now());
                    self.last_click_pos = (self.cursor_x, self.cursor_y);
                }
            }
            InputEvent::MouseScroll { dy, .. } => {
                self.scroll_accum_y += *dy;
            }
            InputEvent::Key { key, pressed, .. } => {
                self.key_event_count += 1;
                self.last_key_event = Some((*key, *pressed));
                if *pressed {
                    self.recent_keys.push_back(key.display_label().to_string());
                    while self.recent_keys.len() > 16 {
                        self.recent_keys.pop_front();
                    }
                }
            }
        }
    }
}

pub struct VirtualInputInjector {
    state: Arc<Mutex<VirtualInputState>>,
}

impl VirtualInputInjector {
    pub fn new(state: Arc<Mutex<VirtualInputState>>) -> Self {
        Self { state }
    }
}

impl InputInjector for VirtualInputInjector {
    fn inject(&mut self, event: &InputEvent, _display_rect: DisplayRect) -> Result<()> {
        self.state.lock().unwrap().apply(event);
        Ok(())
    }
}

pub struct NoopInputInjector;

impl InputInjector for NoopInputInjector {
    fn inject(&mut self, _event: &InputEvent, _display_rect: DisplayRect) -> Result<()> {
        Ok(())
    }
}

pub struct VirtualTestSource {
    width: u32,
    height: u32,
    frame_interval: Duration,
    start: Instant,
    next_tick: Instant,
    frame_idx: u64,
    show_cursor: bool,
    input_state: Arc<Mutex<VirtualInputState>>,
}

impl VirtualTestSource {
    pub fn new(width: u32, height: u32, fps: u32, input_state: Arc<Mutex<VirtualInputState>>) -> Self {
        let fps = fps.max(1).min(240);
        let now = Instant::now();
        Self {
            width: (width / 2) * 2,
            height: (height / 2) * 2,
            frame_interval: Duration::from_secs_f64(1.0 / fps as f64),
            start: now,
            next_tick: now,
            frame_idx: 0,
            show_cursor: true,
            input_state,
        }
    }

    pub fn with_show_cursor(mut self, show_cursor: bool) -> Self {
        self.show_cursor = show_cursor;
        self
    }

    pub fn render_frame_now(&mut self) -> CapturedFrame {
        let w = self.width as usize;
        let h = self.height as usize;
        let mut bgra = vec![0u8; w * h * 4];
        let t = self.start.elapsed().as_secs_f32();
        let frame_idx = self.frame_idx;
        self.frame_idx += 1;

        // 1. Dark sleek UU-style slate gradient + subtle crisp grid
        for y in 0..h {
            let gy = y as f32 / h as f32;
            let row_base = y * w * 4;
            let is_h_grid = y % 40 == 0;
            for x in 0..w {
                let gx = x as f32 / w as f32;
                let idx = row_base + x * 4;
                let mut r = (12.0 + 10.0 * gy + 8.0 * gx) as u8;
                let mut g = (17.0 + 15.0 * gy + 10.0 * gx) as u8;
                let mut b = (28.0 + 24.0 * gy + 18.0 * (1.0 - gx)) as u8;
                if is_h_grid || x % 40 == 0 {
                    r = r.saturating_add(11);
                    g = g.saturating_add(14);
                    b = b.saturating_add(22);
                }
                bgra[idx] = b;
                bgra[idx + 1] = g;
                bgra[idx + 2] = r;
                bgra[idx + 3] = 255;
            }
        }

        // 2. Smooth color bar test strip near top-bottom to verify chroma accuracy & motion
        let bar_y0 = h * 68 / 100;
        let bar_y1 = h * 80 / 100;
        let bar_x0 = w * 8 / 100;
        let bar_x1 = w * 92 / 100;
        let bar_w = bar_x1 - bar_x0;
        let palette: &[(u8, u8, u8)] = &[
            (239, 68, 68),   // Red
            (245, 158, 11),  // Amber
            (16, 185, 129),  // Emerald
            (6, 182, 212),   // Cyan
            (59, 130, 246),  // Blue
            (139, 92, 246),  // Violet
            (248, 250, 252), // White
        ];
        for (i, &(r, g, b)) in palette.iter().enumerate() {
            let x0 = bar_x0 + i * bar_w / palette.len();
            let x1 = bar_x0 + (i + 1) * bar_w / palette.len();
            fill_rect(&mut bgra, w, h, x0 as i32, bar_y0 as i32, x1 as i32, bar_y1 as i32, r, g, b);
        }

        // 3. Animated 60fps sweeping progress indicator (proves ultra-smooth motion)
        let sweep_y0 = h * 84 / 100;
        let sweep_y1 = sweep_y0 + 18;
        fill_rect(&mut bgra, w, h, bar_x0 as i32, sweep_y0 as i32, bar_x1 as i32, sweep_y1 as i32, 30, 41, 59);
        let phase = (t * 0.65) % 1.0;
        let block_w = (bar_w / 10) as i32;
        let bx = bar_x0 as i32 + (phase * (bar_w as i32 - block_w) as f32) as i32;
        fill_rect(&mut bgra, w, h, bx, sweep_y0 as i32, bx + block_w, sweep_y1 as i32, 6, 182, 212);

        // Moving bouncing circle in upper-right region
        let cx = (w as f32 * 0.78 + (t * 2.1).sin() * 90.0) as i32;
        let cy = (h as f32 * 0.36 + (t * 3.0).cos() * 60.0) as i32;
        fill_circle(&mut bgra, w, h, cx, cy, 28, 59, 130, 246);
        fill_circle(&mut bgra, w, h, cx, cy, 14, 224, 242, 254);

        // 4. Crisp info card & live telemetry text
        let card_x0 = (w * 8 / 100) as i32;
        let card_y0 = (h * 14 / 100) as i32;
        let card_x1 = (w * 64 / 100) as i32;
        let card_y1 = (h * 58 / 100) as i32;
        fill_rect(&mut bgra, w, h, card_x0, card_y0, card_x1, card_y1, 19, 26, 38);
        draw_rect_border(&mut bgra, w, h, card_x0, card_y0, card_x1, card_y1, 2, 56, 189, 248);

        let now_str = Local::now().format("%H:%M:%S%.3f").to_string();
        let input_snapshot = self.input_state.lock().unwrap().clone();
        let keys_str = if input_snapshot.recent_keys.is_empty() {
            "(WAITING INPUT)".to_string()
        } else {
            input_snapshot.recent_keys.iter().cloned().collect::<Vec<_>>().join(" ")
        };

        draw_text(&mut bgra, w, h, card_x0 + 28, card_y0 + 28, 3, "NODEX LOOPBACK CANVAS", 56, 189, 248);
        draw_text(&mut bgra, w, h, card_x0 + 28, card_y0 + 74, 2, &format!("RES: {}X{}   FRAME: {:06}", w, h, frame_idx), 241, 245, 249);
        draw_text(&mut bgra, w, h, card_x0 + 28, card_y0 + 108, 2, &format!("CLOCK: {}", now_str), 16, 185, 129);
        draw_text(&mut bgra, w, h, card_x0 + 28, card_y0 + 150, 2, &format!("MOUSE: {:.3}, {:.3}  MOVES: {}", input_snapshot.cursor_x, input_snapshot.cursor_y, input_snapshot.mouse_move_count), 251, 191, 36);
        draw_text(&mut bgra, w, h, card_x0 + 28, card_y0 + 184, 2, &format!("CLICKS: {}  SCROLL: {:.1}", input_snapshot.click_count, input_snapshot.scroll_accum_y), 244, 114, 182);
        draw_text(&mut bgra, w, h, card_x0 + 28, card_y0 + 226, 2, "KEYS:", 148, 163, 184);
        draw_text(&mut bgra, w, h, card_x0 + 100, card_y0 + 226, 2, &keys_str, 224, 242, 254);

        // 5. Render click ripple flash
        if let Some(clicked_at) = input_snapshot.last_click_at {
            let age = clicked_at.elapsed().as_secs_f32();
            if age < 0.45 {
                let rx = (input_snapshot.last_click_pos.0 * w as f32) as i32;
                let ry = (input_snapshot.last_click_pos.1 * h as f32) as i32;
                let radius = 14 + (age * 95.0) as i32;
                draw_circle_ring(&mut bgra, w, h, rx, ry, radius, 2, 251, 191, 36);
            }
        }

        // 6. Render live remote cursor crosshair
        if self.show_cursor {
            let mx = (input_snapshot.cursor_x * w as f32) as i32;
            let my = (input_snapshot.cursor_y * h as f32) as i32;
            let (cr, cg, cb) = if input_snapshot.left_down {
                (239, 68, 68)
            } else if input_snapshot.right_down {
                (168, 85, 247)
            } else {
                (16, 185, 129)
            };
            fill_rect(&mut bgra, w, h, mx - 18, my - 1, mx + 19, my + 2, cr, cg, cb);
            fill_rect(&mut bgra, w, h, mx - 1, my - 18, mx + 2, my + 19, cr, cg, cb);
            fill_circle(&mut bgra, w, h, mx, my, 5, 255, 255, 255);
        }

        CapturedFrame {
            width: self.width,
            height: self.height,
            bgra,
            pts_us: self.start.elapsed().as_micros() as u64,
        }
    }
}

impl ScreenCapturer for VirtualTestSource {
    fn next_frame(&mut self, timeout_ms: u32) -> Result<Option<CapturedFrame>> {
        let now = Instant::now();
        if self.next_tick > now {
            let wait = self.next_tick.duration_since(now);
            let max_wait = Duration::from_millis(timeout_ms as u64);
            if wait > max_wait {
                std::thread::sleep(max_wait);
                return Ok(None);
            }
            std::thread::sleep(wait);
        }
        self.next_tick = Instant::now() + self.frame_interval;
        Ok(Some(self.render_frame_now()))
    }
}

#[inline]
fn set_px(buf: &mut [u8], w: usize, h: usize, x: i32, y: i32, r: u8, g: u8, b: u8) {
    if x >= 0 && y >= 0 && (x as usize) < w && (y as usize) < h {
        let idx = (y as usize * w + x as usize) * 4;
        buf[idx] = b;
        buf[idx + 1] = g;
        buf[idx + 2] = r;
        buf[idx + 3] = 255;
    }
}

fn fill_rect(buf: &mut [u8], w: usize, h: usize, x0: i32, y0: i32, x1: i32, y1: i32, r: u8, g: u8, b: u8) {
    let sx = x0.max(0);
    let sy = y0.max(0);
    let ex = x1.min(w as i32);
    let ey = y1.min(h as i32);
    for y in sy..ey {
        for x in sx..ex {
            set_px(buf, w, h, x, y, r, g, b);
        }
    }
}

fn draw_rect_border(buf: &mut [u8], w: usize, h: usize, x0: i32, y0: i32, x1: i32, y1: i32, t: i32, r: u8, g: u8, b: u8) {
    fill_rect(buf, w, h, x0, y0, x1, y0 + t, r, g, b);
    fill_rect(buf, w, h, x0, y1 - t, x1, y1, r, g, b);
    fill_rect(buf, w, h, x0, y0, x0 + t, y1, r, g, b);
    fill_rect(buf, w, h, x1 - t, y0, x1, y1, r, g, b);
}

fn fill_circle(buf: &mut [u8], w: usize, h: usize, cx: i32, cy: i32, rad: i32, r: u8, g: u8, b: u8) {
    let r2 = rad * rad;
    for dy in -rad..=rad {
        for dx in -rad..=rad {
            if dx * dx + dy * dy <= r2 {
                set_px(buf, w, h, cx + dx, cy + dy, r, g, b);
            }
        }
    }
}

fn draw_circle_ring(buf: &mut [u8], w: usize, h: usize, cx: i32, cy: i32, rad: i32, thickness: i32, r: u8, g: u8, b: u8) {
    let outer2 = (rad + thickness) * (rad + thickness);
    let inner2 = (rad - thickness).max(0) * (rad - thickness).max(0);
    for dy in -(rad + thickness)..=(rad + thickness) {
        for dx in -(rad + thickness)..=(rad + thickness) {
            let d2 = dx * dx + dy * dy;
            if d2 <= outer2 && d2 >= inner2 {
                set_px(buf, w, h, cx + dx, cy + dy, r, g, b);
            }
        }
    }
}

fn draw_text(buf: &mut [u8], w: usize, h: usize, x: i32, y: i32, scale: i32, text: &str, r: u8, g: u8, b: u8) {
    let mut cx = x;
    for ch in text.chars() {
        let glyph = glyph_5x7(ch.to_ascii_uppercase());
        for (row_idx, row_bits) in glyph.iter().enumerate() {
            for col_idx in 0..5 {
                if (row_bits >> (4 - col_idx)) & 1 != 0 {
                    fill_rect(
                        buf,
                        w,
                        h,
                        cx + col_idx * scale,
                        y + row_idx as i32 * scale,
                        cx + (col_idx + 1) * scale,
                        y + (row_idx as i32 + 1) * scale,
                        r,
                        g,
                        b,
                    );
                }
            }
        }
        cx += 6 * scale;
    }
}

fn glyph_5x7(ch: char) -> [u8; 7] {
    match ch {
        'A' => [0b01110, 0b10001, 0b10001, 0b11111, 0b10001, 0b10001, 0b10001],
        'B' => [0b11110, 0b10001, 0b10001, 0b11110, 0b10001, 0b10001, 0b11110],
        'C' => [0b01110, 0b10001, 0b10000, 0b10000, 0b10000, 0b10001, 0b01110],
        'D' => [0b11100, 0b10010, 0b10001, 0b10001, 0b10001, 0b10010, 0b11100],
        'E' => [0b11111, 0b10000, 0b10000, 0b11110, 0b10000, 0b10000, 0b11111],
        'F' => [0b11111, 0b10000, 0b10000, 0b11110, 0b10000, 0b10000, 0b10000],
        'G' => [0b01110, 0b10001, 0b10000, 0b10111, 0b10001, 0b10001, 0b01110],
        'H' => [0b10001, 0b10001, 0b10001, 0b11111, 0b10001, 0b10001, 0b10001],
        'I' => [0b01110, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100, 0b01110],
        'J' => [0b00111, 0b00010, 0b00010, 0b00010, 0b10010, 0b10010, 0b01100],
        'K' => [0b10001, 0b10010, 0b10100, 0b11000, 0b10100, 0b10010, 0b10001],
        'L' => [0b10000, 0b10000, 0b10000, 0b10000, 0b10000, 0b10000, 0b11111],
        'M' => [0b10001, 0b11011, 0b10101, 0b10101, 0b10001, 0b10001, 0b10001],
        'N' => [0b10001, 0b11001, 0b10101, 0b10011, 0b10001, 0b10001, 0b10001],
        'O' => [0b01110, 0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b01110],
        'P' => [0b11110, 0b10001, 0b10001, 0b11110, 0b10000, 0b10000, 0b10000],
        'Q' => [0b01110, 0b10001, 0b10001, 0b10001, 0b10101, 0b10010, 0b01101],
        'R' => [0b11110, 0b10001, 0b10001, 0b11110, 0b10100, 0b10010, 0b10001],
        'S' => [0b01111, 0b10000, 0b10000, 0b01110, 0b00001, 0b00001, 0b11110],
        'T' => [0b11111, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100],
        'U' => [0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b01110],
        'V' => [0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b01010, 0b00100],
        'W' => [0b10001, 0b10001, 0b10001, 0b10101, 0b10101, 0b11011, 0b10001],
        'X' => [0b10001, 0b10001, 0b01010, 0b00100, 0b01010, 0b10001, 0b10001],
        'Y' => [0b10001, 0b10001, 0b01010, 0b00100, 0b00100, 0b00100, 0b00100],
        'Z' => [0b11111, 0b00001, 0b00010, 0b00100, 0b01000, 0b10000, 0b11111],
        '0' => [0b01110, 0b10001, 0b10011, 0b10101, 0b11001, 0b10001, 0b01110],
        '1' => [0b00100, 0b01100, 0b00100, 0b00100, 0b00100, 0b00100, 0b01110],
        '2' => [0b01110, 0b10001, 0b00001, 0b00110, 0b01000, 0b10000, 0b11111],
        '3' => [0b11110, 0b00001, 0b00001, 0b01110, 0b00001, 0b00001, 0b11110],
        '4' => [0b00010, 0b00110, 0b01010, 0b10010, 0b11111, 0b00010, 0b00010],
        '5' => [0b11111, 0b10000, 0b11110, 0b00001, 0b00001, 0b10001, 0b01110],
        '6' => [0b00110, 0b01000, 0b10000, 0b11110, 0b10001, 0b10001, 0b01110],
        '7' => [0b11111, 0b00001, 0b00010, 0b00100, 0b01000, 0b01000, 0b01000],
        '8' => [0b01110, 0b10001, 0b10001, 0b01110, 0b10001, 0b10001, 0b01110],
        '9' => [0b01110, 0b10001, 0b10001, 0b01111, 0b00001, 0b00010, 0b01100],
        ':' => [0b00000, 0b00100, 0b00100, 0b00000, 0b00100, 0b00100, 0b00000],
        '.' => [0b00000, 0b00000, 0b00000, 0b00000, 0b00000, 0b00100, 0b00100],
        ',' => [0b00000, 0b00000, 0b00000, 0b00000, 0b00100, 0b00100, 0b01000],
        '-' => [0b00000, 0b00000, 0b00000, 0b11111, 0b00000, 0b00000, 0b00000],
        '(' => [0b00010, 0b00100, 0b01000, 0b01000, 0b01000, 0b00100, 0b00010],
        ')' => [0b01000, 0b00100, 0b00010, 0b00010, 0b00010, 0b00100, 0b01000],
        '/' => [0b00001, 0b00010, 0b00010, 0b00100, 0b01000, 0b01000, 0b10000],
        _ => [0b00000; 7],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn virtual_test_source_respects_show_cursor() {
        let state = Arc::new(Mutex::new(VirtualInputState {
            cursor_x: 0.92,
            cursor_y: 0.10,
            ..Default::default()
        }));
        let mut with_cursor =
            VirtualTestSource::new(1280, 720, 60, state.clone()).with_show_cursor(true);
        let mut without_cursor =
            VirtualTestSource::new(1280, 720, 60, state).with_show_cursor(false);

        let f_on = with_cursor.render_frame_now();
        let f_off = without_cursor.render_frame_now();

        let mx = (0.92 * 1280.0) as usize;
        let my = (0.10 * 720.0) as usize;
        let idx = (my * 1280 + mx) * 4;

        assert_eq!(&f_on.bgra[idx..idx + 3], &[255, 255, 255]);
        assert!(
            f_off.bgra[idx] < 100 && f_off.bgra[idx + 1] < 100 && f_off.bgra[idx + 2] < 100,
            "expected dark background when show_cursor=false, got {:?}",
            &f_off.bgra[idx..idx + 4]
        );
    }
}
