#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
#![allow(unsafe_op_in_unsafe_fn)]

mod app;
mod gfx;
mod model;
mod sys;
mod text;
mod theme;
mod ui;

use std::ffi::c_void;
use std::ptr;
use std::time::{Duration, Instant};

use app::App;
use gfx::Canvas;
use model::{CursorKind, WindowCmd};
use sys::*;
use text::TextSystem;
use theme::*;

struct Surface {
    memdc: HDC,
    bitmap: HBITMAP,
    old_bitmap: HGDIOBJ,
    bits: *mut u8,
    width: u32,
    height: u32,
}

impl Surface {
    fn create(width: u32, height: u32) -> Option<Self> {
        if width == 0 || height == 0 {
            return None;
        }
        unsafe {
            let memdc = CreateCompatibleDC(ptr::null_mut());
            if memdc.is_null() {
                return None;
            }
            let header = BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: width as i32,
                biHeight: -(height as i32),
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB,
                biSizeImage: 0,
                biXPelsPerMeter: 0,
                biYPelsPerMeter: 0,
                biClrUsed: 0,
                biClrImportant: 0,
            };
            let mut bits: *mut c_void = ptr::null_mut();
            let bitmap = CreateDIBSection(
                memdc,
                &header,
                DIB_RGB_COLORS,
                &mut bits,
                ptr::null_mut(),
                0,
            );
            if bitmap.is_null() || bits.is_null() {
                DeleteDC(memdc);
                return None;
            }
            let old_bitmap = SelectObject(memdc, bitmap);
            Some(Self {
                memdc,
                bitmap,
                old_bitmap,
                bits: bits as *mut u8,
                width,
                height,
            })
        }
    }

    fn release(&mut self) {
        unsafe {
            if !self.bitmap.is_null() && !self.memdc.is_null() {
                SelectObject(self.memdc, self.old_bitmap);
                DeleteObject(self.bitmap);
            }
            if !self.memdc.is_null() {
                DeleteDC(self.memdc);
            }
        }
        self.bitmap = ptr::null_mut();
        self.memdc = ptr::null_mut();
        self.bits = ptr::null_mut();
    }

    fn resize(&mut self, width: u32, height: u32) -> bool {
        self.release();
        match Self::create(width, height) {
            Some(surface) => {
                *self = surface;
                true
            }
            None => false,
        }
    }
}

impl Drop for Surface {
    fn drop(&mut self) {
        self.release();
    }
}

struct Desktop {
    hwnd: HWND,
    width: u32,
    height: u32,
    surface: Surface,
    canvas: Canvas,
    text: TextSystem,
    app: App,
    background: Vec<u8>,
    normal_rect: RECT,
    maximized: bool,
    cursors: [HCURSOR; 3],
    last_frame: Instant,
    fps_ema: f32,
    profile_path: Option<std::path::PathBuf>,
    frame_counter: u64,
}

impl Desktop {
    fn new(hwnd: HWND, fallback_width: u32, fallback_height: u32) -> Option<Self> {
        let mut rc = RECT::default();
        unsafe {
            GetClientRect(hwnd, &mut rc);
        }
        let mut width = rc.width().max(1) as u32;
        let mut height = rc.height().max(1) as u32;
        if width <= 2 || height <= 2 {
            width = fallback_width;
            height = fallback_height;
        }
        let surface = Surface::create(width, height)?;
        let canvas = Canvas::new(width, height);
        let background = build_background(width, height);
        let text = TextSystem::new();
        let app = App::new(width, height);
        let mut normal_rect = RECT::default();
        unsafe {
            GetWindowRect(hwnd, &mut normal_rect);
        }
        let cursors = unsafe {
            [
                LoadCursorW(ptr::null_mut(), make_int_resource(IDC_ARROW)),
                LoadCursorW(ptr::null_mut(), make_int_resource(IDC_HAND)),
                LoadCursorW(ptr::null_mut(), make_int_resource(IDC_IBEAM)),
            ]
        };
        Some(Self {
            hwnd,
            width,
            height,
            surface,
            canvas,
            text,
            app,
            background,
            normal_rect,
            maximized: false,
            cursors,
            last_frame: Instant::now(),
            fps_ema: 0.0,
            profile_path: std::env::var_os("SWARM_PROFILE_FILE").map(std::path::PathBuf::from),
            frame_counter: 0,
        })
    }

