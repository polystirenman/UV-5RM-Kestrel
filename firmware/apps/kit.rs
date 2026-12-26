// Shared by the newer apps: text and colours, the hint bar, RF chip
// registers, one saved record in the memory chip, and the runtime.

#![allow(dead_code)]

use bf5rh_abi::Api;

pub const SINGLE: u8 = 2;
pub const K_STAR: u8 = 10;
pub const K_HASH: u8 = 11;
pub const K_MENU: u8 = 12;
pub const K_EXIT: u8 = 13;
pub const K_UP: u8 = 14;
pub const K_DOWN: u8 = 15;

pub const F5: u8 = 0;
pub const F6: u8 = 1;
pub const F9: u8 = 2;
/// Tall digits, '-' to '9' only, 9 x 15.
pub const FQ: u8 = 3;

pub const BLACK: u16 = 0x0000;
pub const WHITE: u16 = 0xFFFF;
pub const ACCENT: u16 = 0x249F;
pub const CYAN: u16 = 0x069C;
pub const GREEN: u16 = 0x07E0;
pub const AMBER: u16 = 0xFE40;
pub const RED: u16 = 0xF8A0;
pub const SUB: u16 = 0x9CF3;
pub const DIM: u16 = 0x4208;
pub const QUIET: u16 = 0x3186;
pub const CARD: u16 = 0x18E3;
pub const SELECT: u16 = 0x1A2B;
pub const BAR: u16 = 0x0861;
pub const CAP: u16 = 0xBDF7;

pub const W: i16 = 160;
pub const HINT_Y: i16 = 110;
/// How long a message covers the hints.
pub const NOTICE: u32 = 25_000;

static mut API_PTR: *const Api = core::ptr::null();

pub fn set_api(api: &Api) {
    unsafe { API_PTR = api as *const Api };
}

pub fn gapi() -> &'static Api {
    unsafe { &*API_PTR }
}

/// 100 us units.
#[inline(never)]
pub fn now() -> u32 {
    (gapi().uptime_100us)()
}

#[inline(never)]
pub fn ms(n: u32) {
    (gapi().delay_ms)(n)
}

/// RF chip registers, through the firmware's register access.
#[inline(never)]
pub fn rd(r: u8) -> u16 {
    (gapi().correct_measured_freq_word)((r as u32) << 16) as u16
}

#[inline(never)]
pub fn wr(r: u8, v: u16) {
    (gapi().correct_measured_freq_word)(0x8000_0000 | (r as u32) << 16 | v as u32);
}

/// The tone generator's word (register 0x71) for `hz`.
pub fn tone_word(hz: u32) -> u16 {
    (hz * 1_032_444 / 100_000) as u16
}

/// PTT held (PA10 low), read from the pin: the app only looks at it.
pub fn ptt_down() -> bool {
    unsafe { core::ptr::read_volatile(0x4800_0010 as *const u32) & (1 << 10) == 0 }
}

pub const LONG: u8 = 3;
pub const REPEAT: u8 = 4;
pub const PRESS: u8 = 0;
pub const K_VM: u8 = 16;
pub const K_AB: u8 = 17;
pub const K_BAND: u8 = 18;
pub const K_SIDE1: u8 = 19;

// --- the radio meanwhile --------------------------------------------------------

/// Goes on receiving the main screen's frequency while the app is open; the
/// firmware runs squelch, tone and speaker.
#[inline(never)]
pub fn listen() {
    let api = gapi();
    let hz = (api.get_master_freq)();
    let mut c = [0u8; 20];
    (api.side_cfg_read)(c.as_mut_ptr(), 20);
    (api.set_modulation)(matches!(hz / 1_000_000, 108..=136) as u8);
    (api.set_rx_freq)(hz);
    (api.set_bandwidth)(c[0] != 0);
    (api.set_subaudio_rx)(u16::from_le_bytes([c[2], c[3]]));
    (api.set_sql_level)((api.settings_get)(0) as u8);
    (api.enter_rx)();
}

/// The tone generator on the speaker, never the transmitter; silent until
/// `beep`. Reception stops (`listen` starts it again), and key beeps too.
#[inline(never)]
pub fn sound_on() {
    let api = gapi();
    listen();
    (api.set_holds_rx)(false);
    wr(0x30, 0);
    wr(0x30, 0x0302);
    wr(0x71, 0);
    wr(0x70, 0x8000 | 60 << 8);
    (api.set_af_out)(true);
    wr(0x47, 0x6040 | 0x0300);
    wr(0x48, 0xB800 | 10 << 4 | 2);
}

/// 0: silence.
#[inline(never)]
pub fn beep(hz: u32) {
    wr(0x71, tone_word(hz));
}

#[inline(never)]
pub fn sound_off() {
    beep(0);
    (gapi().set_af_out)(false);
    wr(0x70, 0);
    wr(0x30, 0);
}

// --- text ---------------------------------------------------------------------

pub struct Buf {
    pub b: [u8; 32],
    pub n: usize,
}

