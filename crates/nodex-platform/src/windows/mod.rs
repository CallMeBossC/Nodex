use std::ffi::c_void;
use std::mem::{size_of, zeroed};
use std::sync::Once;
use std::time::{Duration, Instant};

use anyhow::{anyhow, Result};
use nodex_protocol::{DisplayDescriptor, InputEvent, KeyCode, MouseButton};
use windows_sys::Win32::Foundation::{BOOL, LPARAM, RECT};
use windows_sys::Win32::Graphics::Gdi::{
    BitBlt, CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, EnumDisplayMonitors,
    GetDC, GetMonitorInfoW, ReleaseDC, SelectObject, SetStretchBltMode, StretchBlt, BITMAPINFO,
    BITMAPINFOHEADER, BI_RGB, COLORONCOLOR, DIB_RGB_COLORS, HDC, HGDIOBJ, HMONITOR,
    MONITORINFOEXW, SRCCOPY,
};
use windows_sys::Win32::System::DataExchange::GetClipboardSequenceNumber;
use windows_sys::Win32::System::Shutdown::LockWorkStation;
use windows_sys::Win32::System::StationsAndDesktops::{CloseDesktop, OpenInputDesktop};
use windows_sys::Win32::UI::HiDpi::{
    SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    MapVirtualKeyW, SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, INPUT_MOUSE, KEYBDINPUT,
    KEYEVENTF_EXTENDEDKEY, KEYEVENTF_KEYUP, KEYEVENTF_SCANCODE, MAPVK_VK_TO_VSC,
    MOUSEEVENTF_ABSOLUTE, MOUSEEVENTF_HWHEEL, MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP,
    MOUSEEVENTF_MIDDLEDOWN, MOUSEEVENTF_MIDDLEUP, MOUSEEVENTF_MOVE, MOUSEEVENTF_RIGHTDOWN,
    MOUSEEVENTF_RIGHTUP, MOUSEEVENTF_VIRTUALDESK, MOUSEEVENTF_WHEEL, MOUSEEVENTF_XDOWN,
    MOUSEEVENTF_XUP, MOUSEINPUT, VK_BACK, VK_CAPITAL, VK_CONTROL, VK_DELETE, VK_DOWN, VK_END,
    VK_ESCAPE, VK_F1, VK_F10, VK_F11, VK_F12, VK_F2, VK_F3, VK_F4, VK_F5, VK_F6, VK_F7, VK_F8,
    VK_F9, VK_HOME, VK_INSERT, VK_LCONTROL, VK_LEFT, VK_LMENU, VK_LSHIFT, VK_LWIN, VK_MENU,
    VK_NEXT, VK_OEM_1, VK_OEM_2, VK_OEM_3, VK_OEM_4, VK_OEM_5, VK_OEM_6, VK_OEM_7, VK_OEM_COMMA,
    VK_OEM_MINUS, VK_OEM_PERIOD, VK_OEM_PLUS, VK_PRIOR, VK_RCONTROL, VK_RETURN, VK_RIGHT,
    VK_RMENU, VK_RSHIFT, VK_RWIN, VK_SHIFT, VK_SPACE, VK_TAB, VK_UP,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    DrawIconEx, GetCursorInfo, GetIconInfo, GetSystemMetrics, CURSORINFO, CURSOR_SHOWING,
    DI_NORMAL, ICONINFO, MONITORINFOF_PRIMARY, SM_CXCURSOR, SM_CXVIRTUALSCREEN, SM_CYCURSOR,
    SM_CYVIRTUALSCREEN, SM_XVIRTUALSCREEN, SM_YVIRTUALSCREEN, XBUTTON1, XBUTTON2,
};

use crate::{CapturedFrame, DisplayRect, InputInjector, ScreenCapturer};

static DPI_INIT: Once = Once::new();

fn ensure_dpi_aware() {
    DPI_INIT.call_once(|| unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    });
}

