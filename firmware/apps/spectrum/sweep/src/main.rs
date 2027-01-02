#![no_std]
#![no_main]

//! SPECTRUM, part 1: the live sweep. Big peak frequency on top with its dBm
//! and S-units, blue bars per step with a dBm scale, a green squelch line,
//! a waterfall under the bars, start / stop and a key bar at the bottom.
//!
//! Every step of the range is measured (up to MAX_STEPS) and
//! folded into the screen's 128 columns, each showing its strongest step;
//! wide sweeps are interlaced so the whole width fills in on every pass.
//!
//! Keys:
//! - MENU setup (part 2: range, step, mode, presets ...), 7 peak list (part
//!   3), hold 7 puts the squelch line 6 dB over the noise floor
//! - UP / DOWN squelch line (or slide the cursor while it shows, held too)
//! - 4 / 6 show and move the cursor (past an edge the range slides a
//!   quarter), 5 tunes the VFO to the cursor (or the peak) and leaves,
//!   2 / 8 zoom in / out around it
//! - 1 peak hold, 3 auto scale, 9 averaging, 0 grid, # waterfall
//! - * listening: a signal over the squelch line stops the sweep and plays;
//!   hold 5 listens to the cursor (or the strongest) until a key
//! - Side 1 hides the strongest step (a birdie) until the range changes
//! - EXIT hides the cursor, then leaves (hold EXIT leaves at once)

#[path = "../../common.rs"]
mod common;

use bf5rh_abi::{Api, AppEvent, AppResult};
use common::*;

const BAR: u16 = 0x3D1F; // light blue bars
const GRID: u16 = 0x3186; // dark grey

const GRAPH_TOP: i16 = 44;
/// Bars down to here alone, or to `GRAPH_BOTTOM_WF` with the waterfall below.
const GRAPH_BOTTOM_FULL: i16 = 114;
const GRAPH_BOTTOM_WF: i16 = 76;
const WF_TOP: i16 = 79;
const WF_ROWS: usize = 15;
/// Pixel rows the waterfall spans.
const WF_PX: usize = 36;
/// Waterfall colours, weak to strong: black and dark blues for the noise,
/// then yellow -> orange -> red as a signal gets stronger.
const WF_PALETTE: [u16; 16] = [
    0x0000, 0x0008, 0x0010, 0x0019, 0xFFE0, 0xFF20, 0xFE80, 0xFDC0, 0xFD00, 0xFC40, 0xFBA0, 0xFAE0, 0xFA20,
    0xF960, 0xF8C0, 0xF800,
];
/// Waterfall scale over the sweep's noise floor.
const WF_FLOOR_DB: i32 = 3;
const WF_SPAN_DB: i32 = 30;

/// Graph scale when auto scale is off: fixed, so the squelch line means
/// the same dBm everywhere.
const DBM_TOP: i16 = -40;
const DBM_BOTTOM: i16 = -130;

const MAX_BINS: u32 = 128;
const SQL_STEP: i16 = 2;

const DWELL_100US: u32 = 30;
const TICK_BUDGET_100US: u32 = 500;
const LISTEN_HANG_100US: u32 = 3000;
const LISTEN_SHOW_100US: u32 = 5000;
const LISTEN_REFRESH_100US: u32 = 90_000;
/// A column hidden as a birdie (no reading is this high).
const HIDDEN: u8 = u8::MAX;
const AGC_SWEEP: i8 = 0;
const FM_MIN_100US: u32 = 400;
const FM_SETTLE_100US: u32 = 1500;

struct State {
    c: Cfg,
    /// The kept record: hidden frequencies (and settings, on leaving).
    sv: Saved,
    fm_on: bool,
    fm_wait: bool,
    fm_t: u32,

    pos: u16,
    /// Per column: the reading (raw, dBm + 170; 0 none) and its peak hold.
    bins: [u8; MAX_BINS as usize],
    hold: [u8; MAX_BINS as usize],
    cur: u8,
    cur_on: bool,
    /// The graph's dBm at the bottom and top.
    lo: i16,
    hi: i16,
    sweep_max: u16,
    sweep_max_bin: u16,
    peak_bin: u16,
    peak_rssi: u16,

