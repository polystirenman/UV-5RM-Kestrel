//! Shared by SCANNER's three parts: the scan screen, setup and the hit /
//! skip lists. Everything they share is one record in the scanner's NOR
//! sector (settings, custom bands, skipped frequencies, recent hits), so it
//! also lasts over power off. The handoff only carries "go to this hit".

#![allow(dead_code)]

use bf5rh_abi::Api;

pub const KIND_SINGLE: u8 = 2;
pub const KIND_LONG: u8 = 3;
pub const KIND_REPEAT: u8 = 4;
pub const KEY_STAR: u8 = 10;
pub const KEY_POUND: u8 = 11;
pub const KEY_MENU: u8 = 12;
pub const KEY_EXIT: u8 = 13;
pub const KEY_UP: u8 = 14;
pub const KEY_DOWN: u8 = 15;

pub const F5: u8 = 0;
pub const F6: u8 = 1;
pub const F9: u8 = 2;
/// The firmware's tall frequency digits ('-' .. '9' only; 2026-12-14 on).
pub const FQ: u8 = 3;

pub const BLACK: u16 = 0x0000;
pub const WHITE: u16 = 0xFFFF;
pub const DARK: u16 = 0x2104;
pub const ACCENT: u16 = 0x249F;
pub const CYAN: u16 = 0x069C;
pub const GREEN: u16 = 0x07E0;
pub const AMBER: u16 = 0xFE40;
pub const MAPC: u16 = 0x3D1F;
pub const SURF: u16 = 0x10A3;
pub const SUB: u16 = 0x9CF3;
pub const BAR: u16 = 0x0861;
pub const CAP: u16 = 0xBDF7;
pub const SEL: u16 = 0x21AA;
pub const DIM: u16 = 0x4208;

pub const W: i16 = 160;
pub const HINT_Y: i16 = 110;

pub const SEG_SCAN: u8 = 0;
pub const SEG_SETUP: u8 = 1;
pub const SEG_HITS: u8 = 2;

pub const RSSI_BASE: i32 = 170;
/// SQL 1..9 in dBm.
pub const SQL_DBM: [i16; 9] = [-118, -112, -106, -100, -94, -88, -82, -74, -66];
pub const HANG_S: [u8; 4] = [2, 4, 6, 10];
/// Steps as three times the step in Hz, so 8.33 kHz is exact.
pub const STEP3: [u32; 7] = [15_000, 18_750, 25_000, 30_000, 37_500, 75_000, 150_000];
pub const STEP_TXT: [&[u8]; 7] = [b"5k", b"6.25k", b"8.33k", b"10k", b"12.5k", b"25k", b"50k"];
pub const MODS: [&[u8]; 3] = [b"FM", b"AM", b"USB"];
pub const RES_TXT: [&[u8]; 3] = [b"Time", b"Carr", b"Stop"];

// Band flags: mode in bits 0-1, wide filter bit 2.
pub const WIDE: u8 = 4;
pub const AM: u8 = 1;

/// Name, start and end in 10 Hz units, default step index, flags.
/// EU-centred, within the 16-560 MHz the radio hears.
pub struct Band {
    pub name: &'static [u8],
    lo: u32,
    hi: u32,
    pub step: u8,
    pub fl: u8,
}

const fn b(name: &'static [u8], lo: u32, hi: u32, step: u8, fl: u8) -> Band {
    Band { name, lo, hi, step, fl }
}