unsafe extern "system" fn enum_monitor_cb(
    hmonitor: HMONITOR,
    _hdc: HDC,
    _rect: *mut RECT,
    lparam: LPARAM,
) -> BOOL {
    let list = &mut *(lparam as *mut Vec<DisplayDescriptor>);
    let mut info: MONITORINFOEXW = zeroed();
    info.monitorInfo.cbSize = size_of::<MONITORINFOEXW>() as u32;
    if GetMonitorInfoW(hmonitor, &mut info.monitorInfo) != 0 {
        let rc = info.monitorInfo.rcMonitor;
        let width = (rc.right - rc.left).max(1) as u32;
        let height = (rc.bottom - rc.top).max(1) as u32;
        let is_primary = (info.monitorInfo.dwFlags & MONITORINFOF_PRIMARY) != 0;
        let idx = list.len();
        list.push(DisplayDescriptor {
            id: idx as u32 + 1,
            name: if is_primary {
                format!("主显示器 {} ({}×{})", idx + 1, width, height)
            } else {
                format!("显示器 {} ({}×{})", idx + 1, width, height)
            },
            origin_x: rc.left,
            origin_y: rc.top,
            width,
            height,
            logical_width: width,
            logical_height: height,
            is_primary,
            is_virtual: false,
        });
    }
    1
}

pub fn list_displays() -> Vec<DisplayDescriptor> {
    ensure_dpi_aware();
    let mut list: Vec<DisplayDescriptor> = Vec::new();
    unsafe {
        EnumDisplayMonitors(
            std::ptr::null_mut(),
            std::ptr::null(),
            Some(enum_monitor_cb),
            &mut list as *mut Vec<DisplayDescriptor> as LPARAM,
        );
    }
    list
}

pub fn lock_screen() -> Result<()> {
    let ok = unsafe { LockWorkStation() };
    if ok != 0 {
        Ok(())
    } else {
        Err(anyhow!("LockWorkStation failed"))
    }
}

pub fn is_screen_locked() -> bool {
    const DESKTOP_READOBJECTS: u32 = 0x0001;
    unsafe {
        let hdesk = OpenInputDesktop(0, 0, DESKTOP_READOBJECTS);
        if hdesk.is_null() {
            true
        } else {
            let _ = CloseDesktop(hdesk);
            false
        }
    }
}

pub fn unlock_screen(_password: &str) -> crate::UnlockOutcome {
    if !is_screen_locked() {
        return crate::UnlockOutcome::AlreadyUnlocked;
    }
    crate::UnlockOutcome::Unsupported(
        "Windows 被控端受系统安全桌面隔离限制，当前用户态进程无法向锁屏界面自动输入密码"
            .to_string(),
    )
}

pub fn clipboard_change_count() -> Option<i64> {
    Some(unsafe { GetClipboardSequenceNumber() as i64 })
}

pub struct WinScreenCapturer {
    src_x: i32,
    src_y: i32,
    src_w: u32,
    src_h: u32,
    out_w: u32,
    out_h: u32,
    screen_dc: HDC,
    mem_dc: HDC,
    bitmap: HGDIOBJ,
    bits_ptr: *mut u8,
    show_cursor: bool,
    frame_interval: Duration,
    start: Instant,
    next_tick: Instant,
}

unsafe impl Send for WinScreenCapturer {}

