#![no_std]
#![no_main]

//! MESSAGES, part 2 of 2: short texts (up to 36 characters) with radios
//! running a compatible messenger, on the VFO frequency.
//!
//! The packet is that messenger's: 94 bytes ("GGM2", version 2, type, ID,
//! TTL, from and to callsigns, length, text, CRC-16), sent as a 50-word
//! 1200 bd FSK frame from the RF chip's modem with the longest preamble.
//! A text goes out after a WAKE frame; the other radio answers with an ACK
//! after 0.8 to 3 s. No ACK in 6 s: the text goes once more. This radio
//! answers texts with an ACK and range-check PINGs with a PONG the same way.
//!
//! Received and sent texts stay in the external flash (256, the oldest
//! dropped 64 at a time). Texts arrive only while this app is open.
//!
//! List: ^v scroll, MENU write, # callsign (the start part edits it),
//! 0 0 clear all, EXIT quit.
//! Writing: digits type (press again within a second for the next letter),
//! * ABC / abc / 123, EXIT deletes (leaves when empty), MENU sends.
//!
//! The modem is driven through the firmware's register gateway (the
//! `correct_measured_freq_word` entry): reg << 16 | value, bit 31 to write.

#[path = "../../common.rs"]
mod common;

use bf5rh_abi::{Api, AppEvent, AppResult};
use common::*;

// --- keys, fonts, colours -----------------------------------------------------

const KIND_SINGLE: u8 = 2;
const KEY_STAR: u8 = 10;
const KEY_POUND: u8 = 11;
const KEY_MENU: u8 = 12;
const KEY_EXIT: u8 = 13;
const KEY_UP: u8 = 14;
const KEY_DOWN: u8 = 15;
const NO_KEY: u8 = 0xFF;

const F5: u8 = 0;
const F6: u8 = 1;

const BLACK: u16 = 0x0000;
const WHITE: u16 = 0xFFFF;
const ACCENT: u16 = 0x249F;
const CYAN: u16 = 0x069C;
const GREEN: u16 = 0x07E0;
const AMBER: u16 = 0xFE40;
const RED: u16 = 0xF8A0;
const SUB: u16 = 0x9CF3;
const DIM: u16 = 0x4208;
const BAR: u16 = 0x0861;
const CAP: u16 = 0xBDF7;
const SEL: u16 = 0x1A2B;
const EDGE: u16 = 0x4A4A;

const W: i16 = 160;
const HINT_Y: i16 = 110;
const LIST_Y: i16 = 12;
const CARD_H: i16 = 32;
const CARDS: u16 = 3;
const COLS: usize = 26;

// --- protocol -------------------------------------------------------------------

const WIRE: usize = 94;
const WORDS: usize = 50;
const T_TEXT: u8 = 1;
const T_ACK: u8 = 2;
const T_PING: u8 = 3;
const T_PONG: u8 = 4;
const T_WAKE: u8 = 5;
const ALL: [u8; CALL_LEN] = *b"ALL\0\0\0\0\0";

/// Tone2 on, 1200 bd, FSK on, CRC on, 100-byte frames, FIFO thresholds;
/// interrupts off, modem reset (7-byte preamble, 4-byte sync).
const SETUP: [(u8, u16); 8] = [
    (0x70, 0x00E0),
    (0x72, 0x3065),
    (0x58, 0x00C1),
    (0x5C, 0x5665),
    (0x5D, ((WORDS * 2 - 1) as u16) << 8),
    (0x5E, 0x3204),
    (0x3F, 0x0000),
    (0x59, 0x0068),
];
/// RX: interrupts cleared, FSK RX finished + FIFO almost full on, RX FIFO
/// cleared, scramble + RX on.
const RX_ARM: [(u8, u16); 4] = [(0x02, 0x0000), (0x3F, 0x3000), (0x59, 0x4068), (0x59, 0x3068)];
const IRQ_ALMOST_FULL: u16 = 1 << 12;
const IRQ_RX_DONE: u16 = 1 << 13;

// Times, 100 us units.
const ACK_WAIT: u32 = 60_000;
const ACK_MIN: u32 = 8_000;
const ACK_JIT: u32 = 22_000;
const PONG_MIN: u32 = 30_000;
const PONG_JIT: u32 = 10_000;
const BUSY_RETRY: u32 = 3_000;
const STALE: u32 = 15_000;
const TAP: u32 = 10_000;
const NOTICE: u32 = 25_000;
const LIGHT: u32 = 100_000;
const CLEAR_ARM: u32 = 30_000;

const CHIME_NEW: [u16; 2] = [1319, 1568];
const CHIME_OK: [u16; 3] = [1047, 1319, 1568];
const CHIME_LOST: [u16; 2] = [784, 523];

// --- the store ----------------------------------------------------------------

/// Sent texts: only ever bits cleared, so each is one more write.
const S_WAIT: u8 = 0xFF;
const S_NOACK: u8 = 0xF0;
const S_ACK: u8 = 0x00;

