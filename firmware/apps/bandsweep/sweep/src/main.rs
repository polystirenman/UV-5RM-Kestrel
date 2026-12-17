#![no_std]
#![no_main]

//! BAND SWEEP, part 1: the sweep. Repeated passes over a whole band, far
//! wider than SPECTRUM's 128 bins: only the strongest reading per screen
//! column is kept, plus a list of exact frequencies, so a 9600-step pass
//! fits the 8 KB app arena.
//!
//! Keys:
//! - UP / DOWN pick a hit, MENU listens to it (its CTCSS/DCS is detected and
//!   shown), hold MENU tunes the VFO there (with the tone) and leaves
//! - while listening: UP / DOWN squelch (0 open .. 9, kept), Side 1 skips
//!   that signal for good, MENU / EXIT back to the sweep, 9 auto listen off
//! - * / # trigger line up / down, A/B next band, 9 auto listen (a new
//!   signal plays until it has been quiet for the hang time, then the
//!   sweep goes on); step, dwell, listening mode and hang time are in setup
//! - Side 1 ignores the picked hit (kept between uses, setup clears them)
//! - 5 setup (part 2), 7 the full hit list (part 3); hold * saves the
//!   picked hit to a channel, hold # every hit (part 3 does it)
//! - EXIT leaves

#[path = "../../common.rs"]
mod common;

use bf5rh_abi::{Api, AppEvent, AppResult};
use common::*;

const GRID: u16 = 0x2124;
const HOLD: u16 = 0x1110;
const BAR_BG: u16 = 0x10A3;

const COLS: usize = 160;
const GRAPH_TOP: i16 = 10;
const GRAPH_BOTTOM: i16 = 62;
const CURSOR_Y: i16 = 63;
const LIST_Y: i16 = 66;
const ROW_H: i16 = 9;
const LIST_ROWS: usize = 5;
const STATUS_Y: i16 = 111;
const HINT_Y: i16 = 120;

const AM_LOW_HZ: u32 = 108_000_000;
const AM_HIGH_HZ: u32 = 136_000_000;

/// dB of the graph kept below the noise floor, so noise reads as low grass.
const GRAPH_BELOW_FLOOR: u8 = 4;
const GRAPH_RAW_SPAN: u32 = 70;
const CONFIRM_100US: u16 = 10;
const TICK_BUDGET_100US: u32 = 500;
const INITIAL_FLOOR: u8 = 70; // -100 dBm
const FLOOR_EVERY: u16 = 256;
const AGC_SWEEP: i8 = 0;
const AGC_AUTO: i8 = -1;

#[derive(Clone, Copy, PartialEq)]
enum View {
    Sweep,
    Listen,
}

struct State {
    view: View,
    /// Settings, hits and ignored frequencies (shared with the other parts).
    r: Rec,

    lo_hz: u32,
    total: u32,
    pos: u32,
    pass: u16,
    pass_start: u32,
    /// Tenths of a second the last full pass took; 0 until one has finished.
    pass_tenths: u32,

    /// Running median of every reading, in 1/16 dB: each sample nudges it
    /// 1/8 dB toward itself, so it settles where half are above and half
    /// below: the noise floor, as signals are few.
    floor16: u16,
    samples: u16,
    graph_base: u8,

    cur: [u8; COLS],
    hold: [u8; COLS],
    dirty_lo: usize,
    dirty_hi: usize,
    cursor_col: usize,
    scroll: usize,

    run_hz: u32,
    run_peak: u8,
    run_pos: u32,

    listen_hz: u32,
    /// When the signal listened to was last heard.
    heard: u32,
    /// The speaker is on (squelch open).
    open: bool,
    /// The key bar on screen (255 none): redrawing the same would flicker.
    bar: u8,

    list_dirty: bool,
    status_dirty: bool,
    full: bool,
}

static mut STATE: State = State {
    view: View::Sweep,
    r: rec0(),
    lo_hz: 0,
    total: 1,
    pos: 0,
    pass: 0,
    pass_start: 0,
    pass_tenths: 0,
    floor16: 0,
    samples: 0,
    graph_base: 0,
    cur: [0; COLS],
    hold: [0; COLS],
    dirty_lo: COLS,
    dirty_hi: 0,
    cursor_col: 0,
    scroll: 0,
    run_hz: 0,
    run_peak: 0,
    run_pos: 0,
    listen_hz: 0,
    heard: 0,
    open: false,
    bar: 255,
    list_dirty: true,
    status_dirty: true,
    full: true,
};