    listening: bool,
    /// Listening by hand (hold 5): no hang-up, no refresh sweep.
    manual: bool,
    listen_bin: u16,
    listen_rssi: u16,
    listen_above: u32,
    listen_start: u32,
    /// When the level shown was last changed.
    listen_shown: u32,
    listen_skip: bool,

    wf_head: u8,
    wf_fill: u8,

    /// Where the big frequency was painted last.
    freq_x: i16,
    dirty: bool,
    /// Only the heard signal's level changed.
    level: bool,
    full: bool,
}

static mut STATE: State = State {
    sv: SAVED0,
    c: Cfg { start_hz: 0, stop_hz: 0, sql_dbm: -100, step: 8, modulation: 0, bw_wide: 1, flags: WF | LISTEN | GRIDF, _pad: [0; 2] },
    fm_on: false,
    fm_wait: false,
    fm_t: 0,
    pos: 0,
    bins: [0; MAX_BINS as usize],
    hold: [0; MAX_BINS as usize],
    cur: 0,
    cur_on: false,
    lo: DBM_BOTTOM,
    hi: DBM_TOP,
    sweep_max: 0,
    sweep_max_bin: 0,
    peak_bin: 0,
    peak_rssi: 0,
    listening: false,
    manual: false,
    listen_bin: 0,
    listen_rssi: 0,
    listen_above: 0,
    listen_start: 0,
    listen_shown: 0,
    listen_skip: false,
    wf_head: 0,
    wf_fill: 0,
    freq_x: 0,
    dirty: true,
    level: false,
    full: true,
};

fn state() -> &'static mut State {
    unsafe { &mut *core::ptr::addr_of_mut!(STATE) }
}

fn dbm(raw: u16) -> i32 {
    raw as i32 - RSSI_DBM_BASE
}

fn raw_of(dbm: i16) -> u16 {
    (dbm as i32 + RSSI_DBM_BASE).max(0) as u16
}

fn gb() -> i16 {
    if state().c.on(WF) { GRAPH_BOTTOM_WF } else { GRAPH_BOTTOM_FULL }
}

fn y_of_dbm(d: i32) -> i16 {
    let st = state();
    let (lo, hi) = (st.lo as i32, st.hi as i32);
    let d = d.clamp(lo, hi);
    let bottom = gb();
    let h = (bottom - GRAPH_TOP) as i32;
    (bottom as i32 - (d - lo) * h / (hi - lo)) as i16
}

/// Waterfall: one row per sweep, 4 bits per step, a ring of `WF_ROWS`.
static mut WFB: [u8; WF_ROWS * MAX_BINS as usize / 2] = [0; WF_ROWS * MAX_BINS as usize / 2];

fn wf() -> &'static mut [u8; WF_ROWS * MAX_BINS as usize / 2] {
    unsafe { &mut *core::ptr::addr_of_mut!(WFB) }
}

fn wf_push(st: &mut State) {
    st.wf_head = (st.wf_head + 1) % WF_ROWS as u8;
    if (st.wf_fill as usize) < WF_ROWS {
        st.wf_fill += 1;
    }
    let base = st.wf_head as usize * MAX_BINS as usize / 2;
    let w = wf();
    let zero = st.floor_mean().0 + WF_FLOOR_DB;
    for i in 0..st.count() as usize {
        let v = st.bins[i];
        let c = if v == 0 || v == HIDDEN {
            0
        } else {
            // Rounded up: anything over the floor's margin gets a colour.
            (((dbm(v as u16) - zero) * 15 + WF_SPAN_DB - 1) / WF_SPAN_DB).clamp(0, 15) as u8
        };
        let b = &mut w[base + i / 2];
        *b = if i & 1 == 0 { (*b & 0xF0) | c } else { (*b & 0x0F) | (c << 4) };
    }
}

impl State {
    fn steps(&self) -> u32 {
        self.c.steps()
    }

    /// Columns on screen: one per step, at most 128.
    fn count(&self) -> u16 {
        self.steps().min(MAX_BINS) as u16
    }

    /// The column showing step `idx`.
    fn slot(&self, idx: u16) -> usize {
        (idx as u32 * self.count() as u32 / self.steps()) as usize % MAX_BINS as usize
    }

