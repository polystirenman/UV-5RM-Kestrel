use super::{icons, TextBuf, SCREEN_H, SCREEN_W};
use crate::app::{self, ChannelDisplayMode};
use crate::device::radio::{Modulation, Power, SubAudio};
use crate::ui::Out as _;
use crate::ui::font::{MonoFont, FONT_5X8, FONT_6X10, FONT_9X18, FONT_FREQ};
use embedded_graphics::pixelcolor::Rgb565;
use embedded_graphics::prelude::*;
use embedded_graphics::primitives::Rectangle;

const BG: Rgb565 = Rgb565::BLACK;
const FG: Rgb565 = Rgb565::WHITE;
const ACCENT: Rgb565 = Rgb565::new(4, 36, 31);
const CYAN: Rgb565 = Rgb565::new(0, 52, 28);
const BAND_BG: Rgb565 = Rgb565::new(0, 2, 4);
const STATUS_BG: Rgb565 = Rgb565::BLACK;
const AMBER: Rgb565 = Rgb565::new(31, 50, 0);
const ALERT: Rgb565 = Rgb565::new(31, 8, 4);
const GREEN: Rgb565 = Rgb565::new(0, 55, 6);
const DIM: Rgb565 = Rgb565::new(13, 26, 13);
const HAIR: Rgb565 = Rgb565::new(6, 12, 6);
/// Scale labels: between HAIR and DIM, readable but quiet.
const HAIR_TEXT: Rgb565 = Rgb565::new(10, 20, 10);
/// Chip outlines on the active card.
const EDGE: Rgb565 = Rgb565::new(9, 18, 10);
const SLAVE: Rgb565 = Rgb565::new(20, 40, 20);

const MARGIN: i32 = 6;
const RIGHT_MARGIN: i32 = 6;

const STATUS_HEIGHT: i32 = 12;
const BAND_HEIGHT: i32 = 46;
const BAND_TOP0: i32 = STATUS_HEIGHT + 1;
const BAND_TOP1: i32 = BAND_TOP0 + BAND_HEIGHT + 1;
const METER_RULE_Y: i32 = BAND_TOP1 + BAND_HEIGHT;
const METER_TOP: i32 = METER_RULE_Y + 2;
const METER_H: i32 = 14;

const TINY_W: i32 = FONT_5X8.character_size.width as i32;
const SMALL_W: i32 = FONT_6X10.character_size.width as i32;
const BIG_W: i32 = FONT_9X18.character_size.width as i32;

#[derive(Clone, Copy, PartialEq)]
pub(super) struct Snapshot {
    is_transmitting: bool,
    power_save: bool,
    dual_standby: bool,
    vox: bool,
    key_locked: bool,
    master_index: usize,
    dtmf_dial_active: bool,
    dtmf_dial_len: usize,
    channel_input_len: usize,
    freq_input_len: usize,
    tx_prohibited: bool,
    /// The scan filter (ALL / RANGE / band) shown top right.
    chan_mode: u8,
    /// Minutes of the day on the clock, or `u16::MAX` while it isn't set.
    clock: u16,
    /// The screen name in the top bar (`screen_title`).
    title: u8,
    sides: [SideSnapshot; 2],
}

pub(super) struct Cache {
    structural: Option<Snapshot>,
    battery: Option<u8>,
    /// Each card's state word (`state_code`) as last drawn.
    rx_status: [Option<u16>; 2],
    tx_elapsed: Option<u32>,
    meter: Option<MeterState>,
    toast: u16,
    /// The squelch screen's readings as last drawn.
    sq: u64,
    panel: u32,
    /// What the card borders' colours depend on, as last painted.
    border: u8,
}

