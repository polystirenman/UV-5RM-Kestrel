#![no_std]
#![no_main]

//! LOCATOR, editor: set TO or MY (the main screen says which, through the
//! handoff buffer) as a Maidenhead square or as latitude / longitude.
//!
//! Keys:
//! - # switch GRID / LAT/LON
//! - GRID: letters by multi-tap on 2-9 (2 ABC ... 9 WXYZ, the same key again
//!   for the next letter), 1 next place, digits where the square has digits,
//!   UP / DOWN change the character under the cursor
//! - LAT/LON: 0-9 type the digits, UP / DOWN switch N/S or E/W
//! - * delete back, hold * clear (MY cleared follows SETTINGS LAT/LON again)
//! - MENU save, EXIT back without saving

#[path = "../../common.rs"]
mod common;

use bf5rh_abi::{Api, AppEvent, AppResult};
use common::*;

const TAP_100US: u32 = 12_000;
const GROUPS: [&[u8]; 8] = [b"ABC", b"DEF", b"GHI", b"JKL", b"MNO", b"PQRS", b"TUV", b"WXYZ"];
/// Lat DD.dddd then lon DDD.dddd, digit by digit; 10 = empty.
const NDIG: usize = 13;
const NONE: u8 = 10;

struct S {
    rec: Rec,
    k: usize,
    ll: bool,
    sq: [u8; 6],
    pos: usize,
    tap_key: u8,
    tap_t: u32,
    dig: [u8; NDIG],
    south: bool,
    west: bool,
    cur: usize,
    note: &'static [u8],
    full: bool,
    dirty: bool,
}

static mut ST: S = S {
    rec: EMPTY,
    k: 0,
    ll: false,
    sq: [0; 6],
    pos: 0,
    tap_key: 0,
    tap_t: 0,
    dig: [NONE; NDIG],
    south: false,
    west: false,
    cur: 0,
    note: b"",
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
        AppEvent::Leave => AppResult::Continue,
    }
}

fn now(api: &Api) -> u32 {
    (api.uptime_100us)()
}

fn max_letter(i: usize) -> u8 {
    if i < 2 { b'R' } else { b'X' }
}

fn is_digit_place(i: usize) -> bool {
    i == 2 || i == 3
}

/// Length of a whole square (4 or 6), else 0.
fn whole(l: &[u8; 6]) -> usize {
    if l[..4].contains(&0) {
        0
    } else if l[4] != 0 && l[5] != 0 {
        6
    } else if l[4] == 0 && l[5] == 0 {
        4
    } else {
        0
    }
}

fn enter(api: &Api) -> AppResult {
    let st = s();
    let mut h = [0u8; 1];
    (api.handoff_read)(h.as_mut_ptr(), 1);
    st.k = (h[0] & 1) as usize;
    st.rec = load(api);
    if st.rec.my_auto {
        st.rec.pos[MY] = settings_pos(api);
        st.rec.len[MY] = 0;
    }
    // Start the way it was set: typed as lat/lon, or a square.
    let (lat, lon) = st.rec.pos[st.k];
    st.sq = [0; 6];
    st.dig = [NONE; NDIG];
    st.south = false;
    st.west = false;
    st.ll = false;
    if lat != NOT_SET {
        let n = if st.rec.len[st.k] == 4 { 4 } else { 6 };
        st.sq[..n].copy_from_slice(&to_square(lat, lon)[..n]);
        st.ll = st.rec.len[st.k] == 0;
        st.south = lat < 0;
        st.west = lon < 0;
        put_digits(&mut st.dig[..6], (lat.unsigned_abs() + 5) / 10);
        put_digits(&mut st.dig[6..], (lon.unsigned_abs() + 5) / 10);
    }
    st.pos = 0;
    st.cur = 0;
    st.tap_key = 0;
    st.note = b"";
    st.full = true;
    AppResult::Continue
}

/// `v` (1e-4 degrees) into whole digits, last four the fraction.
fn put_digits(d: &mut [u8], mut v: u32) {
    for i in (0..d.len()).rev() {
        d[i] = (v % 10) as u8;
        v /= 10;
    }
}

fn digits_value(d: &[u8]) -> Option<i32> {
    let mut v: i32 = 0;
    for &c in d {
        if c == NONE {
            return None;
        }
        v = v * 10 + c as i32;
    }
    Some(v * 10)
}

fn back(api: &Api, k: usize) -> AppResult {
    (api.handoff_write)([k as u8].as_ptr(), 1);
    AppResult::Chain(SEG_VIEW)
}

