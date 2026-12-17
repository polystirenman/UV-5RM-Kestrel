#![no_std]
#![no_main]

//! SCANNER, part 1: the scan. A band scanner written for this radio, with
//! a built-in list of common bands and the user's own ranges (setup part,
//! key 0).
//!
//! It walks a band channel by channel. A quick look after each retune skips
//! the quiet ones; a channel close to the squelch gets a longer settle and two
//! more readings, and only then counts as a hit. On a hit the audio opens and
//! the tone (CTCSS / DCS) is shown.
//!
//! Keys:
//! - MENU start / pause (HOLD; UP/DOWN then step by hand, held too)
//! - UP / DOWN scan direction, 1 / 4 next / previous band, 2 / 8 squelch
//! - 6 monitor (audio open on a hit or HOLD)
//! - * skip this frequency from now on (setup and the skip list undo it)
//! - 0 setup (part 2), 7 hits and skips (part 3)
//! - hold 5 saves the frequency to the first free channel
//! - # tunes the VFO to the frequency and leaves, EXIT leaves

#[path = "../../common.rs"]
mod common;

use bf5rh_abi::{Api, AppEvent, AppResult};
use common::*;

const MAP_X: i16 = 16;
const MAP_W: usize = 128;
const CARD_Y: i16 = 13;
const CARD_H: i16 = 50;
const ROWS_Y: i16 = 65;
const MAP_Y: i16 = 101;
const MAP_H: i16 = 8;

const HYST: i32 = 4;
/// A first look this close under the squelch still gets the full check.
const NEAR: i32 = 6;
const FAST_100US: u32 = 30;
const SETTLE_100US: u32 = 80;
const CONFIRM_100US: u32 = 120;
const BUDGET_100US: u32 = 400;
const AGC_SCAN: i8 = 0;

const ST_SCAN: u8 = 0;
const ST_HIT: u8 = 1;
const ST_HOLD: u8 = 2;

struct S {
    r: Rec,
    lo: u32,
    hi: u32,
    n: u32,
    pos: u32,
    up: bool,
    st: u8,
    hz: u32,
    rssi: i32,
    sig: bool,
    mon: bool,
    hit_t: u32,
    sig_t: u32,
    poll_t: u32,
    draw_t: u32,
    tone: i32,
    last: u32,
    map: [u8; MAP_W],
    map_col: u8,
    /// Channels stepped since the screen was drawn.
    adv: u32,
    /// Channels measured this second, and the last full second's count.
    cnt: u32,
    rate: u32,
    rate_t: u32,
    note: &'static [u8],
    note_t: u32,
    border: u16,
    full: bool,
    dirty: bool,
}

static mut ST: S = S {
    r: REC0,
    lo: 0,
    hi: 0,
    n: 0,
    pos: 0,
    up: true,
    st: ST_SCAN,
    hz: 0,
    rssi: -130,
    sig: false,
    mon: false,
    hit_t: 0,
    sig_t: 0,
    poll_t: 0,
    draw_t: 0,
    tone: -1,
    last: 0,
    map: [0; MAP_W],
    map_col: 0,
    adv: 0,
    cnt: 0,
    rate: 0,
    rate_t: 0,
    note: b"",
    note_t: 0,
    border: 0,
    full: true,
    dirty: true,
};

fn s() -> &'static mut S {
    unsafe { &mut *core::ptr::addr_of_mut!(ST) }
}

#[no_mangle]
pub extern "C" fn app_entry(api: &Api, ev: AppEvent) -> AppResult {
    unsafe { API_PTR = api as *const Api };
    match ev {
        AppEvent::Enter => enter(api),
        AppEvent::Key { id, kind } => key(api, id, kind),
        AppEvent::Tick { .. } => tick(api),
        AppEvent::Draw => draw(api),
        AppEvent::Leave => {
            quiet(api);
            AppResult::Continue
        }
    }
}

fn now(api: &Api) -> u32 {
    (api.uptime_100us)()
}

fn wait(api: &Api, units: u32) {
    let t0 = now(api);
    while now(api).wrapping_sub(t0) < units {}
}

fn rssi(api: &Api) -> i32 {
    (api.read_rssi)() as i32 - RSSI_BASE
}