// --- state ---------------------------------------------------------------------

const M_LIST: u8 = 0;
const M_TEXT: u8 = 1;

const SEND_NONE: u8 = 0;
const SEND_NOW: u8 = 1;
const SEND_WAIT: u8 = 2;
const SEND_AGAIN: u8 = 3;

const RSSI_NONE: i16 = -200;

struct S {
    b: Boot,
    mode: u8,
    full: bool,
    dirty: bool,
    hint: bool,
    head: u16,
    seq: u16,
    count: u16,
    sel: u16,
    top: u16,
    text: [u8; TEXT_LEN],
    len: usize,
    tap_key: u8,
    tap_n: usize,
    tap_t: u32,
    case: u8,
    pkt: [u16; WORDS],
    idx: usize,
    rx_rssi: i16,
    t_rx: u32,
    send: u8,
    retried: bool,
    send_slot: u16,
    send_id: u16,
    t_wait: u32,
    reply: u8,
    reply_id: u16,
    reply_to: [u8; CALL_LEN],
    t_reply: u32,
    recent: [u32; 4],
    recent_at: usize,
    note: [u8; 24],
    note_n: usize,
    note_col: u16,
    t_note: u32,
    t_light: u32,
    t_clear: u32,
    rng: u16,
}

static mut ST: S = S {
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
    mode: M_LIST,
    full: true,
    dirty: true,
    hint: true,
    head: 0,
    seq: 0,
    count: 0,
    sel: 0,
    top: 0,
    text: [0; TEXT_LEN],
    len: 0,
    tap_key: NO_KEY,
    tap_n: 0,
    tap_t: 0,
    case: 0,
    pkt: [0; WORDS],
    idx: 0,
    rx_rssi: RSSI_NONE,
    t_rx: 0,
    send: SEND_NONE,
    retried: false,
    send_slot: 0,
    send_id: 0,
    t_wait: 0,
    reply: 0,
    reply_id: 0,
    reply_to: [0; CALL_LEN],
    t_reply: 0,
    recent: [0; 4],
    recent_at: 0,
    note: [0; 24],
    note_n: 0,
    note_col: WHITE,
    t_note: 0,
    t_light: 0,
    t_clear: 0,
    rng: 1,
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
            leave(api);
            AppResult::Continue
        }
    }
}

// --- the radio -------------------------------------------------------------------

fn rd(api: &Api, r: u8) -> u16 {
    (api.correct_measured_freq_word)((r as u32) << 16) as u16
}

fn wr(api: &Api, r: u8, v: u16) {
    (api.correct_measured_freq_word)(0x8000_0000 | (r as u32) << 16 | v as u32);
}

fn seq(api: &Api, list: &[(u8, u16)]) {
    for &(r, v) in list {
        wr(api, r, v);
    }
}

fn ms(api: &Api, n: u32) {
    (api.delay_ms)(n);
}

fn gapi() -> &'static Api {
    unsafe { &*API_PTR }
}

fn now() -> u32 {
    unsafe { ((*API_PTR).uptime_100us)() }
}

fn dbm(api: &Api) -> i16 {
    (api.read_rssi)() as i16 - 160
}

fn rand(st: &mut S) -> u32 {
    let mut x = st.rng;
    x ^= x << 7;
    x ^= x >> 9;
    x ^= x << 8;
    st.rng = x;
    x as u32
}

/// Modem set up (30 ms reset settle), then receiving.
fn rx_arm(api: &Api, st: &mut S) {
    seq(api, &SETUP);
    ms(api, 30);
    seq(api, &RX_ARM);
    st.idx = 0;
    st.rx_rssi = RSSI_NONE;
}

/// The receiver as the firmware sets it up, then the modem listening.
fn rx_on(api: &Api, st: &mut S) {
    (api.enter_rx)();
    // The app reads the squelch and the modem's flags itself.
    (api.set_holds_rx)(false);
    rx_arm(api, st);
}

fn fsk_off(api: &Api) {
    seq(api, &[(0x3F, 0), (0x59, 0), (0x58, 0), (0x70, 0)]);
}

#[inline(never)]
fn enter(api: &Api) -> AppResult {
    let st = s();
    if (api.handoff_read)(&mut st.b as *mut Boot as *mut u8, BOOT_LEN as u16) as usize != BOOT_LEN {
        return AppResult::Exit;
    }
    st.rng = st.b.seed;
    st.head = st.b.head;
    st.seq = st.b.seq;
    st.count = st.b.count;
    rx_on(api, st);
    AppResult::Continue
}

fn leave(api: &Api) {
    fsk_off(api);
    (api.set_backlight_hold)(false);
}