    fn freq_at(&self, idx: u16) -> u32 {
        self.c.start_hz + idx as u32 * self.c.step_hz()
    }

    /// The step in the middle of column `col`.
    fn col_step(&self, col: u32) -> u16 {
        ((2 * col + 1) * self.steps() / (2 * self.count() as u32)) as u16
    }

    fn cur_step(&self) -> u16 {
        self.col_step(self.cur as u32)
    }

    /// The step under the cursor, or the strongest.
    #[inline(never)]
    fn at(&self) -> u16 {
        if self.cur_on { self.cur_step() } else { self.peak_bin }
    }

    /// The valid readings' lowest and mean (dBm), for auto scale and the
    /// auto squelch.
    fn floor_mean(&self) -> (i32, i32) {
        let (mut lo, mut sum, mut n) = (0i32, 0i32, 0i32);
        for &v in self.bins.iter() {
            if v != 0 && v != HIDDEN {
                let d = dbm(v as u16);
                lo = if n == 0 { d } else { lo.min(d) };
                sum += d;
                n += 1;
            }
        }
        (lo, if n == 0 { -106 } else { sum / n })
    }

    fn fit(&mut self) {
        self.c.fit();
        self.restart();
    }

    fn restart(&mut self) {
        // Volatile: a plain loop becomes a memclr call (code size).
        for i in 0..MAX_BINS as usize {
            unsafe {
                core::ptr::write_volatile(&mut self.bins[i], 0);
                core::ptr::write_volatile(&mut self.hold[i], 0);
            }
        }
        self.cur = (self.count() / 2) as u8;
        self.pos = 0;
        self.wf_fill = 0;
        self.sweep_max = 0;
        self.peak_rssi = 0;
        self.full = true;
        // Frequencies hidden as noise stay hidden.
        for &hz in self.sv.hidden() {
            if hz >= self.c.start_hz && hz <= self.c.stop_hz {
                let s = self.slot(((hz - self.c.start_hz) / self.c.step_hz()) as u16);
                self.bins[s] = HIDDEN;
            }
        }
    }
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
        // Switched off in here: kept as on EXIT.
        AppEvent::Leave => {
            let _ = exit(api, state());
            AppResult::Continue
        }
    }
}

fn enter(api: &Api) -> AppResult {
    let st = state();
    // Settings and hidden frequencies come from setup (which also starts
    // the app) or the peak list.
    match hand_in_hid(api, &mut st.sv) {
        Some(c) => st.c = c,
        None => return AppResult::Chain(SEG_SETUP),
    }
    st.listening = false;
    st.cur_on = false;
    st.lo = DBM_BOTTOM;
    st.hi = DBM_TOP;
    st.fit();
    st.full = true;
    apply_mod(api, st);
    (api.set_holds_rx)(false);
    (api.set_af_out)(false);
    (api.set_agc_fix)(AGC_SWEEP);
    (api.set_backlight_hold)(true);
    AppResult::Continue
}

fn leave(api: &Api) -> AppResult {
    let st = state();
    if st.fm_on {
        st.fm_on = false;
        (api.set_speaker)(false);
        (api.fm_power_off)();
    }
    (api.set_af_out)(false);
    (api.set_agc_fix)(-1);
    (api.set_backlight_hold)(false);
    (api.set_modulation)(0);
    AppResult::Continue
}

/// The main receiver hears little of the FM broadcast band, so a range
/// inside 87.5-108 MHz is swept with the broadcast chip instead.
fn bcast(st: &State) -> bool {
    st.c.start_hz >= 87_500_000 && st.c.stop_hz <= 108_000_000
}

fn apply_mod(api: &Api, st: &mut State) {
    if st.fm_on {
        st.fm_on = false;
        (api.set_speaker)(false);
        (api.fm_power_off)();
    }
    (api.set_modulation)(st.c.modulation);
    (api.set_bandwidth)(st.c.bw_wide != 0);
    (api.enter_rx)();
}

