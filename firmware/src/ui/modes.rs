use super::backdrop::draw_backdrop;
use super::list::{draw_list, draw_title, fill, hint, Cache, ListSource};
use super::{TextBuf, SCREEN_W};
use crate::app::{self, band_count, band_label, label_str, menu_row, BAND_NAME, PRESETS};
use crate::ui::Out as _;
use super::font::{text, FONT_6X10, FONT_FREQ};
use embedded_graphics::pixelcolor::Rgb565;
use embedded_graphics::prelude::*;

const FG: Rgb565 = Rgb565::WHITE;
const DIM: Rgb565 = Rgb565::new(13, 26, 13);
const CYAN: Rgb565 = Rgb565::new(0, 52, 28); // main-screen cyan
const ACCENT: Rgb565 = Rgb565::new(4, 36, 31);
const HAIR: Rgb565 = Rgb565::new(6, 12, 6);
const CARD_BG: Rgb565 = Rgb565::new(0, 2, 4);
const ALERT: Rgb565 = Rgb565::new(31, 8, 4);

/// Rows: ALL, each band made on the PC, CUSTOM (the range), then the quick
/// ranges, each with its span on the right.
struct ModeSource<'a, 'b> {
    current: usize,
    count: u8,
    app: &'a mut app::App<'b>,
}

/// `144.000-146.000`
fn span(w: &mut dyn crate::ui::Out, lo: u32, hi: u32) {
    mhz(w, lo);
    let _ = w.write_str("-");
    mhz(w, hi);
}

/// `144.000`
fn mhz(w: &mut dyn crate::ui::Out, hz: u32) {
    let _ = (w.u(hz / 1_000_000), w.write_str("."), w.z(hz / 1000 % 1000, 3));
}

impl<'a, 'b> ListSource for ModeSource<'a, 'b> {
    fn row_count(&mut self) -> usize {
        self.count as usize + 2 + PRESETS.len()
    }

    fn label(&mut self, index: usize, w: &mut dyn crate::ui::Out) {
        let c = self.count as usize;
        if index == 0 {
            let _ = w.write_str("All");
        } else if index <= c {
            if let Some(l) = band_label(self.app.storage_mut(), index as u8) {
                let _ = w.write_str(label_str(&l[..BAND_NAME]));
            }
        } else {
            let _ = w.write_str(if index == c + 1 { "Custom" } else { PRESETS[index - c - 2].0 });
        }
    }

    fn value(&mut self, index: usize, w: &mut dyn crate::ui::Out) -> bool {
        let c = self.count as usize;
        if index == c + 1 {
            let (lo, hi) = self.app.range_hz();
            span(w, lo, hi);
        } else if index > c + 1 {
            let p = PRESETS[index - c - 2];
            span(w, p.1 * 1000, p.2 * 1000);
        } else {
            return false;
        }
        true
    }

    fn active(&mut self, index: usize) -> bool {
        index == self.current
    }

    fn help(&mut self, index: usize) -> &'static str {
        let c = self.count as usize;
        if index == 0 {
            "Scan all channels"
        } else if index <= c {
            "This band's channels"
        } else if index == c + 1 {
            "A range you type in"
        } else {
            "Fills the custom range"
        }
    }
}

pub fn draw_menu<D>(lcd: &mut D, app: &mut app::App, cache: &mut Cache)
where
    D: DrawTarget<Color = Rgb565>,
{
    let index = app.mode_menu_index();
    let count = band_count(app.storage_mut());
    let mut source = ModeSource {
        current: menu_row(count, app.chan_mode_index() as u8),
        count,
        app,
    };
    cache.numbered = true;
    draw_list(lcd, "Mode", &mut source, index, false, cache);
}

/// `#` 6: the frequencies heard on the VFO, newest first.
struct HistorySource<'a, 'b> {
    app: &'a app::App<'b>,
}

impl ListSource for HistorySource<'_, '_> {
    fn row_count(&mut self) -> usize {
        self.app.history_len().max(1)
    }

    fn help(&mut self, _index: usize) -> &'static str {
        // Empty (nothing heard): the key hints stay.
        if self.app.history_len() == 0 { "" } else { "MENU tunes the VFO" }
    }

    fn label(&mut self, index: usize, w: &mut dyn crate::ui::Out) {
        if self.app.history_len() == 0 {
            let _ = w.write_str("Nothing heard yet");
            return;
        }
        let hz = self.app.history_freq(index);
        let _ = (w.u(hz / 1_000_000), w.write_str("."), w.z(hz / 10 % 100_000, 5));
    }
}

