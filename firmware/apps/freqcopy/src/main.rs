#![no_std]
#![no_main]

//! FREQ COPY: key another radio a metre or two away and this one finds its
//! frequency and its CTCSS/DCS tone, then MENU saves both to the VFO.
//!
//! The RF chip's frequency counter (REG_32 on, the result in REG_0D/0E in
//! 10 Hz units) reads the strongest carrier. The front end takes turns on
//! VHF and UHF until three readings in a row agree within 1 kHz; only an
//! agreeing reading keeps the hunt on a front end. The
//! counter runs off the same crystal the tuning does, so the app tunes to
//! the reading and reads the word the firmware programmed (REG_38/39): the
//! difference is the crystal correction, applied backwards. The result is
//! rounded to the 2.5 or the 6.25 kHz grid, whichever is nearer. Then the
//! chip's tone scan listens on it until it reads the same tone twice.
//! Receive only: nothing here can transmit.
//!
//! Keys: MENU save to the VFO (once found) · 0 start again · EXIT leave.

#[path = "../../shown.rs"]
mod shown;
use shown::Shown;

use bf5rh_abi::{Api, AppEvent, AppResult};
use core::mem::MaybeUninit;
use core::ptr::addr_of_mut;

const KIND_SINGLE: u8 = 2;
const KEY_0: u8 = 0;
const KEY_MENU: u8 = 12;
const KEY_EXIT: u8 = 13;

const F5: u8 = 0;
const F6: u8 = 1;
const FBIG: u8 = 3;
const W: i16 = 160;
const HINT_Y: i16 = 110;

const BLACK: u16 = 0x0000;
const WHITE: u16 = 0xFFFF;
const ACCENT: u16 = 0x249F;
const GREEN: u16 = 0x07E0;
const AMBER: u16 = 0xFE40;
const SUB: u16 = 0x9CF3;
const DIM: u16 = 0x4208;
const BAR: u16 = 0x0861;
const CAP: u16 = 0xBDF7;

/// REG_32: the frequency counter, off / on (0.2 s a reading).
const COUNTER_OFF: u16 = 0x0244;
const COUNTER_ON: u16 = 0x0245;
/// Where the front end listens while hunting, VHF then UHF.
const PATH_HZ: [u32; 2] = [145_000_000, 435_000_000];
/// Time on one front end before trying the other. Uptime units, 100 us.
const PATH_TIME: u32 = 20_000;
/// Readings that must agree, and by how much (10 Hz units: 1 kHz).
const AGREE_N: u8 = 3;
const AGREE_MAX: u32 = 100;
/// Longest wait for a tone.
const TONE_TIME: u32 = 80_000;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Phase {
    Hunt,
    Tone,
    Found,
}

struct S {
    phase: Phase,
    path: u8,
    t_path: u32,
    t_tone: u32,
    last: u32,
    agree: u8,
    /// The frequency found, in 10 Hz units.
    word: u32,
    /// Tone index (as the firmware's tone list), -1 none, -3 still listening.
    tone: i32,
    seen: i32,
    full: bool,
    dirty: bool,
}

static mut ST: MaybeUninit<S> = MaybeUninit::zeroed();
static mut API_PTR: *const Api = core::ptr::null();

fn s() -> &'static mut S {
    unsafe { (*addr_of_mut!(ST)).assume_init_mut() }
}

fn gapi() -> &'static Api {
    unsafe { &*API_PTR }
}

#[no_mangle]
pub extern "C" fn app_entry(api: &Api, ev: AppEvent) -> AppResult {
    unsafe { API_PTR = api as *const Api };
    match ev {
        AppEvent::Enter => enter(api),
        AppEvent::Key { id, kind } => key(api, id, kind),
        AppEvent::Tick { .. } => {
            tick(api);
            AppResult::Continue
        }
        AppEvent::Draw => {
            draw(api);
            AppResult::Continue
        }
        AppEvent::Leave => {
            leave(api);
            AppResult::Continue
        }
    }
}

/// RF chip registers, through the firmware's register gateway.
fn rd(api: &Api, r: u8) -> u16 {
    (api.correct_measured_freq_word)((r as u32) << 16) as u16
}

fn wr(api: &Api, r: u8, v: u16) {
    (api.correct_measured_freq_word)(0x8000_0000 | (r as u32) << 16 | v as u32);
}

fn now() -> u32 {
    (gapi().uptime_100us)()
}

fn enter(api: &Api) -> AppResult {
    (api.set_modulation)(0);
    (api.set_rx_freq)(PATH_HZ[0]);
    (api.set_bandwidth)(true);
    (api.set_subaudio_rx)(0);
    (api.set_sql_level)((api.settings_get)(0) as u8);
    (api.enter_rx)();
    // The app reads the chip itself: the firmware leaves it alone, and the
    // speaker stays off.
    (api.set_holds_rx)(false);
    (api.set_af_out)(false);
    let st = s();
    st.full = true;
    restart(api, st);
    AppResult::Continue
}

