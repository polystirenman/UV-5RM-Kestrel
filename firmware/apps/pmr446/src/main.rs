#![no_std]
#![no_main]

//! PMR446: the 16 analogue PMR446 channels on one screen. Listens to one, or
//! scans them all; a bar for each channel's last level, blue once somebody
//! was heard on it. Reads the tone of what it hears, and `#` makes that the
//! channel's tone squelch.
//!
//! Receive only: this radio isn't a PMR446 set (removable antenna, too much
//! power), so the app never switches the transmitter on (`set_tx_enabled` is
//! not called, PTT stays dead).
//!
//! ^v or 1-16 channel, * scan, MENU tone, # take the heard tone, 0 squelch
//! open, EXIT. Channel and tones are kept (NOR 0x1F5000).

#[path = "../../kit.rs"]
mod kit;
#[path = "../../shown.rs"]
mod shown;

use bf5rh_abi::{Api, AppEvent, AppResult};
use kit::*;
use shown::Shown;

const CHANNELS: usize = 16;
const FIRST_HZ: u32 = 446_006_250;
const STEP_HZ: u32 = 12_500;

/// The tones PMR446 sets call 1 to 38, tenths of a hertz.
const TONES: [u16; 38] = [
    670, 719, 744, 770, 797, 825, 854, 885, 915, 948, 974, 1000, 1035, 1072, 1109, 1148, 1188, 1230, 1273,
    1318, 1365, 1413, 1462, 1514, 1567, 1622, 1679, 1738, 1799, 1862, 1928, 2035, 2107, 2181, 2257, 2336,
    2418, 2503,
];
/// The firmware's tone index: up to here CTCSS, then DCS.
const CTCSS_COUNT: i32 = 50;

const SAVE_ADDR: u32 = 0x1F_5000;
const MAGIC: [u8; 2] = *b"P4";

// Times, 100 us units.
/// On each channel while scanning: the narrow filter needs it to settle.
const DWELL: u32 = 1_050;
const LOOK: u32 = 500;
const CLOSE: u32 = 3_000;
/// The scan stays this long after somebody stops, or if nobody was there.
const STAY: u32 = 30_000;
const STAY_NOBODY: u32 = 5_000;
/// A carrier without the channel's tone: see what it has; the scan goes on.
const WRONG: u32 = 10_000;
const PASS: u32 = 25_000;
const READ_TONE: u32 = 2_000;
const LEVEL: u32 = 2_500;
const TYPE: u32 = 10_000;

struct S {
    ch: usize,
    /// Tone squelch of each channel, a firmware tone code; 0 none.
    tone: [u16; CHANNELS],
    scan: bool,
    /// Between channels: the audio off, the tone not looked at.
    stepping: bool,
    edit: bool,
    sq_off: bool,
    open: bool,
    was_open: bool,
    matched: bool,
    /// Reading an unknown tone, not checking the channel's own.
    reading: bool,
    heard: i32,
    last: i32,
    level: [u8; CHANNELS],
    active: u16,
    typed_one: bool,
    ptt: bool,
    t_step: u32,
    t_look: u32,
    t_open: u32,
    t_close: u32,
    t_level: u32,
    t_tone: u32,
    t_type: u32,
    full: bool,
    note: Note,
}

static mut ST: S = S {
    ch: 0,
    tone: [0; CHANNELS],
    scan: false,
    stepping: false,
    edit: false,
    sq_off: false,
    open: false,
    was_open: false,
    matched: false,
    reading: false,
    heard: -1,
    last: -1,
    level: [0; CHANNELS],
    active: 0,
    typed_one: false,
    ptt: false,
    t_step: 0,
    t_look: 0,
    t_open: 0,
    t_close: 0,
    t_level: 0,
    t_tone: 0,
    t_type: 0,
    full: true,
    note: Note::new(),
};

fn s() -> &'static mut S {
    unsafe { &mut *core::ptr::addr_of_mut!(ST) }
}

fn hz(ch: usize) -> u32 {
    FIRST_HZ + ch as u32 * STEP_HZ
}

