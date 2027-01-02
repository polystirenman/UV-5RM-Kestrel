//! FM broadcast radio (RDA5807 tuner, 87.5-108 MHz).
//!
//! Keys: UP/DOWN 0.1 MHz (or next memory in CH mode), hold UP/DOWN seek
//! (weak or false stations are skipped), digits type a frequency (4 digits,
//! 1015 = 101.5) or a memory number in CH mode, VM VFO/CH, * station list
//! (MENU plays, # deletes), MENU save to a memory, hold MENU auto store
//! (seeks the whole band and replaces the memories with what it finds).
//!
//! # sleep timer: off, 15, 30, 60, 90 minutes (Z and the minutes left in
//! the top bar); when it runs out the radio stops and the app closes.
//!
//! The 30th stored memory is kept hidden for the last station played, so
//! the app opens where it was left (also after power off).

#![no_std]
#![no_main]

use bf5rh_abi::{Api, AppEvent, AppResult};

const KIND_SINGLE: u8 = 2;
const KIND_LONG: u8 = 3;
const KIND_REPEAT: u8 = 4;
const KEY_STAR: u8 = 10;
const KEY_POUND: u8 = 11;
const KEY_MENU: u8 = 12;
const KEY_EXIT: u8 = 13;
const KEY_UP: u8 = 14;
const KEY_DOWN: u8 = 15;
const KEY_VM: u8 = 16;

const FREQ_LO: u16 = 875; // 0.1 MHz units
const FREQ_HI: u16 = 1080;
const FREQ_DEFAULT: u16 = 1000;

const FREQ_INPUT_DIGITS: usize = 4;
const CHANNEL_INPUT_DIGITS: usize = 2;
/// Stored slots; the last one holds the last station played.
const SLOTS: usize = 30;
const MEMS: usize = SLOTS - 1;
const LAST_SLOT: usize = SLOTS - 1;
const EMPTY: u16 = 0xFFFF;

const SEEK_TIMEOUT_100US: u32 = 30_000;
/// A seek stop under this RSSI (or not flagged as a station) is skipped.
const SEEK_MIN_RSSI: u8 = 20;
const SEEK_MAX_HOPS: u8 = 60;

const BLACK: u16 = 0x0000;
const WHITE: u16 = 0xFFFF;
const BLUE: u16 = 0x249F;
const BAR_BG: u16 = 0x10A3;
/// Keycaps in the hint bar.
const CAP: u16 = 0xBDF7;
const DIM: u16 = 0x6B4D;
const GHOST: u16 = 0x18C3;
const GREEN: u16 = 0x07E0;
const YELLOW: u16 = 0xFFE0;
const AMBER: u16 = 0xFD20;
const RED: u16 = 0xF800;
const CYAN: u16 = 0x069C;

const F5: u8 = 0;
const F6: u8 = 1;

// Layout (160 x 128).
const DIGIT_Y: i16 = 20;
const DIGIT_W: i16 = 14;
const DIGIT_H: i16 = 27;
const SEG_T: i16 = 3;
const STATUS_Y: i16 = 54;
const METER_Y: i16 = 67;
const SCALE_Y: i16 = 82; // the scale line; labels below, markers above
const HINT_Y: i16 = 110;
const RT_Y: i16 = 98;
const LIST_TOP: i16 = 12;
const ROW_H: i16 = 12;
const LIST_ROWS: usize = 8;

#[derive(Clone, Copy, PartialEq, Eq)]
enum View {
    Tuning,
    /// Pick a memory to save the frequency into.
    Save,
    /// Pick a stored station to play (or delete).
    List,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Phase {
    Idle,
    Seeking { up: bool, left: u32, hops: u8 },
    /// Auto store: seeking up through the band, collecting stations.
    Auto { left: u32, last: u16 },
}

/// RDS, read straight from the tuner (the API has no call for it): the
/// station name (PS), radio text (RT) and clock. Each piece is taken once it
/// has come in the same way twice, as only block B has an error flag.
struct Rds {
    ps: [u8; 8],
    ps_try: [u16; 4],
    ps_got: u8,
    rt: [u8; 64],
    rt_try: [u32; 16],
    rt_len: u8,
    rt_ab: u8,
    clock_try: u32,
    /// The last group taken (B, C, D): the same one read again is skipped,
    /// so a single group never counts as its own confirmation.
    last: [u16; 3],
    /// RDS_EN has to be set again after every tune (the firmware's tune
    /// writes register 2 without it).
    on: bool,
    poll: u32,
    scroll: u8,
    scroll_t: u32,
}

const RDS0: Rds = Rds {
    ps: [b' '; 8],
    ps_try: [0; 4],
    ps_got: 0,
    rt: [b' '; 64],
    rt_try: [0; 16],
    rt_len: 0,
    rt_ab: 2,
    clock_try: 0,
    last: [0; 3],
    on: false,
    poll: 0,
    scroll: 0,
    scroll_t: 0,
};

/// Bit-banged I2C to the RDA5807 (SCL PC15, SDA PA3 shared with the RF
/// chip, whose LE stays high so it ignores this), like the firmware's driver.
mod i2c {
    use core::ptr::{read_volatile, write_volatile};

