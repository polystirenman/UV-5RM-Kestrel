//! Shared by SPECTRUM's three parts: the live sweep, setup and the peak
//! list. The settings travel between parts in the 64-byte handoff buffer
//! (with the sweep's strongest peaks) and are kept in NOR between uses.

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
pub const KEY_SIDE1: u8 = 19;

pub const F5: u8 = 0; // 5x8
pub const F6: u8 = 1; // 6x10
pub const F9: u8 = 2; // 9x18
/// The firmware's tall frequency digits ('-' .. '9' only; 2026-12-14 on).
pub const FQ: u8 = 3;

pub const BLACK: u16 = 0x0000;
pub const WHITE: u16 = 0xFFFF;
pub const GRAY: u16 = 0x8410;
pub const ACCENT: u16 = 0x249F;
pub const CYAN: u16 = 0x069C;
pub const GREEN: u16 = 0x07E0;
pub const AMBER: u16 = 0xFE40;
pub const SUB: u16 = 0x9CF3;
pub const DIM: u16 = 0x4208;
pub const HINT_BG: u16 = 0x0861;
pub const CAP: u16 = 0xBDF7;
pub const SEL: u16 = 0x21AA;

pub const W: i16 = 160;
pub const HINT_Y: i16 = 117;

pub const SEG_SWEEP: u8 = 0;
pub const SEG_SETUP: u8 = 1;
pub const SEG_PEAKS: u8 = 2;

pub const RSSI_DBM_BASE: i32 = 170;
pub const SQL_MIN: i16 = -130;
pub const SQL_MAX: i16 = -40;
pub const MAX_STEPS: u32 = 4096;
pub const STEPS_HZ: [u32; 15] = [
    1_000, 2_500, 5_000, 6_250, 8_330, 10_000, 12_500, 20_000, 25_000, 50_000, 100_000, 200_000, 250_000,
    500_000, 1_000_000,
];
pub const MODS: [&[u8]; 3] = [b"FM", b"AM", b"USB"];

// Cfg flags.
pub const WF: u8 = 1;
pub const LISTEN: u8 = 2;
pub const HOLD: u8 = 4;
pub const AUTO: u8 = 8;
pub const AVG: u8 = 16;
pub const GRIDF: u8 = 32;

/// Laid out as kept in NOR and in the handoff (16 bytes, no padding).
#[derive(Clone, Copy)]
#[repr(C)]
pub struct Cfg {
    pub start_hz: u32,
    pub stop_hz: u32,
    pub sql_dbm: i16,
    pub step: u8,
    pub modulation: u8,
    pub bw_wide: u8,
    pub flags: u8,
    pub _pad: [u8; 2],
}


impl Cfg {
    pub fn on(&self, f: u8) -> bool {
        self.flags & f != 0
    }
    pub fn toggle(&mut self, f: u8) {
        self.flags ^= f;
    }
    pub fn step_hz(&self) -> u32 {
        STEPS_HZ[self.step as usize]
    }
    /// Steps measured across the range.
    pub fn steps(&self) -> u32 {
        (self.stop_hz - self.start_hz) / self.step_hz() + 1
    }
    /// Stop above start, and no more than MAX_STEPS steps (the step is
    /// raised if needed).
    pub fn fit(&mut self) {
        if self.step as usize >= STEPS_HZ.len() {
            self.step = 8;
        }
        if self.stop_hz <= self.start_hz {
            self.stop_hz = self.start_hz + 64 * self.step_hz();
        }
        while (self.step as usize) < STEPS_HZ.len() - 1 && self.steps() > MAX_STEPS {
            self.step += 1;
        }
    }
    fn pack(&self, b: &mut [u8]) {
        unsafe { core::ptr::write_unaligned(b.as_mut_ptr() as *mut Cfg, *self) }
    }
    fn ok(&self) -> bool {
        (self.step as usize) < STEPS_HZ.len()
            && self.modulation < 3
            && self.bw_wide < 2
            && (SQL_MIN..=SQL_MAX).contains(&self.sql_dbm)
            && self.start_hz >= 10_000_000
            && self.stop_hz > self.start_hz
            && self.stop_hz < 1_300_000_000
    }
    fn unpack(b: &[u8]) -> Option<Cfg> {
        let c = unsafe { core::ptr::read_unaligned(b.as_ptr() as *const Cfg) };
        c.ok().then_some(c)
    }
}

