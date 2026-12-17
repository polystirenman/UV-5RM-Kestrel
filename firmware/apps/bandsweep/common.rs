//! Shared by BAND SWEEP's three parts: the sweep (part 1), setup (part 2)
//! and the full hit list (part 3). A part's RAM starts afresh on every
//! switch, so the settings, the hits and the ignored frequencies travel in
//! one record kept in NOR (also between uses: settings and ignored stay,
//! hits start empty). The 64-byte handoff only says what to do next.

#![allow(dead_code)]

use bf5rh_abi::Api;

pub const KIND_SINGLE: u8 = 2;
pub const KIND_LONG: u8 = 3;
pub const KIND_REPEAT: u8 = 4;
pub const KEY_ASTERISK: u8 = 10;
pub const KEY_POUND: u8 = 11;
pub const KEY_MENU: u8 = 12;
pub const KEY_EXIT: u8 = 13;
pub const KEY_UP: u8 = 14;
pub const KEY_DOWN: u8 = 15;
pub const KEY_AB: u8 = 17;
pub const KEY_SIDE1: u8 = 19;

pub const F5: u8 = 0; // 5x8
pub const F6: u8 = 1; // 6x10
/// The firmware's tall frequency digits ('-' .. '9' only).
pub const FQ: u8 = 3;

pub const BLACK: u16 = 0x0000;
pub const WHITE: u16 = 0xFFFF;
pub const GRAY: u16 = 0x8410;
pub const ACCENT: u16 = 0x249F;
pub const CYAN: u16 = 0x07FF;
pub const GREEN: u16 = 0x07E0;
pub const YELLOW: u16 = 0xFFE0;
pub const AMBER: u16 = 0xFE40;
pub const RED: u16 = 0xF800;
pub const SUB: u16 = 0x9CF3;
pub const DIM: u16 = 0x4208;
pub const HINT_BG: u16 = 0x0861;
pub const CAP: u16 = 0xBDF7;
pub const SEL: u16 = 0x21AA;

pub const W: i16 = 160;

pub const SEG_SWEEP: u8 = 0;
pub const SEG_SETUP: u8 = 1;
pub const SEG_HITS: u8 = 2;

pub const RSSI_DBM_BASE: i32 = 170;

/// `(name, low Hz, high Hz)`; the last is the typed custom range.
pub const BANDS: [(&[u8], u32, u32); 13] = [
    (b"VHF", 136_000_000, 174_000_000),
    (b"UHF", 400_000_000, 520_000_000),
    (b"AIR", 118_000_000, 137_000_000),
    (b"2M", 144_000_000, 148_000_000),
    (b"70cm", 430_000_000, 440_000_000),
    (b"Marine", 156_000_000, 163_000_000),
    (b"WX", 162_400_000, 162_550_000),
    (b"PMR446", 446_000_000, 446_200_000),
    (b"LPD433", 433_075_000, 434_775_000),
    (b"FRS", 462_550_000, 467_725_000),
    (b"220", 200_000_000, 260_000_000),
    (b"350", 300_000_000, 390_000_000),
    (b"Custom", 0, 0),
];
pub const CUSTOM: u8 = BANDS.len() as u8 - 1;

pub const STEPS_HZ: [u32; 6] = [25_000, 12_500, 10_000, 8_333, 6_250, 5_000];
pub const STEP_TEXT: [&[u8]; 6] = [b"25K", b"12.5K", b"10K", b"8.33K", b"6.25K", b"5K"];
pub const MOD_TEXT: [&[u8]; 4] = [b"Auto", b"FM", b"AM", b"USB"];
/// Listening squelch 1-9 as the signal (dBm) that opens the speaker, as
/// SCANNER's; 0 is always open. The app switches the audio itself.
pub const SQL_DBM: [i16; 9] = [-118, -112, -106, -100, -94, -88, -82, -74, -66];

/// Squelch level `sql` (1-9) as a reading (dBm + 170).
pub fn sql_raw(sql: u8) -> u16 {
    (SQL_DBM[sql as usize - 1] as i32 + RSSI_DBM_BASE) as u16
}

/// Auto listen: seconds of quiet before the sweep goes on.
pub const HANGS: [u8; 5] = [1, 3, 5, 10, 20];