    const A: usize = 0x4800_0000;
    const C: usize = 0x4800_0800;
    const CFGR: usize = 0x00;
    const PULL: usize = 0x0C;
    const IDT: usize = 0x10;
    const SCR: usize = 0x18;
    const CLR: usize = 0x28;
    const SCL: u32 = 1 << 15;
    const SDA: u32 = 1 << 3;
    const FIELD: u32 = 3 << 6;

    fn set(port: usize, bit: u32, high: bool) {
        unsafe { write_volatile((port + if high { SCR } else { CLR }) as *mut u32, bit) };
    }
    /// About 5 us.
    fn wait() {
        for _ in 0..150 {
            unsafe { core::arch::asm!("nop") };
        }
    }
    fn scl(h: bool) {
        set(C, SCL, h);
        wait();
    }
    fn sda(h: bool) {
        set(A, SDA, h);
        wait();
    }
    fn sda_out(out: bool) {
        unsafe {
            let c = read_volatile((A + CFGR) as *const u32) & !FIELD;
            write_volatile((A + CFGR) as *mut u32, c | if out { 1 << 6 } else { 0 });
            let p = read_volatile((A + PULL) as *const u32) & !FIELD;
            write_volatile((A + PULL) as *mut u32, p | if out { 0 } else { 1 << 6 });
        }
        wait();
    }
    fn sda_in() -> bool {
        unsafe { read_volatile((A + IDT) as *const u32) & SDA != 0 }
    }
    fn start() {
        sda(true);
        scl(true);
        sda(false);
        scl(false);
    }
    fn stop() {
        scl(false);
        sda(false);
        scl(true);
        sda(true);
    }
    fn put(mut b: u8) {
        for _ in 0..8 {
            sda(b & 0x80 != 0);
            b <<= 1;
            scl(true);
            scl(false);
        }
        sda_out(false);
        scl(true);
        scl(false);
        sda_out(true);
    }
    fn get(ack: bool) -> u8 {
        sda_out(false);
        let mut v = 0u8;
        for _ in 0..8 {
            scl(true);
            v = v << 1 | sda_in() as u8;
            scl(false);
        }
        sda_out(true);
        sda(!ack);
        scl(true);
        scl(false);
        v
    }
    /// Register 2 (control).
    pub fn write_ctrl(v: u16) {
        start();
        put(0x20);
        put((v >> 8) as u8);
        put(v as u8);
        stop();
    }
    /// Registers 0x0A-0x0F (reads always start at 0x0A).
    pub fn read6(out: &mut [u16; 6]) {
        start();
        put(0x21);
        for i in 0..6 {
            let hi = get(true);
            let lo = get(i < 5);
            out[i] = (hi as u16) << 8 | lo as u16;
        }
        stop();
    }
}

/// The firmware's normal control word with RDS_EN (bit 3) added.
const CTRL_RDS: u16 = 0xD265 | 0x0008;

struct State {
    rds: Rds,
    /// The clock minute the top bar shows.
    minute: u16,
    view: View,
    phase: Phase,
    channel_mode: bool,
    channel_index: u8,
    deci: u16,
    sel: u8,
    rssi: u8,
    station: bool,
    slots: [u16; SLOTS],
    found: [u16; MEMS],
    n_found: u8,
    /// Frequency before auto store, to go back to when it is cancelled.
    before: u16,
    input: [u8; FREQ_INPUT_DIGITS],
    input_len: usize,
    /// Sleep timer: time left (100 us units), 0 off. At 0 the radio stops.
    sleep: u32,
    /// What needs drawing: bit flags below.
    dirty: u8,
}

const D_ALL: u8 = 1;
const D_FREQ: u8 = 2;
const D_SIG: u8 = 4;
const D_LIST: u8 = 8;
const D_HEAD: u8 = 16;
const D_STAT: u8 = 32;
const D_RDS: u8 = 64;

static mut STATE: State = State {
    rds: RDS0,
    minute: 0xFFFF,
    view: View::Tuning,
    phase: Phase::Idle,
    channel_mode: false,
    channel_index: 0,
    deci: FREQ_DEFAULT,
    sel: 0,
    rssi: 0,
    station: false,
    slots: [EMPTY; SLOTS],
    found: [EMPTY; MEMS],
    n_found: 0,
    before: FREQ_DEFAULT,
    input: [0; FREQ_INPUT_DIGITS],
    input_len: 0,
    sleep: 0,
    dirty: D_ALL,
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
        AppEvent::Enter => enter(api),
        AppEvent::Key { id, kind } => {
            let r = key(api, id, kind);
            // The radio's key beep ends by switching the speaker amp to the
            // RF chip's squelch state, which is closed while FM plays: put
            // it back on, unless a seek or auto store has it off.
            if matches!(r, AppResult::Continue) && st().phase == Phase::Idle {
                (api.set_speaker)(true);
            }
            r
        }
        AppEvent::Tick { dt_100us } => tick(api, dt_100us),
        AppEvent::Draw => draw(api),
        // Switched off in here: kept as on EXIT.
        AppEvent::Leave => {
            let _ = exit(api);
            AppResult::Continue
        }
    }
}