#[inline(never)]
fn restart(api: &Api, st: &mut S) {
    (api.set_subaudio_scan_filter)(false);
    st.phase = Phase::Hunt;
    st.path = 0;
    st.agree = 0;
    st.tone = -3;
    st.word = 0;
    listen(api, st);
}

/// The front end on the current path, the counter (re)started.
#[inline(never)]
fn listen(api: &Api, st: &mut S) {
    (api.retune_rx)(PATH_HZ[st.path as usize], true);
    wr(api, 0x32, COUNTER_OFF);
    wr(api, 0x32, COUNTER_ON);
    st.t_path = now();
    st.dirty = true;
}

fn leave(api: &Api) {
    wr(api, 0x32, COUNTER_OFF);
    (api.set_subaudio_scan_filter)(false);
}

/// A counter reading on this path's front end as a frequency (10 Hz
/// units): the counter may see it divided by 2 or 3. `None` outside the
/// radio's bands.
fn fold(path: u8, f: u32) -> Option<u32> {
    // The BK4829 counts the true frequency; on VHF a strong carrier may read
    // as its second harmonic. Anything else outside the path's band is junk
    // (a UHF carrier overloading the VHF front end) and is dropped.
    let f = if path == 0 && (27_200_000..=34_800_000).contains(&f) { f / 2 } else { f };
    let ok = if path == 0 {
        (13_600_000..=17_400_000).contains(&f)
    } else {
        (40_000_000..=52_000_000).contains(&f)
    };
    ok.then_some(f)
}

/// The nearer of the 2.5 kHz and 6.25 kHz grid points (10 Hz units).
fn snap(c: u32) -> u32 {
    let a = (c + 125) / 250 * 250;
    let b = (c + 312) / 625 * 625;
    if c.abs_diff(b) <= c.abs_diff(a) {
        b
    } else {
        a
    }
}

#[inline(never)]
fn tick(api: &Api) {
    let st = s();
    let t = now();
    match st.phase {
        Phase::Hunt => {
            let hi = rd(api, 0x0D);
            if hi & 0x8000 == 0 {
                let raw = ((hi as u32 & 0x07FF) << 16) | rd(api, 0x0E) as u32;
                wr(api, 0x32, COUNTER_OFF);
                wr(api, 0x32, COUNTER_ON);
                let got = fold(st.path, raw);
                match got {
                    Some(f) if st.agree > 0 && f.abs_diff(st.last) <= AGREE_MAX => {
                        st.agree += 1;
                        // Only a reading that agrees holds this front end's
                        // turn: junk from a carrier on the other band must
                        // not keep the hunt here.
                        st.t_path = t;
                    }
                    Some(_) => st.agree = 1,
                    None => st.agree = 0,
                }
                st.last = got.unwrap_or(0);
                st.dirty = true;
                if st.agree >= AGREE_N {
                    found_freq(api, st);
                    return;
                }
            }
            if t.wrapping_sub(st.t_path) > PATH_TIME {
                st.path ^= 1;
                st.agree = 0;
                listen(api, st);
            }
        }
        Phase::Tone => {
            let idx = (api.detect_subaudio)();
            if idx != -1 {
                // The same reading twice: a standard tone, or -2 (something
                // that isn't one) meaning none.
                if idx == st.seen {
                    st.tone = idx.max(-1);
                    done(api, st);
                }
                st.seen = idx;
            } else if t.wrapping_sub(st.t_tone) > TONE_TIME {
                st.tone = -1;
                done(api, st);
            }
        }
        Phase::Found => {}
    }
}

/// Three readings agree: correct for the crystal, snap to the grid and
/// listen there for the tone.
#[inline(never)]
fn found_freq(api: &Api, st: &mut S) {
    wr(api, 0x32, COUNTER_OFF);
    let f = st.last;
    (api.retune_rx)(f * 10, true);
    let w = (rd(api, 0x39) as u32) << 16 | rd(api, 0x38) as u32;
    let c = (2 * f).saturating_sub(w);
    st.word = snap(c);
    (api.retune_rx)(st.word * 10, true);
    (api.set_subaudio_scan_filter)(true);
    st.phase = Phase::Tone;
    st.seen = -3;
    st.t_tone = now();
    st.full = true;
}

fn done(api: &Api, st: &mut S) {
    (api.set_subaudio_scan_filter)(false);
    st.phase = Phase::Found;
    st.full = true;
}

fn key(api: &Api, id: u8, kind: u8) -> AppResult {
    if kind != KIND_SINGLE {
        return AppResult::Continue;
    }
    let st = s();
    match id {
        KEY_EXIT => {
            leave(api);
            AppResult::Exit
        }
        KEY_MENU if st.phase == Phase::Found => {
            let code = if st.tone >= 0 { (api.subaudio_code_of_index)(st.tone) } else { 0 };
            leave(api);
            // Saves to the VFO of the side in use and goes back home.
            (api.save_master_vfo)(st.word * 10, code);
            AppResult::Exit
        }
        KEY_0 => {
            st.full = true;
            restart(api, st);
            AppResult::Continue
        }
        _ => AppResult::Continue,
    }
}

