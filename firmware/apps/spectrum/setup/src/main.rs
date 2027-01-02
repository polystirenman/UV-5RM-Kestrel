#![no_std]
#![no_main]

//! SPECTRUM, part 2: setup. A list of the sweep's settings, then quick
//! ranges and band presets.
//!
//! Keys: UP / DOWN pick a row. On START / STOP digits type the frequency in
//! kHz (6 digits, MENU ends early, EXIT cancels, * deletes). On STEP / MODE
//! / BW / SQL, MENU (or #) is the next value and * the one before. On a
//! range or preset row MENU sets it and goes back to the sweep. EXIT goes
//! back to the sweep with the settings.

#[path = "../../common.rs"]
mod common;

use bf5rh_abi::{Api, AppEvent, AppResult};
use common::*;

const R_START: u8 = 0;
const R_STOP: u8 = 1;
const R_STEP: u8 = 2;
const R_MODE: u8 = 3;
const R_BW: u8 = 4;
const R_SQL: u8 = 5;
const R_CLEAR: u8 = 6;
const R_VFO: u8 = 7;
const R_RANGE: u8 = 8;
const R_AB: u8 = 9;
const R_PRESET: u8 = 10;

/// Name, start and stop (kHz), step index, mode, wide.
const PRESETS: [(&[u8], u32, u32, u8, u8, u8); 7] = [
    (b"2M", 144_000, 146_000, 6, 0, 1),
    (b"70cm", 430_000, 440_000, 8, 0, 1),
    (b"PMR446", 446_000, 446_200, 6, 0, 0),
    (b"Airband", 118_000, 137_000, 8, 1, 1),
    (b"Marine", 156_000, 162_050, 8, 0, 1),
    (b"CB 27", 26_965, 27_405, 5, 0, 1),
    (b"FM bcast", 87_500, 108_000, 10, 0, 1),
];
const ROWS: u8 = R_PRESET + PRESETS.len() as u8;
const NAMES: [&[u8]; 10] = [b"Start", b"Stop", b"Step", b"Mode", b"BW", b"SQL", b"Clear hidden", b"Around VFO", b"Mode range", b"A to B"];

const ROW_H: i16 = 13;
const TOP: i16 = 12;
const VISIBLE: u8 = 8;
const DIGITS: usize = 6;

struct State {
    c: Cfg,
    sv: Saved,
    sel: u8,
    top: u8,
    typing: bool,
    input: [u8; DIGITS],
    len: usize,
    /// Shown in the hint bar until the next key.
    msg: &'static [u8],
    dirty: bool,
}

static mut STATE: State = State {
    sv: SAVED0,
    c: Cfg { start_hz: 0, stop_hz: 0, sql_dbm: -100, step: 8, modulation: 0, bw_wide: 1, flags: 0, _pad: [0; 2] },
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
            st.sv = Saved::load(api);
            let mut p = [(0, 0); MAX_PEAKS];
            match hand_in(api, &mut p) {
                Some((c, _)) => st.c = c,
                // SPECTRUM starting: where to sweep, then straight on.
                None => {
                    hand_out_hid(api, &start_cfg(api, &st.sv), &st.sv);
                    return AppResult::Chain(SEG_SWEEP);
                }
            }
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
            st.c.fit();
            st.sv.store(api, &st.c);
            AppResult::Continue
        }
        _ => AppResult::Continue,
    }
}

fn back(api: &Api, st: &mut State) -> AppResult {
    st.c.fit();
    hand_out_hid(api, &st.c, &st.sv);
    AppResult::Chain(SEG_SWEEP)
}

