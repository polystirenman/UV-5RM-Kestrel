#![no_std]
#![no_main]

//! BAND SCAN: ready-made frequency lists to scan without programming
//! channels (European allocations).
//!
//! List screen: UP/DOWN pick, MENU starts, EXIT leaves.
//! Scanning: stops on a signal above the squelch level and plays it until it
//! drops (2 s hang), then carries on.
//! - MENU pauses / resumes, UP/DOWN step to the next / previous channel.
//! - `*` / `#` raise / lower the squelch level.
//! - Side 1 skips the current channel until you leave the list.
//! - EXIT back to the lists, hold EXIT leaves.

#[path = "../../shown.rs"]
mod shown;
use shown::Shown;

use bf5rh_abi::{Api, AppEvent, AppResult, ListRow};

const KIND_SINGLE: u8 = 2;
const KIND_LONG: u8 = 3;
const KIND_REPEAT: u8 = 4;
const KEY_ASTERISK: u8 = 10;
const KEY_POUND: u8 = 11;
const KEY_MENU: u8 = 12;
const KEY_EXIT: u8 = 13;
const KEY_UP: u8 = 14;
const KEY_DOWN: u8 = 15;
const KEY_SIDE1: u8 = 19;

const F5: u8 = 0;
const F6: u8 = 1;
const F9: u8 = 2;

const BLACK: u16 = 0x0000;
const WHITE: u16 = 0xFFFF;
const GRAY: u16 = 0x8410;
const ACCENT: u16 = 0x249F;
const CYAN: u16 = 0x069C;
const GREEN: u16 = 0x07E0;
const AMBER: u16 = 0xFE40;

const W: i16 = 160;

/// A run of channels: first frequency (Hz), spacing (Hz), how many, and
/// the number shown for the first (0 = show the frequency only).
struct Run(u32, u32, u16, u16);

struct List {
    name: &'static [u8],
    short: &'static [u8],
    am: bool,
    wide: bool,
    runs: &'static [Run],
}

const MARINE: &[Run] = &[
    Run(156_300_000, 0, 1, 6),
    Run(156_375_000, 0, 1, 67),
    Run(156_400_000, 0, 1, 8),
    Run(156_425_000, 0, 1, 68),
    Run(156_450_000, 0, 1, 9),
    Run(156_475_000, 0, 1, 69),
    Run(156_500_000, 0, 1, 10),
    Run(156_550_000, 0, 1, 11),
    Run(156_575_000, 0, 1, 71),
    Run(156_600_000, 0, 1, 12),
    Run(156_625_000, 0, 1, 72),
    Run(156_650_000, 0, 1, 13),
    Run(156_675_000, 0, 1, 73),
    Run(156_700_000, 0, 1, 14),
    Run(156_725_000, 0, 1, 74),
    Run(156_750_000, 0, 1, 15),
    Run(156_800_000, 0, 1, 16),
    Run(156_850_000, 0, 1, 17),
    Run(156_875_000, 0, 1, 77),
];

const LISTS: [List; 7] = [
    List { name: b"PMR446", short: b"PMR", am: false, wide: false,
           runs: &[Run(446_006_250, 12_500, 16, 1)] },
    List { name: b"LPD433", short: b"LPD", am: false, wide: false,
           runs: &[Run(433_075_000, 25_000, 69, 1)] },
    List { name: b"Marine VHF", short: b"CH", am: false, wide: true, runs: MARINE },
    List { name: b"Airband", short: b"", am: true, wide: false,
           runs: &[Run(118_000_000, 25_000, 760, 0)] },
    List { name: b"2 m simplex+rpt", short: b"", am: false, wide: true,
           runs: &[Run(145_200_000, 12_500, 48, 0)] },
    List { name: b"70 cm simplex", short: b"", am: false, wide: true,
           runs: &[Run(433_400_000, 12_500, 17, 0)] },
    List { name: b"70 cm repeaters", short: b"", am: false, wide: true,
           runs: &[Run(438_650_000, 12_500, 67, 0)] },
];

const MAX_CH: usize = 760;
const DWELL_100US: u32 = 30; // as SPECTRUM: RSSI settles in ~3 ms
const TICK_BUDGET_100US: u32 = 500;
const HANG_100US: u32 = 20_000;
const RSSI_DBM_BASE: i32 = 170;
const SQL_MIN: i16 = -125;
const SQL_MAX: i16 = -60;
const DEFAULT_SQL: i16 = -112;