pub const BANDS: [Band; 29] = [
    b(b"2m ham", 14_400_000, 14_600_000, 4, 0),
    b(b"2m rpt out", 14_560_000, 14_578_750, 4, 0),
    b(b"2m sat", 14_580_000, 14_600_000, 0, 0),
    b(b"70cm ham", 43_000_000, 44_000_000, 4, 0),
    b(b"70cm rpt out", 43_865_000, 43_942_500, 5, 0),
    b(b"Ham sat 70cm", 43_500_000, 43_800_000, 0, 0),
    b(b"PMR 446", 44_600_625, 44_619_375, 4, 0),
    b(b"LPD 433", 43_307_500, 43_477_500, 5, 0),
    b(b"Air 25k", 11_800_000, 13_697_500, 5, AM),
    b(b"Air 8.33k", 11_800_000, 13_699_000, 2, AM),
    b(b"Air VFR", 11_800_000, 12_650_000, 5, AM),
    b(b"Air mil", 22_500_000, 37_997_500, 5, AM),
    b(b"Marine", 15_600_000, 16_202_500, 5, WIDE),
    b(b"WX sat 137", 13_700_000, 13_800_000, 4, WIDE),
    b(b"VHF biz", 14_600_000, 15_600_000, 4, 0),
    b(b"Freenet", 14_902_500, 14_911_250, 4, 0),
    b(b"VHF work", 16_202_500, 17_400_000, 4, 0),
    b(b"Sonde 400", 40_015_000, 40_599_000, 3, 0),
    b(b"UHF gov", 40_610_000, 42_998_750, 4, 0),
    b(b"UHF work", 44_000_000, 46_000_000, 4, 0),
    b(b"UHF biz", 46_000_000, 47_000_000, 4, 0),
    b(b"UHF hi", 47_000_000, 56_000_000, 5, WIDE),
    b(b"Satcom", 24_300_000, 27_000_000, 5, WIDE),
    b(b"VHF LOW", 6_600_000, 8_748_750, 4, 0),
    b(b"4m ham", 7_000_000, 7_050_000, 4, 0),
    b(b"6m FM", 5_141_000, 5_199_000, 3, 0),
    b(b"10m FM", 2_911_000, 2_969_000, 3, 0),
    b(b"CB 40 ch", 2_696_500, 2_740_500, 3, AM),
    b(b"CB DE 41-80", 2_656_500, 2_695_500, 3, 0),
];
/// After the fixed bands: RANGE (the radio's custom range, `# 5` = A..B),
/// then the user's own bands MY 1..4 typed in setup.
pub const RANGE: u8 = BANDS.len() as u8;
pub const NMY: usize = 4;
pub const MY0: u8 = RANGE + 1;
pub const NBANDS: u8 = MY0 + NMY as u8;

pub const NLOCK: usize = 16;
pub const NLOG: usize = 12;

#[derive(Clone, Copy)]
#[repr(C)]
pub struct Hit {
    pub hz: u32,
    /// The radio clock (seconds since 2000, UTC) when last heard.
    pub t: u32,
    pub cnt: u16,
    pub band: u8,
    /// The strongest reading heard there, dBm + 160 (0: not measured).
    pub lvl: u8,
}

/// The scanner's record in NOR.
#[derive(Clone, Copy)]
#[repr(C)]
pub struct Rec {
    magic: [u8; 2],
    pub band: u8,
    pub sql: u8,
    pub res: u8,
    pub hang: u8,
    pub step: u8,
    pub mode: u8,
    pub wide: u8,
    pub nlock: u8,
    pub lock_at: u8,
    pub nlog: u8,
    /// Where the scan was, to carry on from there.
    pub hz: u32,
    /// MY 1..4: start and stop in Hz, 0 when not set.
    pub my: [(u32, u32); NMY],
    pub locks: [u32; NLOCK],
    pub log: [Hit; NLOG],
}

pub const REC0: Rec = Rec {
    magic: *b"C3",
    band: 0,
    sql: 3,
    res: 0,
    hang: 1,
    step: 4,
    mode: 0,
    wide: 0,
    nlock: 0,
    lock_at: 0,
    nlog: 0,
    hz: 0,
    my: [(0, 0); NMY],
    locks: [0; NLOCK],
    log: [Hit { hz: 0, t: 0, cnt: 0, band: 0, lvl: 0 }; NLOG],
};

const REC_LEN: usize = core::mem::size_of::<Rec>();
const ADDR: u32 = 0x1F_0000;