/// Local notes (the speaker only, never transmitted); the receiver and
/// modem set up again after.
#[inline(never)]
fn chime(api: &Api, st: &mut S, notes: &[u16]) {
    seq(api, &[(0x3F, 0), (0x59, 0x0068)]);
    // The tone oscillator on the sidetone path, as the firmware's beeps.
    let g = rd(api, 0x70);
    wr(api, 0x70, (g & 0x70FF) | 0x8000 | (60 << 8));
    seq(api, &[(0x30, 0), (0x30, 0x0302), (0x47, 0x6040 | 0x0300), (0x48, 0xB800 | (10 << 4) | 2)]);
    for (i, &n) in notes.iter().enumerate() {
        wr(api, 0x71, (n as u32 * 1_032_444 / 100_000) as u16);
        if i == 0 {
            ms(api, 2);
            (api.set_speaker)(true);
        }
        ms(api, 95);
    }
    (api.set_speaker)(false);
    seq(api, &[(0x71, 0), (0x70, 0)]);
    rx_on(api, st);
}

fn light(api: &Api, st: &mut S) {
    (api.set_backlight_hold)(true);
    st.t_light = now() | 1;
}

/// CRC-16/CCITT-FALSE, the packet's.
fn crc16(p: &[u8]) -> u16 {
    let mut crc: u16 = 0xFFFF;
    for &b in p {
        crc ^= (b as u16) << 8;
        for _ in 0..8 {
            crc = if crc & 0x8000 != 0 { (crc << 1) ^ 0x1021 } else { crc << 1 };
        }
    }
    crc
}

/// A packet: header, `to`, payload, CRC.
#[inline(never)]
fn build(st: &S, p: &mut [u8; WIRE], typ: u8, id: u16, to: &[u8; CALL_LEN], pay: &[u8]) {
    *p = [0; WIRE];
    p[..5].copy_from_slice(b"GGM2\x02");
    p[5] = typ;
    p[7] = id as u8;
    p[8] = (id >> 8) as u8;
    p[9] = 1;
    p[10] = 1;
    p[11..19].copy_from_slice(&st.b.call);
    p[19..27].copy_from_slice(to);
    p[27] = pay.len() as u8;
    p[28..28 + pay.len()].copy_from_slice(pay);
    let c = crc16(&p[..WIRE - 2]);
    p[WIRE - 2] = c as u8;
    p[WIRE - 1] = (c >> 8) as u8;
}

/// Keys up on the VFO (its TX frequency, tone and power), sends one frame,
/// back to RX. False if the radio would not transmit.
#[inline(never)]
fn tx_frame(api: &Api, st: &mut S, p: &[u8; WIRE]) -> bool {
    if st.b.locked {
        return false;
    }
    (api.set_tx_freq)(st.b.tx_hz);
    (api.set_power)(st.b.own_pwr);
    (api.set_subaudio_tx)(st.b.tone_tx);
    // TX allowed only for this key-up: the PTT key stays off meanwhile.
    (api.set_tx_enabled)(true);
    (api.set_ptt)(true);
    (api.set_tx_enabled)(false);
    let ok = (api.tx_state)() & 1 != 0;
    if ok {
        seq(api, &SETUP);
        ms(api, 30);
        // TX finished interrupt; FIFO cleared; 16-byte preamble.
        seq(api, &[(0x3F, 0x8000), (0x59, 0x80F8), (0x59, 0x00F8)]);
        wr(api, 0x5F, 0xABCD);
        for i in 0..WIRE / 2 {
            wr(api, 0x5F, le(&p[2 * i..]));
        }
        wr(api, 0x5F, crc16(p));
        wr(api, 0x5F, 0xDCBA);
        ms(api, 20);
        wr(api, 0x59, 0x28F8);
        // About 0.8 s on the air; 1 s at most.
        let mut t = 200;
        while t > 0 && rd(api, 0x0C) & 1 == 0 {
            ms(api, 5);
            t -= 1;
        }
        wr(api, 0x02, 0);
        ms(api, 30);
        seq(api, &[(0x3F, 0), (0x59, 0x0068)]);
        (api.set_ptt)(false);
    }
    rx_on(api, st);
    ok
}

/// Drains the modem: 0 waiting, 1 a frame in `st.pkt`.
fn rx_poll(api: &Api, st: &mut S) -> u8 {
    let mut guard = 16;
    while guard > 0 && rd(api, 0x0C) & 1 != 0 {
        guard -= 1;
        wr(api, 0x02, 0);
        let irq = rd(api, 0x02);
        if irq & (IRQ_ALMOST_FULL | IRQ_RX_DONE) != 0 {
            if st.idx == 0 {
                st.rx_rssi = dbm(api); // mid-frame: the carrier is up
            }
            st.t_rx = now();
            let n = if irq & IRQ_RX_DONE != 0 { WORDS - st.idx } else { 4 };
            for _ in 0..n {
                let w = rd(api, 0x5F);
                if st.idx < WORDS {
                    st.pkt[st.idx] = w;
                    st.idx += 1;
                }
            }
        }
    }
    (st.idx >= WORDS) as u8
}