fn valid(f: u16) -> bool {
    (FREQ_LO..=FREQ_HI).contains(&f)
}

fn enter(api: &Api) -> AppResult {
    let s = st();
    s.slots = [EMPTY; SLOTS];
    (api.fm_channels_load)(s.slots.as_mut_ptr() as *mut u8, (SLOTS * 2) as u16);
    let last = s.slots[LAST_SLOT];
    s.view = View::Tuning;
    s.phase = Phase::Idle;
    s.input_len = 0;
    s.dirty = D_ALL;
    s.channel_mode = false;
    tune(api, if valid(last) { last } else { FREQ_DEFAULT });
    // Back in CH mode when the station is a memory.
    if let Some(i) = mem_of(s.deci) {
        s.channel_mode = true;
        s.channel_index = i;
    }
    (api.set_speaker)(true);
    AppResult::Continue
}

fn save_slots(api: &Api) {
    let s = st();
    (api.fm_channels_save)(s.slots.as_ptr() as *const u8, (SLOTS * 2) as u16);
}

fn exit(api: &Api) -> AppResult {
    let s = st();
    if s.slots[LAST_SLOT] != s.deci {
        s.slots[LAST_SLOT] = s.deci;
        save_slots(api);
    }
    (api.fm_power_off)();
    AppResult::Exit
}

fn tune(api: &Api, deci: u16) {
    let s = st();
    s.deci = deci;
    s.dirty |= D_FREQ | D_HEAD | D_RDS;
    s.rds = RDS0;
    (api.fm_tune_khz)(deci as u32 * 100);
}

fn mem_of(deci: u16) -> Option<u8> {
    st().slots[..MEMS].iter().position(|&f| f == deci).map(|i| i as u8)
}

fn next_mem(from: u8, up: bool) -> Option<u8> {
    let s = st();
    let mut i = from as usize;
    for _ in 0..MEMS {
        i = if up { (i + 1) % MEMS } else { (i + MEMS - 1) % MEMS };
        if valid(s.slots[i]) {
            return Some(i as u8);
        }
    }
    None
}

fn step(api: &Api, up: bool) {
    let s = st();
    if s.channel_mode {
        if let Some(i) = next_mem(s.channel_index, up) {
            s.channel_index = i;
            tune(api, s.slots[i as usize]);
        }
        return;
    }
    let f = s.deci;
    let next = if up {
        if f >= FREQ_HI { FREQ_LO } else { f + 1 }
    } else if f <= FREQ_LO {
        FREQ_HI
    } else {
        f - 1
    };
    tune(api, next);
}

fn start_seek(api: &Api, up: bool) {
    (api.set_speaker)(false);
    (api.fm_seek)(up);
    let s = st();
    s.channel_mode = false;
    s.phase = Phase::Seeking { up, left: SEEK_TIMEOUT_100US, hops: 0 };
    s.dirty |= D_STAT | D_HEAD;
}

fn start_auto(api: &Api) {
    let s = st();
    s.before = s.deci;
    s.n_found = 0;
    s.channel_mode = false;
    (api.set_speaker)(false);
    tune(api, FREQ_LO);
    (api.fm_seek)(true);
    s.phase = Phase::Auto { left: SEEK_TIMEOUT_100US, last: FREQ_LO };
    s.dirty |= D_STAT | D_HEAD;
}

/// Auto store done: the stations found become memories 1..n, in order.
fn finish_auto(api: &Api, keep: bool) {
    let s = st();
    s.phase = Phase::Idle;
    if keep && s.n_found > 0 {
        for i in 0..MEMS {
            s.slots[i] = if i < s.n_found as usize { s.found[i] } else { EMPTY };
        }
        save_slots(api);
        s.channel_mode = true;
        s.channel_index = 0;
        tune(api, s.found[0]);
    } else {
        tune(api, s.before);
    }
    (api.set_speaker)(true);
    s.dirty = D_ALL;
}

fn toggle_mode(api: &Api) {
    let s = st();
    s.input_len = 0;
    if s.channel_mode {
        s.channel_mode = false;
    } else if let Some(i) = mem_of(s.deci).or_else(|| next_mem(MEMS as u8 - 1, true)) {
        s.channel_mode = true;
        s.channel_index = i;
        tune(api, s.slots[i as usize]);
    }
    s.dirty |= D_FREQ | D_HEAD;
}

fn digit(api: &Api, d: u8) {
    let s = st();
    let max = if s.channel_mode { CHANNEL_INPUT_DIGITS } else { FREQ_INPUT_DIGITS };
    if s.input_len >= max {
        s.input_len = 0;
    }
    s.input[s.input_len] = d;
    s.input_len += 1;
    s.dirty |= D_FREQ;
    // 3 digits are enough when the first isn't 1 (875 = 87.5).
    let done = s.input_len == max || (!s.channel_mode && s.input_len == 3 && s.input[0] != 1);
    if done {
        let mut v = 0u16;
        for i in 0..s.input_len {
            v = v * 10 + s.input[i] as u16;
        }
        s.input_len = 0;
        if s.channel_mode {
            let i = v as usize;
            if (1..=MEMS).contains(&i) && valid(s.slots[i - 1]) {
                s.channel_index = (i - 1) as u8;
                tune(api, s.slots[i - 1]);
            }
        } else if valid(v) {
            tune(api, v);
        }
    }
}

