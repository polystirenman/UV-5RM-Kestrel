#![no_std]
#![no_main]

//! ACTIVITY LOG: leave it running on a range or on your memory channels and
//! it records every signal it hears (time, frequency, peak strength, how long)
//! into the free app storage, about 20,000 entries in a ring (oldest go first).
//!
//! Setup: MENU next field, UP/DOWN change it, digits type START/STOP (MHz,
//! 6 digits) or TIME (HHMM: sets the radio clock, kept until power off),
//! `#` starts, `*` log, `0` busiest, EXIT leaves.
//! Logging: `#` stops, `*` log, `0` busiest (logging pauses, and resumes
//! as a new session on coming back), EXIT stops and leaves.
//! The log and busiest list are part 2 (segment 1, apps/actlogview): this
//! part chains there with its settings in the handoff and gets them back.
//!
//! Without a clock set, times show as time since the session started.

#[path = "../../shown.rs"]
mod shown;
use shown::Shown;

use bf5rh_abi::{Api, AppEvent, AppResult};

const KIND_SINGLE: u8 = 2;
const KIND_LONG: u8 = 3;
const KIND_REPEAT: u8 = 4;
const KEY_ASTERISK: u8 = 10;
const KEY_POUND: u8 = 11;
const KEY_MENU: u8 = 12;
const KEY_EXIT: u8 = 13;
const KEY_UP: u8 = 14;
const KEY_DOWN: u8 = 15;

const F5: u8 = 0;
const F6: u8 = 1;
/// The firmware's tall frequency digits ('-' .. '9' only).
const FQ: u8 = 3;

const BLACK: u16 = 0x0000;
const WHITE: u16 = 0xFFFF;
const GRAY: u16 = 0x8410;
const ACCENT: u16 = 0x249F;
const CYAN: u16 = 0x069C;
const GREEN: u16 = 0x07E0;
const RED: u16 = 0xF8A0;
const AMBER: u16 = 0xFE40;
const W: i16 = 160;

// Storage: 60 KB of the app data area, 4 KB sectors, 16-byte records,
// after RANGE CHECK's sector (0x1A0000); app slots 10-16 start at 0x1B0000.
const LOG_BASE: u32 = 0x1A_1000;
/// 15 sectors of 256 records: 3840 signals before the oldest are overwritten.
const SECTORS: u32 = 15;
const SECTOR: u32 = 4096;
const REC: u32 = 16;
const PER_SECTOR: u32 = SECTOR / REC;
const N_REC: u32 = SECTORS * PER_SECTOR;
const EMPTY: u32 = 0xFFFF_FFFF;
/// Session flag: times are time of day (TIME was entered).
const CLOCK: u16 = 0x8000;

const RSSI_DBM_BASE: i32 = 170;
const DWELL_100US: u32 = 30; // as SPECTRUM: RSSI settles in ~3 ms
const TICK_BUDGET_100US: u32 = 400;
const HANG_100US: u32 = 20_000;
const MAX_HOLD_S: u32 = 600; // log long carriers every 10 min
const MAX_CH: usize = 160;
const RECENT: usize = 4;
const DAY: u32 = 86_400;

const STEPS_HZ: [u32; 9] =
    [5_000, 6_250, 8_330, 10_000, 12_500, 20_000, 25_000, 50_000, 100_000];

const FIELDS: [&[u8]; 7] = [b"Mode", b"Start", b"Stop", b"Step", b"SQL", b"Audio", b"Time"];
const F_MODE: u8 = 0;
const F_START: u8 = 1;
const F_STOP: u8 = 2;
const F_STEP: u8 = 3;
const F_SQL: u8 = 4;
const F_AUDIO: u8 = 5;
const F_TIME: u8 = 6;

#[derive(PartialEq, Clone, Copy)]
enum Screen {
    Setup,
    Live,
}

/// Part 2: the log and busiest list.
const SEG_VIEWER: u8 = 1;

/// One recent signal (`count` is its length in seconds).
#[derive(Clone, Copy)]
struct Tally {
    hz: u32,
    count: u16,
    rssi: u8,
    secs: u32,
}

const NO_TALLY: Tally = Tally { hz: 0, count: 0, rssi: 0, secs: 0 };