// --- screen ----------------------------------------------------------------------

struct Buf {
    b: [u8; 32],
    n: usize,
}

impl Buf {
    fn new() -> Buf {
        Buf { b: [0; 32], n: 0 }
    }
    #[inline(never)]
    fn s(&mut self, t: &[u8]) -> &mut Buf {
        for &c in t {
            if self.n < 32 {
                self.b[self.n] = c;
                self.n += 1;
            }
        }
        self
    }
    fn u(&mut self, v: u32) -> &mut Buf {
        let mut tmp = [0u8; 12];
        let n = (gapi().fmt_u32)(v, tmp.as_mut_ptr()) as usize;
        self.s(&tmp[..n.min(12)])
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
fn fill(x: i16, y: i16, w: i16, h: i16, c: u16) {
    (gapi().fill_rect)(x, y, w as u16, h as u16, c);
}

fn hints(line: &[u8]) {
    fill(0, HINT_Y, W, 128 - HINT_Y, BAR);
    let mut x = 2;
    for item in line.split(|&c| c == b'|') {
        let sp = item.iter().position(|&c| c == b' ').unwrap_or(item.len());
        let (k, t) = (&item[..sp], &item[(sp + 1).min(item.len())..]);
        let kw = k.len() as i16 * 5 + 3;
        fill(x, HINT_Y + 4, kw, 8, CAP);
        put(x + 2, HINT_Y + 4, k, BLACK, CAP, F5);
        x = put(x + kw + 2, HINT_Y + 4, t, SUB, BAR, F5) + 5;
    }
}

static mut SHOWN: Shown<2> = Shown::new();

#[inline(never)]
fn draw(api: &Api) {
    let st = s();
    let shown = unsafe { &mut *addr_of_mut!(SHOWN) };
    if st.full {
        draw_still(api, st);
        shown.clear();
        st.dirty = true;
    }
    st.full = false;
    if !st.dirty {
        return;
    }
    st.dirty = false;
    // Only the hunt has anything that moves: the front end in use and the
    // count, each painted over the old one when it changes.
    if st.phase == Phase::Hunt {
        shown.line(api, 0, 130, 145, 130, 1, if st.path == 0 { b"VHF" } else { b"UHF" }, SUB, BLACK, F5);
        let mut b = Buf::new();
        b.s(b"Readings that agree ").u(st.agree as u32).s(b" of 3");
        shown.line(api, 1, 4, W, 4, 70, b.t(), SUB, BLACK, F5);
    }
}

/// The whole screen, once for each phase.
#[inline(never)]
fn draw_still(api: &Api, st: &S) {
    fill(0, 0, W, HINT_Y, BLACK);
    put(3, 0, b"Freq copy", WHITE, BLACK, F6);
    fill(0, 10, W, 1, ACCENT);
    hints(if st.phase == Phase::Found {
        b"MENU save to VFO|0 again|EXIT"
    } else {
        b"0 again|EXIT leave"
    });

    // The frequency, big.
    if st.word != 0 {
        let mut f = [0u8; 16];
        let n = (api.fmt_freq)(st.word * 10, f.as_mut_ptr()) as usize;
        put(8, 22, &f[..n.min(16)], if st.phase == Phase::Found { GREEN } else { WHITE }, BLACK, FBIG);
    } else {
        put(8, 30, b"---.-----", DIM, BLACK, F6);
    }

    // What it's doing.
    let (line, c): (&[u8], u16) = match st.phase {
        Phase::Hunt => (b"Key the other radio close by", WHITE),
        Phase::Tone => (b"Keep it keyed: reading the tone", AMBER),
        Phase::Found => (b"Found", GREEN),
    };
    put(4, 58, line, c, BLACK, F5);
    if st.phase != Phase::Hunt {
        put(4, 72, b"Tone", SUB, BLACK, F6);
        let mut t = [0u8; 16];
        let txt: &[u8] = match st.tone {
            -3 => b"listening",
            -1 => b"none",
            i => {
                let n = (api.subaudio_format)(i, t.as_mut_ptr(), 16) as usize;
                &t[..n.min(16)]
            }
        };
        put(40, 72, txt, if st.tone >= 0 { GREEN } else { WHITE }, BLACK, F6);
    }
}

// --- runtime -------------------------------------------------------------------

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
pub unsafe extern "C" fn __aeabi_memmove(d: *mut u8, s: *const u8, n: usize) {
    if (d as usize) < (s as usize) {
        __aeabi_memcpy(d, s, n)
    } else {
        for i in (0..n).rev() {
            core::ptr::write_volatile(d.add(i), core::ptr::read_volatile(s.add(i)));
        }
    }
}
#[no_mangle]
pub unsafe extern "C" fn __aeabi_memmove4(d: *mut u8, s: *const u8, n: usize) {
    __aeabi_memmove(d, s, n)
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
