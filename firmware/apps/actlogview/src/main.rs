#![no_std]
#![no_main]

//! ACTIVITY LOG, part 2 (segment 1): the log and the busiest list. Part 1
//! (setup and logging) chains here with its settings in the handoff and
//! gets them back on EXIT.
//!
//! Log / busiest: UP/DOWN scroll, MENU tunes the VFO there, hold MENU saves
//! it to a free memory channel (named LOG + frequency, TX locked), EXIT
//! back; in the log hold 0 then MENU clears it.

use bf5rh_abi::{Api, AppEvent, AppResult};

const KIND_SINGLE: u8 = 2;
const KIND_LONG: u8 = 3;
const KIND_REPEAT: u8 = 4;
const KEY_MENU: u8 = 12;
const KEY_EXIT: u8 = 13;
const KEY_UP: u8 = 14;
const KEY_DOWN: u8 = 15;

const F5: u8 = 0;
const F6: u8 = 1;

const BLACK: u16 = 0x0000;
const WHITE: u16 = 0xFFFF;
const GRAY: u16 = 0x8410;
const ACCENT: u16 = 0x249F;
const CYAN: u16 = 0x069C;
const GREEN: u16 = 0x07E0;
const RED: u16 = 0xF8A0;
const AMBER: u16 = 0xFE40;
const W: i16 = 160;

// Storage: as part 1.
/// After RANGE CHECK's sector (0x1A0000); app slots 10-16 start at 0x1B0000.
const LOG_BASE: u32 = 0x1A_1000;
/// 15 sectors of 256 records: 3840 signals before the oldest are overwritten.
const SECTORS: u32 = 15;
const SECTOR: u32 = 4096;
const REC: u32 = 16;
const PER_SECTOR: u32 = SECTOR / REC;
const N_REC: u32 = SECTORS * PER_SECTOR;
const EMPTY: u32 = 0xFFFF_FFFF;
const CLOCK: u16 = 0x8000;
const RSSI_DBM_BASE: i32 = 170;
const ROWS: usize = 9;
const TOP_N: usize = 24;
/// Part 1's segment.
const SEG_LOGGER: u8 = 0;

#[derive(PartialEq, Clone, Copy)]
enum Screen {
    View,
    /// Frequencies ranked by how often they were heard.
    Busy,
}

#[derive(Clone, Copy)]
struct Tally {
    hz: u32,
    count: u16,
    rssi: u8,
    secs: u32,
    /// The newest entry's time and session (with its CLOCK flag).
    last: u32,
    session: u16,
}

const NO_TALLY: Tally = Tally { hz: 0, count: 0, rssi: 0, secs: 0, last: 0, session: 0 };

struct State {
    screen: Screen,
    head: u32,
    seq: u32,
    session: u16,
    top: u32,
    sel: u32,
    clear_armed: bool,
    dirty: bool,
    saved_ch: u16,
    busy: [Tally; TOP_N],
    n_busy: usize,
    /// Part 1's settings, handed back on EXIT.
    handoff: [u8; 20],
}

static mut STATE: State = State {
    screen: Screen::View,
    head: 0,
    seq: 0,
    session: 0,
    top: 0,
    sel: 0,
    clear_armed: false,
    dirty: true,
    saved_ch: 0,
    busy: [NO_TALLY; TOP_N],
    n_busy: 0,
    handoff: [0; 20],
};

static mut API_PTR: *const Api = core::ptr::null();

fn st() -> &'static mut State {
    unsafe { &mut *core::ptr::addr_of_mut!(STATE) }
}

