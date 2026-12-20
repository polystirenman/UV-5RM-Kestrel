use super::modes;
use cortex_m::peripheral::SYST;

use crate::device::radio::{self, Modulation, Power, RawTone, SubAudio};

use super::side;
use super::{settings, App, ChVfoMode, Mode, MAX_CHANNEL_NUM};

pub(super) fn push_watching_config(app: &mut App) {
    let s = &app.sides[app.watching];
    app.radio.set_frequency(s.cfg.freq_hz);
    app.radio.set_tx_frequency(s.cfg.tx_freq_hz);
    app.radio.set_power(s.cfg.power);
    app.radio.set_subaudio_tx(s.cfg.subaudio_tx);
    app.radio.set_subaudio_rx(s.cfg.subaudio_rx);
    app.radio.set_modulation(s.cfg.modulation);
    app.radio.set_scramble_value(s.scramble);
}

pub(super) fn apply_watching_to_radio(app: &mut App, syst: &mut SYST) {
    push_watching_config(app);
    if !app.transmitting {
        app.radio.enter_rx(syst);
    }
}

pub(super) fn sync_watching_to_master(app: &mut App, syst: &mut SYST) {
    app.watching = app.master;
    apply_watching_to_radio(app, syst);
}

pub(super) fn step(app: &mut App, syst: &mut SYST, up: bool) {
    let s = &mut app.sides[app.master];
    match s.vfo_chan {
        ChVfoMode::Vfo => {
            s.rx_freq_hz =
                super::step_freq_hz(s.rx_freq_hz, s.step_deci_hz(), up);
            s.auto_modulation();
            s.refresh_cfg_freqs();
            app.save_vfo();
        }
        ChVfoMode::Channel => {
            let current = s.channel_num;
            if let Some(next) = find_programmed_channel(app, current, up) {
                load_channel_num(app, next);
            }
        }
    }
    sync_watching_to_master(app, syst);
}

pub(super) fn find_programmed_channel(
    app: &mut App,
    from: u16,
    up: bool,
) -> Option<u16> {
    let mut num = from;
    for _ in 0..=MAX_CHANNEL_NUM {
        num = if up {
            if num >= MAX_CHANNEL_NUM {
                0
            } else {
                num + 1
            }
        } else if num == 0 {
            MAX_CHANNEL_NUM
        } else {
            num - 1
        };
        if !app.storage.is_channel_empty(num) && modes::contains(app, num) {
            return Some(num);
        }
    }
    None
}

pub(super) fn commit_input(app: &mut App, syst: &mut SYST) {
    let value = app.input.entered_value();
    match app.sides[app.master].vfo_chan {
        ChVfoMode::Channel => {
            // Typed numbers count from 1 like the printed sheet; flash slots from 0.
            if (1..=MAX_CHANNEL_NUM as u32 + 1).contains(&value) {
                let num = value as u16 - 1;
                if !app.storage.is_channel_empty(num) && modes::contains(app, num) {
                    load_channel_num(app, num);
                    sync_watching_to_master(app, syst);
                }
            }
        }
        ChVfoMode::Vfo => {
            let s = &mut app.sides[app.master];
            s.rx_freq_hz = value * 1000;
            s.auto_modulation();
            s.refresh_cfg_freqs();
            app.save_vfo();
            sync_watching_to_master(app, syst);
        }
    }
    app.input.clear();
}

pub(super) fn toggle_vfo_channel(app: &mut App, syst: &mut SYST) {
    let s = &mut app.sides[app.master];
    match s.vfo_chan {
        ChVfoMode::Vfo => {
            s.vfo_backup = side::VfoBackup {
                rx_freq_hz: s.rx_freq_hz,
                freq_dir: s.freq_dir,
                offset_hz: s.offset_hz,
                wide_band: s.cfg.wide_band,
                power: s.cfg.power,
                subaudio_tx: s.cfg.subaudio_tx,
                subaudio_rx: s.cfg.subaudio_rx,
                ani_target: s.ani_target,
                scramble: s.scramble,
                busy_lock: s.busy_lock,
            };
            let num = s.channel_num;
            let num = if app.storage.is_channel_empty(num) || !modes::contains(app, num) {
                find_programmed_channel(app, num, true)
            } else {
                Some(num)
            };
            if let Some(num) = num {
                load_channel_num(app, num);
            } else {
                app.toast(super::TOAST_NO_CHANNELS);
            }
        }
        ChVfoMode::Channel => {
            s.restore_vfo_from_backup();
        }
    }

    app.input.clear();
    app.ani_target_override = None;
    sync_watching_to_master(app, syst);
}

