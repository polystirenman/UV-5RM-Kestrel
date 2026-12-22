use super::{modes, App, ChVfoMode, Mode, MAX_CHANNEL_NUM};
use crate::device::keypad::{KeyEvent, KeyEventKind, KeyId};
use crate::device::radio::FreqRanges;
use cortex_m::peripheral::SYST;

// The hop itself counts poll ticks (about 10-12 ms each: main.rs runs the
// polls every 5th 2 ms pass), so the scan stays as fast as the loop. The
// holds are real time, in uptime units of 100 us: they were once written
// as 50 ms ticks and came out 4-5 times too short.
/// About 100 ms a step with the retune. The chip needs time to report a
/// signal after each retune: 2 ticks (chosen when a tick was taken for
/// 50 ms) left it some 20 ms, and the scan ran past signals.
const SCAN_STEP_DWELL_TICKS: u16 = 7;
const SQUELCH_DEBOUNCE_TICKS: u8 = 3;
const SCAN_LOST_TIME: u32 = 50_000; // 5 s
const SCAN_FIND_TIME: u32 = 10_000; // 1 s
const SCAN_START_DWELL: u32 = 4_000; // 400 ms
/// After a stop, how long the audio (squelch and the channel's CTCSS/DCS)
/// has to open before the scan gives up and moves on: a carrier with the
/// wrong tone, or none, isn't held.
/// 0.7 s: about what other firmwares on this chip allow (a short level
/// check plus 0.4 s for the tone); low tones still decode well within it.
const TONE_CHECK_TIME: u32 = 7_000;

fn now() -> u32 {
    crate::hal::uptime::now32()
}

/// `t` reached or passed (wrap-safe for holds under 3 days).
fn due(t: u32) -> bool {
    now().wrapping_sub(t) < 1 << 31
}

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
    /// End of a hold (start, Time, Carr grace, Search), uptime units.
    until: u32,
    sq_debounce: u8,
    /// When the audio must have opened at this stop, and whether it has.
    tone_until: u32,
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
            until: 0,
            sq_debounce: 0,
            tone_until: 0,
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
        until: now().wrapping_add(SCAN_START_DWELL),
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
            let custom = modes::is_custom(app.chan_mode);
            let (lo, hi) = if custom {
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
            // The chip can't receive 560-740 MHz: a scan over the whole
            // tuning range jumps the gap.
            if !custom && s.rx_freq_hz > 560_000_000 && s.rx_freq_hz < 740_000_000 {
                s.rx_freq_hz = if up { 740_000_000 } else { 560_000_000 };
            }
            s.auto_modulation();
            s.refresh_cfg_freqs();
        }
    }
    app.scan.phase = ScanPhase::Scanning;
    // A start hold, if any, is over; keeps `until` recent for `due`.
    app.scan.until = now();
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
        } else if due(app.scan.tone_until) {
            return hop(app, syst);
        }
    }

    match app.scan.phase {
        ScanPhase::Scanning => {
            if app.scan.dwell_ticks > 0 {
                app.scan.dwell_ticks -= 1;
                return;
            }
            if !due(app.scan.until) {
                return;
            }
            if squelch_open {
                if app.scan.sq_debounce < SQUELCH_DEBOUNCE_TICKS {
                    app.scan.sq_debounce += 1;
                    return;
                }
                app.scan.heard = false;
                let t = now();
                app.scan.tone_until = t.wrapping_add(TONE_CHECK_TIME);
                let (phase, hold) = match app.settings.scan_mode {
                    0 => (ScanPhase::WaitTime, SCAN_LOST_TIME),
                    2 => (ScanPhase::Stop, SCAN_FIND_TIME),
                    _ => (ScanPhase::WaitLost, SCAN_LOST_TIME),
                };
                app.scan.phase = phase;
                app.scan.until = t.wrapping_add(hold);
                return;
            }
            hop(app, syst);
        }
        // Fixed hold, then move on regardless of whether the carrier is
        // still present ("Time" mode).
        ScanPhase::WaitTime => {
            if due(app.scan.until) {
                hop(app, syst);
            }
        }
        // Pause indefinitely while carrier is present; once it drops, wait
        // out a grace period before resuming ("Carrier" mode).
        ScanPhase::WaitLost => {
            if squelch_open {
                app.scan.until = now().wrapping_add(SCAN_LOST_TIME);
            } else if due(app.scan.until) {
                app.scan.phase = ScanPhase::WaitRecall;
            }
        }
        ScanPhase::WaitRecall => hop(app, syst),
        // Found a signal in "Search" mode: hold briefly, then stop
        // scanning entirely.
        ScanPhase::Stop => {
            if due(app.scan.until) {
                exit(app, syst);
            }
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
        // Skip what the scan stopped on: with Side 1 a channel stays out
        // until the scan ends, with Side 2 its Scan flag is cleared (out of
        // the scan list for good). On the VFO both just move on.
        (KeyEventKind::Single, KeyId::Side1 | KeyId::Side2) => {
            let s = &app.sides[app.master];
            if s.vfo_chan == ChVfoMode::Channel {
                let n = s.channel_num;
                app.scan.skip[n as usize / 8] |= 1 << (n % 8);
                if ev.key == KeyId::Side2 {
                    let mut ch = app.storage.read_channel(n);
                    ch.set_scan_add(false);
                    app.storage.write_channel_rmw(n, &ch);
                    app.toast(super::TOAST_SCAN);
                }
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

const PRIO_EVERY: u8 = 10; // hops of ~100 ms: about every second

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

/// `#`4: the next theme (full colour, red, blue, green, amber, mono; as
/// as other firmwares do), kept across power-off.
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