fn open_view(view: View) {
    let s = st();
    s.view = view;
    s.sel = if view == View::List {
        mem_of(s.deci).or_else(|| next_mem(MEMS as u8 - 1, true)).unwrap_or(0)
    } else {
        mem_of(s.deci).unwrap_or_else(|| {
            s.slots[..MEMS].iter().position(|&f| !valid(f)).unwrap_or(0) as u8
        })
    };
    s.dirty = D_ALL;
}

fn list_key(api: &Api, id: u8, kind: u8) {
    let s = st();
    let n = MEMS as u8;
    let single = kind == KIND_SINGLE;
    match id {
        KEY_UP if single || kind == KIND_REPEAT => {
            s.sel = if s.view == View::List {
                next_mem(s.sel, false).unwrap_or(s.sel)
            } else {
                (s.sel + n - 1) % n
            };
        }
        KEY_DOWN if single || kind == KIND_REPEAT => {
            s.sel = if s.view == View::List {
                next_mem(s.sel, true).unwrap_or(s.sel)
            } else {
                (s.sel + 1) % n
            };
        }
        KEY_MENU if single => {
            let i = s.sel as usize;
            if s.view == View::Save {
                s.slots[i] = s.deci;
                save_slots(api);
            } else if !valid(s.slots[i]) {
                return;
            }
            s.channel_mode = true;
            s.channel_index = s.sel;
            tune(api, s.slots[i]);
            s.view = View::Tuning;
            s.dirty = D_ALL;
            return;
        }
        KEY_POUND if single && s.view == View::List => {
            s.slots[s.sel as usize] = EMPTY;
            save_slots(api);
            if s.channel_mode && s.channel_index == s.sel {
                s.channel_mode = false;
            }
            s.sel = next_mem(s.sel, true).unwrap_or(0);
        }
        KEY_EXIT => {
            s.view = View::Tuning;
            s.dirty = D_ALL;
            return;
        }
        _ => return,
    }
    s.dirty |= D_LIST;
}

fn key(api: &Api, id: u8, kind: u8) -> AppResult {
    let s = st();
    if s.view != View::Tuning {
        list_key(api, id, kind);
        return AppResult::Continue;
    }
    match s.phase {
        Phase::Auto { .. } => {
            if id == KEY_EXIT && kind == KIND_SINGLE {
                finish_auto(api, false);
            }
            return AppResult::Continue;
        }
        Phase::Seeking { .. } => {
            // Any key stops a seek where it is.
            if kind == KIND_SINGLE {
                s.phase = Phase::Idle;
                let khz = (api.fm_tuned_freq_khz)();
                tune(api, ((khz / 100) as u16).clamp(FREQ_LO, FREQ_HI));
                (api.set_speaker)(true);
                s.dirty |= D_STAT;
            }
            return AppResult::Continue;
        }
        Phase::Idle => {}
    }
    match (kind, id) {
        (KIND_SINGLE | KIND_LONG, KEY_EXIT) => {
            if s.input_len > 0 {
                s.input_len = 0;
                s.dirty |= D_FREQ;
            } else {
                return exit(api);
            }
        }
        (KIND_SINGLE, 0..=9) => digit(api, id),
        (KIND_SINGLE, KEY_VM) => toggle_mode(api),
        (KIND_SINGLE | KIND_REPEAT, KEY_UP) => step(api, true),
        (KIND_SINGLE | KIND_REPEAT, KEY_DOWN) => step(api, false),
        (KIND_LONG, KEY_UP) => start_seek(api, true),
        (KIND_LONG, KEY_DOWN) => start_seek(api, false),
        (KIND_SINGLE, KEY_MENU) => open_view(View::Save),
        (KIND_LONG, KEY_MENU) => start_auto(api),
        (KIND_SINGLE, KEY_STAR) => open_view(View::List),
        // Sleep timer: off, 15, 30, 60, 90 minutes.
        (KIND_SINGLE, KEY_POUND) => {
            let m = (s.sleep + MIN_100US - 1) / MIN_100US;
            let next = match m { 0 => 15, 1..=15 => 30, 16..=30 => 60, 31..=60 => 90, _ => 0 };
            s.sleep = next * MIN_100US;
            s.dirty |= D_HEAD;
        }
        _ => {}
    }
    AppResult::Continue
}

const MIN_100US: u32 = 600_000;