fn tick(api: &Api) -> AppResult {
    let st = state();
    if st.listening {
        poll_listen(api, st);
        return AppResult::Continue;
    }
    if bcast(st) != st.fm_on {
        if st.fm_on {
            apply_mod(api, st);
        } else {
            st.fm_on = true;
            (api.set_af_out)(false);
        }
        st.fm_wait = false;
        st.full = true;
    }
    let t0 = (api.uptime_100us)();
    loop {
        if step_scan(api, st) {
            sweep_done(api, st);
            break;
        }
        if (api.uptime_100us)().wrapping_sub(t0) >= TICK_BUDGET_100US {
            break;
        }
    }
    AppResult::Continue
}

/// One step of the sweep; true when it wrapped to the start.
fn step_scan(api: &Api, st: &mut State) -> bool {
    // Interlaced order: pass p measures steps p, p+stride, p+2*stride...,
    // one per column, so every pass refreshes the whole width.
    let steps = st.steps();
    let stride = steps.div_ceil(MAX_BINS);
    let per_pass = steps.div_ceil(stride);
    let m = st.pos as u32;
    let i = (m % per_pass) * stride + m / per_pass;
    let pos = i as u16;
    let slot = st.slot(pos);
    if i < steps && st.bins[slot] != HIDDEN {
        let rssi = if st.fm_on {
            // Broadcast chip: start the tune, then poll until it settles.
            let now = (api.uptime_100us)();
            if !st.fm_wait {
                (api.fm_tune_khz)(st.freq_at(pos) / 1000);
                st.fm_wait = true;
                st.fm_t = now;
                return false;
            }
            let status = (api.fm_status)();
            let t = now.wrapping_sub(st.fm_t);
            if t < FM_MIN_100US || (status & 1 == 0 && t < FM_SETTLE_100US) {
                return false;
            }
            st.fm_wait = false;
            fm_raw(status)
        } else {
            (api.retune_rx)(st.freq_at(pos), st.c.bw_wide != 0);
            let t0 = (api.uptime_100us)();
            while (api.uptime_100us)().wrapping_sub(t0) < DWELL_100US {}
            (api.read_rssi)()
        };
        let rssi = rssi.min(HIDDEN as u16 - 1);
        let prev = st.bins[slot] as u16;
        // One step per column: the reading. Several: fast rise, slow fall.
        // Averaging: every reading only moves the column a quarter way.
        let v = if (st.c.on(AVG) && prev != 0) || (stride != 1 && rssi < prev) {
            (3 * prev + rssi) / 4
        } else {
            rssi
        } as u8;
        st.bins[slot] = v;
        if st.c.on(HOLD) && v > st.hold[slot] {
            st.hold[slot] = v;
        }
        if m == 0 || rssi > st.sweep_max {
            st.sweep_max = rssi;
            st.sweep_max_bin = pos;
        }
    }
    st.pos += 1;
    if st.pos as u32 >= per_pass * stride {
        st.pos = 0;
        return true;
    }
    false
}

/// Broadcast chip RSSI (about dBuV) on the main receiver's raw scale.
fn fm_raw(status: u32) -> u16 {
    ((status >> 8) & 0x7F) as u16 + (RSSI_DBM_BASE - 107) as u16
}

fn listen_on_peak(api: &Api, st: &State) {
    let hz = st.freq_at(st.listen_bin);
    if st.fm_on {
        (api.fm_tune_khz)(hz / 1000);
        (api.set_speaker)(true);
    } else {
        (api.retune_rx)(hz, st.c.bw_wide != 0);
        (api.set_af_out)(true);
    }
}

fn sweep_done(api: &Api, st: &mut State) {
    wf_push(st);
    // Peak hold falls 1 dB a sweep; auto scale follows floor and peaks.
    let mut top = -200;
    // (Columns past the last one stay 0.)
    for (h, &b) in st.hold.iter_mut().zip(&st.bins) {
        if *h > b {
            *h -= 1;
        }
        if b != HIDDEN {
            top = top.max(dbm((*h).max(b) as u16));
        }
    }
    if st.c.on(AUTO) && top > -200 {
        let lo = st.floor_mean().0 - 6;
        st.lo = lo as i16;
        st.hi = top.max(lo + 40) as i16 + 4;
    }
    st.peak_bin = st.sweep_max_bin;
    st.peak_rssi = st.sweep_max;
    st.dirty = true;
    let over = st.sweep_max >= raw_of(st.c.sql_dbm);
    if st.c.on(LISTEN) && over && !st.listen_skip {
        let now = (api.uptime_100us)();
        st.listening = true;
        st.listen_bin = st.sweep_max_bin;
        st.listen_rssi = st.sweep_max;
        st.listen_above = now;
        st.listen_start = now;
        listen_on_peak(api, st);
    }
    st.listen_skip = false;
    st.sweep_max = 0;
}