fn save(api: &Api, st: &mut S) -> AppResult {
    let k = st.k;
    let empty = if st.ll { st.dig.iter().all(|&c| c == NONE) } else { st.sq == [0; 6] };
    if empty {
        // Nothing: MY goes back to SETTINGS LAT/LON, TO to unset.
        if k == MY {
            st.rec.my_auto = true;
        } else {
            st.rec.pos[TO] = (NOT_SET, NOT_SET);
        }
    } else {
        let p = if st.ll {
            match (digits_value(&st.dig[..6]), digits_value(&st.dig[6..])) {
                (Some(a), Some(o)) => {
                    if a > 9_000_000 || o > 18_000_000 {
                        st.note = b"Out of range";
                        st.dirty = true;
                        return AppResult::Continue;
                    }
                    Some((if st.south { -a } else { a }, if st.west { -o } else { o }, 0))
                }
                _ => None,
            }
        } else {
            let n = whole(&st.sq);
            (n > 0).then(|| {
                let (a, o) = centre(&st.sq, n);
                (a, o, n as u8)
            })
        };
        let Some((a, o, n)) = p else {
            st.note = b"Not complete yet";
            st.dirty = true;
            return AppResult::Continue;
        };
        st.rec.pos[k] = (a, o);
        st.rec.len[k] = n;
        if k == MY {
            st.rec.my_auto = false;
        }
    }
    store(api, &st.rec);
    back(api, k)
}

fn tick(api: &Api) -> AppResult {
    let st = s();
    // A letter left alone for a moment is taken; the cursor moves on.
    if st.tap_key != 0 && now(api).wrapping_sub(st.tap_t) >= TAP_100US {
        st.tap_key = 0;
        st.pos = (st.pos + 1).min(6);
        st.dirty = true;
    }
    AppResult::Continue
}

fn key(api: &Api, id: u8, kind: u8) -> AppResult {
    let st = s();
    let single = kind == KIND_SINGLE;
    st.note = b"";
    st.dirty = true;
    match id {
        KEY_EXIT if single => return back(api, st.k),
        KEY_MENU if single => return save(api, st),
        KEY_POUND if single => {
            st.ll = !st.ll;
            st.tap_key = 0;
            st.full = true;
        }
        KEY_STAR if kind == KIND_LONG => {
            st.sq = [0; 6];
            st.dig = [NONE; NDIG];
            st.pos = 0;
            st.cur = 0;
            st.tap_key = 0;
        }
        KEY_STAR if single => {
            st.tap_key = 0;
            if st.ll {
                if st.cur > 0 && (st.cur == NDIG || st.dig[st.cur] == NONE) {
                    st.cur -= 1;
                }
                if st.cur < NDIG {
                    st.dig[st.cur] = NONE;
                }
            } else {
                if st.pos > 0 && (st.pos == 6 || st.sq[st.pos] == 0) {
                    st.pos -= 1;
                }
                if st.pos < 6 {
                    st.sq[st.pos] = 0;
                }
            }
        }
        KEY_UP | KEY_DOWN if single || kind == KIND_REPEAT => {
            if st.ll {
                if st.cur < 6 {
                    st.south = !st.south;
                } else {
                    st.west = !st.west;
                }
            } else {
                step_char(st, id == KEY_UP);
            }
        }
        0..=9 if single => {
            if st.ll {
                if st.cur >= NDIG {
                    st.cur = 0;
                }
                st.dig[st.cur] = id;
                st.cur += 1;
            } else {
                type_key(api, st, id);
            }
        }
        _ => {}
    }
    AppResult::Continue
}

fn step_char(st: &mut S, up: bool) {
    st.tap_key = 0;
    let p = st.pos.min(5);
    st.pos = p;
    let (lo, hi) = if is_digit_place(p) { (b'0', b'9') } else { (b'A', max_letter(p)) };
    let c = st.sq[p];
    st.sq[p] = if c == 0 {
        if up { lo } else { hi }
    } else if up {
        if c >= hi { lo } else { c + 1 }
    } else if c <= lo {
        hi
    } else {
        c - 1
    };
}

/// Digits go in as they are where the square has digits; elsewhere 2-9
/// are multi-tap letters and 1 moves on.
fn type_key(api: &Api, st: &mut S, k: u8) {
    let t = now(api);
    let again = st.tap_key == k && st.pos < 6 && t.wrapping_sub(st.tap_t) < TAP_100US;
    if !again && st.tap_key != 0 {
        st.pos = (st.pos + 1).min(6);
    }
    st.tap_key = 0;
    if st.pos >= 6 {
        st.pos = 0;
    }
    let p = st.pos;
    if is_digit_place(p) {
        st.sq[p] = b'0' + k;
        st.pos += 1;
    } else if k == 1 {
        st.pos += 1;
    } else if k >= 2 {
        let g = GROUPS[k as usize - 2];
        let cur = st.sq[p];
        let at = if again { g.iter().position(|&c| c == cur) } else { None };
        // The next letter of the group that this place allows.
        let mut i = at.map_or(0, |i| i + 1);
        let mut n = 0;
        while n < g.len() && g[i % g.len()] > max_letter(p) {
            i += 1;
            n += 1;
        }
        if n == g.len() {
            return;
        }
        st.sq[p] = g[i % g.len()];
        st.tap_key = k;
        st.tap_t = t;
    }
}

