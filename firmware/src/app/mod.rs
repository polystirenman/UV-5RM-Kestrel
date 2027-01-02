mod convert;
mod history;
mod input;
mod keyfn;
mod keys;
mod launcher;
mod modes;
pub(crate) mod overlay;
mod scan;
mod settings;
mod side;
mod side_ops;
mod tx;

use convert::*;
use input::*;

use crate::device::flashlight::Flashlight;
use crate::device::fm_radio::FmRadio;
use crate::device::keypad::Keypad;
use crate::device::radio::{
    BandLock, ChannelConfig, Modulation, Power, Radio, RogerTone, SubAudio,
};
use crate::device::storage::Storage;
use crate::flash_map::{self, addr};
use cortex_m::peripheral::SYST;

const STEP_LIST_DECI_HZ: [u32; 10] =
    [250, 500, 625, STEP_8K33_DECI_HZ, 1000, 1250, 2000, 2500, 5000, 10000];
pub const DEFAULT_STEP_INDEX: u8 = 4; // 10 kHz

/// Airband 8.33 kHz spacing. The real step is 25 kHz / 3, so this entry is a
/// marker: stepping snaps to that grid instead of adding 8.330 kHz.
const STEP_8K33_DECI_HZ: u32 = 833;


/// Frequency one step up or down from `freq_hz`.
pub(super) fn step_freq_hz(freq_hz: u32, step_deci_hz: u32, up: bool) -> u32 {
    if step_deci_hz != STEP_8K33_DECI_HZ {
        let step_hz = step_deci_hz * 10;
        return if up {
            freq_hz.saturating_add(step_hz)
        } else {
            freq_hz.saturating_sub(step_hz)
        };
    }
    // Grid point n is n * 25000/3 Hz, rounded to the synthesizer's 10 Hz, so
    // every 25 kHz frequency is on the grid and three steps never drift.
    // u32 holds freq * 3 up to 1.4 GHz, above anything this radio tunes.
    fn grid_hz(n: u32) -> u32 {
        (n * 2500 + 1) / 3 * 10
    }
    let n = (freq_hz * 3 + 12_500) / 25_000; // nearest grid point
    let g = grid_hz(n);
    if up {
        if g > freq_hz {
            g
        } else {
            grid_hz(n + 1)
        }
    } else if g < freq_hz {
        g
    } else {
        grid_hz(n.saturating_sub(1))
    }
}

const MAX_CHANNEL_NUM: u16 = 999;

const VFO_INPUT_DIGITS: usize = 6;
const CHANNEL_INPUT_DIGITS: usize = 3;

const DUAL_STANDBY_HOLD_TICKS: u16 = 10;
/// Dual watch stays on a side this long (ticks of ~10 ms: 2-2.5 s) after
/// its audio, or a transmission on it, ends, so the reply isn't missed.
const DUAL_REPLY_HOLD_TICKS: u16 = 200;
const TICKS_PER_SECOND: u16 = 100;
/// The voltage step of a charger going in or out, in 12-bit readings of
/// about 3 mV: some 36 mV. The backlight alone makes about 20.
const CHARGER_STEP: u16 = 12;

/// One-line notices on the standby screen (toasts): what just
/// changed, shown for 3 s on the bottom row. The value shown is read from the
/// live state, so a toast always says what is set now.
const TOAST_TICKS: u16 = 300;
pub const TOAST_NO_CHANNELS: u8 = 1;
pub const TOAST_SQL: u8 = 2;
pub const TOAST_LOCK: u8 = 3;
pub const TOAST_POWER: u8 = 4;
pub const TOAST_BW: u8 = 5;
pub const TOAST_MONITOR: u8 = 6;
pub const TOAST_REVERSE: u8 = 7;
pub const TOAST_MODE: u8 = 8;
// Keypad long presses (the blue labels): 1 STEP, 3 SAVE, 4 VOX, 6 ABR,
// 7 TDR, 8 BEEP, 9 TOT; 2 TXP and 5 WN reuse POWER and BW, 0 SQL is SQL.
pub const TOAST_STEP: u8 = 9;
pub const TOAST_SAVE: u8 = 10;
pub const TOAST_VOX: u8 = 11;
pub const TOAST_ABR: u8 = 12;
pub const TOAST_TDR: u8 = 13;
/// `#` 5 set the scan range (shows it). Was BEEP: long 8 is MODE now.
pub const TOAST_RANGE: u8 = 14;
pub const TOAST_TOT: u8 = 15;
pub const TOAST_TXLOCK: u8 = 16;
/// The transmitter hit its time-out (TOT) and stopped.
pub const TOAST_TIMEOUT: u8 = 17;
/// PTT refused: the battery is too flat to transmit.
pub const TOAST_BATT: u8 = 18;
/// `#` is armed: the shortcut map shows until the next key.
pub const TOAST_KEYS: u8 = 19;
/// `#`4 picked a theme.
pub const TOAST_THEME: u8 = 20;
/// `#` `8` tone search: value 0 listening, 1 found (the side's tone), 2 none.
pub const TOAST_TONE: u8 = 21;
/// Side 2 in a scan took the channel out of the scan list ("Off").
pub const TOAST_SCAN: u8 = 22;
/// DTMF digits heard on receive (a caller's ID).
pub const TOAST_DTMF: u8 = 23;
/// The settings tiles shown where side B is while dual watch is off.
pub const PANEL: [u8; 6] = [TOAST_MODE, TOAST_BW, TOAST_POWER, TOAST_STEP, TOAST_SQL, TOAST_TXLOCK];


const DTMF_DIAL_MAX_DIGITS: usize = 16;

const POWER_SAVE_IDLE_TICKS: u16 = 1000;
const POWER_SAVE_AWAKE_TICKS: u16 = 10;
const POWER_SAVE_SLEEP_TICKS_PER_LEVEL: u16 = 10;

const BACKLIGHT_STEP_TICKS: u16 = 500;

/// S-meter readings are REG_67 / 2 moved by a per-band dBm
/// correction for the same chip (from another firmware), on a scale where
/// dBm = v - 170: under 108 MHz, 108-137, 137-174, 174-350, 350-400,
/// 400-470, and 470 MHz up. 2 m (-10 dB, 0 here) reads as it always did.
const RSSI_DBM_BASE: i16 = 160 + 10;
const DBM_BAND_EDGES_MHZ: [u16; 6] = [108, 137, 174, 350, 400, 470];
const DBM_BAND_CORR: [i8; 7] = [-5, -6, 0, 6, 3, 4, 9];