impl Rec {
    pub fn load(api: &Api) -> Rec {
        let mut r = REC0;
        (api.nor_read)(ADDR, &mut r as *mut Rec as *mut u8, REC_LEN as u32);
        let ok = &r.magic == b"C3"
            && r.band < NBANDS
            && r.sql < 9
            && r.res < 3
            && r.hang < 4
            && (r.step as usize) < STEP3.len()
            && r.mode < 3
            && r.wide < 2
            && (r.nlock as usize) <= NLOCK
            && (r.lock_at as usize) < NLOCK
            && (r.nlog as usize) <= NLOG;
        if ok { r } else { REC0 }
    }

    pub fn store(&self, api: &Api) {
        (api.nor_erase_sector)(ADDR);
        (api.nor_write)(ADDR, self as *const Rec as *const u8, REC_LEN as u32);
    }

    pub fn th(&self) -> i32 {
        SQL_DBM[self.sql as usize] as i32
    }

    /// Band `i`'s range in Hz (RANGE: the custom range, else A..B). An empty
    /// range (also an unset MY band) falls back to 2 MHz around the VFO.
    pub fn range(&self, api: &Api, i: u8) -> (u32, u32) {
        let (lo, hi) = if (i as usize) < BANDS.len() {
            let bd = &BANDS[i as usize];
            (bd.lo * 10, bd.hi * 10)
        } else if i == RANGE {
            // The custom range when on, else between the A and B frequencies.
            let (lo, hi) = ((api.settings_get)(9), (api.settings_get)(10));
            if hi > lo {
                (lo, hi)
            } else {
                let (a, b) = ((api.settings_get)(12), (api.settings_get)(13));
                (a.min(b), a.max(b))
            }
        } else {
            self.my[(i - MY0) as usize]
        };
        if hi > lo {
            return (lo, hi);
        }
        let c = (api.get_master_freq)();
        (c - 1_000_000, c + 1_000_000)
    }

    /// Picks band `i` with its own step, mode and filter.
    pub fn set_band(&mut self, i: u8) {
        self.band = i;
        let (step, fl) = if (i as usize) < BANDS.len() {
            (BANDS[i as usize].step, BANDS[i as usize].fl)
        } else {
            (4, 0)
        };
        self.step = step;
        self.mode = fl & 3;
        self.wide = (fl & WIDE != 0) as u8;
    }

    pub fn locked(&self, hz: u32) -> bool {
        self.locks[..self.nlock as usize].contains(&hz)
    }

    /// Skips `hz` from now on (16 kept, the oldest goes).
    pub fn lock(&mut self, hz: u32) {
        if self.locked(hz) {
            return;
        }
        self.locks[self.lock_at as usize] = hz;
        self.lock_at = (self.lock_at + 1) % NLOCK as u8;
        if (self.nlock as usize) < NLOCK {
            self.nlock += 1;
        }
    }

    pub fn unlock(&mut self, i: usize) {
        let n = self.nlock as usize;
        if i < n {
            self.locks[i] = self.locks[n - 1];
            self.nlock -= 1;
            self.lock_at = self.nlock % NLOCK as u8;
        }
    }

    /// A hit on `hz`: to the top of the list (counted if already there).
    pub fn log_hit(&mut self, hz: u32, t: u32, dbm: i32) {
        let n = self.nlog as usize;
        let mut i = 0;
        while i < n && self.log[i].hz != hz {
            i += 1;
        }
        let mut h = if i < n {
            self.log[i]
        } else {
            if n < NLOG {
                self.nlog += 1;
            }
            i = self.nlog as usize - 1;
            Hit { hz, t, cnt: 0, band: self.band, lvl: 0 }
        };
        h.t = t;
        h.lvl = h.lvl.max((dbm + 160).clamp(1, 255) as u8);
        h.cnt = h.cnt.saturating_add(1);
        while i > 0 {
            self.log[i] = self.log[i - 1];
            i -= 1;
        }
        self.log[0] = h;
    }

