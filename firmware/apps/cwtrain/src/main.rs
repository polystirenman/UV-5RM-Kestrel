#![no_std]
#![no_main]

//! CW TRAINER: Morse practice through the speaker. Nothing is transmitted:
//! the app never allows TX, and the tone is the one the key beeps use.
//!
//! Three modes, `0` goes to the next:
//!   Listen  a group of random letters is played; write it down, then `*`
//!   Send    your own keying, heard and decoded
//!   Echo    a group is played, you key it back, both are compared
//!
//! Keys to send with: PTT is a straight key. The two side keys are a paddle
//! (Side 1 dots, Side 2 dashes; both together alternate).
//!
//! 1-5 choose a setting, ^v change it: speed, tone, gap between letters,
//! letters in a group, how many characters to learn (in the usual Koch
//! order). Kept in NOR 0x1F6000.
//!
//! Timing: a tick comes about every 10 ms, too coarse for Morse. So when an
//! edge is near, the tick waits for it here, to the millisecond.

#[path = "../../kit.rs"]
mod kit;
#[path = "../../shown.rs"]
mod shown;

use bf5rh_abi::{Api, AppEvent, AppResult};
use kit::*;
use shown::Shown;

/// The order the letters are learned in (Koch).
const KOCH: &[u8; 40] = b"KMRSUAPTLOWI.NJEF0Y,VG5/Q9ZH38B?427C1D6X";
/// Each of them in Morse: a 1, then its elements, 0 dot and 1 dash.
const MORSE: [u8; 40] = [
    0b1101, 0b111, 0b1010, 0b1000, 0b1001, 0b101, 0b10110, 0b11, 0b10100, 0b1111, // KMRSUAPTLO
    0b1011, 0b100, 0b1010101, 0b110, 0b10111, 0b10, 0b10010, 0b111111, 0b11011, 0b1110011, // WI.NJEF0Y,
    0b10001, 0b1110, 0b100000, 0b110010, 0b11101, 0b111110, 0b11100, 0b10000, 0b100011, 0b111100, // VG5/Q9ZH38
    0b11000, 0b1001100, 0b100001, 0b100111, 0b111000, 0b11010, 0b101111, 0b1100, 0b110000, 0b11001, // B?427C1D6X
];

const SAVE_ADDR: u32 = 0x1F_6000;
const MAGIC: [u8; 2] = *b"CW";

const LISTEN: u8 = 0;
const SEND: u8 = 1;
const ECHO: u8 = 2;
const MODES: [&[u8]; 3] = [b"Listen", b"Send", b"Echo"];

const WPM: usize = 0;
const TONE: usize = 1;
const GAP: usize = 2;
const LEN: usize = 3;
const SET: usize = 4;
const MODE: usize = 5;
/// Lowest, highest and step of each setting, and what it starts as. The
/// tone is in tens of hertz, the gap in quarters of the normal one.
const LIMITS: [(u8, u8, u8, u8); 6] =
    [(5, 40, 1, 18), (40, 100, 5, 60), (4, 16, 2, 4), (1, 8, 1, 5), (2, 40, 1, 5), (0, 2, 1, 0)];

const MAX_GROUP: usize = 8;
const LINE: usize = 17;
const TEXT: usize = 2 * LINE;

/// Before the first element of a group.
const LEAD: u32 = 4_000;
/// The tone path stays up this long after the last element.
const TAIL: u32 = 6_000;
/// With this much time to the next edge the main loop gets its turn.
const FREE: i32 = 250;

#[derive(Clone, Copy, PartialEq)]
enum Pad {
    None,
    Dot,
    Dash,
}

struct S {
    set: [u8; 6],
    sel: usize,
    // The group being played or asked for.
    group: [u8; MAX_GROUP],
    n: usize,
    shown: bool,
    playing: bool,
    at: usize,
    /// Elements still to play of this letter: how many, and which.
    left: u8,
    bits: u8,
    /// The tone, and its next edge while playing or sending with the paddle.
    mark: bool,
    edge: u32,
    // Keying.
    sending: Pad,
    /// The paddle asked for this one during the last.
    next: Pad,
    down: bool,
    t_down: u32,
    t_up: u32,
    /// Elements keyed of the letter so far (as in MORSE); 1 none.
    code: u16,
    /// The dot length as sent, 100 us.
    unit: u32,
    spaced: bool,
    text: [u8; TEXT],
    len: usize,
    right: u16,
    of: u16,
    sound: bool,
    t_sound: u32,
    rnd: u32,
    full: bool,
    dirty: bool,
    note: Note,
}