#[no_mangle]
pub extern "C" fn app_entry(api: &Api, ev: AppEvent) -> AppResult {
    set_api(api);
    match ev {
        AppEvent::Enter => {
            let st = s();
            let mut b = [0u8; 1 + 2 * CHANNELS];
            if load(SAVE_ADDR, MAGIC, &mut b) && (b[0] as usize) < CHANNELS {
                st.ch = b[0] as usize;
                for (i, t) in st.tone.iter_mut().enumerate() {
                    *t = u16::from_le_bytes([b[1 + 2 * i], b[2 + 2 * i]]);
                }
            }
            tune(api, st);
            AppResult::Continue
        }
        AppEvent::Key { id, kind } if kind == SINGLE => key(api, id),
        AppEvent::Key { .. } => AppResult::Continue,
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

#[inline(never)]
fn leave(api: &Api) {
    let st = s();
    (api.set_subaudio_scan_filter)(false);
    (api.set_af_out)(false);
    let mut b = [0u8; 1 + 2 * CHANNELS];
    b[0] = st.ch as u8;
    for (i, t) in st.tone.iter().enumerate() {
        b[1 + 2 * i..3 + 2 * i].copy_from_slice(&t.to_le_bytes());
    }
    store(SAVE_ADDR, MAGIC, &b);
}

// --- the receiver ----------------------------------------------------------------

/// Listens on the channel; the firmware runs squelch, tone and speaker.
#[inline(never)]
fn tune(api: &Api, st: &mut S) {
    let tone = st.tone[st.ch];
    (api.set_modulation)(0);
    (api.set_rx_freq)(hz(st.ch));
    (api.set_bandwidth)(false);
    (api.set_subaudio_rx)(tone);
    (api.set_sql_level)(if st.sq_off { 0 } else { (api.settings_get)(0) as u8 });
    (api.enter_rx)();
    st.stepping = false;
    st.open = false;
    st.was_open = false;
    st.matched = tone == 0;
    st.reading = false;
    st.heard = -1;
    st.t_close = now();
    st.t_look = st.t_close;
}

/// The scan's next channel, quickly: only the frequency changes.
#[inline(never)]
fn step(api: &Api, st: &mut S) {
    if !st.stepping {
        (api.set_holds_rx)(false);
        (api.set_af_out)(false);
        (api.set_subaudio_scan_filter)(false);
    }
    st.stepping = true;
    st.open = false;
    st.heard = -1;
    st.ch = (st.ch + 1) % CHANNELS;
    (api.retune_rx)(hz(st.ch), false);
    st.t_step = now();
}

/// Has the chip look for whatever tone there is, from the start.
fn read_tone(api: &Api, st: &mut S) {
    (api.set_subaudio_scan_filter)(true);
    st.reading = true;
    st.last = -1;
    st.t_tone = now();
}

#[inline(never)]
fn tick(api: &Api) {
    let st = s();
    let t = now();
    st.note.tick();
    if ptt_down() != st.ptt {
        st.ptt = !st.ptt;
        if st.ptt {
            st.note.say(b"Receive only", AMBER);
        }
    }
    if st.stepping {
        if t.wrapping_sub(st.t_step) >= DWELL {
            st.level[st.ch] = level(api);
            if rd(0x0C) & 2 != 0 {
                tune(api, st);
            } else {
                step(api, st);
            }
        }
        return;
    }
    if t.wrapping_sub(st.t_look) < LOOK {
        return;
    }
    st.t_look = t;
    if t.wrapping_sub(st.t_level) >= LEVEL {
        st.t_level = t;
        st.level[st.ch] = level(api);
    }
    look(api, st, t);
    if st.scan && !st.stepping && !st.open && t.wrapping_sub(st.t_close) >= if st.was_open { STAY } else { STAY_NOBODY } {
        step(api, st);
    }
}

fn level(api: &Api) -> u8 {
    (api.read_rssi)().clamp(1, 255) as u8
}

/// The squelch and the tone, 20 times a second.
#[inline(never)]
fn look(api: &Api, st: &mut S, t: u32) {
    let status = rd(0x0C);
    let tone = st.tone[st.ch];
    if status & 2 == 0 {
        if st.open && t.wrapping_sub(st.t_close) >= CLOSE {
            st.open = false;
            if tone != 0 && st.reading {
                // Back to checking the channel's tone.
                let (heard, was) = (st.heard, st.was_open);
                tune(api, st);
                (st.heard, st.was_open) = (heard, was);
            }
        }
        return;
    }
    if !st.sq_off {
        st.t_close = t;
    }
    if !st.open {
        st.open = true;
        st.t_open = t;
        st.heard = -1;
        st.matched = tone == 0;
        if !st.sq_off {
            st.active |= 1 << st.ch;
        }
        if tone == 0 {
            st.was_open = true;
            read_tone(api, st);
        }
        return;
    }
    if tone != 0 && !st.reading {
        // CTCSS, normal DCS, inverted DCS: each has its own bit.
        let bit = if tone > 210 { 0x0400 } else if tone <= 105 { 0x4000 } else { 0x8000 };
        if status & bit != 0 {
            st.matched = true;
            st.was_open = true;
        } else if !st.matched && t.wrapping_sub(st.t_open) >= WRONG {
            (api.set_holds_rx)(false);
            (api.set_af_out)(false);
            read_tone(api, st);
        }
        return;
    }
    if st.scan && !st.matched && t.wrapping_sub(st.t_open) >= PASS {
        return step(api, st);
    }
    if st.reading && st.heard < 0 && t.wrapping_sub(st.t_tone) >= READ_TONE {
        st.t_tone = t;
        let i = (api.detect_subaudio)();
        // DCS is sure at once; a CTCSS tone when it reads the same twice.
        if i >= CTCSS_COUNT || i >= 0 && i == st.last {
            st.heard = i;
            if tone != 0 && i == (api.subaudio_index_of_code)(tone) {
                // The channel's tone after all: let it be heard.
                tune(api, st);
            }
        }
        st.last = i;
    }
}

// --- keys ------------------------------------------------------------------------

#[inline(never)]
fn pick(api: &Api, st: &mut S, ch: usize) {
    st.ch = ch;
    st.scan = false;
    st.full = true;
    tune(api, st);
}

/// The tone after (or before) `code` in the PMR446 list; both ends are "off".
fn next_tone(code: u16, up: bool) -> u16 {
    let n = TONES.len() + 1;
    let at = TONES.iter().position(|&t| t == code).map_or(0, |i| i + 1);
    let at = if up { at + 1 } else { at + n - 1 } % n;
    if at == 0 {
        0
    } else {
        TONES[at - 1]
    }
}

#[inline(never)]
fn key(api: &Api, id: u8) -> AppResult {
    let st = s();
    st.note.dirty = true;
    let one = st.typed_one && now().wrapping_sub(st.t_type) < TYPE;
    st.typed_one = false;
    if st.edit {
        match id {
            K_UP | K_DOWN => st.tone[st.ch] = next_tone(st.tone[st.ch], id == K_UP),
            0 => st.tone[st.ch] = 0,
            K_MENU | K_EXIT => st.edit = false,
            _ => return AppResult::Continue,
        }
        tune(api, st);
        return AppResult::Continue;
    }
    match id {
        K_EXIT => {
            if !st.scan {
                leave(api);
                return AppResult::Exit;
            }
            pick(api, st, st.ch);
        }
        K_STAR => {
            if st.scan {
                pick(api, st, st.ch);
            } else {
                st.sq_off = false;
                (api.set_sql_level)((api.settings_get)(0) as u8);
                st.active = 0;
                st.scan = true;
                step(api, st);
            }
        }
        // While scanning, the arrows only leave this channel.
        K_UP | K_DOWN if st.scan => step(api, st),
        K_UP => pick(api, st, (st.ch + 1) % CHANNELS),
        K_DOWN => pick(api, st, (st.ch + CHANNELS - 1) % CHANNELS),
        0..=6 if one => pick(api, st, 9 + id as usize),
        0 => {
            st.sq_off = !st.sq_off;
            pick(api, st, st.ch);
        }
        1..=9 => {
            pick(api, st, id as usize - 1);
            st.typed_one = id == 1;
            st.t_type = now();
        }
        K_MENU => {
            pick(api, st, st.ch);
            st.edit = true;
        }
        K_HASH => {
            if st.heard >= 0 {
                st.tone[st.ch] = (api.subaudio_code_of_index)(st.heard);
                pick(api, st, st.ch);
                st.note.say(b"Tone set for this channel", GREEN);
            } else {
                st.note.say(b"No tone heard yet", SUB);
            }
        }
        _ => {}
    }
    AppResult::Continue
}

// --- drawing ---------------------------------------------------------------------

const BARS: usize = 5;
static mut SHOWN: Shown<{ BARS + CHANNELS }> = Shown::new();

const TOP: i16 = 62;
const TALL: i16 = 34;

/// "08 88.5" for a tone of the PMR446 list, else as the menus write it.
fn name_tone(b: &mut Buf, index: i32) {
    let code = (gapi().subaudio_code_of_index)(index);
    if index < CTCSS_COUNT {
        if let Some(i) = TONES.iter().position(|&t| t == code) {
            b.u(i as u32 + 1, 2).s(b" ").u(code as u32 / 10, 1).s(b".").u(code as u32 % 10, 1);
            return;
        }
    }
    b.tone(index);
}

#[inline(never)]
fn draw(api: &Api) {
    let st = s();
    let sh = unsafe { &mut *core::ptr::addr_of_mut!(SHOWN) };
    if st.full {
        st.full = false;
        page(b"PMR446");
        put(4, 19, b"CH", SUB, BLACK, F6);
        sh.clear();
    }
    let (tag, col): (&[u8], u16) = if st.scan {
        (b"Scanning", CYAN)
    } else if st.sq_off {
        (b"Squelch open", AMBER)
    } else {
        (b"Receive only", DIM)
    };
    sh.line(api, 0, 60, W - 3, W - 3 - tag.len() as i16 * 5, 1, tag, col, BLACK, F5);
    let live = st.open && !st.stepping;
    let mut b = Buf::new();
    b.u(st.ch as u32 + 1, 1);
    sh.line(api, 1, 20, 48, 20, 14, b.t(), WHITE, BLACK, F9);
    let mut b = Buf::new();
    b.mhz(hz(st.ch));
    sh.line(api, 2, 70, W, 75, 15, b.t(), if live { CYAN } else { WHITE }, BLACK, FQ);

    let tone = st.tone[st.ch];
    let own = (api.subaudio_index_of_code)(tone);
    let heard = if tone != 0 && live && st.matched { own } else { st.heard };
    let mut b = Buf::new();
    b.s(b"Heard ");
    if heard >= 0 {
        name_tone(&mut b, heard);
    } else if live && !st.sq_off {
        b.s(b"...");
    } else {
        b.s(b"--");
    }
    sh.line(api, 3, 4, W, 4, 35, b.t(), if heard >= 0 { GREEN } else { SUB }, BLACK, F6);
    let mut b = Buf::new();
    b.s(b"Tone  ");
    if tone == 0 {
        b.s(b"off");
    } else {
        name_tone(&mut b, own);
    }
    if tone != 0 && live && !st.matched {
        b.s(b"  not heard");
    }
    let bg = if st.edit { SELECT } else { BLACK };
    sh.line(api, 4, 0, W, 4, 48, b.t(), if st.edit { WHITE } else { SUB }, bg, F6);

    for i in 0..CHANNELS {
        // -125 dBm is the floor, a pixel for every 2 dB.
        let v = st.level[i];
        let h = if v == 0 { 0 } else { ((v as i16 - 35) / 2).clamp(1, TALL) };
        let here = i == st.ch;
        let col = if st.active & 1 << i != 0 { ACCENT } else { QUIET };
        let new = 1 << 31 | (h as u32) << 17 | (here as u32) << 16 | col as u32;
        if sh.0[BARS + i] == new {
            continue;
        }
        sh.0[BARS + i] = new;
        let x = i as i16 * 10;
        fill(x + 1, TOP, 8, TALL - h, CARD);
        fill(x + 1, TOP + TALL - h, 8, h, if here { CYAN } else { col });
        let mut b = Buf::new();
        b.u(i as u32 + 1, 1);
        let bg = if here { ACCENT } else { BLACK };
        fill(x, TOP + TALL + 2, 10, 9, bg);
        put(x + if i < 9 { 3 } else { 0 }, TOP + TALL + 3, b.t(), if here { WHITE } else { SUB }, bg, F5);
    }
    st.note.draw(if st.edit {
        b"^v tone|0 off|MENU ok"
    } else if st.scan {
        b"* stop|^v skip|EXIT stop"
    } else {
        b"^v ch|* scan|MENU tone|0 open|# take tone|EXIT"
    });
}
