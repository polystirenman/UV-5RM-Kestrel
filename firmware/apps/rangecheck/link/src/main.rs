#![no_std]
#![no_main]

//! RANGE CHECK, part 2 of 2 (the start part reads the VFO): a two-radio
//! link test, the counterpart of a Range Check app on other radios of
//! the same chip family. Same packet, same timing, so this radio and those
//! (or two of either) test each other.
//!
//! Both radios sit in RX on the VFO frequency, listening for a short 1200 bd
//! FSK packet from the RF chip's modem. MENU sends a PING; the other radio
//! measures it and answers with a PONG carrying that RSSI, its noise floor,
//! battery and callsign. This radio then shows Link OK with both directions:
//! Up = how the other radio heard me, Down = how I heard it.
//!
//! Pages (UP / DOWN): main, graph, stats, setup.
//! Keys: MENU ping · * auto interval (off 1 3 5 10 s) · 1 pitch follows the
//! signal · 2 silent reply · 3 mute · 5 TX power (VFO, low, mid, high) ·
//! 0 clear · EXIT quit. (PTT stays the radio's own: it is not an app key.)
//!
//! The modem is driven through the firmware's register gateway (the
//! `correct_measured_freq_word` entry, repurposed): reg << 16 | value, bit
//! 31 set to write. The register values are the BK4819 FSK settings that
//! packet format uses; this radio's chip has the same modem.

#[path = "../../common.rs"]
mod common;

use bf5rh_abi::{Api, AppEvent, AppResult};
use common::*;

// --- keys, fonts, colours -----------------------------------------------------

const KIND_SINGLE: u8 = 2;
const KEY_STAR: u8 = 10;
const KEY_MENU: u8 = 12;
const KEY_EXIT: u8 = 13;
const KEY_UP: u8 = 14;
const KEY_DOWN: u8 = 15;

const F5: u8 = 0;
const F6: u8 = 1;
const FQ: u8 = 3;

const BLACK: u16 = 0x0000;
const WHITE: u16 = 0xFFFF;
const ACCENT: u16 = 0x249F;
const CYAN: u16 = 0x069C;
const GREEN: u16 = 0x07E0;
const AMBER: u16 = 0xFE40;
const RED: u16 = 0xF8A0;
const SURF: u16 = 0x10A3;
const SUB: u16 = 0x9CF3;
const DIM: u16 = 0x4208;
const DARK: u16 = 0x2104;
const BAR: u16 = 0x0861;
const CAP: u16 = 0xBDF7;
/// Chip and idle card edges, the main screen's.
const EDGE: u16 = 0x4A4A;

const W: i16 = 160;
const HINT_Y: i16 = 110;

// --- protocol (packet v2) ------------------------------------

const PKT_WORDS: usize = 12;
const MAGIC: u16 = 0x52C8;
const W_TYPE: usize = 1;
const W_ID: usize = 2;
const W_PEER: usize = 3;
const W_RSSI: usize = 4;
const W_NOISE: usize = 5;
const W_BATT: usize = 6;
const W_CALL: usize = 7;
const W_CRC: usize = 11;
const PING: u8 = 1;
const PONG: u8 = 2;

/// PING start to PONG, at most (100 us units).
const REPLY: u32 = 25_000;
/// The answering radio waits this long for the pinger to be back in RX.
const TURN_MS: u32 = 200;
/// Extra turnaround when the answer note is skipped.
const QUIET_MS: u32 = 150;
const RSSI_NONE: i16 = -200;
const HIST: usize = 30;
const LOSS_WIN: usize = 20;

const ST_READY: u8 = 0;
const ST_WAIT: u8 = 1;
const ST_OK: u8 = 2;
const ST_LOST: u8 = 3;
const ST_ANSWERED: u8 = 4;
const ST_TXOFF: u8 = 5;
const STATE_TEXT: [&[u8]; 6] = [b"Ready", b"Pinging", b"Link OK", b"No reply", b"Answered", b"TX off"];
const STATE_COL: [u16; 6] = [SUB, AMBER, GREEN, RED, CYAN, RED];

const PG_MAIN: u8 = 0;
const PG_GRAPH: u8 = 1;
const PG_STATS: u8 = 2;
const PG_SETUP: u8 = 3;

const F_PITCH: u8 = 1;
const F_SILENT: u8 = 2;
const F_MUTE: u8 = 4;
const AUTO_S: [u32; 5] = [0, 1, 3, 5, 10];
const AUTO_TEXT: [&[u8]; 5] = [b"Off", b"1 s", b"3 s", b"5 s", b"10 s"];
const POWER_TEXT: [&[u8]; 4] = [b"VFO", b"Low", b"Mid", b"High"];
/// set_power codes for Low, Mid, High.
const POWER_RAW: [u8; 3] = [1, 2, 0];