impl WinScreenCapturer {
    pub fn start(
        display_id: u32,
        max_width: u32,
        max_height: u32,
        fps: u32,
        show_cursor: bool,
    ) -> Result<Self> {
        ensure_dpi_aware();
        let displays = list_displays();
        let target = displays
            .iter()
            .find(|d| d.id == display_id)
            .or_else(|| displays.iter().find(|d| d.is_primary))
            .or_else(|| displays.first())
            .ok_or_else(|| anyhow!("no active Windows monitors detected"))?;

        let src_w = target.width;
        let src_h = target.height;
        let max_w = if max_width > 0 { max_width } else { src_w };
        let max_h = if max_height > 0 { max_height } else { src_h };
        let scale = if src_w > max_w || src_h > max_h {
            (max_w as f64 / src_w as f64).min(max_h as f64 / src_h as f64)
        } else {
            1.0
        };
        // Multiple-of-8 width enables OpenH264 AVX2/wide SIMD path
        let out_w = (((src_w as f64 * scale).round() as u32) & !7).max(16);
        let out_h = (((src_h as f64 * scale).round() as u32) & !1).max(16);

        let screen_dc = unsafe { GetDC(std::ptr::null_mut()) };
        if screen_dc.is_null() {
            return Err(anyhow!("GetDC(NULL) failed"));
        }
        let mem_dc = unsafe { CreateCompatibleDC(screen_dc) };
        if mem_dc.is_null() {
            unsafe { ReleaseDC(std::ptr::null_mut(), screen_dc) };
            return Err(anyhow!("CreateCompatibleDC failed"));
        }

        let bmi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: out_w as i32,
                biHeight: -(out_h as i32), // Top-down DIB for direct BGRA copy
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB,
                biSizeImage: out_w * out_h * 4,
                biXPelsPerMeter: 0,
                biYPelsPerMeter: 0,
                biClrUsed: 0,
                biClrImportant: 0,
            },
            bmiColors: [unsafe { zeroed() }; 1],
        };

        let mut bits: *mut c_void = std::ptr::null_mut();
        let bitmap = unsafe {
            CreateDIBSection(mem_dc, &bmi, DIB_RGB_COLORS, &mut bits, std::ptr::null_mut(), 0)
        };
        if bitmap.is_null() || bits.is_null() {
            unsafe {
                DeleteDC(mem_dc);
                ReleaseDC(std::ptr::null_mut(), screen_dc);
            }
            return Err(anyhow!("CreateDIBSection failed"));
        }
        unsafe {
            SelectObject(mem_dc, bitmap as HGDIOBJ);
            SetStretchBltMode(mem_dc, COLORONCOLOR);
        };

        let now = Instant::now();
        Ok(Self {
            src_x: target.origin_x,
            src_y: target.origin_y,
            src_w,
            src_h,
            out_w,
            out_h,
            screen_dc,
            mem_dc,
            bitmap: bitmap as HGDIOBJ,
            bits_ptr: bits as *mut u8,
            show_cursor,
            frame_interval: Duration::from_secs_f64(1.0 / fps.max(1).min(240) as f64),
            start: now,
            next_tick: now,
        })
    }

    fn draw_cursor(&self) {
        unsafe {
            let mut ci: CURSORINFO = zeroed();
            ci.cbSize = size_of::<CURSORINFO>() as u32;
            if GetCursorInfo(&mut ci) == 0
                || (ci.flags & CURSOR_SHOWING) == 0
                || ci.hCursor.is_null()
            {
                return;
            }

            let mut ii: ICONINFO = zeroed();
            let (hot_x, hot_y) = if GetIconInfo(ci.hCursor, &mut ii) != 0 {
                let hx = ii.xHotspot as i32;
                let hy = ii.yHotspot as i32;
                if !ii.hbmMask.is_null() {
                    DeleteObject(ii.hbmMask as HGDIOBJ);
                }
                if !ii.hbmColor.is_null() {
                    DeleteObject(ii.hbmColor as HGDIOBJ);
                }
                (hx, hy)
            } else {
                (0, 0)
            };

            let rel_x = ci.ptScreenPos.x - self.src_x - hot_x;
            let rel_y = ci.ptScreenPos.y - self.src_y - hot_y;
            if rel_x < -128
                || rel_y < -128
                || rel_x >= self.src_w as i32 + 128
                || rel_y >= self.src_h as i32 + 128
            {
                return;
            }

            let (draw_x, draw_y, draw_w, draw_h) =
                if self.out_w == self.src_w && self.out_h == self.src_h {
                    (rel_x, rel_y, 0, 0)
                } else {
                    let sx = self.out_w as f64 / self.src_w as f64;
                    let sy = self.out_h as f64 / self.src_h as f64;
                    let cw = GetSystemMetrics(SM_CXCURSOR).max(16);
                    let ch = GetSystemMetrics(SM_CYCURSOR).max(16);
                    (
                        (rel_x as f64 * sx).round() as i32,
                        (rel_y as f64 * sy).round() as i32,
                        ((cw as f64 * sx).round() as i32).max(8),
                        ((ch as f64 * sy).round() as i32).max(8),
                    )
                };

            DrawIconEx(
                self.mem_dc,
                draw_x,
                draw_y,
                ci.hCursor,
                draw_w,
                draw_h,
                0,
                std::ptr::null_mut(),
                DI_NORMAL,
            );
        }
    }
}

