#![no_std]
#![no_main]

//! TONE CALL: sends a selective call on the channel in use: five tones (up
//! to eight) back to back, as ZVEI-1, ZVEI-2, CCIR-1 or CCIR-2. Four calls
//! can be stored; none is built in.
//!
//! It transmits, but only when MENU is pressed, once each time: the
//! channel's own frequency, shift, power and tone, 0.3 s of carrier, then the
//! tones. After it the app listens on the channel (any carrier is heard, its
//! tone squelch is off), and PTT talks as on the main screen. A channel with
//! TX lock on, the airband and the radio's own TX lock are respected.
//!
//! ^v choose, MENU send, # edit, EXIT. Editing: digits, * the kind, EXIT
//! delete, MENU save. Kept in NOR 0x1F7000.

#[path = "../../kit.rs"]
mod kit;
#[path = "../../shown.rs"]
mod shown;

use bf5rh_abi::{Api, AppEvent, AppResult};
use kit::*;
use shown::Shown;

const CALLS: usize = 4;
const DIGITS: usize = 8;

const KINDS: [&[u8]; 4] = [b"ZVEI-1", b"ZVEI-2", b"CCIR-1", b"CCIR-2"];
/// The tones of 0 to 9, Hz.
const ZVEI: [u16; 10] = [2400, 1060, 1160, 1270, 1400, 1530, 1670, 1830, 2000, 2200];
const CCIR: [u16; 10] = [1981, 1124, 1197, 1275, 1358, 1446, 1540, 1640, 1747, 1860];
/// A digit like the one before is sent as this tone; and each tone's length.
const REPEAT: [u16; 4] = [2600, 970, 2110, 2110];
const TONE_MS: [u32; 4] = [70, 70, 100, 70];
/// Carrier (and the channel's tone) before the first tone, ms.
const LEAD_MS: u32 = 300;

const SAVE_ADDR: u32 = 0x1F_7000;
const MAGIC: [u8; 2] = *b"TC";

/// A stored call: kind, how many digits, the digits.
#[derive(Clone, Copy)]
struct Call {
    kind: u8,
    n: u8,
    d: [u8; DIGITS],
}

const NO_CALL: Call = Call { kind: 0, n: 0, d: [0; DIGITS] };
const CALL_BYTES: usize = 2 + DIGITS;

struct S {
    calls: [Call; CALLS],
    sel: usize,
    edit: bool,
    e: Call,
    // The channel.
    rx: u32,
    tx: u32,
    tone: u16,
    power: u8,
    wide: bool,
    locked: bool,
    /// MENU was pressed; sent once the screen says so.
    send: bool,
    told: bool,
    on_air: bool,
    refused: bool,
    busy: bool,
    t_look: u32,
    full: bool,
    note: Note,
}

static mut ST: S = S {
    calls: [NO_CALL; CALLS],
    sel: 0,
    edit: false,
    e: NO_CALL,
    rx: 0,
    tx: 0,
    tone: 0,
    power: 0,
    wide: false,
    locked: false,
    send: false,
    told: false,
    on_air: false,
    refused: false,
    busy: false,
    t_look: 0,
    full: true,
    note: Note::new(),
};

fn s() -> &'static mut S {
    unsafe { &mut *core::ptr::addr_of_mut!(ST) }
}

#[no_mangle]
pub extern "C" fn app_entry(api: &Api, ev: AppEvent) -> AppResult {
    set_api(api);
    match ev {
        AppEvent::Enter => enter(api),
        AppEvent::Key { id, kind } if kind == SINGLE => return key(api, id),
        AppEvent::Key { .. } => {}
        AppEvent::Tick { .. } => tick(api),
        AppEvent::Draw => draw(api),
        AppEvent::Leave => save(),
    }
    AppResult::Continue
}

#[inline(never)]
fn enter(api: &Api) {
    let st = s();
    let mut b = [0u8; 1 + CALLS * CALL_BYTES];
    if load(SAVE_ADDR, MAGIC, &mut b) {
        st.sel = b[0] as usize % CALLS;
        for i in 0..CALLS {
            let r = &b[1 + i * CALL_BYTES..];
            let mut c = Call { kind: r[0], n: r[1], d: [0; DIGITS] };
            c.d.copy_from_slice(&r[2..2 + DIGITS]);
            if (c.kind as usize) < KINDS.len() && c.n as usize <= DIGITS && c.d.iter().all(|&d| d < 10) {
                st.calls[i] = c;
            }
        }
    }
    // The channel in use, as the main screen has it.
    let mut c = [0u8; 20];
    (api.side_cfg_read)(c.as_mut_ptr(), 20);
    st.rx = (api.get_master_freq)();
    let off = u32::from_le_bytes([c[7], c[8], c[9], c[10]]);
    st.tx = match c[6] {
        1 => st.rx.wrapping_add(off),
        2 => st.rx.wrapping_sub(off),
        _ => st.rx,
    };
    st.wide = c[0] != 0;
    st.power = c[1];
    st.tone = u16::from_le_bytes([c[4], c[5]]);
    let ch = (api.settings_get)(8);
    if ch > 0 {
        let mut r = [0u8; 32];
        // Not readable: locked, to be safe.
        st.locked = !(api.chan_read)((ch - 1) as u16, r.as_mut_ptr(), 32) || r[15] & 0x80 != 0;
    }
    (api.set_modulation)(0);
    (api.set_rx_freq)(st.rx);
    (api.set_tx_freq)(st.tx);
    (api.set_power)(st.power);
    (api.set_bandwidth)(st.wide);
    (api.set_subaudio_tx)(st.tone);
    (api.set_subaudio_rx)(0);
    (api.set_sql_level)((api.settings_get)(0) as u8);
    (api.enter_rx)();
    talk(api, st);
}