    /// The newest hit got stronger while it was heard.
    pub fn hit_level(&mut self, hz: u32, dbm: i32) {
        let h = &mut self.log[0];
        if self.nlog > 0 && h.hz == hz {
            h.lvl = h.lvl.max((dbm + 160).clamp(1, 255) as u8);
        }
    }
}

/// A band's name: "MY 2" for the user's own.
pub fn band_name(b: &mut Buf, i: u8) {
    if (i as usize) < BANDS.len() {
        b.s(BANDS[i as usize].name);
    } else if i == RANGE {
        b.s(b"Range");
    } else {
        b.s(b"My ");
        b.ch(b'1' + i - MY0);
    }
}

/// Handoff "go to this hit and hold": b'G', band, frequency.
pub fn hand_go(api: &Api, band: u8, hz: u32) {
    let h = hz.to_le_bytes();
    let b = [b'G', band, h[0], h[1], h[2], h[3]];
    (api.handoff_write)(b.as_ptr(), 6);
}

pub fn take_go(api: &Api) -> Option<(u8, u32)> {
    let mut b = [0u8; 6];
    if (api.handoff_read)(b.as_mut_ptr(), 6) != 6 || b[0] != b'G' || b[1] >= NBANDS {
        return None;
    }
    (api.handoff_write)(b.as_ptr(), 0);
    Some((b[1], u32::from_le_bytes([b[2], b[3], b[4], b[5]])))
}

/// Saves `hz` to the first free channel, with the mode, low power, TX
/// locked and in the scan list, named "SC" + frequency.
pub fn save_channel(api: &Api, hz: u32, mode: u8) -> &'static [u8] {
    let mut buf = [0u8; 32];
    let mut n = 0u16;
    while (api.chan_read)(n, buf.as_mut_ptr(), 32) {
        n += 1;
        if n == 1000 {
            return b"No free channel";
        }
    }
    let mut name = Buf::new();
    name.s(b"SC");
    name.freq(api, hz);
    let mut d = hz / 10;
    for i in 0..32 {
        buf[i] = match i {
            0..=3 => {
                let v = d % 100;
                d /= 100;
                ((v / 10) << 4 | v % 10) as u8
            }
            4..=7 => buf[i - 4],
            14 => 1,
            15 => 0x84,
            19 => mode + 1,
            20..=31 if i - 20 < name.n => name.b[i - 20],
            _ => 0,
        };
    }
    (api.chan_write)(n, buf.as_ptr(), 32);
    b"Saved to a channel"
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
        if self.n < 24 {
            self.b[self.n] = c;
            self.n += 1;
        }
    }
    pub fn s(&mut self, t: &[u8]) {
        for &c in t {
            self.ch(c);
        }
    }
    pub fn u(&mut self, api: &Api, v: u32) {
        let mut tmp = [0u8; 12];
        let n = (api.fmt_u32)(v, tmp.as_mut_ptr()) as usize;
        self.s(&tmp[..n.min(12)]);
    }
    pub fn u2(&mut self, v: u32) {
        self.ch(b'0' + (v / 10 % 10) as u8);
        self.ch(b'0' + (v % 10) as u8);
    }
    pub fn i(&mut self, api: &Api, v: i32) {
        if v < 0 {
            self.ch(b'-');
        }
        self.u(api, v.unsigned_abs());
    }
    pub fn freq(&mut self, api: &Api, hz: u32) {
        let mut tmp = [0u8; 16];
        let n = (api.fmt_freq)(hz, tmp.as_mut_ptr()) as usize;
        self.s(&tmp[..n.min(16)]);
    }
    /// MHz with three decimals: "144.000".
    pub fn mhz(&mut self, api: &Api, hz: u32) {
        self.u(api, hz / 1_000_000);
        self.ch(b'.');
        let k = hz / 1000 % 1000;
        self.ch(b'0' + (k / 100) as u8);
        self.u2(k);
    }
    pub fn t(&self) -> &[u8] {
        &self.b[..self.n]
    }
    pub fn w(&self, cw: i16) -> i16 {
        self.n as i16 * cw
    }
}