struct State {
    screen: Screen,
    logging: bool,
    // setup
    field: u8,
    channels: bool,
    start_hz: u32,
    stop_hz: u32,
    step: u8,
    sql: i16,
    audio: bool,
    tod_min: i16, // entered time of day in minutes, -1 = none
    typing: bool,
    input: [u8; 6],
    input_len: usize,
    // memory channels to watch
    nch: u16,
    ch_hz: [u32; MAX_CH],
    // ring
    head: u32,
    seq: u32,
    session: u16,
    logged: u32,
    // scan
    pos: u16,
    t_start: u32,     // uptime at session start
    secs_base: u32,   // seconds offset of the session (time of day or 0)
    acc_100us: u32,   // whole session time, wrap-safe
    last_up: u32,
    active: bool,
    act_hz: u32,
    act_peak: u16,
    act_rssi: u16,
    act_start_s: u32,
    above: u32,
    dirty: bool,
    recent: [Tally; RECENT],
    shown_min: u32,
}

static mut STATE: State = State {
    screen: Screen::Setup,
    logging: false,
    field: 0,
    channels: false,
    start_hz: 0,
    stop_hz: 0,
    step: 6,
    sql: -112,
    audio: true,
    tod_min: -1,
    typing: false,
    input: [0; 6],
    input_len: 0,
    nch: 0,
    ch_hz: [0; MAX_CH],
    head: 0,
    seq: 0,
    session: 0,
    logged: 0,
    pos: 0,
    t_start: 0,
    secs_base: 0,
    acc_100us: 0,
    last_up: 0,
    active: false,
    act_hz: 0,
    act_peak: 0,
    act_rssi: 0,
    act_start_s: 0,
    above: 0,
    dirty: true,
    recent: [NO_TALLY; RECENT],
    shown_min: u32::MAX,
};

static mut API_PTR: *const Api = core::ptr::null();

fn st() -> &'static mut State {
    unsafe { &mut *core::ptr::addr_of_mut!(STATE) }
}

/// One log entry. `secs` is 24-bit, `rssi` the chip's raw reading.
#[derive(Clone, Copy)]
struct Rec {
    seq: u32,
    hz: u32,
    session: u16,
    secs: u32,
    dur: u16,
    rssi: u8,
}

fn rec_addr(i: u32) -> u32 {
    LOG_BASE + i * REC
}

fn read_rec(api: &Api, i: u32) -> Rec {
    let mut b = [0u8; 16];
    (api.nor_read)(rec_addr(i), b.as_mut_ptr(), 16);
    let u = |k: usize| u32::from_le_bytes([b[k], b[k + 1], b[k + 2], b[k + 3]]);
    Rec {
        seq: u(0),
        hz: u(4),
        session: u16::from_le_bytes([b[8], b[9]]),
        secs: u(10) & 0xFF_FFFF,
        dur: u16::from_le_bytes([b[13], b[14]]),
        rssi: b[15],
    }
}

/// Finds where the next entry goes: after the newest one (highest seq).
fn find_head(api: &Api, s: &mut State) {
    let mut best = EMPTY;
    let mut best_sector = 0;
    for k in 0..SECTORS {
        let q = read_rec(api, k * PER_SECTOR).seq;
        if q != EMPTY && (best == EMPTY || q > best) {
            best = q;
            best_sector = k;
        }
    }
    if best == EMPTY {
        s.head = 0;
        s.seq = 0;
        s.session = 0;
        return;
    }
    let base = best_sector * PER_SECTOR;
    let mut i = 0;
    while i < PER_SECTOR && read_rec(api, base + i).seq != EMPTY {
        i += 1;
    }
    let newest = read_rec(api, base + i - 1);
    s.seq = newest.seq + 1;
    s.session = newest.session & !CLOCK;
    s.head = (base + i) % N_REC;
}

fn write_rec(api: &Api, s: &mut State, r: &Rec) {
    // Entering a new sector: erase it (the oldest entries go).
    if s.head % PER_SECTOR == 0 {
        (api.nor_erase_sector)(rec_addr(s.head));
    }
    let mut b = [0xFFu8; 16];
    b[0..4].copy_from_slice(&s.seq.to_le_bytes());
    b[4..8].copy_from_slice(&r.hz.to_le_bytes());
    b[8..10].copy_from_slice(&r.session.to_le_bytes());
    b[10..13].copy_from_slice(&r.secs.to_le_bytes()[..3]);
    b[13..15].copy_from_slice(&r.dur.to_le_bytes());
    b[15] = r.rssi;
    (api.nor_write)(rec_addr(s.head), b.as_ptr(), 16);
    s.seq += 1;
    s.head = (s.head + 1) % N_REC;
}

#[no_mangle]
pub extern "C" fn app_entry(api: &Api, ev: AppEvent) -> AppResult {
    unsafe {
        API_PTR = api as *const Api;
    }
    match ev {
        AppEvent::Enter => enter(api),
        AppEvent::Key { id, kind } => key(api, id, kind),
        AppEvent::Tick { .. } => tick(api),
        AppEvent::Draw => draw(api),
        AppEvent::Leave => {
            cleanup(api);
            AppResult::Continue
        }
    }
}