pub fn rssi_raw_to_dbm(raw: u16) -> i32 {
    raw as i32 - RSSI_DBM_BASE as i32
}

pub fn s_meter_level_of(dbm: i32) -> u8 {
    let pos = (-dbm).clamp(53, 141);
    if pos >= 93 {
        map(pos, 141, 93, 1, 9).clamp(1, 9) as u8
    } else {
        (9 + map(pos, 93, 53, 0, 4).clamp(0, 4)) as u8
    }
}

pub fn s_meter_s_number_of(dbm: i32) -> u8 {
    map((-dbm).clamp(53, 141), 141, 93, 1, 9).clamp(1, 9) as u8
}

pub fn s_meter_over_s9_of(dbm: i32) -> i32 {
    (93 - (-dbm).clamp(53, 141)).max(0)
}

const VOX_THRESHOLD_TABLE: [u8; 11] =
    [127, 52, 62, 72, 84, 95, 106, 117, 125, 132, 140];
const VOX_TX_HYSTERESIS: u8 = 8;
const VOX_HOLD_AFTER_RX_TICKS: u8 = 150;
const VOX_HOLD_AFTER_KEY_TICKS: u8 = 40;
const VOX_HOLD_AFTER_TX_FAIL_TICKS: u8 = 120;
const VOX_HOLD_AFTER_PTT_TICKS: u8 = 100;

const RTONE_HZ_DIV_10: [u16; 4] = [100, 145, 175, 210];

// Mode
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    Standby,
    AppMenu,
    Scan,
    ModeMenu,
    /// Frequencies heard on the VFO (`#` 6).
    History,
    RangeInput,
    /// running external app from spi flash
    External(u8),
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ChVfoMode {
    Vfo,
    Channel,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ChannelDisplayMode {
    Frequency,
    Name,
    NameFreq,
}

pub struct App<'a> {
    pub radio: Radio<'a>,
    chip_id: u16,
    keypad: Keypad<'a>,
    storage: Storage<'a>,
    flashlight: Flashlight<'a>,
    mode: Mode,
    sides: [side::Side; 2],
    settings: flash_map::Settings,
    launcher_index: usize,
    /// How many rows the app list has, from `launcher::open`.
    launcher_len: u8,
    /// Ticks (10 ms) a first digit in the app list waits for the second.
    menu_one: u8,
    pound_fn: bool,
    edit_tile: u8,
    chan_mode: u8,
    /// Name and short name of the selected band, read once when it's chosen.
    band_label: [u8; modes::BAND_LABEL],
    mode_menu_index: usize,
    range_lo_hz: u32,
    range_hi_hz: u32,
    range_stage: u8,
    range_err: bool,

    master: usize,
    watching: usize,

    last_signal_peak: Option<(u8, u8)>,
    signal_held: bool,

    input: DigitInput<VFO_INPUT_DIGITS>,
    key_lock: bool,
    transmitting: bool,
    tx_prohibited: bool,
    dual_hold_ticks: u16,
    tot_ticks: u32,

    key_idle_ticks: u16,
    vox_det_dly: u8,
    vox_work_dly: u8,
    vox_active: bool,
    rtone_sounding: bool,
    rtone_self_keyed: bool,

    /// The toast showing (`TOAST_*`) and its remaining 10 ms ticks.
    toast_kind: u8,
    /// The DTMF code showing (`dtmf_rx[dtmf_on]`, as text, 0 after its last
    /// digit) and the one coming in (the other half, `dtmf_run` digits so
    /// far): speech gives the decoder single false digits, a code sends its
    /// digits quickly.
    dtmf_rx: [[u8; 12]; 2],
    dtmf_on: u8,
    dtmf_run: u8,
    /// When the last digit was heard (`uptime::now32`).
    dtmf_at: u32,
    toast_ticks: u16,
    /// Tone search (`#` `8`): ticks left, the tone code read last time (it
    /// has to read the same twice) and how it ended (see TOAST_TONE).
    pub(super) tone_find: u16,
    tone_seen: u16,
    tone_state: u8,
    /// Runtime "current call target" override:
    /// sticky across PTTs, set by a 3-digit manual DTMF dial, cleared
    /// whenever the active channel changes. Falls back to the side's own
    /// `ani_target` (a contact-table index) when `None`.
    ani_target_override: Option<[u8; 3]>,
    /// `Some` while the standby DTMF dial input box (`*` key) is open;
    /// `None` the rest of the time (normal standby display).
    dtmf_dial: Option<DigitInput<DTMF_DIAL_MAX_DIGITS>>,

    battery_cal: [u8; addr::DEV_BATT_LEN],
    battery_bars: u8,
    battery_samples: [u16; 4],
    battery_tick: u8,
    /// Samples (one per ~0.23 s) before the charger watch starts again
    /// (after TX, a load, power-up; above 210 no readings at all, the hold
    /// after TX); 0x80 while charging | samples in a row a charger step
    /// away; and the reading that step is measured from, 0 none yet.
    batt_quiet: u8,
    batt_rise: u8,
    batt_ref: u16,

    rssi_raw: u8,
    /// `rssi_raw` with the per-band S-meter correction.
    rssi_cal: u8,
    /// The squelch screen's readings: the RSSI while closed, smoothed
    /// (the band's noise floor), and the chip's noise level.
    rssi_floor: u8,
    noise_raw: u8,
    history: history::History,
    /// Seconds since power on (`up_frac` 10 ms ticks not yet carried).
    up_secs: u32,
    up_frac: u16,
    /// Per side: `up_secs + 1` when its squelch was last open; 0 never.
    heard_at: [u32; 2],
    mic_level: u8,

    power_save: bool,
    ps_asleep: bool,
    ps_idle_ticks: u16,
    ps_cycle_ticks: u16,

    bl_idle_ticks: u16,

    scan: scan::ScanState,

    /// fm radio chip drvier
    /// keep for overlay::api_fm_*
    fm_radio: FmRadio<'a>,

    /// UTC seconds since 2000-01-01T00:00:00Z, `abi::UTC_NOT_SET` until
    /// somebody sets it
    utc_secs: u32,
    /// 10ms ticks not yet carried into `utc_secs`.
    utc_frac: u16,
}