impl Buf {
    pub fn new() -> Self {
        Buf { b: [0; 32], n: 0 }
    }
    #[inline(never)]
    pub fn s(&mut self, t: &[u8]) -> &mut Self {
        for &c in t {
            if self.n < self.b.len() {
                self.b[self.n] = c;
                self.n += 1;
            }
        }
        self
    }
    /// At least `min` digits, zeros in front.
    #[inline(never)]
    pub fn u(&mut self, v: u32, min: usize) -> &mut Self {
        let mut d = [0u8; 10];
        let (mut v, mut k) = (v, 0);
        while v > 0 || k < min.max(1) {
            d[k] = b'0' + (v % 10) as u8;
            v /= 10;
            k += 1;
        }
        while k > 0 {
            k -= 1;
            self.s(&[d[k]]);
        }
        self
    }
    /// xxx.xxxxx MHz
    #[inline(never)]
    pub fn mhz(&mut self, hz: u32) -> &mut Self {
        self.u(hz / 1_000_000, 3).s(b".").u(hz % 1_000_000 / 10, 5)
    }
    /// A tone code as the menus write it.
    #[inline(never)]
    pub fn tone(&mut self, index: i32) -> &mut Self {
        let mut t = [0u8; 16];
        let n = (gapi().subaudio_format)(index, t.as_mut_ptr(), 16) as usize;
        self.s(&t[..n.min(16)])
    }
    pub fn t(&self) -> &[u8] {
        &self.b[..self.n]
    }
}

#[inline(never)]
pub fn put(x: i16, y: i16, t: &[u8], fg: u16, bg: u16, f: u8) -> i16 {
    (gapi().draw_text)(x, y, t.as_ptr(), t.len() as u16, fg, bg, f) as i16
}

#[inline(never)]
pub fn fill(x: i16, y: i16, w: i16, h: i16, c: u16) {
    (gapi().fill_rect)(x, y, w as u16, h as u16, c);
}

/// A new screen: black, the title and its line.
#[inline(never)]
pub fn page(title: &[u8]) {
    fill(0, 0, W, HINT_Y, BLACK);
    put(3, 0, title, WHITE, BLACK, F6);
    fill(0, 10, W, 1, ACCENT);
}

/// The hint bar: keycaps and what they do, "KEY what|KEY what", on two lines.
#[inline(never)]
pub fn hints(line: &[u8]) {
    fill(0, HINT_Y, W, 128 - HINT_Y, BAR);
    let (mut x, mut y) = (2, HINT_Y + 1);
    for item in line.split(|&c| c == b'|') {
        let sp = item.iter().position(|&c| c == b' ').unwrap_or(item.len());
        let (k, t) = (&item[..sp], &item[(sp + 1).min(item.len())..]);
        let kw = k.len() as i16 * 5 + 3;
        if x + kw + t.len() as i16 * 5 + 2 > W {
            x = 2;
            y += 9;
        }
        fill(x, y, kw, 8, CAP);
        put(x + 2, y, k, BLACK, CAP, F5);
        x = put(x + kw + 2, y, t, SUB, BAR, F5) + 4;
    }
}

/// A message in the hint bar's place.
pub struct Note {
    text: &'static [u8],
    col: u16,
    t: u32,
    /// The bar is to be drawn.
    pub dirty: bool,
}

impl Note {
    pub const fn new() -> Self {
        Note { text: b"", col: 0, t: 0, dirty: true }
    }
    #[inline(never)]
    pub fn say(&mut self, text: &'static [u8], col: u16) {
        *self = Note { text, col, t: now(), dirty: true };
    }
    #[inline(never)]
    pub fn tick(&mut self) {
        if self.text.len() != 0 && now().wrapping_sub(self.t) >= NOTICE {
            self.text = b"";
            self.dirty = true;
        }
    }
    #[inline(never)]
    pub fn draw(&mut self, line: &[u8]) {
        if !self.dirty {
            return;
        }
        self.dirty = false;
        if self.text.len() == 0 {
            return hints(line);
        }
        fill(0, HINT_Y, W, 128 - HINT_Y, BAR);
        put(4, HINT_Y + 4, self.text, self.col, BAR, F6);
    }
}

// --- the saved record ------------------------------------------------------------

/// A record at the start of its own sector: two letters, then `b`, then a
/// sum over both. False: nothing of ours there.
#[inline(never)]
pub fn load(addr: u32, magic: [u8; 2], b: &mut [u8]) -> bool {
    let mut h = [0u8; 3];
    (gapi().nor_read)(addr, h.as_mut_ptr(), 3);
    (gapi().nor_read)(addr + 3, b.as_mut_ptr(), b.len() as u32);
    h[..2] == magic && h[2] == sum(b)
}

/// Writes it, unless the same is there already.
#[inline(never)]
pub fn store(addr: u32, magic: [u8; 2], b: &[u8]) {
    let h = [magic[0], magic[1], sum(b)];
    let mut same = true;
    for i in 0..b.len() + 3 {
        let mut c = [0u8; 1];
        (gapi().nor_read)(addr + i as u32, c.as_mut_ptr(), 1);
        same &= c[0] == if i < 3 { h[i] } else { b[i - 3] };
    }
    if !same && (gapi().nor_erase_sector)(addr) {
        (gapi().nor_write)(addr, h.as_ptr(), 3);
        (gapi().nor_write)(addr + 3, b.as_ptr(), b.len() as u32);
    }
}

fn sum(b: &[u8]) -> u8 {
    b.iter().fold(0x5A, |a, &c| a.rotate_left(1) ^ c)
}

// --- runtime ---------------------------------------------------------------------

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
pub unsafe extern "C" fn __aeabi_memcpy8(d: *mut u8, s: *const u8, n: usize) {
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
pub unsafe extern "C" fn __aeabi_memset8(d: *mut u8, n: usize, c: i32) {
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
#[no_mangle]
pub unsafe extern "C" fn __aeabi_memclr8(d: *mut u8, n: usize) {
    __aeabi_memset(d, n, 0)
}