impl ScreenCapturer for WinScreenCapturer {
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
        self.next_tick += self.frame_interval;
        let now_after = Instant::now();
        if now_after > self.next_tick + self.frame_interval * 2 {
            self.next_tick = now_after + self.frame_interval;
        }

        let ok = unsafe {
            if self.out_w == self.src_w && self.out_h == self.src_h {
                BitBlt(
                    self.mem_dc,
                    0,
                    0,
                    self.out_w as i32,
                    self.out_h as i32,
                    self.screen_dc,
                    self.src_x,
                    self.src_y,
                    SRCCOPY,
                )
            } else {
                StretchBlt(
                    self.mem_dc,
                    0,
                    0,
                    self.out_w as i32,
                    self.out_h as i32,
                    self.screen_dc,
                    self.src_x,
                    self.src_y,
                    self.src_w as i32,
                    self.src_h as i32,
                    SRCCOPY,
                )
            }
        };
        if ok == 0 {
            return Err(anyhow!("GDI screen capture failed"));
        }
        if self.show_cursor {
            self.draw_cursor();
        }
        let len = (self.out_w as usize) * (self.out_h as usize) * 4;
        let mut bgra = vec![0u8; len];
        unsafe {
            std::ptr::copy_nonoverlapping(self.bits_ptr, bgra.as_mut_ptr(), len);
        }
        Ok(Some(CapturedFrame {
            width: self.out_w,
            height: self.out_h,
            bgra,
            pts_us: self.start.elapsed().as_micros() as u64,
        }))
    }
}

impl Drop for WinScreenCapturer {
    fn drop(&mut self) {
        unsafe {
            if !self.bitmap.is_null() {
                DeleteObject(self.bitmap);
            }
            if !self.mem_dc.is_null() {
                DeleteDC(self.mem_dc);
            }
            if !self.screen_dc.is_null() {
                ReleaseDC(std::ptr::null_mut(), self.screen_dc);
            }
        }
    }
}

pub struct WinInputInjector;

impl Default for WinInputInjector {
    fn default() -> Self {
        Self::new()
    }
}

impl WinInputInjector {
    pub fn new() -> Self {
        Self
    }
}