fn stop_listening(api: &Api, st: &mut State) {
    st.listening = false;
    st.manual = false;
    st.dirty = true;
    if st.fm_on {
        (api.set_speaker)(false);
    } else {
        (api.set_af_out)(false);
    }
}

fn poll_listen(api: &Api, st: &mut State) {
    let now = (api.uptime_100us)();
    let rssi = if st.fm_on { fm_raw((api.fm_status)()) } else { (api.read_rssi)() };
    // Every repaint is heard in the audio: at most two a second, and none
    // for a wobble of up to 4 dB.
    if rssi.abs_diff(st.listen_rssi) > 4 && now.wrapping_sub(st.listen_shown) >= LISTEN_SHOW_100US {
        st.listen_shown = now;
        st.listen_rssi = rssi;
    }
    let s = st.slot(st.listen_bin);
    let v = st.listen_rssi.min(HIDDEN as u16 - 1) as u8;
    if st.bins[s] != v {
        st.bins[s] = v;
        st.level = true;
    }
    if st.manual {
        return;
    }
    // Every 9 s the sweep runs once more, so other signals show up too.
    if now.wrapping_sub(st.listen_start) >= LISTEN_REFRESH_100US {
        st.listen_skip = true;
        stop_listening(api, st);
        return;
    }
    if rssi + 3 >= raw_of(st.c.sql_dbm) {
        st.listen_above = now;
    } else if now.wrapping_sub(st.listen_above) >= LISTEN_HANG_100US {
        stop_listening(api, st);
    }
}

/// The strongest signals, strongest first: one per column, its neighbours
/// skipped (one signal spreads over a few), at least 6 dB over the floor.
fn find_peaks(st: &mut State, out: &mut [Peak; MAX_PEAKS]) -> usize {
    let n = st.count() as usize;
    let floor = raw_of(st.floor_mean().0 as i16) + 6;
    let mut k = 0;
    while k < MAX_PEAKS {
        let mut best = 0usize;
        let mut bv = 0u8;
        for i in 0..n {
            let v = st.bins[i];
            if v != HIDDEN && v > bv {
                bv = v;
                best = i;
            }
        }
        if (bv as u16) < floor {
            break;
        }
        out[k] = (st.freq_at(st.col_step(best as u32)), bv);
        k += 1;
        // Leaving anyway: the readings are spent marking it and its
        // neighbours done.
        for j in best.saturating_sub(1)..(best + 2).min(n) {
            st.bins[j] = 0;
        }
    }
    k
}

/// To another part: tidy up as for leaving, the settings (and peaks) go in
/// the handoff buffer.
fn chain(api: &Api, st: &mut State, seg: u8) -> AppResult {
    let mut p = [(0, 0); MAX_PEAKS];
    let n = if seg == SEG_PEAKS { find_peaks(st, &mut p) } else { 0 };
    leave(api);
    hand_out(api, &st.c, &p[..n]);
    AppResult::Chain(seg)
}