impl Cache {
    pub fn new() -> Self {
        Cache {
            structural: None,
            battery: None,
            rx_status: [None, None],
            tx_elapsed: None,
            meter: None,
            toast: 0,
            sq: 0,
            panel: 0,
            border: 0xFF,
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
struct MeterState {
    tx: bool,
    level: u8,
    live: bool,
    dbm: Option<i32>,
    s_number: u8,
    over_s9: i32,
    side: Option<u8>,
}

#[derive(Clone, Copy, PartialEq)]
struct SideSnapshot {
    freq_hz: u32,
    is_channel_mode: bool,
    channel_num: u16,
    modulation: Modulation,
    power: Power,
    subaudio_tx: SubAudio,
    subaudio_rx: SubAudio,
    offset_hz: u32,
    freq_dir: u8,
    wide_band: bool,
    reversed: bool,
    rx_only: bool,
    /// The priority channel (a P in the header).
    prio: bool,
}

impl Snapshot {
    fn overlay_active(&self) -> bool {
        self.tx_prohibited
    }

    fn flags(&self) -> (bool, bool, bool, bool, bool, u8, u16, u8) {
        (
            self.is_transmitting,
            self.power_save,
            self.dual_standby,
            self.vox,
            self.key_locked,
            self.chan_mode,
            self.clock,
            self.title,
        )
    }

    fn capture(app: &app::App) -> Self {
        let is_transmitting = app.is_transmitting();
        let master_index = app.master_index();
        let side = |i: usize| -> SideSnapshot {
            let transmitting_here = is_transmitting && i == master_index;
            let freq_hz = if transmitting_here {
                app.side_tx_freq_hz(i)
            } else {
                app.side_freq_hz(i)
            };
            SideSnapshot {
                freq_hz,
                is_channel_mode: app.side_is_channel_mode(i),
                channel_num: app.side_channel_num(i),
                modulation: app.side_modulation(i),
                power: app.side_power(i),
                subaudio_tx: app.side_subaudio_tx(i),
                subaudio_rx: app.side_subaudio_rx(i),
                offset_hz: app.side_offset_hz(i),
                freq_dir: app.side_freq_dir(i),
                wide_band: app.side_wide_band(i),
                reversed: app.side_reversed(i),
                rx_only: app.side_rx_only(i),
                prio: app.side_is_channel_mode(i)
                    && app.priority_channel() == Some(app.side_channel_num(i)),
            }
        };
        Snapshot {
            is_transmitting,
            power_save: app.power_save_active(),
            dual_standby: app.dual_standby_enabled(),
            vox: app.vox_enabled(),
            key_locked: app.is_key_locked(),
            master_index,
            dtmf_dial_active: app.dtmf_dial_active(),
            dtmf_dial_len: app.dtmf_dial_len(),
            channel_input_len: app.channel_input_len(),
            freq_input_len: app.freq_input_len(),
            tx_prohibited: app.tx_prohibited(),
            chan_mode: app.chan_mode_index() as u8,
            clock: clock_minutes(app),
            title: screen_title(app),
            sides: [side(0), side(1)],
        }
    }
}

fn fill<D>(lcd: &mut D, x: i32, y: i32, w: i32, h: i32, color: Rgb565)
where
    D: DrawTarget<Color = Rgb565>,
{
    if w <= 0 || h <= 0 {
        return;
    }
    lcd.fill_solid(&Rectangle::new(Point::new(x, y), Size::new(w as u32, h as u32)), color).ok();
}

fn text<D>(
    lcd: &mut D,
    s: &str,
    font: &MonoFont,
    x: i32,
    baseline: i32,
    color: Rgb565,
) where
    D: DrawTarget<Color = Rgb565>,
{
    super::font::text(lcd, s, font, x, baseline, color);
}

fn text_right<D>(
    lcd: &mut D,
    s: &str,
    font: &MonoFont,
    baseline: i32,
    color: Rgb565,
) where
    D: DrawTarget<Color = Rgb565>,
{
    let w = s.len() as i32 * font.character_size.width as i32;
    text(lcd, s, font, SCREEN_W - RIGHT_MARGIN - w, baseline, color);
}

fn band_top(i: usize) -> i32 {
    if i == 0 {
        BAND_TOP0
    } else {
        BAND_TOP1
    }
}

fn band_bg(app: &app::App, i: usize) -> Rgb565 {
    let master = i == app.master_index();
    if master { BAND_BG } else { BG }
}

fn full_redraw<D>(lcd: &mut D, app: &app::App)
where
    D: DrawTarget<Color = Rgb565>,
{
    fill(lcd, 0, 0, SCREEN_W, SCREEN_H, BG);
    fill(lcd, 0, 0, SCREEN_W, STATUS_HEIGHT, STATUS_BG);
    fill(lcd, 0, STATUS_HEIGHT, SCREEN_W, 1, ACCENT);
    fill(lcd, MARGIN, METER_RULE_Y, SCREEN_W - 2 * MARGIN, 1, HAIR);

    draw_flags(lcd, app);
    for i in 0..2 {
        if panel_side(app) == Some(i) {
            continue;
        }
        draw_header(lcd, app, i, band_top(i));
        draw_freq_row(lcd, app, i, band_top(i));
        draw_chips(lcd, app, i, band_top(i));
    }

    if app.tx_prohibited() {
        draw_overlay(lcd, "TX prohibited", ALERT);
    }
}

pub fn draw_standby<D>(lcd: &mut D, app: &app::App, cache: &mut Cache)
where
    D: DrawTarget<Color = Rgb565>,
{
    let snap = Snapshot::capture(app);

    let overlay_active = snap.overlay_active();
    let prev_overlay_active = cache
        .structural
        .as_ref()
        .map(|p| p.overlay_active())
        .unwrap_or(false);
    let overlay_content_changed = cache.structural.as_ref().is_none_or(|p| {
        p.tx_prohibited != snap.tx_prohibited
    });
    let first_frame = cache.structural.is_none();

    // Dual watch on/off swaps side B for the settings tiles (and they follow
    // the active side): redraw everything then.
    let layout_changed = cache.structural.as_ref().is_some_and(|p| {
        (p.dual_standby, p.master_index) != (snap.dual_standby, snap.master_index)
    });
    let did_full_redraw = layout_changed || if overlay_active {
        first_frame || !prev_overlay_active || overlay_content_changed
    } else {
        first_frame || prev_overlay_active
    };

    if did_full_redraw {
        full_redraw(lcd, app);
    } else if !overlay_active {
        let prev = cache.structural.as_ref().unwrap(); // Some, since !first_frame here

        let tx_state_changed = prev.is_transmitting != snap.is_transmitting;
        let master_changed = prev.master_index != snap.master_index;

        if prev.flags() != snap.flags() {
            draw_flags(lcd, app);
        }
        if snap.is_transmitting {
            draw_tx_timer(lcd, app, &mut cache.tx_elapsed, tx_state_changed);
        } else if tx_state_changed {
            cache.tx_elapsed = None;
        }

        for i in 0..2usize {
            if panel_side(app) == Some(i) {
                continue;
            }
            let top = band_top(i);
            let p = &prev.sides[i];
            let s = &snap.sides[i];
            let is_master = i == snap.master_index;
            let p_tx_here = prev.is_transmitting && i == prev.master_index;
            let s_tx_here = snap.is_transmitting && i == snap.master_index;

            let tx_changed = p_tx_here != s_tx_here;
            let freq_changed = p.freq_hz != s.freq_hz;
            let row1_input_changed =
                is_master && prev.channel_input_len != snap.channel_input_len;
            // DTMF digits show on the active card: card B is hidden behind
            // the settings tiles while dual watch is off.
            let dtmf_changed =
                is_master && prev.dtmf_dial_active != snap.dtmf_dial_active;
            let chan_changed = (p.is_channel_mode, p.channel_num, p.rx_only, p.prio)
                != (s.is_channel_mode, s.channel_num, s.rx_only, s.prio);
            if master_changed || tx_changed || row1_input_changed || chan_changed || freq_changed {
                draw_header(lcd, app, i, top);
            }
            if master_changed
                || dtmf_changed
                || tx_changed
                || (
                    p.modulation,
                    p.power,
                    p.subaudio_tx,
                    p.subaudio_rx,
                    p.offset_hz,
                    p.freq_dir,
                    p.wide_band,
                    p.reversed,
                ) != (
                    s.modulation,
                    s.power,
                    s.subaudio_tx,
                    s.subaudio_rx,
                    s.offset_hz,
                    s.freq_dir,
                    s.wide_band,
                    s.reversed,
                )
            {
                draw_chips(lcd, app, i, top);
            }

            let row2_input_changed = is_master
                && (prev.freq_input_len != snap.freq_input_len
                    || dtmf_changed
                    || (snap.dtmf_dial_active
                        && prev.dtmf_dial_len != snap.dtmf_dial_len));
            if master_changed || row2_input_changed || freq_changed || chan_changed {
                draw_freq_row(lcd, app, i, top);
            }
            if master_changed {
                cache.rx_status[i] = None;
            }
        }
    }
    // else: overlay_active and unchanged from last tick -- already fully
    // painted, nothing structural to touch.

    cache.structural = Some(snap);

    draw_battery(lcd, app, &mut cache.battery, did_full_redraw);
    // Repaint the tiles when a value or the selected tile changes
    // (a channel change moves several at once, with no toast).
    let mut key = app.edit_tile() as u32;
    for k in app::PANEL {
        key = key.rotate_left(5) ^ app.setting_value(k) as u32;
    }
    for i in 0..2usize {
        if panel_side(app) == Some(i) {
            // Not over the TX PROHIBITED box; its end repaints everything.
            if (did_full_redraw || key != cache.panel) && !app.tx_prohibited() {
                draw_panel(lcd, app, band_top(i));
            }
            continue;
        }
        draw_state(lcd, app, i, &mut cache.rx_status[i], did_full_redraw);
    }
    // A toast takes the meter's row for its 3 s; the meter comes back after.
    let toast = app.toast_code();
    if toast != 0 {
        let sq = if (toast >> 8) as u8 == app::TOAST_SQL {
            let (a, b, c, d, e) = app.squelch_readings();
            u64::from_le_bytes([a, b, c, d, e, 1, 0, 0])
        } else {
            0
        };
        if did_full_redraw || toast != cache.toast || sq != cache.sq {
            draw_toast(lcd, app, toast);
        }
        cache.sq = sq;
    } else {
        let ended = cache.toast != 0;
        if ended {
            fill(lcd, 0, METER_RULE_Y + 1, SCREEN_W, SCREEN_H - METER_RULE_Y - 1, BG);
        }
        draw_meter(lcd, app, &mut cache.meter, did_full_redraw || ended);
    }
    cache.toast = toast;
    cache.panel = key;
    // Cards: each side boxed with rounded corners, blue for
    // the active side and dim grey for the other. No row repaint reaches the
    // border (they fill x 1..158, rows 1..44), so it is sent only after a full
    // redraw or when its colour changes: repainting it every frame put a
    // steady 30 Hz burst on the display bus, heard as crackle in RX.
    // TX, audio open and the side heard set every colour; a master or dual
    // watch change redraws everything.
    let border = app.is_transmitting() as u8
        | (app.audio_open() as u8) << 1
        | (app.watching_index() as u8) << 2;
    if !overlay_active && !app.tx_prohibited() && (did_full_redraw || border != cache.border) {
        cache.border = border;
        for i in 0..2usize {
            if panel_side(app) != Some(i) {
                // Activity shows on the card. Red while this side
                // transmits, green while it is heard, else blue / grey.
                let master = i == app.master_index();
                let c = if app.is_transmitting() {
                    if master { ALERT } else { HAIR }
                } else if app.audio_open() && i == app.watching_index() {
                    GREEN
                } else if master {
                    ACCENT
                } else {
                    HAIR
                };
                let top = band_top(i);
                let bot = top + BAND_HEIGHT - 1;
                fill(lcd, 1, top, SCREEN_W - 2, 1, c);
                fill(lcd, 1, bot, SCREEN_W - 2, 1, c);
                fill(lcd, 0, top + 1, 1, BAND_HEIGHT - 2, c);
                fill(lcd, SCREEN_W - 1, top + 1, 1, BAND_HEIGHT - 2, c);
                corners(lcd, 0, top, SCREEN_W, BAND_HEIGHT, BG);
            }
        }
    }
}

/// With dual watch off the other side isn't heard: its place shows the
/// active side's settings as tiles instead.
fn panel_side(app: &app::App) -> Option<usize> {
    (!app.dual_standby_enabled()).then(|| 1 - app.master_index())
}

const PANEL_LABEL: [&str; 6] = ["Mode", "BW", "Power", "Step", "Squelch", "TX lock"];

#[inline(never)]
fn draw_panel<D>(lcd: &mut D, app: &app::App, top: i32)
where
    D: DrawTarget<Color = Rgb565>,
{
    fill(lcd, 0, top, SCREEN_W, BAND_HEIGHT, BG);
    let sel = app.edit_tile() as usize;
    for (t, &kind) in app::PANEL.iter().enumerate() {
        let x = 2 + (t % 3) as i32 * 53;
        let y = top + 1 + (t / 3) as i32 * 23;
        let on = sel == t + 1;
        // Quick grid: rounded cards with a hairline edge, the
        // one being changed solid blue.
        fill(lcd, x, y, 51, 21, if on { ACCENT } else { BAND_BG });
        if !on {
            icons::draw_outline(lcd, Point::new(x, y), Size::new(51, 21), HAIR);
        }
        corners(lcd, x, y, 51, 21, BG);
        let n = app.setting_value(kind);
        let mut range: TextBuf<16> = TextBuf::new();
        let v = toast_value(app, kind, n as usize, &mut range);
        text(lcd, PANEL_LABEL[t], &FONT_5X8, x + 4, y + 8, if on { FG } else { DIM });
        // While picking tiles, each shows the digit that jumps to it.
        if sel != 0 {
            text(lcd, super::char_at(b"123456", t), &FONT_5X8, x + 44, y + 8, if on { FG } else { ACCENT });
        }
        // The value large, coloured by what it means.
        let c = if on {
            FG
        } else {
            match kind {
                app::TOAST_POWER => [GREEN, AMBER, ALERT][(n as usize).min(2)],
                app::TOAST_TXLOCK if n != 0 => AMBER,
                app::TOAST_TXLOCK => DIM,
                app::TOAST_MODE => CYAN,
                _ => FG,
            }
        };
        let font = if v.len() <= 5 { &FONT_9X18 } else { &FONT_6X10 };
        text(lcd, v, font, x + 4, y + 19, c);
        if kind == app::TOAST_SQL {
            // Squelch 0-9 as a little rising bar beside the digit.
            for k in 0..9 {
                let h = k / 2 + 2;
                let lit = (k as u8) < n;
                fill(lcd, x + 14 + k * 4, y + 19 - h, 3, h, if lit { if on { FG } else { GREEN } } else { HAIR });
            }
        }
        if kind == app::TOAST_TXLOCK && n != 0 {
            icons::draw_padlock(lcd, x + 34, y + 10, c);
        }
    }
}

/// Toast labels by `app::TOAST_*` kind.
const TOAST_LABEL: [&str; 24] = [
    "", "No channels", "Squelch ", "Keys ", "Power ", "", "Monitor ", "Reverse ",
    "Mode ", "Step ", "Batt save ", "VOX ", "Backlight ", "Dual watch ", "Range ",
    "TX timeout ", "TX lock ", "TX timeout ", "Battery low ", "", "Theme ", "Tone ",
    "Scan list ", "DTMF ",
];

/// The `#` shortcut map (a shortcut page, as a popup): the digit
/// in blue, what it does in white.
const KEYS: [(&str, &str); 10] = [
    ("1", "Swap"), ("2", "Copy"), ("3", "Rev"), ("4", "Theme"), ("5", "Range"),
    ("6", "Hist"), ("7", "Spec"), ("8", "Tone"), ("9", "Prio"), ("0", "Mon"),
];

#[inline(never)]
fn draw_keys<D>(lcd: &mut D)
where
    D: DrawTarget<Color = Rgb565>,
{
    let y = METER_RULE_Y + 1;
    fill(lcd, 0, y, SCREEN_W, SCREEN_H - y, BAND_BG);
    icons::draw_outline(lcd, Point::new(0, y + 1), Size::new(SCREEN_W as u32, (SCREEN_H - y - 1) as u32), ACCENT);
    let (mut x, mut base) = (5, y + 3 + FONT_5X8.baseline as i32);
    for (i, (d, what)) in KEYS.iter().enumerate() {
        if i == 5 {
            (x, base) = (5, base + 9);
        }
        text(lcd, d, &FONT_5X8, x, base, ACCENT);
        text(lcd, what, &FONT_5X8, x + TINY_W, base, FG);
        x += (what.len() as i32 + 2) * TINY_W;
    }
}
const STEP_TEXT: [&str; 10] =
    ["2.5k", "5k", "6.25k", "8.33k", "10k", "12.5k", "20k", "25k", "50k", "100k"];

/// One line on the bottom row: what just changed and what it is now.
#[inline(never)]
fn draw_toast<D>(lcd: &mut D, app: &app::App, code: u16)
where
    D: DrawTarget<Color = Rgb565>,
{
    let kind = (code >> 8) as usize;
    if kind == app::TOAST_KEYS as usize {
        return draw_keys(lcd);
    }
    let kind = kind.min(23);
    let mut range: TextBuf<16> = TextBuf::new();
    let value = toast_value(app, kind as u8, (code & 0xFF) as usize, &mut range);
    // Popup: a blue-edged dark box, setting dim, value white.
    let mut label = TOAST_LABEL[kind];
    // Squelch screen: level, signal now, the noise floor, where it opens
    // (all dBm) and the chip's noise against its ceiling.
    let mut sq: TextBuf<32> = TextBuf::new();
    let (font, cw) = if kind == app::TOAST_SQL as usize {
        let (sig, floor, noise, open, ceil) = app.squelch_readings();
        let dbm = |w: &mut TextBuf<32>, v: u32| {
            let _ = (w.write_str("-"), w.u(160u32.saturating_sub(v)));
        };
        let _ = (sq.write_str("SQ"), sq.write_str(value), sq.write_str(" "));
        dbm(&mut sq, sig as u32);
        sq.write_str(" FLR").ok();
        dbm(&mut sq, floor as u32);
        sq.write_str(">").ok();
        dbm(&mut sq, open as u32 / 2);
        let _ = (sq.write_str(" N"), sq.u(noise as u32), sq.write_str("/"), sq.u(ceil as u32));
        label = "";
        (&FONT_5X8, TINY_W)
    } else {
        (&FONT_6X10, SMALL_W)
    };
    let value = if kind == app::TOAST_SQL as usize { sq.as_str() } else { value };
    let y = METER_RULE_Y + 1;
    fill(lcd, 0, y, SCREEN_W, SCREEN_H - y, BG);
    let w = (label.len() + value.len()) as i32 * cw + 12;
    let x = (SCREEN_W - w) / 2;
    fill(lcd, x, y + 2, w, SCREEN_H - y - 3, BAND_BG);
    icons::draw_outline(lcd, Point::new(x, y + 2), Size::new(w as u32, (SCREEN_H - y - 3) as u32), ACCENT);
    let base = y + (SCREEN_H - y + font.baseline as i32) / 2;
    text(lcd, label, font, x + 6, base, DIM);
    text(lcd, value, font, x + 6 + label.len() as i32 * cw, base, FG);
}

/// A setting's value as text (toasts and the settings tiles).
#[inline(never)]
fn toast_value<'a>(
    app: &app::App,
    kind: u8,
    v: usize,
    range: &'a mut TextBuf<16>,
) -> &'a str {
    match kind {
        app::TOAST_NO_CHANNELS => "",
        app::TOAST_TIMEOUT => "release PTT",
        app::TOAST_BATT => "no TX",
        app::TOAST_THEME => ["Normal", "Red", "Blue", "Green", "Amber", "Mono"][v.min(5)],
        // Tone search: listening, then the tone it set, or none heard.
        app::TOAST_TONE => match v {
            0 => "searching",
            1 => {
                let m = app.master_index();
                tone_text(range, app.side_subaudio_tx(m), app.side_subaudio_rx(m));
                range.as_str()
            }
            _ => "not found",
        },
        app::TOAST_RANGE => {
            let (lo, hi) = app.range_hz();
            for (i, hz) in [lo, hi].into_iter().enumerate() {
                let _ = (range.write_str(if i == 0 { "" } else { "-" }), range.u(hz / 1_000_000),
                         range.write_str("."), range.z(hz / 1000 % 1000, 3));
            }
            range.as_str()
        }
        app::TOAST_DTMF => {
            let _ = range.write_str(app.dtmf_text());
            range.as_str()
        }
        app::TOAST_LOCK => if v != 0 { "Locked" } else { "Unlocked" },
        app::TOAST_POWER => ["LOW", "MID", "HIGH"][v.min(2)],
        app::TOAST_BW => if v != 0 { "Wide" } else { "Narrow" },
        app::TOAST_MODE => ["FM", "AM", "USB", "CW", "CWF"][v.min(4)],
        app::TOAST_STEP => STEP_TEXT[v.min(9)],
        // Levels: squelch 0-9, battery save and backlight 0-4, TOT in 15 s.
        app::TOAST_SQL | app::TOAST_SAVE | app::TOAST_ABR | app::TOAST_TOT => {
            let n = if kind == app::TOAST_TOT { v * 15 } else { v };
            if n == 0 && kind != app::TOAST_SQL {
                if kind == app::TOAST_ABR { "Always" } else { "Off" }
            } else {
                let _ = range.u(n as u32);
                range.as_str()
            }
        }
        _ => if v != 0 { "On" } else { "Off" },
    }
}

fn draw_overlay<D>(lcd: &mut D, label: &str, color: Rgb565)
where
    D: DrawTarget<Color = Rgb565>,
{
    let width = label.len() as i32 * SMALL_W + 16;
    let x = (SCREEN_W - width) / 2;
    let y = SCREEN_H / 2 - 11;
    fill(lcd, x, y, width, 22, BG);
    icons::draw_outline(
        lcd,
        Point::new(x, y),
        Size::new(width as u32, 22),
        color,
    );
    text(
        lcd,
        label,
        &FONT_6X10,
        x + 8,
        y + FONT_6X10.baseline as i32 + 6,
        color,
    );
}

// status bar

/// The MODE name ends here; the clock starts at `CLOCK_X`.
const MODE_END: i32 = 99;
const CLOCK_X: i32 = 104;

/// Screen name: what the keys act on now. Kind * 2 + side.
fn screen_title(app: &app::App) -> u8 {
    let m = app.master_index() as u8;
    let kind = if app.edit_tile() != 0 {
        0
    } else if app.mode() == app::Mode::Scan {
        1
    } else if app.side_is_channel_mode(m as usize) {
        2
    } else {
        3
    };
    kind * 2 + m
}

/// The top bar left of the battery: screen name (or the TX timer), the
/// flags that fit, the MODE name and the clock.
fn draw_flags<D>(lcd: &mut D, app: &app::App)
where
    D: DrawTarget<Color = Rgb565>,
{
    fill(lcd, 0, 0, CLOCK_X + 26, STATUS_HEIGHT, STATUS_BG);
    let baseline = FONT_5X8.baseline as i32 + 2;
    let mut x;
    if app.is_transmitting() {
        render_tx_timer(lcd, app);
        x = 4 + 5 * SMALL_W + 5;
    } else {
        let t = screen_title(app);
        let (kind, m) = (t / 2, t % 2);
        let name = ["Edit", "Scan", "CH", "VFO"][kind as usize];
        text(lcd, name, &FONT_5X8, 3, baseline, FG);
        x = 3 + name.len() as i32 * TINY_W;
        if kind != 1 {
            text(lcd, if m == 0 { "A" } else { "B" }, &FONT_5X8, x + TINY_W, baseline, if m == 0 { ACCENT } else { AMBER });
            x += 2 * TINY_W;
        }
        x += 6;
    }
    let short = app.chan_mode_short();
    let mode_x = MODE_END - short.len() as i32 * TINY_W;
    text(lcd, short, &FONT_5X8, mode_x, baseline, ACCENT);
    // The flags that fit before it, the most needed first.
    if app.is_key_locked() && x + 7 <= mode_x - 3 {
        icons::draw_padlock(lcd, x, 2, AMBER);
        x += 7 + TINY_W;
    }
    for (on, label, color) in [
        (app.vox_enabled(), "VOX", AMBER),
        (app.dual_standby_enabled() && !app.is_transmitting(), "DWR", ACCENT),
        (app.power_save_active() && !app.is_transmitting(), "PS", DIM),
    ] {
        let w = label.len() as i32 * TINY_W;
        if on && x + w <= mode_x - 3 {
            text(lcd, label, &FONT_5X8, x, baseline, color);
            x += w + TINY_W;
        }
    }
    // Status bar: the clock, once something has set it (FM RDS,
    // SETTINGS).
    let m = clock_minutes(app);
    if m != u16::MAX {
        let mut t: TextBuf<6> = TextBuf::new();
        let _ = (t.z((m / 60) as u32, 2), t.write_str(":"), t.z((m % 60) as u32, 2));
        text(lcd, t.as_str(), &FONT_5X8, CLOCK_X, baseline, FG);
    }
}

fn clock_minutes(app: &app::App) -> u16 {
    let u = app.utc();
    if u == bf5rh_abi::UTC_NOT_SET {
        u16::MAX
    } else {
        ((u as i32 + app.tz_secs()).rem_euclid(86_400) / 60) as u16
    }
}

fn render_tx_timer<D>(lcd: &mut D, app: &app::App)
where
    D: DrawTarget<Color = Rgb565>,
{
    let secs = app.tx_elapsed_seconds();
    let left = app.tx_time_left();
    let mut buf: TextBuf<8> = TextBuf::new();
    // The last seconds before the time-out count down: "END 9".
    match left {
        Some(l) if l < 10 => { let _ = (buf.write_str("END "), buf.u(l)); }
        _ => { let _ = (buf.z(secs / 60, 2), buf.write_str(":"), buf.z(secs % 60, 2)); }
    }
    text(
        lcd,
        buf.as_str(),
        &FONT_6X10,
        4,
        FONT_6X10.baseline as i32 + 2,
        ALERT,
    );
    // Time-out bar under the timer: fills to the limit, amber
    // for the last 10 s.
    if let Some(l) = left {
        const W: u32 = 5 * SMALL_W as u32;
        let done = (secs * W / (secs + l).max(1)) as i32;
        fill(lcd, 4, STATUS_HEIGHT - 2, W as i32, 2, HAIR);
        fill(lcd, 4, STATUS_HEIGHT - 2, done, 2, if l < 10 { AMBER } else { ACCENT });
    }
}

fn draw_tx_timer<D>(
    lcd: &mut D,
    app: &app::App,
    last: &mut Option<u32>,
    force: bool,
) where
    D: DrawTarget<Color = Rgb565>,
{
    let secs = app.tx_elapsed_seconds();
    if !force && *last == Some(secs) {
        return;
    }
    *last = Some(secs);
    draw_flags(lcd, app);
}

fn draw_battery<D>(
    lcd: &mut D,
    app: &app::App,
    last: &mut Option<u8>,
    force: bool,
) where
    D: DrawTarget<Color = Rgb565>,
{
    // Icon only (no percentage).
    let bars = app.battery_bars();
    if !force && *last == Some(bars) {
        return;
    }
    *last = Some(bars);

    let icon_x = SCREEN_W - RIGHT_MARGIN - icons::BATTERY_W;
    fill(lcd, icon_x - 2, 0, SCREEN_W - icon_x + 2, STATUS_HEIGHT, STATUS_BG);
    let charge = match bars {
        0x80.. => CYAN, // charging: the fill climbs
        0 | 1 => ALERT,
        2 => AMBER,
        _ => GREEN,
    };
    icons::draw_battery(lcd, icon_x, 1, bars & 7, DIM, charge);
}

// cards: a header line, the frequency, the chips

/// Card rows, from the card's top: header strip, frequency, chips.
const HDR_Y: i32 = 1;
const HDR_BASE: i32 = 10;
const FREQ_Y: i32 = 13;
const FREQ_BASE: i32 = 28;
const CHIP_Y: i32 = 31;
/// The state word ("RX", "scan up", "3m ago") at the header's right.
const STATE_X: i32 = SCREEN_W - 4 - 7 * SMALL_W;

/// Background-coloured corner pixels: rounds a box.
fn corners<D>(lcd: &mut D, x: i32, y: i32, w: i32, h: i32, c: Rgb565)
where
    D: DrawTarget<Color = Rgb565>,
{
    for (cx, cy) in [(x, y), (x + w - 1, y), (x, y + h - 1), (x + w - 1, y + h - 1)] {
        fill(lcd, cx, cy, 1, 1, c);
    }
}

/// The channel name shown big in place of the frequency (display mode
/// NAME, or NAME + FREQ with the frequency small beside it).
fn name_big(app: &app::App, i: usize) -> bool {
    app.channel_display_mode() != ChannelDisplayMode::Frequency
        && app.side_is_channel_mode(i)
        && !app.side_name_str(i).is_empty()
}

/// A short band name for a frequency, in 100 kHz units.
const BAND_NAMES: [(u16, u16, &str); 7] = [
    (500, 540, "6m"),
    (700, 712, "4m"),
    (875, 1080, "FM"),
    (1080, 1370, "AIR"),
    (1440, 1480, "2m"),
    (4300, 4400, "70cm"),
    (4460, 4462, "PMR"),
];

fn band_name(hz: u32) -> &'static str {
    let f = (hz / 100_000) as u16;
    for (lo, hi, name) in BAND_NAMES {
        if f >= lo && f < hi {
            return name;
        }
    }
    if f < 300 {
        "HF"
    } else if f < 3000 {
        "VHF"
    } else {
        "UHF"
    }
}

