use super::{modes, App, ChVfoMode, Mode, MAX_CHANNEL_NUM};
use crate::device::keypad::{KeyEvent, KeyEventKind, KeyId};
use crate::device::radio::FreqRanges;
use cortex_m::peripheral::SYST;

// Ticks of the 50 ms poll.
const SCAN_LOST_TIME_TICKS: u16 = 100; // 5 s
const SCAN_FIND_TIME_TICKS: u16 = 20; // 1 s
const SCAN_STEP_DWELL_TICKS: u16 = 2; // 100 ms: the squelch debounce (2 polls) fits
const SCAN_START_DWELL_TICKS: u16 = 8; // 400 ms
const SQUELCH_DEBOUNCE_TICKS: u8 = 3;
/// After a stop, how long the audio (squelch and the channel's CTCSS/DCS)
/// has to open before the scan gives up and moves on: a carrier with the
/// wrong tone, or none, isn't held.
const TONE_CHECK_TICKS: u8 = 20; // 1 s

#[derive(Clone, Copy, PartialEq, Eq)]
enum ScanPhase {
    Scanning,
    WaitTime,
    WaitLost,
    WaitRecall,
    Stop,
}

pub(super) struct ScanState {
    phase: ScanPhase,
    up: bool,
    dwell_ticks: u16,
    sq_debounce: u8,
    /// Ticks left for the audio to open at this stop, and whether it has.
    tone_ticks: u8,
    heard: bool,
    /// Hops since the priority channel was last checked.
    hops: u8,
    /// Where the scan carries on after a priority check.
    resume: Option<u16>,
    /// Channels side key 1 skipped, until this scan ends.
    skip: [u8; (MAX_CHANNEL_NUM as usize + 8) / 8],
}

impl ScanState {
    pub(super) const fn new() -> Self {
        ScanState {
            phase: ScanPhase::Scanning,
            up: true,
            dwell_ticks: 0,
            sq_debounce: 0,
            tone_ticks: 0,
            heard: false,
            hops: 0,
            resume: None,
            skip: [0; (MAX_CHANNEL_NUM as usize + 8) / 8],
        }
    }
}

fn find_next_scan_channel(
    app: &mut App,
    from: u16,
    forward: bool,
) -> Option<u16> {
    let mut n = from;
    for _ in 0..=MAX_CHANNEL_NUM {
        n = if forward {
            if n >= MAX_CHANNEL_NUM {
                0
            } else {
                n + 1
            }
        } else if n == 0 {
            MAX_CHANNEL_NUM
        } else {
            n - 1
        };
        if app.scan.skip[n as usize / 8] & 1 << (n % 8) != 0
            || app.storage.is_channel_empty(n)
            || !modes::contains(app, n)
        {
            continue;
        }
        if app.storage.read_channel(n).scan_add() {
            return Some(n);
        }
    }
    None
}

fn wrap_freq(
    freq_hz: u32,
    step_deci_hz: u32,
    up: bool,
    lo: u32,
    hi: u32,
) -> u32 {
    let next = super::step_freq_hz(freq_hz, step_deci_hz, up);
    if up {
        if next > hi || next <= freq_hz {
            lo
        } else {
            next
        }
    } else if next < lo || next >= freq_hz {
        hi
    } else {
        next
    }
}

pub(super) fn enter(app: &mut App, syst: &mut SYST) {
    let master = &app.sides[app.master];
    if master.vfo_chan == ChVfoMode::Channel
        && find_next_scan_channel(app, master.channel_num, true).is_none()
    {
        // TODO: play error beep tone
        app.radio.play_beep(syst);
        return;
    }

    app.scan = ScanState {
        dwell_ticks: SCAN_START_DWELL_TICKS,
        ..ScanState::new()
    };
    app.mode = Mode::Scan;
    app.input.clear();
    app.sync_watching_to_master(syst);
}

fn hop(app: &mut App, syst: &mut SYST) {
    let up = app.scan.up;
    match app.sides[app.master].vfo_chan {
        ChVfoMode::Channel => {
            let from = app.scan.resume.take().unwrap_or(app.sides[app.master].channel_num);
            // Every PRIO_EVERY hops the priority channel gets a look; the
            // scan stops there like anywhere else, then carries on from
            // where it was.
            let p = priority(app);
            app.scan.hops = app.scan.hops.wrapping_add(1);
            if p != 0
                && app.scan.hops >= PRIO_EVERY
                && p - 1 != from
                && !app.storage.is_channel_empty(p - 1)
            {
                app.scan.hops = 0;
                app.scan.resume = Some(from);
                app.load_channel_num(p - 1);
            } else if let Some(next) = find_next_scan_channel(app, from, up) {
                app.load_channel_num(next);
            }
        }
        ChVfoMode::Vfo => {
            let (lo, hi) = if modes::is_custom(app.chan_mode) {
                (app.range_lo_hz, app.range_hi_hz)
            } else {
                FreqRanges::hardware().bounds()
            };
            let s = &mut app.sides[app.master];
            let step_deci_hz = s.step_deci_hz();
            if s.rx_freq_hz < lo || s.rx_freq_hz > hi {
                s.rx_freq_hz = lo;
            }
            s.rx_freq_hz = wrap_freq(s.rx_freq_hz, step_deci_hz, up, lo, hi);
            s.auto_modulation();
            s.refresh_cfg_freqs();
        }
    }
    app.scan.phase = ScanPhase::Scanning;
    app.scan.dwell_ticks = SCAN_STEP_DWELL_TICKS;
    app.scan.sq_debounce = 0;
    app.apply_watching_to_radio(syst);
}

fn exit(app: &mut App, syst: &mut SYST) {
    app.mode = Mode::Standby;
    app.reset_key_idle();
    app.sync_watching_to_master(syst);
}