fn key(api: &Api, st: &mut State, id: u8, kind: u8) -> AppResult {
    let arrows = matches!(id, KEY_UP | KEY_DOWN);
    let value_row = matches!(st.sel, R_STEP..=R_SQL);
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
    let fwd = matches!(id, KEY_MENU | KEY_POUND);
    match id {
        KEY_EXIT => return back(api, st),
        KEY_UP => st.sel = (st.sel + ROWS - 1) % ROWS,
        KEY_DOWN => st.sel = (st.sel + 1) % ROWS,
        0..=9 | KEY_MENU if st.sel <= R_STOP => {
            st.typing = true;
            st.len = 0;
            if id <= 9 {
                st.input[0] = id;
                st.len = 1;
            }
        }
        KEY_MENU | KEY_POUND | KEY_ASTERISK if value_row => change(st, fwd),
        KEY_MENU => return pick(api, st),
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

fn change(st: &mut State, up: bool) {
    let c = &mut st.c;
    match st.sel {
        R_STEP => {
            let n = STEPS_HZ.len() as u8;
            c.step = if up { (c.step + 1) % n } else { (c.step + n - 1) % n };
            // A step too fine for the range narrows it around its centre.
            let max_span = (MAX_STEPS - 1) * c.step_hz();
            if c.stop_hz - c.start_hz > max_span {
                let centre = c.start_hz / 2 + c.stop_hz / 2;
                c.start_hz = centre - max_span / 2;
                c.stop_hz = c.start_hz + max_span;
            }
        }
        R_MODE => {
            c.modulation = (c.modulation + if up { 1 } else { 2 }) % 3;
            // SSB wants the narrow filter; FM and AM go back to wide.
            c.bw_wide = (c.modulation != 2) as u8;
        }
        R_BW => c.bw_wide ^= 1,
        _ => {
            let d = if up { 2 } else { -2 };
            c.sql_dbm = (c.sql_dbm + d).clamp(SQL_MIN, SQL_MAX);
        }
    }
}

/// A range or preset row: set it and sweep.
fn pick(api: &Api, st: &mut State) -> AppResult {
    let c = &mut st.c;
    if st.sel == R_CLEAR {
        st.sv.n = 0;
        st.sv.store(api, c);
        st.msg = b"All shown again";
        return AppResult::Continue;
    }
    if st.sel == R_VFO {
        // 64 steps around the radio's frequency.
        let half = 32 * c.step_hz();
        c.start_hz = (api.get_master_freq)().saturating_sub(half);
        c.stop_hz = c.start_hz + 2 * half;
    } else if st.sel == R_RANGE || st.sel == R_AB {
        // The MODE screen's custom range, or between the A and B frequencies.
        let k = if st.sel == R_RANGE { 9 } else { 12 };
        let (a, b) = ((api.settings_get)(k), (api.settings_get)(k + 1));
        let (lo, hi) = (a.min(b), a.max(b));
        if hi <= lo || lo == 0 {
            st.msg = if k == 9 { b"No custom range on" } else { b"A and B are the same" };
            return AppResult::Continue;
        }
        c.start_hz = lo;
        c.stop_hz = hi;
    } else {
        let (_, a, b, step, m, w) = PRESETS[(st.sel - R_PRESET) as usize];
        c.start_hz = a * 1000;
        c.stop_hz = b * 1000;
        c.step = step;
        c.modulation = m;
        c.bw_wide = w;
    }
    back(api, st)
}

fn commit(st: &mut State) {
    st.typing = false;
    let mut khz: u32 = 0;
    for i in 0..DIGITS {
        khz = khz * 10 + if i < st.len { st.input[i] as u32 } else { 0 };
    }
    let hz = khz * 1000;
    let c = &mut st.c;
    if hz < 10_000_000 {
        st.msg = b"Below 10 MHz";
        return;
    }
    if st.sel == R_START {
        c.start_hz = hz;
        if hz >= c.stop_hz {
            c.stop_hz = hz + 64 * c.step_hz();
        }
    } else {
        c.stop_hz = hz;
        if hz <= c.start_hz {
            c.start_hz = hz.saturating_sub(64 * c.step_hz());
        }
    }
    c.fit();
}

// --- drawing ---------------------------------------------------------------

fn draw(api: &Api, st: &State) {
    title(api, b"Spectrum setup");
    let c = &st.c;
    let mut span = Buf::new();
    span.u(api, c.steps());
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
        if r >= ROWS {
            continue;
        }
        let mut v = Buf::new();
        let name: &[u8] = if r < R_PRESET { NAMES[r as usize] } else { PRESETS[(r - R_PRESET) as usize].0 };
        let action = r > R_SQL;
        match r {
            R_START | R_STOP if st.typing && on => {
                for k in 0..DIGITS {
                    if k == 3 {
                        v.ch(b'.');
                    }
                    v.ch(if k < st.len { b'0' + st.input[k] } else { b'-' });
                }
            }
            R_START => v.freq(api, c.start_hz),
            R_STOP => v.freq(api, c.stop_hz),
            R_STEP => v.step(api, c.step_hz()),
            R_MODE => v.s(MODS[c.modulation as usize]),
            R_BW => v.s(if c.bw_wide != 0 { b"Wide" } else { b"Narrow" }),
            R_SQL => v.dbm(api, c.sql_dbm as i32),
            R_CLEAR => {
                v.u(api, st.sv.n as u32);
                v.s(b" HID");
            }
            R_VFO | R_RANGE | R_AB => v.s(b">"),
            _ => {
                let p = PRESETS[(r - R_PRESET) as usize];
                v.u(api, p.1 / 1000);
                v.ch(b'-');
                v.u(api, p.2 / 1000);
            }
        }
        let fg = if action { CYAN } else { WHITE };
        put(api, 6, y + 2, name, fg, bg, F6);
        let vc = if st.typing && on { AMBER } else if on { WHITE } else { SUB };
        put(api, W - 4 - v.w(6), y + 2, v.t(), vc, bg, F6);
    }
    // Scroll bar.
    let h = (VISIBLE as i16 * ROW_H) * VISIBLE as i16 / ROWS as i16;
    let y = TOP + (VISIBLE as i16 * ROW_H - h) * st.top as i16 / (ROWS - VISIBLE) as i16;
    fill(api, W - 2, TOP, 2, VISIBLE as i16 * ROW_H, DIM);
    fill(api, W - 2, y, 2, h, ACCENT);
    if !st.msg.is_empty() {
        fill(api, 0, HINT_Y, W, 128 - HINT_Y, HINT_BG);
        put(api, 4, HINT_Y + 2, st.msg, AMBER, HINT_BG, F5);
    } else if st.typing {
        hints(api, &[(b"MENU", b"ok"), (b"*", b"del"), (b"EXIT", b"cancel")]);
    } else if st.sel <= R_STOP {
        hints(api, &[(b"0-9", b"type kHz"), (b"EXIT", b"sweep")]);
    } else if st.sel <= R_SQL {
        hints(api, &[(b"MENU", b"next"), (b"*", b"back"), (b"EXIT", b"sweep")]);
    } else {
        hints(api, &[(b"MENU", b"sweep it"), (b"EXIT", b"back")]);
    }
}