/// PTT talks on the list, never while editing or on a locked channel.
fn talk(api: &Api, st: &S) {
    (api.set_tx_enabled)(!st.locked && !st.edit);
}

#[inline(never)]
fn save() {
    let st = s();
    let mut b = [0u8; 1 + CALLS * CALL_BYTES];
    b[0] = st.sel as u8;
    for (i, c) in st.calls.iter().enumerate() {
        let r = &mut b[1 + i * CALL_BYTES..1 + (i + 1) * CALL_BYTES];
        r[0] = c.kind;
        r[1] = c.n;
        r[2..].copy_from_slice(&c.d);
    }
    store(SAVE_ADDR, MAGIC, &b);
}

// --- sending -----------------------------------------------------------------------

/// Waits until `t` (100 us units).
fn until(t: u32) {
    while (t.wrapping_sub(now()) as i32) > 0 {
        (gapi().delay_ms)(1);
    }
}

/// Keys up, sends the call once, back to receiving. Else says why not.
#[inline(never)]
fn send(api: &Api, st: &S) -> Option<&'static [u8]> {
    let c = &st.calls[st.sel];
    let k = c.kind as usize & 3;
    (api.set_ptt)(true);
    let tx = (api.tx_state)();
    if tx & 1 == 0 {
        // Clears the radio's "refused", as letting PTT go does.
        (api.set_ptt)(false);
        return Some(if tx & 2 != 0 { b"TX not allowed here" } else { b"Not sent: busy or low batt" });
    }
    // The tone generator in the transmitter's place of the microphone, as
    // for the repeater tone.
    let g = rd(0x70);
    wr(0x71, 0);
    wr(0x70, (g & 0x70FF) | 0x8000 | 60 << 8);
    wr(0x30, 0);
    wr(0x30, 0xC3FA);
    let mut t = now() + LEAD_MS * 10;
    until(t);
    let table = if k < 2 { &ZVEI } else { &CCIR };
    let mut last = 0;
    for &d in &c.d[..(c.n as usize).min(DIGITS)] {
        let mut hz = table[d as usize % 10];
        if hz == last {
            hz = REPEAT[k];
        }
        last = hz;
        wr(0x71, tone_word(hz as u32));
        t = t.wrapping_add(TONE_MS[k] * 10);
        until(t);
    }
    wr(0x71, 0);
    wr(0x70, 0);
    (api.set_ptt)(false);
    None
}

#[inline(never)]
fn tick(api: &Api) {
    let st = s();
    st.note.tick();
    if st.send && st.told {
        st.send = false;
        st.told = false;
        match send(api, st) {
            None => st.note.say(b"Sent, listening", GREEN),
            Some(why) => st.note.say(why, RED),
        }
        return;
    }
    let t = now();
    if t.wrapping_sub(st.t_look) < 1_000 {
        return;
    }
    st.t_look = t;
    let tx = (api.tx_state)();
    st.on_air = tx & 1 != 0;
    // PTT refused by the radio.
    let no = tx & 2 != 0 || st.locked && ptt_down();
    if no && !st.refused {
        st.note.say(if st.locked { &b"This channel is TX locked"[..] } else { &b"TX not allowed here"[..] }, RED);
    }
    st.refused = no;
    st.busy = !st.on_air && rd(0x0C) & 2 != 0;
}

// --- keys ------------------------------------------------------------------------