fn key(api: &Api, id: u8, kind: u8) -> AppResult {
    let st = state();
    if id == KEY_EXIT && kind == KIND_LONG {
        return exit(api, st);
    }
    // Hold 5: listen to the cursor (or the strongest) until a key.
    if id == 5 && kind == KIND_LONG {
        st.listen_bin = st.at();
        st.listening = true;
        st.manual = true;
        listen_on_peak(api, st);
        st.dirty = true;
        return AppResult::Continue;
    }
    if id == 7 && kind == KIND_LONG {
        let s = (st.floor_mean().1 + 6) as i16 & !1;
        st.c.sql_dbm = s.clamp(SQL_MIN, SQL_MAX);
        st.dirty = true;
        return AppResult::Continue;
    }
    let held_ok = matches!(id, KEY_UP | KEY_DOWN | 4 | 6);
    if kind != KIND_SINGLE && !(kind == KIND_REPEAT && held_ok) {
        return AppResult::Continue;
    }
    if st.listening && id != KEY_ASTERISK {
        st.listen_skip = true;
        stop_listening(api, st);
    }
    let n = st.count() as u8;
    match id {
        KEY_EXIT if st.cur_on => st.cur_on = false,
        KEY_EXIT => return exit(api, st),
        KEY_MENU => return chain(api, st, SEG_SETUP),
        7 => return chain(api, st, SEG_PEAKS),
        // While the cursor shows, the arrows slide it; else the squelch.
        KEY_UP | KEY_DOWN if st.cur_on => {
            st.cur = if id == KEY_UP { (st.cur + 1) % n } else { (st.cur + n - 1) % n };
        }
        KEY_UP | KEY_DOWN => {
            let d = if id == KEY_UP { SQL_STEP } else { -SQL_STEP };
            st.c.sql_dbm = (st.c.sql_dbm + d).clamp(SQL_MIN, SQL_MAX);
        }
        KEY_POUND => {
            st.c.toggle(WF);
            st.full = true;
        }
        KEY_ASTERISK => {
            st.full = true;
            st.c.toggle(LISTEN);
            if !st.c.on(LISTEN) && st.listening {
                stop_listening(api, st);
            }
        }
        // Side 1 (F1): the cursor's frequency (or the strongest) is noise:
        // hidden from now on, kept with the settings.
        KEY_SIDE1 => {
            let at = st.at();
            st.sv.add(st.freq_at(at));
            st.sv.store(api, &st.c);
            st.bins[st.slot(at)] = HIDDEN;
        }
        4 | 6 => {
            let up = id == 6;
            if st.cur_on && (if up { st.cur + 1 == n } else { st.cur == 0 }) {
                // Pushed past an edge: the range slides a quarter that way.
                let step = st.c.step_hz();
                let q = (st.c.stop_hz - st.c.start_hz) / 4 / step * step;
                if up || st.c.start_hz > q {
                    let d = if up { q } else { q.wrapping_neg() };
                    st.c.start_hz = st.c.start_hz.wrapping_add(d);
                    st.c.stop_hz = st.c.stop_hz.wrapping_add(d);
                    st.fit();
                    st.cur = if up { n - 1 - n / 4 } else { n / 4 };
                }
            } else if st.cur_on {
                st.cur = if up { st.cur + 1 } else { st.cur - 1 };
            }
            st.cur_on = true;
        }
        5 => {
            let at = st.at();
            (api.save_master_vfo)(st.freq_at(at), 0);
            return exit(api, st);
        }
        2 | 8 => zoom(st, id == 2),
        1 => {
            st.c.toggle(HOLD);
            st.restart();
        }
        3 => {
            st.c.toggle(AUTO);
            st.lo = DBM_BOTTOM;
            st.hi = DBM_TOP;
        }
        9 => st.c.toggle(AVG),
        0 => st.c.toggle(GRIDF),
        _ => return AppResult::Continue,
    }
    st.dirty = true;
    AppResult::Continue
}

/// Leaving: the settings are kept for next time.
fn exit(api: &Api, st: &mut State) -> AppResult {
    st.sv.store(api, &st.c);
    leave(api);
    AppResult::Exit
}

/// Halves (in) or doubles (out) the span around the cursor, or the peak.
/// Zooming in past 16 steps takes a finer step.
fn zoom(st: &mut State, zoom_in: bool) {
    let at = st.at();
    let centre = st.freq_at(at);
    let mut span = st.c.stop_hz - st.c.start_hz;
    if zoom_in {
        span /= 2;
        while st.c.step > 0 && span < 16 * st.c.step_hz() {
            st.c.step -= 1;
        }
        span = span.max(16 * st.c.step_hz());
    } else {
        // Out to at most 640 MHz: wider runs past what the radio hears.
        span = (span * 2).min(640_000_000);
    }
    let step = st.c.step_hz();
    st.c.start_hz = centre.saturating_sub(span / 2) / step * step;
    st.c.stop_hz = st.c.start_hz + span;
    st.fit();
}