/// Exit gets no Leave event after it, so both come here.
fn cleanup(api: &Api) {
    let s = st();
    if s.logging {
        stop(api, s);
    }
    (api.set_af_out)(false);
    (api.set_backlight_hold)(false);
}

/// Seconds of the day from the radio clock, if it has been set.
fn clock_now(api: &Api) -> Option<u32> {
    let u = (api.utc_get)();
    if u == 0 {
        None
    } else {
        Some((u as i32 + (api.settings_get)(11) as i32).rem_euclid(DAY as i32) as u32)
    }
}

fn enter(api: &Api) -> AppResult {
    let s = st();
    s.screen = Screen::Setup;
    s.logging = false;
    s.typing = false;
    s.field = 0;
    let (lo, hi) = ((api.settings_get)(9), (api.settings_get)(10));
    if hi > lo {
        s.start_hz = lo;
        s.stop_hz = hi;
    } else {
        let f = (api.get_master_freq)();
        s.start_hz = f - 32 * 25_000;
        s.stop_hz = f + 32 * 25_000;
    }
    find_head(api, s);
    s.dirty = true;
    unsafe { SHOWN = 255 };
    // Back from part 2: its settings, and logging again if it was on.
    let mut h = [0u8; HANDOFF];
    if (api.handoff_read)(h.as_mut_ptr(), HANDOFF as u16) as usize == HANDOFF && h[0] == b'R' {
        s.channels = h[1] & 1 != 0;
        s.audio = h[1] & 2 != 0;
        s.step = h[2];
        s.field = h[3];
        s.sql = i16::from_le_bytes([h[4], h[5]]);
        s.tod_min = i16::from_le_bytes([h[6], h[7]]);
        s.start_hz = u32::from_le_bytes([h[8], h[9], h[10], h[11]]);
        s.stop_hz = u32::from_le_bytes([h[12], h[13], h[14], h[15]]);
        if h[1] & 4 != 0 {
            start(api, s);
        }
    }
    AppResult::Continue
}

const HANDOFF: usize = 20;

/// To part 2 (`what` b'V' log, b'B' busiest), with the settings; logging
/// stops (its last signal is written first).
fn to_viewer(api: &Api, s: &mut State, what: u8) -> AppResult {
    let was = s.logging;
    if was {
        stop(api, s);
    }
    let mut h = [0u8; HANDOFF];
    h[0] = what;
    h[1] = s.channels as u8 | (s.audio as u8) << 1 | (was as u8) << 2;
    h[2] = s.step;
    h[3] = s.field;
    h[4..6].copy_from_slice(&s.sql.to_le_bytes());
    h[6..8].copy_from_slice(&s.tod_min.to_le_bytes());
    h[8..12].copy_from_slice(&s.start_hz.to_le_bytes());
    h[12..16].copy_from_slice(&s.stop_hz.to_le_bytes());
    (api.handoff_write)(h.as_ptr(), HANDOFF as u16);
    AppResult::Chain(SEG_VIEWER)
}

/// Memory channels with a frequency, read once when logging starts.
fn load_channels(api: &Api, s: &mut State) {
    s.nch = 0;
    let mut b = [0u8; 32];
    let mut num = 0u16;
    while num < 1000 && (s.nch as usize) < MAX_CH {
        if (api.chan_read)(num, b.as_mut_ptr(), 32) {
            let bcd = |x: u8| (x >> 4) as u32 * 10 + (x & 15) as u32;
            let hz = (bcd(b[3]) * 1_000_000 + bcd(b[2]) * 10_000 + bcd(b[1]) * 100 + bcd(b[0])) * 10;
            if hz != 0 {
                s.ch_hz[s.nch as usize] = hz;
                s.nch += 1;
            }
        }
        num += 1;
    }
}

fn count(s: &State) -> u16 {
    if s.channels {
        s.nch
    } else {
        ((s.stop_hz - s.start_hz) / STEPS_HZ[s.step as usize] + 1).min(4000) as u16
    }
}

fn freq_at(s: &State, i: u16) -> u32 {
    if s.channels {
        s.ch_hz[i as usize]
    } else {
        s.start_hz + i as u32 * STEPS_HZ[s.step as usize]
    }
}

