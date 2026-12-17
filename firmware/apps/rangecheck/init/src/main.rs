#![no_std]
#![no_main]

//! RANGE CHECK, part 1 of 2: reads the VFO (frequency, shift, power, tone,
//! TX lock), the saved settings and the callsign, sets the receiver on the
//! VFO, then hands all that to the link part.

#[path = "../../common.rs"]
mod common;

use bf5rh_abi::{Api, AppEvent, AppResult};
use common::*;

#[no_mangle]
pub extern "C" fn app_entry(api: &Api, ev: AppEvent) -> AppResult {
    unsafe { API_PTR = api as *const Api };
    match ev {
        AppEvent::Enter => start(api),
        _ => AppResult::Continue,
    }
}

fn start(api: &Api) -> AppResult {
    let mut b = BOOT0;
    // The settings.
    let mut s = [0u8; 5];
    (api.nor_read)(SAVE_ADDR, s.as_mut_ptr(), 5);
    if s[..2] == SAVE_MAGIC && s[2] < 5 && s[4] < 4 {
        b.auto = s[2];
        b.flags = s[3] & 7;
        b.pwr = s[4];
    }
    // Callsign (line 1 of the boot text) and the
    // battery calibration.
    let mut set = [0u8; 168];
    if (api.settings_read)(set.as_mut_ptr(), 168) {
        b.cal = u16::from_le_bytes([set[21], set[22]]).max(1);
        let mut n = 0;
        for &c in &set[40..56] {
            if c == 0 || c == 0xFF || n == CALL_LEN {
                break;
            }
            if c == b' ' && n == 0 {
                continue;
            }
            b.call[n] = c.to_ascii_uppercase();
            n += 1;
        }
        // Trailing blanks off.
        while n > 0 && b.call[n - 1] == b' ' {
            n -= 1;
            b.call[n] = 0;
        }
    }
    // A fresh ID each run.
    let t = (api.uptime_100us)() ^ ((api.battery_raw12_avg)() as u32) << 11;
    b.id = ((t ^ (t >> 16)) as u16) | 1;
    // The VFO: frequency, its TX side (shift), power and tone.
    let mut c = [0u8; 20];
    (api.side_cfg_read)(c.as_mut_ptr(), 20);
    let rx = (api.get_master_freq)();
    let off = u32::from_le_bytes([c[7], c[8], c[9], c[10]]);
    b.rx_hz = rx;
    b.tx_hz = match c[6] {
        1 => rx.wrapping_add(off),
        2 => rx.wrapping_sub(off),
        _ => rx,
    };
    b.wide = c[0] != 0;
    b.own_pwr = c[1];
    b.tone_tx = u16::from_le_bytes([c[4], c[5]]);
    // A channel's TX lock holds here too.
    let ch = (api.settings_get)(8);
    if ch > 0 {
        let mut chb = [0u8; 32];
        if (api.chan_read)((ch - 1) as u16, chb.as_mut_ptr(), 32) {
            b.locked = chb[15] & 0x80 != 0;
        }
    }
    (api.set_modulation)(0);
    (api.set_rx_freq)(rx);
    (api.set_bandwidth)(b.wide);
    (api.set_subaudio_rx)(0);
    (api.set_speaker)(false);
    if !(api.handoff_write)(&b as *const Boot as *const u8, BOOT_LEN as u16) {
        return AppResult::Exit;
    }
    AppResult::Chain(SEG_LINK)
}