fn state() -> &'static mut State {
    unsafe { &mut *core::ptr::addr_of_mut!(STATE) }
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
            tidy(api);
            AppResult::Continue
        }
    }
}

impl State {
    fn step_hz(&self) -> u32 {
        self.r.c.step_hz()
    }

    fn trigger(&self) -> u16 {
        self.r.floor as u16 + self.r.c.margin as u16
    }

    /// Everything measured belongs to one band and step: start over.
    fn restart(&mut self, now: u32) {
        let (lo, hi) = self.r.c.range();
        self.lo_hz = lo;
        self.total = (hi - lo) / self.step_hz() + 1;
        self.pos = 0;
        self.pass = 0;
        self.pass_tenths = 0;
        self.pass_start = now;
        self.set_floor(INITIAL_FLOOR);
        self.samples = 0;
        self.cur = [0; COLS];
        self.hold = [0; COLS];
        self.cursor_col = 0;
        self.r.n_hits = 0;
        self.r.sel = 0;
        self.scroll = 0;
        self.run_peak = 0;
        self.full = true;
    }

    fn set_floor(&mut self, f: u8) {
        self.floor16 = (f as u16) << 4;
        self.r.floor = f;
        self.graph_base = f - GRAPH_BELOW_FLOOR;
    }

    /// Rescaling moves every bar, so it happens rarely: once the first floor
    /// reading arrives, then at the end of each pass.
    fn rescale_graph(&mut self) {
        let base = self.r.floor.saturating_sub(GRAPH_BELOW_FLOOR);
        if base != self.graph_base {
            self.graph_base = base;
            self.dirty_lo = 0;
            self.dirty_hi = COLS - 1;
        }
    }

    fn is_ignored(&self, hz: u32) -> bool {
        let near = self.step_hz();
        self.r.ign[..self.r.n_ign as usize].iter().any(|&f| f.abs_diff(hz) <= near)
    }

    /// The hit at (or within a step of) `hz`.
    fn hit_at(&self, hz: u32) -> Option<usize> {
        let near = self.step_hz();
        self.r.hits().iter().position(|h| h.hz.abs_diff(hz) <= near)
    }

    fn selected(&self) -> usize {
        self.r.sel as usize
    }

    /// Strongest first, keeping the cursor on the frequency it was on.
    fn sort_hits(&mut self) {
        let n = self.r.n_hits as usize;
        let sel_hz = if n > 0 { self.r.hits[self.selected()].hz } else { 0 };
        for i in 1..n {
            let mut j = i;
            while j > 0 && self.r.hits[j].peak > self.r.hits[j - 1].peak {
                self.r.hits.swap(j, j - 1);
                j -= 1;
            }
        }
        if let Some(i) = self.r.hits().iter().position(|h| h.hz == sel_hz) {
            self.r.sel = i as u8;
        }
    }

    fn commit_hit(&mut self, hz: u32, peak: u8) {
        if self.is_ignored(hz) {
            return;
        }
        let pass = self.pass;
        match self.hit_at(hz) {
            Some(i) => {
                let h = &mut self.r.hits[i];
                if peak > h.peak {
                    h.peak = peak;
                    h.hz = hz;
                }
                if h.last_pass != pass {
                    h.last_pass = pass;
                    h.count = h.count.saturating_add(1);
                }
            }
            None => {
                let new = Hit { hz, peak, count: 1, last_pass: pass, ..NO_HIT };
                let n = self.r.n_hits as usize;
                if n < MAX_HITS {
                    self.r.hits[n] = new;
                    self.r.n_hits += 1;
                } else if peak > self.r.hits[MAX_HITS - 1].peak {
                    // Sorted, so the last entry is the weakest.
                    self.r.hits[MAX_HITS - 1] = new;
                } else {
                    return;
                }
            }
        }
        self.sort_hits();
        self.list_dirty = true;
    }

    /// A signal ended its run of steps: list it. Returns its frequency
    /// when auto listen should stop on it.
    fn end_run(&mut self) -> Option<u32> {
        if self.run_peak > 0 {
            let (hz, peak) = (self.run_hz, self.run_peak);
            self.run_peak = 0;
            self.commit_hit(hz, peak);
            if self.r.c.on(AUTO) && !self.is_ignored(hz) {
                return Some(hz);
            }
        }
        None
    }
}