pub const RX_MIN_HZ: u32 = 16_000_000;
pub const RX_MAX_HZ: u32 = 560_000_000;

pub const DWELL_MIN: u8 = 10;
pub const DWELL_MAX: u8 = 120;
pub const MARGIN_MIN: u8 = 4;
pub const MARGIN_MAX: u8 = 40;

pub const MAX_HITS: usize = 20;
pub const MAX_IGNORED: usize = 8;

/// Cfg flags.
pub const AUTO: u8 = 1;

#[derive(Clone, Copy)]
#[repr(C)]
pub struct Cfg {
    pub custom_lo: u32,
    pub custom_hi: u32,
    pub band: u8,
    pub step: u8,
    /// Time on each step before reading, 100 us units.
    pub dwell: u8,
    /// The trigger: dB over the noise floor that lists a signal.
    pub margin: u8,
    /// Listening: 0 auto (AM on airband), 1 FM, 2 AM, 3 USB.
    pub modsel: u8,
    /// Listening squelch 0-9, as the radio's (0 open).
    pub sql: u8,
    pub flags: u8,
    /// Index into HANGS.
    pub hang: u8,
}

impl Cfg {
    pub fn step_hz(&self) -> u32 {
        STEPS_HZ[self.step as usize]
    }
    pub fn range(&self) -> (u32, u32) {
        if self.band == CUSTOM {
            (self.custom_lo, self.custom_hi)
        } else {
            let b = BANDS[self.band as usize];
            (b.1, b.2)
        }
    }
    pub fn on(&self, f: u8) -> bool {
        self.flags & f != 0
    }
    fn ok(&self) -> bool {
        self.band <= CUSTOM
            && (self.step as usize) < STEPS_HZ.len()
            && (DWELL_MIN..=DWELL_MAX).contains(&self.dwell)
            && (MARGIN_MIN..=MARGIN_MAX).contains(&self.margin)
            && self.modsel < 4
            && self.sql <= 9
            && (self.hang as usize) < HANGS.len()
            && self.custom_lo >= RX_MIN_HZ
            && self.custom_hi > self.custom_lo
            && self.custom_hi <= RX_MAX_HZ
    }
}

/// A listed signal: its strongest frequency, reading (dBm + 170), the
/// passes it was heard in and the CTCSS/DCS heard while listening.
#[derive(Clone, Copy, PartialEq)]
#[repr(C)]
pub struct Hit {
    pub hz: u32,
    pub last_pass: u16,
    /// Subaudio index, -1 none.
    pub tone: i16,
    pub peak: u8,
    pub count: u8,
    pub _pad: [u8; 2],
}

pub const NO_HIT: Hit = Hit { hz: 0, last_pass: 0, tone: -1, peak: 0, count: 0, _pad: [0; 2] };

/// Kept in the free sector after SPECTRUM's.
const ADDR: u32 = 0x19_C000;
const MAGIC: [u8; 2] = *b"B1";

#[derive(Clone, Copy)]
#[repr(C)]
pub struct Rec {
    magic: [u8; 2],
    pub n_hits: u8,
    pub n_ign: u8,
    pub c: Cfg,
    /// The noise floor the hits were measured against.
    pub floor: u8,
    pub sel: u8,
    pub _pad: [u8; 2],
    pub hits: [Hit; MAX_HITS],
    pub ign: [u32; MAX_IGNORED],
}

pub const CFG0: Cfg = Cfg {
    custom_lo: 144_000_000,
    custom_hi: 148_000_000,
    band: 0,
    step: 0,
    dwell: 30,
    margin: 16,
    modsel: 0,
    sql: 3,
    flags: 0,
    hang: 1,
};

/// An empty record (built, not copied from a 300-byte constant).
pub const fn rec0() -> Rec {
    let mut r: Rec = unsafe { core::mem::zeroed() };
    r.magic = MAGIC;
    r.c = CFG0;
    r.floor = 70;
    r
}

const REC_LEN: usize = core::mem::size_of::<Rec>();

impl Rec {
    /// The record as kept (setup checks it when the app starts).
    pub fn read(api: &Api) -> Rec {
        let mut r = rec0();
        (api.nor_read)(ADDR, &mut r as *mut Rec as *mut u8, REC_LEN as u32);
        r
    }