fn enter(api: &Api) -> AppResult {
    let st = s();
    st.r = Rec::load(api);
    st.mon = false;
    st.up = true;
    st.full = true;
    st.last = 0;
    // Carry on where it was, or hold on the hit picked in the list.
    st.hz = st.r.hz;
    set_band(api, st);
    if let Some((band, hz)) = take_go(api) {
        if band != st.r.band {
            st.r.set_band(band);
            set_band(api, st);
        }
        st.hz = hz;
        fit(st);
        st.hz = hz;
        (api.retune_rx)(hz, st.r.wide != 0);
        st.st = ST_HOLD;
        st.sig = false;
        open_rx(api, st);
    }
    (api.set_backlight_hold)(false);
    AppResult::Continue
}

fn quiet(api: &Api) {
    (api.set_subaudio_scan_filter)(false);
    (api.set_af_out)(false);
    (api.set_agc_fix)(-1);
    (api.set_modulation)(0);
}

/// Leaving this part: the record is kept, the receiver back to normal.
fn out(api: &Api, st: &mut S, r: AppResult) -> AppResult {
    st.r.hz = st.hz;
    st.r.store(api);
    quiet(api);
    r
}

/// The band's range; keeps the position near `st.hz`.
fn set_band(api: &Api, st: &mut S) {
    let (lo, hi) = st.r.range(api, st.r.band);
    st.lo = lo;
    st.hi = hi;
    zero_map(st);
    fit(st);
    scan_rx(api, st);
    st.st = ST_SCAN;
    st.dirty = true;
}

fn zero_map(st: &mut S) {
    for i in 0..MAP_W {
        unsafe { core::ptr::write_volatile(&mut st.map[i], 0) };
    }
}

/// Recounts the channels for the step; keeps the position near `hz`.
fn fit(st: &mut S) {
    let s3 = STEP3[st.r.step as usize];
    st.n = (st.hi - st.lo) * 3 / s3;
    let p = if st.hz > st.lo { (st.hz - st.lo) * 3 / s3 } else { 0 };
    st.pos = p.min(st.n);
    st.hz = freq(st, st.pos);
}

fn freq(st: &S, p: u32) -> u32 {
    st.lo + p * STEP3[st.r.step as usize] / 3
}

/// Receiver set up for the sweep: no audio, fixed gain.
fn scan_rx(api: &Api, st: &S) {
    (api.set_subaudio_scan_filter)(false);
    (api.set_modulation)(st.r.mode);
    (api.set_bandwidth)(st.r.wide != 0);
    (api.enter_rx)();
    (api.set_holds_rx)(false);
    (api.set_af_out)(false);
    (api.set_agc_fix)(AGC_SCAN);
}

fn advance(st: &mut S) {
    if st.up {
        st.pos = if st.pos >= st.n { 0 } else { st.pos + 1 };
    } else {
        st.pos = if st.pos == 0 { st.n } else { st.pos - 1 };
    }
    st.hz = freq(st, st.pos);
}

fn tick(api: &Api) -> AppResult {
    let st = s();
    let t = now(api);
    match st.st {
        ST_SCAN => scan(api, st, t),
        _ => {
            if t.wrapping_sub(st.poll_t) >= 500 {
                st.poll_t = t;
                listen(api, st, t);
            }
        }
    }
    if !st.note.is_empty() && t.wrapping_sub(st.note_t) >= 30_000 {
        st.note = b"";
        st.dirty = true;
    }
    if t.wrapping_sub(st.rate_t) >= 10_000 {
        st.rate_t = t;
        st.rate = st.cnt;
        st.cnt = 0;
    }
    if t.wrapping_sub(st.draw_t) >= 1500 {
        st.draw_t = t;
        st.dirty = true;
    }
    AppResult::Continue
}