/// Header: the A / B square, "VFO · 2m" or "012 · NAME", padlock, priority.
#[inline(never)]
fn draw_header<D>(lcd: &mut D, app: &app::App, i: usize, top: i32)
where
    D: DrawTarget<Color = Rgb565>,
{
    let bg = band_bg(app, i);
    fill(lcd, 1, top + HDR_Y, STATE_X - 1, 12, bg);
    let master = i == app.master_index();
    let tx = app.is_transmitting() && master;
    // A blue, B amber, red on TX; the other side an outline.
    let (bx, by) = (3, top + 2);
    let letter = if i == 0 { "A" } else { "B" };
    if master {
        fill(lcd, bx, by, 10, 10, if tx { ALERT } else if i == 0 { ACCENT } else { AMBER });
        text(lcd, letter, &FONT_5X8, bx + 3, by + 8, if i == 0 || tx { FG } else { BG });
    } else {
        icons::draw_outline(lcd, Point::new(bx, by), Size::new(10, 10), DIM);
        text(lcd, letter, &FONT_5X8, bx + 3, by + 8, DIM);
    }
    corners(lcd, bx, by, 10, 10, bg);

    let base = top + HDR_BASE;
    if master && app.channel_input_len() > 0 {
        draw_channel_number_input(lcd, app, base);
        return;
    }
    let (fg, sub) = if master { (FG, SLAVE) } else { (SLAVE, DIM) };
    let channel = app.side_is_channel_mode(i);
    let num = app.side_channel_num(i);
    let mut t: TextBuf<16> = TextBuf::new();
    if channel {
        t.z(num as u32 + 1, 3).ok();
    } else {
        t.write_str("VFO").ok();
    }
    text(lcd, t.as_str(), &FONT_6X10, 17, base, fg);
    let mut x = 17 + t.as_str().len() as i32 * SMALL_W;
    fill(lcd, x + 2, base - 4, 2, 2, DIM);
    x += 6;
    let lock = channel && app.side_rx_only(i);
    let prio = channel && app.priority_channel() == Some(num);
    if channel && !name_big(app, i) {
        // The name, cut to what fits before the state word.
        let name = app.side_name_str(i);
        let room = (STATE_X - 3 - x - if lock { 10 } else { 0 } - if prio { 8 } else { 0 }) / SMALL_W;
        let shown = crate::ui::ascii_str(&name.as_bytes()[..name.len().min(room.max(0) as usize)]);
        text(lcd, shown, &FONT_6X10, x, base, fg);
        x += shown.len() as i32 * SMALL_W;
    } else {
        let band = band_name(app.side_freq_hz(i));
        text(lcd, band, &FONT_6X10, x, base, sub);
        x += band.len() as i32 * SMALL_W;
    }
    // Padlock: this channel can't transmit (TX lock or no TX frequency).
    if lock {
        icons::draw_padlock(lcd, x + 3, base - 8, if master { AMBER } else { DIM });
        x += 10;
    }
    if prio {
        text(lcd, "P", &FONT_6X10, x + 2, base, CYAN);
    }
}