fn tick(api: &Api, dt: u32) -> AppResult {
    let s = st();
    if s.sleep > 0 {
        let before = (s.sleep + MIN_100US - 1) / MIN_100US;
        s.sleep = s.sleep.saturating_sub(dt);
        if s.sleep == 0 {
            return exit(api);
        }
        if (s.sleep + MIN_100US - 1) / MIN_100US != before {
            s.dirty |= D_HEAD;
        }
    }
    let status = (api.fm_status)();
    let rssi = (status >> 8) as u8;
    let station = status & 4 != 0;
    if rssi != s.rssi {
        s.rssi = rssi;
        s.dirty |= D_SIG;
    }
    if station != s.station {
        s.station = station;
        s.dirty |= D_STAT;
    }
    let complete = status & 1 != 0;
    let failed = status & 2 != 0;
    let good = station && rssi >= SEEK_MIN_RSSI;
    match s.phase {
        Phase::Seeking { up, left, hops } => {
            let left = left.saturating_sub(dt);
            if !complete && !failed && left > 0 {
                s.phase = Phase::Seeking { up, left, hops };
                return AppResult::Continue;
            }
            let khz = (api.fm_tuned_freq_khz)();
            s.deci = ((khz / 100) as u16).clamp(FREQ_LO, FREQ_HI);
            s.dirty |= D_FREQ;
            if complete && !failed && !good && hops < SEEK_MAX_HOPS {
                (api.fm_seek)(up);
                s.phase = Phase::Seeking { up, left: SEEK_TIMEOUT_100US, hops: hops + 1 };
            } else {
                s.phase = Phase::Idle;
                tune(api, s.deci);
                (api.set_speaker)(true);
                s.dirty |= D_STAT;
            }
        }
        Phase::Auto { left, last } => {
            let left = left.saturating_sub(dt);
            if !complete && !failed && left > 0 {
                s.phase = Phase::Auto { left, last };
                return AppResult::Continue;
            }
            let f = ((api.fm_tuned_freq_khz)() / 100) as u16;
            // Wrapped past 108 (or nothing more): the band is done.
            if failed || left == 0 || f <= last || !valid(f) {
                finish_auto(api, true);
                return AppResult::Continue;
            }
            s.deci = f;
            s.dirty |= D_FREQ | D_STAT;
            if good && (s.n_found as usize) < MEMS {
                s.found[s.n_found as usize] = f;
                s.n_found += 1;
            }
            if s.n_found as usize >= MEMS {
                finish_auto(api, true);
            } else {
                (api.fm_seek)(true);
                s.phase = Phase::Auto { left: SEEK_TIMEOUT_100US, last: f };
            }
        }
        Phase::Idle => rds_tick(s, api, dt),
    }
    AppResult::Continue
}

fn rds_tick(s: &mut State, api: &Api, dt: u32) {
    let t = (api.utc_get)();
    if t != 0 && local_min(api, t) != s.minute {
        s.dirty |= D_HEAD;
    }
    let d = &mut s.rds;
    if !d.on {
        i2c::write_ctrl(CTRL_RDS);
        d.on = true;
    }
    // Radio text longer than the line scrolls, a character each 0.4 s.
    d.scroll_t += dt;
    if d.scroll_t >= 4000 {
        d.scroll_t = 0;
        if d.rt_len > 26 {
            d.scroll = (d.scroll + 1) % (d.rt_len - 20);
            s.dirty |= D_RDS;
        }
    }
    // Groups come about 11 a second; look every 30 ms.
    d.poll += dt;
    if d.poll < 300 {
        return;
    }
    d.poll = 0;
    let mut g = [0u16; 6];
    i2c::read6(&mut g);
    // In sync (RDSS) with block B error free. Not RDSR: the firmware's own
    // status reads go through the same registers and may clear it.
    if g[0] & 0x1000 == 0 || g[1] & 3 != 0 {
        return;
    }
    let (b, c, dd) = (g[3], g[4], g[5]);
    if d.last == [b, c, dd] {
        return;
    }
    d.last = [b, c, dd];
    let ver_b = b & 0x0800 != 0;
    match b >> 12 {
        0 => {
            let i = (b & 3) as usize;
            if d.ps_try[i] == dd && dd != 0 {
                let new = [ascii(dd >> 8), ascii(dd)];
                if d.ps[i * 2..i * 2 + 2] != new {
                    d.ps[i * 2] = new[0];
                    d.ps[i * 2 + 1] = new[1];
                    s.dirty |= D_RDS;
                }
                d.ps_got |= 1 << i;
            }
            d.ps_try[i] = dd;
        }
        2 if !ver_b => {
            let ab = (b >> 4 & 1) as u8;
            if ab != d.rt_ab {
                d.rt_ab = ab;
                d.rt = [b' '; 64];
                d.rt_len = 0;
                d.scroll = 0;
            }
            let i = (b & 15) as usize;
            let v = (c as u32) << 16 | dd as u32;
            if d.rt_try[i] == v {
                let mut end = d.rt_len as usize;
                for (k, ch) in [c >> 8, c, dd >> 8, dd].iter().enumerate() {
                    let at = i * 4 + k;
                    if *ch as u8 == b'\r' {
                        end = end.min(at);
                    } else {
                        d.rt[at] = ascii(*ch);
                        end = end.max(at + 1);
                    }
                }
                d.rt_len = end as u8;
                s.dirty |= D_RDS;
            }
            d.rt_try[i] = v;
        }
        4 if !ver_b => {
            // Clock: the date (MJD), UTC hour and minute, and the local
            // offset in half hours. Taken when two groups agree.
            let v = (c as u32) << 16 | dd as u32;
            if d.clock_try == v {
                let mjd = ((b as u32 & 3) << 15) | (c as u32 >> 1);
                let hour = ((c as u32 & 1) << 4) | (dd as u32 >> 12);
                let min = (dd as u32 >> 6) & 63;
                let half = (dd & 31) as i8 * if dd & 32 != 0 { -1 } else { 1 };
                // MJD 51544 is 2000-01-01, the clock's epoch.
                if hour < 24 && min < 60 && mjd > 51544 {
                    (api.utc_set)((mjd - 51544) * 86_400 + hour * 3600 + min * 60);
                    set_tz(api, half);
                    s.dirty |= D_HEAD;
                }
            }
            d.clock_try = v;
        }
        _ => {}
    }
}

