#![no_std]
#![no_main]

//! SPECTRUM, part 3: the last sweep's strongest signals, strongest first,
//! each with its level as a bar and in dBm.
//!
//! Keys: UP / DOWN pick one. * listens to it (moving the pick retunes).
//! MENU or 5 tunes the VFO to it and leaves. # saves it to the first free
//! channel. Side 1 hides it as a birdie (the sweep skips it). EXIT goes back
//! to the sweep, hold EXIT leaves. 1 sorts them by frequency (again: by
//! strength).

#[path = "../../common.rs"]
mod common;

use bf5rh_abi::{Api, AppEvent, AppResult};
use common::*;

const ROW_H: i16 = 11;
const TOP: i16 = 13;
/// A peak hidden as a birdie (the sweep reads this mark).
const HIDDEN: u8 = u8::MAX;

struct State {
    c: Cfg,
    sv: Saved,
    peaks: [Peak; MAX_PEAKS],
    n: usize,
    sel: usize,
    listening: bool,
    fm: bool,
    by_freq: bool,
    /// After #: channel number + 1, or 0xFFFE when none was free.
    saved: u16,
    dirty: bool,
}

static mut STATE: State = State {
    sv: SAVED0,
    c: Cfg { start_hz: 0, stop_hz: 0, sql_dbm: -100, step: 8, modulation: 0, bw_wide: 1, flags: 0, _pad: [0; 2] },
    peaks: [(0, 0); MAX_PEAKS],
    n: 0,
    sel: 0,
    listening: false,
    fm: false,
    by_freq: false,
    saved: 0,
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
            match hand_in(api, &mut st.peaks) {
                Some((c, n)) => {
                    st.c = c;
                    st.n = n;
                }
                None => return AppResult::Chain(SEG_SWEEP),
            }
            st.sel = 0;
            st.by_freq = false;
            st.listening = false;
            st.saved = 0;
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
            let _ = leave_app(api, st);
            AppResult::Continue
        }
        _ => AppResult::Continue,
    }
}

/// The broadcast band is heard on the FM chip, as the sweep does.
fn bcast(c: &Cfg) -> bool {
    c.start_hz >= 87_500_000 && c.stop_hz <= 108_000_000
}

fn listen(api: &Api, st: &mut State) {
    let hz = st.peaks[st.sel].0;
    st.listening = true;
    if bcast(&st.c) {
        st.fm = true;
        (api.fm_tune_khz)(hz / 1000);
        (api.set_speaker)(true);
    } else {
        (api.set_agc_fix)(-1);
        (api.set_modulation)(st.c.modulation);
        (api.retune_rx)(hz, st.c.bw_wide != 0);
        (api.set_af_out)(true);
    }
}

fn quiet(api: &Api, st: &mut State) {
    if st.fm {
        st.fm = false;
        (api.set_speaker)(false);
        (api.fm_power_off)();
    }
    st.listening = false;
    (api.set_af_out)(false);
    (api.set_modulation)(0);
}

fn back(api: &Api, st: &mut State) -> AppResult {
    quiet(api, st);
    hand_out_hid(api, &st.c, &st.sv);
    AppResult::Chain(SEG_SWEEP)
}

fn leave_app(api: &Api, st: &mut State) -> AppResult {
    quiet(api, st);
    st.sv.store(api, &st.c);
    AppResult::Exit
}

fn key(api: &Api, st: &mut State, id: u8, kind: u8) -> AppResult {
    if id == KEY_EXIT && kind == KIND_LONG {
        return leave_app(api, st);
    }
    let arrows = matches!(id, KEY_UP | KEY_DOWN);
    if kind != KIND_SINGLE && !(kind == KIND_REPEAT && arrows) {
        return AppResult::Continue;
    }
    st.saved = 0;
    if id == KEY_EXIT {
        return back(api, st);
    }
    if st.n == 0 {
        return AppResult::Continue;
    }
    let n = st.n;
    match id {
        KEY_UP | KEY_DOWN => {
            st.sel = if id == KEY_UP { (st.sel + n - 1) % n } else { (st.sel + 1) % n };
            if st.listening {
                listen(api, st);
            }
        }
        KEY_ASTERISK => {
            if st.listening {
                quiet(api, st);
            } else {
                listen(api, st);
            }
        }
        KEY_MENU | 5 => {
            (api.save_master_vfo)(st.peaks[st.sel].0, 0);
            return leave_app(api, st);
        }
        KEY_POUND => st.saved = save_channel(api, st.peaks[st.sel].0),
        1 => {
            // Re-sorted, the pick stays on the same signal.
            st.by_freq = !st.by_freq;
            let hz = st.peaks[st.sel].0;
            let key = |p: &Peak, f: bool| if f { p.0 } else if p.1 == HIDDEN { u32::MAX } else { 255 - p.1 as u32 };
            for i in 1..n {
                let mut j = i;
                while j > 0 && key(&st.peaks[j], st.by_freq) < key(&st.peaks[j - 1], st.by_freq) {
                    st.peaks.swap(j, j - 1);
                    j -= 1;
                }
            }
            st.sel = st.peaks[..n].iter().position(|p| p.0 == hz).unwrap_or(0);
        }
        KEY_SIDE1 => {
            // Noise: hidden in the sweep from now on (again: shown).
            let p = &mut st.peaks[st.sel];
            if p.1 == HIDDEN {
                p.1 = 0;
                st.sv.remove(p.0);
            } else {
                p.1 = HIDDEN;
                st.sv.add(p.0);
            }
            st.sv.store(api, &st.c);
        }
        _ => {}
    }
    AppResult::Continue
}

