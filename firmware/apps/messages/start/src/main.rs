#![no_std]
#![no_main]

//! MESSAGES, part 1 of 2: reads the VFO (frequency, shift, power, tone, TX
//! lock), the callsign and the clock offset, finds the newest stored
//! message, sets the receiver on the VFO, then hands all that to the inbox
//! part.
//!
//! With no callsign yet, or when the inbox asks (#), it is the callsign
//! editor first: settings bytes 40-47, shared with Range check. It starts
//! empty, the callsign in use shown. Digits type letters (press again within
//! a second for the next), * letters / digits, EXIT deletes (leaves, the
//! callsign unchanged, when empty), MENU saves.

#[path = "../../common.rs"]
mod common;

use bf5rh_abi::{Api, AppEvent, AppResult};
use common::*;

const KIND_SINGLE: u8 = 2;
const KEY_STAR: u8 = 10;
const KEY_MENU: u8 = 12;
const KEY_EXIT: u8 = 13;
const NO_KEY: u8 = 0xFF;

const F5: u8 = 0;
const F6: u8 = 1;
const BLACK: u16 = 0x0000;
const WHITE: u16 = 0xFFFF;
const ACCENT: u16 = 0x249F;
const CYAN: u16 = 0x069C;
const AMBER: u16 = 0xFE40;
const SUB: u16 = 0x9CF3;
const DIM: u16 = 0x4208;
const BAR: u16 = 0x0861;
const CAP: u16 = 0xBDF7;
const EDGE: u16 = 0x4A4A;
const W: i16 = 160;
const HINT_Y: i16 = 110;

/// Callsigns up to six, as the other radio edits them.
const CALL_EDIT: usize = 6;
const TAP: u32 = 10_000;

const GROUPS: [&[u8]; 10] = [
    b"0", b"/-1", b"ABC2", b"DEF3", b"GHI4", b"JKL5", b"MNO6", b"PQRS7", b"TUV8", b"WXYZ9",
];

struct E {
    b: Boot,
    text: [u8; CALL_EDIT],
    len: usize,
    digits: bool,
    tap_key: u8,
    tap_n: usize,
    tap_t: u32,
    full: bool,
    dirty: bool,
    warn: bool,
}

static mut ED: E = E {
    b: Boot {
        rx_hz: 0,
        tx_hz: 0,
        tone_tx: 0,
        cal: 1,
        seed: 1,
        own_pwr: 0,
        locked: false,
        tz: 0,
        _pad: 0,
        call: [0; CALL_LEN],
        head: 0,
        seq: 0,
        count: 0,
    },
    text: [0; CALL_EDIT],
    len: 0,
    digits: false,
    tap_key: NO_KEY,
    tap_n: 0,
    tap_t: 0,
    full: true,
    dirty: true,
    warn: false,
};

fn e() -> &'static mut E {
    unsafe { &mut *core::ptr::addr_of_mut!(ED) }
}

#[no_mangle]
pub extern "C" fn app_entry(api: &Api, ev: AppEvent) -> AppResult {
    unsafe { API_PTR = api as *const Api };
    match ev {
        AppEvent::Enter => start(api),
        AppEvent::Key { id, kind } => key(api, id, kind),
        AppEvent::Tick { .. } => {
            let e = e();
            if e.tap_key != NO_KEY && (api.uptime_100us)().wrapping_sub(e.tap_t) >= TAP {
                e.tap_key = NO_KEY;
                e.dirty = true;
            }
            AppResult::Continue
        }
        AppEvent::Draw => {
            draw(api);
            AppResult::Continue
        }
        AppEvent::Leave => AppResult::Continue,
    }
}