/// A peak from the last sweep: frequency and raw reading (dBm + 170).
pub const MAX_PEAKS: usize = 9;
pub type Peak = (u32, u8);

/// Handoff: b'S', the settings, the number of peaks, then the peaks.
pub fn hand_out(api: &Api, c: &Cfg, peaks: &[Peak]) {
    let mut b = [0u8; 64];
    b[0] = b'S';
    c.pack(&mut b[1..]);
    let n = peaks.len().min(MAX_PEAKS);
    b[17] = n as u8;
    for (i, &(hz, r)) in peaks[..n].iter().enumerate() {
        b[18 + i * 5..22 + i * 5].copy_from_slice(&hz.to_le_bytes());
        b[22 + i * 5] = r;
    }
    (api.handoff_write)(b.as_ptr(), 64);
}

/// What the part before left: the settings and its peaks.
pub fn hand_in(api: &Api, peaks: &mut [Peak; MAX_PEAKS]) -> Option<(Cfg, usize)> {
    let mut b = [0u8; 64];
    if (api.handoff_read)(b.as_mut_ptr(), 64) != 64 || b[0] != b'S' {
        return None;
    }
    let c = Cfg::unpack(&b[1..])?;
    let n = (b[17] as usize).min(MAX_PEAKS);
    for (i, p) in peaks[..n].iter_mut().enumerate() {
        let o = 18 + i * 5;
        *p = (u32::from_le_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]]), b[o + 4]);
    }
    Some((c, n))
}

/// Handoff back to the sweep: b'H', the settings, the hidden frequencies.
pub fn hand_out_hid(api: &Api, c: &Cfg, sv: &Saved) {
    let mut b = [0u8; 64];
    b[0] = b'H';
    c.pack(&mut b[1..]);
    b[17] = sv.n;
    for (i, hz) in sv.hidden().iter().enumerate() {
        b[18 + i * 4..22 + i * 4].copy_from_slice(&hz.to_le_bytes());
    }
    (api.handoff_write)(b.as_ptr(), 64);
}

pub fn hand_in_hid(api: &Api, sv: &mut Saved) -> Option<Cfg> {
    let mut b = [0u8; 64];
    if (api.handoff_read)(b.as_mut_ptr(), 64) != 64 || b[0] != b'H' {
        return None;
    }
    let n = (b[17] as usize).min(MAX_HID);
    for i in 0..n {
        let o = 18 + i * 4;
        sv.hid[i] = u32::from_le_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]]);
    }
    sv.n = n as u8;
    sv.next = (n % MAX_HID) as u8;
    Cfg::unpack(&b[1..])
}

/// Where SPECTRUM starts: last time's settings (or 64 steps around the
/// radio's frequency), sweeping the custom range when one is on (# 5 sets
/// it to A..B, # 7 opens SPECTRUM).
pub fn start_cfg(api: &Api, sv: &Saved) -> Cfg {
    let mut c = match sv.cfg() {
        Some(c) => c,
        None => {
            let mut c = SAVED0.c;
            c.flags = WF | LISTEN | GRIDF;
            c.start_hz = (api.get_master_freq)().saturating_sub(32 * STEPS_HZ[8]);
            c.stop_hz = c.start_hz + 64 * STEPS_HZ[8];
            c
        }
    };
    let (lo, hi) = ((api.settings_get)(9), (api.settings_get)(10));
    if hi > lo {
        c.start_hz = lo;
        c.stop_hz = hi;
    }
    c.fit();
    c
}

/// Kept between uses in the sector after LOCATOR's.
const SAVE_ADDR: u32 = 0x19_B000;

/// Frequencies hidden as noise (birdies), kept with the settings.
pub const MAX_HID: usize = 10;

/// What is kept in NOR: the settings and the hidden frequencies.
#[derive(Clone, Copy)]
#[repr(C)]
pub struct Saved {
    magic: [u8; 2],
    pub n: u8,
    next: u8,
    pub c: Cfg,
    pub hid: [u32; MAX_HID],
}