/// Saves `hz` to the first free channel. Returns the channel number + 1,
/// or 0xFFFE when none is free.
fn save_channel(api: &Api, hz: u32) -> u16 {
    let mut f = [0u8; 4];
    let mut d = hz / 10;
    for b in f.iter_mut() {
        let v = d % 100;
        *b = ((v / 10) << 4 | v % 10) as u8;
        d /= 100;
    }
    let mut buf = [0u8; 32];
    let mut n = 0u16;
    while (api.chan_read)(n, buf.as_mut_ptr(), 32) {
        n += 1;
        if n == 1000 {
            return 0xFFFE;
        }
    }
    // Frequency twice, low power, TX lock + scan add, the mode, name "SP"
    // + frequency.
    let mut name = Buf::new();
    name.s(b"SP");
    name.freq(api, hz);
    let c = &state().c;
    for i in 0..32 {
        buf[i] = match i {
            0..=7 => f[i & 3],
            14 => 1,
            15 => 0x84,
            19 => c.modulation + 1,
            20..=31 if i - 20 < name.n => name.b[i - 20],
            _ => 0,
        };
    }
    (api.chan_write)(n, buf.as_ptr(), 32);
    n + 1
}

// --- drawing ---------------------------------------------------------------

fn draw(api: &Api, st: &State) {
    title(api, if st.by_freq { b"Peaks by MHz" } else { b"Peaks" });
    let mut t = Buf::new();
    if st.n > 0 {
        // The picked one's S-units, up top.
        let r = st.peaks[st.sel].1;
        if r != HIDDEN {
            t.s_units(api, r as i32 - RSSI_DBM_BASE);
        }
        if st.listening {
            t.s(b" RX");
        }
    }
    fill(api, 40, 0, W - 40, 9, BLACK);
    put(api, W - 2 - t.w(5), 1, t.t(), if st.listening { GREEN } else { SUB }, BLACK, F5);

    fill(api, 0, TOP - 2, W, HINT_Y - TOP + 2, BLACK);
    if st.n == 0 {
        put(api, 8, 40, b"No signals over", SUB, BLACK, F6);
        put(api, 8, 52, b"The noise floor", SUB, BLACK, F6);
    }
    for i in 0..st.n {
        let (hz, r) = st.peaks[i];
        let y = TOP + i as i16 * ROW_H;
        let on = i == st.sel;
        let bg = if on { SEL } else { BLACK };
        if on {
            fill(api, 0, y - 1, W, ROW_H, SEL);
            fill(api, 0, y - 1, 2, ROW_H, ACCENT);
        }
        let hidden = r == HIDDEN;
        put(api, 4, y + 1, &[b'1' + i as u8], GRAY, bg, F5);
        let mut f = Buf::new();
        f.freq(api, hz);
        let fg = if hidden { DIM } else if on { WHITE } else { CAP };
        put(api, 12, y, f.t(), fg, bg, F6);
        if hidden {
            put(api, 100, y + 1, b"Hidden", DIM, bg, F5);
            continue;
        }
        // Level: -130 .. -40 dBm over 30 px, then the dBm.
        let d = r as i32 - RSSI_DBM_BASE;
        let w = ((d + 130).clamp(1, 90) / 3) as i16;
        let col = if d >= st.c.sql_dbm as i32 { GREEN } else { ACCENT };
        fill(api, 86, y + 2, w, 5, col);
        let mut b = Buf::new();
        b.dbm(api, d);
        put(api, W - 2 - b.w(5), y + 1, b.t(), SUB, bg, F5);
    }
    if st.saved != 0 {
        fill(api, 0, HINT_Y, W, 128 - HINT_Y, HINT_BG);
        let mut m = Buf::new();
        if st.saved == 0xFFFE {
            m.s(b"No free channel");
        } else {
            m.s(b"Saved to ch ");
            m.u(api, st.saved as u32);
        }
        put(api, 4, HINT_Y + 2, m.t(), GREEN, HINT_BG, F5);
    } else {
        hints(api, &[(b"MENU", b"tune"), (b"*", b"RX"), (b"#", b"save"), (b"S1", b"hide")]);
    }
}
