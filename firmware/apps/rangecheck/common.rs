//! Shared by both parts of RANGE CHECK: what the start part hands over to
//! the link part, and the runtime.

#![allow(dead_code)]

use bf5rh_abi::Api;

/// The link part (segment 1).
pub const SEG_LINK: u8 = 1;

/// Settings (auto, flags, power), in the first sector of the old activity
/// log's area.
pub const SAVE_ADDR: u32 = 0x1A_0000;
pub const SAVE_MAGIC: [u8; 2] = *b"R1";
pub const CALL_LEN: usize = 8;

/// The VFO, the settings and the callsign, read at the start and handed
/// over through the handoff buffer.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct Boot {
    pub rx_hz: u32,
    pub tx_hz: u32,
    pub tone_tx: u16,
    /// Battery calibration, for volts.
    pub cal: u16,
    /// This run's ID: only PONGs for its PINGs count.
    pub id: u16,
    /// The VFO's own power (set_power code).
    pub own_pwr: u8,
    pub wide: bool,
    /// A channel with TX lock on: no sending.
    pub locked: bool,
    pub auto: u8,
    pub flags: u8,
    /// TX power: 0 the VFO's, 1 low, 2 mid, 3 high.
    pub pwr: u8,
    pub call: [u8; CALL_LEN],
}

pub const BOOT_LEN: usize = core::mem::size_of::<Boot>();

pub const BOOT0: Boot = Boot {
    rx_hz: 0,
    tx_hz: 0,
    tone_tx: 0,
    cal: 1,
    id: 1,
    own_pwr: 0,
    wide: true,
    locked: false,
    auto: 0,
    flags: 0,
    pwr: 0,
    call: [0; CALL_LEN],
};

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