fn start_sweep_rx(api: &Api) {
    (api.set_modulation)(0);
    (api.set_bandwidth)(true);
    (api.enter_rx)();
    (api.set_holds_rx)(false);
    (api.set_af_out)(false);
    (api.set_agc_fix)(AGC_SWEEP);
}

fn enter(api: &Api) -> AppResult {
    let st = state();
    let (what, hz) = hand_in(api);
    if what == 0 {
        // Starting: setup checks the record and picks the band first.
        return AppResult::Chain(SEG_SETUP);
    }
    st.r = Rec::read(api);
    let (n, sel, floor) = (st.r.n_hits, st.r.sel, st.r.floor);
    st.view = View::Sweep;
    st.bar = 255;
    st.restart((api.uptime_100us)());
    // The hits carry on (setup empties them when the band changes).
    st.r.n_hits = n;
    st.r.sel = sel;
    st.set_floor(floor.max(GRAPH_BELOW_FLOOR));
    for h in st.r.hits.iter_mut() {
        h.last_pass = u16::MAX;
    }
    start_sweep_rx(api);
    (api.set_backlight_hold)(true);
    if what == b'L' {
        listen_at(api, st, hz);
    }
    AppResult::Continue
}

/// To another part: what it needs is in NOR.
fn go(api: &Api, st: &State, seg: u8, what: u8) -> AppResult {
    st.r.store(api);
    hand_out(api, what, 0);
    AppResult::Chain(seg)
}

fn leave(api: &Api, st: &State) -> AppResult {
    st.r.store(api);
    tidy(api);
    AppResult::Exit
}

fn dwell(api: &Api, units: u16) {
    let t0 = (api.uptime_100us)();
    while (api.uptime_100us)().wrapping_sub(t0) < units as u32 {}
}

fn step(api: &Api, st: &mut State) {
    let pos = st.pos;
    let hz = st.lo_hz + pos * st.step_hz();
    (api.retune_rx)(hz, true);
    dwell(api, st.r.c.dwell as u16);
    let mut rssi = (api.read_rssi)();
    if rssi >= st.trigger() {
        // One noisy read shouldn't make a hit.
        dwell(api, CONFIRM_100US);
        rssi = rssi.min((api.read_rssi)());
    }
    let raw = rssi.min(255) as u8;

    let col = (pos * COLS as u32 / st.total) as usize;
    if raw > st.cur[col] {
        st.cur[col] = raw;
    }
    if raw > st.hold[col] {
        st.hold[col] = raw;
    }
    st.dirty_lo = st.dirty_lo.min(col);
    st.dirty_hi = st.dirty_hi.max(col);
    st.cursor_col = col;

    let r = (raw as u16) << 4;
    if r > st.floor16 {
        st.floor16 += 2;
    } else if r < st.floor16 {
        st.floor16 -= 2;
    }
    st.samples = st.samples.saturating_add(1);
    if st.samples % FLOOR_EVERY == 0 {
        st.r.floor = (st.floor16 >> 4) as u8;
        if st.pass == 0 && st.samples == FLOOR_EVERY {
            st.rescale_graph();
        }
        st.status_dirty = true;
    }

    let mut found = None;
    if rssi >= st.trigger() {
        // Adjacent steps are one signal: keep its strongest frequency.
        if st.run_peak > 0 && st.run_pos + 1 != pos {
            found = st.end_run();
        }
        if raw > st.run_peak {
            st.run_peak = raw;
            st.run_hz = hz;
        }
        st.run_pos = pos;
    } else {
        found = st.end_run();
    }

    st.pos += 1;
    if st.pos >= st.total {
        finish_pass(api, st);
    }
    if let Some(hz) = found {
        listen_at(api, st, hz);
    }
}

fn finish_pass(api: &Api, st: &mut State) {
    let _ = st.end_run();
    st.r.floor = (st.floor16 >> 4) as u8;
    st.rescale_graph();
    let now = (api.uptime_100us)();
    st.pass_tenths = now.wrapping_sub(st.pass_start) / 1000;
    st.pass_start = now;
    st.pass = st.pass.wrapping_add(1);
    st.pos = 0;
    st.samples = 0;
    st.cur = [0; COLS];
    st.dirty_lo = 0;
    st.dirty_hi = COLS - 1;
    st.status_dirty = true;
}