// --- the FSK modem (BK4819 registers) -----------

/// Tone2 on, 1200 bd, FSK on, CRC on, 24-byte packets, FIFO thresholds;
/// interrupts off, modem reset (7-byte preamble, 4-byte sync).
const SETUP: [(u8, u16); 8] = [
    (0x70, 0x00C3),
    (0x72, 0x3065),
    (0x58, 0x00C1),
    (0x5C, 0x5665),
    (0x5D, ((PKT_WORDS * 2 - 1) as u16) << 8),
    (0x5E, 0x3204),
    (0x3F, 0x0000),
    (0x59, 0x0068),
];
/// RX: interrupts cleared, FSK RX finished + FIFO almost full on, RX FIFO
/// cleared, scramble + RX on.
const RX_ARM: [(u8, u16); 4] = [(0x02, 0x0000), (0x3F, 0x3000), (0x59, 0x4068), (0x59, 0x3068)];
const IRQ_ALMOST_FULL: u16 = 1 << 12;
const IRQ_RX_DONE: u16 = 1 << 13;

const CHIME_OK: [u16; 3] = [1047, 1319, 1568];
const CHIME_LOST: [u16; 2] = [784, 523];
const CHIME_PING: [u16; 1] = [1047];

// --- state ---------------------------------------------------------------------

#[derive(Clone, Copy)]
struct Stat {
    min: i16,
    max: i16,
    sum: i32,
    n: u16,
}

const STAT0: Stat = Stat { min: 0, max: 0, sum: 0, n: 0 };

struct S {
    page: u8,
    state: u8,
    seq: u8,
    b: Boot,
    saved: [u8; 3],
    full: bool,
    dirty: bool,
    want_ping: bool,
    /// A PING heard, to answer after the screen shows it: (ID, seq, RSSI).
    reply: Option<(u16, u8, i16)>,
    up: i16,
    down: i16,
    rx_rssi: i16,
    noise: i16,
    r_noise: i16,
    r_batt: u16,
    rtt: u16,
    t0: u32,
    next_auto: u32,
    t_noise: u32,
    t_light: u32,
    sent: u16,
    ok: u16,
    answered: u16,
    st: [Stat; 2],
    h_up: [u8; HIST],
    h_dn: [u8; HIST],
    h_n: usize,
    idx: usize,
    pkt: [u16; PKT_WORDS],
    r_call: [u8; CALL_LEN],
}

static mut ST: S = S {
    page: 0,
    state: ST_READY,
    seq: 0,
    b: BOOT0,
    saved: [0; 3],
    full: true,
    dirty: true,
    want_ping: false,
    reply: None,
    up: RSSI_NONE,
    down: RSSI_NONE,
    rx_rssi: RSSI_NONE,
    noise: RSSI_NONE,
    r_noise: RSSI_NONE,
    r_batt: 0,
    rtt: 0,
    t0: 0,
    next_auto: 0,
    t_noise: 0,
    t_light: 0,
    sent: 0,
    ok: 0,
    answered: 0,
    st: [STAT0; 2],
    h_up: [0; HIST],
    h_dn: [0; HIST],
    h_n: 0,
    idx: 0,
    pkt: [0; PKT_WORDS],
    r_call: [0; CALL_LEN],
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
    // enter_rx would have the firmware poll the squelch, which this app
    // reads itself; the modem's interrupt flags are the app's alone.
    (api.set_holds_rx)(false);
    rx_arm(api, st);
}

fn fsk_off(api: &Api) {
    seq(api, &[(0x3F, 0), (0x59, 0), (0x58, 0), (0x70, 0)]);
}

/// Takes over from the start part: the VFO, settings and callsign.
#[inline(never)]
fn enter(api: &Api) -> AppResult {
    let st = s();
    if (api.handoff_read)(&mut st.b as *mut Boot as *mut u8, BOOT_LEN as u16) as usize != BOOT_LEN {
        return AppResult::Exit;
    }
    st.saved = [st.b.auto, st.b.flags, st.b.pwr];
    rx_on(api, st);
    let t = now();
    st.t_noise = t;
    st.next_auto = t;
    AppResult::Continue
}