    fn resize(&mut self, width: u32, height: u32) {
        if width == 0 || height == 0 || (width == self.width && height == self.height) {
            return;
        }
        if self.surface.resize(width, height) {
            self.width = width;
            self.height = height;
            self.canvas.resize(width, height);
            self.background = build_background(width, height);
            self.app.resize(width, height);
        }
    }

    fn render_frame(&mut self) {
        if self.width == 0 || self.height == 0 {
            return;
        }
        let t0 = Instant::now();
        self.canvas.clear();
        let t1 = Instant::now();
        self.canvas.blit_background(&self.background);
        let t2 = Instant::now();
        self.app.render(&mut self.canvas, &mut self.text);
        let t3 = Instant::now();

        let count = (self.width as usize) * (self.height as usize) * 4;
        let source = self.canvas.pixmap.data();
        let dest = unsafe { std::slice::from_raw_parts_mut(self.surface.bits, count) };
        // Source is premultiplied RGBA; the DIB expects BGRX little-endian.
        let pairs = dest.chunks_exact_mut(4).zip(source.chunks_exact(4));
        for (target, pixel) in pairs {
            let src = u32::from_ne_bytes([pixel[0], pixel[1], pixel[2], pixel[3]]);
            let swapped = 0xFF00_0000
                | ((src & 0x00FF_0000) >> 16)
                | (src & 0x0000_FF00)
                | ((src & 0x0000_00FF) << 16);
            target.copy_from_slice(&swapped.to_ne_bytes());
        }
        let t4 = Instant::now();
        self.text
            .draw_commands(self.surface.memdc, &self.canvas.texts);
        let t5 = Instant::now();

        unsafe {
            let window_dc = GetDC(self.hwnd);
            if !window_dc.is_null() {
                BitBlt(
                    window_dc,
                    0,
                    0,
                    self.width as i32,
                    self.height as i32,
                    self.surface.memdc,
                    0,
                    0,
                    SRCCOPY,
                );
                ReleaseDC(self.hwnd, window_dc);
            }
        }
        let t6 = Instant::now();
        if let Some(path) = &self.profile_path {
            if self.frame_counter % 15 == 0 {
                use std::io::Write as _;
                if let Ok(mut file) = std::fs::OpenOptions::new().create(true).append(true).open(path) {
                    let line = format!(
                        "frame={} clear={:.2} blit={:.2} app={:.2} composite={:.2} text={:.2} present={:.2} total={:.2} texts={}\n",
                        self.frame_counter,
                        (t1 - t0).as_secs_f64() * 1000.0,
                        (t2 - t1).as_secs_f64() * 1000.0,
                        (t3 - t2).as_secs_f64() * 1000.0,
                        (t4 - t3).as_secs_f64() * 1000.0,
                        (t5 - t4).as_secs_f64() * 1000.0,
                        (t6 - t5).as_secs_f64() * 1000.0,
                        (t6 - t0).as_secs_f64() * 1000.0,
                        self.canvas.texts.len(),
                    );
                    let _ = file.write_all(line.as_bytes());
                }
            }
        }
        self.frame_counter = self.frame_counter.wrapping_add(1);

        if let Some(command) = self.app.take_window_cmd() {
            self.handle_window_command(command);
        }
        self.apply_cursor();

        let now = Instant::now();
        let delta = now.duration_since(self.last_frame).as_secs_f32();
        self.last_frame = now;
        if delta > 0.0001 {
            let instant_fps = 1.0 / delta;
            if self.fps_ema > 0.0 {
                self.fps_ema = self.fps_ema * 0.9 + instant_fps * 0.1;
            } else {
                self.fps_ema = instant_fps;
            }
        }
        let elapsed_ms = t0.elapsed().as_secs_f32() * 1000.0;
        self.app.update_telemetry(elapsed_ms.max(0.1), self.fps_ema);
    }

    fn handle_window_command(&mut self, command: WindowCmd) {
        match command {
            WindowCmd::Minimize => unsafe {
                ShowWindow(self.hwnd, SW_MINIMIZE);
            },
            WindowCmd::ToggleMaximize => self.toggle_maximize(),
            WindowCmd::Close => unsafe {
                PostMessageW(self.hwnd, WM_CLOSE, 0, 0);
            },
        }
    }

