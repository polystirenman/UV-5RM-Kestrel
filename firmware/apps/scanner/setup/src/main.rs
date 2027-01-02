#![no_std]
#![no_main]

//! SCANNER, part 2: setup. One list: the band and how it is scanned, the
//! user's own bands MY 1..4, and clearing the skips and hits.
//!
//! Keys: UP / DOWN pick a row. On a value row MENU (or #) is the next value,
//! * the one before (held too). On MY 1..4 digits type the start and stop in
//! kHz (12 digits, MENU ends early, * deletes, EXIT cancels), MENU scans it.
//! EXIT goes back to the scan with the settings.

#[path = "../../common.rs"]
mod common;

use bf5rh_abi::{Api, AppEvent, AppResult};
use common::*;

const R_BAND: u8 = 0;
const R_STEP: u8 = 1;
const R_MODE: u8 = 2;
const R_BW: u8 = 3;
const R_SQL: u8 = 4;
const R_RES: u8 = 5;
const R_HANG: u8 = 6;
const R_MY: u8 = 7;
const R_SKIPS: u8 = R_MY + NMY as u8;
const R_HITS: u8 = R_SKIPS + 1;
const ROWS: u8 = R_HITS + 1;
const NAMES: [&[u8]; 7] = [b"Band", b"Step", b"Mode", b"BW", b"Squelch", b"Resume", b"Hang time"];

const TOP: i16 = 13;
const ROW_H: i16 = 12;
const VISIBLE: u8 = 8;
const DIGITS: usize = 12;

struct S {
    r: Rec,
    sel: u8,
    top: u8,
    typing: bool,
    input: [u8; DIGITS],
    len: usize,
    note: &'static [u8],
    dirty: bool,
}

static mut ST: S = S {
    r: REC0,
    sel: 0,
    top: 0,
    typing: false,
    input: [0; DIGITS],
    len: 0,
    note: b"",
    dirty: true,
};

fn s() -> &'static mut S {
    unsafe { &mut *core::ptr::addr_of_mut!(ST) }
}

#[no_mangle]
pub extern "C" fn app_entry(api: &Api, ev: AppEvent) -> AppResult {
    unsafe { API_PTR = api as *const Api };
    let st = s();
    match ev {
        AppEvent::Enter => {
            st.r = Rec::load(api);
            st.typing = false;
            st.note = b"";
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
        // Closed by the side key or the power switch: kept as on EXIT.
        AppEvent::Leave => {
            st.r.store(api);
            AppResult::Continue
        }
        _ => AppResult::Continue,
    }
}

fn back(api: &Api, st: &mut S) -> AppResult {
    st.r.store(api);
    AppResult::Chain(SEG_SCAN)
}

fn key(api: &Api, st: &mut S, id: u8, kind: u8) -> AppResult {
    let value_row = st.sel < R_MY;
    let my = st.sel >= R_MY && st.sel < R_SKIPS;
    if kind == KIND_LONG && id == KEY_EXIT {
        return back(api, st);
    }
    let arrows = matches!(id, KEY_UP | KEY_DOWN);
    if kind != KIND_SINGLE && !(kind == KIND_REPEAT && (arrows || value_row)) {
        return AppResult::Continue;
    }
    st.note = b"";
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
            KEY_STAR if st.len > 0 => st.len -= 1,
            KEY_EXIT | KEY_STAR => st.typing = false,
            _ => {}
        }
        return AppResult::Continue;
    }
    match id {
        KEY_EXIT => return back(api, st),
        KEY_UP => st.sel = (st.sel + ROWS - 1) % ROWS,
        KEY_DOWN => st.sel = (st.sel + 1) % ROWS,
        KEY_MENU | KEY_POUND | KEY_STAR if value_row => change(st, id != KEY_STAR),
        0..=9 if my => {
            st.typing = true;
            st.input[0] = id;
            st.len = 1;
        }
        KEY_MENU if my => {
            let i = st.sel - R_MY;
            if st.r.my[i as usize].1 == 0 {
                st.note = b"Type its range first";
            } else {
                st.r.set_band(MY0 + i);
                st.r.hz = 0;
                return back(api, st);
            }
        }
        KEY_MENU if st.sel == R_SKIPS => {
            st.r.nlock = 0;
            st.r.lock_at = 0;
            st.note = b"Skips cleared";
        }
        KEY_MENU if st.sel == R_HITS => {
            st.r.nlog = 0;
            st.note = b"Hits cleared";
        }
        _ => {}
    }
    if st.sel < st.top {
        st.top = st.sel;
    } else if st.sel >= st.top + VISIBLE {
        st.top = st.sel + 1 - VISIBLE;
    }
    AppResult::Continue
}