pub fn put(api: &Api, x: i16, y: i16, t: &[u8], fg: u16, bg: u16, f: u8) -> i16 {
    (api.draw_text)(x, y, t.as_ptr(), t.len() as u16, fg, bg, f) as i16
}

/// Right-aligned text ending at `x`.
pub fn put_r(api: &Api, x: i16, y: i16, t: &[u8], fg: u16, bg: u16, f: u8) {
    // The firmware's cells: 5 wide (F5), 6 wide (F6).
    let w = if f == F5 { 5 } else { 6 };
    put(api, x - t.len() as i16 * w, y, t, fg, bg, f);
}

pub fn fill(api: &Api, x: i16, y: i16, w: i16, h: i16, c: u16) {
    (api.fill_rect)(x, y, w as u16, h as u16, c);
}

/// What the lines on screen show now, so that only changes are painted.
/// Wiping an area and drawing it again is seen as flicker: `line` paints
/// text with its background straight over the old, and nothing at all if it
/// is the same.
pub struct Shown<const N: usize>(pub [u32; N]);

impl<const N: usize> Shown<N> {
    #[inline(never)]
    /// Text number `id` in the strip `x0`..`x1`, starting at `x`.
    pub fn line(&mut self, api: &Api, id: usize, x0: i16, x1: i16, x: i16, y: i16, t: &[u8], fg: u16, bg: u16, f: u8) {
        let mut h = (fg as u32) << 16 | x as u32;
        for &c in t {
            h = (h ^ c as u32).wrapping_mul(0x0100_0193);
        }
        // 0 is "nothing shown yet".
        h |= 1;
        if self.0[id] == h {
            return;
        }
        self.0[id] = h;
        let hgt = if f == FQ { 15 } else { 8 };
        fill(api, x0, y, (x - x0).max(0), hgt, bg);
        let end = put(api, x, y, t, fg, bg, f);
        fill(api, end, y, (x1 - end).max(0), hgt, bg);
    }

    pub fn clear(&mut self) {
        for h in self.0.iter_mut() {
            unsafe { core::ptr::write_volatile(h, 0) };
        }
    }
}

/// Title strip with the blue rule.
pub fn title(api: &Api, t: &[u8]) {
    fill(api, 0, 0, W, 10, BLACK);
    fill(api, 0, 10, W, 1, ACCENT);
    put(api, 3, 0, t, WHITE, BLACK, F6);
}

/// The hint bar: keycaps and what they do (two lines if needed); a note
/// replaces it.
pub fn hints(api: &Api, note: &[u8], items: &[(&[u8], &[u8])]) {
    fill(api, 0, HINT_Y, W, 128 - HINT_Y, BAR);
    if !note.is_empty() {
        put(api, 4, HINT_Y + 5, note, WHITE, BAR, F6);
        return;
    }
    let (mut x, mut y) = (2, HINT_Y + 1);
    for (k, t) in items {
        let kw = k.len() as i16 * 5 + 3;
        let tw = t.len() as i16 * 5 + 5;
        if x + kw + tw > W {
            x = 2;
            y += 9;
        }
        fill(api, x, y, kw, 8, CAP);
        put(api, x + 2, y, k, BLACK, CAP, F5);
        x = put(api, x + kw + 2, y, t, SUB, BAR, F5) + 4;
    }
}

/// A list row: selection highlight, label left, value right.
pub fn row(api: &Api, y: i16, h: i16, on: bool, label: &[u8], lc: u16, value: &[u8], vc: u16) {
    let bg = if on { SEL } else { BLACK };
    fill(api, 0, y, W, h, bg);
    if on {
        fill(api, 0, y, 2, h, ACCENT);
    }
    let ty = y + (h - 8) / 2;
    put(api, 5, ty, label, lc, bg, F6);
    put_r(api, 156, ty, value, vc, bg, F6);
}

// --- runtime ---------------------------------------------------------------

pub static mut API_PTR: *const Api = core::ptr::null();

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