fn leave(api: &Api) {
    let st = s();
    fsk_off(api);
    (api.set_backlight_hold)(false);
    let cur = [st.b.auto, st.b.flags, st.b.pwr];
    if cur != st.saved {
        let b = [SAVE_MAGIC[0], SAVE_MAGIC[1], cur[0], cur[1], cur[2]];
        if (api.nor_erase_sector)(SAVE_ADDR) {
            (api.nor_write)(SAVE_ADDR, b.as_ptr(), 5);
        }
        st.saved = cur;
    }
}

/// Local notes (the speaker only, never transmitted), each `+ shift` Hz;
/// the receiver and modem set up again after. False, touching nothing,
/// when muted.
#[inline(never)]
fn chime(api: &Api, st: &mut S, notes: &[u16], len: u32, shift: i32) -> bool {
    if st.b.flags & F_MUTE != 0 {
        return false;
    }
    seq(api, &[(0x3F, 0), (0x59, 0x0068)]);
    // The tone oscillator on the sidetone path, as the firmware's beeps.
    let g = rd(api, 0x70);
    wr(api, 0x70, (g & 0x70FF) | 0x8000 | (60 << 8));
    seq(api, &[(0x30, 0), (0x30, 0x0302), (0x47, 0x6040 | 0x0300), (0x48, 0xB800 | (10 << 4) | 2)]);
    for (i, &n) in notes.iter().enumerate() {
        let hz = (n as i32 + shift) as u32;
        wr(api, 0x71, (hz * 1_032_444 / 100_000) as u16);
        if i == 0 {
            ms(api, 2);
            (api.set_speaker)(true);
        }
        ms(api, len + 15);
    }
    (api.set_speaker)(false);
    seq(api, &[(0x71, 0), (0x70, 0)]);
    rx_on(api, st);
    true
}

fn crc16(p: &[u16; PKT_WORDS]) -> u16 {
    let mut crc: u16 = 0;
    for &w in &p[..W_CRC] {
        for b in [w as u8, (w >> 8) as u8] {
            crc ^= (b as u16) << 8;
            for _ in 0..8 {
                crc = if crc & 0x8000 != 0 { (crc << 1) ^ 0x1021 } else { crc << 1 };
            }
        }
    }
    crc
}

fn batt_cv(api: &Api, st: &S) -> u16 {
    ((api.battery_raw12_avg)() as u32 * 760 / st.b.cal as u32) as u16
}