fn tick(api: &Api) -> AppResult {
    let st = state();
    if st.view == View::Sweep {
        let t0 = (api.uptime_100us)();
        loop {
            step(api, st);
            if st.pos == 0 || st.view != View::Sweep || (api.uptime_100us)().wrapping_sub(t0) >= TICK_BUDGET_100US {
                break;
            }
        }
        return AppResult::Continue;
    }
    st.status_dirty = true;
    let now = (api.uptime_100us)();
    // The tone, once heard, goes with the hit (list, tune, save).
    let idx = (api.detect_subaudio)();
    if idx >= 0 {
        if let Some(i) = st.hit_at(st.listen_hz) {
            if st.r.hits[i].tone != idx as i16 {
                st.r.hits[i].tone = idx as i16;
                st.list_dirty = true;
            }
        }
    }
    // The speaker, by the squelch level (0 always open), 3 dB hysteresis.
    let rssi = (api.read_rssi)();
    let sql = st.r.c.sql;
    let open = sql == 0 || rssi + if st.open { 3 } else { 0 } >= sql_raw(sql);
    if open != st.open {
        st.open = open;
        (api.set_af_out)(open);
    }
    // Squelch 0 is always open: then the trigger line decides.
    let heard = if sql == 0 { rssi >= st.trigger() } else { open };
    if heard {
        st.heard = now;
    } else if st.r.c.on(AUTO) && now.wrapping_sub(st.heard) >= HANGS[st.r.c.hang as usize] as u32 * 10_000 {
        stop_listen(api, st);
    }
    AppResult::Continue
}

fn listen_at(api: &Api, st: &mut State, hz: u32) {
    st.listen_hz = hz;
    st.heard = (api.uptime_100us)();
    if let Some(i) = st.hit_at(hz) {
        st.r.sel = i as u8;
    }
    st.view = View::Listen;
    st.list_dirty = true;
    st.status_dirty = true;
    let am = (AM_LOW_HZ..=AM_HIGH_HZ).contains(&hz);
    let m = if st.r.c.modsel > 0 { st.r.c.modsel - 1 } else { am as u8 };
    (api.set_agc_fix)(AGC_AUTO);
    (api.set_modulation)(m);
    (api.set_rx_freq)(hz);
    (api.set_bandwidth)(true);
    (api.set_subaudio_rx)(0);
    (api.enter_rx)();
    // The app opens the speaker itself (as SCANNER does), not the firmware.
    (api.set_holds_rx)(false);
    st.open = false;
    (api.set_af_out)(false);
    (api.set_subaudio_scan_filter)(true);
}

fn stop_listen(api: &Api, st: &mut State) {
    st.view = View::Sweep;
    st.status_dirty = true;
    st.list_dirty = true;
    // The sweep carries on from where it stopped.
    st.run_peak = 0;
    (api.set_subaudio_scan_filter)(false);
    start_sweep_rx(api);
}

/// The VFO goes to the hit listened to (or picked), with its tone.
fn to_vfo(api: &Api, st: &State) -> AppResult {
    let hz = if st.view == View::Listen {
        st.listen_hz
    } else if st.r.n_hits > 0 {
        st.r.hits[st.selected()].hz
    } else {
        return AppResult::Continue;
    };
    let tone = st.hit_at(hz).map(|i| st.r.hits[i].tone).unwrap_or(-1);
    let code = if tone >= 0 { (api.subaudio_code_of_index)(tone as i32) } else { 0 };
    (api.save_master_vfo)(hz, code);
    leave(api, st)
}