#[inline(never)]
fn start(api: &Api) -> AppResult {
    // The inbox asking for the callsign editor.
    let mut ask = [0u8; 1];
    let edit = (api.handoff_read)(ask.as_mut_ptr(), 1) == 1 && ask[0] == EDIT_CALL;
    let e = e();
    let b = &mut e.b;
    // Callsign (settings 40-47: letters, digits, / and -), battery
    // calibration and the time zone.
    let mut set = [0u8; SETTINGS_LEN];
    if (api.settings_read)(set.as_mut_ptr(), SETTINGS_LEN as u16) {
        b.cal = u16::from_le_bytes([set[21], set[22]]).max(1);
        let mut n = 0;
        for &c in &set[CALL_AT..CALL_AT + CALL_LEN] {
            let c = c.to_ascii_uppercase();
            if !(c.is_ascii_alphanumeric() || c == b'/' || c == b'-') {
                break;
            }
            b.call[n] = c;
            n += 1;
        }
        let tz = set[71] as i8;
        if (-24..=28).contains(&tz) {
            b.tz = tz;
        }
    }
    let t = (api.uptime_100us)() ^ ((api.battery_raw12_avg)() as u32) << 11 ^ (api.utc_get)();
    b.seed = ((t ^ (t >> 16)) as u16) | 1;
    // The VFO: frequency, its TX side (shift), power and tone.
    let mut c = [0u8; 20];
    (api.side_cfg_read)(c.as_mut_ptr(), 20);
    let rx = (api.get_master_freq)();
    let off = u32::from_le_bytes([c[7], c[8], c[9], c[10]]);
    b.rx_hz = rx;
    b.tx_hz = match c[6] {
        1 => rx.wrapping_add(off),
        2 => rx.wrapping_sub(off),
        _ => rx,
    };
    b.own_pwr = c[1];
    b.tone_tx = u16::from_le_bytes([c[4], c[5]]);
    // A channel's TX lock holds here too.
    let ch = (api.settings_get)(8);
    if ch > 0 {
        let mut chb = [0u8; 32];
        if (api.chan_read)((ch - 1) as u16, chb.as_mut_ptr(), 32) {
            b.locked = chb[15] & 0x80 != 0;
        }
    }
    scan(api, b);
    // The editor starts empty, the callsign in use shown below it: EXIT
    // leaves it as it is.
    if edit || b.call[0] == 0 {
        return AppResult::Continue;
    }
    go(api)
}

/// The receiver set up, everything handed over, on to the inbox.
fn go(api: &Api) -> AppResult {
    let b = &e().b;
    // FM, narrow (the other radio sends narrow), no tone squelch, quiet.
    (api.set_modulation)(0);
    (api.set_rx_freq)(b.rx_hz);
    (api.set_bandwidth)(false);
    (api.set_subaudio_rx)(0);
    (api.set_speaker)(false);
    if !(api.handoff_write)(b as *const Boot as *const u8, BOOT_LEN as u16) {
        return AppResult::Exit;
    }
    AppResult::Chain(SEG_INBOX)
}

/// Finds the newest record: the ring's head, the next sequence number and
/// how many there are.
#[inline(never)]
fn scan(api: &Api, b: &mut Boot) {
    let (mut best, mut at, mut n) = (0u16, 0u16, 0u16);
    for slot in 0..SLOTS {
        let mut q = [0u8; 3];
        let mut m = [0u8; 2];
        (api.nor_read)(rec_addr(slot), q.as_mut_ptr(), 3);
        (api.nor_read)(rec_addr(slot) + R_MARK as u32, m.as_mut_ptr(), 2);
        let v = le(&q);
        if v != 0xFFFF && m == MARK && (q[R_KIND] == K_IN || q[R_KIND] == K_OUT) {
            n += 1;
            if n == 1 || v >= best {
                best = v;
                at = slot + 1;
            }
        }
    }
    b.head = at % SLOTS;
    b.seq = if n == 0 { 0 } else { best.wrapping_add(1).min(0xFFFE) };
    b.count = n;
}

#[inline(never)]
fn key(api: &Api, id: u8, kind: u8) -> AppResult {
    let e = e();
    if kind != KIND_SINGLE {
        return AppResult::Continue;
    }
    let t = (api.uptime_100us)();
    match id {
        0..=9 => {
            let g = GROUPS[id as usize];
            if !e.digits && id == e.tap_key && t.wrapping_sub(e.tap_t) < TAP && e.len > 0 {
                e.tap_n = (e.tap_n + 1) % g.len();
                e.text[e.len - 1] = g[e.tap_n];
            } else if e.len < CALL_EDIT {
                e.tap_n = 0;
                e.text[e.len] = if e.digits { b'0' + id } else { g[0] };
                e.len += 1;
            }
            e.tap_key = if e.digits { NO_KEY } else { id };
            e.tap_t = t;
        }
        KEY_STAR => {
            e.digits = !e.digits;
            e.tap_key = NO_KEY;
            e.full = true;
        }
        KEY_EXIT => {
            e.tap_key = NO_KEY;
            if e.len > 0 {
                e.len -= 1;
            } else if e.b.call[0] != 0 {
                return go(api);
            } else {
                return AppResult::Exit;
            }
        }
        KEY_MENU => {
            if e.len == 0 {
                e.warn = true;
            } else {
                let mut set = [0u8; SETTINGS_LEN];
                if (api.settings_read)(set.as_mut_ptr(), SETTINGS_LEN as u16) {
                    let mut c = [0u8; CALL_LEN];
                    c[..e.len].copy_from_slice(&e.text[..e.len]);
                    set[CALL_AT..CALL_AT + CALL_LEN].copy_from_slice(&c);
                    if (api.settings_commit)(set.as_ptr(), SETTINGS_LEN as u16) {
                        e.b.call = c;
                        return go(api);
                    }
                }
            }
        }
        _ => {}
    }
    e.dirty = true;
    AppResult::Continue
}