fn start(api: &Api, s: &mut State) {
    if s.channels {
        load_channels(api, s);
        if s.nch == 0 {
            return;
        }
    }
    s.session = s.session.wrapping_add(1) & !CLOCK;
    s.logging = true;
    s.screen = Screen::Live;
    s.logged = 0;
    s.pos = 0;
    s.active = false;
    let now = (api.uptime_100us)();
    s.t_start = now;
    s.last_up = now;
    s.acc_100us = 0;
    s.recent = [NO_TALLY; RECENT];
    // The radio clock if set, else the TIME typed here, else from zero.
    s.secs_base = match clock_now(api) {
        Some(t) => {
            s.tod_min = (t / 60) as i16;
            t
        }
        None if s.tod_min >= 0 => s.tod_min as u32 * 60,
        None => 0,
    };
    (api.set_modulation)(0);
    (api.set_rx_freq)(freq_at(s, 0));
    (api.set_bandwidth)(true);
    (api.set_subaudio_rx)(0);
    (api.enter_rx)();
    (api.set_holds_rx)(false);
    (api.set_af_out)(false);
    (api.set_backlight_hold)(false); // the screen may sleep, logging won't
}

fn stop(api: &Api, s: &mut State) {
    if s.active {
        end_event(api, s);
    }
    s.logging = false;
    (api.set_af_out)(false);
}

fn session_flags(s: &State) -> u16 {
    s.session | if s.tod_min >= 0 { CLOCK } else { 0 }
}

fn now_s(s: &State) -> u32 {
    s.secs_base + s.acc_100us / 10_000
}

fn end_event(api: &Api, s: &mut State) {
    s.active = false;
    let dur = (now_s(s) - s.act_start_s).max(1);
    let r = Rec {
        seq: 0,
        hz: s.act_hz,
        session: session_flags(s),
        secs: s.act_start_s & 0xFF_FFFF,
        dur: dur.min(0xFFFF) as u16,
        rssi: s.act_peak.min(255) as u8,
    };
    write_rec(api, s, &r);
    s.logged += 1;
    for k in (1..RECENT).rev() {
        s.recent[k] = s.recent[k - 1];
    }
    s.recent[0] = Tally { hz: s.act_hz, count: dur.min(0xFFFF) as u16, rssi: r.rssi, secs: r.secs };
    if s.audio {
        (api.set_af_out)(false);
    }
    s.pos = (s.pos + 1) % count(s);
    s.dirty = true;
}

fn tick(api: &Api) -> AppResult {
    let s = st();
    if !s.logging {
        // The clock in the top bar, once a minute.
        if let Some(t) = clock_now(api) {
            if t / 60 != s.shown_min {
                s.shown_min = t / 60;
                s.dirty = true;
            }
        }
        return AppResult::Continue;
    }
    let now = (api.uptime_100us)();
    s.acc_100us = s.acc_100us.wrapping_add(now.wrapping_sub(s.last_up));
    s.last_up = now;
    let thr = (s.sql as i32 + RSSI_DBM_BASE) as u16;
    if s.active {
        let rssi = (api.read_rssi)();
        s.act_rssi = rssi;
        s.act_peak = s.act_peak.max(rssi);
        if rssi + 3 >= thr {
            s.above = now;
        }
        if now.wrapping_sub(s.above) >= HANG_100US
            || now_s(s) - s.act_start_s >= MAX_HOLD_S
        {
            end_event(api, s);
        }
        if s.screen == Screen::Live {
            s.dirty = true;
        }
        return AppResult::Continue;
    }
    let n = count(s);
    loop {
        let hz = freq_at(s, s.pos);
        (api.retune_rx)(hz, true);
        let t0 = (api.uptime_100us)();
        while (api.uptime_100us)().wrapping_sub(t0) < DWELL_100US {}
        let rssi = (api.read_rssi)();
        if rssi >= thr {
            s.active = true;
            s.act_hz = hz;
            s.act_peak = rssi;
            s.act_rssi = rssi;
            s.act_start_s = now_s(s);
            s.above = (api.uptime_100us)();
            if s.audio {
                (api.set_af_out)(true);
            }
            s.dirty = true;
            break;
        }
        s.pos = (s.pos + 1) % n;
        if (api.uptime_100us)().wrapping_sub(now) >= TICK_BUDGET_100US {
            break;
        }
    }
    if s.screen == Screen::Live {
        s.dirty = true;
    }
    AppResult::Continue
}

fn key(api: &Api, id: u8, kind: u8) -> AppResult {
    let r = key_inner(api, id, kind);
    // Neither Exit nor Chain is followed by Leave.
    if !matches!(r, AppResult::Continue) {
        cleanup(api);
    }
    r
}

