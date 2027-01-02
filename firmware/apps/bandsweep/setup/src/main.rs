#![no_std]
#![no_main]

//! BAND SWEEP, part 2: setup. Every setting in a list, kept between uses.
//! Also runs first when the app starts: checks the kept record, empties
//! the hits and picks the band the radio is on, then hands to the sweep.
//!
//! Keys: UP / DOWN pick a row. On START / STOP digits type the frequency in
//! kHz (6 digits, MENU ends early, * deletes, EXIT cancels); a typed range
//! is the CUSTOM band. On a value row MENU (or #) is the next value and *
//! the one before. A TO B sweeps between the A and B frequencies; CLEAR
//! IGNORED lists every frequency again. EXIT goes back to the sweep (the
//! hits stay unless the band, range or step changed).

#[path = "../../common.rs"]
mod common;

use bf5rh_abi::{Api, AppEvent, AppResult};
use common::*;

const R_BAND: u8 = 0;
const R_START: u8 = 1;
const R_STOP: u8 = 2;
const R_AB: u8 = 3;
const R_STEP: u8 = 4;
const R_DWELL: u8 = 5;
const R_TRIG: u8 = 6;
const R_MODE: u8 = 7;
const R_SQL: u8 = 8;
const R_AUTO: u8 = 9;
const R_HANG: u8 = 10;
const R_CLEAR: u8 = 11;
const ROWS: u8 = 12;
const NAMES: [&[u8]; ROWS as usize] = [
    b"Band",
    b"Start",
    b"Stop",
    b"A to B",
    b"Step",
    b"Dwell",
    b"Trigger",
    b"Listen as",
    b"Squelch",
    b"Auto listen",
    b"Auto hang",
    b"Clear ignored",
];

const ROW_H: i16 = 13;
const TOP: i16 = 12;
const VISIBLE: u8 = 8;
const DIGITS: usize = 6;
const HINT_Y: i16 = 118;

struct State {
    r: Rec,
    /// The settings on arrival: a new range or step empties the hits.
    was: Cfg,
    sel: u8,
    top: u8,
    typing: bool,
    input: [u8; DIGITS],
    len: usize,
    /// Shown in the key bar until the next key.
    msg: &'static [u8],
    dirty: bool,
}

static mut STATE: State = State {
    r: rec0(),
    was: CFG0,
    sel: 0,
    top: 0,
    typing: false,
    input: [0; DIGITS],
    len: 0,
    msg: b"",
    dirty: true,
};

fn state() -> &'static mut State {
    unsafe { &mut *core::ptr::addr_of_mut!(STATE) }
}

#[no_mangle]
pub extern "C" fn app_entry(api: &Api, ev: AppEvent) -> AppResult {
    unsafe {
        API_PTR = api as *const Api;
    }
    let st = state();
    match ev {
        AppEvent::Enter => {
            let (what, _) = hand_in(api);
            st.r = Rec::load(api);
            if what != b'U' {
                return start(api, st);
            }
            st.was = st.r.c;
            st.typing = false;
            st.msg = b"";
            st.dirty = true;
            fill(api, 0, 0, W, 128, BLACK);
            AppResult::Continue
        }
        AppEvent::Key { id, kind } => {
            st.dirty = true;
            key(api, st, id, kind)
        }
        AppEvent::Draw if st.dirty => {
            st.dirty = false;
            draw(api, st);
            AppResult::Continue
        }
        // Switched off in here: kept as on EXIT.
        AppEvent::Leave => {
            st.r.store(api);
            tidy(api);
            AppResult::Continue
        }
        _ => AppResult::Continue,
    }
}

/// The app starting: no hits yet, and the band the radio is tuned to
/// unless the kept one holds its frequency (the narrowest band that holds
/// it: PMR446 before UHF).
fn start(api: &Api, st: &mut State) -> AppResult {
    let r = &mut st.r;
    r.n_hits = 0;
    r.sel = 0;
    r.floor = 70;
    let f = (api.get_master_freq)();
    let (lo, hi) = r.c.range();
    if !(lo..=hi).contains(&f) {
        let mut width = u32::MAX;
        for (i, b) in BANDS[..CUSTOM as usize].iter().enumerate() {
            if (b.1..=b.2).contains(&f) && b.2 - b.1 < width {
                r.c.band = i as u8;
                width = b.2 - b.1;
            }
        }
    }
    sweep(api, st)
}