/// A whole frame: checked as the messenger checks it, then acted on.
#[inline(never)]
fn on_frame(api: &Api, st: &mut S) {
    let mut p = [0u8; WIRE];
    let mut ok = false;
    for off in 0..3 {
        if st.pkt[off] != 0xABCD {
            continue;
        }
        for i in 0..WIRE / 2 {
            let w = st.pkt[off + 1 + i];
            p[2 * i] = w as u8;
            p[2 * i + 1] = (w >> 8) as u8;
        }
        if &p[..5] == b"GGM2\x02"
            && (T_TEXT..=T_WAKE).contains(&p[5])
            && p[27] as usize <= TEXT_LEN
            && crc16(&p[..WIRE - 2]) == le(&p[WIRE - 2..])
        {
            ok = true;
            break;
        }
    }
    let heard = st.rx_rssi;
    rx_arm(api, st);
    let mut from = [0u8; CALL_LEN];
    from.copy_from_slice(&p[11..19]);
    if !ok || from == st.b.call {
        return;
    }
    let (typ, id, n) = (p[5], le(&p[7..]), p[27] as usize);
    let pay = &p[28..28 + n];
    let to_all = p[19..22] == ALL[..3] && p[22] == 0;
    match typ {
        T_ACK => got_ack(api, st, if n >= 2 { le(pay) } else { id }, &from),
        T_TEXT if n > 0 => {
            let tag = (id as u32) << 16 | (crc16(&from) as u32);
            if !st.recent.contains(&tag) {
                st.recent[st.recent_at] = tag;
                st.recent_at = (st.recent_at + 1) % 4;
                append(api, st, K_IN, 0xFF, id, heard, &from, pay);
                let mut t = [0u8; 24];
                t[..5].copy_from_slice(b"From ");
                let k = call_len(&from);
                t[5..5 + k].copy_from_slice(&from[..k]);
                notice(st, &t[..5 + k], CYAN);
                light(api, st);
                chime(api, st, &CHIME_NEW);
            }
            // Repeats are answered too: the first ACK may have been lost.
            queue_reply(st, T_ACK, id, &from, ACK_MIN, ACK_JIT);
        }
        T_PING if to_all => queue_reply(st, T_PONG, id, &from, PONG_MIN, PONG_JIT),
        _ => {}
    }
}

fn queue_reply(st: &mut S, typ: u8, id: u16, to: &[u8; CALL_LEN], min: u32, jit: u32) {
    st.reply = typ;
    st.reply_id = id;
    st.reply_to = *to;
    st.t_reply = now().wrapping_add(min + rand(st) % jit);
}

#[inline(never)]
fn got_ack(api: &Api, st: &mut S, id: u16, from: &[u8; CALL_LEN]) {
    if st.send < SEND_WAIT || id != st.send_id {
        return;
    }
    st.send = SEND_NONE;
    let a = rec_addr(st.send_slot);
    (api.nor_write)(a + R_STAT as u32, &S_ACK, 1);
    (api.nor_write)(a + R_CALL as u32, from.as_ptr(), CALL_LEN as u32);
    notice(st, b"Delivered", GREEN);
    st.dirty = true;
    chime(api, st, &CHIME_OK);
}

/// Sends what is due from draw, after the screen shows it.
#[inline(never)]
fn send_due(api: &Api, st: &mut S) {
    let mut p = [0u8; WIRE];
    if st.send == SEND_NOW || st.send == SEND_AGAIN {
        let mut r = [0u8; HEAD];
        (api.nor_read)(rec_addr(st.send_slot), r.as_mut_ptr(), HEAD as u32);
        let n = (r[R_LEN] as usize).min(TEXT_LEN);
        if st.send == SEND_NOW {
            // A WAKE frame first, for radios saving power or watching two.
            build(st, &mut p, T_WAKE, st.send_id, &ALL, &[]);
            if tx_frame(api, st, &p) {
                ms(api, 120);
            }
        }
        build(st, &mut p, T_TEXT, st.send_id, &ALL, &r[R_TEXT..R_TEXT + n]);
        if tx_frame(api, st, &p) {
            st.send = SEND_WAIT;
            st.t_wait = now();
        } else {
            st.send = SEND_NONE;
            (api.nor_write)(rec_addr(st.send_slot) + R_STAT as u32, &S_NOACK, 1);
            notice(st, b"TX not allowed here", RED);
        }
        st.dirty = true;
    } else if st.reply != 0 && now().wrapping_sub(st.t_reply) as i32 >= 0 {
        // Not over someone else, nor during a frame coming in.
        if st.idx > 0 || rd(api, 0x0C) & 2 != 0 {
            st.t_reply = now().wrapping_add(BUSY_RETRY);
            return;
        }
        let typ = core::mem::take(&mut st.reply);
        let to = st.reply_to;
        let id = st.reply_id;
        if typ == T_ACK {
            build(st, &mut p, T_ACK, id, &to, &id.to_le_bytes());
        } else {
            let cv = ((api.battery_raw12_avg)() as u32 * 760 / st.b.cal as u32) as u16;
            build(st, &mut p, T_PONG, id, &to, &cv.to_le_bytes());
        }
        tx_frame(api, st, &p);
    }
}