/// The header's state word as a number: 1 TX, 3 / 4 scanning up / down,
/// 5 idle, 6 just heard, 0x4000 | S units while receiving (100 + dB over
/// S9; 0 shows RX), else 0x8000 | `heard_code`.
fn state_code(app: &app::App, i: usize) -> u16 {
    let master = i == app.master_index();
    if app.is_transmitting() && master {
        1
    } else if !app.is_transmitting()
        && i == app.watching_index()
        && (app.is_monitor() || app.rssi_open())
    {
        let over = app.s_meter_over_s9_dbm();
        0x4000 | if over > 0 { 100 + over.min(99) as u16 } else { app.s_meter_s_number() as u16 }
    } else if app.mode() == app::Mode::Scan && master {
        if app.scan_direction_up() { 3 } else { 4 }
    } else {
        match app.side_heard_ago(i) {
            None => 5,
            Some(0..=9) => 6,
            _ => 0x8000 | heard_code(app, i),
        }
    }
}

#[inline(never)]
fn draw_state<D>(lcd: &mut D, app: &app::App, i: usize, last: &mut Option<u16>, force: bool)
where
    D: DrawTarget<Color = Rgb565>,
{
    // Not over the TX PROHIBITED box; its end repaints everything.
    if app.tx_prohibited() {
        return;
    }
    let code = state_code(app, i);
    if !force && *last == Some(code) {
        return;
    }
    // The whole box only after a full redraw or a master change (its
    // background colour may change); otherwise the text cells below cover it.
    let fresh = force || last.is_none();
    *last = Some(code);
    let top = band_top(i);
    let bg = band_bg(app, i);
    if fresh {
        fill(lcd, STATE_X, top + HDR_Y, SCREEN_W - 1 - STATE_X, 12, bg);
    }
    let mut t: TextBuf<8> = TextBuf::new();
    let (s, c) = match code {
        1 => ("TX", ALERT),
        0x4000 => ("RX", GREEN),
        0x4001..=0x40FF => {
            let v = (code & 0xFF) as u32;
            let _ = if v >= 100 {
                (t.write_str("S9+"), t.u(v - 100))
            } else {
                (t.write_str("S"), t.u(v))
            };
            (t.as_str(), GREEN)
        }
        3 => ("scan up", CYAN),
        4 => ("scan dn", CYAN),
        5 => ("idle", DIM),
        6 => ("now", DIM),
        _ => {
            let _ = (
                t.u((code & 0xFFF) as u32),
                t.write_str(super::char_at(b"smhd", ((code >> 12) & 3) as usize)),
                t.write_str(" ago"),
            );
            (t.as_str(), DIM)
        }
    };
    // Right-aligned, drawn with its background a cell at a time instead of
    // pixel by pixel (the S-number changes with the signal, and each display
    // write is heard faintly in RX); the gap to its left cleared.
    let x = SCREEN_W - 4 - s.len() as i32 * SMALL_W;
    let y = top + HDR_BASE - FONT_6X10.baseline as i32;
    fill(lcd, STATE_X, y, x - STATE_X, FONT_6X10.character_size.height as i32, bg);
    super::font::draw(lcd, s.as_bytes(), &FONT_6X10, x, y, c, Some(bg));
}