impl InputInjector for WinInputInjector {
    fn inject(&mut self, event: &InputEvent, display_rect: DisplayRect) -> Result<()> {
        ensure_dpi_aware();
        let mut input: INPUT = unsafe { zeroed() };
        match event {
            InputEvent::MouseMove { norm_x, norm_y } => {
                let vx = unsafe { GetSystemMetrics(SM_XVIRTUALSCREEN) } as f64;
                let vy = unsafe { GetSystemMetrics(SM_YVIRTUALSCREEN) } as f64;
                let vw = (unsafe { GetSystemMetrics(SM_CXVIRTUALSCREEN) } as f64 - 1.0).max(1.0);
                let vh = (unsafe { GetSystemMetrics(SM_CYVIRTUALSCREEN) } as f64 - 1.0).max(1.0);
                let abs_x = display_rect.origin_x as f64
                    + (norm_x.clamp(0.0, 1.0) as f64) * (display_rect.width.saturating_sub(1) as f64);
                let abs_y = display_rect.origin_y as f64
                    + (norm_y.clamp(0.0, 1.0) as f64) * (display_rect.height.saturating_sub(1) as f64);
                let dx = (((abs_x - vx) * 65535.0) / vw).round().clamp(0.0, 65535.0) as i32;
                let dy = (((abs_y - vy) * 65535.0) / vh).round().clamp(0.0, 65535.0) as i32;

                input.r#type = INPUT_MOUSE;
                input.Anonymous = INPUT_0 {
                    mi: MOUSEINPUT {
                        dx,
                        dy,
                        mouseData: 0,
                        dwFlags: MOUSEEVENTF_MOVE | MOUSEEVENTF_ABSOLUTE | MOUSEEVENTF_VIRTUALDESK,
                        time: 0,
                        dwExtraInfo: 0,
                    },
                };
            }
            InputEvent::MouseButton { button, pressed } => {
                let (flags, data) = match (button, pressed) {
                    (MouseButton::Left, true) => (MOUSEEVENTF_LEFTDOWN, 0),
                    (MouseButton::Left, false) => (MOUSEEVENTF_LEFTUP, 0),
                    (MouseButton::Right, true) => (MOUSEEVENTF_RIGHTDOWN, 0),
                    (MouseButton::Right, false) => (MOUSEEVENTF_RIGHTUP, 0),
                    (MouseButton::Middle, true) => (MOUSEEVENTF_MIDDLEDOWN, 0),
                    (MouseButton::Middle, false) => (MOUSEEVENTF_MIDDLEUP, 0),
                    (MouseButton::Back, true) => (MOUSEEVENTF_XDOWN, XBUTTON1 as u32),
                    (MouseButton::Back, false) => (MOUSEEVENTF_XUP, XBUTTON1 as u32),
                    (MouseButton::Forward, true) => (MOUSEEVENTF_XDOWN, XBUTTON2 as u32),
                    (MouseButton::Forward, false) => (MOUSEEVENTF_XUP, XBUTTON2 as u32),
                };
                input.r#type = INPUT_MOUSE;
                input.Anonymous = INPUT_0 {
                    mi: MOUSEINPUT {
                        dx: 0,
                        dy: 0,
                        mouseData: data,
                        dwFlags: flags,
                        time: 0,
                        dwExtraInfo: 0,
                    },
                };
            }
            InputEvent::MouseScroll { dx, dy } => {
                if dy.abs() > 0.01 {
                    input.r#type = INPUT_MOUSE;
                    input.Anonymous = INPUT_0 {
                        mi: MOUSEINPUT {
                            dx: 0,
                            dy: 0,
                            mouseData: (*dy * 5.0) as i32 as u32,
                            dwFlags: MOUSEEVENTF_WHEEL,
                            time: 0,
                            dwExtraInfo: 0,
                        },
                    };
                    unsafe { SendInput(1, &input, size_of::<INPUT>() as i32) };
                }
                if dx.abs() > 0.01 {
                    input.r#type = INPUT_MOUSE;
                    input.Anonymous = INPUT_0 {
                        mi: MOUSEINPUT {
                            dx: 0,
                            dy: 0,
                            mouseData: (*dx * 5.0) as i32 as u32,
                            dwFlags: MOUSEEVENTF_HWHEEL,
                            time: 0,
                            dwExtraInfo: 0,
                        },
                    };
                    unsafe { SendInput(1, &input, size_of::<INPUT>() as i32) };
                }
                return Ok(());
            }
            InputEvent::Key { key, pressed, .. } => {
                let Some((vk, extended)) = keycode_to_win_vk(*key) else {
                    return Ok(());
                };
                let scan = unsafe { MapVirtualKeyW(vk as u32, MAPVK_VK_TO_VSC) } as u16;
                let mut flags = if scan != 0 { KEYEVENTF_SCANCODE } else { 0 };
                if !pressed {
                    flags |= KEYEVENTF_KEYUP;
                }
                if extended {
                    flags |= KEYEVENTF_EXTENDEDKEY;
                }
                input.r#type = INPUT_KEYBOARD;
                input.Anonymous = INPUT_0 {
                    ki: KEYBDINPUT {
                        wVk: vk,
                        wScan: scan,
                        dwFlags: flags,
                        time: 0,
                        dwExtraInfo: 0,
                    },
                };
            }
        }
        unsafe { SendInput(1, &input, size_of::<INPUT>() as i32) };
        Ok(())
    }
}