#[inline(never)]
fn key(api: &Api, id: u8) -> AppResult {
    let st = s();
    // Nothing while the call waits to go, or while talking.
    if st.send || (api.tx_state)() & 1 != 0 {
        return AppResult::Continue;
    }
    if st.edit {
        match id {
            0..=9 if (st.e.n as usize) < DIGITS => {
                st.e.d[st.e.n as usize] = id;
                st.e.n += 1;
            }
            K_STAR => st.e.kind = (st.e.kind + 1) % KINDS.len() as u8,
            K_EXIT if st.e.n > 0 => {
                st.e.n -= 1;
                st.e.d[st.e.n as usize] = 0;
            }
            K_MENU | K_EXIT => {
                if id == K_MENU {
                    st.calls[st.sel] = st.e;
                    save();
                    st.note.say(b"Saved", GREEN);
                }
                st.edit = false;
                st.full = true;
                talk(api, st);
            }
            _ => {}
        }
        return AppResult::Continue;
    }
    match id {
        K_EXIT => {
            (api.set_af_out)(false);
            save();
            return AppResult::Exit;
        }
        K_UP => st.sel = (st.sel + CALLS - 1) % CALLS,
        K_DOWN => st.sel = (st.sel + 1) % CALLS,
        1..=4 => st.sel = id as usize - 1,
        // An empty one is filled in first.
        K_MENU if st.calls[st.sel].n > 0 => {
            if st.locked {
                st.note.say(b"This channel is TX locked", RED);
            } else {
                st.send = true;
                st.told = false;
                st.note.say(b"Sending the call", RED);
            }
        }
        K_MENU | K_HASH => {
            st.e = st.calls[st.sel];
            st.edit = true;
            st.full = true;
            talk(api, st);
        }
        _ => {}
    }
    AppResult::Continue
}

// --- drawing ---------------------------------------------------------------------

static mut SHOWN: Shown<{ 3 + 3 * CALLS }> = Shown::new();

#[inline(never)]
fn digits(b: &mut Buf, c: &Call) {
    for &d in &c.d[..(c.n as usize).min(DIGITS)] {
        b.s(&[b'0' + d]);
    }
}

#[inline(never)]
fn draw(api: &Api) {
    let st = s();
    let sh = unsafe { &mut *core::ptr::addr_of_mut!(SHOWN) };
    if st.full {
        st.full = false;
        st.note.dirty = true;
        page(if st.edit { b"Edit call" } else { b"Tone call" });
        sh.clear();
        if st.edit {
            put(4, 82, b"Up to 8 digits. The same digit", SUB, BLACK, F5);
            put(4, 92, b"twice gets the repeat tone.", SUB, BLACK, F5);
        }
    }
    if st.edit {
        let mut b = Buf::new();
        b.s(b"Call ").u(st.sel as u32 + 1, 1);
        sh.line(api, 0, 4, W, 4, 18, b.t(), SUB, BLACK, F6);
        sh.line(api, 1, 64, W, 64, 14, KINDS[st.e.kind as usize & 3], CYAN, BLACK, F9);
        let mut b = Buf::new();
        digits(&mut b, &st.e);
        if (st.e.n as usize) < DIGITS {
            b.s(b"_");
        }
        sh.line(api, 2, 4, W, 44, 46, b.t(), WHITE, BLACK, F9);
        st.note.draw(b"* kind|MENU save|EXIT delete");
        return;
    }
    let (tag, col): (&[u8], u16) = if st.send || st.on_air {
        (b"On air", RED)
    } else if st.locked {
        (b"TX locked", AMBER)
    } else if st.busy {
        (b"Carrier", CYAN)
    } else {
        (b"Listening", DIM)
    };
    sh.line(api, 0, 80, W - 3, W - 3 - tag.len() as i16 * 5, 1, tag, col, BLACK, F5);
    let mut b = Buf::new();
    b.s(b"TX ").mhz(st.tx);
    sh.line(api, 1, 4, 90, 4, 14, b.t(), WHITE, BLACK, F6);
    let mut b = Buf::new();
    if st.tone != 0 {
        b.tone((api.subaudio_index_of_code)(st.tone));
    } else {
        b.s(b"no tone");
    }
    sh.line(api, 2, 90, W - 3, W - 3 - b.n as i16 * 6, 14, b.t(), SUB, BLACK, F6);
    for i in 0..CALLS {
        let c = &st.calls[i];
        let y = 28 + i as i16 * 20;
        let bg = if i == st.sel { SELECT } else { CARD };
        let at = 3 + 3 * i;
        // The card itself, when it is or was the chosen one.
        if sh.0[at] != 1 << 16 | bg as u32 {
            sh.0[at] = 1 << 16 | bg as u32;
            fill(2, y, W - 4, 18, bg);
            if i == st.sel {
                fill(2, y, 2, 18, ACCENT);
            }
            put(8, y + 4, &[b'1' + i as u8], ACCENT, bg, F6);
        }
        let mut b = Buf::new();
        if c.n > 0 {
            b.s(KINDS[c.kind as usize & 3]);
        } else {
            b.s(b"empty");
        }
        sh.line(api, at + 1, 20, 62, 20, y + 4, b.t(), SUB, bg, F6);
        let mut b = Buf::new();
        digits(&mut b, c);
        sh.line(api, at + 2, 62, W - 4, W - 8 - b.n as i16 * 9, y, b.t(), WHITE, bg, F9);
    }
    st.note.draw(if st.calls[st.sel].n > 0 {
        b"MENU send|# edit|^v pick|PTT talk|EXIT"
    } else {
        b"MENU fill in|^v pick|PTT talk|EXIT"
    });
    st.told = st.send;
}