    fn toggle_maximize(&mut self) {
        if !self.maximized {
            let mut rect = RECT::default();
            unsafe {
                GetWindowRect(self.hwnd, &mut rect);
            }
            self.normal_rect = rect;
            let monitor = unsafe { MonitorFromWindow(self.hwnd, MONITOR_DEFAULTTONEAREST) };
            let mut info = MONITORINFO {
                cbSize: std::mem::size_of::<MONITORINFO>() as u32,
                ..Default::default()
            };
            let ok = unsafe { GetMonitorInfoW(monitor, &mut info) != 0 };
            let target = if ok {
                info.rcWork
            } else {
                RECT {
                    left: 0,
                    top: 0,
                    right: unsafe { GetSystemMetrics(0) },
                    bottom: unsafe { GetSystemMetrics(1) },
                }
            };
            unsafe {
                SetWindowPos(
                    self.hwnd,
                    ptr::null_mut(),
                    target.left,
                    target.top,
                    target.width(),
                    target.height(),
                    SWP_NOZORDER | SWP_NOACTIVATE,
                );
            }
            self.maximized = true;
            self.app.set_maximized(true);
        } else {
            let rect = self.normal_rect;
            unsafe {
                SetWindowPos(
                    self.hwnd,
                    ptr::null_mut(),
                    rect.left,
                    rect.top,
                    rect.width(),
                    rect.height(),
                    SWP_NOZORDER | SWP_NOACTIVATE,
                );
            }
            self.maximized = false;
            self.app.set_maximized(false);
        }
    }

    fn apply_cursor(&self) {
        let index = match self.app.cursor() {
            CursorKind::Arrow => 0,
            CursorKind::Hand => 1,
            CursorKind::IBeam => 2,
        };
        unsafe {
            SetCursor(self.cursors[index]);
        }
    }

    fn hit_test(&self, lparam: LPARAM) -> LRESULT {
        let mut point = POINT {
            x: loword(lparam),
            y: hiword(lparam),
        };
        unsafe {
            ScreenToClient(self.hwnd, &mut point);
        }
        let x = point.x as f32;
        let y = point.y as f32;
        let width = self.width as f32;
        let height = self.height as f32;
        if !self.maximized {
            let border = 5.0f32;
            let left = x < border;
            let right = x >= width - border;
            let top = y < border;
            let bottom = y >= height - border;
            if top && left {
                return HTTOPLEFT;
            }
            if top && right {
                return HTTOPRIGHT;
            }
            if bottom && left {
                return HTBOTTOMLEFT;
            }
            if bottom && right {
                return HTBOTTOMRIGHT;
            }
            if left {
                return HTLEFT;
            }
            if right {
                return HTRIGHT;
            }
            if top {
                return HTTOP;
            }
            if bottom {
                return HTBOTTOM;
            }
        }
        if y < theme::TOPBAR_H && x < width - app::TITLEBAR_CONTROLS_W {
            return HTCAPTION;
        }
        HTCLIENT
    }

    fn min_max_info(&self, lparam: LPARAM) {
        unsafe {
            let info = &mut *(lparam as *mut MINMAXINFO);
            info.ptMinTrackSize = POINT { x: 1220, y: 660 };
        }
    }
}