impl<'a> App<'a> {
    #[allow(clippy::too_many_arguments)]
    #[inline(never)]
    pub fn new(
        radio: Radio<'a>,
        chip_id: u16,
        keypad: Keypad<'a>,
        mut storage: Storage<'a>,
        flashlight: Flashlight<'a>,
        fm_radio: FmRadio<'a>,
        default_cfg: ChannelConfig,
        syst: &mut SYST,
    ) -> Self {
        let vfo_payload = storage.load_vfo_raw();
        let settings = storage
            .load_settings()
            .unwrap_or(flash_map::Settings::DEFAULT);
        let battery_cal = storage.read_battery_calibration();

        let side0 =
            side::Side {
                vfo_chan: ChVfoMode::Vfo,
                channel_num: 0,
                freq_step: DEFAULT_STEP_INDEX,
                rx_freq_hz: default_cfg.freq_hz,
                tx_freq_hz: default_cfg.tx_freq_hz,
                reversed: false,
                rx_only: false,
                ani_target: None,
                scramble: 0,
                busy_lock: false,
                cfg: default_cfg,
                name: [0; 12],
                vfo_backup: flash_map::VfoMode::from_bytes(
                    &[0; addr::VFO_SIZE as usize],
                ),
            };
        // Plain data: a bitwise copy, not a derived clone (1.5 KB).
        let mut sides = [unsafe { core::ptr::read(&side0) }, side0];

        if let Some(buf) = vfo_payload {
            for (half, s) in sides.iter_mut().enumerate() {
                let bytes: [u8; addr::VFO_SIZE as usize] = buf[half
                    * addr::VFO_SIZE as usize
                    ..(half + 1) * addr::VFO_SIZE as usize]
                    .try_into()
                    .unwrap();
                let vfo = flash_map::VfoMode::from_bytes(&bytes);
                if vfo.freq_deci_hz() != 0 {
                    s.load_vfo(&vfo);
                }
            }
        }

        // Restore each side's last active mode (VFO vs Channel)
        let saved_state = storage.load_channel_state();
        if let Some(state) = saved_state {
            for (half, s) in sides.iter_mut().enumerate() {
                let is_channel = state[half * 3] != 0;
                let num = u16::from_le_bytes([
                    state[half * 3 + 1],
                    state[half * 3 + 2],
                ])
                .min(MAX_CHANNEL_NUM);
                if is_channel && !storage.is_channel_empty(num) {
                    let ch = storage.read_channel(num);
                    s.load_channel(num, &ch);
                }
            }
        }

        // First power-on: open on channel 1 rather than a bare VFO.
        if saved_state.is_none()
            && !storage.is_channel_empty(0)
        {
            let ch = storage.read_channel(0);
            for s in sides.iter_mut() {
                s.load_channel(0, &ch);
            }
        }

        let (chan_mode, range_lo_hz, range_hi_hz) = modes::restore(&settings, &mut storage);
        let band_label = modes::band_label(&mut storage, chan_mode).unwrap_or([0; modes::BAND_LABEL]);

        let mut app = App {
            radio,
            chip_id,
            keypad,
            storage,
            mode: Mode::Standby,
            sides,
            settings,
            launcher_index: 0,
            launcher_len: 1,
            menu_one: 0,
            pound_fn: false,
            edit_tile: 0,
            chan_mode,
            band_label,
            mode_menu_index: 0,
            range_lo_hz,
            range_hi_hz,
            range_stage: 0,
            range_err: false,
            master: 0,
            watching: 0,
            last_signal_peak: None,
            signal_held: false,
            input: DigitInput::new(),
            key_lock: false,
            transmitting: false,
            tx_prohibited: false,
            flashlight,
            dual_hold_ticks: DUAL_STANDBY_HOLD_TICKS,
            tot_ticks: 0,
            key_idle_ticks: 0,
            vox_det_dly: 0,
            vox_work_dly: 0,
            vox_active: false,
            rtone_sounding: false,
            rtone_self_keyed: false,
            toast_kind: 0,
            dtmf_rx: [[0; 12]; 2],
            dtmf_on: 0,
            dtmf_run: 0,
            dtmf_at: 0,
            tone_find: 0,
            tone_seen: 0,
            tone_state: 0,
            toast_ticks: 0,
            ani_target_override: None,
            dtmf_dial: None,
            battery_cal,
            battery_bars: 4,
            battery_samples: [0; 4],
            battery_tick: 0,
            batt_quiet: 24,
            batt_ref: 0,
            batt_rise: 0,
            rssi_raw: 0,
            rssi_cal: 0,
            rssi_floor: 0,
            noise_raw: 0,
            history: history::History::new(),
            up_secs: 0,
            up_frac: 0,
            heard_at: [0; 2],
            mic_level: 0,
            power_save: false,
            ps_asleep: false,
            ps_idle_ticks: POWER_SAVE_IDLE_TICKS,
            ps_cycle_ticks: 0,
            bl_idle_ticks: settings.backlight_time as u16
                * BACKLIGHT_STEP_TICKS,
            scan: scan::ScanState::new(),
            fm_radio,
            utc_secs: bf5rh_abi::UTC_NOT_SET,
            utc_frac: 0,
        };
        app.apply_settings_to_hw(syst);
        // Power on the receiver and tune it: nothing else does until a key.
        app.apply_watching_to_radio(syst);
        app
    }

    pub(crate) fn apply_settings_to_hw(&mut self, syst: &mut SYST) {
        let s = self.settings;
        self.radio.set_sql_level(syst, s.sql_level);
        self.radio.set_tail_elimination(s.tail_elimination);
        self.radio.set_rptrl(s.rptrl);
        self.radio.set_beeps_enabled(s.beeps_switch);
        self.radio.set_mic_gain_setting(s.boot_text_line2[10]);
        // Settings byte 69 (spare boot text): 1 = narrow is 6.25 kHz.
        self.radio.set_narrower(s.boot_text_line2[13] == 1);
        crate::drivers::st7735::set_night(s.boot_text_line2[14] % crate::drivers::st7735::THEMES);
        self.radio.set_roger_tone(RogerTone::from_u8(s.roger_tone));
        self.radio.set_rit_offset(s.rit_offset as i32 * 10);
        self.radio
            .set_tx_allowed(BandLock::from_u8(s.band_lock).tx_ranges());
        self.set_dual_standby(syst, s.dual_standby);
    }

    // UTC wall clock

    /// Seconds, or `UTC_NOT_SET`; apps read and set it (ACTIVITY LOG's TIME).
    /// Local time = UTC + this: settings byte 71 (spare boot text), the
    /// offset in half hours (-12 h to +14 h); anything else is UTC.
    pub fn tz_secs(&self) -> i32 {
        let h = self.settings.boot_text_line2[15] as i8 as i32;
        if (-24..=28).contains(&h) { h * 1800 } else { 0 }
    }