// --- drawing ---------------------------------------------------------------

fn draw(api: &Api) -> AppResult {
    let st = state();
    // While listening, a new level repaints only itself and the bar.
    let one = !st.dirty && !st.full;
    if one && !st.level {
        return AppResult::Continue;
    }
    // Only a new range or view starts from a black screen; the rest is
    // painted over the old picture, which would flicker if wiped first.
    if st.full {
        fill(api, 0, 0, W, 128, BLACK);
        title(api, b"Spectrum");
        hints(api, &[(b"MENU", b"setup"), (b"7", b"peaks"), (b"5", b"tune"), (b"*", b"RX")]);
        st.full = false;
    }
    draw_top(api, st, one);
    draw_graph(api, st, one);
    if !one && st.c.on(WF) {
        draw_waterfall(api, st);
    }
    st.dirty = false;
    st.level = false;
    AppResult::Continue
}

/// Title strip; then the frequency big, its level, start and stop. With
/// `one`, only the level.
fn draw_top(api: &Api, st: &mut State, one: bool) {
    let mut t = Buf::new();
    // Peak (or the signal being heard, or the cursor): "437.000" big.
    let (bin, rssi) = if st.listening {
        (st.listen_bin, st.listen_rssi)
    } else if st.cur_on {
        (st.cur_step(), st.bins[st.cur as usize % MAX_BINS as usize] as u16 % HIDDEN as u16)
    } else {
        (st.peak_bin, st.peak_rssi)
    };
    let color = if st.listening { GREEN } else if st.cur_on { AMBER } else { CYAN };
    if !one {
        // What's on: Hold, Auto scale, aVerage.
        for (f, c) in [(HOLD, b'H'), (AUTO, b'A'), (AVG, b'V')] {
            t.ch(if st.c.on(f) { c } else { b' ' });
        }
        out(api, &mut t, 52, 1, AMBER, F5);
        if st.fm_on {
            t.s(b"Bcast");
        } else {
            t.s(MODS[st.c.modulation as usize]);
            t.s(if st.c.bw_wide != 0 { b" W" } else { b" N" });
        }
        if st.c.on(LISTEN) {
            t.s(if st.listening { b" RX" } else { b" MO" });
        }
        out(api, &mut t, -2, 1, if st.listening { GREEN } else { SUB }, F5);

        // Left: the step size (setup shows how many steps).
        t.step(api, st.c.step_hz());
        out(api, &mut t, 2, 17, GRAY, F5);

        t.freq(api, st.freq_at(bin));
        let head = t.n - 2;
        let x = (W - head as i16 * 9 - 10) / 2 + 8;
        // Wiped only when it gets wider or narrower (at 100 MHz).
        if x != st.freq_x {
            st.freq_x = x;
            fill(api, 40, 12, 90, 16, BLACK);
        }
        put(api, x + head as i16 * 9, 20, &t.b[head..t.n], color, BLACK, F5);
        t.n = head;
        out(api, &mut t, x, 12, color, FQ);

        // Under it: start, the level (dBm and S-units), stop.
        for (hz, x) in [(st.c.start_hz, 2), (st.freq_at((st.steps() - 1) as u16), -2)] {
            t.freq(api, hz);
            t.n -= 2;
            out(api, &mut t, x, 33, WHITE, F5);
        }
    }
    // Spaces around it cover the ends of a longer one.
    t.s(b"  ");
    if rssi != 0 {
        t.dbm(api, dbm(rssi));
        t.ch(b' ');
        t.s_units(api, dbm(rssi));
    } else {
        while t.n < 14 {
            t.ch(b' ');
        }
    }
    t.s(b"  ");
    let x = (W - t.w(5)) / 2;
    out(api, &mut t, x, 33, color, F5);
}

/// Draws the text and empties the buffer. A negative x right-aligns it
/// that far from the right edge (5-wide font).
#[inline(never)]
fn out(api: &Api, t: &mut Buf, x: i16, y: i16, fg: u16, font: u8) {
    let x = if x < 0 { W + x - t.w(5) } else { x };
    put(api, x, y, t.t(), fg, BLACK, font);
    t.n = 0;
}