pub fn draw_history<D>(lcd: &mut D, app: &mut app::App, cache: &mut Cache)
where
    D: DrawTarget<Color = Rgb565>,
{
    let sel = app.history_sel();
    let mut source = HistorySource { app };
    cache.numbered = false;
    draw_list(lcd, "History", &mut source, sel, false, cache);
}

#[derive(Clone, Copy, PartialEq)]
struct RangeSnapshot {
    stage: u8,
    err: bool,
    lo: u32,
    hi: u32,
    step: u32,
    typed: TextBuf<8>,
    typed_len: usize,
}

pub struct RangeCache {
    snap: Option<RangeSnapshot>,
}

impl RangeCache {
    pub fn new() -> Self {
        RangeCache { snap: None }
    }
}

fn small<D>(lcd: &mut D, s: &str, x: i32, y: i32, color: Rgb565)
where
    D: DrawTarget<Color = Rgb565>,
{
    text(lcd, s, &FONT_6X10, x, y, color);
}

const CARD_H: i32 = 31;

/// A rounded card like the main screen's, blue while it is being edited.
fn card<D>(lcd: &mut D, label: &str, top: i32, active: bool)
where
    D: DrawTarget<Color = Rgb565>,
{
    let c = if active { ACCENT } else { HAIR };
    let bot = top + CARD_H - 1;
    fill(lcd, 0, top, SCREEN_W, CARD_H, if active { CARD_BG } else { Rgb565::BLACK });
    fill(lcd, 1, top, SCREEN_W - 2, 1, c);
    fill(lcd, 1, bot, SCREEN_W - 2, 1, c);
    fill(lcd, 0, top + 1, 1, CARD_H - 2, c);
    fill(lcd, SCREEN_W - 1, top + 1, 1, CARD_H - 2, c);
    // a filled tag with the field's name, like RX on the main screen
    fill(lcd, 4, top + 4, label.len() as i32 * 6 + 3, 10, c);
    small(lcd, label, 6, top + 12, if active { FG } else { DIM });
}

pub fn draw_range<D>(lcd: &mut D, app: &mut app::App, cache: &mut RangeCache)
where
    D: DrawTarget<Color = Rgb565>,
{
    let mut typed: TextBuf<8> = TextBuf::new();
    if app.range_input_len() > 0 {
        app.range_input_write(&mut typed);
    }
    let (lo, hi) = app.range_hz();
    let snap = RangeSnapshot {
        stage: app.range_stage(),
        err: app.range_err(),
        lo,
        hi,
        step: app.range_step_deci_hz(),
        typed,
        typed_len: app.range_input_len(),
    };
    if cache.snap == Some(snap) {
        return;
    }
    let first = cache.snap.is_none();
    cache.snap = Some(snap);

    if first {
        draw_title(lcd, "Custom range");
        hint(lcd, "MENU      ^v      EXIT", "     Next    Step     Back");
    }
    draw_backdrop(lcd, 14, 103);

    for (stage, label, hz, top) in [(0u8, "Start", lo, 17), (1u8, "Stop", hi, 51)] {
        let active = snap.stage == stage;
        card(lcd, label, top, active);
        let mut v: TextBuf<8> = TextBuf::new();
        let typing = active && snap.typed_len > 0;
        if typing {
            let _ = v.write_str(typed.as_str());
        } else {
            mhz(&mut v, hz);
        }
        let t = v.as_str();
        let c = if typing { CYAN } else if active { FG } else { DIM };
        text(lcd, t, &FONT_FREQ, SCREEN_W - 6 - t.len() as i32 * 9, top + 25, c);
    }

    // What the scan will cover: the span, the step and how many steps.
    let mut l: TextBuf<20> = TextBuf::new();
    let st = snap.step;
    if snap.err || hi <= lo {
        small(lcd, "Start must be below stop", 4, 96, ALERT);
    } else {
        let _ = l.write_str("Span ");
        mhz(&mut l, hi - lo);
        let _ = l.write_str(" MHz");
        small(lcd, l.as_str(), 4, 96, FG);
    }
    let mut r: TextBuf<20> = TextBuf::new();
    let _ = (r.write_str("Step "), r.u(st / 100), r.write_str("."), r.z(st % 100, 2), r.write_str("k "));
    if hi > lo {
        let _ = (r.u((hi - lo) / 10 / st + 1), r.write_str(" ch"));
    }
    small(lcd, r.as_str(), 4, 108, DIM);
}