    pub fn utc(&self) -> u32 {
        self.utc_secs
    }
    pub fn set_utc(&mut self, secs: u32) {
        self.utc_secs = secs;
        self.utc_frac = 0;
    }

    /// `ticks` is 10ms units, same cadence as `poll_tot`. An unset clock stays
    /// unset rather than counting up from the epoch.
    pub fn poll_clock(&mut self, ticks: u16) {
        self.up_frac += ticks;
        while self.up_frac >= 100 {
            self.up_frac -= 100;
            self.up_secs += 1;
        }
        if self.utc_secs == bf5rh_abi::UTC_NOT_SET {
            return;
        }
        self.utc_frac += ticks;
        while self.utc_frac >= 100 {
            self.utc_frac -= 100;
            self.utc_secs = self.utc_secs.wrapping_add(1);
        }
    }

    // dual standby
#[inline(never)]
    pub fn set_dual_standby(&mut self, syst: &mut SYST, enabled: bool) {
        self.settings.dual_standby = enabled;
        self.dual_hold_ticks = DUAL_STANDBY_HOLD_TICKS;

        // force radio to watch current master side
        if !enabled && self.watching != self.master {
            self.watching = self.master;
            self.apply_watching_to_radio(syst);
        }
    }

    pub fn poll_dual_standby(&mut self, syst: &mut SYST, signal_present: bool) {
        if signal_present
            && !self.radio.is_monitor()
            && !matches!(self.mode, Mode::External(_))
        {
            let peak = match self.last_signal_peak {
                Some((_, peak)) if self.signal_held => peak.max(self.rssi_cal),
                _ => self.rssi_cal,
            };
            self.last_signal_peak = Some((self.watching as u8, peak));
            self.signal_held = true;
        } else {
            self.signal_held = false;
        }
        if !self.settings.dual_standby
            || self.mode != Mode::Standby
            || self.transmitting
            || self.tone_find != 0
        {
            return;
        }
        if self.power_save {
            return;
        }
        if self.radio.is_monitor() {
            if self.watching != self.master {
                self.watching = self.master;
                self.apply_watching_to_radio(syst);
            }
            self.dual_hold_ticks = DUAL_STANDBY_HOLD_TICKS;
            return;
        }
        if signal_present {
            // Audio heard: the reply hold. A carrier alone (tone not
            // matched) holds only while it lasts.
            self.dual_hold_ticks = if self.radio.audio_is_open() {
                DUAL_REPLY_HOLD_TICKS
            } else {
                self.dual_hold_ticks.max(DUAL_STANDBY_HOLD_TICKS)
            };
            return;
        }
        if self.dual_hold_ticks > 0 {
            self.dual_hold_ticks -= 1;
            return;
        }
        self.dual_hold_ticks = DUAL_STANDBY_HOLD_TICKS;
        self.watching = 1 - self.watching;
        self.apply_watching_to_radio(syst);
    }

    fn note_power_save_activity(&mut self, syst: &mut SYST) {
        if self.ps_asleep {
            self.radio.enter_rx(syst);
            self.ps_asleep = false;
        }
        self.power_save = false;
        self.ps_idle_ticks = POWER_SAVE_IDLE_TICKS;
        self.ps_cycle_ticks = 0;
    }

    pub fn power_save_is_asleep(&self) -> bool {
        self.ps_asleep
    }

    pub fn poll_power_save(&mut self, syst: &mut SYST) {
        if self.settings.save_level == 0
            || self.settings.vox_switch
            || self.mode != Mode::Standby
            || self.transmitting
        {
            if self.ps_idle_ticks != POWER_SAVE_IDLE_TICKS || self.ps_asleep {
                self.note_power_save_activity(syst);
            }
            return;
        }

        if !self.ps_asleep
            && (self.radio.rssi_open() || self.radio.audio_is_open())
        {
            self.power_save = false;
            self.ps_idle_ticks = POWER_SAVE_IDLE_TICKS;
            self.ps_cycle_ticks = 0;
            return;
        }

        if self.ps_idle_ticks > 0 {
            self.ps_idle_ticks -= 1;
            return;
        }

        self.power_save = true;
        if self.ps_cycle_ticks > 0 {
            self.ps_cycle_ticks -= 1;
            return;
        }

        if self.ps_asleep {
            self.radio.enter_rx(syst);
            self.ps_asleep = false;
            self.ps_cycle_ticks = POWER_SAVE_AWAKE_TICKS;
        } else {
            // About to sleep: if dual-standby is on, hand the *next* wake
            // to the other side. Only the cached config is pushed here,
            // the side we just woke up on already got its fair squelch
            // check during the awake window that's ending now.
            if self.settings.dual_standby {
                self.watching = 1 - self.watching;
                self.push_watching_config();
            }
            self.radio.rf_sleep(syst);
            self.ps_asleep = true;
            self.ps_cycle_ticks = self.settings.save_level as u16
                * POWER_SAVE_SLEEP_TICKS_PER_LEVEL;
        }
    }

    // backlight
    fn note_backlight_activity(&mut self) {
        self.bl_idle_ticks =
            self.settings.backlight_time as u16 * BACKLIGHT_STEP_TICKS;
    }

    pub fn poll_backlight(&mut self) {
        if self.radio.audio_is_open() {
            self.note_backlight_activity();
        }
        if self.bl_idle_ticks > 0 {
            self.bl_idle_ticks -= 1;
        }
    }

    pub fn backlight_should_be_on(&self) -> bool {
        self.transmitting
            || self.settings.backlight_time == 0
            || self.bl_idle_ticks > 0
    }

    /// The DTMF digits of the last burst heard.
    pub fn dtmf_text(&self) -> &str {
        channel_name_str(&self.dtmf_rx[(self.dtmf_on & 1) as usize])
    }

    /// Settings byte 55, the last of boot text line 1 (the callsign the
    /// apps send is 40-47): 1-3 dim the screen to 50, 25 or 10 %. Anything
    /// else, the stock CPS's text included, is full brightness (0).
    pub fn backlight_duty(&self) -> u16 {
        match self.settings.boot_text_line1[15] {
            1 => 50,
            2 => 25,
            3 => 10,
            _ => 0,
        }
    }

    // persistence
#[inline(never)]
    fn save_vfo(&mut self) {
        let mut buf = [0u8; 64];
        for (half, s) in self.sides.iter_mut().enumerate() {
            buf[half * 32..(half + 1) * 32]
                .copy_from_slice(&s.vfo_record().to_bytes());
        }
        self.storage.save_vfo_raw(&buf);
    }

#[inline(never)]
    fn save_settings(&mut self) {
        self.storage.save_settings(&self.settings);
    }