fn key(api: &Api, id: u8, kind: u8) -> AppResult {
    let st = state();
    let arrows = matches!(id, KEY_UP | KEY_DOWN);
    if kind == KIND_LONG && id == KEY_MENU {
        return to_vfo(api, st);
    }
    if st.view == View::Listen {
        if kind != KIND_SINGLE && !(kind == KIND_REPEAT && arrows) {
            return AppResult::Continue;
        }
        let c = &mut st.r.c;
        match id {
            // Squelch, live.
            KEY_UP | KEY_DOWN => {
                c.sql = if id == KEY_UP { (c.sql + 1).min(9) } else { c.sql.saturating_sub(1) };
                st.heard = (api.uptime_100us)();
            }
            // Skip this signal for good.
            KEY_SIDE1 => {
                match st.hit_at(st.listen_hz) {
                    Some(i) => st.r.drop_hit(i),
                    None => st.r.ignore(st.listen_hz),
                }
                stop_listen(api, st);
            }
            9 => {
                c.flags &= !AUTO;
                stop_listen(api, st);
            }
            KEY_MENU | KEY_EXIT => stop_listen(api, st),
            _ => {}
        }
        return AppResult::Continue;
    }
    if kind == KIND_LONG {
        return match id {
            KEY_ASTERISK | KEY_POUND if st.r.n_hits > 0 => go(api, st, SEG_HITS, if id == KEY_POUND { b'A' } else { b'S' }),
            KEY_EXIT => leave(api, st),
            _ => AppResult::Continue,
        };
    }
    if kind == KIND_REPEAT && arrows {
        move_selection(st, id == KEY_DOWN);
    }
    if kind != KIND_SINGLE {
        return AppResult::Continue;
    }
    st.status_dirty = true;
    let now = (api.uptime_100us)();
    match id {
        KEY_EXIT => return leave(api, st),
        KEY_UP | KEY_DOWN => move_selection(st, id == KEY_DOWN),
        KEY_MENU if st.r.n_hits > 0 => listen_at(api, st, st.r.hits[st.selected()].hz),
        KEY_AB => {
            st.r.c.band = (st.r.c.band + 1) % BANDS.len() as u8;
            st.restart(now);
        }
        KEY_SIDE1 => {
            st.r.drop_hit(st.selected());
            st.list_dirty = true;
        }
        // The red trigger line: * up, # down, 2 dB a press.
        KEY_ASTERISK | KEY_POUND => {
            st.r.c.margin = if id == KEY_ASTERISK { (st.r.c.margin + 2).min(MARGIN_MAX) } else { st.r.c.margin.saturating_sub(2).max(MARGIN_MIN) };
            st.dirty_lo = 0;
            st.dirty_hi = COLS - 1;
        }
        9 => st.r.c.flags ^= AUTO,
        5 => return go(api, st, SEG_SETUP, b'U'),
        7 => return go(api, st, SEG_HITS, b'V'),
        _ => {}
    }
    AppResult::Continue
}

fn move_selection(st: &mut State, down: bool) {
    let n = st.r.n_hits;
    if n == 0 {
        return;
    }
    let s = st.r.sel;
    st.r.sel = if down { (s + 1) % n } else { (s + n - 1) % n };
    st.list_dirty = true;
}

// --- drawing ---------------------------------------------------------------

/// Text over the old line, then clear only what's left: no blank flash.
fn line(api: &Api, y: i16, s: &[u8], fg: u16) {
    fill(api, 0, y, 1, 8, BLACK);
    let end = put(api, 1, y, s, fg, BLACK, F5);
    if end < W {
        fill(api, end, y, W - end, 8, BLACK);
    }
}

fn raw_to_y(raw: u8, base: u8) -> i16 {
    let v = (raw as u32).saturating_sub(base as u32).min(GRAPH_RAW_SPAN);
    let h = (GRAPH_BOTTOM - GRAPH_TOP) as u32;
    GRAPH_BOTTOM - (v * h / GRAPH_RAW_SPAN) as i16
}

fn color(st: &State, raw: u8) -> u16 {
    strength_color(raw as i32 - st.trigger() as i32)
}

fn draw_column(api: &Api, st: &State, x: usize) {
    let top = raw_to_y(st.cur[x], st.graph_base);
    let peak = raw_to_y(st.hold[x], st.graph_base);
    let xi = x as i16;
    let height = GRAPH_BOTTOM - GRAPH_TOP + 1;
    // Faint grid every 20 columns.
    fill(api, xi, GRAPH_TOP, 1, height, if x % 20 == 0 { GRID } else { BLACK });
    if peak < top {
        fill(api, xi, peak, 1, top - peak, HOLD);
    }
    if st.cur[x] > 0 {
        fill(api, xi, top, 1, GRAPH_BOTTOM - top + 1, color(st, st.cur[x]));
    }
    // Dotted trigger level: a signal over it is listed.
    let t = raw_to_y(st.trigger().min(255) as u8, st.graph_base);
    if x % 3 == 0 && t < top {
        fill(api, xi, t, 1, 1, RED);
    }
}

/// The screen column a frequency falls in.
fn col_of(st: &State, hz: u32) -> i16 {
    let pos = hz.saturating_sub(st.lo_hz) / st.step_hz();
    ((pos * COLS as u32 / st.total) as usize).min(COLS - 1) as i16
}