static mut ST: S = S {
    set: [18, 60, 4, 5, 5, 0],
    sel: 0,
    group: [0; MAX_GROUP],
    n: 0,
    shown: false,
    playing: false,
    at: 0,
    left: 0,
    bits: 0,
    mark: false,
    edge: 0,
    sending: Pad::None,
    next: Pad::None,
    down: false,
    t_down: 0,
    t_up: 0,
    code: 1,
    unit: 667,
    spaced: true,
    text: [0; TEXT],
    len: 0,
    right: 0,
    of: 0,
    sound: false,
    t_sound: 0,
    rnd: 1,
    full: true,
    dirty: true,
    note: Note::new(),
};

fn s() -> &'static mut S {
    unsafe { &mut *core::ptr::addr_of_mut!(ST) }
}

#[no_mangle]
pub extern "C" fn app_entry(api: &Api, ev: AppEvent) -> AppResult {
    set_api(api);
    match ev {
        AppEvent::Enter => enter(api),
        AppEvent::Key { id, kind } if kind == SINGLE => return key(api, id),
        AppEvent::Key { .. } => {}
        AppEvent::Tick { .. } => tick(api),
        AppEvent::Draw => draw(api),
        AppEvent::Leave => leave(api),
    }
    AppResult::Continue
}

#[inline(never)]
fn enter(api: &Api) {
    let st = s();
    let mut b = [0u8; 6];
    if load(SAVE_ADDR, MAGIC, &mut b)
        && b.iter().zip(LIMITS).all(|(&v, (lo, hi, _, _))| (lo..=hi).contains(&v))
    {
        st.set = b;
    }
    st.rnd = now() | 1;
    st.unit = dot(st);
    // Wakes the chip; its receiver and the speaker stay off.
    (api.set_modulation)(0);
    (api.set_rx_freq)((api.get_master_freq)());
    (api.enter_rx)();
    (api.set_holds_rx)(false);
    (api.set_af_out)(false);
    wr(0x30, 0);
}

#[inline(never)]
fn leave(api: &Api) {
    let st = s();
    quiet(api, st);
    store(SAVE_ADDR, MAGIC, &st.set);
}

/// A dot at the speed set, 100 us: 1.2 s / words a minute.
fn dot(st: &S) -> u32 {
    12_000 / st.set[WPM] as u32
}

// --- the tone --------------------------------------------------------------------

/// The tone generator on the speaker path, silent until `tone` (as the
/// firmware's beeps: register 0x30 without any transmitter bit).
#[inline(never)]
fn loud(api: &Api, st: &mut S) {
    if st.sound {
        return;
    }
    st.sound = true;
    wr(0x30, 0);
    wr(0x30, 0x0302);
    wr(0x71, 0);
    wr(0x70, 0x8000 | 60 << 8);
    // Marks the audio as in use: no key beep cuts in, and the LED follows.
    (api.set_af_out)(true);
    wr(0x47, 0x6040 | 0x0300);
    wr(0x48, 0xB800 | 10 << 4 | 2);
}

#[inline(never)]
fn quiet(api: &Api, st: &mut S) {
    if st.sound {
        st.sound = false;
        wr(0x71, 0);
        (api.set_af_out)(false);
        wr(0x70, 0);
        wr(0x30, 0);
    }
    st.mark = false;
    st.playing = false;
    st.sending = Pad::None;
    st.next = Pad::None;
    st.down = false;
}

fn tone(st: &mut S, on: bool) {
    wr(0x71, if on { tone_word(st.set[TONE] as u32 * 10) } else { 0 });
    st.mark = on;
    st.t_sound = now();
}

// --- playing ---------------------------------------------------------------------

#[inline(never)]
fn new_group(st: &mut S) {
    st.n = st.set[LEN] as usize;
    // When the key was pressed is chance enough.
    st.rnd = (st.rnd ^ now()).wrapping_mul(0x9E37_79B1) | 1;
    for i in 0..st.n {
        // xorshift32
        st.rnd ^= st.rnd << 13;
        st.rnd ^= st.rnd >> 17;
        st.rnd ^= st.rnd << 5;
        st.group[i] = ((st.rnd >> 8) % st.set[SET] as u32) as u8;
    }
}