fn scan(api: &Api, st: &mut S, t0: u32) {
    let th = st.r.th();
    loop {
        advance(st);
        if !st.r.locked(st.hz) {
            st.cnt += 1;
            (api.retune_rx)(st.hz, st.r.wide != 0);
            wait(api, FAST_100US);
            let mut r = rssi(api);
            // pos * 127 stays under 2^32: at most ~110 000 channels.
            let col = (st.pos * (MAP_W as u32 - 1) / st.n.max(1)) as usize;
            st.map_col = col as u8;
            let v = (r + RSSI_BASE).clamp(1, 255) as u8;
            let m = &mut st.map[col];
            *m = if v > *m { v } else { *m - (*m > 1) as u8 };
            if r >= th - NEAR {
                wait(api, SETTLE_100US);
                r = rssi(api);
                if r >= th {
                    wait(api, CONFIRM_100US);
                    r = r.min(rssi(api));
                    if r >= th {
                        st.rssi = r;
                        hit(api, st);
                        return;
                    }
                }
            }
            st.rssi = r;
        }
        // On a short band many laps fit between two frames, and the
        // frequency shown could seem to run backwards: draw at least every
        // quarter band.
        st.adv += 1;
        if st.adv > st.n / 4 {
            st.dirty = true;
            return;
        }
        if now(api).wrapping_sub(t0) >= BUDGET_100US {
            return;
        }
    }
}

fn hit(api: &Api, st: &mut S) {
    let t = now(api);
    st.st = ST_HIT;
    st.hit_t = t;
    st.sig_t = t;
    st.sig = true;
    st.tone = -1;
    st.last = st.hz;
    st.r.log_hit(st.hz, (api.utc_get)(), st.rssi);
    open_rx(api, st);
    st.dirty = true;
}

/// Receiver set up to listen: automatic gain, tone detector on.
fn open_rx(api: &Api, st: &S) {
    (api.set_agc_fix)(-1);
    (api.set_subaudio_scan_filter)(true);
    (api.set_af_out)(st.sig || st.mon);
}

fn resume(api: &Api, st: &mut S) {
    st.st = ST_SCAN;
    st.mon = false;
    st.tone = -1;
    scan_rx(api, st);
    st.dirty = true;
}

fn listen(api: &Api, st: &mut S, t: u32) {
    let r = rssi(api);
    st.rssi = r;
    let sig = r >= st.r.th() - HYST;
    if sig {
        st.sig_t = t;
        if st.st == ST_HIT {
            st.r.hit_level(st.hz, r);
        }
        let d = (api.detect_subaudio)();
        if d != -1 {
            st.tone = d;
        }
    }
    if sig != st.sig {
        st.sig = sig;
        (api.set_af_out)(sig || st.mon);
        st.dirty = true;
    }
    if st.st != ST_HIT || st.mon {
        return;
    }
    let hang = HANG_S[st.r.hang as usize] as u32 * 10_000;
    let from = if st.r.res == 0 { st.hit_t } else { st.sig_t };
    if st.r.res < 2 && t.wrapping_sub(from) >= hang {
        resume(api, st);
    }
}

fn key(api: &Api, id: u8, kind: u8) -> AppResult {
    let st = s();
    st.dirty = true;
    st.note_t = now(api);
    if kind == KIND_LONG {
        match id {
            KEY_EXIT => return out(api, st, AppResult::Exit),
            5 => st.note = save_channel(api, st.hz, st.r.mode),
            _ => {}
        }
        return AppResult::Continue;
    }
    let ud = matches!(id, KEY_UP | KEY_DOWN);
    if kind != KIND_SINGLE && !(kind == KIND_REPEAT && ud && st.st == ST_HOLD) {
        return AppResult::Continue;
    }
    st.note = b"";
    match id {
        KEY_EXIT => return out(api, st, AppResult::Exit),
        0 => return out(api, st, AppResult::Chain(SEG_SETUP)),
        7 => return out(api, st, AppResult::Chain(SEG_HITS)),
        KEY_POUND => {
            (api.save_master_vfo)(st.hz, 0);
            return out(api, st, AppResult::Exit);
        }
        KEY_MENU => {
            if st.st == ST_SCAN {
                st.st = ST_HOLD;
                st.sig = false;
                open_rx(api, st);
            } else {
                resume(api, st);
            }
        }
        KEY_UP | KEY_DOWN => {
            st.up = id == KEY_UP;
            if st.st != ST_SCAN {
                advance(st);
                (api.retune_rx)(st.hz, st.r.wide != 0);
                st.tone = -1;
                if st.st == ST_HIT {
                    st.st = ST_HOLD;
                }
            }
        }
        1 | 4 => {
            let n = NBANDS;
            st.r.set_band(if id == 1 { (st.r.band + 1) % n } else { (st.r.band + n - 1) % n });
            st.hz = 0;
            st.full = true;
            set_band(api, st);
        }
        2 => st.r.sql = (st.r.sql + 1).min(8),
        8 => st.r.sql = st.r.sql.saturating_sub(1),
        6 => {
            if st.st != ST_SCAN {
                st.mon = !st.mon;
                (api.set_af_out)(st.sig || st.mon);
            }
        }
        KEY_STAR => {
            if st.st != ST_SCAN {
                st.r.lock(st.hz);
                st.note = b"Skipped from now on";
                resume(api, st);
            }
        }
        _ => {}
    }
    AppResult::Continue
}