    pub fn save_channel_state(&mut self) {
        let mut buf = [0u8; 8];
        for (half, s) in self.sides.iter().enumerate() {
            buf[half * 3] = matches!(s.vfo_chan, ChVfoMode::Channel) as u8;
            let bytes = s.channel_num.to_le_bytes();
            buf[half * 3 + 1] = bytes[0];
            buf[half * 3 + 2] = bytes[1];
            buf[6 + half] = modulation_to_raw(s.cfg.modulation);
        }
        self.storage.save_channel_state(&buf);
    }

    pub(super) fn refresh_channel_display(&mut self, num: u16) {
        side_ops::refresh_channel_display(self, num);
    }

    fn load_channel_num(&mut self, num: u16) {
        side_ops::load_channel_num(self, num);
    }

    fn sync_watching_to_master(&mut self, syst: &mut SYST) {
        side_ops::sync_watching_to_master(self, syst);
    }

    // radio sync
    fn push_watching_config(&mut self) {
        side_ops::push_watching_config(self);
    }

    fn apply_watching_to_radio(&mut self, syst: &mut SYST) {
        side_ops::apply_watching_to_radio(self, syst);
    }

    // frequency / channel stepping
    fn step(&mut self, syst: &mut SYST, up: bool) {
        side_ops::step(self, syst, up);
    }

    fn commit_input(&mut self, syst: &mut SYST) {
        side_ops::commit_input(self, syst);
    }

    fn toggle_vfo_channel(&mut self, syst: &mut SYST) {
        side_ops::toggle_vfo_channel(self, syst);
    }

    fn switch_side(&mut self, syst: &mut SYST) {
        side_ops::switch_side(self, syst);
    }

    fn toggle_reverse(&mut self, syst: &mut SYST) {
        side_ops::toggle_reverse(self, syst);
    }

    fn toggle_power(&mut self, syst: &mut SYST) {
        side_ops::toggle_power(self, syst);
    }

    fn toggle_wide_narrow(&mut self, syst: &mut SYST) {
        side_ops::toggle_wide_narrow(self, syst);
    }

    fn toggle_modulation(&mut self, syst: &mut SYST) {
        side_ops::toggle_modulation(self, syst);
    }

    fn commit_side_change(&mut self, syst: &mut SYST) {
        side_ops::commit_side_change(self, syst);
    }

    // auto-lock
    fn reset_key_idle(&mut self) {
        // 5 s per step in ticks of ~10 ms (was * 50: under a second).
        self.key_idle_ticks = self.settings.key_auto_lock as u16 * 500;
    }

    pub fn poll_auto_lock(&mut self, syst: &mut SYST, rx_active: bool) {
        if self.settings.key_auto_lock == 0
            || self.key_lock
            || self.mode != Mode::Standby
            || self.transmitting
            || rx_active
        {
            return;
        }
        if self.key_idle_ticks > 0 {
            self.key_idle_ticks -= 1;
            if self.key_idle_ticks == 0 {
                self.key_lock = true;
                self.radio.play_beep(syst);
            }
        }
    }

    // VOX
    pub fn poll_vox(
        &mut self,
        syst: &mut SYST,
        mic_level: u8,
        rx_active: bool,
    ) {
        if self.vox_det_dly > 0 {
            self.vox_det_dly -= 1;
            // Refused by voice: no PTT release follows to end the notice.
            if self.vox_det_dly == 0 && self.settings.vox_switch {
                self.tx_prohibited = false;
            }
        }
        if self.vox_work_dly > 0 {
            self.vox_work_dly -= 1;
        }
        if !self.settings.vox_switch {
            return;
        }
        if self.mode != Mode::Standby || (!self.transmitting && rx_active) {
            self.vox_det_dly = VOX_HOLD_AFTER_RX_TICKS;
            return;
        }
        if self.vox_det_dly != 0 {
            return;
        }

        let level = self.settings.vox_level.clamp(1, 9) as usize;
        let mut threshold = VOX_THRESHOLD_TABLE[level];
        if self.transmitting {
            threshold = threshold.saturating_sub(VOX_TX_HYSTERESIS);
        }

        if mic_level > threshold {
            self.vox_work_dly = 50 + self.settings.vox_delay.min(15) * 10;
            if !self.transmitting {
                self.set_ptt(syst, true);
                if self.transmitting {
                    self.vox_active = true;
                } else {
                    self.vox_det_dly = VOX_HOLD_AFTER_TX_FAIL_TICKS;
                    self.vox_work_dly = 0;
                }
            }
        }
        if self.vox_active && self.vox_work_dly == 0 {
            self.vox_active = false;
            self.set_ptt(syst, false);
        }
    }

    // battery
    #[inline(never)]
    pub fn poll_battery(&mut self) {
        // One sample in 20 calls (~0.23 s): the four average over about a
        // second, so speaker current dips don't move the bars.
        self.battery_tick = (self.battery_tick + 1) % 80;
        if self.battery_tick % 20 != 0 {
            return;
        }
        // The pack sags under the PA: no readings while transmitting and
        // for about 10 s after, so the bars don't drop on every over; and
        // no charger watch for about a minute, as it recovers. One
        // counter: the first 45 of its 255 samples are the hold.
        if self.transmitting {
            self.batt_quiet = 255;
            self.batt_ref = 0;
            return;
        }
        if self.batt_quiet > 210 {
            self.batt_quiet -= 1;
            return;
        }
        self.battery_samples[self.battery_tick as usize / 20] =
            self.radio.read_battery_raw();
        let v = self.battery_raw12_avg();
        self.battery_bars = self.bars_for((v >> 4) as u8);

        // Charging: no charger pin is known, so it's read from the voltage.
        // A sister radio's went up 65 mV within a second of the charger
        // going in, and down as much when it came out; a battery on its own
        // drifts far slower. The speaker, the flashlight and the apps load
        // the pack too: no watch then, nor for some 3 s after.
        let charging = self.batt_rise >= 0x80;
        if self.radio.audio_is_open()
            || self.flashlight.is_on()
            || matches!(self.mode, Mode::External(_))
        {
            self.batt_quiet = self.batt_quiet.max(12);
            if !charging {
                self.batt_ref = 0;
            }
        }
        if self.batt_quiet > 0 {
            self.batt_quiet -= 1;
            self.batt_rise &= 0x80;
            return;
        }
        if self.batt_ref == 0 {
            self.batt_ref = v;
        }
        let (low, high) = if charging { (v, self.batt_ref) } else { (self.batt_ref, v) };
        if high >= low + CHARGER_STEP {
            self.batt_rise += 1;
            // Six samples in a row, about 1.4 s.
            if self.batt_rise & 0x7F == 6 {
                self.batt_rise = !self.batt_rise & 0x80;
                self.batt_ref = v;
            }
            return;
        }
        self.batt_rise &= 0x80;
        // What the next step is measured from: charging, the highest yet;
        // else it follows the pack, up at most ~3 mV a second.
        if v > self.batt_ref {
            if charging {
                self.batt_ref = v;
            } else if self.battery_tick == 0 {
                self.batt_ref += 1;
            }
        } else if v < self.batt_ref && !charging {
            self.batt_ref -= 1;
        }
    }