    /// The kept record, or the defaults (squelch as the radio's) if none.
    pub fn load(api: &Api) -> Rec {
        let mut r = Rec::read(api);
        if r.magic != MAGIC || !r.c.ok() || r.n_hits as usize > MAX_HITS || r.n_ign as usize > MAX_IGNORED {
            r = rec0();
            r.c.sql = ((api.settings_get)(0) as u8).min(9);
        }
        if r.sel >= r.n_hits {
            r.sel = 0;
        }
        r
    }

    pub fn store(&self, api: &Api) {
        (api.nor_erase_sector)(ADDR);
        (api.nor_write)(ADDR, self as *const Rec as *const u8, REC_LEN as u32);
    }

    pub fn hits(&self) -> &[Hit] {
        &self.hits[..self.n_hits as usize]
    }

    /// Ignores `hz` (a birdie): kept between uses, the oldest goes first.
    pub fn ignore(&mut self, hz: u32) {
        let n = self.n_ign as usize;
        if n == MAX_IGNORED {
            for i in 1..n {
                self.ign[i - 1] = self.ign[i];
            }
            self.ign[n - 1] = hz;
        } else {
            self.ign[n] = hz;
            self.n_ign += 1;
        }
    }

    /// Drops hit `i` from the list and ignores its frequency.
    pub fn drop_hit(&mut self, i: usize) {
        let n = self.n_hits as usize;
        if i >= n {
            return;
        }
        self.ignore(self.hits[i].hz);
        for k in i..n - 1 {
            self.hits[k] = self.hits[k + 1];
        }
        self.n_hits -= 1;
        if self.sel >= self.n_hits {
            self.sel = self.n_hits.saturating_sub(1);
        }
    }
}

// --- handoff ---------------------------------------------------------------

/// What a part arriving from another does. Sweep: b'R' resume, b'L'
/// listen to the frequency that follows; nothing (a fresh start) goes to
/// setup, which readies the record and comes back with b'R'. Setup: b'U'
/// opened by the user. Hits: b'V' view, b'S' / b'A' save the picked / all.
pub fn hand_out(api: &Api, what: u8, hz: u32) {
    let mut b = [0u8; 8];
    b[0] = what;
    b[1..5].copy_from_slice(&hz.to_le_bytes());
    (api.handoff_write)(b.as_ptr(), 8);
}

pub fn hand_in(api: &Api) -> (u8, u32) {
    let mut b = [0u8; 8];
    if (api.handoff_read)(b.as_mut_ptr(), 8) != 8 {
        return (0, 0);
    }
    (b[0], u32::from_le_bytes([b[1], b[2], b[3], b[4]]))
}

/// Before leaving the app from any part: the sweep's receiver settings
/// back to normal (the firmware sends no Leave after Exit).
pub fn tidy(api: &Api) {
    (api.set_subaudio_scan_filter)(false);
    (api.set_af_out)(false);
    (api.set_agc_fix)(-1);
    (api.set_backlight_hold)(false);
}

// --- text and drawing ------------------------------------------------------

pub struct Buf {
    pub b: [u8; 28],
    pub n: usize,
}

impl Buf {
    pub fn new() -> Buf {
        Buf { b: [0; 28], n: 0 }
    }
    pub fn ch(&mut self, c: u8) {
        if self.n < self.b.len() {
            self.b[self.n] = c;
            self.n += 1;
        }
    }
    pub fn s(&mut self, text: &[u8]) {
        for &c in text {
            self.ch(c);
        }
    }
    pub fn u(&mut self, api: &Api, v: u32) {
        let mut tmp = [0u8; 12];
        let n = (api.fmt_u32)(v, tmp.as_mut_ptr()) as usize;
        self.s(&tmp[..n.min(12)]);
    }
    pub fn freq(&mut self, api: &Api, hz: u32) {
        let mut tmp = [0u8; 16];
        let n = (api.fmt_freq)(hz, tmp.as_mut_ptr()) as usize;
        self.s(&tmp[..n.min(16)]);
    }
    /// A reading (dBm + 170) as dBm.
    pub fn dbm(&mut self, api: &Api, raw: u8) {
        let d = raw as i32 - RSSI_DBM_BASE;
        if d < 0 {
            self.ch(b'-');
        }
        self.u(api, d.unsigned_abs());
        self.s(b"dBm");
    }
    /// A reading as S-units: S1-S9 at 6 dB each (S9 = -73 dBm), then S9+.
    pub fn s_units(&mut self, api: &Api, raw: u8) {
        let d = raw as i32 - RSSI_DBM_BASE;
        self.ch(b'S');
        if d > -73 {
            self.s(b"9+");
            self.u(api, (d + 73) as u32);
        } else {
            self.u(api, ((d + 127).max(6) / 6).min(9) as u32);
        }
    }
    pub fn tone(&mut self, api: &Api, tone: i16) {
        let mut t = [0u8; 12];
        let n = (api.subaudio_format)(tone as i32, t.as_mut_ptr(), 12) as usize;
        self.s(&t[..n.min(9)]);
    }
    pub fn t(&self) -> &[u8] {
        &self.b[..self.n]
    }
    pub fn w(&self, font_w: i16) -> i16 {
        self.n as i16 * font_w
    }
}

