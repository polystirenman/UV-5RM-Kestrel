#![no_std]
#![no_main]

//! TIMER: a stopwatch with laps, and a countdown that beeps at the end,
//! once or again and again (a reminder to give the callsign). Both can run
//! at once. The radio goes on receiving, except while it beeps.
//!
//! A/B the other one, MENU start / stop, * back to the start. Stopwatch: #
//! lap. Countdown: digits set it (h mm ss, from the right), ^v a minute, #
//! repeat. EXIT leaves; while something runs, hold it. Mode, time and repeat
//! are kept (NOR 0x1F8000).

#[path = "../../kit.rs"]
mod kit;
#[path = "../../shown.rs"]
mod shown;

use bf5rh_abi::{Api, AppEvent, AppResult};
use kit::*;
use shown::Shown;

const SAVE_ADDR: u32 = 0x1F_8000;
const MAGIC: [u8; 2] = *b"TM";
/// Clock units (100 us) in a second.
const SEC: u32 = 10_000;
/// 99:59:59
const MOST: u32 = 359_999;
/// How long it beeps: at the end, and at each round of a repeated one.
const RING: u32 = 60 * SEC;
const RING_AGAIN: u32 = 3 * SEC;
const LAPS: usize = 3;

struct S {
    count: bool,
    // Stopwatch: `acc` before the last start at `t0`.
    run: bool,
    t0: u32,
    acc: u32,
    lap_from: u32,
    laps: [(u32, u32); LAPS],
    nlaps: u32,
    // Countdown: `left` of `set` seconds at the last start.
    down: bool,
    d0: u32,
    left: u32,
    set: u32,
    /// Digits as typed: hhmmss; NONE: not typing.
    typed: u32,
    again: bool,
    rings: bool,
    ring_t: u32,
    ring_for: u32,
    ring_on: bool,
    note: Note,
    full: bool,
}

const NONE: u32 = u32::MAX;

static mut ST: S = S {
    count: false,
    run: false,
    t0: 0,
    acc: 0,
    lap_from: 0,
    laps: [(0, 0); LAPS],
    nlaps: 0,
    down: false,
    d0: 0,
    left: 0,
    set: 0,
    typed: NONE,
    again: false,
    rings: false,
    ring_t: 0,
    ring_for: 0,
    ring_on: false,
    note: Note::new(),
    full: true,
};

fn s() -> &'static mut S {
    unsafe { &mut *core::ptr::addr_of_mut!(ST) }
}

#[no_mangle]
pub extern "C" fn app_entry(api: &Api, ev: AppEvent) -> AppResult {
    set_api(api);
    match ev {
        AppEvent::Enter => enter(),
        AppEvent::Key { id: K_EXIT, kind: LONG } => return bye(),
        AppEvent::Key { id, kind } if kind == SINGLE => return key(id),
        AppEvent::Key { .. } => {}
        AppEvent::Tick { .. } => tick(),
        AppEvent::Draw => draw(api),
        AppEvent::Leave => leave(),
    }
    AppResult::Continue
}

#[inline(never)]
fn enter() {
    let st = s();
    let mut b = [0u8; 5];
    st.set = 600;
    if load(SAVE_ADDR, MAGIC, &mut b) {
        let v = u32::from_le_bytes([b[2], b[3], b[4], 0]);
        if (1..=MOST).contains(&v) {
            st.set = v;
            st.count = b[0] == 1;
            st.again = b[1] == 1;
        }
    }
    st.left = st.set * SEC;
    listen();
}

#[inline(never)]
fn leave() {
    let st = s();
    hush(st, false);
    (gapi().set_af_out)(false);
    let v = st.set.to_le_bytes();
    store(SAVE_ADDR, MAGIC, &[st.count as u8, st.again as u8, v[0], v[1], v[2]]);
}

fn bye() -> AppResult {
    leave();
    AppResult::Exit
}

// --- time ------------------------------------------------------------------------

fn watch(st: &S) -> u32 {
    let t = st.acc + if st.run { now().wrapping_sub(st.t0) } else { 0 };
    t.min(MOST * SEC + SEC - 1)
}

/// What is left, in clock units.
fn remains(st: &S) -> u32 {
    if st.down {
        st.left.saturating_sub(now().wrapping_sub(st.d0))
    } else {
        st.left
    }
}

#[inline(never)]
fn ring(st: &mut S, long: u32) {
    if !st.rings {
        sound_on();
        (gapi().set_backlight_hold)(true);
    }
    st.rings = true;
    st.ring_on = false;
    st.ring_t = now();
    st.ring_for = long;
}

/// Ends the beeping; `rx`: back to receiving.
#[inline(never)]
fn hush(st: &mut S, rx: bool) {
    if !st.rings {
        return;
    }
    st.rings = false;
    sound_off();
    (gapi().set_backlight_hold)(false);
    if rx {
        listen();
    }
}