fn key_inner(api: &Api, id: u8, kind: u8) -> AppResult {
    let s = st();
    if id == KEY_EXIT && kind == KIND_LONG {
        return AppResult::Exit;
    }
    let arrow = matches!(id, KEY_UP | KEY_DOWN);
    if kind != KIND_SINGLE && !(kind == KIND_REPEAT && arrow) {
        return AppResult::Continue;
    }
    s.dirty = true;
    match s.screen {
        Screen::Setup if id == KEY_EXIT && !s.typing => return AppResult::Exit,
        Screen::Setup if !s.typing && id == KEY_ASTERISK => return to_viewer(api, s, b'V'),
        Screen::Setup if !s.typing && id == 0 && !matches!(s.field, F_START | F_STOP | F_TIME) => {
            return to_viewer(api, s, b'B')
        }
        Screen::Setup => setup_key(api, s, id),
        Screen::Live => match id {
            KEY_POUND => {
                stop(api, s);
                s.screen = Screen::Setup;
                (api.set_backlight_hold)(false);
            }
            KEY_ASTERISK => return to_viewer(api, s, b'V'),
            0 => return to_viewer(api, s, b'B'),
            KEY_EXIT => return AppResult::Exit,
            _ => {}
        },
    }
    AppResult::Continue
}

fn setup_key(api: &Api, s: &mut State, id: u8) {
    if s.typing {
        match id {
            0..=9 => {
                s.input[s.input_len] = id;
                s.input_len += 1;
                let need = if s.field == F_TIME { 4 } else { 6 };
                if s.input_len == need {
                    commit(s);
                }
            }
            KEY_MENU => commit(s),
            KEY_EXIT => s.typing = false,
            _ => {}
        }
        return;
    }
    let step = STEPS_HZ[s.step as usize];
    match id {
        KEY_EXIT => {}
        KEY_MENU => s.field = (s.field + 1) % FIELDS.len() as u8,
        KEY_POUND => start(api, s),
        KEY_UP | KEY_DOWN => {
            let up = id == KEY_UP;
            match s.field {
                F_MODE => s.channels = !s.channels,
                F_START => {
                    s.start_hz = if up { (s.start_hz + step).min(s.stop_hz - step) } else { s.start_hz - step }
                }
                F_STOP => {
                    s.stop_hz = if up { s.stop_hz + step } else { (s.stop_hz - step).max(s.start_hz + step) }
                }
                F_STEP => {
                    s.step = if up { (s.step + 1).min(STEPS_HZ.len() as u8 - 1) } else { s.step.saturating_sub(1) }
                }
                F_SQL => s.sql = if up { (s.sql + 2).min(-50) } else { (s.sql - 2).max(-126) },
                F_AUDIO => s.audio = !s.audio,
                _ => s.tod_min = -1,
            }
        }
        0..=9 if matches!(s.field, F_START | F_STOP | F_TIME) => {
            s.typing = true;
            s.input_len = 0;
            setup_key(api, s, id);
        }
        _ => {}
    }
}

fn commit(s: &mut State) {
    s.typing = false;
    let mut v: u32 = 0;
    let need = if s.field == F_TIME { 4 } else { 6 };
    for i in 0..need {
        v = v * 10 + if i < s.input_len { s.input[i] as u32 } else { 0 };
    }
    match s.field {
        F_TIME => {
            let (h, m) = (v / 100, v % 100);
            if h < 24 && m < 60 {
                s.tod_min = (h * 60 + m) as i16;
                // Typed in local time; the clock keeps UTC (and its date,
                // if it has one: else day 1, as 0 means "not set").
                unsafe {
                    let api = &*API_PTR;
                    let u = (api.utc_get)();
                    let day = if u >= DAY { u - u % DAY } else { DAY };
                    let tz = (api.settings_get)(11) as i32;
                    let t = ((h * 60 + m) * 60) as i32 - tz;
                    (api.utc_set)((day as i32 + t.rem_euclid(DAY as i32)) as u32);
                }
                s.shown_min = u32::MAX;
            }
        }
        F_START => {
            s.start_hz = v * 1000;
            if s.stop_hz <= s.start_hz {
                s.stop_hz = s.start_hz + 64 * STEPS_HZ[s.step as usize];
            }
        }
        _ => {
            s.stop_hz = v * 1000;
            if s.stop_hz <= s.start_hz {
                s.start_hz = s.stop_hz.saturating_sub(64 * STEPS_HZ[s.step as usize]);
            }
        }
    }
}

// drawing

struct Buf {
    b: [u8; 34],
    n: usize,
}