fn draw_header(api: &Api, st: &State) {
    let (lo, hi) = st.r.c.range();
    fill(api, 0, 0, W, 9, BAR_BG);
    let mut b = Buf::new();
    b.freq(api, lo);
    put(api, 1, 1, b.t(), SUB, BAR_BG, F5);
    let mut b = Buf::new();
    b.freq(api, hi);
    put(api, W - 1 - b.w(5), 1, b.t(), SUB, BAR_BG, F5);
    let name = BANDS[st.r.c.band as usize].0;
    put(api, 80 - name.len() as i16 * 5 / 2, 1, name, WHITE, BAR_BG, F5);
}

fn draw_list(api: &Api, st: &mut State) {
    let sel = st.selected();
    if sel < st.scroll {
        st.scroll = sel;
    } else if sel >= st.scroll + LIST_ROWS {
        st.scroll = sel + 1 - LIST_ROWS;
    }
    for slot in 0..LIST_ROWS {
        let y = LIST_Y + slot as i16 * ROW_H;
        let i = st.scroll + slot;
        if i >= st.r.n_hits as usize {
            fill(api, 0, y, W, ROW_H, BLACK);
            if slot == 0 {
                put(api, 1, y, b"No signals yet", GRAY, BLACK, F5);
            }
            continue;
        }
        let h = st.r.hits[i];
        let on = i == sel;
        let bg = if on { ACCENT } else { BLACK };
        fill(api, 0, y, W, ROW_H, bg);
        // Strength bar on the left, coloured like the graph.
        let len = (h.peak.saturating_sub(st.r.floor) / 3).clamp(1, 8) as i16;
        fill(api, 1, y + 2, len, 4, color(st, h.peak));
        let mut b = Buf::new();
        b.freq(api, h.hz);
        put(api, 11, y, b.t(), WHITE, bg, F5);
        let mut d = Buf::new();
        d.dbm(api, h.peak);
        d.s(b" x");
        d.u(api, h.count as u32);
        put(api, 61, y, d.t(), if on { WHITE } else { GRAY }, bg, F5);
        if h.tone >= 0 {
            let mut t = Buf::new();
            t.tone(api, h.tone);
            put(api, 118, y, t.t(), if on { WHITE } else { GREEN }, bg, F5);
        }
    }
}

/// Listening: a card over the list with the frequency in the tall digits,
/// its tone and mode; the live part is drawn by `draw_meter`.
fn draw_card(api: &Api, st: &State) {
    fill(api, 0, LIST_Y, W, HINT_Y - LIST_Y, BLACK);
    fill(api, 0, LIST_Y, 2, 46, GREEN);
    let mut b = Buf::new();
    b.freq(api, st.listen_hz);
    put(api, 6, LIST_Y + 1, b.t(), WHITE, BLACK, FQ);
    let am = (AM_LOW_HZ..=AM_HIGH_HZ).contains(&st.listen_hz);
    let m = if st.r.c.modsel > 0 { st.r.c.modsel } else { 1 + am as u8 };
    put(api, 98, LIST_Y + 1, MOD_TEXT[m as usize], CYAN, BLACK, F6);
    if let Some(i) = st.hit_at(st.listen_hz) {
        let h = st.r.hits[i];
        let mut t = Buf::new();
        if h.tone >= 0 {
            t.tone(api, h.tone);
        }
        put(api, 98, LIST_Y + 10, t.t(), GREEN, BLACK, F5);
        let mut c = Buf::new();
        c.s(b"Heard x");
        c.u(api, h.count as u32);
        put(api, 6, LIST_Y + 38, c.t(), SUB, BLACK, F5);
    }
    if st.r.c.on(AUTO) {
        let mut a = Buf::new();
        a.s(b"Auto: on after ");
        a.u(api, HANGS[st.r.c.hang as usize] as u32);
        a.s(b"S quiet");
        put(api, 6, STATUS_Y, a.t(), DIM, BLACK, F5);
    }
}