pub fn put(api: &Api, x: i16, y: i16, s: &[u8], fg: u16, bg: u16, font: u8) -> i16 {
    (api.draw_text)(x, y, s.as_ptr(), s.len() as u16, fg, bg, font) as i16
}

pub fn fill(api: &Api, x: i16, y: i16, w: i16, h: i16, c: u16) {
    (api.fill_rect)(x, y, w as u16, h as u16, c);
}

/// Title: black, the name on the left over a blue rule.
pub fn title(api: &Api, t: &[u8]) {
    fill(api, 0, 0, W, 9, BLACK);
    fill(api, 0, 9, W, 1, ACCENT);
    put(api, 3, 1, t, WHITE, BLACK, F5);
}

/// The key bar at `y` (8 px): keycaps and what they do; a note instead
/// when one is given.
pub fn hints(api: &Api, y: i16, note: &[u8], items: &[(&[u8], &[u8])]) {
    fill(api, 0, y, W, 128 - y, HINT_BG);
    if !note.is_empty() {
        put(api, 3, y + 1, note, AMBER, HINT_BG, F5);
        return;
    }
    let mut x = 2;
    for (k, t) in items {
        let kw = k.len() as i16 * 5 + 3;
        fill(api, x, y, kw, 8, CAP);
        put(api, x + 2, y, k, BLACK, CAP, F5);
        x = put(api, x + kw + 2, y, t, SUB, HINT_BG, F5) + 4;
    }
}

/// Bar colour for a reading `over` dB above the trigger: blue noise, then
/// cyan, green, yellow, red for strong signals.
pub fn strength_color(over: i32) -> u16 {
    match over {
        i32::MIN..=-1 => ACCENT,
        0..=5 => CYAN,
        6..=14 => GREEN,
        15..=24 => YELLOW,
        _ => RED,
    }
}

// --- runtime ---------------------------------------------------------------

pub static mut API_PTR: *const Api = core::ptr::null();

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

// Tiny byte-wise copy/clear in place of compiler_builtins' (about 1.2 KB).
// Volatile so LLVM doesn't turn the loops back into calls to themselves.
unsafe fn copy_bytes(d: *mut u8, s: *const u8, n: usize) {
    let mut i = 0;
    while i < n {
        core::ptr::write_volatile(d.add(i), core::ptr::read_volatile(s.add(i)));
        i += 1;
    }
}

unsafe fn set_bytes(d: *mut u8, n: usize, c: u8) {
    let mut i = 0;
    while i < n {
        core::ptr::write_volatile(d.add(i), c);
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
pub unsafe extern "C" fn __aeabi_memset(d: *mut u8, n: usize, c: i32) {
    set_bytes(d, n, c as u8)
}
#[no_mangle]
pub unsafe extern "C" fn __aeabi_memset4(d: *mut u8, n: usize, c: i32) {
    set_bytes(d, n, c as u8)
}
#[no_mangle]
pub unsafe extern "C" fn __aeabi_memclr(d: *mut u8, n: usize) {
    set_bytes(d, n, 0)
}
#[no_mangle]
pub unsafe extern "C" fn __aeabi_memclr4(d: *mut u8, n: usize) {
    set_bytes(d, n, 0)
}