impl Buf {
    fn new() -> Buf {
        Buf { b: [0; 34], n: 0 }
    }
    fn s(&mut self, t: &[u8]) {
        for &c in t {
            if self.n < 34 {
                self.b[self.n] = c;
                self.n += 1;
            }
        }
    }
    fn u(&mut self, api: &Api, v: u32) {
        let mut t = [0u8; 12];
        let n = ((api.fmt_u32)(v, t.as_mut_ptr()) as usize).min(12);
        self.s(&t[..n]);
    }
    fn d2(&mut self, v: u32) {
        self.s(&[b'0' + (v / 10 % 10) as u8, b'0' + (v % 10) as u8]);
    }
    fn freq(&mut self, api: &Api, hz: u32) {
        let mut t = [0u8; 16];
        let n = ((api.fmt_freq)(hz, t.as_mut_ptr()) as usize).min(16);
        self.s(&t[..n.saturating_sub(1)]);
    }
    /// hh:mm:ss (time of day wraps at 24 h).
    fn clock(&mut self, secs: u32, tod: bool) {
        let secs = if tod { secs % 86_400 } else { secs };
        self.d2(secs / 3600);
        self.s(b":");
        self.d2(secs / 60 % 60);
        self.s(b":");
        self.d2(secs % 60);
    }
    fn dur(&mut self, api: &Api, d: u32) {
        if d < 60 {
            self.u(api, d);
            self.s(b"s");
        } else {
            self.u(api, d / 60);
            self.s(b"m");
        }
    }
    fn dbm(&mut self, api: &Api, raw: u32) {
        self.s(b"-");
        self.u(api, (RSSI_DBM_BASE - raw as i32).unsigned_abs());
    }
    fn t(&self) -> &[u8] {
        &self.b[..self.n]
    }
}

fn put(api: &Api, x: i16, y: i16, t: &[u8], fg: u16, bg: u16, f: u8) {
    (api.draw_text)(x, y, t.as_ptr(), t.len() as u16, fg, bg, f);
}

fn bar(api: &Api, y: i16, h: u16, c: u16) {
    (api.fill_rect)(0, y, W as u16, h, c);
}

/// Colour for a reading: cyan weak, green, amber, red strong.
fn strength(raw: u32) -> u16 {
    let dbm = raw as i32 - RSSI_DBM_BASE;
    if dbm >= -65 {
        RED
    } else if dbm >= -80 {
        AMBER
    } else if dbm >= -95 {
        GREEN
    } else {
        CYAN
    }
}

/// `t` padded with spaces to `w` characters, so it overwrites the old text
/// without blanking first (no flicker).
fn put_pad(api: &Api, x: i16, y: i16, t: &[u8], w: usize, fg: u16, f: u8) {
    let mut b = Buf::new();
    b.s(t);
    while b.n < w {
        b.s(b" ");
    }
    put(api, x, y, b.t(), fg, BLACK, f);
}

/// Top bar: name, blue rule, the clock and a REC badge.
/// Only the clock is painted again after the first time.
fn title(api: &Api, s: &State, first: bool) {
    let mut x = W - 2;
    if s.logging {
        x -= 26;
    }
    if first {
        (api.fill_rect)(0, 10, 160, 1, ACCENT);
        put(api, 2, 1, b"Activity log", WHITE, BLACK, F6);
        if s.logging {
            (api.fill_rect)(x + 2, 0, 24, 10, RED);
            put(api, x + 5, 1, b"REC", WHITE, RED, F6);
        }
    }
    let secs = if s.logging { Some(now_s(s)) } else { unsafe { clock_now(&*API_PTR) } };
    if let Some(t) = secs {
        if s.logging && s.tod_min < 0 {
            return;
        }
        let mut c = Buf::new();
        c.d2(t / 3600 % 24);
        c.s(b":");
        c.d2(t / 60 % 60);
        put(api, x - 30, 1, c.t(), DIM, BLACK, F6);
    }
}