pub(super) fn switch_side(app: &mut App, syst: &mut SYST) {
    app.master = 1 - app.master;
    app.input.clear();
    app.ani_target_override = None;
    sync_watching_to_master(app, syst);
}

/// `#` 1: A and B trade places. `#` 2 (`copy`): the other side becomes a
/// copy of the active one. Both are saved.
#[inline(never)]
pub(super) fn swap_sides(app: &mut App, syst: &mut SYST, copy: bool) {
    if copy {
        // A plain copy: Side is all plain data (no Drop), and the derived
        // clone costs 1.5 KB of flash.
        let m = app.master;
        let src: *const super::side::Side = &app.sides[m];
        unsafe { core::ptr::copy_nonoverlapping(src, &mut app.sides[1 - m], 1) };
    } else {
        app.sides.swap(0, 1);
    }
    app.save_vfo();
    app.save_channel_state();
    app.input.clear();
    sync_watching_to_master(app, syst);
    app.radio.play_beep(syst);
}

#[inline(never)]
pub(super) fn toggle_reverse(app: &mut App, syst: &mut SYST) {
    let s = &mut app.sides[app.master];
    s.reversed = !s.reversed;
    s.refresh_cfg_freqs();
    sync_watching_to_master(app, syst);
}

#[inline(never)]
pub(super) fn toggle_power(app: &mut App, syst: &mut SYST) {
    let s = &mut app.sides[app.master];
    s.cfg.power = match s.cfg.power {
        Power::High => Power::Low,
        Power::Low => Power::Mid,
        Power::Mid => Power::High,
    };
    commit_side_change(app, syst);
}

#[inline(never)]
pub(super) fn toggle_wide_narrow(app: &mut App, syst: &mut SYST) {
    let s = &mut app.sides[app.master];
    s.cfg.wide_band = !s.cfg.wide_band;
    // A memory channel keeps it, as it keeps its mode (it went back to the
    // stored bandwidth when the channel was loaded again).
    if s.vfo_chan == ChVfoMode::Channel {
        let (num, wide) = (s.channel_num, s.cfg.wide_band);
        let mut ch = app.storage.read_channel(num);
        ch.set_wide_narrow(!wide);
        app.storage.write_channel_rmw(num, &ch);
    }
    commit_side_change(app, syst);
}

#[inline(never)]
pub(super) fn toggle_modulation(app: &mut App, syst: &mut SYST) {
    let s = &mut app.sides[app.master];
    s.cfg.modulation = match s.cfg.modulation {
        Modulation::Fm => Modulation::Am,
        Modulation::Am => Modulation::Usb,
        // no cw and cwf here
        Modulation::Usb | Modulation::Cw | Modulation::Cwf => Modulation::Fm,
    };
    // A memory channel keeps the choice (it would follow the band otherwise).
    if s.vfo_chan == ChVfoMode::Channel {
        let (num, m) = (s.channel_num, s.cfg.modulation);
        let mut ch = app.storage.read_channel(num);
        ch.set_mode_raw(match m {
            Modulation::Fm => 1,
            Modulation::Am => 2,
            _ => 3,
        });
        app.storage.write_channel_rmw(num, &ch);
    }
    sync_watching_to_master(app, syst);
}

pub(super) fn commit_side_change(app: &mut App, syst: &mut SYST) {
    app.sides[app.master].refresh_cfg_freqs();
    if matches!(app.sides[app.master].vfo_chan, ChVfoMode::Vfo) {
        app.save_vfo();
    }
    sync_watching_to_master(app, syst);
}

