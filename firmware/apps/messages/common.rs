//! Shared by both parts of MESSAGES: what the start part hands over to the
//! inbox part, and the runtime.

#![allow(dead_code)]

use bf5rh_abi::Api;

/// The start part (segment 0): also the callsign editor.
pub const SEG_START: u8 = 0;
/// The inbox part (segment 1).
pub const SEG_INBOX: u8 = 1;
/// What the inbox hands the start part to have the callsign edited.
pub const EDIT_CALL: u8 = b'C';

pub const CALL_LEN: usize = 8;
/// Settings bytes 40-47: the callsign (boot text line 1, as Range check
/// and the other radio take it).
pub const CALL_AT: usize = 40;
pub const SETTINGS_LEN: usize = 168;

/// The VFO, the callsign and the clock offset, read at the start and handed
/// over through the handoff buffer.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct Boot {
    pub rx_hz: u32,
    pub tx_hz: u32,
    pub tone_tx: u16,
    /// Battery calibration, for volts.
    pub cal: u16,
    /// Random start for message IDs and reply jitter.
    pub seed: u16,
    /// The VFO's own power (set_power code).
    pub own_pwr: u8,
    /// A channel with TX lock on: no sending.
    pub locked: bool,
    /// Local time offset, half hours (settings byte 71).
    pub tz: i8,
    pub _pad: u8,
    pub call: [u8; CALL_LEN],
    /// The store: the next slot, the next sequence number, how many.
    pub head: u16,
    pub seq: u16,
    pub count: u16,
}

pub const BOOT_LEN: usize = core::mem::size_of::<Boot>();

// --- the store ----------------------------------------------------------------

pub const TEXT_LEN: usize = 36;
/// Four sectors of free external flash, 64-byte records in a ring.
pub const BASE: u32 = 0x1F_1000;
pub const SECTORS: u32 = 4;
pub const REC: u32 = 64;
pub const PER_SECTOR: u16 = (4096 / REC) as u16;
pub const SLOTS: u16 = (SECTORS * 4096 / REC) as u16;

/// Record: sequence (LE), kind, status, ID (LE), RSSI + 200, length,
/// UTC (LE), callsign (from; for a sent text, who confirmed it), text.
pub const R_SEQ: usize = 0;
pub const R_KIND: usize = 2;
pub const R_STAT: usize = 3;
pub const R_ID: usize = 4;
pub const R_RSSI: usize = 6;
pub const R_LEN: usize = 7;
pub const R_UTC: usize = 8;
pub const R_CALL: usize = 12;
pub const R_TEXT: usize = 20;
pub const HEAD: usize = R_TEXT + TEXT_LEN;
/// A marker after the text: only marked records count (the area held
/// other data before).
pub const R_MARK: usize = HEAD;
pub const MARK: [u8; 2] = *b"Ms";
pub const REC_USED: usize = R_MARK + 2;

pub const K_IN: u8 = 1;
pub const K_OUT: u8 = 2;

pub fn rec_addr(slot: u16) -> u32 {
    BASE + slot as u32 * REC
}

pub fn le(p: &[u8]) -> u16 {
    p[0] as u16 | (p[1] as u16) << 8
}

// --- runtime -------------------------------------------------------------------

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
#[no_mangle]
pub unsafe extern "C" fn __aeabi_memclr8(d: *mut u8, n: usize) {
    __aeabi_memset(d, n, 0)
}
#[no_mangle]
pub unsafe extern "C" fn __aeabi_memset8(d: *mut u8, n: usize, c: i32) {
    __aeabi_memset(d, n, c)
}
#[no_mangle]
pub unsafe extern "C" fn __aeabi_memcpy8(d: *mut u8, s: *const u8, n: usize) {
    __aeabi_memcpy(d, s, n)
}