    pub fn init_battery_samples(&mut self) {
        for i in 0..4 {
            self.battery_samples[i] = self.radio.read_battery_raw();
        }
        self.battery_bars = self.bars_for((self.battery_samples[3] >> 4) as u8);
    }

    /// The calibration table's six steps sit at about 0, 5, 15, 30, 65 and
    /// 100+ % of a 2S Li-ion pack (6.2, 6.4, 6.7, 7.1, 7.7, 8.9 V on the
    /// stock table): the bars light at t2 (~12 %), t3 (~30 %), halfway
    /// from t3 to t4 (~47 %) and t4 (~65 %), so two bars mean about half.
    /// The old t1..t4 showed two bars on an almost flat pack. With
    /// hysteresis: a lit bar goes out 3 counts (~0.15 V) under its step,
    /// an unlit one lights 3 over it.
    fn bars_for(&self, raw: u8) -> u8 {
        let t = &self.battery_cal;
        let steps = [t[2], t[3], ((t[3] as u16 + t[4] as u16) / 2) as u8, t[4]];
        let mut n = 0;
        for k in 0..4u8 {
            let lit = k < self.battery_bars;
            let step = steps[k as usize] as i16;
            if raw as i16 > if lit { step - 3 } else { step + 3 } {
                n += 1;
            }
        }
        n
    }

    pub fn battery_raw12_avg(&self) -> u16 {
        let sum: u32 = self.battery_samples.iter().map(|&v| v as u32).sum();
        (sum / 4) as u16
    }

    /// The icon's fill: the bars, or while charging a fill that climbs
    /// one bar about a second (as 0x80 | step, so the icon knows to colour it).
    pub fn battery_bars(&self) -> u8 {
        if self.batt_rise >= 0x80 {
            0x80 | (self.up_secs % 5) as u8
        } else {
            self.battery_bars
        }
    }


    pub fn set_rssi_raw(&mut self, val: u8, noise: u8) {
        self.rssi_raw = val;
        // The S-meter's copy, for the band the reading was taken on. Real
        // readings sit far from both ends of the byte, so the add can't wrap.
        let mhz = (self.radio.freq_hz() / 1_000_000) as u16;
        let mut band = 0;
        while band < 6 && mhz >= DBM_BAND_EDGES_MHZ[band] {
            band += 1;
        }
        let cal = val.wrapping_add(DBM_BAND_CORR[band] as u8);
        // Each repaint of the meter is heard while the speaker is on: then a
        // jump of over 12 dB shows at once, one of over 4 dB about twice a
        // second, less not at all.
        let hold = if crate::hal::uptime::now() & 0xC00 == 0 { 4 } else { 12 };
        if !self.radio.audio_is_open() || cal.abs_diff(self.rssi_cal) > hold {
            self.rssi_cal = cal;
        }
        self.noise_raw = noise;
        if !self.radio.audio_is_open() {
            let f = self.rssi_floor as u16;
            self.rssi_floor = if f == 0 { val } else { ((f * 7 + val as u16) / 8) as u8 };
        }
    }

    /// For the squelch screen: signal, floor (both dBm + 160), noise, the
    /// open threshold (REG_67 scale: dBm = v / 2 - 160) and noise ceiling.
    pub fn squelch_readings(&self) -> (u8, u8, u8, u8, u8) {
        let (open, ceil) = self.radio.squelch_thresholds();
        (self.rssi_raw, self.rssi_floor, self.noise_raw, open, ceil)
    }

    pub fn rssi_dbm(&self) -> i32 {
        rssi_raw_to_dbm(self.rssi_cal as u16)
    }

    pub fn last_signal_peak(&self) -> Option<(usize, i32)> {
        self.last_signal_peak
            .map(|(side, raw)| (side as usize, rssi_raw_to_dbm(raw as u16)))
    }

    pub fn s_meter_level(&self) -> u8 {
        s_meter_level_of(self.rssi_dbm())
    }

    pub fn s_meter_s_number(&self) -> u8 {
        s_meter_s_number_of(self.rssi_dbm())
    }

    pub fn s_meter_over_s9_dbm(&self) -> i32 {
        s_meter_over_s9_of(self.rssi_dbm())
    }

    pub fn mic_level(&self) -> u8 {
        self.mic_level
    }

    pub fn set_mic_level(&mut self, level: u8) {
        self.mic_level = level;
    }

    pub(super) fn toast(&mut self, kind: u8) {
        // A different setting's pending save happens first, not never.
        if kind != self.toast_kind {
            self.end_toast();
        }
        self.toast_kind = kind;
        // The squelch screen stays up longer: it's for watching the signal.
        self.toast_ticks = if kind == TOAST_SQL { TOAST_TICKS * 3 } else { TOAST_TICKS };
    }

    /// Ends the toast now (and so a squelch adjustment, which is saved).
    pub(super) fn end_toast(&mut self) {
        // Whatever is left: the squelch screen stays up three times longer.
        self.poll_toast(u16::MAX);
    }

#[inline(never)]
    pub fn poll_toast(&mut self, ticks: u16) {
        if self.toast_ticks == 0 {
            return;
        }
        self.toast_ticks = self.toast_ticks.saturating_sub(ticks);
        // A setting changed from the keypad is written once, when it settles.
        if self.toast_ticks == 0 {
            match self.toast_kind {
                TOAST_STEP => self.save_vfo(),
                TOAST_SQL | TOAST_SAVE..=TOAST_TOT => self.save_settings(),
                _ => {}
            }
        }
    }

    /// The toast as `kind << 8 | value` (0: none), for drawing and for
    /// noticing a change.
#[inline(never)]
    pub fn toast_code(&self) -> u16 {
        if self.pound_fn {
            return (TOAST_KEYS as u16) << 8;
        }
        if self.toast_ticks == 0 {
            return 0;
        }
        (self.toast_kind as u16) << 8 | self.setting_value(self.toast_kind) as u16
    }