struct State {
    in_list: bool,
    list: u8,
    ch: u16,
    paused: bool,
    listening: bool,
    rssi: u16,
    above: u32,
    sql: i16,
    last: i32, // last channel heard, -1 none
    skip: [u8; MAX_CH / 8],
    dirty: bool,
    /// The scan screen is up, and which key bar it shows.
    up: bool,
    up_paused: bool,
}

static mut SHOWN: Shown<5> = Shown::new();

static mut STATE: State = State {
    in_list: true,
    list: 0,
    ch: 0,
    paused: false,
    listening: false,
    rssi: 0,
    above: 0,
    sql: DEFAULT_SQL,
    last: -1,
    skip: [0; MAX_CH / 8],
    dirty: true,
    up: false,
    up_paused: false,
};

static mut API_PTR: *const Api = core::ptr::null();

fn st() -> &'static mut State {
    unsafe { &mut *core::ptr::addr_of_mut!(STATE) }
}

fn list(s: &State) -> &'static List {
    &LISTS[s.list as usize]
}

fn count(l: &List) -> u16 {
    l.runs.iter().map(|r| r.2).sum()
}

/// Frequency and shown number of channel `ch` in list `l`.
fn chan(l: &List, mut ch: u16) -> (u32, u16) {
    for r in l.runs {
        if ch < r.2 {
            let num = if r.3 == 0 { 0 } else { r.3 + ch };
            return (r.0 + ch as u32 * r.1, num);
        }
        ch -= r.2;
    }
    (0, 0)
}

fn skipped(s: &State, ch: u16) -> bool {
    s.skip[ch as usize / 8] & (1 << (ch % 8)) != 0
}

fn raw_of(dbm: i16) -> u16 {
    (dbm as i32 + RSSI_DBM_BASE).max(0) as u16
}

#[no_mangle]
pub extern "C" fn app_entry(api: &Api, ev: AppEvent) -> AppResult {
    unsafe {
        API_PTR = api as *const Api;
    }
    match ev {
        AppEvent::Enter => {
            let s = st();
            s.in_list = true;
            s.listening = false;
            s.dirty = true;
            (api.set_backlight_hold)(true);
            AppResult::Continue
        }
        AppEvent::Key { id, kind } => key(api, id, kind),
        AppEvent::Tick { .. } => tick(api),
        AppEvent::Draw => draw(api),
        AppEvent::Leave => {
            (api.set_af_out)(false);
            (api.set_backlight_hold)(false);
            (api.set_modulation)(0);
            AppResult::Continue
        }
    }
}

fn start(api: &Api, s: &mut State) {
    let l = list(s);
    s.in_list = false;
    s.ch = 0;
    s.paused = false;
    s.listening = false;
    s.last = -1;
    for b in s.skip.iter_mut() {
        unsafe { core::ptr::write_volatile(b, 0) };
    }
    (api.set_modulation)(if l.am { 1 } else { 0 });
    (api.set_rx_freq)(chan(l, 0).0);
    (api.set_bandwidth)(l.wide);
    (api.set_subaudio_rx)(0);
    (api.enter_rx)();
    (api.set_holds_rx)(false);
    (api.set_af_out)(false);
    s.dirty = true;
}

fn tune(api: &Api, s: &State) {
    let l = list(s);
    (api.retune_rx)(chan(l, s.ch).0, l.wide);
}

fn next(s: &mut State, up: bool) {
    let n = count(list(s));
    s.ch = if up { (s.ch + 1) % n } else { (s.ch + n - 1) % n };
}

fn stop_listening(api: &Api, s: &mut State) {
    s.listening = false;
    (api.set_af_out)(false);
    s.dirty = true;
}