#[inline(never)]
fn tick(api: &Api) -> AppResult {
    let st = s();
    if rx_poll(api, st) == 1 {
        on_frame(api, st);
    }
    let t = now();
    if st.idx > 0 && t.wrapping_sub(st.t_rx) >= STALE {
        rx_arm(api, st);
    }
    if st.send == SEND_WAIT && t.wrapping_sub(st.t_wait) >= ACK_WAIT {
        if !st.retried {
            st.retried = true;
            st.send = SEND_AGAIN;
        } else {
            st.send = SEND_NONE;
            (api.nor_write)(rec_addr(st.send_slot) + R_STAT as u32, &S_NOACK, 1);
            notice(st, b"No ACK", RED);
            chime(api, st, &CHIME_LOST);
        }
        st.dirty = true;
    }
    if st.tap_key != NO_KEY && t.wrapping_sub(st.tap_t) >= TAP {
        st.tap_key = NO_KEY;
        st.dirty = true;
    }
    if st.note_n != 0 && t.wrapping_sub(st.t_note) >= NOTICE {
        st.note_n = 0;
        st.hint = true;
    }
    if st.t_light != 0 && t.wrapping_sub(st.t_light) >= LIGHT {
        st.t_light = 0;
        (api.set_backlight_hold)(false);
    }
    if st.t_clear != 0 && t.wrapping_sub(st.t_clear) >= CLEAR_ARM {
        st.t_clear = 0;
    }
    AppResult::Continue
}

// --- the store ----------------------------------------------------------------

/// A new record at the head (its sector erased first when the head enters
/// it); returns its slot.
#[inline(never)]
fn append(api: &Api, st: &mut S, kind: u8, stat: u8, id: u16, rssi: i16, call: &[u8; CALL_LEN], text: &[u8]) -> u16 {
    let slot = st.head;
    if slot % PER_SECTOR == 0 {
        (api.nor_erase_sector)(rec_addr(slot));
        st.count = st.count.min(SLOTS - PER_SECTOR);
    }
    let mut r = [0xFFu8; REC_USED];
    r[R_SEQ..R_SEQ + 2].copy_from_slice(&st.seq.to_le_bytes());
    r[R_MARK..R_MARK + 2].copy_from_slice(&MARK);
    r[R_KIND] = kind;
    r[R_STAT] = stat;
    r[R_ID..R_ID + 2].copy_from_slice(&id.to_le_bytes());
    r[R_RSSI] = (rssi + 200).clamp(0, 255) as u8;
    r[R_LEN] = text.len() as u8;
    r[R_UTC..R_UTC + 4].copy_from_slice(&(api.utc_get)().to_le_bytes());
    if kind == K_IN {
        r[R_CALL..R_CALL + CALL_LEN].copy_from_slice(call);
    }
    r[R_TEXT..R_TEXT + text.len()].copy_from_slice(text);
    (api.nor_write)(rec_addr(slot), r.as_ptr(), REC_USED as u32);
    st.head = (slot + 1) % SLOTS;
    st.seq = st.seq.wrapping_add(1).min(0xFFFE);
    st.count = (st.count + 1).min(SLOTS);
    // The same message stays selected; the newest shows when at the top.
    if st.sel > 0 {
        st.sel = (st.sel + 1).min(st.count - 1);
        st.top = (st.top + 1).min(st.sel);
    }
    st.dirty = true;
    slot
}

/// Newest first: index 0 is the last record written.
fn slot_of(st: &S, i: u16) -> u16 {
    (st.head + SLOTS - 1 - i) % SLOTS
}

#[inline(never)]
fn clear_all(api: &Api, st: &mut S) {
    for k in 0..SECTORS {
        (api.nor_erase_sector)(BASE + k * 4096);
    }
    st.head = 0;
    st.seq = 0;
    st.count = 0;
    st.sel = 0;
    st.top = 0;
    if st.send != SEND_NONE {
        st.send = SEND_NONE;
    }
    notice(st, b"All cleared", SUB);
    st.dirty = true;
}

// --- keys -----------------------------------------------------------------------

const GROUPS: [&[u8]; 10] = [
    b" 0",
    b".,?!'-/:1",
    b"ABC2",
    b"DEF3",
    b"GHI4",
    b"JKL5",
    b"MNO6",
    b"PQRS7",
    b"TUV8",
    b"WXYZ9",
];
const CASE_TEXT: [&[u8]; 3] = [b"ABC", b"abc", b"123"];

fn call_len(c: &[u8; CALL_LEN]) -> usize {
    c.iter().position(|&x| x == 0).unwrap_or(CALL_LEN)
}