unsafe extern "system" fn wnd_proc(
    hwnd: HWND,
    message: UINT,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let desktop_ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut Desktop;
    match message {
        WM_NCCALCSIZE => {
            if wparam != 0 {
                0
            } else {
                DefWindowProcW(hwnd, message, wparam, lparam)
            }
        }
        WM_NCHITTEST => {
            if !desktop_ptr.is_null() {
                (*desktop_ptr).hit_test(lparam)
            } else {
                HTCLIENT
            }
        }
        WM_GETMINMAXINFO => {
            if !desktop_ptr.is_null() {
                (*desktop_ptr).min_max_info(lparam);
                0
            } else {
                DefWindowProcW(hwnd, message, wparam, lparam)
            }
        }
        WM_SIZE => {
            if !desktop_ptr.is_null() && wparam != 1 {
                let width = loword(lparam).max(0) as u32;
                let height = hiword(lparam).max(0) as u32;
                if width > 0 && height > 0 {
                    (*desktop_ptr).resize(width, height);
                }
            }
            0
        }
        WM_PAINT => {
            ValidateRect(hwnd, ptr::null());
            0
        }
        WM_ERASEBKGND => 1,
        WM_LBUTTONDOWN => {
            if !desktop_ptr.is_null() {
                let x = loword(lparam) as f32;
                let y = hiword(lparam) as f32;
                (*desktop_ptr).app.pointer_down(x, y);
            }
            SetFocus(hwnd);
            SetCapture(hwnd);
            0
        }
        WM_LBUTTONUP => {
            if !desktop_ptr.is_null() {
                let x = loword(lparam) as f32;
                let y = hiword(lparam) as f32;
                (*desktop_ptr).app.pointer_up(x, y);
            }
            ReleaseCapture();
            0
        }
        WM_MOUSEMOVE => {
            if !desktop_ptr.is_null() {
                let x = loword(lparam) as f32;
                let y = hiword(lparam) as f32;
                (*desktop_ptr).app.pointer_move(x, y);
            }
            0
        }
        WM_MOUSEWHEEL => {
            if !desktop_ptr.is_null() {
                let delta = (((wparam >> 16) & 0xFFFF) as u16 as i16 as i32) / 120;
                let mut point = POINT {
                    x: loword(lparam),
                    y: hiword(lparam),
                };
                ScreenToClient(hwnd, &mut point);
                (*desktop_ptr)
                    .app
                    .wheel(delta, point.x as f32, point.y as f32);
            }
            0
        }
        WM_CHAR => {
            if !desktop_ptr.is_null() {
                let ctrl = (GetKeyState(VK_CONTROL) as u16 & 0x8000) != 0;
                if let Some(ch) = char::from_u32(wparam as u32) {
                    (*desktop_ptr).app.char_input(ch, ctrl);
                }
            }
            0
        }
        WM_KEYDOWN => {
            if !desktop_ptr.is_null() {
                let ctrl = (GetKeyState(VK_CONTROL) as u16 & 0x8000) != 0;
                let shift = (GetKeyState(VK_SHIFT) as u16 & 0x8000) != 0;
                (*desktop_ptr)
                    .app
                    .key_down(wparam as i32, ctrl, shift);
            }
            0
        }
        WM_SETCURSOR => {
            if !desktop_ptr.is_null() && (lparam & 0xFFFF) == HTCLIENT as isize {
                (*desktop_ptr).apply_cursor();
                1
            } else {
                DefWindowProcW(hwnd, message, wparam, lparam)
            }
        }
        WM_NCLBUTTONDBLCLK => {
            if wparam as isize == HTCAPTION && !desktop_ptr.is_null() {
                (*desktop_ptr).toggle_maximize();
                0
            } else {
                DefWindowProcW(hwnd, message, wparam, lparam)
            }
        }
        WM_NCMOUSEMOVE => {
            if !desktop_ptr.is_null() {
                (*desktop_ptr).app.pointer_leave();
            }
            DefWindowProcW(hwnd, message, wparam, lparam)
        }
        WM_CAPTURECHANGED => {
            if !desktop_ptr.is_null() {
                (*desktop_ptr).app.pointer_up(-1.0, -1.0);
            }
            0
        }
        WM_ACTIVATE => {
            if !desktop_ptr.is_null() {
                (*desktop_ptr).app.dirty = true;
            }
            DefWindowProcW(hwnd, message, wparam, lparam)
        }
        WM_CLOSE => {
            DestroyWindow(hwnd);
            0
        }
        WM_DESTROY => {
            PostQuitMessage(0);
            0
        }
        _ => DefWindowProcW(hwnd, message, wparam, lparam),
    }
}