fn tick(api: &Api) -> AppResult {
    let s = st();
    if s.in_list {
        return AppResult::Continue;
    }
    let now = (api.uptime_100us)();
    if s.listening || s.paused {
        let rssi = (api.read_rssi)();
        if rssi != s.rssi {
            s.rssi = rssi;
            s.dirty = true;
        }
        if s.listening {
            if rssi + 3 >= raw_of(s.sql) {
                s.above = now;
            } else if now.wrapping_sub(s.above) >= HANG_100US {
                stop_listening(api, s);
                next(s, true);
            }
        }
        return AppResult::Continue;
    }
    // Scan: as many channels as fit in the tick, stop on the first signal.
    let n = count(list(s));
    let mut tried = 0;
    while tried < n {
        if !skipped(s, s.ch) {
            tune(api, s);
            let t0 = (api.uptime_100us)();
            while (api.uptime_100us)().wrapping_sub(t0) < DWELL_100US {}
            let rssi = (api.read_rssi)();
            if rssi >= raw_of(s.sql) {
                s.listening = true;
                s.rssi = rssi;
                s.above = (api.uptime_100us)();
                s.last = s.ch as i32;
                (api.set_af_out)(true);
                s.dirty = true;
                return AppResult::Continue;
            }
        }
        next(s, true);
        tried += 1;
        if (api.uptime_100us)().wrapping_sub(now) >= TICK_BUDGET_100US {
            break;
        }
    }
    s.dirty = true;
    AppResult::Continue
}

fn key(api: &Api, id: u8, kind: u8) -> AppResult {
    let s = st();
    if id == KEY_EXIT && kind == KIND_LONG {
        return AppResult::Exit;
    }
    let arrow = matches!(id, KEY_UP | KEY_DOWN);
    if kind != KIND_SINGLE && !(kind == KIND_REPEAT && arrow) {
        return AppResult::Continue;
    }
    s.dirty = true;
    if s.in_list {
        let n = LISTS.len() as u8;
        match id {
            KEY_UP => s.list = (s.list + n - 1) % n,
            KEY_DOWN => s.list = (s.list + 1) % n,
            KEY_MENU => start(api, s),
            KEY_EXIT => return AppResult::Exit,
            _ => {}
        }
        return AppResult::Continue;
    }
    match id {
        KEY_EXIT => {
            stop_listening(api, s);
            s.in_list = true;
        }
        KEY_MENU => {
            s.paused = !s.paused;
            if s.paused {
                (api.set_af_out)(true);
                s.listening = false;
                tune(api, s);
            } else {
                stop_listening(api, s);
            }
        }
        KEY_UP | KEY_DOWN => {
            stop_listening(api, s);
            next(s, id == KEY_UP);
            if s.paused {
                tune(api, s);
                (api.set_af_out)(true);
            }
        }
        KEY_ASTERISK => s.sql = (s.sql + 2).min(SQL_MAX),
        KEY_POUND => s.sql = (s.sql - 2).max(SQL_MIN),
        KEY_SIDE1 => {
            s.skip[s.ch as usize / 8] |= 1 << (s.ch % 8);
            stop_listening(api, s);
            next(s, true);
            // Paused: listen on the next channel, as UP does.
            if s.paused {
                tune(api, s);
                (api.set_af_out)(true);
            }
        }
        _ => {}
    }
    AppResult::Continue
}

// drawing

struct Buf {
    b: [u8; 24],
    n: usize,
}