fn notice(st: &mut S, t: &[u8], col: u16) {
    let n = t.len().min(24);
    st.note[..n].copy_from_slice(&t[..n]);
    st.note_n = n;
    st.note_col = col;
    st.t_note = now();
    st.hint = true;
}

#[inline(never)]
fn key(api: &Api, id: u8, kind: u8) -> AppResult {
    let st = s();
    if kind != KIND_SINGLE {
        return AppResult::Continue;
    }
    if st.mode == M_LIST {
        match id {
            // No Leave event follows an app's own Exit: the modem off first.
            KEY_EXIT => {
                leave(api);
                return AppResult::Exit;
            }
            KEY_MENU => {
                open_editor(st);
            }
            KEY_POUND if st.send == SEND_NONE => {
                fsk_off(api);
                (api.handoff_write)(&EDIT_CALL, 1);
                return AppResult::Chain(SEG_START);
            }
            KEY_UP if st.sel > 0 => {
                st.sel -= 1;
                st.top = st.top.min(st.sel);
                st.dirty = true;
            }
            KEY_DOWN if st.sel + 1 < st.count => {
                st.sel += 1;
                if st.sel >= st.top + CARDS {
                    st.top = st.sel + 1 - CARDS;
                }
                st.dirty = true;
            }
            0 => {
                if st.t_clear != 0 {
                    st.t_clear = 0;
                    clear_all(api, st);
                } else if st.count > 0 {
                    st.t_clear = now() | 1;
                    notice(st, b"0 again: clear all", AMBER);
                }
            }
            _ => {}
        }
        return AppResult::Continue;
    }
    // Writing.
    let t = now();
    match id {
        0..=9 => {
            let g = GROUPS[id as usize];
            let digits = st.case == 2;
            if !digits && id == st.tap_key && t.wrapping_sub(st.tap_t) < TAP && st.len > 0 {
                st.tap_n = (st.tap_n + 1) % g.len();
                st.text[st.len - 1] = letter(st, g[st.tap_n]);
            } else if st.len < TEXT_LEN {
                st.tap_n = 0;
                st.text[st.len] = if digits { b'0' + id } else { letter(st, g[0]) };
                st.len += 1;
            }
            st.tap_key = if digits { NO_KEY } else { id };
            st.tap_t = t;
        }
        KEY_STAR => {
            st.case = (st.case + 1) % 3;
            st.tap_key = NO_KEY;
            st.hint = true;
        }
        KEY_EXIT => {
            st.tap_key = NO_KEY;
            if st.len > 0 {
                st.len -= 1;
            } else {
                close_editor(st);
            }
        }
        KEY_MENU if st.len > 0 => send_text(api, st),
        _ => {}
    }
    st.dirty = true;
    AppResult::Continue
}

/// A letter in the current case.
fn letter(st: &S, c: u8) -> u8 {
    if st.case == 1 {
        c.to_ascii_lowercase()
    } else {
        c
    }
}

fn open_editor(st: &mut S) {
    st.mode = M_TEXT;
    st.len = 0;
    st.tap_key = NO_KEY;
    st.case = 0;
    st.full = true;
}

fn close_editor(st: &mut S) {
    st.mode = M_LIST;
    st.tap_key = NO_KEY;
    st.full = true;
}

#[inline(never)]
fn send_text(api: &Api, st: &mut S) {
    if st.send != SEND_NONE {
        notice(st, b"Still sending", AMBER);
        return;
    }
    let id = (rand(st) as u16) | 1;
    let text = st.text;
    let call = st.b.call;
    st.send_slot = append(api, st, K_OUT, S_WAIT, id, RSSI_NONE, &call, &text[..st.len]);
    st.send_id = id;
    st.send = SEND_NOW;
    st.retried = false;
    st.sel = 0;
    st.top = 0;
    close_editor(st);
}

// --- text helpers -----------------------------------------------------------------

struct Buf {
    b: [u8; 28],
    n: usize,
}

impl Buf {
    fn new() -> Self {
        Buf { b: [0; 28], n: 0 }
    }
    #[inline(never)]
    fn s(&mut self, t: &[u8]) -> &mut Self {
        for &c in t {
            if self.n < self.b.len() {
                self.b[self.n] = c;
                self.n += 1;
            }
        }
        self
    }
    #[inline(never)]
    fn u(&mut self, v: u32, width: usize) -> &mut Self {
        let mut d = [0u8; 10];
        let (mut v, mut k) = (v, 0);
        loop {
            d[k] = b'0' + (v % 10) as u8;
            v /= 10;
            k += 1;
            if v == 0 && k >= width {
                break;
            }
        }
        while k > 0 {
            k -= 1;
            self.s(&[d[k]]);
        }
        self
    }
    fn t(&self) -> &[u8] {
        &self.b[..self.n]
    }
}

#[inline(never)]
fn put(x: i16, y: i16, t: &[u8], fg: u16, bg: u16, f: u8) -> i16 {
    let api = gapi();
    (api.draw_text)(x, y, t.as_ptr(), t.len() as u16, fg, bg, f) as i16
}