    /// The current value of keypad setting `kind` (a TOAST_* kind).
    #[inline(never)]
    pub fn setting_value(&self, kind: u8) -> u8 {
        let m = self.master;
        match kind {
            TOAST_SQL => self.settings.sql_level,
            TOAST_LOCK => self.key_lock as u8,
            TOAST_POWER => self.side_power(m) as u8,
            TOAST_BW => self.side_wide_band(m) as u8,
            TOAST_MONITOR => self.radio.is_monitor() as u8,
            TOAST_REVERSE => self.side_reversed(m) as u8,
            TOAST_MODE => self.side_modulation(m) as u8,
            TOAST_STEP => self.sides[m].freq_step,
            TOAST_SAVE => self.settings.save_level,
            TOAST_VOX => self.settings.vox_switch as u8,
            TOAST_ABR => self.settings.backlight_time,
            TOAST_TDR => self.settings.dual_standby as u8,
            TOAST_TOT => self.settings.tot_level,
            TOAST_TXLOCK => self.sides[m].rx_only as u8,
            TOAST_THEME => crate::drivers::st7735::night(),
            TOAST_TONE => self.tone_state,
            // Changes with every digit, so that each one is drawn.
            TOAST_DTMF => self.dtmf_at as u8,
            _ => 0,
        }
    }

    /// Which settings tile is being edited, 1-6 (0: none).
    pub fn edit_tile(&self) -> u8 {
        self.edit_tile
    }

    /// Steps the keypad setting `kind` up or down (toggles just flip),
    /// applies it at once and shows it. False if `kind` isn't adjustable.
#[inline(never)]
    pub(super) fn adjust(&mut self, syst: &mut SYST, kind: u8, up: bool) -> bool {
        fn lvl(v: u8, up: bool, max: u8) -> u8 {
            if up { (v + 1).min(max) } else { v.saturating_sub(1) }
        }
        let st = &mut self.settings;
        match kind {
            TOAST_SQL => {
                st.sql_level = lvl(st.sql_level, up, 9);
                self.radio.set_sql_level(syst, st.sql_level);
            }
            TOAST_STEP => {
                let s = &mut self.sides[self.master];
                let n = STEP_LIST_DECI_HZ.len() as u8;
                s.freq_step = (s.freq_step + if up { 1 } else { n - 1 }) % n;
            }
            TOAST_POWER => self.toggle_power(syst),
            TOAST_BW => self.toggle_wide_narrow(syst),
            TOAST_SAVE => st.save_level = lvl(st.save_level, up, 4),
            TOAST_VOX => st.vox_switch = !st.vox_switch,
            TOAST_ABR => st.backlight_time = lvl(st.backlight_time, up, 4),
            TOAST_TDR => {
                let on = !st.dual_standby;
                self.set_dual_standby(syst, on);
            }
            TOAST_MODE => self.toggle_modulation(syst),
            TOAST_TOT => st.tot_level = lvl(st.tot_level, up, 12),
            // Memory channels only: written to the channel at once.
            TOAST_TXLOCK => {
                let s = &self.sides[self.master];
                if s.vfo_chan != ChVfoMode::Channel {
                    return false;
                }
                let (num, lock) = (s.channel_num, !s.rx_only);
                let mut ch = self.storage.read_channel(num);
                ch.set_tx_lock(lock);
                self.storage.write_channel_rmw(num, &ch);
                self.refresh_channel_display(num);
            }
            _ => return false,
        }
        self.toast(kind);
        true
    }

    // key dispatch
    pub fn poll_keys(&mut self, syst: &mut SYST) {
        self.keypad.poll(syst);
        while let Some(ev) = self.keypad.pop_event() {
            keys::dispatch(self, syst, ev);
        }
    }

    /// A 1, 2 or 3 typed in the app list with no second digit in time opens
    /// that app: the row it picked.
    pub fn poll_menu_one(&mut self, syst: &mut SYST, ticks: u16) {
        if self.menu_one == 0 {
            return;
        }
        self.menu_one = (self.menu_one as u16).saturating_sub(ticks) as u8;
        let index = self.launcher_index;
        if self.menu_one == 0 && matches!(self.mode, Mode::AppMenu) && launcher::is_available_at(self, index) {
            overlay::enter(self, syst, index as u8);
        }
    }

    pub fn launcher_index(&self) -> usize {
        self.launcher_index
    }

    pub fn launcher_item_count(&self) -> usize {
        self.launcher_len as usize
    }

    pub fn launcher_label_at(
        &mut self,
        index: usize,
        w: &mut dyn crate::ui::Out,
    ) {
        launcher::label_at(self, index, w);
    }

    pub fn launcher_available_at(&mut self, index: usize) -> bool {
        launcher::is_available_at(self, index)
    }

    pub fn chip_id(&self) -> u16 {
        self.chip_id
    }

    // PTT
    pub fn set_ptt(&mut self, syst: &mut SYST, pressed: bool) {
        tx::set_ptt(self, syst, pressed);
    }

    pub fn poll_tot(&mut self, syst: &mut SYST, ticks: u16) {
        tx::poll_tot(self, syst, ticks);
    }

    // getters
    pub fn mode(&self) -> Mode {
        self.mode
    }

    pub fn is_transmitting(&self) -> bool {
        self.transmitting
    }
    pub fn tx_prohibited(&self) -> bool {
        self.tx_prohibited
    }