/// Minutes of the local day: UTC plus the offset (settings_get 11).
fn local_min(api: &Api, t: u32) -> u16 {
    ((t as i32 + (api.settings_get)(11) as i32).rem_euclid(86_400) / 60) as u16
}

/// Keeps the station's local offset (half hours) in settings byte 71, which
/// the main screen's clock and ACTIVITY LOG add to UTC.
fn set_tz(api: &Api, half: i8) {
    let mut buf = [0u8; 168];
    if !(api.settings_read)(buf.as_mut_ptr(), 168) || buf[71] == half as u8 {
        return;
    }
    buf[71] = half as u8;
    let _ = (api.settings_commit)(buf.as_ptr(), 168);
}

fn ascii(v: u16) -> u8 {
    let c = v as u8;
    if (32..127).contains(&c) { c } else { b' ' }
}

/// The station name beside the STATION badge, and the radio text line.
fn draw_rds(api: &Api) {
    let s = st();
    let d = &s.rds;
    // Only beside the badge: "No station" and the seek / auto store texts
    // run past x 58, and draw_stat has already blanked the line for them.
    if matches!(s.phase, Phase::Idle) && s.station {
        rect(api, 58, STATUS_Y, 100, 10, BLACK);
        if d.ps_got != 0 {
            text(api, 60, STATUS_Y, &d.ps, CYAN, BLACK, F6);
        }
    }
    rect(api, 0, RT_Y, 160, 10, BLACK);
    let n = d.rt_len as usize;
    if n > 0 {
        let a = if n > 26 { d.scroll as usize } else { 0 };
        text(api, 2, RT_Y, &d.rt[a..(a + 26).min(n)], WHITE, BLACK, F6);
    }
}

// ---------------------------------------------------------------- drawing

fn text(api: &Api, x: i16, y: i16, t: &[u8], fg: u16, bg: u16, font: u8) {
    (api.draw_text)(x, y, t.as_ptr(), t.len() as u16, fg, bg, font);
}

fn rect(api: &Api, x: i16, y: i16, w: i16, h: i16, c: u16) {
    (api.fill_rect)(x, y, w as u16, h as u16, c);
}

/// "101.5" into `out`; returns the length.
fn fmt_deci(api: &Api, deci: u16, out: &mut [u8; 8]) -> usize {
    let n = (api.fmt_u32)((deci / 10) as u32, out.as_mut_ptr()) as usize;
    out[n] = b'.';
    out[n + 1] = b'0' + (deci % 10) as u8;
    n + 2
}

fn two_digits(n: usize, out: &mut [u8]) {
    out[0] = b'0' + (n / 10) as u8;
    out[1] = b'0' + (n % 10) as u8;
}

/// Seven-segment digits: a b c d e f g bits; lit segments white, the
/// rest a faint ghost like an LCD.
const SEGS: [u8; 10] = [0x3F, 0x06, 0x5B, 0x4F, 0x66, 0x6D, 0x7D, 0x07, 0x7F, 0x6F];
const SEG_DASH: u8 = 0x40;

fn seg_digit(api: &Api, x: i16, bits: u8, fg: u16) {
    let (w, h, t, y) = (DIGIT_W, DIGIT_H, SEG_T, DIGIT_Y);
    let half = h / 2 - 1;
    // (x, y, w, h) of a..g
    let r: [(i16, i16, i16, i16); 7] = [
        (x + t, y, w - 2 * t, t),
        (x + w - t, y + t, t, half - t),
        (x + w - t, y + half + t, t, half - t),
        (x + t, y + 2 * half, w - 2 * t, t),
        (x, y + half + t, t, half - t),
        (x, y + t, t, half - t),
        (x + t, y + half, w - 2 * t, t),
    ];
    for (i, &(sx, sy, sw, sh)) in r.iter().enumerate() {
        rect(api, sx, sy, sw, sh, if bits & (1 << i) != 0 { fg } else { GHOST });
    }
}