/// Right-aligned, ending at `x` (cells 5 wide in F5, 6 in F6).
#[inline(never)]
fn put_r(x: i16, y: i16, t: &[u8], fg: u16, bg: u16, f: u8) {
    let w = if f == F5 { 5 } else { 6 };
    put(x - t.len() as i16 * w, y, t, fg, bg, f);
}

#[inline(never)]
fn fill(x: i16, y: i16, w: i16, h: i16, c: u16) {
    let api = gapi();
    (api.fill_rect)(x, y, w as u16, h as u16, c);
}

/// The hint bar: keycaps and what they do, "KEY what|KEY what"; or the
/// notice, while there is one.
#[inline(never)]
fn hints(st: &S, line: &[u8]) {
    fill(0, HINT_Y, W, 128 - HINT_Y, BAR);
    if st.note_n != 0 {
        put(4, HINT_Y + 5, &st.note[..st.note_n], st.note_col, BAR, F6);
        return;
    }
    // Two lines at +1 and +10: the second one's keycaps end on row 127.
    let (mut x, mut y) = (2, HINT_Y + 1);
    for item in line.split(|&c| c == b'|') {
        let sp = item.iter().position(|&c| c == b' ').unwrap_or(item.len());
        let (k, t) = (&item[..sp], &item[(sp + 1).min(item.len())..]);
        let kw = k.len() as i16 * 5 + 3;
        let tw = t.len() as i16 * 5 + 5;
        if x + kw + tw > W {
            x = 2;
            y += 9;
        }
        fill(x, y, kw, 8, CAP);
        put(x + 2, y, k, BLACK, CAP, F5);
        x = put(x + kw + 2, y, t, SUB, BAR, F5) + 4;
    }
}

/// Where the first of two lines ends: at a space when there is one.
fn wrap(t: &[u8]) -> usize {
    if t.len() <= COLS {
        return t.len();
    }
    let mut cut = COLS;
    while cut > 0 && t[cut] != b' ' {
        cut -= 1;
    }
    if cut == 0 || t.len() - cut > COLS + 1 {
        COLS
    } else {
        cut
    }
}

/// Two lines of up to 26 in F6 from `y`, on `bg`.
#[inline(never)]
fn two_lines(x: i16, y: i16, t: &[u8], fg: u16, bg: u16) {
    let cut = wrap(t);
    put(x, y, &t[..cut], fg, bg, F6);
    let mut rest = &t[cut..];
    if rest.first() == Some(&b' ') {
        rest = &rest[1..];
    }
    put(x, y + 10, &rest[..rest.len().min(COLS)], fg, bg, F6);
}

// --- drawing -----------------------------------------------------------------------

#[inline(never)]
fn draw(api: &Api) -> AppResult {
    let st = s();
    // Draws can take a while: keep the modem's FIFO drained.
    if (st.full || st.dirty) && rx_poll(api, st) == 1 {
        on_frame(api, st);
    }
    if st.full {
        fill(0, 0, W, 128, BLACK);
        put(3, 0, b"Messages", WHITE, BLACK, F6);
        let mut f = [0u8; 12];
        let n = (api.fmt_freq)(st.b.rx_hz, f.as_mut_ptr()) as usize;
        put_r(157, 1, &f[..n.min(12)], SUB, BLACK, F5);
        fill(0, 10, W, 1, ACCENT);
        st.hint = true;
        st.dirty = true;
    }
    st.full = false;
    if st.hint {
        st.hint = false;
        let line: &[u8] = match st.mode {
            M_LIST => b"MENU write|^v scroll|# call|EXIT",
            _ => match st.case {
                0 => b"MENU send|EXIT del|* abc",
                1 => b"MENU send|EXIT del|* 123",
                _ => b"MENU send|EXIT del|* ABC",
            },
        };
        hints(st, line);
    }
    if st.dirty {
        st.dirty = false;
        if st.mode == M_LIST {
            draw_list(api, st);
        } else {
            draw_editor(st);
        }
    }
    send_due(api, st);
    AppResult::Continue
}

#[inline(never)]
fn draw_list(api: &Api, st: &S) {
    if st.count == 0 {
        fill(0, LIST_Y, W, HINT_Y - LIST_Y, BLACK);
        put(4, 40, b"No messages yet", WHITE, BLACK, F6);
        put(4, 56, b"MENU writes one to all.", SUB, BLACK, F5);
        put(4, 66, b"Texts come in while", SUB, BLACK, F5);
        put(4, 76, b"this app is open.", SUB, BLACK, F5);
        return;
    }
    for k in 0..CARDS {
        let i = st.top + k;
        let y = LIST_Y + k as i16 * CARD_H;
        if i >= st.count {
            fill(0, y, W, CARD_H, BLACK);
            continue;
        }
        card(api, st, y, i);
    }
    // The scroll bar, on the right edge.
    if st.count > CARDS {
        let h = (HINT_Y - LIST_Y - 2) as u32;
        let len = (h * CARDS as u32 / st.count as u32).max(6) as i16;
        let pos = ((h - len as u32) * st.top as u32 / (st.count - CARDS) as u32) as i16;
        fill(W - 2, LIST_Y, 2, h as i16 + 2, BLACK);
        fill(W - 2, LIST_Y + 1 + pos, 2, len, DIM);
    }
}