#[inline(never)]
fn tick() {
    let st = s();
    st.note.tick();
    if st.run && watch(st) >= MOST * SEC {
        st.acc = watch(st);
        st.run = false;
    }
    if st.down && remains(st) == 0 {
        if st.again {
            // From when it was due, so that rounds don't drift.
            st.d0 = st.d0.wrapping_add(st.left);
            st.left = st.set * SEC;
            ring(st, RING_AGAIN.min(st.left / 2));
        } else {
            st.down = false;
            st.left = st.set * SEC;
            ring(st, RING);
            st.count = true;
            st.full = true;
            st.note.say(b"Time is up", AMBER);
        }
    }
    if st.rings {
        let t = now().wrapping_sub(st.ring_t);
        if t >= st.ring_for {
            hush(st, true);
            return;
        }
        // Two beeps a second.
        let on = matches!(t % SEC, 0..=1_199 | 2_000..=3_199);
        if on != st.ring_on {
            st.ring_on = on;
            beep(if on { 1_200 } else { 0 });
        }
    }
}

// --- keys ------------------------------------------------------------------------

/// The typed digits as seconds.
fn typed_secs(v: u32) -> u32 {
    (v / 10_000 * 3_600 + v / 100 % 100 * 60 + v % 100).min(MOST)
}

#[inline(never)]
fn set_to(st: &mut S, secs: u32) {
    st.set = secs;
    st.left = secs * SEC;
}

#[inline(never)]
fn key(id: u8) -> AppResult {
    let st = s();
    if st.rings {
        // Any key is only for silence.
        hush(st, true);
        return AppResult::Continue;
    }
    if id == K_EXIT {
        if st.typed != NONE {
            st.typed = NONE;
            return AppResult::Continue;
        }
        if st.run || st.down {
            st.note.say(b"Running: hold EXIT", AMBER);
            return AppResult::Continue;
        }
        return bye();
    }
    if id == K_AB {
        st.typed = NONE;
        st.count = !st.count;
        st.full = true;
        return AppResult::Continue;
    }
    if st.count {
        count_key(st, id);
    } else {
        watch_key(st, id);
    }
    AppResult::Continue
}

#[inline(never)]
fn watch_key(st: &mut S, id: u8) {
    match id {
        K_MENU => {
            let t = watch(st);
            st.acc = t;
            st.t0 = now();
            st.run = !st.run && t < MOST * SEC;
        }
        K_HASH if st.run => {
            let t = watch(st);
            for i in (1..LAPS).rev() {
                st.laps[i] = st.laps[i - 1];
            }
            st.laps[0] = (t - st.lap_from, t);
            st.lap_from = t;
            st.nlaps += 1;
        }
        K_STAR => {
            if st.run {
                st.note.say(b"MENU stops it first", AMBER);
            } else {
                st.acc = 0;
                st.lap_from = 0;
                st.nlaps = 0;
            }
        }
        _ => {}
    }
}

#[inline(never)]
fn count_key(st: &mut S, id: u8) {
    if id == K_HASH {
        st.again = !st.again;
        return;
    }
    if st.down {
        match id {
            K_MENU => {
                st.left = remains(st);
                st.down = false;
            }
            0..=9 | K_UP | K_DOWN | K_STAR => st.note.say(b"MENU stops it first", AMBER),
            _ => {}
        }
        return;
    }
    match id {
        0..=9 => {
            let v = if st.typed == NONE { 0 } else { st.typed };
            st.typed = v % 100_000 * 10 + id as u32;
        }
        K_UP | K_DOWN => {
            let v = if st.typed == NONE { st.set } else { typed_secs(st.typed) };
            st.typed = NONE;
            set_to(st, if id == K_UP { (v + 60).min(MOST) } else if v > 60 { v - 60 } else { v.max(1) });
        }
        K_STAR => {
            st.typed = NONE;
            st.left = st.set * SEC;
        }
        K_MENU => {
            if st.typed != NONE {
                let v = typed_secs(st.typed);
                st.typed = NONE;
                if v == 0 {
                    return;
                }
                set_to(st, v);
            }
            st.d0 = now();
            st.down = true;
        }
        _ => {}
    }
}

// --- drawing ---------------------------------------------------------------------

const TOP: i16 = 18;
/// Bars of a digit, 20 x 36: x, y, w, h.
const BARS: [(i16, i16, i16, i16); 7] = [
    (4, 0, 12, 4),
    (16, 3, 4, 14),
    (16, 19, 4, 14),
    (4, 32, 12, 4),
    (0, 19, 4, 14),
    (0, 3, 4, 14),
    (4, 16, 12, 4),
];
const LIT: [u8; 10] = [0x3F, 0x06, 0x5B, 0x4F, 0x66, 0x6D, 0x7D, 0x07, 0x7F, 0x6F];
/// A bar that is off.
const GHOST: u16 = 0x1082;