fn draw_freq(api: &Api) {
    let s = st();
    rect(api, 0, DIGIT_Y - 2, 160, DIGIT_H + 4, BLACK);
    // Four digit places "188.8"; typing shows the digits so far, dashes after.
    let mut bits = [0u8; 4];
    let typing = s.input_len > 0;
    let fg = if typing { YELLOW } else { WHITE };
    if typing && s.channel_mode {
        for i in 0..2 {
            bits[i + 2] = if i < s.input_len { SEGS[s.input[i] as usize] } else { SEG_DASH };
        }
    } else if typing {
        for i in 0..4 {
            bits[i] = if i < s.input_len { SEGS[s.input[i] as usize] } else { SEG_DASH };
        }
    } else {
        let d = s.deci;
        bits = [
            if d >= 1000 { SEGS[1] } else { 0 },
            SEGS[(d / 100 % 10) as usize],
            SEGS[(d / 10 % 10) as usize],
            SEGS[(d % 10) as usize],
        ];
    }
    let x0 = 28;
    for i in 0..4 {
        let x = x0 + i as i16 * (DIGIT_W + 4) + if i == 3 { 6 } else { 0 };
        seg_digit(api, x, bits[i], fg);
    }
    if !(typing && s.channel_mode) {
        let dx = x0 + 3 * (DIGIT_W + 4) + 1;
        rect(api, dx, DIGIT_Y + DIGIT_H - SEG_T, 3, 3, fg);
    }
    text(api, x0 + 80, DIGIT_Y + DIGIT_H - 9, b"MHz", DIM, BLACK, F6);
    draw_scale(api);
}

fn draw_head(api: &Api) {
    let s = st();
    rect(api, 0, 0, 160, 10, BLACK);
    rect(api, 0, 10, 160, 1, BLUE);
    text(api, 2, 1, b"FM radio", WHITE, BLACK, F6);
    // The radio clock in local time (RDS sets it).
    let t = (api.utc_get)();
    if t != 0 {
        let m = local_min(api, t) as u32;
        let mut b = *b"00:00";
        two_digits((m / 60) as usize, &mut b[..2]);
        two_digits((m % 60) as usize, &mut b[3..]);
        text(api, 58, 1, &b, DIM, BLACK, F6);
        s.minute = m as u16;
    }
    // The sleep timer's minutes left, amber.
    if s.sleep > 0 {
        let m = ((s.sleep + MIN_100US - 1) / MIN_100US) as usize;
        let mut z = *b"Z00";
        two_digits(m, &mut z[1..]);
        text(api, 94, 1, &z, AMBER, BLACK, F6);
    }
    // Badge on the right: CH nn (amber) or VFO (blue), like the main screen.
    let mut b = [0u8; 5];
    let (t, bg): (&[u8], u16) = if s.channel_mode {
        b[..3].copy_from_slice(b"CH ");
        two_digits(s.channel_index as usize + 1, &mut b[3..]);
        (&b[..5], AMBER)
    } else {
        (b"VFO", BLUE)
    };
    let w = t.len() as i16 * 6 + 4;
    rect(api, 158 - w, 0, w, 10, bg);
    text(api, 160 - w, 1, t, WHITE, bg, F6);
}

/// Status line: STATION / NO STATION / seek / auto store progress.
fn draw_stat(api: &Api) {
    let s = st();
    rect(api, 0, STATUS_Y, 160, 11, BLACK);
    match s.phase {
        Phase::Seeking { up, .. } => {
            text(api, 4, STATUS_Y, if up { b"Seek >>" } else { b"<< seek" }, YELLOW, BLACK, F6);
        }
        Phase::Auto { .. } => {
            let mut b = *b"Auto store  00 found";
            two_digits(s.n_found as usize, &mut b[12..]);
            text(api, 4, STATUS_Y, &b, YELLOW, BLACK, F6);
        }
        Phase::Idle => {
            if s.station {
                // An outlined chip, as the main screen's.
                // Text first: its 10-high cell would cover the bottom edge.
                text(api, 7, STATUS_Y + 1, b"Station", GREEN, BLACK, F6);
                rect(api, 5, STATUS_Y, 46, 1, GREEN);
                rect(api, 5, STATUS_Y + 10, 46, 1, GREEN);
                rect(api, 4, STATUS_Y + 1, 1, 9, GREEN);
                rect(api, 51, STATUS_Y + 1, 1, 9, GREEN);
            } else {
                text(api, 4, STATUS_Y, b"No station", DIM, BLACK, F6);
            }
        }
    }
}

/// Signal meter, drawn over itself (no blanking, no flicker).
fn draw_sig(api: &Api) {
    let s = st();
    // 24 segments, green to yellow to red with strength.
    let lit = (s.rssi as usize * 24 / 64).min(24);
    for i in 0..24 {
        let c = if i >= lit {
            GHOST
        } else if i < 14 {
            GREEN
        } else if i < 20 {
            YELLOW
        } else {
            RED
        };
        rect(api, 4 + i as i16 * 5, METER_Y, 4, 6, c);
    }
    let mut b = *b"   ";
    let r = s.rssi as usize;
    b[2] = b'0' + (r % 10) as u8;
    if r >= 10 {
        b[1] = b'0' + (r / 10 % 10) as u8;
    }
    if r >= 100 {
        b[0] = b'1';
    }
    text(api, 128, METER_Y - 1, &b, DIM, BLACK, F5);
}

fn scale_x(deci: u16) -> i16 {
    4 + ((deci.clamp(FREQ_LO, FREQ_HI) - FREQ_LO) as i32 * 152 / (FREQ_HI - FREQ_LO) as i32) as i16
}