/// "Last heard" as unit << 12 | count (unit 0 s, 1 m, 2 h, 3 d), 0 for
/// never or right now. Seconds only under a minute, in tens, so the card
/// redraws at most every 10 s.
fn heard_code(app: &app::App, i: usize) -> u16 {
    match app.side_heard_ago(i) {
        None | Some(0..=9) => 0,
        Some(a) if a < 60 => (a / 10 * 10) as u16,
        Some(a) if a < 3600 => 1 << 12 | (a / 60) as u16,
        Some(a) if a < 86_400 => 2 << 12 | (a / 3600) as u16,
        Some(a) => 3 << 12 | (a / 86_400).min(99) as u16,
    }
}

/// The frequency row: the frequency (or the name shown big, or what is
/// being typed).
#[inline(never)]
fn draw_freq_row<D>(lcd: &mut D, app: &app::App, i: usize, top: i32)
where
    D: DrawTarget<Color = Rgb565>,
{
    fill(lcd, 1, top + FREQ_Y, SCREEN_W - 2, CHIP_Y - FREQ_Y, band_bg(app, i));
    let master = i == app.master_index();
    let base = top + FREQ_BASE;
    let fg = if master { FG } else { SLAVE };
    let hz = if app.is_transmitting() && master {
        app.side_tx_freq_hz(i)
    } else {
        app.side_freq_hz(i)
    };
    if master && app.freq_input_len() > 0 {
        draw_freq_input(lcd, app, base);
    } else if master && app.dtmf_dial_active() {
        draw_dtmf_dial_input(lcd, app, base - 3);
    } else if name_big(app, i) {
        // The name big at the right; with NAME + FREQ the frequency small
        // at the left.
        let both = app.channel_display_mode() == ChannelDisplayMode::NameFreq;
        let name = app.side_name_str(i);
        let shown = crate::ui::ascii_str(&name.as_bytes()[..name.len().min(if both { 11 } else { 15 })]);
        text_right(lcd, shown, &FONT_9X18, base - 1, fg);
        if both {
            let mut f: TextBuf<16> = TextBuf::new();
            let _ = (f.u(hz / 1_000_000), f.write_str("."), f.z(hz / 1000 % 1000, 3));
            text(lcd, f.as_str(), &FONT_6X10, MARGIN, base - 1, DIM);
        }
    } else {
        draw_frequency(lcd, hz, base, fg);
    }
}