fn keycode_to_win_vk(key: KeyCode) -> Option<(u16, bool)> {
    Some(match key {
        KeyCode::A => (0x41, false),
        KeyCode::B => (0x42, false),
        KeyCode::C => (0x43, false),
        KeyCode::D => (0x44, false),
        KeyCode::E => (0x45, false),
        KeyCode::F => (0x46, false),
        KeyCode::G => (0x47, false),
        KeyCode::H => (0x48, false),
        KeyCode::I => (0x49, false),
        KeyCode::J => (0x4A, false),
        KeyCode::K => (0x4B, false),
        KeyCode::L => (0x4C, false),
        KeyCode::M => (0x4D, false),
        KeyCode::N => (0x4E, false),
        KeyCode::O => (0x4F, false),
        KeyCode::P => (0x50, false),
        KeyCode::Q => (0x51, false),
        KeyCode::R => (0x52, false),
        KeyCode::S => (0x53, false),
        KeyCode::T => (0x54, false),
        KeyCode::U => (0x55, false),
        KeyCode::V => (0x56, false),
        KeyCode::W => (0x57, false),
        KeyCode::X => (0x58, false),
        KeyCode::Y => (0x59, false),
        KeyCode::Z => (0x5A, false),
        KeyCode::Digit0 => (0x30, false),
        KeyCode::Digit1 => (0x31, false),
        KeyCode::Digit2 => (0x32, false),
        KeyCode::Digit3 => (0x33, false),
        KeyCode::Digit4 => (0x34, false),
        KeyCode::Digit5 => (0x35, false),
        KeyCode::Digit6 => (0x36, false),
        KeyCode::Digit7 => (0x37, false),
        KeyCode::Digit8 => (0x38, false),
        KeyCode::Digit9 => (0x39, false),
        KeyCode::Minus => (VK_OEM_MINUS, false),
        KeyCode::Equal => (VK_OEM_PLUS, false),
        KeyCode::BracketLeft => (VK_OEM_4, false),
        KeyCode::BracketRight => (VK_OEM_6, false),
        KeyCode::Backslash => (VK_OEM_5, false),
        KeyCode::Semicolon => (VK_OEM_1, false),
        KeyCode::Quote => (VK_OEM_7, false),
        KeyCode::Backquote => (VK_OEM_3, false),
        KeyCode::Comma => (VK_OEM_COMMA, false),
        KeyCode::Period => (VK_OEM_PERIOD, false),
        KeyCode::Slash => (VK_OEM_2, false),
        KeyCode::Space => (VK_SPACE, false),
        KeyCode::Enter => (VK_RETURN, false),
        KeyCode::Tab => (VK_TAB, false),
        KeyCode::Backspace => (VK_BACK, false),
        KeyCode::Escape => (VK_ESCAPE, false),
        KeyCode::Delete => (VK_DELETE, true),
        KeyCode::Insert => (VK_INSERT, true),
        KeyCode::Home => (VK_HOME, true),
        KeyCode::End => (VK_END, true),
        KeyCode::PageUp => (VK_PRIOR, true),
        KeyCode::PageDown => (VK_NEXT, true),
        KeyCode::CapsLock => (VK_CAPITAL, false),
        KeyCode::ArrowLeft => (VK_LEFT, true),
        KeyCode::ArrowRight => (VK_RIGHT, true),
        KeyCode::ArrowUp => (VK_UP, true),
        KeyCode::ArrowDown => (VK_DOWN, true),
        KeyCode::F1 => (VK_F1, false),
        KeyCode::F2 => (VK_F2, false),
        KeyCode::F3 => (VK_F3, false),
        KeyCode::F4 => (VK_F4, false),
        KeyCode::F5 => (VK_F5, false),
        KeyCode::F6 => (VK_F6, false),
        KeyCode::F7 => (VK_F7, false),
        KeyCode::F8 => (VK_F8, false),
        KeyCode::F9 => (VK_F9, false),
        KeyCode::F10 => (VK_F10, false),
        KeyCode::F11 => (VK_F11, false),
        KeyCode::F12 => (VK_F12, false),
        KeyCode::ShiftLeft => (VK_LSHIFT, false),
        KeyCode::ShiftRight => (VK_RSHIFT, false),
        KeyCode::ControlLeft => (VK_LCONTROL, false),
        KeyCode::ControlRight => (VK_RCONTROL, true),
        KeyCode::AltLeft => (VK_LMENU, false),
        KeyCode::AltRight => (VK_RMENU, true),
        KeyCode::MetaLeft => (VK_LWIN, true),
        KeyCode::MetaRight => (VK_RWIN, true),
        _ => {
            let _ = (VK_CONTROL, VK_MENU, VK_SHIFT);
            return None;
        }
    })
}