fn cycle(v: u8, n: u8, up: bool) -> u8 {
    if up { (v + 1) % n } else { (v + n - 1) % n }
}

fn change(st: &mut S, up: bool) {
    let r = &mut st.r;
    match st.sel {
        R_BAND => {
            r.set_band(cycle(r.band, NBANDS, up));
            r.hz = 0;
        }
        R_STEP => r.step = cycle(r.step, STEP3.len() as u8, up),
        R_MODE => {
            r.mode = cycle(r.mode, 3, up);
            // SSB wants the narrow filter.
            if r.mode == 2 {
                r.wide = 0;
            }
        }
        R_BW => r.wide ^= 1,
        R_SQL => r.sql = cycle(r.sql, 9, up),
        R_RES => r.res = cycle(r.res, 3, up),
        _ => r.hang = cycle(r.hang, 4, up),
    }
}

/// 12 digits: start and stop in kHz. Unfilled digits count as 0.
fn commit(st: &mut S) {
    st.typing = false;
    let mut v = [0u32; 2];
    for i in 0..DIGITS {
        let d = if i < st.len { st.input[i] as u32 } else { 0 };
        v[i / 6] = v[i / 6] * 10 + d;
    }
    let (lo, hi) = (v[0] * 1000, v[1] * 1000);
    if lo < 18_000_000 || hi > 660_000_000 || hi <= lo {
        st.note = b"Range not valid";
        return;
    }
    st.r.my[(st.sel - R_MY) as usize] = (lo, hi);
    st.note = b"MENU scans it";
}

fn draw(api: &Api, st: &S) {
    title(api, b"Scanner setup");
    let r = &st.r;
    for i in 0..VISIBLE {
        let k = st.top + i;
        let y = TOP + i as i16 * ROW_H;
        if k >= ROWS {
            fill(api, 0, y, W, ROW_H, BLACK);
            continue;
        }
        let on = k == st.sel;
        let mut v = Buf::new();
        let mut name = Buf::new();
        let mut lc = WHITE;
        match k {
            R_BAND => band_name(&mut v, r.band),
            R_STEP => v.s(STEP_TXT[r.step as usize]),
            R_MODE => v.s(MODS[r.mode as usize]),
            R_BW => v.s(if r.wide != 0 { b"Wide" } else { b"Narrow" }),
            R_SQL => {
                v.u(api, r.sql as u32 + 1);
                v.s(b"  ");
                v.i(api, r.th());
                v.s(b"dBm");
            }
            R_RES => v.s(RES_TXT[r.res as usize]),
            R_HANG => {
                v.u(api, HANG_S[r.hang as usize] as u32);
                v.ch(b's');
            }
            R_SKIPS => {
                v.u(api, r.nlock as u32);
                lc = CYAN;
                name.s(b"Clear skips");
            }
            R_HITS => {
                v.u(api, r.nlog as u32);
                lc = CYAN;
                name.s(b"Clear hits");
            }
            _ => {
                let m = (k - R_MY) as usize;
                band_name(&mut name, MY0 + m as u8);
                lc = CYAN;
                if on && st.typing {
                    for d in 0..DIGITS {
                        if d == 3 || d == 9 {
                            v.ch(b'.');
                        }
                        if d == 6 {
                            v.ch(b'-');
                        }
                        v.ch(if d < st.len { b'0' + st.input[d] } else { b'_' });
                    }
                } else if r.my[m].1 == 0 {
                    v.s(b"not set");
                } else {
                    v.mhz(api, r.my[m].0);
                    v.ch(b'-');
                    v.mhz(api, r.my[m].1);
                }
            }
        }
        if k < R_MY {
            name.s(NAMES[k as usize]);
        }
        let vc = if on && st.typing { AMBER } else if on { WHITE } else { SUB };
        // Long values (MY ranges) in the small font.
        if v.n > 13 {
            let bg = if on { SEL } else { BLACK };
            row(api, y, ROW_H, on, name.t(), lc, b"", vc);
            put_r(api, 156, y + 2, v.t(), vc, bg, F5);
        } else {
            row(api, y, ROW_H, on, name.t(), lc, v.t(), vc);
        }
    }
    let note = st.note;
    if st.typing {
        hints(api, note, &[(b"0-9", b"start,stop kHz"), (b"MENU", b"ok"), (b"*", b"del")]);
    } else if st.sel < R_MY {
        hints(api, note, &[(b"MENU", b"next"), (b"*", b"back"), (b"EXIT", b"scan")]);
    } else if st.sel < R_SKIPS {
        hints(api, note, &[(b"0-9", b"type range"), (b"MENU", b"scan it"), (b"EXIT", b"back")]);
    } else {
        hints(api, note, &[(b"MENU", b"clear"), (b"EXIT", b"scan")]);
    }
}