/// Rounded card: a 1 px border, corners cut.
fn card_frame(api: &Api, x: i16, y: i16, w: i16, h: i16, c: u16) {
    fill(api, x + 2, y, w - 4, 1, c);
    fill(api, x + 2, y + h - 1, w - 4, 1, c);
    fill(api, x, y + 2, 1, h - 4, c);
    fill(api, x + w - 1, y + 2, 1, h - 4, c);
    for (cx, cy) in [(x + 1, y + 1), (x + w - 2, y + 1), (x + 1, y + h - 2), (x + w - 2, y + h - 2)] {
        fill(api, cx, cy, 1, 1, c);
    }
}

/// An outlined chip ending at `xr`, 11 high, in the main screen's font;
/// returns its left edge. The text cell (10 high, filled) goes first so the
/// bottom edge is drawn over it, not under.
fn chip(api: &Api, xr: i16, y: i16, t: &[u8]) -> i16 {
    let w = t.len() as i16 * 6 + 4;
    let x = xr - w;
    put(api, x + 2, y + 1, t, WHITE, SURF, F6);
    fill(api, x + 1, y, w - 2, 1, CHIP);
    fill(api, x + 1, y + 10, w - 2, 1, CHIP);
    fill(api, x, y + 1, 1, 9, CHIP);
    fill(api, x + w - 1, y + 1, 1, 9, CHIP);
    x
}

/// Chip edges, the main screen's.
const CHIP: u16 = 0x4A4A;

fn draw(api: &Api) -> AppResult {
    let st = s();
    if !st.dirty && !st.full {
        return AppResult::Continue;
    }
    let full = st.full;
    if full {
        fill(api, 0, 0, W, 128, BLACK);
        title(api, b"Scanner");
        st.full = false;
    }
    st.dirty = false;
    st.adv = 0;
    // Status bar, right: skips, then what's going on.
    fill(api, 60, 0, 100, 10, BLACK);
    if st.r.nlock > 0 {
        let mut l = Buf::new();
        l.s(b"S");
        l.u(api, st.r.nlock as u32);
        put(api, 64, 1, l.t(), AMBER, BLACK, F5);
    }
    let (state, sc): (&[u8], u16) = match st.st {
        ST_SCAN => (if st.up { b"scan up" } else { b"scan down" }, SUB),
        ST_HIT => (b"RX", GREEN),
        _ => (b"paused", AMBER),
    };
    put_r(api, 158, 1, state, sc, BLACK, F5);
    draw_main(api, st, full);
    AppResult::Continue
}