/// Bars per step from the bottom, the green squelch line across; or `one`
/// column, the signal being heard.
fn draw_graph(api: &Api, st: &State, one: bool) {
    // On the stack: the app's own RAM is nearly all in use.
    let mut row = [0u16; W as usize];
    let n = st.count() as usize;
    let sql_y = y_of_dbm(st.c.sql_dbm as i32);
    let sql_raw = raw_of(st.c.sql_dbm) as u8;
    let gaps = n <= 80;
    let listen_col = st.slot(st.listen_bin);
    let cur_col = if st.cur_on { st.cur as usize } else { usize::MAX };
    // The part of each row sent (rounded out: a pixel beside it may be
    // repainted as it was).
    let (x0, wide) = if one {
        ((listen_col * W as usize / n) as i16, (W as usize / n + 2) as i16)
    } else {
        (0, W)
    };
    let bottom = gb();
    let grid_on = st.c.on(GRIDF);
    // Grid: a dotted line every 10 dB.
    // The squelch level by its line, on the right: the graph is left out
    // under it.
    let mut q = Buf::new();
    q.dbm(api, st.c.sql_dbm as i32);
    let qx = W - q.w(5);
    let qy = if sql_y - 9 < GRAPH_TOP { sql_y + 2 } else { sql_y - 9 };
    let d0 = (st.lo as i32 + 9).div_euclid(10) * 10;
    for y in GRAPH_TOP..=bottom {
        let mut on_grid = false;
        let mut d = d0;
        while grid_on && d < st.hi as i32 {
            on_grid |= y == y_of_dbm(d);
            d += 10;
        }
        for x in 0..W as usize {
            let b = x * n / W as usize % MAX_BINS as usize;
            let v = st.bins[b];
            let top = if v == HIDDEN || v == 0 { bottom + 1 } else { y_of_dbm(dbm(v as u16)) };
            let h = st.hold[b];
            let edge = gaps && (x + 1) * n % (W as usize) < n;
            row[x] = if y >= top && !edge {
                if st.listening && b == listen_col {
                    GREEN
                } else if b == cur_col {
                    AMBER
                } else if v >= sql_raw {
                    WHITE
                } else {
                    BAR
                }
            } else if h > v && h != HIDDEN && !edge && y == y_of_dbm(dbm(h as u16)) {
                AMBER
            } else if y == sql_y {
                GREEN
            } else if b == cur_col && y % 2 == 0 {
                AMBER
            } else if y == bottom && x % 3 == 0 || y > bottom - 3 && grid_on && x % 40 == 0 {
                ACCENT
            } else if on_grid && x % 4 == 0 {
                GRID
            } else {
                BLACK
            };
        }
        let end = if (qy..qy + 8).contains(&y) { qx } else { W };
        let w = (end - x0).min(wide);
        if w > 0 {
            (api.blit)(x0, y, w as u16, 1, row.as_ptr().wrapping_add(x0 as usize));
        }
    }
    if !one {
        put(api, qx, qy, q.t(), GREEN, BLACK, F5);
    }
}

/// Newest sweep on top, older ones scrolling down.
fn draw_waterfall(api: &Api, st: &State) {
    let mut row = [0u16; W as usize];
    let n = st.count() as usize;
    let w = wf();
    for y in 0..WF_PX {
        // Which sweep's row this pixel row shows.
        let r = ((y + 1) * WF_ROWS - 1) / WF_PX;
        let base = ((st.wf_head as usize + WF_ROWS - r) % WF_ROWS) * MAX_BINS as usize / 2;
        for x in 0..W as usize {
            let i = x * n / W as usize % MAX_BINS as usize;
            // Rows not swept yet are black, the palette's first.
            let b = if r < st.wf_fill as usize { w[base + i / 2] } else { 0 };
            row[x] = WF_PALETTE[(if i & 1 == 0 { b & 15 } else { b >> 4 }) as usize];
        }
        (api.blit)(0, WF_TOP + y as i16, W as u16, 1, row.as_ptr());
    }
}
