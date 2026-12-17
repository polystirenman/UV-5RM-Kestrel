//! The three ASCII bitmap fonts and a small text drawer, in place of
//! embedded-graphics' text pipeline (about 2 KB of flash).
//!
//! The bitmaps are embedded-graphics' ASCII fonts (X11 misc-fixed, public
//! domain; files from embedded-graphics 0.8, MIT / Apache-2.0): one bit per
//! pixel, MSB first, glyphs side by side in rows, ' '..DEL in order.
//! Metrics match embedded-graphics' FONT_5X8 / FONT_6X10 / FONT_9X18, so
//! text lands on the same pixels as before.

use embedded_graphics::{pixelcolor::Rgb565, prelude::*, primitives::Rectangle};

pub struct MonoFont {
    pub character_size: Size,
    /// Rows from the top of a glyph to its baseline.
    pub baseline: u32,
    data: &'static [u8],
    /// Width of the bitmap in pixels.
    row_px: u32,
    /// The first character in the bitmap; outside it nothing is drawn.
    first: u8,
}

pub const FONT_5X8: MonoFont = MonoFont {
    character_size: Size::new(5, 8),
    baseline: 6,
    data: include_bytes!("fonts/font_5x8.raw"),
    row_px: 80,
    first: b' ',
};

pub const FONT_6X10: MonoFont = MonoFont {
    character_size: Size::new(6, 10),
    baseline: 7,
    data: include_bytes!("fonts/font_6x10.raw"),
    row_px: 96,
    first: b' ',
};

pub const FONT_9X18: MonoFont = MonoFont {
    character_size: Size::new(9, 18),
    baseline: 13,
    data: include_bytes!("fonts/font_9x18.raw"),
    row_px: 144,
    first: b' ',
};

/// Frequency digits: taller and bolder than FONT_9X18's at
/// the same 9 px pitch. The '-' .. '9' glyphs of X11's 10x20 (public domain,
/// via embedded-graphics 0.8) less their blank left column and the empty
/// rows: 13 px tall digits, baseline where FONT_9X18's digits sit.
pub const FONT_FREQ: MonoFont = MonoFont {
    character_size: Size::new(9, 15),
    baseline: 13,
    data: include_bytes!("fonts/font_freq.raw"),
    row_px: 16,
    first: b'-',
};

impl MonoFont {
    /// Whether pixel (`px`, `py`) of glyph `c` is set.
    #[inline(always)]
    fn bit(&self, c: u8, px: u32, py: u32) -> bool {
        let (w, h) = (self.character_size.width, self.character_size.height);
        let i = if (0x20..0x7F).contains(&c) { c } else { b'?' }.wrapping_sub(self.first) as u32;
        let per_row = self.row_px / w;
        let x = (i % per_row) * w + px;
        let y = (i / per_row) * h + py;
        let byte = y * (self.row_px / 8) + x / 8;
        self.data.get(byte as usize).map_or(false, |b| b & (0x80 >> (x % 8)) != 0)
    }
}

/// Draws `s` with its baseline at `y`; only the glyphs' pixels (no
/// background). Returns the x after the text.
#[inline(never)]
pub fn text<D>(lcd: &mut D, s: &str, font: &MonoFont, x: i32, y: i32, color: Rgb565) -> i32
where
    D: DrawTarget<Color = Rgb565>,
{
    draw(lcd, s.as_bytes(), font, x, y - font.baseline as i32, color, None)
}

/// Draws `s` with its top at `y`, each glyph cell filled: `fg` on `bg`.
#[inline(never)]
pub fn draw<D>(
    lcd: &mut D,
    s: &[u8],
    font: &MonoFont,
    mut x: i32,
    y: i32,
    fg: Rgb565,
    bg: Option<Rgb565>,
) -> i32
where
    D: DrawTarget<Color = Rgb565>,
{
    let (w, h) = (font.character_size.width, font.character_size.height);
    let size = lcd.bounding_box().size;
    for &c in s {
        // A cell all on screen goes in one burst; one at an edge goes pixel
        // by pixel, which the driver clips.
        let inside = x >= 0 && y >= 0 && x + w as i32 <= size.width as i32 && y + h as i32 <= size.height as i32;
        match bg {
            Some(bg) if inside => {
                let area = Rectangle::new(Point::new(x, y), font.character_size);
                let px = (0..w * h).map(|i| if font.bit(c, i % w, i / w) { fg } else { bg });
                lcd.fill_contiguous(&area, px).ok();
            }
            _ => {
                let px = (0..w * h).filter_map(|i| {
                    let (px, py) = (i % w, i / w);
                    let on = font.bit(c, px, py);
                    let color = if on { Some(fg) } else { bg };
                    color.map(|k| Pixel(Point::new(x + px as i32, y + py as i32), k))
                });
                lcd.draw_iter(px).ok();
            }
        }
        x += w as i32;
    }
    x
}