#[no_mangle]
pub extern "C" fn app_entry(api: &Api, ev: AppEvent) -> AppResult {
    unsafe {
        API_PTR = api as *const Api;
    }
    match ev {
        AppEvent::Enter => {
            let s = st();
            (api.handoff_read)(s.handoff.as_mut_ptr(), 20);
            find_head(api, s);
            s.saved_ch = 0;
            s.clear_armed = false;
            s.dirty = true;
            s.sel = 0;
            s.top = 0;
            s.screen = Screen::View;
            if s.handoff[0] == b'B' {
                open_busy(api, s);
            }
            AppResult::Continue
        }
        AppEvent::Key { id, kind } => key(api, id, kind),
        AppEvent::Tick { .. } => AppResult::Continue,
        AppEvent::Draw => draw(api),
        AppEvent::Leave => AppResult::Continue,
    }
}

/// Back to part 1, with its settings.
fn back(api: &Api) -> AppResult {
    let s = st();
    s.handoff[0] = b'R';
    (api.handoff_write)(s.handoff.as_ptr(), 20);
    AppResult::Chain(SEG_LOGGER)
}

fn key(api: &Api, id: u8, kind: u8) -> AppResult {
    let s = st();
    if id == KEY_EXIT && kind == KIND_LONG {
        return AppResult::Exit;
    }
    if s.screen == Screen::View && id == 0 && kind == KIND_LONG {
        s.clear_armed = true;
        s.dirty = true;
        return AppResult::Continue;
    }
    // Hold MENU: save that frequency to a channel.
    if kind == KIND_LONG && id == KEY_MENU {
        let hz = picked_hz(api, s);
        if hz != 0 {
            s.saved_ch = save_channel(api, hz);
        }
        s.dirty = true;
        return AppResult::Continue;
    }
    let arrow = matches!(id, KEY_UP | KEY_DOWN);
    if kind != KIND_SINGLE && !(kind == KIND_REPEAT && arrow) {
        return AppResult::Continue;
    }
    s.dirty = true;
    s.saved_ch = 0;
    if id == KEY_EXIT && !s.clear_armed {
        return back(api);
    }
    match s.screen {
        Screen::View => view_key(api, s, id),
        Screen::Busy => busy_key(api, s, id),
    }
    AppResult::Continue
}

