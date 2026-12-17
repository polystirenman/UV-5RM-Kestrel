//! Shared by LOCATOR's two parts: the main screen (view) and the editor
//! (edit). Positions are kept as latitude / longitude in 1e-5 degrees (as
//! SETTINGS keeps yours); a grid square typed in is kept as its middle.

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

pub const BLACK: u16 = 0x0000;
pub const WHITE: u16 = 0xFFFF;
pub const ACCENT: u16 = 0x249F;
pub const CYAN: u16 = 0x069C;
pub const AMBER: u16 = 0xFE40;
pub const RED: u16 = 0xF8A0;
pub const SUB: u16 = 0x9CF3;
pub const DIM: u16 = 0x4208;
pub const HAIR: u16 = 0x3186;
pub const BAR: u16 = 0x0861;
pub const CAP: u16 = 0xBDF7;
pub const CARD: u16 = 0x0841;

pub const W: i16 = 160;
pub const HINT_Y: i16 = 110;

pub const SEG_VIEW: u8 = 0;
pub const SEG_EDIT: u8 = 1;

pub const NOT_SET: i32 = i32::MAX;
pub const TO: usize = 0;
pub const MY: usize = 1;

/// Kept in the free sector after SATELLITE's data (it ends at 0x199000).
const SAVE_ADDR: u32 = 0x19_A000;
const MAGIC: [u8; 2] = *b"L2";
const REC_LEN: usize = 21;

#[derive(Clone, Copy, PartialEq)]
pub struct Rec {
    /// TO, MY: (lat, lon) in 1e-5 degrees, NOT_SET if none.
    pub pos: [(i32, i32); 2],
    /// How each was typed: 4 or 6 = a grid square (shown that long), 0 =
    /// latitude / longitude (the square shown with 6 places).
    pub len: [u8; 2],
    /// MY follows SETTINGS LAT/LON.
    pub my_auto: bool,
}

pub const EMPTY: Rec = Rec { pos: [(NOT_SET, NOT_SET); 2], len: [0; 2], my_auto: true };

fn le(b: &[u8], i: usize) -> i32 {
    i32::from_le_bytes([b[i], b[i + 1], b[i + 2], b[i + 3]])
}

fn ok(lat: i32, lon: i32) -> bool {
    (-9_000_000..=9_000_000).contains(&lat) && (-18_000_000..=18_000_000).contains(&lon)
}

pub fn load(api: &Api) -> Rec {
    let mut b = [0u8; REC_LEN];
    (api.nor_read)(SAVE_ADDR, b.as_mut_ptr(), REC_LEN as u32);
    let mut r = EMPTY;
    if b[..2] == MAGIC {
        for k in 0..2 {
            let (lat, lon) = (le(&b, 2 + k * 8), le(&b, 6 + k * 8));
            if ok(lat, lon) {
                r.pos[k] = (lat, lon);
                r.len[k] = if b[19 + k] == 4 || b[19 + k] == 6 { b[19 + k] } else { 0 };
            }
        }
        r.my_auto = b[18] & 1 != 0;
    }
    r
}

pub fn store(api: &Api, r: &Rec) {
    let mut b = [0xFFu8; REC_LEN];
    b[..2].copy_from_slice(&MAGIC);
    for k in 0..2 {
        b[2 + k * 8..6 + k * 8].copy_from_slice(&r.pos[k].0.to_le_bytes());
        b[6 + k * 8..10 + k * 8].copy_from_slice(&r.pos[k].1.to_le_bytes());
        b[19 + k] = r.len[k];
    }
    b[18] = r.my_auto as u8;
    (api.nor_erase_sector)(SAVE_ADDR);
    (api.nor_write)(SAVE_ADDR, b.as_ptr(), REC_LEN as u32);
}

/// Your position from SETTINGS LAT/LON, if set.
pub fn settings_pos(api: &Api) -> (i32, i32) {
    let (lat, lon) = ((api.settings_get)(5) as i32, (api.settings_get)(6) as i32);
    if ok(lat, lon) { (lat, lon) } else { (NOT_SET, NOT_SET) }
}