/// Right-aligned: the MHz and kHz big, the last two digits small and grey.
pub(crate) fn draw_frequency<D>(lcd: &mut D, freq_hz: u32, baseline_y: i32, color: Rgb565)
where
    D: DrawTarget<Color = Rgb565>,
{
    let frac = (freq_hz % 1_000_000) / 10; // 5 fractional digits (kHz + 2 extra)
    let mut head: TextBuf<8> = TextBuf::new();
    let _ = (head.num(freq_hz / 1_000_000, 3, b' ', 10), head.write_str("."), head.z(frac / 100, 3));
    let mut tail: TextBuf<8> = TextBuf::new();
    let _ = tail.z(frac % 100, 2);
    let tail_x = SCREEN_W - RIGHT_MARGIN - 2 * SMALL_W;
    text(lcd, head.as_str(), &FONT_FREQ, tail_x - 1 - head.as_str().len() as i32 * BIG_W, baseline_y, color);
    text(lcd, tail.as_str(), &FONT_6X10, tail_x, baseline_y, DIM);
}

/// Mid-entry VFO frequency: `"xxx.x--"`
fn draw_freq_input<D>(lcd: &mut D, app: &app::App, baseline_y: i32)
where
    D: DrawTarget<Color = Rgb565>,
{
    let len = app.freq_input_len();
    let mut buf: TextBuf<8> = TextBuf::new();
    for pos in 0..6usize {
        if pos == 3 {
            buf.write_str(".").ok();
        }
        if pos < len {
            buf.u(app.freq_input_digit(pos) as u32).ok();
        } else {
            buf.write_str("-").ok();
        }
    }
    let w = buf.as_str().len() as i32 * BIG_W;
    text(lcd, buf.as_str(), &FONT_FREQ, SCREEN_W - RIGHT_MARGIN - w, baseline_y, AMBER);
}

