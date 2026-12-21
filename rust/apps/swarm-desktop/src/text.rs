//! GDI-backed text measurement and rasterization for the SWARM desktop.
//! Fonts are embedded and registered privately with AddFontMemResourceEx.

use std::collections::HashMap;
use std::ffi::c_void;

use crate::sys::*;
use crate::theme::Rgb;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Font {
    Display,
    DisplayMedium,
    DisplaySemi,
    DisplayBold,
    Mono,
    MonoMedium,
    MonoBold,
}

impl Font {
    fn face(self) -> &'static str {
        match self {
            Font::Display => "Chakra Petch",
            Font::DisplayMedium => "Chakra Petch Medium",
            Font::DisplaySemi => "Chakra Petch SemiBold",
            Font::DisplayBold => "Chakra Petch",
            Font::Mono => "JetBrains Mono",
            Font::MonoMedium => "JetBrains Mono Medium",
            Font::MonoBold => "JetBrains Mono",
        }
    }

    fn weight(self) -> i32 {
        match self {
            Font::Display => FW_NORMAL,
            Font::DisplayMedium => FW_NORMAL,
            Font::DisplaySemi => FW_NORMAL,
            Font::DisplayBold => FW_BOLD,
            Font::Mono => FW_NORMAL,
            Font::MonoMedium => FW_NORMAL,
            Font::MonoBold => FW_BOLD,
        }
    }

    fn bytes(self) -> &'static [u8] {
        match self {
            Font::Display => include_bytes!("../assets/fonts/ChakraPetch-Regular.ttf"),
            Font::DisplayMedium => include_bytes!("../assets/fonts/ChakraPetch-Medium.ttf"),
            Font::DisplaySemi => include_bytes!("../assets/fonts/ChakraPetch-SemiBold.ttf"),
            Font::DisplayBold => include_bytes!("../assets/fonts/ChakraPetch-Bold.ttf"),
            Font::Mono => include_bytes!("../assets/fonts/JetBrainsMono-Regular.ttf"),
            Font::MonoMedium => include_bytes!("../assets/fonts/JetBrainsMono-Medium.ttf"),
            Font::MonoBold => include_bytes!("../assets/fonts/JetBrainsMono-Bold.ttf"),
        }
    }

    pub fn all() -> [Font; 7] {
        [
            Font::Display,
            Font::DisplayMedium,
            Font::DisplaySemi,
            Font::DisplayBold,
            Font::Mono,
            Font::MonoMedium,
            Font::MonoBold,
        ]
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TextAlign {
    Left,
    Center,
    Right,
}

#[derive(Clone, Debug)]
pub struct TextCmd {
    pub x: f32,
    pub y: f32,
    pub text: String,
    pub font: Font,
    pub size: f32,
    pub color: Rgb,
    pub tracking: f32,
    pub align: TextAlign,
}

pub struct TextSystem {
    dc: HDC,
    fonts: HashMap<(Font, i32), HFONT>,
    pub registered: Vec<(String, bool)>,
}

impl TextSystem {
    pub fn new() -> Self {
        let mut system = Self {
            dc: std::ptr::null_mut(),
            fonts: HashMap::new(),
            registered: Vec::new(),
        };
        system.dc = unsafe { CreateCompatibleDC(std::ptr::null_mut()) };
        for font in Font::all() {
            let bytes = font.bytes();
            let mut count: u32 = 0;
            let handle = unsafe {
                AddFontMemResourceEx(
                    bytes.as_ptr() as *const c_void,
                    bytes.len() as u32,
                    std::ptr::null_mut(),
                    &mut count,
                )
            };
            let ok = !handle.is_null();
            system.registered.push((format!("{:?}", font), ok));
        }
        system
    }

    pub fn face_check(&mut self) -> Vec<(String, String)> {
        let mut out = Vec::new();
        for font in Font::all() {
            let hfont = self.handle(font, 14);
            unsafe {
                let old = SelectObject(self.dc, hfont);
                let mut buffer = [0u16; 64];
                let count = GetTextFaceW(self.dc, buffer.len() as i32, buffer.as_mut_ptr());
                SelectObject(self.dc, old);
                let end = buffer
                    .iter()
                    .position(|&unit| unit == 0)
                    .unwrap_or(count.max(0) as usize);
                let name = String::from_utf16_lossy(&buffer[..end]);
                out.push((format!("{font:?}"), name));
            }
        }
        out
    }

    fn handle(&mut self, font: Font, size_px: i32) -> HFONT {
        let size_px = size_px.clamp(6, 128);
        if let Some(handle) = self.fonts.get(&(font, size_px)) {
            return *handle;
        }
        let face = wide_null(font.face());
        let handle = unsafe {
            CreateFontW(
                -size_px,
                0,
                0,
                0,
                font.weight(),
                0,
                0,
                0,
                DEFAULT_CHARSET,
                0,
                0,
                ANTIALIASED_QUALITY,
                0,
                face.as_ptr(),
            )
        };
        self.fonts.insert((font, size_px), handle);
        handle
    }

    fn px(size: f32) -> i32 {
        size.round().clamp(6.0, 128.0) as i32
    }

    fn utf16(text: &str) -> Vec<u16> {
        text.encode_utf16().collect()
    }

    pub fn line_height(&mut self, font: Font, size: f32) -> f32 {
        let hfont = self.handle(font, Self::px(size));
        unsafe {
            let old = SelectObject(self.dc, hfont);
            let mut metrics = TEXTMETRICW::default();
            GetTextMetricsW(self.dc, &mut metrics);
            SelectObject(self.dc, old);
            metrics.tmHeight.max(1) as f32
        }
    }

    pub fn measure(&mut self, text: &str, font: Font, size: f32, tracking: f32) -> (f32, f32) {
        let size_px = Self::px(size);
        let hfont = self.handle(font, size_px);
        let extra = Self::tracking_px(tracking);
        unsafe {
            let old = SelectObject(self.dc, hfont);
            SetTextCharacterExtra(self.dc, extra);
            let mut metrics = TEXTMETRICW::default();
            GetTextMetricsW(self.dc, &mut metrics);
            let utf = Self::utf16(text);
            let mut extent = SIZE::default();
            GetTextExtentPoint32W(
                self.dc,
                utf.as_ptr(),
                utf.len() as i32,
                &mut extent,
            );
            SetTextCharacterExtra(self.dc, 0);
            SelectObject(self.dc, old);
            (extent.cx as f32, metrics.tmHeight.max(1) as f32)
        }
    }

    fn tracking_px(tracking: f32) -> i32 {
        (tracking.round() as i32).clamp(-4, 8)
    }

    pub fn wrap(
        &mut self,
        text: &str,
        font: Font,
        size: f32,
        tracking: f32,
        max_width: f32,
    ) -> Vec<String> {
        let max_width = max_width.max(12.0);
        let mut lines: Vec<String> = Vec::new();
        let space_w = self.measure(" ", font, size, tracking).0.max(2.0);
        for paragraph in text.split('\n') {
            if paragraph.is_empty() {
                lines.push(String::new());
                continue;
            }
            let mut line = String::new();
            let mut width = 0.0f32;
            for word in paragraph.split(' ') {
                if word.is_empty() {
                    continue;
                }
                let word_w = self.measure(word, font, size, tracking).0;
                if !line.is_empty() {
                    if width + space_w + word_w <= max_width {
                        line.push(' ');
                        line.push_str(word);
                        width += space_w + word_w;
                        continue;
                    }
                    lines.push(std::mem::take(&mut line));
                    width = 0.0;
                }
                if word_w <= max_width {
                    line.push_str(word);
                    width = word_w;
                } else {
                    for ch in word.chars() {
                        let mut buf = [0u8; 4];
                        let piece = ch.encode_utf8(&mut buf);
                        let char_w = self.measure(piece, font, size, tracking).0;
                        if !line.is_empty() && width + char_w > max_width {
                            lines.push(std::mem::take(&mut line));
                            width = 0.0;
                        }
                        line.push(ch);
                        width += char_w;
                    }
                }
            }
            if !line.is_empty() {
                lines.push(line);
            }
        }
        if lines.is_empty() {
            lines.push(String::new());
        }
        lines
    }

    /// Draw queued text commands onto an already-composited DIB memory DC.
    pub fn draw_commands(&mut self, hdc: HDC, commands: &[TextCmd]) {
        if commands.is_empty() {
            return;
        }
        unsafe {
            SetBkMode(hdc, TRANSPARENT);
        }
        let mut current_font: Option<(Font, i32)> = None;
        let mut current_extra: Option<i32> = None;
        for command in commands {
            if command.text.is_empty() {
                continue;
            }
            let size_px = Self::px(command.size);
            if current_font != Some((command.font, size_px)) {
                let hfont = self.handle(command.font, size_px);
                unsafe {
                    SelectObject(hdc, hfont);
                }
                current_font = Some((command.font, size_px));
            }
            let extra = Self::tracking_px(command.tracking);
            if current_extra != Some(extra) {
                unsafe {
                    SetTextCharacterExtra(hdc, extra);
                }
                current_extra = Some(extra);
            }
            unsafe {
                SetTextColor(hdc, rgb(command.color.0, command.color.1, command.color.2));
            }
            let utf = Self::utf16(&command.text);
            let start_x = match command.align {
                TextAlign::Left => command.x,
                TextAlign::Center | TextAlign::Right => {
                    let mut extent = SIZE::default();
                    unsafe {
                        GetTextExtentPoint32W(
                            hdc,
                            utf.as_ptr(),
                            utf.len() as i32,
                            &mut extent,
                        );
                    }
                    let width = extent.cx as f32;
                    if command.align == TextAlign::Center {
                        command.x - width * 0.5
                    } else {
                        command.x - width
                    }
                }
            };
            unsafe {
                TextOutW(
                    hdc,
                    start_x.round() as i32,
                    command.y.round() as i32,
                    utf.as_ptr(),
                    utf.len() as i32,
                );
            }
        }
        if current_extra.unwrap_or(0) != 0 {
            unsafe {
                SetTextCharacterExtra(hdc, 0);
            }
        }
    }
}

impl Drop for TextSystem {
    fn drop(&mut self) {
        for (_, handle) in self.fonts.drain() {
            if !handle.is_null() {
                unsafe {
                    DeleteObject(handle);
                }
            }
        }
        if !self.dc.is_null() {
            unsafe {
                DeleteDC(self.dc);
            }
        }
    }
}