// --- drawing ---------------------------------------------------------------

fn draw(api: &Api) -> AppResult {
    let st = s();
    if !st.dirty && !st.full {
        return AppResult::Continue;
    }
    if st.full {
        title(api, if st.k == TO { b"Edit to" } else { b"Edit my" });
        // Tabs: the way being typed is filled.
        for (on, x, t) in [(!st.ll, 94i16, b"Grid" as &[u8]), (st.ll, 120, b"Lat/lon")] {
            let w = t.len() as i16 * 5 + 4;
            fill(api, x, 1, w, 8, if on { ACCENT } else { BLACK });
            put(api, x + 2, 1, t, if on { WHITE } else { SUB }, if on { ACCENT } else { BLACK }, F5);
        }
        if st.ll {
            hints(api, &[(b"0-9", b"type"), (b"^v", b"N/S E/W"), (b"*", b"del"), (b"#", b"Grid"), (b"MENU", b"save"), (b"EXIT", b"")]);
        } else {
            hints(api, &[(b"2-9", b"ABC"), (b"1", b"next"), (b"^v", b"char"), (b"*", b"del"), (b"#", b"Lat/lon"), (b"MENU", b"save")]);
        }
    }
    fill(api, 0, 14, W, HINT_Y - 14, BLACK);
    if st.ll {
        draw_ll(api, st);
    } else {
        draw_grid(api, st);
    }
    if !st.note.is_empty() {
        put(api, 4, 98, st.note, RED, BLACK, F6);
    }
    st.full = false;
    st.dirty = false;
    AppResult::Continue
}

fn draw_grid(api: &Api, st: &S) {
    card(api, 18, 22, 124, 34, ACCENT);
    for i in 0..6 {
        let c = st.sq[i];
        let x = 30 + i as i16 * 17;
        let pending = st.tap_key != 0 && i == st.pos;
        let fg = if c == 0 { DIM } else if pending { AMBER } else { CYAN };
        put(api, x, 29, &[if c == 0 { b'-' } else { c }], fg, CARD, F9);
        if i == st.pos {
            fill(api, x, 49, 9, 2, CYAN);
        }
    }
    let n = whole(&st.sq);
    if n > 0 {
        // What the square stands for: its middle.
        let (lat, lon) = centre(&st.sq, n);
        put(api, 4, 64, b"Middle of the square", SUB, BLACK, F5);
        let mut b = Buf::new();
        b.deg(lat, true);
        b.ch(b' ');
        b.deg(lon, false);
        put(api, 4, 76, b.t(), WHITE, BLACK, F6);
    } else {
        put(api, 4, 64, b"4 or 6 places, e.g. AB12CD", SUB, BLACK, F5);
    }
}

fn draw_ll(api: &Api, st: &S) {
    for (row, from, n, label) in [(0i16, 0usize, 2usize, b"Lat"), (1, 6, 3, b"Lon")] {
        let y = 20 + row * 30;
        let active = (st.cur >= from && st.cur < from + 4 + n) || (row == 1 && st.cur >= NDIG);
        card(api, 2, y, 156, 26, if active { ACCENT } else { HAIR });
        put(api, 8, y + 9, label, SUB, CARD, F5);
        let mut x = 34;
        for i in 0..4 + n {
            if i == n {
                put(api, x, y + 4, b".", WHITE, CARD, F9);
                x += 9;
            }
            let c = st.dig[from + i];
            put(api, x, y + 4, &[if c == NONE { b'-' } else { b'0' + c }], if c == NONE { DIM } else { CYAN }, CARD, F9);
            if st.cur == from + i {
                fill(api, x, y + 22, 9, 2, CYAN);
            }
            x += 9;
        }
        let h = match (row, st.south, st.west) {
            (0, false, _) => b"N",
            (0, true, _) => b"S",
            (_, _, false) => b"E",
            _ => b"W",
        };
        put(api, x + 8, y + 4, h, AMBER, CARD, F9);
    }
    // The square it falls in.
    if let (Some(a), Some(o)) = (digits_value(&st.dig[..6]), digits_value(&st.dig[6..])) {
        if a <= 9_000_000 && o <= 18_000_000 {
            let sq = to_square(if st.south { -a } else { a }, if st.west { -o } else { o });
            let x = put(api, 4, 84, b"Square ", SUB, BLACK, F6);
            put(api, x, 84, &sq, WHITE, BLACK, F6);
        }
    }
}