#[inline(never)]
fn play(api: &Api, st: &mut S) {
    st.shown = false;
    st.len = 0;
    st.code = 1;
    st.spaced = true;
    st.dirty = true;
    quiet(api, st);
    loud(api, st);
    st.playing = true;
    st.at = 0;
    st.left = 0;
    st.edge = now() + LEAD;
    letter(st);
}

fn letter(st: &mut S) {
    let m = MORSE[st.group[st.at] as usize];
    st.left = 7 - m.leading_zeros() as u8;
    st.bits = m;
}

/// The playing's next edge has come.
#[inline(never)]
fn play_edge(st: &mut S) {
    let d = dot(st);
    if !st.mark {
        if st.at == st.n {
            st.playing = false;
            st.dirty = true;
            return;
        }
        st.left -= 1;
        tone(st, true);
        st.edge += if st.bits >> st.left & 1 != 0 { 3 * d } else { d };
        return;
    }
    tone(st, false);
    if st.left > 0 {
        st.edge += d;
        return;
    }
    st.at += 1;
    // Three dots between letters, or stretched.
    st.edge += 3 * d * st.set[GAP] as u32 / 4;
    if st.at < st.n {
        letter(st);
    }
}

// --- keying ----------------------------------------------------------------------

/// The side keys, read from their pins as the keypad scan does (no keypad
/// column is driven between scans): Side 1 PB6, Side 2 PA15, low when held.
fn paddle() -> (bool, bool) {
    unsafe {
        let a = core::ptr::read_volatile(0x4800_0010 as *const u32);
        let b = core::ptr::read_volatile(0x4800_0410 as *const u32);
        (b & (1 << 6) == 0, a & (1 << 15) == 0)
    }
}

fn element(st: &mut S, dash: bool) {
    if st.code < 0x200 {
        st.code = st.code << 1 | dash as u16;
    }
    st.dirty = true;
}

#[inline(never)]
fn keyed(api: &Api, st: &mut S, t: u32) {
    // The straight key.
    let ptt = ptt_down();
    if ptt != st.down && t.wrapping_sub(st.t_down.max(st.t_up)) >= 80 && st.sending == Pad::None {
        st.down = ptt;
        if ptt {
            loud(api, st);
            tone(st, true);
            st.t_down = t;
        } else {
            tone(st, false);
            let len = t.wrapping_sub(st.t_down);
            st.t_up = t;
            // Dot or dash by the sender's own dot, which this follows.
            let dash = len >= 2 * st.unit;
            let own = if dash { len / 3 } else { len };
            st.unit = ((3 * st.unit + own) / 4).clamp(200, 4_000);
            element(st, dash);
        }
    }
    if st.down {
        return;
    }
    // The paddle.
    let (dots, dashes) = paddle();
    if st.sending == Pad::None {
        let want = if st.next != Pad::None {
            st.next
        } else if dots {
            Pad::Dot
        } else if dashes {
            Pad::Dash
        } else {
            return;
        };
        st.next = Pad::None;
        st.sending = want;
        st.unit = dot(st);
        loud(api, st);
        tone(st, true);
        st.edge = t + st.unit * if want == Pad::Dash { 3 } else { 1 };
        return;
    }
    // The other side pressed during an element comes next.
    if st.sending == Pad::Dot && dashes {
        st.next = Pad::Dash;
    } else if st.sending == Pad::Dash && dots {
        st.next = Pad::Dot;
    }
    if (t.wrapping_sub(st.edge) as i32) < 0 {
        return;
    }
    if st.mark {
        tone(st, false);
        element(st, st.sending == Pad::Dash);
        st.t_up = t;
        st.edge += st.unit;
    } else {
        st.sending = Pad::None;
    }
}

/// The silence after a letter, or a word.
#[inline(never)]
fn decode(st: &mut S, t: u32) {
    if st.mark || st.sending != Pad::None {
        return;
    }
    let gap = t.wrapping_sub(st.t_up);
    if st.code > 1 {
        if gap >= st.unit * 9 / 4 {
            let c = MORSE.iter().position(|&m| m as u16 == st.code).map_or(b'*', |i| KOCH[i]);
            st.code = 1;
            st.spaced = false;
            letter_in(st, c);
        }
    } else if !st.spaced && gap >= st.unit * 6 {
        st.spaced = true;
        if st.set[MODE] == SEND {
            letter_in(st, b' ');
        }
    }
}