pub(super) fn poll(app: &mut App, syst: &mut SYST) {
    if app.mode != Mode::Scan {
        return;
    }
    let squelch_open = app.radio.rssi_open();

    // Stopped on a carrier: hold only once its audio opens (tone matched).
    if app.scan.phase != ScanPhase::Scanning && !app.scan.heard {
        if app.radio.audio_is_open() {
            app.scan.heard = true;
        } else if app.scan.tone_ticks > 0 {
            app.scan.tone_ticks -= 1;
        } else {
            return hop(app, syst);
        }
    }

    match app.scan.phase {
        ScanPhase::Scanning => {
            if app.scan.dwell_ticks > 0 {
                app.scan.dwell_ticks -= 1;
                return;
            }
            if squelch_open {
                if app.scan.sq_debounce < SQUELCH_DEBOUNCE_TICKS {
                    app.scan.sq_debounce += 1;
                    return;
                }
                app.scan.heard = false;
                app.scan.tone_ticks = TONE_CHECK_TICKS;
                match app.settings.scan_mode {
                    0 => {
                        app.scan.phase = ScanPhase::WaitTime;
                        app.scan.dwell_ticks = SCAN_LOST_TIME_TICKS;
                    }
                    2 => {
                        app.scan.phase = ScanPhase::Stop;
                        app.scan.dwell_ticks = SCAN_FIND_TIME_TICKS;
                    }
                    _ => {
                        app.scan.phase = ScanPhase::WaitLost;
                        app.scan.dwell_ticks = SCAN_LOST_TIME_TICKS;
                    }
                }
                return;
            }
            hop(app, syst);
        }
        // Fixed hold, then move on regardless of whether the carrier is
        // still present ("Time" mode).
        ScanPhase::WaitTime => {
            if app.scan.dwell_ticks > 0 {
                app.scan.dwell_ticks -= 1;
                return;
            }
            hop(app, syst);
        }
        // Pause indefinitely while carrier is present; once it drops, wait
        // out a grace period before resuming ("Carrier" mode).
        ScanPhase::WaitLost => {
            if squelch_open {
                app.scan.dwell_ticks = SCAN_LOST_TIME_TICKS;
            } else if app.scan.dwell_ticks > 0 {
                app.scan.dwell_ticks -= 1;
                if app.scan.dwell_ticks == 0 {
                    app.scan.phase = ScanPhase::WaitRecall;
                }
            }
        }
        ScanPhase::WaitRecall => hop(app, syst),
        // Found a signal in "Search" mode: hold briefly, then stop
        // scanning entirely.
        ScanPhase::Stop => {
            if app.scan.dwell_ticks > 0 {
                app.scan.dwell_ticks -= 1;
                return;
            }
            exit(app, syst);
        }
    }
}

pub(super) fn dispatch(app: &mut App, syst: &mut SYST, ev: KeyEvent) {
    match (ev.kind, ev.key) {
        (KeyEventKind::Single, KeyId::Up) => {
            app.scan.up = true;
            hop(app, syst);
        }
        (KeyEventKind::Single, KeyId::Down) => {
            app.scan.up = false;
            hop(app, syst);
        }
        // Skip what the scan stopped on: a channel stays out until the scan
        // ends; on the VFO it just moves on.
        (KeyEventKind::Single, KeyId::Side1) => {
            let s = &app.sides[app.master];
            if s.vfo_chan == ChVfoMode::Channel {
                let n = s.channel_num as usize;
                app.scan.skip[n / 8] |= 1 << (n % 8);
            }
            hop(app, syst);
        }
        (KeyEventKind::Single, KeyId::Band) => {
            exit(app, syst);
            modes::open_menu(app);
        }
        (KeyEventKind::Long, KeyId::Pound)
        | (KeyEventKind::Single, KeyId::Exit)
        | (KeyEventKind::Long, KeyId::Exit) => exit(app, syst),
        _ => {}
    }
}

const PRIO_EVERY: u8 = 10; // about every 1.5 s

/// The priority channel, number + 1 (0 = none), in settings bytes 67-68:
/// spare boot-text bytes the settings app keeps as they are.
pub(super) fn priority(app: &App) -> u16 {
    let b = &app.settings.boot_text_line2;
    let p = u16::from_le_bytes([b[11], b[12]]);
    if p > MAX_CHANNEL_NUM + 1 { 0 } else { p }
}

/// `#` 9 on a channel makes it the priority channel; again clears it.
pub(super) fn toggle_priority(app: &mut App, syst: &mut SYST) {
    let s = &app.sides[app.master];
    if s.vfo_chan != ChVfoMode::Channel {
        app.radio.play_cue(syst, &[(40, 20)]);
        return;
    }
    let n = s.channel_num + 1;
    let p = if priority(app) == n { 0 } else { n };
    app.settings.boot_text_line2[11..13].copy_from_slice(&p.to_le_bytes());
    app.save_settings();
    app.radio.play_cue(syst, if p == 0 { &[(60, 9)] } else { &[(88, 7), (100, 9)] });
}

/// `#`4: the next theme (full colour, red, blue, green, amber, mono),
/// kept across power-off.
pub(super) fn toggle_night(app: &mut App, syst: &mut SYST) {
    let n = crate::drivers::st7735::THEMES;
    let v = (app.settings.boot_text_line2[14] % n + 1) % n;
    app.settings.boot_text_line2[14] = v;
    crate::drivers::st7735::set_night(v);
    app.save_settings();
    app.toast(super::TOAST_THEME);
    app.radio.play_cue(syst, if v != 0 { &[(88, 7)] } else { &[(60, 9)] });
}

pub(super) fn direction_up(app: &App) -> bool {
    app.scan.up
}