impl Buf {
    fn new() -> Buf {
        Buf { b: [0; 24], n: 0 }
    }
    fn s(&mut self, t: &[u8]) {
        for &c in t {
            if self.n < 24 {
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
    fn freq(&mut self, api: &Api, hz: u32) {
        let mut t = [0u8; 16];
        let n = ((api.fmt_freq)(hz, t.as_mut_ptr()) as usize).min(16);
        self.s(&t[..n.saturating_sub(1)]); // 4 decimals: 446.0062
    }
    fn dbm(&mut self, api: &Api, d: i32) {
        self.s(b"-");
        self.u(api, d.unsigned_abs());
        self.s(b"dBm");
    }
    fn t(&self) -> &[u8] {
        &self.b[..self.n]
    }
}

fn put(api: &Api, x: i16, y: i16, t: &[u8], fg: u16, bg: u16, f: u8) {
    (api.draw_text)(x, y, t.as_ptr(), t.len() as u16, fg, bg, f);
}

fn chan_label(api: &Api, l: &List, ch: u16, b: &mut Buf) {
    let (hz, num) = chan(l, ch);
    if num != 0 {
        b.s(l.short);
        b.s(b" ");
        b.u(api, num as u32);
        b.s(b"  ");
    }
    b.freq(api, hz);
}

fn draw(api: &Api) -> AppResult {
    let s = st();
    if !s.dirty {
        return AppResult::Continue;
    }
    s.dirty = false;
    if s.in_list {
        s.up = false;
        draw_lists(api, s);
        return AppResult::Continue;
    }
    let l = list(s);
    let shown = unsafe { &mut *core::ptr::addr_of_mut!(SHOWN) };
    if !s.up {
        // Just opened: what stays the same while scanning.
        s.up = true;
        s.up_paused = !s.paused;
        shown.clear();
        (api.fill_rect)(0, 0, W as u16, 110, BLACK);
        (api.fill_rect)(0, 10, W as u16, 1, ACCENT);
        put(api, 3, 0, l.name, WHITE, BLACK, F6);
        if l.am {
            put(api, W - 13, 1, b"AM", SUB, BLACK, F5);
        }
        let mut c = Buf::new();
        c.u(api, count(l) as u32);
        c.s(b" ch");
        put(api, W - 3 - c.n as i16 * 6, 84, c.t(), GRAY, BLACK, F6);
    }

    // The channel being scanned or heard, big. Each line is painted over the
    // old one, and only if it changed.
    let (hz, num) = chan(l, s.ch);
    let mut f = Buf::new();
    f.freq(api, hz);
    let color = if s.listening { GREEN } else if s.paused { AMBER } else { CYAN };
    shown.line(api, 0, 0, W, (W - f.n as i16 * 9) / 2, 18, f.t(), color, BLACK, F9);
    let mut c = Buf::new();
    if num != 0 {
        c.s(l.short);
        c.s(b" ");
        c.u(api, num as u32);
    }
    shown.line(api, 1, 0, W, (W - c.n as i16 * 6) / 2, 40, c.t(), WHITE, BLACK, F6);
    let mut st_line = Buf::new();
    if s.listening || s.paused {
        st_line.s(if s.paused { b"Paused " } else { b"RX " });
        st_line.dbm(api, s.rssi as i32 - RSSI_DBM_BASE);
    } else {
        st_line.s(b"Scanning");
    }
    shown.line(api, 2, 0, W, (W - st_line.n as i16 * 6) / 2, 56, st_line.t(), color, BLACK, F6);

    // Squelch level and the last channel heard.
    let mut q = Buf::new();
    q.s(b"SQL ");
    q.dbm(api, s.sql as i32);
    shown.line(api, 3, 0, 100, 3, 84, q.t(), GRAY, BLACK, F6);
    let mut b = Buf::new();
    if s.last >= 0 {
        b.s(b"Last ");
        chan_label(api, l, s.last as u16, &mut b);
    }
    shown.line(api, 4, 0, W, 3, 100, b.t(), WHITE, BLACK, F6);

    if s.paused != s.up_paused {
        s.up_paused = s.paused;
        hints(api, if s.paused { b"MENU go|*/# sql|S1 skip" } else { b"MENU pause|*/# sql|S1 skip" });
    }
    AppResult::Continue
}

/// The hint bar: "KEY what|KEY what", each key on a light chip, as in the
/// other apps.
const BAR: u16 = 0x0861;
const CAP: u16 = 0xBDF7;
const SUB: u16 = 0x9CF3;
fn hints(api: &Api, line: &[u8]) {
    (api.fill_rect)(0, 110, W as u16, 18, BAR);
    let mut x = 2i16;
    for item in line.split(|&c| c == b'|') {
        let sp = item.iter().position(|&c| c == b' ').unwrap_or(item.len());
        let (k, t) = (&item[..sp], &item[(sp + 1).min(item.len())..]);
        let kw = k.len() as i16 * 5 + 3;
        (api.fill_rect)(x, 114, kw as u16, 8, CAP);
        put(api, x + 2, 114, k, BLACK, CAP, F5);
        x = (api.draw_text)(x + kw + 2, 114, t.as_ptr(), t.len() as u16, SUB, BAR, F5) as i16 + 5;
    }
}

fn draw_lists(api: &Api, s: &State) {
    const N: usize = LISTS.len();
    static mut ROWS: [ListRow; N] =
        [ListRow { label: [0; 16], value: [0; 18], has_value: false, cursor: -1 }; N];
    let rows = unsafe { &mut *core::ptr::addr_of_mut!(ROWS) };
    for (i, l) in LISTS.iter().enumerate() {
        let r = &mut rows[i];
        r.label[..l.name.len()].copy_from_slice(l.name);
        let mut b = Buf::new();
        b.u(api, count(l) as u32);
        r.value[..b.n].copy_from_slice(b.t());
        r.has_value = true;
    }
    let title = b"Band scan";
    (api.draw_list)(title.as_ptr(), title.len() as u16, rows.as_ptr(), N as u16, 0,
                    s.list as u16, N as u16, false);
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