#[inline(never)]
fn letter_in(st: &mut S, c: u8) {
    st.dirty = true;
    if st.set[MODE] == ECHO {
        if st.n == 0 || st.shown {
            return;
        }
        st.text[st.len] = c;
        st.len += 1;
        if st.len == st.n {
            // All there: compared.
            st.shown = true;
            st.of += st.n as u16;
            for i in 0..st.n {
                st.right += (st.text[i] == KOCH[st.group[i] as usize]) as u16;
            }
        }
        return;
    }
    if st.len == TEXT {
        // Two lines: the lower one moves up.
        for i in 0..LINE {
            st.text[i] = st.text[i + LINE];
        }
        st.len = LINE;
    }
    if c != b' ' || st.len % LINE != 0 {
        st.text[st.len] = c;
        st.len += 1;
    }
}

#[inline(never)]
fn tick(api: &Api) {
    let st = s();
    st.note.tick();
    let start = now();
    loop {
        let t = now();
        if st.playing {
            if t.wrapping_sub(st.edge) as i32 >= 0 {
                play_edge(st);
            }
        } else if st.set[MODE] != LISTEN {
            keyed(api, st, t);
            decode(st, t);
        }
        let timed = st.playing || st.sending != Pad::None;
        if !timed && !st.down && st.code == 1 {
            break;
        }
        // Back to the main loop when nothing is due soon: it has the keys
        // and the power switch to look after.
        let spent = now().wrapping_sub(start);
        if spent >= if timed { 0 } else { 600 } && !(timed && (st.edge.wrapping_sub(now()) as i32) < FREE)
            || spent >= 8_000
        {
            break;
        }
        ms(1);
    }
    if st.sound && !st.playing && !st.mark && st.sending == Pad::None && now().wrapping_sub(st.t_sound) >= TAIL {
        quiet(api, st);
    }
}

// --- keys ------------------------------------------------------------------------

#[inline(never)]
fn key(api: &Api, id: u8) -> AppResult {
    let st = s();
    let mode = st.set[MODE];
    match id {
        K_EXIT => {
            if !st.playing {
                leave(api);
                return AppResult::Exit;
            }
            quiet(api, st);
        }
        0 => {
            quiet(api, st);
            st.set[MODE] = (mode + 1) % 3;
            st.n = 0;
            st.len = 0;
            st.code = 1;
            st.spaced = true;
            st.shown = false;
            st.right = 0;
            st.of = 0;
            st.full = true;
        }
        1..=5 => st.sel = id as usize - 1,
        K_UP | K_DOWN => {
            let (lo, hi, by, _) = LIMITS[st.sel];
            let v = st.set[st.sel];
            st.set[st.sel] = if id == K_UP { (v + by).min(hi) } else { v.saturating_sub(by).max(lo) };
            if st.sel == WPM {
                st.unit = dot(st);
            }
        }
        K_MENU if mode == SEND => {
            st.len = 0;
            st.code = 1;
            st.spaced = true;
        }
        K_MENU => {
            new_group(st);
            play(api, st);
        }
        K_HASH if mode != SEND && st.n > 0 && !(mode == ECHO && st.shown) => play(api, st),
        K_STAR if mode != SEND && st.n > 0 => {
            quiet(api, st);
            st.shown = true;
        }
        _ => return AppResult::Continue,
    }
    st.dirty = true;
    AppResult::Continue
}

// --- drawing ---------------------------------------------------------------------

static mut SHOWN: Shown<{ 6 + 2 * LINE + 5 }> = Shown::new();
const CELLS: usize = 6;
const TILES: usize = CELLS + 2 * LINE;

/// One big letter, only when it changes.
fn cell(sh: &mut Shown<{ TILES + 5 }>, api: &Api, i: usize, c: u8, col: u16) {
    let x = 3 + (i % LINE) as i16 * 9;
    let y = 15 + (i / LINE) as i16 * 20;
    sh.line(api, CELLS + i, x, x + 9, x, y, &[c], col, BLACK, F9);
}

