#![no_std]
#![no_main]

//! SIGNAL CHART: the signal strength on one frequency over time, as a
//! chart. Each of the 140 columns is one stretch of time (0.5 s to 5 min):
//! a bar to its strongest reading, a dot at its average, the bar blue when
//! the squelch opened in it. Below: now, max, average and how much of the
//! time the squelch was open.
//!
//! The frequency is the main screen's; 5 types another. ^v time per
//! column (clears the chart), MENU pause, 1 audio on / off, 0 clear,
//! EXIT quit. The time per column and audio are kept (NOR 0x19D000).

#[path = "../../shown.rs"]
mod shown;
use shown::Shown;

use bf5rh_abi::{Api, AppEvent, AppResult};

static mut API_PTR: *const Api = core::ptr::null();

const KIND_SINGLE: u8 = 2;
const KEY_MENU: u8 = 12;
const KEY_EXIT: u8 = 13;
const KEY_UP: u8 = 14;
const KEY_DOWN: u8 = 15;

const F5: u8 = 0;
const F6: u8 = 1;
const F9: u8 = 2;

const BLACK: u16 = 0x0000;
const WHITE: u16 = 0xFFFF;
const ACCENT: u16 = 0x249F;
const CYAN: u16 = 0x069C;
const GREEN: u16 = 0x07E0;
const AMBER: u16 = 0xFE40;
const RED: u16 = 0xF8A0;
const SUB: u16 = 0x9CF3;
const DIM: u16 = 0x4208;
const GRID: u16 = 0x2104;
const QUIET: u16 = 0x3186;
const BAR: u16 = 0x0861;
const CAP: u16 = 0xBDF7;

const W: i16 = 160;
const HINT_Y: i16 = 110;

// The chart: 140 columns right of the scale, -130 to -40 dBm.
const COLS: usize = 140;
const X0: i16 = 20;
const TOP: i16 = 14;
const BOT: i16 = 86;
const LO: i32 = -130;
const HI: i32 = -40;

/// Time per column (100 us units) and its label, and the chart's span.
const IV: [u32; 6] = [5_000, 10_000, 50_000, 150_000, 600_000, 3_000_000];
const IV_TEXT: [&[u8]; 6] = [b"0.5 s", b"1 s", b"5 s", b"15 s", b"1 min", b"5 min"];
const SPAN_TEXT: [&[u8]; 6] = [b"70 s", b"2 min", b"12 min", b"35 min", b"2 h 20", b"11 h 40"];
/// A reading every 0.1 s.
const SAMPLE: u32 = 1_000;
const NOTICE: u32 = 25_000;

const RX_MIN_HZ: u32 = 16_000_000;
const RX_MAX_HZ: u32 = 560_000_000;
const AM_LOW_HZ: u32 = 108_000_000;
const AM_HIGH_HZ: u32 = 136_999_999;
const FREQ_DIGITS: usize = 8;

const SAVE_ADDR: u32 = 0x19_D000;
const SAVE_MAGIC: [u8; 2] = *b"SC";

/// A column: strongest and average reading (dBm + 160; 0 = none), and
/// whether the squelch opened.
#[derive(Clone, Copy)]
struct Col {
    max: u8,
    avg: u8,
    open: bool,
}

const COL0: Col = Col { max: 0, avg: 0, open: false };

struct S {
    hz: u32,
    wide: bool,
    audio: bool,
    paused: bool,
    iv: u8,
    saved: [u8; 2],
    cols: [Col; COLS],
    /// The newest column's index; how many are filled.
    head: usize,
    n: usize,
    // The column being gathered.
    b_max: u8,
    b_sum: u32,
    b_cnt: u32,
    b_open: bool,
    t_col: u32,
    t_sample: u32,
    // Totals over the chart.
    now: u8,
    all_max: u8,
    all_sum: u32,
    all_cnt: u32,
    open_cnt: u32,
    input: [u8; FREQ_DIGITS],
    input_len: usize,
    typing: bool,
    note: &'static [u8],
    note_col: u16,
    t_note: u32,
    full: bool,
    chart: bool,
    stats: bool,
    hint: bool,
}

