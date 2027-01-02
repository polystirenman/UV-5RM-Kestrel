#![no_std]
#![no_main]

//! SCANNER, part 3: the recent hits and the skipped frequencies, two pages
//! (# switches).
//!
//! HITS, newest first, with how often and when (local time once the clock
//! is set, else how long ago): MENU goes there and holds, 5 saves it to a
//! channel, * skips it from now on.
//! SKIPS: MENU or * shows the picked one again, hold * clears them all.
//! EXIT goes back to the scan (hold EXIT leaves). 1 shows the hits most
//! heard first (again: newest first).

#[path = "../../common.rs"]
mod common;

use bf5rh_abi::{Api, AppEvent, AppResult};
use common::*;

const TOP: i16 = 13;
const ROW_H: i16 = 12;
const VISIBLE: usize = 7;

struct S {
    r: Rec,
    skips: bool,
    /// Hits most heard first: `ord` holds their places in `r.log`.
    by_cnt: bool,
    ord: [u8; NLOG],
    sel: usize,
    top: usize,
    note: &'static [u8],
    dirty: bool,
}

static mut ST: S = S { r: REC0, skips: false, by_cnt: false, ord: [0; NLOG], sel: 0, top: 0, note: b"", dirty: true };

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
            st.skips = false;
            st.by_cnt = false;
            st.sel = 0;
            st.top = 0;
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

/// The hit shown in row `k`.
fn at(st: &S, k: usize) -> usize {
    if st.by_cnt { st.ord[k] as usize } else { k }
}

fn count(st: &S) -> usize {
    if st.skips { st.r.nlock as usize } else { st.r.nlog as usize }
}

fn key(api: &Api, st: &mut S, id: u8, kind: u8) -> AppResult {
    if kind == KIND_LONG {
        match id {
            KEY_EXIT => {
                st.r.store(api);
                return AppResult::Exit;
            }
            KEY_STAR if st.skips => {
                st.r.nlock = 0;
                st.r.lock_at = 0;
                st.sel = 0;
                st.note = b"Skips cleared";
            }
            _ => {}
        }
        return AppResult::Continue;
    }
    let arrows = matches!(id, KEY_UP | KEY_DOWN);
    if kind != KIND_SINGLE && !(kind == KIND_REPEAT && arrows) {
        return AppResult::Continue;
    }
    st.note = b"";
    let n = count(st);
    match id {
        KEY_EXIT => {
            st.r.store(api);
            return AppResult::Chain(SEG_SCAN);
        }
        KEY_POUND => {
            st.skips = !st.skips;
            st.sel = 0;
            st.top = 0;
        }
        1 if !st.skips => {
            st.by_cnt = !st.by_cnt;
            let n = st.r.nlog as usize;
            for i in 0..n {
                let mut j = i;
                st.ord[j] = i as u8;
                while j > 0 && st.r.log[st.ord[j] as usize].cnt > st.r.log[st.ord[j - 1] as usize].cnt {
                    st.ord.swap(j, j - 1);
                    j -= 1;
                }
            }
            st.sel = 0;
            st.top = 0;
        }
        KEY_UP if n > 0 => st.sel = (st.sel + n - 1) % n,
        KEY_DOWN if n > 0 => st.sel = (st.sel + 1) % n,
        _ if n == 0 => {}
        KEY_MENU | KEY_STAR if st.skips => {
            st.r.unlock(st.sel);
            st.note = b"Scanned again";
            if st.sel + 1 >= n && st.sel > 0 {
                st.sel -= 1;
            }
        }
        KEY_MENU => {
            let h = st.r.log[at(st, st.sel)];
            st.r.store(api);
            hand_go(api, h.band, h.hz);
            return AppResult::Chain(SEG_SCAN);
        }
        5 => {
            let mode = st.r.mode;
            st.note = save_channel(api, st.r.log[at(st, st.sel)].hz, mode);
        }
        KEY_STAR => {
            st.r.lock(st.r.log[at(st, st.sel)].hz);
            st.note = b"Skipped from now on";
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

/// When: local HH:MM once the clock is set, else how long ago.
fn when(api: &Api, b: &mut Buf, t: u32) {
    let now = (api.utc_get)();
    if now >= 365 * 86_400 {
        let l = (t as i32 + (api.settings_get)(11) as i32).rem_euclid(86_400) as u32;
        b.u2(l / 3600);
        b.ch(b':');
        b.u2(l / 60 % 60);
    } else {
        let mut v = now.wrapping_sub(t);
        let mut u = b's';
        if v >= 60 {
            v /= 60;
            u = b'm';
            if v >= 60 {
                v /= 60;
                u = b'h';
            }
        }
        b.u(api, v);
        b.ch(u);
        b.s(b" ago");
    }
}

fn draw(api: &Api, st: &S) {
    title(api, if st.skips { b"Skipped" } else if st.by_cnt { b"Most heard" } else { b"Scanner hits" });
    let n = count(st);
    // The other page, top right.
    fill(api, 100, 0, 60, 10, BLACK);
    let mut p = Buf::new();
    p.s(if st.skips { b"# hits " } else { b"# skips " });
    p.u(api, if st.skips { st.r.nlog } else { st.r.nlock } as u32);
    put_r(api, 158, 1, p.t(), SUB, BLACK, F5);

    for i in 0..VISIBLE {
        let k = st.top + i;
        let y = TOP + i as i16 * ROW_H;
        if k >= n {
            fill(api, 0, y, W, ROW_H, BLACK);
            continue;
        }
        let on = k == st.sel;
        let mut f = Buf::new();
        let mut v = Buf::new();
        if st.skips {
            f.freq(api, st.r.locks[k]);
        } else {
            let h = &st.r.log[at(st, k)];
            f.freq(api, h.hz);
            // How strong (the hit list: when, what, how strong).
            if h.lvl != 0 {
                let dbm = h.lvl as i32 - 160;
                v.ch(b'S');
                v.ch(b'0' + ((dbm + 147) / 6).clamp(1, 9) as u8);
                if dbm > -88 {
                    v.ch(b'+');
                }
                v.ch(b' ');
            }
            v.ch(b'x');
            v.u(api, h.cnt as u32);
            v.ch(b' ');
            when(api, &mut v, h.t);
        }
        let bg = if on { SEL } else { BLACK };
        row(api, y, ROW_H, on, f.t(), WHITE, b"", SUB);
        put_r(api, 156, y + 2, v.t(), if on { WHITE } else { SUB }, bg, F5);
    }
    if n == 0 {
        put(api, 8, 44, if st.skips { b"Nothing skipped" } else { b"No hits yet" }, SUB, BLACK, F6);
    } else if !st.skips {
        // The picked hit's band, under the list.
        let mut b = Buf::new();
        band_name(&mut b, st.r.log[at(st, st.sel)].band);
        fill(api, 0, 100, W, 9, BLACK);
        put(api, 5, 100, b.t(), CYAN, BLACK, F5);
    }
    if st.skips {
        hints(api, st.note, &[(b"MENU", b"scan again"), (b"L*", b"clear all"), (b"#", b"hits")]);
    } else {
        hints(api, st.note, &[(b"MENU", b"go"), (b"5", b"save"), (b"*", b"skip"), (b"#", b"skips"), (b"1", b"sort")]);
    }
}