/// The live part of the listening card: S-meter, squelch and its state.
fn draw_meter(api: &Api, st: &State) {
    let raw = (api.read_rssi)().min(255) as u8;
    let y = LIST_Y + 19;
    // 20 segments, -127 dBm (S1) up, 3 dB each.
    let lit = ((raw as i32 - RSSI_DBM_BASE + 127) / 3).clamp(0, 20);
    for k in 0..20 {
        let c = if k >= lit { DIM } else if k < 12 { GREEN } else if k < 17 { YELLOW } else { RED };
        fill(api, 6 + k as i16 * 5, y, 4, 6, c);
    }
    let mut s = Buf::new();
    s.s_units(api, raw);
    s.s(b"  ");
    put(api, 110, y - 1, s.t(), WHITE, BLACK, F5);
    let mut q = Buf::new();
    q.s(b"SQL ");
    q.u(api, st.r.c.sql as u32);
    if st.r.c.sql == 0 {
        q.s(b" OFF");
    }
    q.s(b"   ");
    put(api, 6, y + 10, q.t(), AMBER, BLACK, F5);
    let (t, c): (&[u8], u16) = if st.open { (b" Open ", GREEN) } else { (b"Closed", DIM) };
    fill(api, 56, y + 9, 32, 9, c);
    put(api, 57, y + 10, t, BLACK, c, F5);
    let mut d = Buf::new();
    d.dbm(api, raw);
    d.s(b"  ");
    put(api, 98, y + 10, d.t(), SUB, BLACK, F5);
}

fn draw_status(api: &Api, st: &State) {
    let c = &st.r.c;
    let mut a = Buf::new();
    a.s(STEP_TEXT[c.step as usize]);
    a.ch(b' ');
    a.s(MOD_TEXT[c.modsel as usize]);
    if c.on(AUTO) {
        a.s(b" auto");
    }
    a.s(b" T+");
    a.u(api, c.margin as u32);
    a.s(b" D");
    a.u(api, c.dwell as u32 / 10);
    a.s(b" P");
    a.u(api, st.pass as u32);
    if st.pass_tenths > 0 {
        a.ch(b' ');
        a.u(api, st.pass_tenths / 10);
        a.ch(b'.');
        a.u(api, st.pass_tenths % 10);
        a.ch(b'S');
    }
    line(api, STATUS_Y, a.t(), GRAY);
}

/// The key bar: listening, or two sweep pages swapping every 4 s.
fn draw_bar(api: &Api, st: &mut State) {
    let page = if st.view == View::Listen { 2 } else { ((api.uptime_100us)() / 40_000 % 2) as u8 };
    if page == st.bar {
        return;
    }
    st.bar = page;
    let items: &[(&[u8], &[u8])] = match page {
        0 => &[(b"MENU", b"listen"), (b"5", b"setup"), (b"7", b"list"), (b"9", b"auto")],
        1 => &[(b"*#", b"line"), (b"A/B", b"band"), (b"L*", b"save"), (b"S1", b"skip")],
        _ => &[(b"^v", b"squelch"), (b"MENU", b"sweep"), (b"S1", b"skip")],
    };
    hints(api, HINT_Y, b"", items);
}

fn draw(api: &Api) -> AppResult {
    let st = state();
    if st.full {
        fill(api, 0, 0, W, 128, BLACK);
        st.bar = 255;
        draw_header(api, st);
        st.dirty_lo = 0;
        st.dirty_hi = COLS - 1;
        st.list_dirty = true;
        st.status_dirty = true;
        st.full = false;
    }
    if st.dirty_lo <= st.dirty_hi {
        for x in st.dirty_lo..=st.dirty_hi {
            draw_column(api, st, x);
        }
        st.dirty_lo = COLS;
        st.dirty_hi = 0;
        fill(api, 0, CURSOR_Y, W, 2, BLACK);
        fill(api, 0, CURSOR_Y, W, 1, GRID);
        fill(api, (st.cursor_col.min(COLS - 2)) as i16, CURSOR_Y, 2, 1, WHITE);
        let hz = if st.view == View::Listen {
            st.listen_hz
        } else if st.r.n_hits > 0 {
            st.r.hits[st.selected()].hz
        } else {
            0
        };
        if hz != 0 {
            fill(api, col_of(st, hz) - 1, CURSOR_Y, 3, 2, YELLOW);
        }
    }
    let listen = st.view == View::Listen;
    if st.list_dirty {
        st.list_dirty = false;
        if listen {
            draw_card(api, st);
        } else {
            draw_list(api, st);
        }
    }
    if st.status_dirty {
        st.status_dirty = false;
        if listen {
            draw_meter(api, st);
        } else {
            draw_status(api, st);
        }
    }
    draw_bar(api, st);
    AppResult::Continue
}