/// The 6-place square around a position.
pub fn to_square(lat: i32, lon: i32) -> [u8; 6] {
    let x = (lon + 18_000_000).clamp(0, 35_999_999) as u32;
    let y = (lat + 9_000_000).clamp(0, 17_999_999) as u32;
    let (xr, yr) = (x % 2_000_000, y % 1_000_000);
    [
        b'A' + (x / 2_000_000) as u8,
        b'A' + (y / 1_000_000) as u8,
        b'0' + (xr / 200_000) as u8,
        b'0' + (yr / 100_000) as u8,
        b'A' + (xr % 200_000 * 24 / 200_000) as u8,
        b'A' + (yr % 100_000 * 24 / 100_000) as u8,
    ]
}

/// The middle of a 4- or 6-place square.
pub fn centre(l: &[u8; 6], n: usize) -> (i32, i32) {
    let mut lon = (l[0] - b'A') as i32 * 2_000_000 + (l[2] - b'0') as i32 * 200_000 - 18_000_000;
    let mut lat = (l[1] - b'A') as i32 * 1_000_000 + (l[3] - b'0') as i32 * 100_000 - 9_000_000;
    if n == 6 {
        lon += (l[4] - b'A') as i32 * 200_000 / 24 + 200_000 / 48;
        lat += (l[5] - b'A') as i32 * 100_000 / 24 + 100_000 / 48;
    } else {
        lon += 100_000;
        lat += 50_000;
    }
    (lat, lon)
}

// --- drawing ---------------------------------------------------------------

pub fn put(api: &Api, x: i16, y: i16, t: &[u8], fg: u16, bg: u16, f: u8) -> i16 {
    (api.draw_text)(x, y, t.as_ptr(), t.len() as u16, fg, bg, f) as i16
}

pub fn fill(api: &Api, x: i16, y: i16, w: i16, h: i16, c: u16) {
    (api.fill_rect)(x, y, w as u16, h as u16, c);
}

/// Rounded card: filled, a 1 px border, corners cut.
pub fn card(api: &Api, x: i16, y: i16, w: i16, h: i16, c: u16) {
    fill(api, x + 1, y + 1, w - 2, h - 2, CARD);
    fill(api, x + 2, y, w - 4, 1, c);
    fill(api, x + 2, y + h - 1, w - 4, 1, c);
    fill(api, x, y + 2, 1, h - 4, c);
    fill(api, x + w - 1, y + 2, 1, h - 4, c);
}

/// Black screen, the name on the left over a blue rule.
pub fn title(api: &Api, t: &[u8]) {
    fill(api, 0, 0, W, 128, BLACK);
    fill(api, 0, 10, W, 1, ACCENT);
    put(api, 3, 0, t, WHITE, BLACK, F6);
}

/// The hint bar: keycaps and what they do.
pub fn hints(api: &Api, items: &[(&[u8], &[u8])]) {
    fill(api, 0, HINT_Y, W, 128 - HINT_Y, BAR);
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

pub struct Buf {
    pub b: [u8; 16],
    pub n: usize,
}

impl Buf {
    pub fn new() -> Self {
        Buf { b: [0; 16], n: 0 }
    }
    pub fn ch(&mut self, c: u8) {
        if self.n < 16 {
            self.b[self.n] = c;
            self.n += 1;
        }
    }
    pub fn u(&mut self, mut v: u32, width: usize) {
        let mut t = [0u8; 10];
        let mut i = 10;
        loop {
            i -= 1;
            t[i] = b'0' + (v % 10) as u8;
            v /= 10;
            if v == 0 && 10 - i >= width {
                break;
            }
        }
        for &c in &t[i..] {
            self.ch(c);
        }
    }
    pub fn t(&self) -> &[u8] {
        &self.b[..self.n]
    }
    /// `48.1486N` / `017.1077E`: 1e-5 degrees to four places.
    pub fn deg(&mut self, v: i32, lat: bool) {
        let a = (v.unsigned_abs() + 5) / 10;
        self.u(a / 10_000, if lat { 2 } else { 3 });
        self.ch(b'.');
        self.u(a % 10_000, 4);
        self.ch(match (lat, v < 0) {
            (true, false) => b'N',
            (true, true) => b'S',
            (false, false) => b'E',
            (false, true) => b'W',
        });
    }
}

// --- runtime ---------------------------------------------------------------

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