fn clock_now(api: &Api) -> Option<u32> {
    let u = (api.utc_get)();
    if u == 0 {
        None
    } else {
        Some((u as i32 + (api.settings_get)(11) as i32).rem_euclid(86_400) as u32)
    }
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

/// Entries in the log, newest is index 0.
fn rec_back(api: &Api, s: &State, k: u32) -> Rec {
    read_rec(api, (s.head + N_REC - 1 - k) % N_REC)
}

fn entries(s: &State) -> u32 {
    s.seq.min(N_REC - PER_SECTOR)
}

fn view_key(api: &Api, s: &mut State, id: u8) {
    let n = entries(s);
    if s.clear_armed {
        if id == KEY_MENU {
            for k in 0..SECTORS {
                (api.nor_erase_sector)(LOG_BASE + k * SECTOR);
            }
            s.head = 0;
            s.seq = 0;
            s.sel = 0;
            s.top = 0;
        }
        s.clear_armed = false;
        return;
    }
    match id {
        // Wraps at both ends, like every list.
        KEY_UP if n > 0 => s.sel = (s.sel + n - 1) % n,
        KEY_DOWN if n > 0 => s.sel = (s.sel + 1) % n,
        KEY_MENU if n > 0 => {
            let r = rec_back(api, s, s.sel);
            if r.hz != 0 {
                (api.save_master_vfo)(r.hz, 0);
            }
        }
        _ => {}
    }
    scroll(s);
}

fn picked_hz(api: &Api, s: &State) -> u32 {
    if s.screen == Screen::Busy {
        if s.n_busy > 0 { s.busy[s.sel as usize].hz } else { 0 }
    } else if entries(s) > 0 {
        rec_back(api, s, s.sel).hz
    } else {
        0
    }
}

/// Ranks every logged frequency by how many times it was heard. A full
/// table drops its least heard entry for a new one (good enough for a
/// "busiest" list).
fn open_busy(api: &Api, s: &mut State) {
    s.screen = Screen::Busy;
    s.n_busy = 0;
    s.sel = 0;
    s.top = 0;
    for k in 0..entries(s) {
        let r = rec_back(api, s, k);
        if r.hz == 0 || r.hz == EMPTY {
            continue;
        }
        let rssi = r.rssi;
        match s.busy[..s.n_busy].iter().position(|t| t.hz == r.hz) {
            Some(i) => {
                let t = &mut s.busy[i];
                t.count = t.count.saturating_add(1);
                t.secs += r.dur as u32;
                t.rssi = t.rssi.max(rssi);
            }
            None => {
                let i = if s.n_busy < TOP_N {
                    s.n_busy += 1;
                    s.n_busy - 1
                } else {
                    let mut m = 0;
                    for j in 1..TOP_N {
                        if s.busy[j].count < s.busy[m].count {
                            m = j;
                        }
                    }
                    m
                };
                s.busy[i] = Tally { hz: r.hz, count: 1, rssi, secs: r.dur as u32, last: r.secs, session: r.session };
            }
        }
    }
    // Most heard first.
    for i in 1..s.n_busy {
        let mut j = i;
        while j > 0 && s.busy[j].count > s.busy[j - 1].count {
            s.busy.swap(j, j - 1);
            j -= 1;
        }
    }
}

fn busy_key(api: &Api, s: &mut State, id: u8) {
    let n = s.n_busy as u32;
    match id {
        KEY_UP if n > 0 => s.sel = (s.sel + n - 1) % n,
        KEY_DOWN if n > 0 => s.sel = (s.sel + 1) % n,
        KEY_MENU if n > 0 => (api.save_master_vfo)(s.busy[s.sel as usize].hz, 0),
        _ => {}
    }
    scroll(s);
}

fn scroll(s: &mut State) {
    if s.sel < s.top {
        s.top = s.sel;
    } else if s.sel >= s.top + ROWS as u32 {
        s.top = s.sel + 1 - ROWS as u32;
    }
}

/// Writes `hz` into the first free memory channel (skipped when a channel
/// already has it). Named LOG + frequency, TX locked, low power, in the
/// scan list. Returns the channel number shown to the user, 0 if none.
fn save_channel(api: &Api, hz: u32) -> u16 {
    let mut d = hz / 10;
    let mut f = [0u8; 4];
    for b in f.iter_mut() {
        let v = d % 100;
        *b = ((v / 10) << 4 | v % 10) as u8;
        d /= 100;
    }
    let mut buf = [0u8; 32];
    let mut free = None;
    for n in 0..1000u16 {
        if (api.chan_read)(n, buf.as_mut_ptr(), 32) {
            if buf[..4] == f {
                return n + 1;
            }
        } else if free.is_none() {
            free = Some(n);
        }
    }
    let Some(n) = free else { return 0 };
    let mut ch = [0u8; 32];
    ch[..4].copy_from_slice(&f);
    ch[4..8].copy_from_slice(&f);
    ch[14] = 1; // low power
    ch[15] = 0x80 | 0x04; // TX lock, scan add
    ch[20..23].copy_from_slice(b"LOG");
    let mut name = Buf::new();
    name.freq(api, hz);
    let k = name.n.min(9);
    ch[23..23 + k].copy_from_slice(&name.b[..k]);
    (api.chan_write)(n, ch.as_ptr(), 32);
    n + 1
}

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

/// One list row: `left` white, a strength-coloured dBm, then `right` dim.
fn row(api: &Api, y: i16, sel: bool, left: &[u8], rssi: u8, right: &[u8]) {
    let bg = if sel { ACCENT } else { BLACK };
    (api.fill_rect)(0, y - 1, W as u16, 10, bg);
    put(api, 2, y, left, WHITE, bg, F5);
    let mut d = Buf::new();
    d.dbm(api, rssi as u32);
    put(api, 104, y, d.t(), if sel { WHITE } else { strength(rssi as u32) }, bg, F5);
    put(api, 128, y, right, if sel { WHITE } else { GRAY }, bg, F5);
}

fn list_hint(api: &Api, s: &State, l2: &[u8]) {
    if s.saved_ch != 0 {
        let mut b = Buf::new();
        b.s(b"Saved  to channel ");
        b.u(api, s.saved_ch as u32);
        hint(api, b"MENU tune  L-MENU to channel", b.t());
    } else {
        hint(api, b"MENU tune  L-MENU to channel", l2);
    }
}

fn draw_view(api: &Api, s: &State) {
    bar(api, 0, 128, BLACK);
    title(api, b"LOG");
    let n = entries(s);
    let mut c = Buf::new();
    c.u(api, n);
    c.s(b" entries");
    put(api, 26, 1, c.t(), DIM, BLACK, F5);
    if s.clear_armed {
        put(api, 10, 50, b"Clear whole log?", AMBER, BLACK, F6);
        hint(api, b"MENU clear it", b"any other key  keep");
        return;
    }
    if n == 0 {
        put(api, 10, 50, b"no entries yet", GRAY, BLACK, F6);
    }
    let mut k = 0;
    while k < ROWS as u32 && s.top + k < n {
        let i = s.top + k;
        let r = rec_back(api, s, i);
        let mut b = Buf::new();
        b.s(b"S");
        b.u(api, (r.session & !CLOCK) as u32);
        b.s(b" ");
        b.clock(r.secs, r.session & CLOCK != 0);
        b.s(b" ");
        b.freq(api, r.hz);
        let mut d = Buf::new();
        d.dur(api, r.dur as u32);
        row(api, 13 + k as i16 * 10, i == s.sel, b.t(), r.rssi, d.t());
        k += 1;
    }
    list_hint(api, s, b"L-0 clear log  EXIT back");
}

fn draw_busy(api: &Api, s: &State) {
    bar(api, 0, 128, BLACK);
    title(api, b"Busiest");
    if s.n_busy == 0 {
        put(api, 10, 50, b"no entries yet", GRAY, BLACK, F6);
    }
    let mut k = 0;
    while k < ROWS as u32 && (s.top + k) < s.n_busy as u32 {
        let i = (s.top + k) as usize;
        let t = s.busy[i];
        let mut b = Buf::new();
        b.u(api, i as u32 + 1);
        b.s(if i < 9 { b".  " } else { b". " });
        b.freq(api, t.hz);
        b.s(b" x");
        b.u(api, t.count as u32);
        let mut d = Buf::new();
        d.dur(api, t.secs);
        row(api, 13 + k as i16 * 10, i as u32 == s.sel, b.t(), t.rssi, d.t());
        k += 1;
    }
    // The picked one: when it was last heard.
    let mut l = Buf::new();
    if s.n_busy > 0 {
        let t = s.busy[s.sel as usize];
        l.s(b"Last heard ");
        if t.session & CLOCK == 0 {
            l.s(b"S");
            l.u(api, t.session as u32);
            l.s(b" ");
        }
        l.clock(t.last, t.session & CLOCK != 0);
    } else {
        l.s(b"most heard first  EXIT back");
    }
    list_hint(api, s, l.t());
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

/// Top bar: name, blue rule, the clock.
fn title(api: &Api, name: &[u8]) {
    (api.fill_rect)(0, 0, 160, 10, BLACK);
    (api.fill_rect)(0, 10, 160, 1, ACCENT);
    put(api, 2, 1, name, WHITE, BLACK, F6);
    if let Some(t) = clock_now(api) {
        let mut c = Buf::new();
        c.d2(t / 3600);
        c.s(b":");
        c.d2(t / 60 % 60);
        put(api, W - 32, 1, c.t(), DIM, BLACK, F6);
    }
}

fn draw(api: &Api) -> AppResult {
    let s = st();
    if !s.dirty {
        return AppResult::Continue;
    }
    s.dirty = false;
    match s.screen {
        Screen::View => draw_view(api, s),
        Screen::Busy => draw_busy(api, s),
    }
    AppResult::Continue
}
