#![no_std]
#![no_main]

//! BAND SWEEP, part 3: every hit of the sweep in one list, with its
//! strength (S-units and dBm), how many passes it was heard in and the
//! CTCSS/DCS heard while listening. Saving to channels happens here.
//!
//! Keys: UP / DOWN pick, MENU listen to it (back in the sweep), hold MENU
//! tunes the VFO there (with the tone) and leaves, * saves the picked hit
//! to a free channel, # saves every hit, 1 sorts by strength / frequency,
//! Side 1 drops the hit and ignores its frequency, EXIT back to the sweep.
//! Saved channels are named "BS" + frequency (CHAN MGR zone BS), TX locked,
//! low power, in the scan list, with the tone heard and the listening mode.

#[path = "../../common.rs"]
mod common;

use bf5rh_abi::{Api, AppEvent, AppResult};
use common::*;

const ROW_H: i16 = 13;
const TOP: i16 = 12;
const VISIBLE: usize = 8;
const HINT_Y: i16 = 118;
const CHAN_SIZE: usize = 32;
const MAX_CHANNEL_NUM: u16 = 999;

struct State {
    r: Rec,
    /// Display order: indices into the hits.
    order: [u8; MAX_HITS],
    /// The picked row (in display order).
    pos: usize,
    top: usize,
    by_freq: bool,
    /// The record needs writing back (a hit dropped).
    changed: bool,
    msg: Buf,
    dirty: bool,
}

static mut STATE: State = State {
    r: rec0(),
    order: [0; MAX_HITS],
    pos: 0,
    top: 0,
    by_freq: false,
    changed: false,
    msg: Buf { b: [0; 28], n: 0 },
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
            st.r = Rec::read(api);
            st.changed = false;
            st.by_freq = false;
            st.msg.n = 0;
            sort(st);
            // The sweep's picked hit first in view.
            st.pos = st.order.iter().position(|&i| i == st.r.sel).unwrap_or(0);
            if what == b'S' || what == b'A' {
                save(api, st, what == b'A');
            }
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
            if st.changed {
                st.r.store(api);
            }
            tidy(api);
            AppResult::Continue
        }
        _ => AppResult::Continue,
    }
}

fn n(st: &State) -> usize {
    st.r.n_hits as usize
}

/// The hit on the picked row.
fn picked(st: &State) -> usize {
    st.order[st.pos] as usize
}

/// Strongest first (as kept), or by frequency.
fn sort(st: &mut State) {
    for i in 0..MAX_HITS {
        st.order[i] = i as u8;
    }
    if st.by_freq {
        let h = &st.r.hits;
        for i in 1..n(st) {
            let mut j = i;
            while j > 0 && h[st.order[j] as usize].hz < h[st.order[j - 1] as usize].hz {
                st.order.swap(j, j - 1);
                j -= 1;
            }
        }
    }
}

/// Back to the sweep: `what` b'R' resume or b'L' listen to `hz`.
fn to_sweep(api: &Api, st: &mut State, what: u8, hz: u32) -> AppResult {
    if n(st) > 0 {
        st.r.sel = picked(st) as u8;
        st.changed = true;
    }
    if st.changed {
        st.r.store(api);
    }
    hand_out(api, what, hz);
    AppResult::Chain(SEG_SWEEP)
}

fn key(api: &Api, st: &mut State, id: u8, kind: u8) -> AppResult {
    let arrows = matches!(id, KEY_UP | KEY_DOWN);
    let count = n(st);
    if kind == KIND_LONG && id == KEY_MENU && count > 0 {
        // The VFO goes there, with the tone if one was heard.
        let h = st.r.hits[picked(st)];
        let code = if h.tone >= 0 { (api.subaudio_code_of_index)(h.tone as i32) } else { 0 };
        (api.save_master_vfo)(h.hz, code);
        if st.changed {
            st.r.store(api);
        }
        tidy(api);
        return AppResult::Exit;
    }
    if kind != KIND_SINGLE && !(kind == KIND_REPEAT && arrows) {
        return AppResult::Continue;
    }
    st.msg.n = 0;
    match id {
        KEY_EXIT => return to_sweep(api, st, b'R', 0),
        KEY_UP | KEY_DOWN if count > 0 => {
            st.pos = if id == KEY_DOWN { (st.pos + 1) % count } else { (st.pos + count - 1) % count };
        }
        KEY_MENU if count > 0 => {
            let hz = st.r.hits[picked(st)].hz;
            return to_sweep(api, st, b'L', hz);
        }
        KEY_ASTERISK | KEY_POUND => save(api, st, id == KEY_POUND),
        1 => {
            let i = picked(st) as u8;
            st.by_freq = !st.by_freq;
            sort(st);
            st.pos = st.order.iter().position(|&k| k == i).unwrap_or(0);
        }
        KEY_SIDE1 if count > 0 => {
            st.r.drop_hit(picked(st));
            st.changed = true;
            sort(st);
            if st.pos >= n(st) {
                st.pos = n(st).saturating_sub(1);
            }
        }
        _ => {}
    }
    AppResult::Continue
}

/// A channel's frequency field: 10 Hz units, BCD, low byte first.
fn bcd4(hz: u32) -> [u8; 4] {
    let mut d = hz / 10;
    let mut out = [0u8; 4];
    for b in out.iter_mut() {
        let v = d % 100;
        *b = ((v / 10) << 4 | v % 10) as u8;
        d /= 100;
    }
    out
}

