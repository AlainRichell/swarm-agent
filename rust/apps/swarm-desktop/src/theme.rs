//! SWARM desktop theme: abyssal aquamarine surfaces, mineral accent lines and
//! typography tokens. All UI code goes through these constants.

use tiny_skia::Color;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rgb(pub u8, pub u8, pub u8);

impl Rgb {
    pub const fn new(r: u8, g: u8, b: u8) -> Self {
        Self(r, g, b)
    }

    /// Color with alpha, 0..=1.
    pub fn a(self, alpha: f32) -> Color {
        let a = (alpha.clamp(0.0, 1.0) * 255.0).round() as u8;
        Color::from_rgba8(self.0, self.1, self.2, a)
    }

    pub fn mix(self, other: Rgb, t: f32) -> Rgb {
        let t = t.clamp(0.0, 1.0);
        let lerp = |a: u8, b: u8| -> u8 {
            (a as f32 + (b as f32 - a as f32) * t).round().clamp(0.0, 255.0) as u8
        };
        Rgb(lerp(self.0, other.0), lerp(self.1, other.1), lerp(self.2, other.2))
    }

    pub fn scale(self, f: f32) -> Rgb {
        Rgb(
            (self.0 as f32 * f).clamp(0.0, 255.0) as u8,
            (self.1 as f32 * f).clamp(0.0, 255.0) as u8,
            (self.2 as f32 * f).clamp(0.0, 255.0) as u8,
        )
    }
}

// Abyssal surfaces
pub const BG_DEEP: Rgb = Rgb(4, 15, 14);
pub const BG_PANEL: Rgb = Rgb(7, 23, 21);
pub const BG_PANEL_2: Rgb = Rgb(9, 29, 26);
pub const BG_ELEV: Rgb = Rgb(11, 37, 33);
pub const BG_INK: Rgb = Rgb(3, 11, 10);

// Mineral lines
pub const LINE: Rgb = Rgb(21, 59, 54);
pub const LINE_BRIGHT: Rgb = Rgb(36, 96, 87);
pub const LINE_FAINT: Rgb = Rgb(14, 42, 38);

// Aquamarine accents
pub const AQUA: Rgb = Rgb(94, 242, 220);
pub const AQUA_BRIGHT: Rgb = Rgb(184, 255, 242);
pub const AQUA_MID: Rgb = Rgb(44, 190, 172);
pub const AQUA_DIM: Rgb = Rgb(30, 136, 124);
pub const AQUA_DEEP: Rgb = Rgb(11, 68, 63);
pub const AQUA_GLOW: Rgb = Rgb(36, 255, 222);

// Text
pub const TEXT: Rgb = Rgb(228, 250, 244);
pub const TEXT_DIM: Rgb = Rgb(149, 189, 180);
pub const TEXT_FAINT: Rgb = Rgb(104, 146, 137);
pub const TEXT_ON_AQUA: Rgb = Rgb(4, 28, 25);

// Semantic
pub const AMBER: Rgb = Rgb(255, 199, 102);
pub const AMBER_DIM: Rgb = Rgb(169, 122, 48);
pub const CORAL: Rgb = Rgb(255, 108, 122);
pub const CORAL_DIM: Rgb = Rgb(150, 56, 68);
pub const MINT: Rgb = Rgb(126, 255, 189);

// Layout (logical pixels at 100% DPI)
pub const TOPBAR_H: f32 = 42.0;
pub const SIDEBAR_W: f32 = 226.0;
pub const FOOTER_H: f32 = 24.0;
pub const CONTENT_PAD_X: f32 = 24.0;
pub const CONTENT_PAD_TOP: f32 = 18.0;
pub const RADIUS: f32 = 10.0;
pub const RADIUS_SM: f32 = 6.0;

// Desktop typography sizes
pub const FS_MICRO: f32 = 9.5;
pub const FS_TINY: f32 = 10.5;
pub const FS_SMALL: f32 = 12.0;
pub const FS_BODY: f32 = 13.0;
pub const FS_MED: f32 = 15.0;
pub const FS_LARGE: f32 = 19.0;
pub const FS_TITLE: f32 = 26.0;
pub const FS_HERO: f32 = 34.0;

pub fn alpha(color: Rgb, a: f32) -> Color {
    color.a(a)
}