fn draw_main(api: &Api, st: &mut S, full: bool) {
    let th = st.r.th();
    // The card: band and modulation, the frequency, signal and tone.
    let border = match st.st {
        ST_HIT => GREEN,
        ST_HOLD => AMBER,
        _ => ACCENT,
    };
    if full || border != st.border {
        if full {
            fill(api, 3, CARD_Y + 1, W - 6, CARD_H - 2, SURF);
            fill(api, 1, CARD_Y + 2, W - 2, CARD_H - 4, SURF);
        }
        card_frame(api, 1, CARD_Y, W - 2, CARD_H, border);
        st.border = border;
    }
    let y = CARD_Y + 4;
    let mut t = Buf::new();
    band_name(&mut t, st.r.band);
    fill(api, 4, y, 96, 8, SURF);
    put(api, 6, y, t.t(), SUB, SURF, F5);
    // Modulation and bandwidth as outlined chips, as on the main screen.
    fill(api, 100, y - 1, 56, 11, SURF);
    let x = chip(api, 155, y - 1, if st.r.wide != 0 { b"WIDE" } else { b"NAR" });
    chip(api, x - 2, y - 1, MODS[st.r.mode as usize]);

    fill(api, 4, CARD_Y + 15, W - 8, 18, SURF);
    t.n = 0;
    t.freq(api, st.hz);
    let fx = (W - t.n as i16 * 9 - 20) / 2;
    let x = put(api, fx, CARD_Y + 15, t.t(), if st.st == ST_HIT { GREEN } else { WHITE }, SURF, FQ);
    put(api, x + 3, CARD_Y + 24, b"MHz", SUB, SURF, F5);

    // Meter with the squelch mark, then dBm or the tone.
    let my = CARD_Y + CARD_H - 11;
    let lvl = |dbm: i32| ((dbm + 130).clamp(0, 80) * 90 / 80) as i16;
    let bar = lvl(st.rssi);
    let tx = lvl(th);
    fill(api, 8, my, bar, 5, if st.rssi >= th { GREEN } else { MAPC });
    fill(api, 8 + bar, my, 90 - bar, 5, DARK);
    fill(api, 8 + tx, my - 2, 1, 9, AMBER);
    fill(api, 102, my - 2, 54, 9, SURF);
    t.n = 0;
    let mut tb = [0u8; 12];
    let n = if st.st != ST_SCAN && st.tone >= 0 {
        (api.subaudio_format)(st.tone, tb.as_mut_ptr(), 12) as usize
    } else {
        0
    };
    if n > 0 {
        t.s(&tb[..n.min(12)]);
    } else {
        t.i(api, st.rssi);
        t.s(b"dBm");
    }
    put_r(api, 154, my - 1, t.t(), if n > 0 { CYAN } else { WHITE }, SURF, F5);

    // Rows: label left, value right.
    for i in 0..4 {
        t.n = 0;
        let l: &[u8] = match i {
            0 => {
                t.s(RES_TXT[st.r.res as usize]);
                if st.r.res < 2 {
                    t.ch(b' ');
                    t.u(api, HANG_S[st.r.hang as usize] as u32);
                    t.ch(b's');
                }
                b"Resume"
            }
            1 => {
                t.u(api, st.r.sql as u32 + 1);
                t.s(b"  ");
                t.i(api, th);
                t.s(b"dBm");
                b"Squelch"
            }
            2 => {
                if st.last != 0 {
                    t.freq(api, st.last);
                } else {
                    t.s(b"none yet");
                }
                b"Last hit"
            }
            _ => {
                t.s(STEP_TXT[st.r.step as usize]);
                if st.mon {
                    t.s(b"  MON");
                } else if st.st == ST_SCAN && st.rate > 0 {
                    // Scan speed, channels a second.
                    t.s(b"  ");
                    t.u(api, st.rate);
                    t.s(b"/s");
                }
                b"Step"
            }
        };
        let ry = ROWS_Y + i as i16 * 9;
        fill(api, 0, ry, W, 9, BLACK);
        put(api, 4, ry, l, SUB, BLACK, F5);
        put_r(api, 156, ry, t.t(), WHITE, BLACK, F5);
    }

    // Activity across the band this pass, the scan position marked.
    for c in 0..MAP_W {
        let v = st.map[c] as i32 - RSSI_BASE;
        let hgt = if st.map[c] == 0 { 0 } else { ((v + 130).clamp(0, 60) * MAP_H as i32 / 60) as i16 };
        let x = MAP_X + c as i16;
        fill(api, x, MAP_Y, 1, MAP_H - hgt, if c == st.map_col as usize { SUB } else { BLACK });
        if hgt > 0 {
            fill(api, x, MAP_Y + MAP_H - hgt, 1, hgt, if v >= th { AMBER } else { MAPC });
        }
    }
    let run: &[u8] = if st.st == ST_SCAN { b"stop" } else { b"scan" };
    hints(
        api,
        st.note,
        &[(b"MENU", run), (b"1/4", b"band"), (b"2/8", b"sql"), (b"0", b"setup"), (b"7", b"hits"), (b"*", b"skip"), (b"#", b"tune")],
    );
}