static mut ST: S = S {
    hz: 0,
    wide: false,
    audio: true,
    paused: false,
    iv: 1,
    saved: [1, 1],
    cols: [COL0; COLS],
    head: 0,
    n: 0,
    b_max: 0,
    b_sum: 0,
    b_cnt: 0,
    b_open: false,
    t_col: 0,
    t_sample: 0,
    now: 0,
    all_max: 0,
    all_sum: 0,
    all_cnt: 0,
    open_cnt: 0,
    input: [0; FREQ_DIGITS],
    input_len: 0,
    typing: false,
    note: b"",
    note_col: WHITE,
    t_note: 0,
    full: true,
    chart: true,
    stats: true,
    hint: true,
};

fn s() -> &'static mut S {
    unsafe { &mut *core::ptr::addr_of_mut!(ST) }
}

fn gapi() -> &'static Api {
    unsafe { &*API_PTR }
}

fn now() -> u32 {
    (gapi().uptime_100us)()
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

fn tune(api: &Api, st: &S) {
    let am = (AM_LOW_HZ..=AM_HIGH_HZ).contains(&st.hz);
    (api.set_modulation)(if am { 1 } else { 0 });
    (api.set_rx_freq)(st.hz);
    (api.set_bandwidth)(st.wide);
    (api.set_subaudio_rx)(0);
    (api.set_sql_level)((api.settings_get)(0) as u8);
    (api.enter_rx)();
    if !st.audio {
        mute(api);
    }
}

/// `enter_rx` hands squelch and audio to the firmware; taking that back mutes.
fn mute(api: &Api) {
    (api.set_holds_rx)(false);
    (api.set_af_out)(false);
}

/// The squelch, read from the RF chip (REG_0C bit 1) through the register
/// gateway.
fn sq_open(api: &Api) -> bool {
    (api.correct_measured_freq_word)(0x0C << 16) & 2 != 0
}

#[inline(never)]
fn enter(api: &Api) -> AppResult {
    let st = s();
    st.hz = (api.get_master_freq)();
    let mut c = [0u8; 20];
    (api.side_cfg_read)(c.as_mut_ptr(), 20);
    st.wide = c[0] != 0;
    let mut v = [0u8; 4];
    (api.nor_read)(SAVE_ADDR, v.as_mut_ptr(), 4);
    if v[..2] == SAVE_MAGIC && (v[2] as usize) < IV.len() && v[3] < 2 {
        st.iv = v[2];
        st.audio = v[3] == 1;
    }
    st.saved = [st.iv, st.audio as u8];
    clear(st);
    tune(api, st);
    AppResult::Continue
}

fn leave(api: &Api) {
    let st = s();
    (api.set_af_out)(false);
    let cur = [st.iv, st.audio as u8];
    if cur != st.saved {
        let b = [SAVE_MAGIC[0], SAVE_MAGIC[1], cur[0], cur[1]];
        if (api.nor_erase_sector)(SAVE_ADDR) {
            (api.nor_write)(SAVE_ADDR, b.as_ptr(), 4);
        }
        st.saved = cur;
    }
}

fn clear(st: &mut S) {
    st.cols = [COL0; COLS];
    st.head = 0;
    st.n = 0;
    st.all_max = 0;
    st.all_sum = 0;
    st.all_cnt = 0;
    st.open_cnt = 0;
    restart(st);
    st.chart = true;
    st.stats = true;
}

/// A fresh column from now.
fn restart(st: &mut S) {
    st.b_max = 0;
    st.b_sum = 0;
    st.b_cnt = 0;
    st.b_open = false;
    st.t_col = now();
    st.t_sample = st.t_col;
}

#[inline(never)]
fn tick(api: &Api) -> AppResult {
    let st = s();
    let t = now();
    if st.note.len() != 0 && t.wrapping_sub(st.t_note) >= NOTICE {
        st.note = b"";
        st.hint = true;
    }
    if t.wrapping_sub(st.t_sample) < SAMPLE {
        return AppResult::Continue;
    }
    st.t_sample = st.t_sample.wrapping_add(SAMPLE);
    if t.wrapping_sub(st.t_sample) >= SAMPLE {
        st.t_sample = t; // fell behind (a long draw): no catching up
    }
    let v = (api.read_rssi)().clamp(1, 255) as u8;
    let open = sq_open(api);
    st.now = v;
    st.stats = true;
    if st.paused || st.typing {
        return AppResult::Continue;
    }
    st.b_max = st.b_max.max(v);
    st.b_sum += v as u32;
    st.b_cnt += 1;
    st.b_open |= open;
    st.all_max = st.all_max.max(v);
    st.all_sum += v as u32;
    st.all_cnt += 1;
    st.open_cnt += open as u32;
    if t.wrapping_sub(st.t_col) >= IV[st.iv as usize] {
        push(st);
        st.t_col = st.t_col.wrapping_add(IV[st.iv as usize]);
        if t.wrapping_sub(st.t_col) >= IV[st.iv as usize] {
            st.t_col = t;
        }
        st.chart = true;
    }
    AppResult::Continue
}

fn push(st: &mut S) {
    st.head = (st.head + 1) % COLS;
    st.cols[st.head] = Col {
        max: st.b_max,
        avg: if st.b_cnt == 0 { 0 } else { (st.b_sum / st.b_cnt) as u8 },
        open: st.b_open,
    };
    st.n = (st.n + 1).min(COLS);
    st.b_max = 0;
    st.b_sum = 0;
    st.b_cnt = 0;
    st.b_open = false;
}

// --- keys -----------------------------------------------------------------------

fn notice(st: &mut S, t: &'static [u8], c: u16) {
    st.note = t;
    st.note_col = c;
    st.t_note = now();
    st.hint = true;
}

#[inline(never)]
fn key(api: &Api, id: u8, kind: u8) -> AppResult {
    let st = s();
    if kind != KIND_SINGLE {
        return AppResult::Continue;
    }
    if st.typing {
        match id {
            0..=9 => {
                if st.input_len < FREQ_DIGITS {
                    st.input[st.input_len] = id;
                    st.input_len += 1;
                }
                if st.input_len == FREQ_DIGITS {
                    commit_freq(api, st);
                }
            }
            KEY_MENU => commit_freq(api, st),
            KEY_EXIT => {
                st.typing = false;
                st.full = true;
            }
            _ => {}
        }
        st.chart = true;
        return AppResult::Continue;
    }
    match id {
        // No Leave event follows an app's own Exit: saved here.
        KEY_EXIT => {
            leave(api);
            return AppResult::Exit;
        }
        KEY_MENU => {
            st.paused = !st.paused;
            if !st.paused {
                restart(st);
            }
            notice(st, if st.paused { &b"Paused"[..] } else { &b"Going on"[..] }, if st.paused { AMBER } else { GREEN });
        }
        KEY_UP | KEY_DOWN => {
            let n = IV.len() as u8;
            st.iv = if id == KEY_UP { (st.iv + 1) % n } else { (st.iv + n - 1) % n };
            clear(st);
        }
        1 => {
            st.audio = !st.audio;
            if st.audio {
                tune(api, st);
            } else {
                mute(api);
            }
            notice(st, if st.audio { &b"Audio on"[..] } else { &b"Muted"[..] }, SUB);
        }
        5 => {
            st.typing = true;
            st.input_len = 0;
            st.full = true;
        }
        0 => {
            clear(st);
            notice(st, b"Cleared", SUB);
        }
        _ => {}
    }
    st.stats = true;
    AppResult::Continue
}

#[inline(never)]
fn commit_freq(api: &Api, st: &mut S) {
    let mut f: u32 = 0;
    for i in 0..FREQ_DIGITS {
        f = f * 10 + if i < st.input_len { st.input[i] as u32 } else { 0 };
    }
    let typed = st.input_len > 0;
    st.typing = false;
    st.full = true;
    if !typed {
        return;
    }
    // Eight digits, xxx.xxxxx MHz: tens of Hz.
    let hz = f * 10;
    if (RX_MIN_HZ..=RX_MAX_HZ).contains(&hz) {
        st.hz = hz;
        clear(st);
        tune(api, st);
    } else {
        notice(st, b"Out of range", RED);
    }
}

// --- drawing -----------------------------------------------------------------------

struct Buf {
    b: [u8; 32],
    n: usize,
}

impl Buf {
    fn new() -> Self {
        Buf { b: [0; 32], n: 0 }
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
    /// dBm from a reading (dBm + 160), or "--".
    #[inline(never)]
    fn dbm(&mut self, v: u8) -> &mut Self {
        if v == 0 {
            return self.s(b"--");
        }
        let d = v as i32 - 160;
        if d < 0 {
            self.s(b"-");
        }
        self.u(d.unsigned_abs())
    }
    #[inline(never)]
    fn u(&mut self, v: u32) -> &mut Self {
        let mut d = [0u8; 10];
        let (mut v, mut k) = (v, 0);
        loop {
            d[k] = b'0' + (v % 10) as u8;
            v /= 10;
            k += 1;
            if v == 0 {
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
    (gapi().draw_text)(x, y, t.as_ptr(), t.len() as u16, fg, bg, f) as i16
}

#[inline(never)]
fn put_r(x: i16, y: i16, t: &[u8], fg: u16, bg: u16, f: u8) {
    let w = if f == F5 { 5 } else { 6 };
    put(x - t.len() as i16 * w, y, t, fg, bg, f);
}

#[inline(never)]
fn fill(x: i16, y: i16, w: i16, h: i16, c: u16) {
    (gapi().fill_rect)(x, y, w as u16, h as u16, c);
}

/// The hint bar: keycaps and what they do, "KEY what|KEY what"; or the
/// notice, while there is one.
#[inline(never)]
fn hints(st: &S, line: &[u8]) {
    fill(0, HINT_Y, W, 128 - HINT_Y, BAR);
    if st.note.len() != 0 {
        put(4, HINT_Y + 5, st.note, st.note_col, BAR, F6);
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

/// The chart's y for a reading (dBm + 160).
fn y_of(v: u8) -> i16 {
    let d = (v as i32 - 160).clamp(LO, HI);
    BOT - ((d - LO) * (BOT - TOP) as i32 / (HI - LO)) as i16
}

static mut SHOWN: Shown<4> = Shown::new();

fn shown() -> &'static mut Shown<4> {
    unsafe { &mut *core::ptr::addr_of_mut!(SHOWN) }
}

#[inline(never)]
fn draw(api: &Api) -> AppResult {
    let st = s();
    if st.full {
        st.full = false;
        draw_still(api, st);
        shown().clear();
        st.chart = true;
        st.stats = true;
        st.hint = true;
    }
    if st.hint {
        st.hint = false;
        hints(st, if st.typing { &b"MENU ok|EXIT back"[..] } else { &b"MENU pause|^v time|1 audio|5 freq|0 clear|EXIT"[..] });
    }
    if st.chart {
        st.chart = false;
        if st.typing {
            draw_input(st);
        } else {
            draw_chart(api, st);
        }
    }
    if st.stats && !st.typing {
        st.stats = false;
        draw_stats(api, st);
    }
    AppResult::Continue
}

/// What doesn't change while the chart runs.
#[inline(never)]
fn draw_still(api: &Api, st: &S) {
    fill(0, 0, W, HINT_Y, BLACK);
    put(3, 0, b"Signal chart", WHITE, BLACK, F6);
    fill(0, 10, W, 1, ACCENT);
    let mut f = [0u8; 12];
    let n = (api.fmt_freq)(st.hz, f.as_mut_ptr()) as usize;
    put_r(157, 1, &f[..n.min(12)], SUB, BLACK, F5);
    if st.typing {
        put(4, 26, b"Frequency, MHz", SUB, BLACK, F6);
        put(4, 70, b"MENU takes it as typed:", DIM, BLACK, F5);
        put(4, 80, b"4 4 6 MENU is 446.00000", DIM, BLACK, F5);
        return;
    }
    // The scale: a line every 20 dB, labelled on the left.
    let mut d = -120;
    while d <= -60 {
        let mut b = Buf::new();
        b.u((-d) as u32);
        put_r(X0 - 3, y_of((d + 160) as u8) - 3, b.t(), DIM, BLACK, F5);
        d += 20;
    }
}

/// Oldest on the left, the newest at the right edge. Each column goes to the
/// screen in its final colours, so nothing is seen being wiped.
#[inline(never)]
fn draw_chart(api: &Api, st: &S) {
    const H: usize = (BOT - TOP + 1) as usize;
    let mut px = [0u16; H];
    for i in 0..COLS {
        let age = COLS - 1 - i;
        let c = if age < st.n { st.cols[(st.head + COLS - age) % COLS] } else { COL0 };
        let (top, avg) = if c.max == 0 { (BOT + 1, BOT + 1) } else { (y_of(c.max), y_of(c.avg)) };
        for (k, p) in px.iter_mut().enumerate() {
            let y = TOP + k as i16;
            *p = if y == avg {
                CYAN
            } else if y >= top {
                if c.open { ACCENT } else { QUIET }
            } else {
                BLACK
            };
        }
        if i % 3 == 0 {
            let mut d = -120;
            while d <= -60 {
                let y = y_of((d + 160) as u8);
                if y < top {
                    px[(y - TOP) as usize] = GRID;
                }
                d += 20;
            }
        }
        (api.blit)(X0 + i as i16, TOP, 1, H as u16, px.as_ptr());
    }
}

/// Under the chart: each value painted over the old one when it changes.
#[inline(never)]
fn draw_stats(api: &Api, st: &S) {
    let sh = shown();
    let mut b = Buf::new();
    b.s(b"Now ").dbm(st.now).s(b" dBm");
    sh.line(api, 0, 3, 100, 3, BOT + 4, b.t(), WHITE, BLACK, F6);
    let mut b = Buf::new();
    let col = if st.paused {
        b.s(b"Paused");
        AMBER
    } else {
        let pct = if st.all_cnt == 0 { 0 } else { st.open_cnt * 100 / st.all_cnt };
        b.s(b"Open ").u(pct).s(b"%");
        if pct > 0 { ACCENT } else { SUB }
    };
    sh.line(api, 1, 100, W - 3, W - 3 - b.n as i16 * 6, BOT + 4, b.t(), col, BLACK, F6);
    let mut b = Buf::new();
    let avg = if st.all_cnt == 0 { 0 } else { (st.all_sum / st.all_cnt) as u8 };
    b.s(b"Max ").dbm(st.all_max).s(b" Avg ").dbm(avg);
    sh.line(api, 2, 3, 90, 3, BOT + 15, b.t(), SUB, BLACK, F5);
    let mut b = Buf::new();
    b.s(IV_TEXT[st.iv as usize]).s(b"/").s(SPAN_TEXT[st.iv as usize]);
    sh.line(api, 3, 90, W - 3, W - 3 - b.n as i16 * 5, BOT + 15, b.t(), DIM, BLACK, F5);
}

/// The digits typed so far: always nine characters, painted over the old.
#[inline(never)]
fn draw_input(st: &S) {
    let mut b = Buf::new();
    for i in 0..FREQ_DIGITS {
        if i == 3 {
            b.s(b".");
        }
        b.s(&[if i < st.input_len { b'0' + st.input[i] } else { b'_' }]);
    }
    put(4, 44, b.t(), AMBER, BLACK, F9);
}

// --- runtime -----------------------------------------------------------------------

#[panic_handler]
fn panic(_info: &core::panic::PanicInfo) -> ! {
    unsafe {
        let p = API_PTR;
        if !p.is_null() {
            ((*p).app_fault)(0);
        }
    }
    loop {}
}

#[no_mangle]
pub unsafe extern "C" fn __aeabi_memcpy(d: *mut u8, s: *const u8, n: usize) {
    for i in 0..n {
        core::ptr::write_volatile(d.add(i), core::ptr::read_volatile(s.add(i)));
    }
}
#[no_mangle]
pub unsafe extern "C" fn __aeabi_memcpy4(d: *mut u8, s: *const u8, n: usize) {
    __aeabi_memcpy(d, s, n)
}
#[no_mangle]
pub unsafe extern "C" fn __aeabi_memcpy8(d: *mut u8, s: *const u8, n: usize) {
    __aeabi_memcpy(d, s, n)
}
#[no_mangle]
pub unsafe extern "C" fn __aeabi_memset(d: *mut u8, n: usize, c: i32) {
    for i in 0..n {
        core::ptr::write_volatile(d.add(i), c as u8);
    }
}
#[no_mangle]
pub unsafe extern "C" fn __aeabi_memset4(d: *mut u8, n: usize, c: i32) {
    __aeabi_memset(d, n, c)
}
#[no_mangle]
pub unsafe extern "C" fn __aeabi_memset8(d: *mut u8, n: usize, c: i32) {
    __aeabi_memset(d, n, c)
}
#[no_mangle]
pub unsafe extern "C" fn __aeabi_memclr(d: *mut u8, n: usize) {
    __aeabi_memset(d, n, 0)
}
#[no_mangle]
pub unsafe extern "C" fn __aeabi_memclr4(d: *mut u8, n: usize) {
    __aeabi_memset(d, n, 0)
}
#[no_mangle]
pub unsafe extern "C" fn __aeabi_memclr8(d: *mut u8, n: usize) {
    __aeabi_memset(d, n, 0)
}