fn main() {
    let arguments: Vec<String> = std::env::args().collect();
    if arguments.iter().any(|argument| argument == "--font-report") {
        let mut system = TextSystem::new();
        for (name, ok) in &system.registered {
            println!("registered {name}: {ok}");
        }
        for (font, face) in system.face_check() {
            println!("face {font} -> {face}");
        }
        return;
    }

    unsafe {
        let _ = SetProcessDPIAware();
        timeBeginPeriod(1);
        let instance = GetModuleHandleW(ptr::null());
        let class_name = wide_null("SwarmDesktopWindowClass");
        let class = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            style: CS_HREDRAW | CS_VREDRAW | CS_DBLCLKS,
            lpfnWndProc: Some(wnd_proc),
            cbClsExtra: 0,
            cbWndExtra: 0,
            hInstance: instance,
            hIcon: LoadIconW(ptr::null_mut(), make_int_resource(32512)),
            hCursor: LoadCursorW(ptr::null_mut(), make_int_resource(IDC_ARROW)),
            hbrBackground: ptr::null_mut(),
            lpszMenuName: ptr::null(),
            lpszClassName: class_name.as_ptr(),
            hIconSm: LoadIconW(ptr::null_mut(), make_int_resource(32512)),
        };
        RegisterClassExW(&class);

        let work = work_area();
        let work_w = work.width().max(800);
        let work_h = work.height().max(600);
        let width = 1344.min(work_w - 8);
        let height = 700.min(work_h - 8);
        let x = work.left + (work_w - width) / 2;
        let y = work.top + (work_h - height) / 2;
        let title = wide_null("SWARM Harness");
        let style = WS_POPUP | WS_THICKFRAME | WS_MINIMIZEBOX | WS_SYSMENU | WS_CLIPCHILDREN;
        let hwnd = CreateWindowExW(
            WS_EX_APPWINDOW,
            class_name.as_ptr(),
            title.as_ptr(),
            style,
            x,
            y,
            width,
            height,
            ptr::null_mut(),
            ptr::null_mut(),
            instance,
            ptr::null_mut(),
        );
        if hwnd.is_null() {
            eprintln!("could not create the SWARM window");
            timeEndPeriod(1);
            return;
        }

        let mut desktop_box = match Desktop::new(hwnd, width as u32, height as u32) {
            Some(desktop) => Box::new(desktop),
            None => {
                DestroyWindow(hwnd);
                eprintln!("could not allocate the SWARM software renderer");
                timeEndPeriod(1);
                return;
            }
        };
        let desktop_ptr: *mut Desktop = &mut *desktop_box;
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, desktop_ptr as isize);
        // Window has no non-client frame; make the client match the intended size.
        SetWindowPos(
            hwnd,
            ptr::null_mut(),
            x,
            y,
            width,
            height,
            SWP_NOZORDER | SWP_NOACTIVATE,
        );
        desktop_box.app.dirty = true;
        ShowWindow(hwnd, SW_SHOW);
        SetForegroundWindow(hwnd);
        UpdateWindow(hwnd);

        let mut message = MSG::default();
        let mut last_render = Instant::now() - Duration::from_secs(1);
        loop {
            while PeekMessageW(&mut message, ptr::null_mut(), 0, 0, PM_REMOVE) != 0 {
                if message.message == WM_QUIT {
                    timeEndPeriod(1);
                    return;
                }
                TranslateMessage(&message);
                DispatchMessageW(&message);
            }
            let desktop = &mut *desktop_ptr;
            desktop.app.poll_events();
            let minimized = IsIconic(hwnd) != 0;
            if !minimized && desktop.app.needs_render() {
                desktop.render_frame();
                last_render = Instant::now();
            }
            let wait_ms = if minimized {
                45u32
            } else if desktop.app.needs_animation() {
                let target = Duration::from_millis(desktop.app.frame_interval_ms() as u64);
                let elapsed = last_render.elapsed();
                if elapsed >= target {
                    1
                } else {
                    let remaining = (target - elapsed).as_millis() as u32;
                    remaining.clamp(1, 16)
                }
            } else if desktop.app.needs_render() {
                1
            } else {
                80
            };
            MsgWaitForMultipleObjects(0, ptr::null(), 0, wait_ms, QS_ALLINPUT);
        }
    }
}