    pub fn is_key_locked(&self) -> bool {
        self.key_lock
    }
    pub fn vox_enabled(&self) -> bool {
        self.settings.vox_switch
    }
    pub fn master_index(&self) -> usize {
        self.master
    }
    pub fn master_freq_hz(&self) -> u32 {
        self.sides[self.master].cfg.freq_hz
    }
    pub fn side_freq_hz(&self, index: usize) -> u32 {
        self.sides[index].cfg.freq_hz
    }
    pub fn side_tx_freq_hz(&self, index: usize) -> u32 {
        self.sides[index].cfg.tx_freq_hz
    }
    pub fn side_is_channel_mode(&self, index: usize) -> bool {
        self.sides[index].vfo_chan == ChVfoMode::Channel
    }
    pub fn side_channel_num(&self, index: usize) -> u16 {
        self.sides[index].channel_num
    }
    pub fn side_subaudio_rx(&self, index: usize) -> SubAudio {
        self.sides[index].cfg.subaudio_rx
    }
    pub fn side_subaudio_tx(&self, index: usize) -> SubAudio {
        self.sides[index].cfg.subaudio_tx
    }
    pub fn side_power(&self, index: usize) -> Power {
        self.sides[index].cfg.power
    }
    pub fn side_modulation(&self, index: usize) -> Modulation {
        self.sides[index].cfg.modulation
    }
    pub fn side_wide_band(&self, index: usize) -> bool {
        self.sides[index].cfg.wide_band
    }
    pub fn narrower(&self) -> bool {
        self.settings.boot_text_line2[13] == 1
    }
    pub fn side_rx_only(&self, index: usize) -> bool {
        self.sides[index].rx_only
    }
    pub fn side_reversed(&self, index: usize) -> bool {
        self.sides[index].reversed
    }
    /// Repeater shift direction: 0 = off/simplex, 1 = `+`, 2 = `-`.
    pub fn side_freq_dir(&self, index: usize) -> u8 {
        self.sides[index].shift_dir_offset().0
    }
    pub fn side_offset_hz(&self, index: usize) -> u32 {
        self.sides[index].shift_dir_offset().1
    }
    /// Trimmed channel name, `""` in VFO mode or for an unnamed channel.
    pub fn side_name_str(&self, index: usize) -> &str {
        channel_name_str(&self.sides[index].name)
    }
    pub fn watching_index(&self) -> usize {
        self.watching
    }
    pub fn radio_mut(&mut self) -> &mut Radio<'a> {
        &mut self.radio
    }
    pub fn storage_mut(&mut self) -> &mut Storage<'a> {
        &mut self.storage
    }
    pub fn fm_radio_mut(&mut self) -> &mut FmRadio<'a> {
        &mut self.fm_radio
    }
    #[inline(never)]
    pub fn poll_squelch(&mut self, syst: &mut SYST, db: u8) {
        let was = self.radio.audio_is_open();
        let status = self.radio.poll_squelch(syst, db);
        let opened = self.radio.audio_is_open() && !was;
        let dtmf = self.radio.take_dtmf(syst, status);
        // Only on the main screen (or its scan): an app holding the receiver
        // may be tuned anywhere, not on the side's frequency.
        if !matches!(self.mode, Mode::Standby | Mode::Scan) {
            return;
        }
        // Shown from the third digit less than half a second after the last.
        if let Some(d) = dtmf {
            let now = crate::hal::uptime::now32();
            if now.wrapping_sub(self.dtmf_at) > 5000 {
                self.dtmf_run = 0;
                self.dtmf_rx[((self.dtmf_on ^ 1) & 1) as usize] = [0; 12];
            }
            self.dtmf_at = now;
            let n = self.dtmf_run;
            self.dtmf_run = n.saturating_add(1);
            // Written to the half not showing, which the third digit shows.
            let half = &mut self.dtmf_rx[((self.dtmf_on ^ (n < 3) as u8) & 1) as usize];
            if let Some(c) = half.get_mut(n as usize) {
                *c = b"0123456789ABCD*#"[d as usize & 15];
            }
            if n >= 2 {
                self.dtmf_on ^= (n == 2) as u8;
                self.toast(TOAST_DTMF);
            }
        }
        if opened {
            history::heard(self);
        }
        if self.radio.audio_is_open() && !self.transmitting {
            self.heard_at[self.watching] = self.up_secs + 1;
        }
    }
    /// Seconds since side `i` last heard a signal, if it has since power on.
    pub fn side_heard_ago(&self, i: usize) -> Option<u32> {
        let t = self.heard_at[i];
        (t != 0).then(|| self.up_secs + 1 - t)
    }

    pub fn poll_scan(&mut self, syst: &mut SYST) {
        side_ops::poll_tone_find(self, syst);
        scan::poll(self, syst);
    }
    pub fn scan_direction_up(&self) -> bool {
        scan::direction_up(self)
    }
    pub fn rssi_open(&self) -> bool {
        self.radio.rssi_open()
    }
    pub fn audio_open(&self) -> bool {
        self.radio.audio_is_open()
    }
    pub fn is_monitor(&self) -> bool {
        self.radio.is_monitor()
    }
    /// The priority channel's number from 0, if one is set.
    pub fn priority_channel(&self) -> Option<u16> {
        scan::priority(self).checked_sub(1)
    }
    pub fn dual_standby_enabled(&self) -> bool {
        self.settings.dual_standby
    }
    pub fn power_save_active(&self) -> bool {
        self.power_save
    }
    pub fn tx_elapsed_seconds(&self) -> u32 {
        self.tot_ticks / TICKS_PER_SECOND as u32
    }
    /// Seconds of transmit left before the time-out (None: TOT off).
    pub fn tx_time_left(&self) -> Option<u32> {
        if self.settings.tot_level == 0 {
            return None;
        }
        Some((self.settings.tot_seconds() as u32).saturating_sub(self.tx_elapsed_seconds()))
    }
    /// Too flat to transmit: at or under the calibration's lowest battery
    /// step (about 6.2 V) the TX current can brown the radio out. A blank
    /// calibration (steps not rising) never refuses.
    pub fn battery_too_low(&self) -> bool {
        let t = &self.battery_cal;
        t[0] < t[1] && (self.battery_raw12_avg() >> 4) as u8 <= t[0]
    }
    pub fn channel_display_mode(&self) -> ChannelDisplayMode {
        channel_display_mode_from_u8(self.settings.channel_display_mode)
    }

    pub fn freq_input_len(&self) -> usize {
        if matches!(self.sides[self.master].vfo_chan, ChVfoMode::Vfo) {
            self.input.len
        } else {
            0
        }
    }

    pub fn freq_input_digit(&self, idx: usize) -> u8 {
        self.input.digits[idx]
    }

    pub fn channel_input_len(&self) -> usize {
        if matches!(self.sides[self.master].vfo_chan, ChVfoMode::Channel) {
            self.input.len
        } else {
            0
        }
    }

    pub fn dtmf_dial_active(&self) -> bool {
        self.dtmf_dial.is_some()
    }

    pub fn dtmf_dial_len(&self) -> usize {
        self.dtmf_dial.as_ref().map_or(0, |d| d.len)
    }

    pub fn dtmf_dial_digit(&self, idx: usize) -> u8 {
        self.dtmf_dial.as_ref().map_or(0, |d| d.digits[idx])
    }

    pub fn dtmf_dial_capacity(&self) -> usize {
        DTMF_DIAL_MAX_DIGITS
    }
}

pub(crate) use modes::{band_count, band_label, label_str, menu_row, BAND_NAME, PRESETS};