/// Keys up on the VFO (its TX frequency and tone, the chosen power), sends
/// one packet, back to RX. False if the radio would not transmit.
#[inline(never)]
fn send(api: &Api, st: &mut S, typ: u8, sq: u8, peer: u16, rssi: i16) -> bool {
    let mut p = [0u16; PKT_WORDS];
    p[0] = MAGIC;
    p[W_TYPE] = (typ as u16) << 8 | sq as u16;
    p[W_ID] = st.b.id;
    p[W_PEER] = peer;
    p[W_RSSI] = rssi as u16;
    p[W_NOISE] = st.noise as u16;
    p[W_BATT] = batt_cv(api, st);
    for i in 0..CALL_LEN / 2 {
        p[W_CALL + i] = st.b.call[2 * i] as u16 | (st.b.call[2 * i + 1] as u16) << 8;
    }
    p[W_CRC] = crc16(&p);

    if st.b.locked {
        return false;
    }
    (api.set_tx_freq)(st.b.tx_hz);
    (api.set_power)(if st.b.pwr == 0 { st.b.own_pwr } else { POWER_RAW[st.b.pwr as usize - 1] });
    (api.set_subaudio_tx)(st.b.tone_tx);
    // TX allowed only for this key-up: the PTT key stays off meanwhile.
    (api.set_tx_enabled)(true);
    (api.set_ptt)(true);
    (api.set_tx_enabled)(false);
    let ok = (api.tx_state)() & 1 != 0;
    if ok {
        seq(api, &SETUP);
        ms(api, 30);
        seq(api, &[(0x3F, 0x8000), (0x59, 0x8068), (0x59, 0x0068)]);
        for &w in &p {
            wr(api, 0x5F, w);
        }
        ms(api, 20);
        wr(api, 0x59, 0x2868);
        // TX finished: about 3 ms a word plus the preamble; 0.7 s at most.
        let mut t = 136;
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

/// Drains the modem: 0 waiting, 1 a packet in `st.pkt`, 2 a bad one.
fn rx_poll(api: &Api, st: &mut S) -> u8 {
    let mut guard = 8;
    while guard > 0 && rd(api, 0x0C) & 1 != 0 {
        guard -= 1;
        wr(api, 0x02, 0);
        let irq = rd(api, 0x02);
        if irq & (IRQ_ALMOST_FULL | IRQ_RX_DONE) != 0 {
            if st.rx_rssi == RSSI_NONE {
                st.rx_rssi = dbm(api); // mid-packet: the carrier is up
            }
            let n = if irq & IRQ_RX_DONE != 0 { PKT_WORDS - st.idx } else { 4 };
            for _ in 0..n {
                let w = rd(api, 0x5F);
                if st.idx < PKT_WORDS {
                    st.pkt[st.idx] = w;
                    st.idx += 1;
                }
            }
        }
    }
    if st.idx < PKT_WORDS {
        0
    } else if rd(api, 0x0B) & 0x0010 != 0 {
        2
    } else {
        1
    }
}

fn light(api: &Api, st: &mut S) {
    (api.set_backlight_hold)(true);
    st.t_light = now() | 1;
}

fn on_packet(api: &Api, st: &mut S) {
    let p = st.pkt;
    let heard = st.rx_rssi;
    let typ = (p[W_TYPE] >> 8) as u8;
    let bad = p[0] != MAGIC
        || p[W_CRC] != crc16(&p)
        || p[W_ID] == st.b.id
        || (typ != PING && typ != PONG)
        || (typ == PONG
            && (st.state != ST_WAIT || st.want_ping || p[W_PEER] != st.b.id || p[W_TYPE] as u8 != st.seq));
    if bad {
        rx_arm(api, st);
        return;
    }
    for i in 0..CALL_LEN {
        let c = (p[W_CALL + i / 2] >> (8 * (i % 2))) as u8;
        st.r_call[i] = if (b' '..=b'~').contains(&c) { c } else { 0 };
    }
    st.r_batt = p[W_BATT];
    st.r_noise = p[W_NOISE] as i16;
    st.down = heard;
    st.dirty = true;
    light(api, st);

    if typ == PING {
        st.up = RSSI_NONE;
        st.answered = st.answered.wrapping_add(1);
        st.state = ST_ANSWERED;
        // Answering comes first: a PING of ours not sent yet is dropped.
        st.want_ping = false;
        // Answered after the next draw shows who it was.
        st.reply = Some((p[W_ID], p[W_TYPE] as u8, heard));
        rx_arm(api, st);
        return;
    }

    // The PONG for our PING.
    st.up = p[W_RSSI] as i16;
    st.rtt = (now().wrapping_sub(st.t0) / 10) as u16;
    st.ok = st.ok.wrapping_add(1);
    st.state = ST_OK;
    stat_add(&mut st.st[0], st.up);
    stat_add(&mut st.st[1], st.down);
    hist_push(st);
    // Pitch follows the weaker direction: -100 dBm normal, 10 Hz a dB.
    let mut shift = 0;
    if st.b.flags & F_PITCH != 0 {
        shift = ((st.up.min(st.down) as i32 + 100).clamp(-30, 30)) * 10;
    }
    if !chime(api, st, &CHIME_OK, 70, shift) {
        rx_arm(api, st);
    }
}

fn stat_add(s: &mut Stat, v: i16) {
    if s.n == 0 || v < s.min {
        s.min = v;
    }
    if s.n == 0 || v > s.max {
        s.max = v;
    }
    s.sum += v as i32;
    s.n += 1;
}

/// dBm + 200 (1..255), 0 = lost.
fn code(dbm: i16) -> u8 {
    if dbm == RSSI_NONE {
        0
    } else {
        (dbm + 200).clamp(1, 255) as u8
    }
}

fn hist_push(st: &mut S) {
    if st.h_n == HIST {
        for i in 1..HIST {
            st.h_up[i - 1] = st.h_up[i];
            st.h_dn[i - 1] = st.h_dn[i];
        }
        st.h_n -= 1;
    }
    st.h_up[st.h_n] = code(st.up);
    st.h_dn[st.h_n] = code(st.down);
    st.h_n += 1;
}

/// (lost, counted) over the last LOSS_WIN pings.
fn loss(st: &S) -> (u32, u32) {
    let n = st.h_n.min(LOSS_WIN);
    let lost = st.h_up[st.h_n - n..st.h_n].iter().filter(|&&c| c == 0).count();
    (lost as u32, n as u32)
}

fn start_ping(st: &mut S) {
    st.want_ping = true;
    st.state = ST_WAIT;
    st.t0 = now();
    st.dirty = true;
}

/// The PING itself, from draw: the screen already says "Pinging".
#[inline(never)]
fn ping(api: &Api, st: &mut S) {
    st.want_ping = false;
    st.seq = st.seq.wrapping_add(1);
    st.t0 = now();
    let sq = st.seq;
    if send(api, st, PING, sq, 0, 0) {
        st.sent = st.sent.wrapping_add(1);
    } else {
        st.state = ST_TXOFF;
    }
    st.dirty = true;
}

#[inline(never)]
fn tick(api: &Api) -> AppResult {
    let st = s();
    match rx_poll(api, st) {
        1 => on_packet(api, st),
        2 => rx_arm(api, st),
        _ => {}
    }
    let t = now();
    if st.state == ST_WAIT && !st.want_ping && t.wrapping_sub(st.t0) >= REPLY {
        st.state = ST_LOST;
        st.up = RSSI_NONE;
        st.down = RSSI_NONE;
        st.rtt = 0;
        hist_push(st);
        st.dirty = true;
        chime(api, st, &CHIME_LOST, 120, 0);
    }
    if st.b.auto > 0
        && st.state != ST_WAIT
        && st.reply.is_none()
        && t.wrapping_sub(st.next_auto) as i32 >= 0
    {
        st.next_auto = t + AUTO_S[st.b.auto as usize] * 10_000 + (t & 255) * 10;
        start_ping(st);
    }
    // Noise floor every 250 ms, while idle with the squelch closed: falls
    // fast, rises slowly, so a passing carrier barely moves it.
    if t.wrapping_sub(st.t_noise) >= 2_500 {
        st.t_noise = t;
        if st.idx == 0 && rd(api, 0x0C) & 2 == 0 {
            let x = dbm(api);
            st.noise = if st.noise == RSSI_NONE {
                x
            } else if x < st.noise {
                (st.noise + x) >> 1
            } else {
                st.noise + ((x - st.noise) >> 4)
            };
            if st.page == PG_STATS {
                st.dirty = true;
            }
        }
    }
    if st.t_light != 0 && t.wrapping_sub(st.t_light) >= 100_000 {
        st.t_light = 0;
        (api.set_backlight_hold)(false);
    }
    AppResult::Continue
}

#[inline(never)]
fn key(api: &Api, id: u8, kind: u8) -> AppResult {
    if kind != KIND_SINGLE {
        return AppResult::Continue;
    }
    let st = s();
    match id {
        KEY_UP | KEY_DOWN => {
            st.page = (st.page + if id == KEY_UP { 3 } else { 1 }) & 3;
            st.full = true;
        }
        KEY_MENU => {
            if st.state != ST_WAIT && st.reply.is_none() {
                start_ping(st);
            }
        }
        KEY_STAR => {
            st.b.auto = if st.b.auto + 1 < 5 { st.b.auto + 1 } else { 0 };
            st.next_auto = now();
        }
        1..=3 => st.b.flags ^= 1 << (id - 1),
        5 => st.b.pwr = (st.b.pwr + 1) & 3,
        0 => {
            st.sent = 0;
            st.ok = 0;
            st.answered = 0;
            st.st = [STAT0; 2];
            st.h_n = 0;
            st.up = RSSI_NONE;
            st.down = RSSI_NONE;
            st.rtt = 0;
            if st.state != ST_WAIT {
                st.state = ST_READY;
            }
        }
        KEY_EXIT => {
            leave(api);
            return AppResult::Exit;
        }
        _ => return AppResult::Continue,
    }
    st.dirty = true;
    AppResult::Continue
}

// --- text ------------------------------------------------------------------------

struct Buf {
    b: [u8; 24],
    n: usize,
}

impl Buf {
    fn new() -> Buf {
        Buf { b: [0; 24], n: 0 }
    }
    #[inline(never)]
    fn ch(&mut self, c: u8) {
        if self.n < 24 {
            self.b[self.n] = c;
            self.n += 1;
        }
    }
    #[inline(never)]
    fn s(&mut self, t: &[u8]) {
        for &c in t {
            if c == 0 {
                break;
            }
            self.ch(c);
        }
    }
    #[inline(never)]
    fn u(&mut self, v: u32) {
        let mut tmp = [0u8; 12];
        let n = unsafe { ((*API_PTR).fmt_u32)(v, tmp.as_mut_ptr()) } as usize;
        self.s(&tmp[..n.min(12)]);
    }
    #[inline(never)]
    fn i(&mut self, v: i32) {
        if v < 0 {
            self.ch(b'-');
        }
        self.u(v.unsigned_abs());
    }
    /// "-87 S7", "-80 S9+13", or "---".
    #[inline(never)]
    fn dbm_s(&mut self, d: i16) {
        if d == RSSI_NONE {
            self.s(b"---");
            return;
        }
        self.i(d as i32);
        self.s(b" S");
        let (mut v, mut n) = (-93i16, 9u8);
        while d < v && n > 0 {
            v -= 6;
            n -= 1;
        }
        self.ch(b'0' + n);
        if d > -93 {
            self.ch(b'+');
            self.u((d + 93) as u32);
        }
    }
    #[inline(never)]
    fn snr(&mut self, d: i16, f: i16) {
        if d == RSSI_NONE || f == RSSI_NONE {
            self.s(b"--");
        } else {
            self.i((d - f) as i32);
        }
    }
    /// "lost/n pct%" (or just "pct%"), "---" before any ping.
    #[inline(never)]
    fn loss(&mut self, st: &S, full: bool) {
        let (lost, n) = loss(st);
        if n == 0 {
            self.s(b"---");
            return;
        }
        if full {
            self.u(lost);
            self.ch(b'/');
            self.u(n);
            self.ch(b' ');
        }
        self.u(lost * 100 / n);
        self.ch(b'%');
    }
    /// "min/avg/max", "---" when empty.
    #[inline(never)]
    fn stat(&mut self, s: &Stat) {
        if s.n == 0 {
            self.s(b"---");
            return;
        }
        self.i(s.min as i32);
        self.ch(b'/');
        // Average, floored as the other app does.
        self.i(((s.sum + 200 * s.n as i32) as u32 / s.n as u32) as i32 - 200);
        self.ch(b'/');
        self.i(s.max as i32);
    }
    /// "7.82V" from 10 mV units.
    #[inline(never)]
    fn volts(&mut self, cv: u16) {
        self.u(cv as u32 / 100);
        self.ch(b'.');
        self.ch(b'0' + (cv / 10 % 10) as u8);
        self.ch(b'0' + (cv % 10) as u8);
        self.ch(b'V');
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

/// A rounded outline, the main screen's cards and chips.
#[inline(never)]
fn outline(x: i16, y: i16, w: i16, h: i16, c: u16) {
    fill(x + 2, y, w - 4, 1, c);
    fill(x + 2, y + h - 1, w - 4, 1, c);
    fill(x, y + 2, 1, h - 4, c);
    fill(x + w - 1, y + 2, 1, h - 4, c);
    for (cx, cy) in [(x + 1, y + 1), (x + w - 2, y + 1), (x + 1, y + h - 2), (x + w - 2, y + h - 2)] {
        fill(cx, cy, 1, 1, c);
    }
}

/// An outlined chip at `x`, 11 high, text in F6 (drawn first: its cell
/// would cover the bottom edge); returns its right edge.
#[inline(never)]
fn chip(x: i16, y: i16, t: &[u8], c: u16, bg: u16) -> i16 {
    let w = t.len() as i16 * 6 + 4;
    put(x + 2, y + 1, t, c, bg, F6);
    fill(x + 1, y, w - 2, 1, c);
    fill(x + 1, y + 10, w - 2, 1, c);
    fill(x, y + 1, 1, 9, c);
    fill(x + w - 1, y + 1, 1, 9, c);
    x + w
}

/// The hint bar: keycaps and what they do, "KEY what|KEY what".
fn hints(line: &[u8]) {
    fill(0, HINT_Y, W, 128 - HINT_Y, BAR);
    let (mut x, mut y) = (2, HINT_Y + 2);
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

/// A row: label left (SUB), value right (WHITE), on black.
#[inline(never)]
fn row(y: i16, label: &[u8], v: &[u8]) {
    // Painted over the old row; only the gap between is filled.
    let x = put(4, y + 1, label, SUB, BLACK, F6);
    fill(x, y, 156 - v.len() as i16 * 6 - x, 11, BLACK);
    put_r(156, y + 1, v, WHITE, BLACK, F6);
}

// --- drawing -----------------------------------------------------------------------

#[inline(never)]
fn draw(api: &Api) -> AppResult {
    let st = s();
    // Draws can take a while: keep the modem's FIFO drained.
    if st.full || st.dirty {
        if rx_poll(api, st) == 1 {
            on_packet(api, st);
        }
    }
    if st.full {
        fill(0, 0, W, 128, BLACK);
        put(3, 0, b"Range check", WHITE, BLACK, F6);
        fill(0, 10, W, 1, ACCENT);
        match st.page {
            PG_MAIN => hints(b"MENU ping|^v page|* auto|0 clear|EXIT"),
            PG_SETUP => hints(b"* auto|1-3 on/off|5 power|^v page"),
            _ => hints(b"MENU ping|^v page|0 clear|EXIT"),
        }
    }
    if st.full || st.dirty {
        let full = st.full;
        st.full = false;
        st.dirty = false;
        draw_top(st);
        match st.page {
            PG_MAIN => draw_main(st, full),
            PG_GRAPH => draw_graph(st),
            PG_STATS => draw_stats(api, st),
            _ => draw_setup(st),
        }
    }
    // Sent from here, after the screen shows what is happening.
    if st.want_ping {
        ping(api, st);
    } else if let Some((peer, sq, heard)) = st.reply.take() {
        if st.b.flags & F_SILENT != 0 || !chime(api, st, &CHIME_PING, 50, 0) {
            ms(api, QUIET_MS);
        }
        ms(api, TURN_MS);
        if !send(api, st, PONG, sq, peer, heard) {
            st.state = ST_TXOFF;
        }
        st.dirty = true;
    }
    AppResult::Continue
}

/// Title bar, right: the TX power and one dot per page.
#[inline(never)]
fn draw_top(st: &S) {
    let t = POWER_TEXT[st.b.pwr as usize];
    fill(84, 1, 54 - t.len() as i16 * 5, 8, BLACK);
    put_r(138, 1, t, SUB, BLACK, F5);
    for p in 0..4 {
        fill(142 + p * 4, 4, 3, 3, if p as u8 == st.page { WHITE } else { DIM });
    }
}

const CARD_Y: i16 = 13;
const CARD_H: i16 = 45;

#[inline(never)]
fn draw_main(st: &S, full: bool) {
    let col = STATE_COL[st.state as usize];
    let edge = if st.state == ST_READY { EDGE } else { col };
    if full {
        fill(1, CARD_Y + 1, W - 2, CARD_H - 2, SURF);
    }
    outline(1, CARD_Y, W - 2, CARD_H, edge);
    // The state, and who: the peer's callsign.
    let y = CARD_Y + 3;
    fill(4, y, W - 8, 11, SURF);
    chip(5, y, STATE_TEXT[st.state as usize], col, SURF);
    let mut t = Buf::new();
    if st.r_call[0] != 0 {
        if st.state == ST_ANSWERED {
            t.s(b"from ");
        }
        t.s(&st.r_call);
    }
    put_r(155, y + 1, t.t(), WHITE, SURF, F6);
    // The frequency, right-aligned, tall digits.
    if full {
        t = Buf::new();
        let hz = st.b.rx_hz;
        t.u(hz / 1_000_000);
        t.ch(b'.');
        let k = hz / 1000 % 1000;
        t.ch(b'0' + (k / 100) as u8);
        t.ch(b'0' + (k / 10 % 10) as u8);
        t.ch(b'0' + (k % 10) as u8);
        put(136 - t.n as i16 * 9, CARD_Y + 16, t.t(), WHITE, SURF, FQ);
        put(139, CARD_Y + 24, b"MHz", SUB, SURF, F5);
    }
    // Auto, and the peer's battery.
    let y = CARD_Y + 34;
    fill(4, y, W - 8, 8, SURF);
    t = Buf::new();
    t.s(b"Auto ");
    t.s(AUTO_TEXT[st.b.auto as usize]);
    if st.b.tx_hz != st.b.rx_hz {
        t.s(b"  shift");
    }
    put(6, y, t.t(), SUB, SURF, F5);
    if st.r_batt > 0 {
        t = Buf::new();
        t.volts(st.r_batt);
        put_r(155, y, t.t(), SUB, SURF, F5);
    }

    // Both directions: meter and level.
    dir_row(61, b"Up", st.up, ACCENT);
    dir_row(73, b"Down", st.down, AMBER);
    // SNR: up against the peer's floor, down against mine.
    t = Buf::new();
    t.snr(st.up, st.r_noise);
    t.s(b" / ");
    t.snr(st.down, st.noise);
    t.s(b" dB");
    row(86, b"SNR", t.t());
    // Loss over the last 20, round trip.
    t = Buf::new();
    t.s(b"Loss ");
    t.loss(st, false);
    fill(0, 98, W, 11, BLACK);
    put(4, 99, t.t(), SUB, BLACK, F6);
    if st.rtt > 0 {
        t = Buf::new();
        t.s(b"RTT ");
        t.u(st.rtt as u32);
        t.s(b" ms");
        put_r(156, 99, t.t(), WHITE, BLACK, F6);
    }
}

#[inline(never)]
fn dir_row(y: i16, label: &[u8], d: i16, c: u16) {
    put(4, y + 1, label, SUB, BLACK, F6);
    let bar = if d == RSSI_NONE { 0 } else { ((d as i32 + 130).clamp(0, 90) * 64 / 90) as i16 };
    fill(34, y + 3, bar, 5, c);
    fill(34 + bar, y + 3, 64 - bar, 5, DARK);
    let mut t = Buf::new();
    t.dbm_s(d);
    fill(98, y, 58 - t.n as i16 * 6, 11, BLACK);
    put_r(156, y + 1, t.t(), if d == RSSI_NONE { DIM } else { WHITE }, BLACK, F6);
}

/// The last 30 pings, oldest left: up wide, down thin, 1 px a dB from -130
/// dBm; a lost ping is a red mark on the floor. Dots at -100 and -70.
#[inline(never)]
fn draw_graph(st: &S) {
    const BASE: i16 = 106;
    fill(0, 12, W, BASE - 11, BLACK);
    put(4, 13, b"Up", ACCENT, BLACK, F5);
    put(18, 13, b"Down", AMBER, BLACK, F5);
    for (db, lab) in [(-100i16, b"-100" as &[u8]), (-70, b"-70")] {
        let y = BASE - (db + 130);
        let mut x = 2;
        while x < 156 {
            fill(x, y, 1, 1, DIM);
            x += 4;
        }
        put_r(157, y - 9, lab, DIM, BLACK, F5);
    }
    for i in 0..st.h_n {
        let x = 4 + i as i16 * 5;
        if st.h_up[i] == 0 {
            fill(x, BASE - 3, 3, 3, RED);
            continue;
        }
        for (c, w, col) in [(st.h_up[i], 3i16, ACCENT), (st.h_dn[i], 1, AMBER)] {
            let h = (c as i16 - 70).clamp(1, 90);
            fill(if w == 3 { x } else { x + 3 }, BASE - h, w, h, col);
        }
    }
}

#[inline(never)]
fn draw_stats(api: &Api, st: &S) {
    let mut t = Buf::new();
    t.u(st.ok as u32);
    t.ch(b'/');
    t.u(st.sent as u32);
    row(14, b"Replies", t.t());
    t = Buf::new();
    t.u(st.answered as u32);
    row(26, b"Answered", t.t());
    t = Buf::new();
    t.loss(st, true);
    row(38, b"Loss", t.t());
    t = Buf::new();
    t.stat(&st.st[0]);
    row(50, b"Up dBm", t.t());
    t = Buf::new();
    t.stat(&st.st[1]);
    row(62, b"Down dBm", t.t());
    t = Buf::new();
    if st.noise == RSSI_NONE {
        t.s(b"---");
    } else {
        t.i(st.noise as i32);
        t.s(b" dBm");
    }
    row(74, b"My noise", t.t());
    t = Buf::new();
    t.volts(batt_cv(api, st));
    row(86, b"My battery", t.t());
    t = Buf::new();
    if st.r_call[0] == 0 && st.r_batt == 0 {
        t.s(b"---");
    } else {
        t.s(&st.r_call);
        if st.r_batt > 0 {
            t.ch(b' ');
            t.volts(st.r_batt);
        }
    }
    row(98, b"Peer", t.t());
}

const SETUP_TEXT: [&[u8]; 5] = [b"Auto ping", b"Pitch follows", b"Silent reply", b"Mute", b"TX power"];

#[inline(never)]
fn draw_setup(st: &S) {
    for i in 0..5 {
        let v: &[u8] = match i {
            0 => AUTO_TEXT[st.b.auto as usize],
            4 => POWER_TEXT[st.b.pwr as usize],
            _ if st.b.flags & (1 << (i - 1)) != 0 => b"On",
            _ => b"Off",
        };
        let y = 15 + i as i16 * 13;
        fill(0, y, W, 11, BLACK);
        fill(4, y + 1, 9, 9, CAP);
        put(6, y + 2, &b"*1235"[i..i + 1], BLACK, CAP, F5);
        put(18, y + 1, SETUP_TEXT[i], WHITE, BLACK, F6);
        put_r(156, y + 1, v, CYAN, BLACK, F6);
    }
    let mut t = Buf::new();
    if st.b.call[0] == 0 {
        t.s(b"(boot text)");
    } else {
        t.s(&st.b.call);
    }
    row(82, b"Callsign", t.t());
    t = Buf::new();
    if st.b.locked {
        t.s(b"TX locked");
    } else {
        t.u(st.b.tx_hz / 1000);
        t.s(b" kHz");
    }
    row(94, b"Sends on", t.t());
}