fn background_pixel_at(x: i32, y: i32, width: i32, height: i32) -> [u8; 3] {
    let fx = x as f32;
    let fy = y as f32;
    let wf = width as f32;
    let hf = height as f32;

    let t = (fy / hf).clamp(0.0, 1.0);
    let mut r = 4.5 - 2.2 * t;
    let mut g = 21.0 - 11.5 * t;
    let mut b = 20.0 - 10.5 * t;

    // Cool top haze.
    let haze = (1.0 - (fy / (hf * 0.32)).clamp(0.0, 1.0)).powf(2.2);
    g += haze * 2.8;
    b += haze * 2.6;

    // Hero-side aquamarine glow.
    let gx = wf * 0.815;
    let gy = hf * 0.50;
    let dx = (fx - gx) / (wf * 0.34);
    let dy = (fy - gy) / (hf * 0.52);
    let glow = (-(dx * dx + dy * dy) * 2.0).exp();
    r += 3.2 * glow;
    g += 32.0 * glow;
    b += 30.0 * glow;

    // Soft sidebar plume.
    let sx = (fx - wf * 0.045) / (wf * 0.30);
    let sy = (fy - hf * 0.23) / (hf * 0.55);
    let side = (-(sx * sx + sy * sy) * 2.2).exp();
    r += 1.2 * side;
    g += 9.0 * side;
    b += 8.5 * side;

    // Bottom cool bounce.
    let bx = (fx - wf * 0.62) / (wf * 0.42);
    let by = (fy - hf * 1.03) / (hf * 0.35);
    let bottom = (-(bx * bx + by * by) * 2.0).exp();
    r += 0.6 * bottom;
    g += 8.5 * bottom;
    b += 8.0 * bottom;

    // Mineral texture, three octaves.
    let n = value_noise(fx * 0.017, fy * 0.017) * 0.56
        + value_noise(fx * 0.043 + 13.7, fy * 0.043 + 7.1) * 0.30
        + value_noise(fx * 0.105 + 2.3, fy * 0.105 + 9.4) * 0.14;
    let n2 = value_noise(fx * 0.010 + 31.0, fy * 0.010 + 17.0);
    let tex = (n - 0.5) * 17.0;
    r += tex * 0.30;
    g += tex * 0.92;
    b += tex * 0.82;

    // Caustic filaments.
    let wave = ((fx * 0.0125 + fy * 0.0072) + n * 5.2 + n2 * 2.6).sin();
    let caustic = (1.0 - wave.abs()).powf(11.0);
    r += caustic * 0.8;
    g += caustic * 5.5;
    b += caustic * 5.0;

    // Blueprint grid.
    if x.rem_euclid(32) == 0 {
        let strength = if x.rem_euclid(128) == 0 { 2.1 } else { 0.78 };
        g += strength;
        b += strength * 0.92;
        r += strength * 0.14;
    }
    if y.rem_euclid(32) == 0 {
        let strength = if y.rem_euclid(128) == 0 { 2.1 } else { 0.78 };
        g += strength;
        b += strength * 0.92;
        r += strength * 0.14;
    }

    // Vignette.
    let vx = fx / wf - 0.5;
    let vy = fy / hf - 0.5;
    let vignette = (1.0 - (vx * vx * 1.28 + vy * vy * 1.32) * 0.58).clamp(0.54, 1.0);
    r *= vignette;
    g *= vignette;
    b *= vignette;

    // Dither to avoid banding on dark gradients.
    let dither = (hash2(x, y) - 0.5) * 2.2;
    r += dither;
    g += dither;
    b += dither;

    [
        r.round().clamp(0.0, 255.0) as u8,
        g.round().clamp(0.0, 255.0) as u8,
        b.round().clamp(0.0, 255.0) as u8,
    ]
}

fn build_background(width: u32, height: u32) -> Vec<u8> {
    let width = width.max(1) as i32;
    let height = height.max(1) as i32;
    let mut pixels = vec![0u8; (width * height * 4) as usize];
    for y in 0..height {
        for x in 0..width {
            let color = background_pixel_at(x, y, width, height);
            let index = ((y * width + x) * 4) as usize;
            pixels[index] = color[0];
            pixels[index + 1] = color[1];
            pixels[index + 2] = color[2];
            pixels[index + 3] = 255;
        }
    }
    pixels
}

fn hash2(x: i32, y: i32) -> f32 {
    let mut h = (x as u32)
        .wrapping_mul(374_761_393)
        .wrapping_add((y as u32).wrapping_mul(668_265_263));
    h = (h ^ (h >> 13)).wrapping_mul(1_274_126_177);
    h ^= h >> 16;
    (h & 0x00FF_FFFF) as f32 / 16_777_215.0
}

fn value_noise(x: f32, y: f32) -> f32 {
    let x0 = x.floor();
    let y0 = y.floor();
    let fx = x - x0;
    let fy = y - y0;
    let sx = fx * fx * (3.0 - 2.0 * fx);
    let sy = fy * fy * (3.0 - 2.0 * fy);
    let ix = x0 as i32;
    let iy = y0 as i32;
    let a = hash2(ix, iy);
    let b = hash2(ix + 1, iy);
    let c = hash2(ix, iy + 1);
    let d = hash2(ix + 1, iy + 1);
    let top = a + (b - a) * sx;
    let bottom = c + (d - c) * sx;
    top + (bottom - top) * sy
}