#[inline(never)]
fn draw(api: &Api) {
    let st = s();
    let sh = unsafe { &mut *core::ptr::addr_of_mut!(SHOWN) };
    let mode = st.set[MODE];
    if st.full {
        st.full = false;
        st.dirty = true;
        st.note.dirty = true;
        page(b"CW trainer");
        sh.clear();
    }
    st.note.draw(match mode {
        LISTEN => b"MENU new|# again|* answer|1-5 pick|^v set|0 mode",
        SEND => b"PTT key|SIDE paddle|MENU clear|1-5 pick|^v|0 mode",
        _ => b"MENU new|# again|* answer|PTT key|1-5 ^v set|0 mode",
    });
    if !st.dirty {
        return;
    }
    st.dirty = false;
    let m = MODES[mode as usize];
    sh.line(api, 0, 100, W - 3, W - 3 - m.len() as i16 * 6, 0, m, CYAN, BLACK, F6);

    // The big letters: what was played, and under it what was keyed.
    for i in 0..2 * LINE {
        let (mut c, mut col) = (b' ', WHITE);
        if mode == SEND {
            if i < st.len {
                c = st.text[i];
            }
        } else if i < st.n {
            c = if st.shown { KOCH[st.group[i] as usize] } else { b'?' };
            col = if st.shown { WHITE } else { DIM };
        } else if i >= LINE && i - LINE < st.len {
            let k = i - LINE;
            c = st.text[k];
            col = if !st.shown {
                WHITE
            } else if c == KOCH[st.group[k] as usize] {
                GREEN
            } else {
                RED
            };
        }
        cell(sh, api, i, c, col);
    }

    // The line below: the elements of the letter being keyed, or the state.
    let mut b = Buf::new();
    let mut col = SUB;
    if st.playing {
        b.s(b"Playing");
        col = CYAN;
    } else if st.code > 1 {
        let n = 15 - st.code.leading_zeros();
        for i in (0..n).rev() {
            b.s(if st.code >> i & 1 != 0 { b"-" } else { b"." });
        }
        col = AMBER;
    } else if mode != SEND && st.n == 0 {
        b.s(b"MENU plays a group");
    } else if mode == ECHO && !st.shown {
        b.s(b"Now key it");
    }
    sh.line(api, 1, 3, 114, 3, 58, b.t(), col, BLACK, F6);
    let mut b = Buf::new();
    if mode == ECHO && st.of > 0 {
        b.u(st.right as u32, 1).s(b"/").u(st.of as u32, 1);
    } else if mode == SEND {
        b.u((12_000 + st.unit / 2) / st.unit, 1).s(b" wpm");
    }
    sh.line(api, 2, 114, W - 3, W - 3 - b.n as i16 * 5, 59, b.t(), SUB, BLACK, F5);

    // The newest letters of those being learned.
    let mut b = Buf::new();
    let k = st.set[SET] as usize;
    let from = k.saturating_sub(24);
    b.s(b"Learn ").s(&KOCH[from..k]);
    sh.line(api, 3, 3, W - 3, 3, 98, b.t(), SUB, BLACK, F5);

    for i in 0..5 {
        let v = st.set[i] as u32;
        let here = i == st.sel;
        let new = 1 << 31 | (here as u32) << 8 | v;
        if sh.0[TILES + i] == new {
            continue;
        }
        sh.0[TILES + i] = new;
        let x = 1 + i as i16 * 32;
        let bg = if here { SELECT } else { CARD };
        fill(x, 71, 30, 24, bg);
        if here {
            fill(x, 71, 30, 1, ACCENT);
        }
        let name: &[u8] = [&b"1wpm"[..], b"2tone", b"3gap", b"4len", b"5set"][i];
        put(x + 2, 74, &name[..1], ACCENT, bg, F5);
        put(x + 8, 74, &name[1..], SUB, bg, F5);
        let mut b = Buf::new();
        match i {
            TONE => b.u(v * 10, 1),
            GAP => b.s(b"x").u(v / 4, 1).s(if v % 4 != 0 { b".5" } else { b"" }),
            _ => b.u(v, 1),
        };
        put(x + 15 - b.n as i16 * 3, 84, b.t(), WHITE, bg, F6);
    }
}
