pub(crate) mod boot;
pub(crate) mod cps;
pub mod font;
mod backdrop;
mod icons;
mod launcher;
mod list;
mod modes;
mod standby;

pub(crate) use list::{draw_list, Cache, ListSource};

use crate::app;
use crate::device::display::Display;
use cortex_m::peripheral::SYST;
use embedded_graphics::pixelcolor::Rgb565;
use embedded_graphics::prelude::*;
use embedded_graphics::primitives::Rectangle;

pub(crate) const SCREEN_W: i32 = crate::drivers::st7735::WIDTH as i32;
pub(crate) const SCREEN_H: i32 = crate::drivers::st7735::HEIGHT as i32;

pub(crate) fn clear_strip<D>(lcd: &mut D, y: i32, h: i32)
where
    D: DrawTarget<Color = Rgb565>,
{
    lcd.fill_solid(&Rectangle::new(Point::new(0, y), Size::new(SCREEN_W as u32, h as u32)), Rgb565::BLACK).ok();
}

/// Text for the screen, or nothing if it isn't ASCII, which is all the fonts draw.
/// Saves the 600 bytes of flash a full UTF-8 check costs.
/// Character `i` of an ASCII table as a one-letter str ("?" past its end),
/// without str slicing (its panic path costs flash).
pub fn char_at(table: &'static [u8], i: usize) -> &'static str {
    ascii_str(table.get(i..i + 1).unwrap_or(b"?"))
}

pub fn ascii_str(bytes: &[u8]) -> &str {
    if bytes.is_ascii() {
        // SAFETY: ASCII is always valid UTF-8.
        unsafe { core::str::from_utf8_unchecked(bytes) }
    } else {
        ""
    }
}

#[derive(Clone, Copy, PartialEq)]
pub struct TextBuf<const N: usize> {
    buf: [u8; N],
    len: usize,
}

impl<const N: usize> TextBuf<N> {
    pub fn new() -> Self {
        TextBuf {
            buf: [0; N],
            len: 0,
        }
    }

    pub fn as_str(&self) -> &str {
        ascii_str(&self.buf[..self.len])
    }
}

/// Text sink for the screens: strings and plain numbers only. It stands in
/// for `core::fmt::Write` so the firmware carries no `core::fmt` machinery
/// (about 2 KB of flash). Same method names, so `.write_str(..).ok()` reads
/// as before.
pub trait Out {
    fn write_str(&mut self, s: &str) -> Result<(), ()>;

    fn write_char(&mut self, c: char) -> Result<(), ()> {
        self.write_str(ascii_str(&[c as u8]))
    }

    /// `v` in `radix`, at least `width` digits, left-padded with `pad`
    /// (b'0' or b' ').
    fn num(&mut self, v: u32, width: usize, pad: u8, radix: u32) -> Result<(), ()> {
        let mut b = [pad; 11];
        let start = digits(&mut b, v, width, radix);
        self.write_str(ascii_str(&b[start..]))
    }

    /// Decimal, no padding.
    fn u(&mut self, v: u32) -> Result<(), ()> {
        self.num(v, 0, b'0', 10)
    }

    /// Decimal, zero-padded to `width` digits.
    fn z(&mut self, v: u32, width: usize) -> Result<(), ()> {
        self.num(v, width, b'0', 10)
    }
}

/// `v` in `radix` into the end of `b`; returns where the digits (and any
/// padding up to `width`) start. One copy for every kind of text sink.
#[inline(never)]
fn digits(b: &mut [u8; 11], mut v: u32, width: usize, radix: u32) -> usize {
    let mut i = b.len();
    loop {
        i -= 1;
        b[i] = b"0123456789ABCDEF"[(v % radix) as usize];
        v /= radix;
        if v == 0 {
            break;
        }
    }
    i.min(b.len() - width.min(b.len()))
}

/// A tone as text: "OFF", "88.5" or "D023N". One copy for the main screen's
/// chip and the apps' `subaudio_format`.
#[inline(never)]
pub fn tone_value(t: &mut TextBuf<16>, tone: crate::device::radio::SubAudio) {
    use crate::device::radio::SubAudio;
    match tone {
        SubAudio::None => {
            t.write_str("OFF").ok();
        }
        SubAudio::Ctcss(v) => {
            let _ = (t.u(v as u32 / 10), t.write_str("."), t.u(v as u32 % 10));
        }
        SubAudio::Dcs { code, inverted } => {
            let _ = (t.write_str("D"), t.num(code as u32, 3, b'0', 8), t.write_str(if inverted { "I" } else { "N" }));
        }
    }
}

/// Appends what fits; shared by every `TextBuf` size.
#[inline(never)]
fn push(buf: &mut [u8], len: &mut usize, s: &str) {
    let bytes = s.as_bytes();
    let n = bytes.len().min(buf.len() - *len);
    buf[*len..*len + n].copy_from_slice(&bytes[..n]);
    *len += n;
}

impl<const N: usize> Out for TextBuf<N> {
    fn write_str(&mut self, s: &str) -> Result<(), ()> {
        push(&mut self.buf, &mut self.len, s);
        Ok(())
    }
}

pub struct UiState {
    last_mode: Option<app::Mode>,
    standby: standby::Cache,
    list: list::Cache,
    range: modes::RangeCache,
    night: u8,
}

impl UiState {
    pub fn new() -> Self {
        UiState {
            last_mode: None,
            standby: standby::Cache::new(),
            list: list::Cache::new(),
            range: modes::RangeCache::new(),
            night: 0,
        }
    }
}

#[allow(dead_code)]
fn draw_stack_probe<D>(lcd: &mut D)
where
    D: DrawTarget<Color = Rgb565>,
{
    use crate::ui::font::FONT_6X10;

    let (used, free) = crate::hal::stackprobe::high_water();
    let mut t: TextBuf<16> = TextBuf::new();
    let _ = (t.write_str("U"), t.u(used), t.write_str(" F"), t.u(free));

    let y = SCREEN_H - 10;
    clear_strip(lcd, y, 10);
    crate::ui::font::text(lcd, t.as_str(), &FONT_6X10, 1, y + 8, Rgb565::new(31, 63, 0));
}

#[inline(never)]
pub fn draw(
    display: &mut Display<'_>,
    app: &mut app::App<'_>,
    state: &mut UiState,
    syst: &mut SYST,
) {
    let lcd = display.as_draw_target();
    let mode = app.mode();
    // A theme switch repaints everything, like a screen change.
    let night = crate::drivers::st7735::night();
    if state.last_mode != Some(mode) || state.night != night {
        state.night = night;
        state.standby = standby::Cache::new();
        state.list = list::Cache::new();
        state.range = modes::RangeCache::new();
    }
    state.last_mode = Some(mode);
    match mode {
        app::Mode::AppMenu => {
            launcher::draw_app_menu(lcd, app, &mut state.list)
        }
        app::Mode::ModeMenu => {
            modes::draw_menu(lcd, app, &mut state.list)
        }
        app::Mode::History => modes::draw_history(lcd, app, &mut state.list),
        app::Mode::RangeInput => {
            modes::draw_range(lcd, app, &mut state.range)
        }
        app::Mode::External(_) => app::overlay::draw(lcd, app, syst),
        _ => standby::draw_standby(lcd, app, &mut state.standby),
    };
}