/// Key bar, two lines in the small font: entries split by
/// two spaces; an entry's first word (the key) white, the rest dim.
const HINT_BG: u16 = 0x10A3;
/// Keycaps in the hint bar.
const CAP: u16 = 0xBDF7;
const DIM: u16 = 0x6B4D;
const HINT_Y: i16 = 109;
fn hint(api: &Api, l1: &[u8], l2: &[u8]) {
    (api.fill_rect)(0, HINT_Y, 160, (128 - HINT_Y) as u16, HINT_BG);
    for (row, t) in [l1, l2].iter().enumerate() {
        let mut key = true;
        for i in 0..t.len() {
            if t[i] == b' ' {
                key = (i + 1 < t.len() && t[i + 1] == b' ') || (i > 0 && t[i - 1] == b' ');
            }
            // Keys as keycaps (as SCANNER and SPECTRUM): dark on light grey.
            let cap = key && t[i] != b' ';
            let (x, y) = (3 + i as i16 * 5, HINT_Y + 1 + row as i16 * 9);
            if cap && (i == 0 || t[i - 1] == b' ') {
                (api.fill_rect)(x - 1, y, 1, 8, CAP);
            }
            (api.draw_text)(x, y, t[i..].as_ptr(), 1, if cap { BLACK } else { DIM }, if cap { CAP } else { HINT_BG }, F5);
        }
    }
}

/// The screen last drawn in full; the live screen only repaints its values.
static mut SHOWN: u8 = 255;
static mut METER: (i32, bool) = (0, false);
static mut LINES: Shown<3> = Shown::new();
/// Entries logged when the recent ones were last painted.
static mut LISTED: u32 = 0;

fn draw(api: &Api) -> AppResult {
    let s = st();
    if !s.dirty {
        return AppResult::Continue;
    }
    s.dirty = false;
    let first = unsafe { SHOWN } != s.screen as u8;
    unsafe { SHOWN = s.screen as u8 };
    match s.screen {
        Screen::Setup => draw_setup(api, s),
        Screen::Live => draw_live(api, s, first),
    }
    AppResult::Continue
}

fn draw_setup(api: &Api, s: &State) {
    bar(api, 0, 128, BLACK);
    title(api, s, true);
    for (i, name) in FIELDS.iter().enumerate() {
        let y = 14 + i as i16 * 13;
        let selected = i as u8 == s.field;
        let bg = if selected { ACCENT } else { BLACK };
        if selected {
            (api.fill_rect)(0, y - 2, W as u16, 12, bg);
        }
        put(api, 4, y, name, if selected { WHITE } else { GRAY }, bg, F6);
        let mut v = Buf::new();
        let typing = s.typing && selected;
        if typing {
            let need = if s.field == F_TIME { 4 } else { 6 };
            for k in 0..need {
                if k == if s.field == F_TIME { 2 } else { 3 } {
                    v.s(if s.field == F_TIME { b":" } else { b"." });
                }
                v.s(&[if k < s.input_len { b'0' + s.input[k] } else { b'-' }]);
            }
        } else {
            match i as u8 {
                F_MODE => v.s(if s.channels { b"Memories" } else { b"Range" }),
                F_START => v.freq(api, s.start_hz),
                F_STOP => v.freq(api, s.stop_hz),
                F_STEP => {
                    let st = STEPS_HZ[s.step as usize];
                    v.u(api, st / 1000);
                    v.s(b".");
                    v.u(api, st % 1000 / 10);
                    v.s(b"k");
                }
                F_SQL => {
                    v.dbm(api, (s.sql as i32 + RSSI_DBM_BASE) as u32);
                    v.s(b"dBm");
                }
                F_AUDIO => v.s(if s.audio { b"ON" } else { b"OFF" }),
                _ => match clock_now(api) {
                    Some(t) => {
                        v.d2(t / 3600);
                        v.s(b":");
                        v.d2(t / 60 % 60);
                    }
                    None if s.tod_min >= 0 => {
                        v.d2(s.tod_min as u32 / 60);
                        v.s(b":");
                        v.d2(s.tod_min as u32 % 60);
                    }
                    None => v.s(b"not set"),
                },
            }
        }
        let dim = s.channels && matches!(i as u8, F_START | F_STOP | F_STEP);
        let fg = if typing { AMBER } else if dim { GRAY } else { WHITE };
        // Values right-aligned, like a settings list.
        put(api, W - 4 - v.n as i16 * 6, y, v.t(), fg, bg, F6);
    }
    hint(api, b"MENU field  ^v change  # start", b"* log  0 busiest  EXIT leave");
}