fn sweep(api: &Api, st: &mut State) -> AppResult {
    st.r.store(api);
    hand_out(api, b'R', 0);
    AppResult::Chain(SEG_SWEEP)
}

fn back(api: &Api, st: &mut State) -> AppResult {
    let (c, w) = (&st.r.c, &st.was);
    if c.range() != w.range() || c.step != w.step {
        st.r.n_hits = 0;
        st.r.sel = 0;
        st.r.floor = 70;
    }
    sweep(api, st)
}

fn key(api: &Api, st: &mut State, id: u8, kind: u8) -> AppResult {
    let arrows = matches!(id, KEY_UP | KEY_DOWN);
    let value_row = !matches!(st.sel, R_START | R_STOP | R_AB | R_CLEAR);
    if kind == KIND_LONG && id == KEY_EXIT {
        return back(api, st);
    }
    if kind != KIND_SINGLE && !(kind == KIND_REPEAT && (arrows || value_row)) {
        return AppResult::Continue;
    }
    st.msg = b"";
    if st.typing {
        match id {
            0..=9 => {
                st.input[st.len] = id;
                st.len += 1;
                if st.len == DIGITS {
                    commit(st);
                }
            }
            KEY_MENU => commit(st),
            KEY_ASTERISK if st.len > 0 => st.len -= 1,
            KEY_EXIT | KEY_ASTERISK => st.typing = false,
            _ => {}
        }
        return AppResult::Continue;
    }
    match id {
        KEY_EXIT => return back(api, st),
        KEY_UP => st.sel = (st.sel + ROWS - 1) % ROWS,
        KEY_DOWN => st.sel = (st.sel + 1) % ROWS,
        0..=9 | KEY_MENU if matches!(st.sel, R_START | R_STOP) => {
            st.typing = true;
            st.len = 0;
            if id <= 9 {
                st.input[0] = id;
                st.len = 1;
            }
        }
        KEY_MENU | KEY_POUND | KEY_ASTERISK if value_row => change(st, id != KEY_ASTERISK),
        KEY_MENU if st.sel == R_AB => {
            // Between the A and B frequencies, lower first.
            let (a, b) = ((api.settings_get)(12), (api.settings_get)(13));
            let (lo, hi) = (a.min(b), a.max(b));
            if !set_range(st, lo, hi) {
                st.msg = b"A and B: same or out of range";
                return AppResult::Continue;
            }
            return back(api, st);
        }
        KEY_MENU if st.sel == R_CLEAR => {
            st.r.n_ign = 0;
            st.msg = b"Every frequency listed again";
        }
        _ => {}
    }
    // Keep the selection in view.
    if st.sel < st.top {
        st.top = st.sel;
    } else if st.sel >= st.top + VISIBLE {
        st.top = st.sel + 1 - VISIBLE;
    }
    AppResult::Continue
}

/// A value row one step on (`up`) or back, wrapping or stopping at the ends.
fn change(st: &mut State, up: bool) {
    let c = &mut st.r.c;
    let cycle = |v: u8, n: u8| if up { (v + 1) % n } else { (v + n - 1) % n };
    match st.sel {
        R_BAND => c.band = cycle(c.band, BANDS.len() as u8),
        R_STEP => c.step = cycle(c.step, STEPS_HZ.len() as u8),
        R_DWELL => c.dwell = if up { (c.dwell + 10).min(DWELL_MAX) } else { (c.dwell - 10).max(DWELL_MIN) },
        R_TRIG => c.margin = if up { (c.margin + 2).min(MARGIN_MAX) } else { (c.margin - 2).max(MARGIN_MIN) },
        R_MODE => c.modsel = cycle(c.modsel, 4),
        R_SQL => c.sql = if up { (c.sql + 1).min(9) } else { c.sql.saturating_sub(1) },
        R_AUTO => c.flags ^= AUTO,
        _ => c.hang = cycle(c.hang, HANGS.len() as u8),
    }
}

/// The CUSTOM band from `lo` to `hi`, if the receiver covers it.
fn set_range(st: &mut State, lo: u32, hi: u32) -> bool {
    if lo >= hi || lo < RX_MIN_HZ || hi > RX_MAX_HZ {
        return false;
    }
    let c = &mut st.r.c;
    c.custom_lo = lo;
    c.custom_hi = hi;
    c.band = CUSTOM;
    true
}