fn put(api: &Api, x: i16, y: i16, t: &[u8], fg: u16, bg: u16, f: u8) -> i16 {
    (api.draw_text)(x, y, t.as_ptr(), t.len() as u16, fg, bg, f) as i16
}

fn fill(api: &Api, x: i16, y: i16, w: i16, h: i16, c: u16) {
    (api.fill_rect)(x, y, w as u16, h as u16, c);
}

#[inline(never)]
fn draw(api: &Api) {
    let e = e();
    if e.full {
        e.full = false;
        e.dirty = true;
        fill(api, 0, 0, W, 128, BLACK);
        put(api, 3, 0, b"Callsign", WHITE, BLACK, F6);
        fill(api, 0, 10, W, 1, ACCENT);
        put(api, 4, 16, b"Sent with every message", SUB, BLACK, F5);
        put(api, 4, 25, b"and every range check reply.", SUB, BLACK, F5);
        // The hint bar.
        fill(api, 0, HINT_Y, W, 128 - HINT_Y, BAR);
        let mut x = 2;
        let items: [(&[u8], &[u8]); 3] =
            [(b"MENU", b"save"), (b"EXIT", b"del"), (b"*", if e.digits { b"ABC" } else { b"123" })];
        for (k, t) in items {
            let kw = k.len() as i16 * 5 + 3;
            fill(api, x, HINT_Y + 2, kw, 8, CAP);
            put(api, x + 2, HINT_Y + 2, k, BLACK, CAP, F5);
            x = put(api, x + kw + 2, HINT_Y + 2, t, SUB, BAR, F5) + 4;
        }
    }
    if !e.dirty {
        return;
    }
    e.dirty = false;
    // The box: big letters, the cursor or the letter still changing.
    let (bx, by) = (20, 44);
    fill(api, bx, by, 120, 30, BLACK);
    fill(api, bx, by, 120, 1, EDGE);
    fill(api, bx, by + 29, 120, 1, EDGE);
    fill(api, bx, by, 1, 30, EDGE);
    fill(api, bx + 119, by, 1, 30, EDGE);
    let changing = e.tap_key != NO_KEY && e.len > 0;
    for i in 0..e.len {
        let last = changing && i + 1 == e.len;
        let x = bx + 6 + i as i16 * 18;
        if last {
            fill(api, x - 2, by + 5, 14, 20, ACCENT);
        }
        put(api, x + 1, by + 6, &e.text[i..i + 1], if last { BLACK } else { WHITE }, if last { ACCENT } else { BLACK }, 2);
    }
    if !changing && e.len < CALL_EDIT {
        fill(api, bx + 6 + e.len as i16 * 18, by + 24, 9, 2, ACCENT);
    }
    fill(api, 0, 80, W, 26, BLACK);
    put(api, 4, 80, if e.digits { b"123" } else { b"ABC" }, CYAN, BLACK, F5);
    if changing {
        put(api, 30, 80, GROUPS[e.tap_key as usize], DIM, BLACK, F5);
    }
    if e.b.call[0] != 0 {
        let k = e.b.call.iter().position(|&x| x == 0).unwrap_or(CALL_LEN);
        let x = put(api, 96, 80, b"Now ", SUB, BLACK, F5);
        put(api, x, 80, &e.b.call[..k], WHITE, BLACK, F5);
    }
    if e.warn {
        e.warn = false;
        put(api, 4, 94, b"Type a callsign first", AMBER, BLACK, F6);
    }
}