fn draw_live(api: &Api, s: &State, first: bool) {
    if first {
        bar(api, 0, 128, BLACK);
        put(api, 4, 64, b"Recent", DIM, BLACK, F5);
        (api.fill_rect)(36, 67, 120, 1, 0x2945);
        hint(api, b"# stop  * log  0 busiest", b"EXIT stop and leave");
    }
    let lines = unsafe { &mut *core::ptr::addr_of_mut!(LINES) };
    if first {
        lines.clear();
    }
    title(api, s, first);
    let hz = if s.active { s.act_hz } else { freq_at(s, s.pos) };
    let mut f = Buf::new();
    f.freq(api, hz);
    lines.line(api, 0, 30, 130, (W - 9 * 9) / 2, 15, f.t(), if s.active { GREEN } else { CYAN }, BLACK, FQ);
    let mut l = Buf::new();
    let lc;
    if s.active {
        l.s(b"RX ");
        l.dbm(api, s.act_rssi as u32);
        l.s(b"dBm  ");
        l.dur(api, now_s(s) - s.act_start_s);
        lc = strength(s.act_rssi as u32);
    } else {
        l.s(b"Scanning ");
        l.u(api, count(s) as u32);
        l.s(if s.channels { b" ch" } else { b" steps" });
        lc = GRAY;
    }
    lines.line(api, 1, 4, W, 4, 35, l.t(), lc, BLACK, F6);
    // Signal meter while receiving, scan progress otherwise; the segments
    // are painted only when their number changes.
    let n = if s.active {
        (s.act_rssi as i32 - RSSI_DBM_BASE + 130) * 30 / 80
    } else {
        (s.pos as u32 * 30 / count(s).max(1) as u32) as i32
    };
    let was = unsafe { &mut *core::ptr::addr_of_mut!(METER) };
    let same = !first && *was == (n, s.active);
    *was = (n, s.active);
    for k in 0..if same { 0 } else { 30i16 } {
        let c = if k as i32 >= n {
            0x18C3
        } else if !s.active {
            ACCENT
        } else if k < 18 {
            GREEN
        } else if k < 25 {
            AMBER
        } else {
            RED
        };
        (api.fill_rect)(4 + k * 5, 47, 4, 5, c);
    }
    let mut a = Buf::new();
    a.s(b"Session ");
    a.u(api, s.session as u32);
    a.s(b"  logged ");
    a.u(api, s.logged);
    a.s(b"  ");
    a.clock(now_s(s), s.tod_min >= 0);
    lines.line(api, 2, 4, W, 4, 55, a.t(), WHITE, BLACK, F5);
    if !first && unsafe { LISTED } == s.logged {
        return;
    }
    unsafe { LISTED = s.logged };
    for (k, r) in s.recent.iter().enumerate() {
        let y = 71 + k as i16 * 9;
        if r.hz == 0 {
            put_pad(api, 4, y, if k == 0 { b"nothing yet" } else { b"" }, 31, DIM, F5);
            continue;
        }
        let mut t = Buf::new();
        t.clock(r.secs, s.tod_min >= 0);
        put(api, 4, y, t.t(), DIM, BLACK, F5);
        let mut b = Buf::new();
        b.freq(api, r.hz);
        put_pad(api, 48, y, b.t(), 9, WHITE, F5);
        let mut d = Buf::new();
        d.dbm(api, r.rssi as u32);
        put_pad(api, 98, y, d.t(), 4, strength(r.rssi as u32), F5);
        let mut u = Buf::new();
        u.dur(api, r.count as u32);
        put_pad(api, 122, y, u.t(), 6, GRAY, F5);
    }
}

#[panic_handler]
fn panic(_info: &core::panic::PanicInfo) -> ! {
    unsafe {
        let ptr = API_PTR;
        if !ptr.is_null() {
            ((*ptr).app_fault)(0);
        }
    }
    loop {}
}

// Tiny byte-wise copy/clear in place of compiler_builtins' (about 1.2 KB):
// the app's whole segment must fit 8 KB. Volatile so LLVM doesn't turn the
// loops back into calls to themselves.
unsafe fn copy_bytes(d: *mut u8, s: *const u8, n: usize) {
    let mut i = 0;
    while i < n {
        core::ptr::write_volatile(d.add(i), core::ptr::read_volatile(s.add(i)));
        i += 1;
    }
}

unsafe fn clear_bytes(d: *mut u8, n: usize) {
    let mut i = 0;
    while i < n {
        core::ptr::write_volatile(d.add(i), 0);
        i += 1;
    }
}

#[no_mangle]
pub unsafe extern "C" fn __aeabi_memcpy(d: *mut u8, s: *const u8, n: usize) {
    copy_bytes(d, s, n)
}

#[no_mangle]
pub unsafe extern "C" fn __aeabi_memcpy4(d: *mut u8, s: *const u8, n: usize) {
    copy_bytes(d, s, n)
}

#[no_mangle]
pub unsafe extern "C" fn __aeabi_memclr(d: *mut u8, n: usize) {
    clear_bytes(d, n)
}

#[no_mangle]
pub unsafe extern "C" fn __aeabi_memclr4(d: *mut u8, n: usize) {
    clear_bytes(d, n)
}