/// The band 87.5-108: ticks every MHz, labels every 4, amber marks for the
/// memories, and a red needle at the tuned frequency.
fn draw_scale(api: &Api) {
    let s = st();
    rect(api, 0, SCALE_Y - 6, 160, 26, BLACK);
    rect(api, 4, SCALE_Y, 153, 1, DIM);
    let mut mhz = 88u16;
    while mhz <= 108 {
        let x = scale_x(mhz * 10);
        let big = mhz % 4 == 0;
        rect(api, x, SCALE_Y + 1, 1, if big { 4 } else { 2 }, DIM);
        if big {
            let mut b = [0u8; 4];
            let n = (api.fmt_u32)(mhz as u32, b.as_mut_ptr()) as usize;
            text(api, x - n as i16 * 5 / 2, SCALE_Y + 7, &b[..n], DIM, BLACK, F5);
        }
        mhz += 1;
    }
    for &f in &s.slots[..MEMS] {
        if valid(f) {
            rect(api, scale_x(f), SCALE_Y - 3, 1, 3, AMBER);
        }
    }
    let x = scale_x(s.deci);
    rect(api, x - 1, SCALE_Y - 6, 3, 12, RED);
}

/// Key bar: entries split by two spaces; an entry's first
/// word (the key) white, the rest dim. Two lines in the small font.
fn hint(api: &Api, l1: &[u8], l2: &[u8]) {
    rect(api, 0, HINT_Y, 160, 128 - HINT_Y, BAR_BG);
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
            (api.draw_text)(x, y, t[i..].as_ptr(), 1, if cap { BLACK } else { DIM }, if cap { CAP } else { BAR_BG }, F5);
        }
    }
}

fn draw_list(api: &Api) {
    let s = st();
    let sel = s.sel as usize;
    let top = sel.saturating_sub(LIST_ROWS / 2).min(MEMS - LIST_ROWS);
    for row in 0..LIST_ROWS {
        let i = top + row;
        let y = LIST_TOP + row as i16 * ROW_H;
        let on = i == sel;
        let bg = if on { BLUE } else { BLACK };
        rect(api, 0, y, 160, ROW_H, bg);
        let mut b = [0u8; 8];
        two_digits(i + 1, &mut b);
        text(api, 4, y + 1, &b[..2], if on { WHITE } else { DIM }, bg, F6);
        let f = s.slots[i];
        if valid(f) {
            let n = fmt_deci(api, f, &mut b);
            text(api, 28, y + 1, &b[..n], WHITE, bg, F6);
            text(api, 28 + n as i16 * 6 + 3, y + 1, b"MHz", if on { WHITE } else { DIM }, bg, F6);
            if f == s.deci {
                rect(api, 150, y + 3, 5, 5, if on { WHITE } else { GREEN });
            }
        } else {
            text(api, 28, y + 1, b"- empty -", if on { WHITE } else { GHOST }, bg, F6);
        }
    }
}

fn draw(api: &Api) -> AppResult {
    let s = st();
    let d = s.dirty;
    if d == 0 {
        return AppResult::Continue;
    }
    s.dirty = 0;
    if s.view != View::Tuning {
        if d & D_ALL != 0 {
            rect(api, 0, 0, 160, 128, BLACK);
            rect(api, 0, 10, 160, 1, BLUE);
            text(api, 2, 1, if s.view == View::Save { b"Save to memory" } else { b"Stations" }, WHITE, BLACK, F6);
            if s.view == View::Save {
                hint(api, b"UP/DN pick  MENU save here", b"EXIT back");
            } else {
                hint(api, b"UP/DN pick  MENU play", b"#  delete  EXIT back");
            }
        }
        if d & (D_ALL | D_LIST) != 0 {
            draw_list(api);
        }
        return AppResult::Continue;
    }
    if d & D_ALL != 0 {
        rect(api, 0, 0, 160, 128, BLACK);
        hint(api, b"VM ch/vfo  * list  MENU save", b"L-^v seek  L-MENU auto  # sleep");
    }
    if d & (D_ALL | D_HEAD) != 0 {
        draw_head(api);
    }
    if d & (D_ALL | D_FREQ) != 0 {
        draw_freq(api);
    }
    if d & (D_ALL | D_STAT) != 0 {
        draw_stat(api);
    }
    if d & (D_ALL | D_SIG) != 0 {
        draw_sig(api);
    }
    if d & (D_ALL | D_STAT | D_RDS) != 0 {
        draw_rds(api);
    }
    AppResult::Continue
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

// Tiny byte-wise copy/fill in place of compiler_builtins' (about 1 KB): the
// app's whole segment must fit 8 KB. Volatile so LLVM doesn't turn the loops
// back into calls to themselves.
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
pub unsafe extern "C" fn __aeabi_memclr(d: *mut u8, n: usize) {
    __aeabi_memset(d, n, 0)
}
#[no_mangle]
pub unsafe extern "C" fn __aeabi_memclr4(d: *mut u8, n: usize) {
    __aeabi_memset(d, n, 0)
}