/// A typed START or STOP: the other end stays where the band had it.
fn commit(st: &mut State) {
    st.typing = false;
    let mut khz: u32 = 0;
    for i in 0..DIGITS {
        khz = khz * 10 + if i < st.len { st.input[i] as u32 } else { 0 };
    }
    let hz = khz * 1000;
    let (lo, hi) = st.r.c.range();
    let ok = if st.sel == R_START { set_range(st, hz, hi) } else { set_range(st, lo, hz) };
    if !ok {
        st.msg = b"16-560 MHz, start below stop";
    }
}

// --- drawing ---------------------------------------------------------------

fn draw(api: &Api, st: &State) {
    title(api, b"Band sweep setup");
    let c = &st.r.c;
    let (lo, hi) = c.range();
    let mut span = Buf::new();
    span.u(api, (hi - lo) / c.step_hz() + 1);
    span.s(b" steps");
    put(api, W - 2 - span.w(5), 1, span.t(), SUB, BLACK, F5);
    for i in 0..VISIBLE {
        let r = st.top + i;
        let y = TOP + i as i16 * ROW_H;
        let on = r == st.sel;
        let bg = if on { SEL } else { BLACK };
        fill(api, 0, y, W, ROW_H, bg);
        if on {
            fill(api, 0, y, 2, ROW_H, ACCENT);
        }
        let mut v = Buf::new();
        match r {
            R_START | R_STOP if st.typing && on => {
                for k in 0..DIGITS {
                    if k == 3 {
                        v.ch(b'.');
                    }
                    v.ch(if k < st.len { b'0' + st.input[k] } else { b'-' });
                }
            }
            R_BAND => v.s(BANDS[c.band as usize].0),
            R_START => v.freq(api, lo),
            R_STOP => v.freq(api, hi),
            R_STEP => v.s(STEP_TEXT[c.step as usize]),
            R_DWELL => {
                v.u(api, c.dwell as u32 / 10);
                v.ch(b'.');
                v.u(api, c.dwell as u32 % 10);
                v.s(b"ms");
            }
            R_TRIG => {
                v.ch(b'+');
                v.u(api, c.margin as u32);
                v.s(b"dB");
            }
            R_MODE => v.s(MOD_TEXT[c.modsel as usize]),
            R_SQL if c.sql == 0 => v.s(b"OFF"),
            R_SQL => {
                v.u(api, c.sql as u32);
                v.s(b"  ");
                v.dbm(api, (sql_raw(c.sql)) as u8);
            }
            R_AUTO => v.s(if c.on(AUTO) { b"ON" } else { b"OFF" }),
            R_HANG => {
                v.u(api, HANGS[c.hang as usize] as u32);
                v.s(b"s");
            }
            R_CLEAR => {
                v.u(api, st.r.n_ign as u32);
                v.s(b" ignored");
            }
            _ => v.s(b">"),
        }
        let action = matches!(r, R_AB | R_CLEAR);
        put(api, 6, y + 2, NAMES[r as usize], if action { CYAN } else { WHITE }, bg, F6);
        let vc = if st.typing && on { AMBER } else if on { WHITE } else { SUB };
        put(api, W - 5 - v.w(6), y + 2, v.t(), vc, bg, F6);
    }
    // Scroll bar.
    let h = (VISIBLE as i16 * ROW_H) * VISIBLE as i16 / ROWS as i16;
    let y = TOP + (VISIBLE as i16 * ROW_H - h) * st.top as i16 / (ROWS - VISIBLE) as i16;
    fill(api, W - 2, TOP, 2, VISIBLE as i16 * ROW_H, DIM);
    fill(api, W - 2, y, 2, h, ACCENT);
    let items: &[(&[u8], &[u8])] = if st.typing {
        &[(b"MENU", b"ok"), (b"*", b"del"), (b"EXIT", b"cancel")]
    } else if matches!(st.sel, R_START | R_STOP) {
        &[(b"0-9", b"type kHz"), (b"EXIT", b"sweep")]
    } else if matches!(st.sel, R_AB | R_CLEAR) {
        &[(b"MENU", b"do it"), (b"EXIT", b"sweep")]
    } else {
        &[(b"MENU", b"next"), (b"*", b"back"), (b"EXIT", b"sweep")]
    };
    hints(api, HINT_Y, st.msg, items);
}