/// Writes the picked hit (or all) to free channels, skipping any frequency
/// already stored, and says how it went.
fn save(api: &Api, st: &mut State, all: bool) {
    let count = n(st);
    let m = &mut st.msg;
    m.n = 0;
    if count == 0 {
        m.s(b"No hits to save");
        return;
    }
    let mut used = [0u8; (MAX_CHANNEL_NUM as usize + 8) / 8];
    let mut stored = [false; MAX_HITS];
    let mut buf = [0u8; CHAN_SIZE];
    for c in 0..=MAX_CHANNEL_NUM {
        if (api.chan_read)(c, buf.as_mut_ptr(), CHAN_SIZE as u16) {
            used[c as usize / 8] |= 1 << (c % 8);
            for (i, h) in st.r.hits().iter().enumerate() {
                if buf[..4] == bcd4(h.hz) {
                    stored[i] = true;
                }
            }
        }
    }
    let p = st.order[st.pos] as usize;
    let (first, last) = if all { (0, count) } else { (p, p + 1) };
    let mut next = 0u16;
    let mut saved = 0;
    let mut full = false;
    for i in first..last {
        if stored[i] {
            continue;
        }
        while next <= MAX_CHANNEL_NUM && used[next as usize / 8] & 1 << (next % 8) != 0 {
            next += 1;
        }
        if next > MAX_CHANNEL_NUM {
            full = true;
            break;
        }
        let h = st.r.hits[i];
        let mut ch = [0u8; CHAN_SIZE];
        let f = bcd4(h.hz);
        ch[..4].copy_from_slice(&f);
        ch[4..8].copy_from_slice(&f);
        let code = if h.tone >= 0 { (api.subaudio_code_of_index)(h.tone as i32) } else { 0 };
        ch[8..10].copy_from_slice(&code.to_le_bytes());
        ch[10..12].copy_from_slice(&code.to_le_bytes());
        ch[14] = 1; // low power
        ch[15] = 0x80 | 0x04; // TX lock, scan add
        // The listening mode (1 FM, 2 AM, 3 USB); 0 follows the band.
        ch[19] = st.r.c.modsel;
        ch[20] = b'B';
        ch[21] = b'S';
        let mut name = Buf::new();
        name.freq(api, h.hz);
        let k = name.n.min(10);
        ch[22..22 + k].copy_from_slice(&name.b[..k]);
        (api.chan_write)(next, ch.as_ptr(), CHAN_SIZE as u16);
        next += 1;
        saved += 1;
    }
    if saved > 0 {
        m.s(b"Saved ");
        m.u(api, saved);
        m.s(b" (Channels zone BS)");
    } else if full {
        m.s(b"No free channel");
    } else {
        m.s(b"Already in the channels");
    }
}

// --- drawing ---------------------------------------------------------------

fn draw(api: &Api, st: &mut State) {
    let count = n(st);
    title(api, if st.by_freq { b"Sweep hits by frequency" } else { b"Sweep hits by strength" });
    let mut c = Buf::new();
    if count > 0 {
        c.u(api, st.pos as u32 + 1);
        c.ch(b'/');
    }
    c.u(api, count as u32);
    put(api, W - 2 - c.w(5), 1, c.t(), SUB, BLACK, F5);
    if st.pos < st.top {
        st.top = st.pos;
    } else if st.pos >= st.top + VISIBLE {
        st.top = st.pos + 1 - VISIBLE;
    }
    let trigger = st.r.floor as i32 + st.r.c.margin as i32;
    for row in 0..VISIBLE {
        let k = st.top + row;
        let y = TOP + row as i16 * ROW_H;
        let on = k == st.pos && count > 0;
        let bg = if on { SEL } else { BLACK };
        fill(api, 0, y, W, ROW_H, bg);
        if k >= count {
            if k == 0 {
                put(api, 6, y + 2, b"No signals yet", GRAY, BLACK, F6);
            }
            continue;
        }
        if on {
            fill(api, 0, y, 2, ROW_H, ACCENT);
        }
        let h = st.r.hits[st.order[k] as usize];
        // Strength bar, coloured like the sweep's graph.
        let len = (h.peak.saturating_sub(st.r.floor) / 3).clamp(1, 7) as i16;
        fill(api, 4, y + 3 + 7 - len, 3, len, strength_color(h.peak as i32 - trigger));
        let mut b = Buf::new();
        b.freq(api, h.hz);
        put(api, 10, y + 2, b.t(), WHITE, bg, F6);
        let mut s = Buf::new();
        s.s_units(api, h.peak);
        put(api, 66, y + 3, s.t(), if on { WHITE } else { SUB }, bg, F5);
        let mut x = Buf::new();
        x.ch(b'x');
        x.u(api, h.count as u32);
        put(api, 94, y + 3, x.t(), if on { WHITE } else { GRAY }, bg, F5);
        if h.tone >= 0 {
            let mut t = Buf::new();
            t.tone(api, h.tone);
            t.n = t.n.min(8);
            put(api, 116, y + 3, t.t(), if on { WHITE } else { GREEN }, bg, F5);
        }
    }
    // Scroll bar.
    if count > VISIBLE {
        let span = VISIBLE as i16 * ROW_H;
        let h = span * VISIBLE as i16 / count as i16;
        let y = TOP + (span - h) * st.top as i16 / (count - VISIBLE) as i16;
        fill(api, W - 2, TOP, 2, span, DIM);
        fill(api, W - 2, y, 2, h, ACCENT);
    }
    let items: &[(&[u8], &[u8])] = &[(b"MENU", b"listen"), (b"*", b"save"), (b"#", b"all"), (b"1", b"sort")];
    hints(api, HINT_Y, st.msg.t(), items);
}