fn draw_channel_number_input<D>(lcd: &mut D, app: &app::App, baseline_y: i32)
where
    D: DrawTarget<Color = Rgb565>,
{
    let len = app.channel_input_len();
    let mut buf: TextBuf<8> = TextBuf::new();
    buf.write_str("M").ok();
    for pos in 0..3usize {
        if pos + len < 3 {
            buf.write_str("-").ok();
        } else {
            buf.u(app.freq_input_digit(pos + len - 3) as u32).ok();
        }
    }
    text(lcd, buf.as_str(), &FONT_6X10, 17, baseline_y, AMBER);
}

fn draw_dtmf_dial_input<D>(lcd: &mut D, app: &app::App, baseline_y: i32)
where
    D: DrawTarget<Color = Rgb565>,
{
    let len = app.dtmf_dial_len();
    let cap = app.dtmf_dial_capacity();
    let mut buf: TextBuf<17> = TextBuf::new();
    buf.write_str(">").ok();
    for pos in 0..cap {
        if pos < len {
            buf.write_str(dtmf_char(app.dtmf_dial_digit(pos))).ok();
        } else {
            buf.write_str("-").ok();
        }
    }
    text(lcd, buf.as_str(), &FONT_6X10, MARGIN, baseline_y, AMBER);
}

/// The tone chip: "T88.5" (tone on TX), "TS88.5" (tone squelch), "D023N"
/// (DCS both ways), "R88.5" (receive only), "Cross" (anything else).
fn tone_text(t: &mut TextBuf<16>, tx: SubAudio, rx: SubAudio) {
    let (prefix, tone) = match (tx, rx) {
        (SubAudio::None, SubAudio::None) => return,
        (_, SubAudio::None) => ("T", tx),
        (a, b) if a == b => (if matches!(a, SubAudio::Ctcss(_)) { "TS" } else { "" }, a),
        (SubAudio::None, _) => ("R", rx),
        _ => {
            t.write_str("Cross").ok();
            return;
        }
    };
    t.write_str(prefix).ok();
    super::tone_value(t, tone);
}

/// Chips: mode, bandwidth, power, tone, repeater offset, reverse; outlined
/// boxes, each shown when it fits.
#[inline(never)]
fn draw_chips<D>(lcd: &mut D, app: &app::App, i: usize, top: i32)
where
    D: DrawTarget<Color = Rgb565>,
{
    let bg = band_bg(app, i);
    let y = top + CHIP_Y;
    fill(lcd, 1, y, SCREEN_W - 2, 12, bg);
    let master = i == app.master_index();
    if !master && app.dtmf_dial_active() {
        return;
    }
    let modulation = match app.side_modulation(i) {
        Modulation::Fm => "FM",
        Modulation::Am => "AM",
        Modulation::Usb => "USB",
        // Unreachable app-side; kept because `Modulation` is shared with
        // `drivers::fd6818b`.
        Modulation::Cw => "CW",
        Modulation::Cwf => "CWF",
    };
    let mut tone: TextBuf<16> = TextBuf::new();
    tone_text(&mut tone, app.side_subaudio_tx(i), app.side_subaudio_rx(i));
    let mut off: TextBuf<8> = TextBuf::new();
    let (hz, dir) = (app.side_offset_hz(i), app.side_freq_dir(i));
    if hz != 0 && (dir == 1 || dir == 2) {
        off.write_str(if dir == 1 { "+" } else { "-" }).ok();
        if hz >= 1_000_000 {
            off.u(hz / 1_000_000).ok();
            let d = hz / 100_000 % 10;
            if d != 0 {
                let _ = (off.write_str("."), off.u(d));
            }
            off.write_str("M").ok();
        } else {
            let _ = (off.u(hz / 1000), off.write_str("k"));
        }
    }
    let power = match app.side_power(i) {
        Power::Low => "LOW",
        Power::Mid => "MID",
        Power::High => "HIGH",
    };
    let (edge, fg) = if master { (EDGE, FG) } else { (HAIR, DIM) };
    let bw = if app.side_wide_band(i) {
        "WIDE"
    } else if app.narrower() {
        "N6.25"
    } else {
        "NAR"
    };
    let mut x = 3;
    for f in [modulation, bw, power, tone.as_str(), off.as_str(), if app.side_reversed(i) { "Rev" } else { "" }] {
        let w = f.len() as i32 * SMALL_W + 4;
        if f.is_empty() || x + w > SCREEN_W - 3 {
            continue;
        }
        icons::draw_outline(lcd, Point::new(x, y), Size::new(w as u32, 11), edge);
        corners(lcd, x, y, w, 11, bg);
        text(lcd, f, &FONT_6X10, x + 2, y + 8, fg);
        x += w + 2;
    }
}

fn dtmf_char(v: u8) -> &'static str {
    let i = (v as usize).min(16);
    super::char_at(b"0123456789ABCD*#?", i)
}

// bottom meter

const SEG_PITCH: i32 = 5;
const SEG_W: i32 = 4;
const SEG_MAX_H: i32 = 10;
const S_METER_SEGS: u8 = 13;
const MIC_BAR_SEGS: u8 = 18;
const S_METER_BAR_X: i32 =
    SCREEN_W - RIGHT_MARGIN - S_METER_SEGS as i32 * SEG_PITCH + 1;