/// What each digit shows: bars, 0x80 set once drawn; and their colour.
static mut FACE: ([u8; 6], u16) = ([0; 6], 0);
static mut SHOWN: Shown<{ 2 + 1 + LAPS }> = Shown::new();

/// h:mm:ss.t, the hours only if there are any.
#[inline(never)]
fn exact(b: &mut Buf, t: u32) {
    let sec = t / SEC;
    if sec >= 3_600 {
        b.u(sec / 3_600, 1).s(b":").u(sec / 60 % 60, 2);
    } else {
        b.u(sec / 60, 1);
    }
    b.s(b":").u(sec % 60, 2).s(b".").u(t / 1_000 % 10, 1);
}

/// The big digits: only the bars that change are painted.
#[inline(never)]
fn face(v: u32, col: u16) {
    let was = unsafe { &mut *core::ptr::addr_of_mut!(FACE) };
    let again = was.1 != col;
    was.1 = col;
    let mut k = 100_000;
    for i in 0..6 {
        let lit = LIT[(v / k % 10) as usize];
        k /= 10;
        let x = 4 + i as i16 * 23 + i as i16 / 2 * 9;
        for (n, &(bx, by, w, h)) in BARS.iter().enumerate() {
            let on = lit >> n & 1 != 0;
            let old = was.0[i];
            if old & 0x80 == 0 || on != (old >> n & 1 != 0) || on && again {
                fill(x + bx, TOP + by, w, h, if on { col } else { GHOST });
            }
        }
        was.0[i] = lit | 0x80;
        if again && (i == 1 || i == 3) {
            fill(x + 25, TOP + 9, 4, 4, col);
            fill(x + 25, TOP + 23, 4, 4, col);
        }
    }
}

#[inline(never)]
fn draw(api: &Api) {
    let st = s();
    let sh = unsafe { &mut *core::ptr::addr_of_mut!(SHOWN) };
    if st.full {
        st.full = false;
        page(if st.count { b"Countdown" } else { b"Stopwatch" });
        unsafe { FACE = ([0; 6], 0) };
        sh.clear();
        st.note.dirty = true;
    }
    let on = if st.count { st.down } else { st.run };
    // Whole seconds while it runs: less to paint, quieter on receive.
    let sec = if st.count { (remains(st) + SEC - 1) / SEC } else { watch(st) / SEC };
    let typing = st.count && st.typed != NONE;
    let v = if typing { st.typed } else { sec / 3_600 * 10_000 + sec / 60 % 60 * 100 + sec % 60 };
    let col = if typing { CYAN } else if st.rings { AMBER } else if on { GREEN } else { WHITE };
    face(v, col);
    let (t, c): (&[u8], u16) = if typing {
        (b"Setting", CYAN)
    } else if st.rings {
        (b"Time is up", AMBER)
    } else if on {
        (b"Running", GREEN)
    } else {
        (b"Stopped", DIM)
    };
    sh.line(api, 0, 80, W - 3, W - 3 - t.len() as i16 * 6, 0, t, c, BLACK, F6);
    let mut row = |id: usize, t: &[u8], c: u16| sh.line(api, id, 0, W, 4, 60 + (id as i16 - 1) * 12, t, c, BLACK, F6);
    if st.count {
        let mut b = Buf::new();
        b.s(b"Set to ");
        exact(&mut b, st.set * SEC);
        b.n -= 2;
        row(1, b.t(), SUB);
        row(2, if st.again { b"Repeats, 3 s of beeps" } else { b"Once, beeps for a minute" }, if st.again { CYAN } else { SUB });
        // The other one still runs.
        row(3, if st.run { b"The stopwatch runs too" } else { b"" }, DIM);
        return st.note.draw(b"MENU start/stop|* reset|0-9 set|^v min|# repeat|A/B watch");
    }
    let mut b = Buf::new();
    if st.run {
        b.s(b"Laps ").u(st.nlaps, 1);
    } else {
        b.s(b"Total ");
        exact(&mut b, st.acc);
    }
    row(1, b.t(), if st.run { SUB } else { WHITE });
    for i in 0..LAPS {
        let mut b = Buf::new();
        if (i as u32) < st.nlaps {
            b.s(b"Lap ").u(st.nlaps - i as u32, 1);
            while b.n < 8 {
                b.s(b" ");
            }
            exact(&mut b, st.laps[i].0);
            while b.n < 17 {
                b.s(b" ");
            }
            exact(&mut b, st.laps[i].1);
        } else if i + 1 == LAPS && st.down {
            b.s(b"The countdown runs too");
        }
        row(2 + i, b.t(), if i == 0 { CYAN } else { SUB });
    }
    st.note.draw(b"MENU start/stop|# lap|* reset|A/B countdown|EXIT");
}