/// One message: who and when, then the text on two lines.
#[inline(never)]
fn card(api: &Api, st: &S, y: i16, i: u16) {
    let mut r = [0u8; HEAD];
    (api.nor_read)(rec_addr(slot_of(st, i)), r.as_mut_ptr(), HEAD as u32);
    let bg = if i == st.sel { SEL } else { BLACK };
    fill(0, y, W - 2, CARD_H, bg);
    fill(0, y + CARD_H - 1, W - 2, 1, if i == st.sel { ACCENT } else { EDGE });
    let out = r[R_KIND] == K_OUT;
    let mut call = [0u8; CALL_LEN];
    call.copy_from_slice(&r[R_CALL..R_CALL + CALL_LEN]);
    let mut x = if out {
        put(3, y + 1, b"Me", ACCENT, bg, F5)
    } else {
        put(3, y + 1, &call[..call_len(&call)], CYAN, bg, F5)
    };
    // Local time, when the clock is set.
    let utc = u32::from_le_bytes([r[R_UTC], r[R_UTC + 1], r[R_UTC + 2], r[R_UTC + 3]]);
    if utc != 0 && utc != u32::MAX {
        let local = (utc as i32 + st.b.tz as i32 * 1800) as u32 % 86_400;
        let mut b = Buf::new();
        b.u(local / 3600, 2).s(b":").u(local / 60 % 60, 2);
        x = put(x + 6, y + 1, b.t(), SUB, bg, F5);
    }
    let _ = x;
    let mut b = Buf::new();
    let col = if out {
        match r[R_STAT] {
            S_ACK => {
                b.s(b"OK ").s(&call[..call_len(&call).min(8)]);
                GREEN
            }
            S_NOACK => {
                b.s(b"No ACK");
                RED
            }
            _ => {
                b.s(if st.send != SEND_NONE && slot_of(st, i) == st.send_slot { &b"Sending"[..] } else { &b"Sent"[..] });
                AMBER
            }
        }
    } else {
        b.s(b"-").u((200 - r[R_RSSI] as i32).max(0) as u32, 1).s(b" dBm");
        SUB
    };
    put_r(W - 4, y + 1, b.t(), col, bg, F5);
    let n = (r[R_LEN] as usize).min(TEXT_LEN);
    two_lines(3, y + 10, &r[R_TEXT..R_TEXT + n], WHITE, bg);
}

#[inline(never)]
fn draw_editor(st: &S) {
    fill(0, LIST_Y, W, HINT_Y - LIST_Y, BLACK);
    let max = TEXT_LEN;
    let mut b = Buf::new();
    b.s(b"To all, from ").s(&st.b.call[..call_len(&st.b.call)]);
    put(4, 15, b.t(), SUB, BLACK, F5);
    // The box.
    let (bx, by, bw, bh) = (2, 36, W - 4, 30);
    fill(bx, by, bw, 1, EDGE);
    fill(bx, by + bh - 1, bw, 1, EDGE);
    fill(bx, by, 1, bh, EDGE);
    fill(bx + bw - 1, by, 1, bh, EDGE);
    let t = &st.text[..st.len];
    let cut = if st.len > COLS { COLS } else { st.len };
    put(6, by + 4, &t[..cut], WHITE, BLACK, F6);
    put(6, by + 15, &t[cut..], WHITE, BLACK, F6);
    // The cursor, or the letter still changing.
    let (row, col) = if st.tap_key != NO_KEY && st.len > 0 {
        ((st.len - 1) / COLS, (st.len - 1) % COLS)
    } else {
        (st.len / COLS, st.len % COLS)
    };
    let (cx, cy) = (6 + col as i16 * 6, by + 4 + row as i16 * 11);
    if st.tap_key != NO_KEY && st.len > 0 {
        put(cx, cy, &[st.text[st.len - 1]], BLACK, ACCENT, F6);
    } else if st.len < max {
        fill(cx, cy + 9, 6, 2, ACCENT);
    }
    // Case and count.
    let mut b = Buf::new();
    b.u(st.len as u32, 1).s(b"/").u(max as u32, 1);
    put_r(W - 4, 72, b.t(), SUB, BLACK, F5);
    put(4, 72, CASE_TEXT[st.case as usize], CYAN, BLACK, F5);
    if st.tap_key != NO_KEY {
        put(30, 72, GROUPS[st.tap_key as usize], DIM, BLACK, F5);
    }
}