const MIC_BAR_X: i32 = MARGIN + 22;

fn draw_seg<D>(lcd: &mut D, x: i32, base_y: i32, i: u8, fixed: Option<Rgb565>)
where
    D: DrawTarget<Color = Rgb565>,
{
    let h = (i as i32 + 1).min(SEG_MAX_H);
    let color = fixed.unwrap_or(if i < 9 {
        GREEN
    } else if i < 12 {
        AMBER
    } else {
        ALERT
    });
    fill(
        lcd,
        x + i as i32 * SEG_PITCH,
        base_y - h + 1,
        SEG_W,
        h,
        color,
    );
}

/// Segments `lo..hi` (capped at `total`) of a bar showing `level`: a level
/// change repaints only the segments between the old and new level.
fn draw_bar<D>(
    lcd: &mut D,
    x: i32,
    base_y: i32,
    level: u8,
    total: u8,
    (lo, hi): (u8, u8),
    fixed: Option<Rgb565>,
) where
    D: DrawTarget<Color = Rgb565>,
{
    for i in lo..hi.min(total) {
        if i < level {
            draw_seg(lcd, x, base_y, i, fixed);
        } else {
            let h = (i as i32 + 1).min(SEG_MAX_H);
            fill(
                lcd,
                x + i as i32 * SEG_PITCH,
                base_y - h + 1,
                SEG_W,
                h,
                HAIR,
            );
        }
    }
}

fn meter_state(app: &app::App) -> MeterState {
    if app.is_transmitting() {
        let level = ((app.mic_level() as u16 * MIC_BAR_SEGS as u16 + 127) / 255)
            .min(MIC_BAR_SEGS as u16) as u8;
        return MeterState {
            tx: true,
            level,
            live: true,
            dbm: None,
            s_number: 0,
            over_s9: 0,
            side: None,
        };
    }

    let dual = app.dual_standby_enabled();
    if app.audio_open() {
        let dbm = app.rssi_dbm();
        MeterState {
            tx: false,
            level: app.s_meter_level(),
            live: true,
            dbm: Some(dbm),
            s_number: app.s_meter_s_number(),
            over_s9: app.s_meter_over_s9_dbm(),
            side: dual.then(|| app.watching_index() as u8),
        }
    } else {
        match app.last_signal_peak() {
            Some((side, dbm)) => MeterState {
                tx: false,
                level: app::s_meter_level_of(dbm),
                live: false,
                dbm: Some(dbm),
                s_number: 0,
                over_s9: 0,
                side: dual.then_some(side as u8),
            },
            None => MeterState {
                tx: false,
                level: 0,
                live: false,
                dbm: None,
                s_number: 0,
                over_s9: 0,
                side: None,
            },
        }
    }
}

#[inline(never)]
fn draw_meter<D>(
    lcd: &mut D,
    app: &app::App,
    last: &mut Option<MeterState>,
    force: bool,
) where
    D: DrawTarget<Color = Rgb565>,
{
    let state = meter_state(app);
    let prev = *last;
    if !force && prev == Some(state) {
        return;
    }
    *last = Some(state);

    let mode_changed = force || prev.is_none_or(|p| p.tx != state.tx);
    let text_changed = mode_changed
        || prev.is_none_or(|p| {
            (p.dbm, p.s_number, p.over_s9, p.live, p.side)
                != (
                    state.dbm,
                    state.s_number,
                    state.over_s9,
                    state.live,
                    state.side,
                )
        });
    let level_changed = mode_changed
        || prev
            .is_none_or(|p| (p.level, p.live) != (state.level, state.live));

    if mode_changed {
        fill(lcd, 0, METER_TOP, SCREEN_W, METER_H, BG);
    }
    let base_y = METER_TOP + METER_H - 2;
    let baseline = METER_TOP + FONT_5X8.baseline as i32 + 3;
    // Each display write is heard faintly in RX: while the bar stays live,
    // only the segments between the old and new level are sent.
    let segs = match prev {
        Some(p) if !mode_changed && p.live && state.live => {
            (p.level.min(state.level), p.level.max(state.level))
        }
        _ => (0, u8::MAX),
    };

    // The S-unit scale under the bar (not while transmitting: the mic bar).
    if mode_changed {
        let y = METER_TOP + METER_H;
        fill(lcd, 0, y, SCREEN_W, SCREEN_H - y, BG);
        if !state.tx {
            for (k, s) in [(0, "1"), (2, "3"), (4, "5"), (6, "7"), (8, "9"), (10, "+20")] {
                text(lcd, s, &FONT_5X8, S_METER_BAR_X + k * SEG_PITCH, SCREEN_H - 1, HAIR_TEXT);
            }
        }
    }
    if state.tx {
        if text_changed {
            fill(lcd, 0, METER_TOP, MIC_BAR_X - 2, METER_H, BG);
            text(lcd, "MIC", &FONT_5X8, MARGIN, baseline, ALERT);
        }
        if level_changed {
            draw_bar(
                lcd,
                MIC_BAR_X,
                base_y,
                state.level,
                MIC_BAR_SEGS,
                segs,
                Some(ALERT),
            );
        }
        return;
    }

    if text_changed {
        let mut line: TextBuf<16> = TextBuf::new();
        if !state.live {
            line.write_str("Last ").ok();
        }
        if let Some(side) = state.side {
            line.write_str(if side == 0 { "A " } else { "B " }).ok();
        }
        match state.dbm {
            None => {
                line.write_str("--").ok();
            }
            Some(dbm) => {
                if dbm < 0 {
                    line.write_str("-").ok();
                }
                let _ = (line.u(dbm.unsigned_abs()), line.write_str("dBm"));
                if state.live {
                    if state.over_s9 > 0 {
                        let _ = (line.write_str(" +"), line.u(state.over_s9 as u32));
                    } else {
                        let _ = (line.write_str(" S"), line.u(state.s_number as u32));
                    }
                }
            }
        }
        // Padded with spaces to 16 cells (x 6..86, short of the bar at 90)
        // and drawn with its background a cell at a time, not pixel by
        // pixel: the spaces clear what is left of the old line. Nothing else
        // is drawn in this strip, so the rows above and below stay blank.
        line.write_str("                ").ok();
        super::font::draw(
            lcd,
            line.as_str().as_bytes(),
            &FONT_5X8,
            MARGIN,
            baseline - FONT_5X8.baseline as i32,
            if state.live { FG } else { DIM },
            Some(BG),
        );
    }
    if level_changed {
        if state.live {
            draw_bar(
                lcd,
                S_METER_BAR_X,
                base_y,
                state.level,
                S_METER_SEGS,
                segs,
                None,
            );
        } else {
            draw_bar(lcd, S_METER_BAR_X, base_y, 0, S_METER_SEGS, (0, u8::MAX), None);
            if state.level > 0 {
                draw_seg(lcd, S_METER_BAR_X, base_y, state.level - 1, None);
            }
        }
    }
}