pub const SAVED0: Saved = Saved {
    magic: [0; 2],
    n: 0,
    next: 0,
    c: Cfg { start_hz: 0, stop_hz: 0, sql_dbm: -100, step: 8, modulation: 0, bw_wide: 1, flags: 0, _pad: [0; 2] },
    hid: [0; MAX_HID],
};

const SAVED_LEN: usize = core::mem::size_of::<Saved>();

impl Saved {
    pub fn load(api: &Api) -> Saved {
        let mut s = SAVED0;
        (api.nor_read)(SAVE_ADDR, &mut s as *mut Saved as *mut u8, SAVED_LEN as u32);
        if &s.magic != b"S2" || s.n as usize > MAX_HID || s.next as usize >= MAX_HID {
            s = SAVED0;
        }
        s
    }

    /// The settings, if any were kept.
    pub fn cfg(&self) -> Option<Cfg> {
        (&self.magic == b"S2" && self.c.ok()).then_some(self.c)
    }

    pub fn hidden(&self) -> &[u32] {
        &self.hid[..self.n as usize]
    }

    pub fn has(&self, hz: u32) -> bool {
        self.hidden().contains(&hz)
    }

    /// Hides `hz`; when the list is full the oldest goes.
    pub fn add(&mut self, hz: u32) {
        if self.has(hz) {
            return;
        }
        self.hid[self.next as usize] = hz;
        self.next = (self.next + 1) % MAX_HID as u8;
        if (self.n as usize) < MAX_HID {
            self.n += 1;
        }
    }

    pub fn remove(&mut self, hz: u32) {
        let n = self.n as usize;
        for i in 0..n {
            if self.hid[i] == hz {
                self.hid[i] = self.hid[n - 1];
                self.n -= 1;
                self.next = self.n;
                return;
            }
        }
    }

    /// Writes the record with settings `c`.
    pub fn store(&mut self, api: &Api, c: &Cfg) {
        self.magic = *b"S2";
        self.c = *c;
        (api.nor_erase_sector)(SAVE_ADDR);
        (api.nor_write)(SAVE_ADDR, self as *const Saved as *const u8, SAVED_LEN as u32);
    }
}

// --- text and drawing ------------------------------------------------------

pub struct Buf {
    pub b: [u8; 24],
    pub n: usize,
}

impl Buf {
    pub fn new() -> Buf {
        Buf { b: [0; 24], n: 0 }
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
    pub fn dbm(&mut self, api: &Api, d: i32) {
        if d < 0 {
            self.ch(b'-');
        }
        self.u(api, d.unsigned_abs());
        self.s(b"dBm");
    }
    /// S-meter: S1-S9 at 6 dB each (S9 = -73 dBm), then S9+dB.
    pub fn s_units(&mut self, api: &Api, d: i32) {
        self.ch(b'S');
        if d > -73 {
            self.s(b"9+");
            self.u(api, (d + 73) as u32);
        } else {
            self.u(api, ((d + 127).max(6) / 6).min(9) as u32);
        }
    }
    /// The step: `12.5k`, `100k`.
    pub fn step(&mut self, api: &Api, hz: u32) {
        self.u(api, hz / 1000);
        let d = hz % 1000;
        if d != 0 {
            self.ch(b'.');
            self.ch(b'0' + (d / 100) as u8);
            if d / 10 % 10 != 0 {
                self.ch(b'0' + (d / 10 % 10) as u8);
            }
        }
        self.ch(b'k');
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

/// The hint bar: keycaps and what they do, one row.
pub fn hints(api: &Api, items: &[(&[u8], &[u8])]) {
    fill(api, 0, HINT_Y, W, 128 - HINT_Y, HINT_BG);
    let mut x = 2;
    for (k, t) in items {
        let kw = k.len() as i16 * 5 + 3;
        fill(api, x, HINT_Y + 2, kw, 8, CAP);
        put(api, x + 2, HINT_Y + 2, k, BLACK, CAP, F5);
        x = put(api, x + kw + 2, HINT_Y + 2, t, SUB, HINT_BG, F5) + 4;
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