pub(super) fn load_channel_num(app: &mut App, num: u16) {
    let ch = app.storage.read_channel(num);
    app.sides[app.master].load_channel(num, &ch);
    app.ani_target_override = None;
}

pub(super) fn refresh_channel_display(app: &mut App, num: u16) {
    for i in 0..app.sides.len() {
        let showing = app.sides[i].vfo_chan == ChVfoMode::Channel
            && app.sides[i].channel_num == num;
        if !showing {
            continue;
        }
        if app.storage.is_channel_empty(num) {
            if let Some(next) = find_programmed_channel(app, num, true) {
                let ch = app.storage.read_channel(next);
                app.sides[i].load_channel(next, &ch);
            } else {
                app.sides[i].restore_vfo_from_backup();
                app.toast(super::TOAST_NO_CHANNELS);
            }
        } else {
            let ch = app.storage.read_channel(num);
            app.sides[i].load_channel(num, &ch);
        }
    }
}

/// The sub-audio tone heard now (the scan filter must be on), matched to
/// the standard tables: `Ok(SubAudio::None)` nothing, `Err(())` a tone
/// that isn't a standard one. DCS is matched in normal polarity only.
#[inline(never)]
pub(super) fn heard_tone(app: &mut App, syst: &mut SYST) -> Result<SubAudio, ()> {
    match app.radio.detect_subaudio_raw(syst) {
        RawTone::None => Ok(SubAudio::None),
        RawTone::Ctcss(raw) => {
            let tenths = radio::ctcss_raw_to_tenths_hz(raw);
            radio::find_standard_ctcss(tenths, &settings::CTCSS_TABLE)
                .map(SubAudio::Ctcss)
                .ok_or(())
        }
        RawTone::Dcs(raw) => radio::find_standard_dcs(raw, &settings::DCS_TABLE)
            .map(|code| SubAudio::Dcs { code, inverted: false })
            .ok_or(()),
    }
}

/// About 4 s of ~10 ms ticks to catch a signal and read its tone.
const TONE_FIND_TICKS: u16 = 400;

/// `#` `8`: listen on the active side for the tone of a signal (CTCSS or
/// DCS); when it reads the same twice it becomes that side's TX and RX
/// tone (written to the channel, or the VFO).
pub(super) fn tone_find_start(app: &mut App, syst: &mut SYST) {
    sync_watching_to_master(app, syst);
    app.radio.set_subaudio_scan_filter(syst, true);
    app.tone_find = TONE_FIND_TICKS;
    app.tone_seen = 0;
    app.tone_state = 0;
    app.toast(super::TOAST_TONE);
}

#[inline(never)]
pub(super) fn poll_tone_find(app: &mut App, syst: &mut SYST) {
    if app.tone_find == 0 {
        return;
    }
    // A transmission, an app or a scan ends the search (their own radio
    // set-up has replaced the scan filter by then).
    if app.mode != Mode::Standby || app.transmitting {
        app.tone_find = 0;
        return;
    }
    app.tone_find -= 1;
    let code = match heard_tone(app, syst) {
        Ok(sub) => super::convert::subaudio_to_code(sub),
        Err(()) => 0,
    };
    if code != 0 && code == app.tone_seen {
        let sub = super::convert::subaudio_from_code(code);
        let s = &mut app.sides[app.master];
        s.cfg.subaudio_rx = sub;
        s.cfg.subaudio_tx = sub;
        if s.vfo_chan == ChVfoMode::Channel {
            let num = s.channel_num;
            let mut ch = app.storage.read_channel(num);
            ch.rx_dcs_cts_num = code;
            ch.tx_dcs_cts_num = code;
            app.storage.write_channel_rmw(num, &ch);
        }
        app.tone_state = 1;
        app.tone_find = 0;
    } else if app.tone_find == 0 {
        app.tone_state = 2;
    } else {
        app.tone_seen = code;
        return;
    }
    // Saved (VFO) and the receiver set up as normal again, filter off.
    commit_side_change(app, syst);
    app.toast(super::TOAST_TONE);
}
