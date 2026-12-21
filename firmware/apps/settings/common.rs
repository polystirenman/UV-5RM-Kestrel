#![allow(dead_code)]

use bf5rh_abi::{Api, AppEvent, AppResult, ListRow};

use crate::MY_SEG;

pub const KIND_SINGLE: u8 = 2;
pub const KIND_REPEAT: u8 = 4;
pub const KEY_DIGIT0: u8 = 0;
pub const KEY_ASTERISK: u8 = 10;
pub const KEY_MENU: u8 = 12;
pub const KEY_EXIT: u8 = 13;
pub const KEY_UP: u8 = 14;
pub const KEY_DOWN: u8 = 15;

pub const SETTINGS_BYTES: usize = 168;
/// Night red flag inside `boot_text_and_tune` (wire byte 70).
const NIGHT_AT: usize = 30;
pub const SIDE_CFG_BYTES: usize = 17;
pub const VISIBLE_ROWS: usize = 8;

pub const COORD_NOT_SET: i32 = i32::MAX;
pub const RIT_STEP_HZ: i32 = 10;
pub const BATTERY_CAL_REFERENCE_CV: u32 = 760;
// Must match the firmware's table in src/app/mod.rs.
// 833 is the 8.33 kHz airband step.
pub const STEP_LIST_DECI_HZ: [u32; 10] =
    [250, 500, 625, 833, 1000, 1250, 2000, 2500, 5000, 10000];
pub const RTONE_HZ_DIV_10: [u16; 4] = [100, 145, 175, 210];
pub const CONTACT_COUNT: i32 = 20;
/// Mic gain lives in settings byte 66, past the boot text the logo screen doesn't use.
/// 0 is the default level, the same as 127; 1 to 128 are register values 0 to 127.
#[cfg(feature = "g_radio")]
const MIC_GAIN_AT: usize = 66 - 40;
/// Settings byte 69: 1 = narrow channels are 6.25 kHz ("narrower"),
/// anything else 12.5 kHz. The firmware reads the same byte.
#[cfg(feature = "g_radio")]
const NFM_AT: usize = 69 - 40;
pub const SUBAUDIO_MAX_INDEX: i32 = 259;

// segments

pub const SEG_MENU: u8 = 0;
pub const SEG_RADIO: u8 = 1;
pub const SEG_SYSTEM: u8 = 2;

pub const GROUP_SEG: [u8; 7] = [
    SEG_RADIO,  // Channel
    SEG_RADIO,  // Radio
    SEG_MENU,   // Sig
    SEG_MENU,   // Display
    SEG_MENU,   // Keys
    SEG_MENU,   // Ani
    SEG_SYSTEM, // System
];

/// `true` when this segment compiled the items of group `gi`.
const fn have_group(gi: usize) -> bool {
    match gi {
        0 | 1 => cfg!(feature = "g_radio"),
        2 => cfg!(feature = "g_audio"),
        3 => cfg!(feature = "g_disp"),
        4 => cfg!(feature = "g_keys"),
        5 => cfg!(feature = "g_ani"),
        _ => cfg!(feature = "g_system"),
    }
}

pub const fn assert_seg_features() {
    let mut gi = 0;
    while gi < GROUP_SEG.len() {
        assert!(
            have_group(gi) == (GROUP_SEG[gi] == MY_SEG),
            "segment feature list disagrees with GROUP_SEG"
        );
        gi += 1;
    }
}

// handoff

const HANDOFF_MAGIC: u8 = 0xA5;
const ACT_GROUPS: u8 = 0;
const ACT_ITEMS: u8 = 1;

fn handoff_put(api: &Api, group: usize, action: u8) {
    let buf = [HANDOFF_MAGIC, group as u8, action];
    let _ = (api.handoff_write)(buf.as_ptr(), buf.len() as u16);
}

fn handoff_take(api: &Api) -> Option<(usize, u8)> {
    let mut buf = [0u8; 3];
    let n = (api.handoff_read)(buf.as_mut_ptr(), buf.len() as u16);
    if n < 3 || buf[0] != HANDOFF_MAGIC || buf[1] as usize >= GROUP_SEG.len() {
        return None;
    }
    Some((buf[1] as usize, buf[2]))
}

// misc

pub static mut API_PTR: *const Api = core::ptr::null();

fn digit_value(key: u8) -> Option<u8> {
    if key <= 9 {
        Some(key)
    } else {
        None
    }
}

fn clamp_step(cur: i32, up: bool, lo: i32, hi: i32) -> i32 {
    if up {
        (cur + 1).min(hi)
    } else {
        (cur - 1).max(lo)
    }
}

fn wrap_step(cur: i32, up: bool, lo: i32, hi: i32) -> i32 {
    if up {
        if cur >= hi {
            lo
        } else {
            cur + 1
        }
    } else if cur <= lo {
        hi
    } else {
        cur - 1
    }
}

// digit input

pub struct DigitInput<const N: usize> {
    digits: [u8; N],
    len: usize,
}

impl<const N: usize> DigitInput<N> {
    const fn new() -> Self {
        DigitInput {
            digits: [0; N],
            len: 0,
        }
    }
    fn clear(&mut self) {
        self.len = 0;
    }
    fn is_empty(&self) -> bool {
        self.len == 0
    }
    fn is_full(&self) -> bool {
        self.len == N
    }
    fn push(&mut self, digit: u8) {
        if self.len < N {
            self.digits[self.len] = digit;
            self.len += 1;
        }
    }
    fn backspace(&mut self) {
        self.len = self.len.saturating_sub(1);
    }
    fn value(&self) -> u32 {
        let mut v: u32 = 0;
        for i in 0..N {
            let d = if i < self.len {
                self.digits[i] as u32
            } else {
                0
            };
            v = v * 10 + d;
        }
        v
    }
    fn write_display_into(&self, int_digits: usize, out: &mut [u8]) -> usize {
        let mut idx = 0;
        for i in 0..N {
            if i == int_digits {
                out[idx] = b'.';
                idx += 1;
            }
            out[idx] = if i < self.len {
                self.digits[i] + b'0'
            } else {
                b'-'
            };
            idx += 1;
        }
        idx
    }
}

// blobs

#[derive(Clone, Copy)]
pub struct Settings {
    sql_level: u8,
    tail_elimination: bool,
    busy_lock: bool,
    tx_forbid: bool,
    key_auto_lock: u8,
    dual_standby: bool,
    vox_switch: bool,
    vox_level: u8,
    tot_level: u8,
    beeps_switch: bool,
    roger_tone: u8,
    scramble_level: u8,
    rtone: u8,
    scan_mode: u8,
    rit_offset: i8,
    save_level: u8,
    backlight_time: u8,
    channel_display_mode: u8,
    ani_tx: bool,
    rptrl: u8,
    vox_delay: u8,
    battery_cal_raw: u16,
    side1_short: u8,
    side1_long: u8,
    side2_short: u8,
    side2_long: u8,
    band_short: u8,
    band_long: u8,
    band_lock: u8,
    boot_display_mode: u8,
    boot_sound_enabled: bool,
    obs_lat: i32,
    obs_lon: i32,
    boot_text_and_tune: [u8; SETTINGS_BYTES - 40],
}

impl Settings {
    fn from_bytes(buf: &[u8; SETTINGS_BYTES]) -> Settings {
        let mut boot_text_and_tune = [0u8; SETTINGS_BYTES - 40];
        boot_text_and_tune.copy_from_slice(&buf[40..SETTINGS_BYTES]);
        Settings {
            sql_level: buf[0],
            tail_elimination: buf[1] != 0,
            busy_lock: buf[2] != 0,
            tx_forbid: buf[3] != 0,
            key_auto_lock: buf[4],
            dual_standby: buf[5] != 0,
            vox_switch: buf[6] != 0,
            vox_level: buf[7],
            tot_level: buf[8],
            beeps_switch: buf[9] != 0,
            roger_tone: buf[10],
            scramble_level: buf[11],
            rtone: buf[12],
            scan_mode: buf[13],
            rit_offset: buf[14] as i8,
            save_level: buf[15],
            backlight_time: buf[16],
            channel_display_mode: buf[17],
            ani_tx: buf[18] != 0,
            rptrl: buf[19],
            vox_delay: buf[20],
            battery_cal_raw: u16::from_le_bytes([buf[21], buf[22]]),
            side1_short: buf[23],
            side1_long: buf[24],
            side2_short: buf[25],
            side2_long: buf[26],
            band_short: buf[27],
            band_long: buf[28],
            band_lock: buf[29],
            boot_display_mode: buf[30],
            boot_sound_enabled: buf[31] != 0,
            obs_lat: i32::from_le_bytes([buf[32], buf[33], buf[34], buf[35]]),
            obs_lon: i32::from_le_bytes([buf[36], buf[37], buf[38], buf[39]]),
            boot_text_and_tune,
        }
    }

    fn to_bytes(self) -> [u8; SETTINGS_BYTES] {
        let mut buf = [0u8; SETTINGS_BYTES];
        buf[0] = self.sql_level;
        buf[1] = self.tail_elimination as u8;
        buf[2] = self.busy_lock as u8;
        buf[3] = self.tx_forbid as u8;
        buf[4] = self.key_auto_lock;
        buf[5] = self.dual_standby as u8;
        buf[6] = self.vox_switch as u8;
        buf[7] = self.vox_level;
        buf[8] = self.tot_level;
        buf[9] = self.beeps_switch as u8;
        buf[10] = self.roger_tone;
        buf[11] = self.scramble_level;
        buf[12] = self.rtone;
        buf[13] = self.scan_mode;
        buf[14] = self.rit_offset as u8;
        buf[15] = self.save_level;
        buf[16] = self.backlight_time;
        buf[17] = self.channel_display_mode;
        buf[18] = self.ani_tx as u8;
        buf[19] = self.rptrl;
        buf[20] = self.vox_delay;
        buf[21..23].copy_from_slice(&self.battery_cal_raw.to_le_bytes());
        buf[23] = self.side1_short;
        buf[24] = self.side1_long;
        buf[25] = self.side2_short;
        buf[26] = self.side2_long;
        buf[27] = self.band_short;
        buf[28] = self.band_long;
        buf[29] = self.band_lock;
        buf[30] = self.boot_display_mode;
        buf[31] = self.boot_sound_enabled as u8;
        buf[32..36].copy_from_slice(&self.obs_lat.to_le_bytes());
        buf[36..40].copy_from_slice(&self.obs_lon.to_le_bytes());
        buf[40..SETTINGS_BYTES].copy_from_slice(&self.boot_text_and_tune);
        buf
    }
}

fn read_settings(api: &Api) -> Settings {
    let mut buf = [0u8; SETTINGS_BYTES];
    (api.settings_read)(buf.as_mut_ptr(), SETTINGS_BYTES as u16);
    Settings::from_bytes(&buf)
}

fn preview_settings(api: &Api, s: &Settings) {
    let buf = s.to_bytes();
    let _ = (api.settings_preview)(buf.as_ptr(), SETTINGS_BYTES as u16);
}

fn commit_settings(api: &Api, s: &Settings) {
    let buf = s.to_bytes();
    let _ = (api.settings_commit)(buf.as_ptr(), SETTINGS_BYTES as u16);
}

#[derive(Clone, Copy)]
pub struct SideCfg {
    wide_band: bool,
    power_raw: u8,
    subaudio_rx_code: u16,
    subaudio_tx_code: u16,
    freq_dir: u8,
    offset_hz: u32,
    ani_target: i16,
    freq_step: u8,
    scramble: u8,
    busy_lock: bool,
    scan_add: bool,
}

impl SideCfg {
    fn from_bytes(buf: &[u8; SIDE_CFG_BYTES]) -> SideCfg {
        SideCfg {
            wide_band: buf[0] != 0,
            power_raw: buf[1],
            subaudio_rx_code: u16::from_le_bytes([buf[2], buf[3]]),
            subaudio_tx_code: u16::from_le_bytes([buf[4], buf[5]]),
            freq_dir: buf[6],
            offset_hz: u32::from_le_bytes([buf[7], buf[8], buf[9], buf[10]]),
            ani_target: i16::from_le_bytes([buf[11], buf[12]]),
            freq_step: buf[13],
            scramble: buf[14],
            busy_lock: buf[15] != 0,
            scan_add: buf[16] != 0,
        }
    }

    fn to_bytes(self) -> [u8; SIDE_CFG_BYTES] {
        let mut buf = [0u8; SIDE_CFG_BYTES];
        buf[0] = self.wide_band as u8;
        buf[1] = self.power_raw;
        buf[2..4].copy_from_slice(&self.subaudio_rx_code.to_le_bytes());
        buf[4..6].copy_from_slice(&self.subaudio_tx_code.to_le_bytes());
        buf[6] = self.freq_dir;
        buf[7..11].copy_from_slice(&self.offset_hz.to_le_bytes());
        buf[11..13].copy_from_slice(&self.ani_target.to_le_bytes());
        buf[13] = self.freq_step;
        buf[14] = self.scramble;
        buf[15] = self.busy_lock as u8;
        buf[16] = self.scan_add as u8;
        buf
    }
}

fn read_side_cfg(api: &Api) -> SideCfg {
    let mut buf = [0u8; SIDE_CFG_BYTES];
    (api.side_cfg_read)(buf.as_mut_ptr(), SIDE_CFG_BYTES as u16);
    SideCfg::from_bytes(&buf)
}

fn write_side_cfg(api: &Api, s: &SideCfg) {
    let buf = s.to_bytes();
    let _ = (api.side_cfg_write)(buf.as_ptr(), SIDE_CFG_BYTES as u16);
}

// items

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum SettingItem {
    Sql,
    Step,
    Tot,
    Tdr,
    Save,
    Mic,
    ChScan,
    Abr,
    BusyLock,
    TxForbid,
    Wn,
    TxPr,
    RxCts,
    TxCts,
    Sftd,
    Offse,
    Beep,
    AutoLk,
    Night,
    #[cfg(feature = "g_disp")]
    Tz,
    #[cfg(feature = "g_disp")]
    Bright,
    Vox,
    VoxLv,
    VoxDly,
    Scrm,
    Rtone,
    Tail,
    Rptrl,
    Roge,
    ScanMd,
    Rit,
    ChDisp,
    #[cfg(feature = "g_radio")]
    Nfm,
    AniTx,
    AniCall,
    Side1Short,
    Side1Long,
    Side2Short,
    Side2Long,
    BandLong,
    BootMode,
    BootSnd,
    BattCal,
    FLock,
    Lat,
    Lon,
    Info,
    ChipId,
    Reset,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum SettingsGroup {
    Channel,
    Radio,
    Sig,
    Display,
    Keys,
    Ani,
    System,
}

pub const SETTINGS_GROUPS: [SettingsGroup; 7] = [
    SettingsGroup::Channel,
    SettingsGroup::Radio,
    SettingsGroup::Sig,
    SettingsGroup::Display,
    SettingsGroup::Keys,
    SettingsGroup::Ani,
    SettingsGroup::System,
];

impl SettingsGroup {
    fn label(self) -> &'static str {
        match self {
            SettingsGroup::Channel => "This channel",
            SettingsGroup::Radio => "All channels",
            SettingsGroup::Sig => "Audio",
            SettingsGroup::Display => "Display",
            SettingsGroup::Keys => "Keys",
            SettingsGroup::Ani => "ANI",
            SettingsGroup::System => "System",
        }
    }

    fn items(self) -> &'static [SettingItem] {
        use SettingItem::*;
        match self {
            #[cfg(feature = "g_radio")]
            SettingsGroup::Channel => &[Wn, TxPr, RxCts, TxCts, Sftd, Offse, Scrm, BusyLock, ChScan],
            #[cfg(feature = "g_radio")]
            SettingsGroup::Radio => &[
                Sql, Mic, Step, Tot, Tdr, Save, TxForbid, ScanMd, Rit, Nfm,
            ],
            #[cfg(feature = "g_audio")]
            SettingsGroup::Sig => {
                &[Beep, Vox, VoxLv, VoxDly, Rtone, Tail, Rptrl, Roge]
            }
            #[cfg(feature = "g_disp")]
            SettingsGroup::Display => &[Abr, Bright, AutoLk, Night, Tz, ChDisp],
            #[cfg(feature = "g_keys")]
            // No "Band short": a press of BAND always opens the band list.
            SettingsGroup::Keys => &[
                Side1Short, Side1Long, Side2Short, Side2Long, BandLong,
            ],
            #[cfg(feature = "g_ani")]
            SettingsGroup::Ani => &[AniTx, AniCall],
            #[cfg(feature = "g_system")]
            SettingsGroup::System => &[
                // No boot screen or tune in this firmware any more.
                FLock, Lat, Lon, BattCal, Info, ChipId, Reset,
            ],
            #[allow(unreachable_patterns)]
            _ => &[],
        }
    }
}

impl SettingItem {
    /// Help: one line about the selected setting, shown in
    /// the hint bar.
    fn help(self) -> &'static str {
        use SettingItem::*;
        match self {
            #[cfg(feature = "g_radio")]
            Wn => "Wide or narrow",
            #[cfg(feature = "g_radio")]
            TxPr => "TX power",
            #[cfg(feature = "g_radio")]
            RxCts => "RX tone/DCS",
            #[cfg(feature = "g_radio")]
            TxCts => "TX tone/DCS",
            #[cfg(feature = "g_radio")]
            Sftd => "Shift + or -",
            #[cfg(feature = "g_radio")]
            Offse => "Shift amount",
            #[cfg(feature = "g_radio")]
            Scrm => "Voice scrambler",
            #[cfg(feature = "g_radio")]
            BusyLock => "No TX when busy",
            #[cfg(feature = "g_radio")]
            ChScan => "Scan this one",
            #[cfg(feature = "g_radio")]
            Sql => "Squelch, 0 = open",
            #[cfg(feature = "g_radio")]
            Mic => "Mic gain",
            #[cfg(feature = "g_radio")]
            Step => "Tuning step",
            #[cfg(feature = "g_radio")]
            Tot => "TX time limit",
            #[cfg(feature = "g_radio")]
            Tdr => "Dual watch",
            #[cfg(feature = "g_radio")]
            Save => "Battery saver",
            #[cfg(feature = "g_radio")]
            TxForbid => "No transmit",
            #[cfg(feature = "g_radio")]
            ScanMd => "Scan resume",
            #[cfg(feature = "g_radio")]
            Rit => "RX fine tune",
            #[cfg(feature = "g_radio")]
            Nfm => "Narrow channel width",
            #[cfg(feature = "g_disp")]
            ChDisp => "Channel display",
            #[cfg(feature = "g_audio")]
            Beep => "Key beeps",
            #[cfg(feature = "g_audio")]
            Vox => "Talk without PTT",
            #[cfg(feature = "g_audio")]
            VoxLv => "VOX sensitivity",
            #[cfg(feature = "g_audio")]
            VoxDly => "VOX hang time",
            #[cfg(feature = "g_audio")]
            Rtone => "Repeater tone burst",
            #[cfg(feature = "g_audio")]
            Tail => "Remove squelch tail",
            #[cfg(feature = "g_audio")]
            Rptrl => "Remove repeater tail",
            #[cfg(feature = "g_audio")]
            Roge => "Beep when you stop talking",
            #[cfg(feature = "g_disp")]
            Abr => "Backlight time",
            #[cfg(feature = "g_disp")]
            Bright => "Screen brightness",
            #[cfg(feature = "g_disp")]
            AutoLk => "Auto keypad lock",
            #[cfg(feature = "g_disp")]
            Night => "Screen colours, also #4",
            #[cfg(feature = "g_disp")]
            Tz => "Local = UTC + this, FM sets it",
            #[cfg(feature = "g_keys")]
            Side1Short => "Side key 1 press",
            #[cfg(feature = "g_keys")]
            Side1Long => "Side key 1 hold",
            #[cfg(feature = "g_keys")]
            Side2Short => "Side key 2 press",
            #[cfg(feature = "g_keys")]
            Side2Long => "Side key 2 hold",
            #[cfg(feature = "g_keys")]
            BandLong => "Band key hold",
            #[cfg(feature = "g_ani")]
            AniTx => "When your ID is sent",
            #[cfg(feature = "g_ani")]
            AniCall => "Contact your ANI calls",
            #[cfg(feature = "g_system")]
            FLock => "Bands you may transmit on",
            #[cfg(feature = "g_system")]
            Lat => "Latitude: Satellite, Locator",
            #[cfg(feature = "g_system")]
            Lon => "Longitude: Satellite, Locator",
            #[cfg(feature = "g_system")]
            BattCal => "Trim the battery reading",
            #[cfg(feature = "g_system")]
            Info => "Firmware version",
            #[cfg(feature = "g_system")]
            ChipId => "Radio chip ID",
            #[cfg(feature = "g_system")]
            Reset => "Erase settings, keep channels",
            #[allow(unreachable_patterns)]
            _ => "",
        }
    }

    fn label(self) -> &'static str {
        use SettingItem::*;
        match self {
            #[cfg(feature = "g_radio")]
            Sql => "SQL",
            #[cfg(feature = "g_radio")]
            Mic => "Mic gain",
            #[cfg(feature = "g_radio")]
            ChScan => "Scan",
            #[cfg(feature = "g_radio")]
            Step => "Step",
            #[cfg(feature = "g_radio")]
            Tot => "TOT",
            #[cfg(feature = "g_radio")]
            Tdr => "TDR",
            #[cfg(feature = "g_radio")]
            Save => "Save",
            #[cfg(feature = "g_radio")]
            BusyLock => "Busy lock",
            #[cfg(feature = "g_radio")]
            TxForbid => "No TX",
            #[cfg(feature = "g_radio")]
            Wn => "W/N",
            #[cfg(feature = "g_radio")]
            TxPr => "Power",
            #[cfg(feature = "g_radio")]
            RxCts => "RX tone",
            #[cfg(feature = "g_radio")]
            TxCts => "TX tone",
            #[cfg(feature = "g_radio")]
            Sftd => "Shift",
            #[cfg(feature = "g_radio")]
            Offse => "Offset",
            #[cfg(feature = "g_radio")]
            Scrm => "Scramble",
            #[cfg(feature = "g_radio")]
            ScanMd => "Scan mode",
            #[cfg(feature = "g_radio")]
            Rit => "RIT",
            #[cfg(feature = "g_radio")]
            Nfm => "Narrow",
            #[cfg(feature = "g_disp")]
            ChDisp => "Channels",

            #[cfg(feature = "g_audio")]
            Beep => "Beep",
            #[cfg(feature = "g_audio")]
            Vox => "VOX",
            #[cfg(feature = "g_audio")]
            VoxLv => "VOX level",
            #[cfg(feature = "g_audio")]
            VoxDly => "VOX delay",
            #[cfg(feature = "g_audio")]
            Rtone => "Tone burst",
            #[cfg(feature = "g_audio")]
            Tail => "STE",
            #[cfg(feature = "g_audio")]
            Rptrl => "Rpt tail",
            #[cfg(feature = "g_audio")]
            Roge => "Roger",

            #[cfg(feature = "g_disp")]
            Abr => "Backlight",
            #[cfg(feature = "g_disp")]
            Bright => "Brightness",
            #[cfg(feature = "g_disp")]
            AutoLk => "Auto lock",
            #[cfg(feature = "g_disp")]
            Night => "Theme",
            #[cfg(feature = "g_disp")]
            Tz => "Time zone",

            #[cfg(feature = "g_keys")]
            Side1Short => "S1 short",
            #[cfg(feature = "g_keys")]
            Side1Long => "S1 long",
            #[cfg(feature = "g_keys")]
            Side2Short => "S2 short",
            #[cfg(feature = "g_keys")]
            Side2Long => "S2 long",
            #[cfg(feature = "g_keys")]
            BandLong => "Band long",

            #[cfg(feature = "g_ani")]
            AniTx => "ANI TX",
            #[cfg(feature = "g_ani")]
            AniCall => "Call",

            #[cfg(feature = "g_system")]
            FLock => "Band lock",
            #[cfg(feature = "g_system")]
            Lat => "Lat",
            #[cfg(feature = "g_system")]
            Lon => "Lon",
            #[cfg(feature = "g_system")]
            BattCal => "Batt cal",
            #[cfg(feature = "g_system")]
            BootMode => "Boot logo",
            #[cfg(feature = "g_system")]
            BootSnd => "Boot beep",
            #[cfg(feature = "g_system")]
            Info => "Version",
            #[cfg(feature = "g_system")]
            ChipId => "Chip ID",
            #[cfg(feature = "g_system")]
            Reset => "Reset",

            #[allow(unreachable_patterns)]
            _ => "",
        }
    }

    fn is_scalar(self) -> bool {
        !matches!(
            self,
            SettingItem::Offse
                | SettingItem::BattCal
                | SettingItem::Lat
                | SettingItem::Lon
                | SettingItem::Info
                | SettingItem::ChipId
                | SettingItem::Reset
        )
    }

    /// RAM-only, lives in `side_cfg` (not the persisted `Settings` blob).
    fn is_side_cfg(self) -> bool {
        matches!(
            self,
            SettingItem::Step
                | SettingItem::Scrm
                | SettingItem::BusyLock
                | SettingItem::ChScan
                | SettingItem::Wn
                | SettingItem::TxPr
                | SettingItem::RxCts
                | SettingItem::TxCts
                | SettingItem::Sftd
                | SettingItem::Offse
                | SettingItem::AniCall
        )
    }
}

#[cfg(feature = "g_radio")]
fn power_label(raw: u8) -> &'static str {
    match raw {
        2 => "MID",
        1 => "LOW",
        _ => "HIGH",
    }
}

#[cfg(feature = "g_keys")]
fn key_function_label(v: u8) -> &'static str {
    match v {
        1 => "Wide/narrow",
        2 => "Monitor",
        3 => "Mode",
        4 => "TX tone",
        5 => "Scanner",
        6 => "Scan",
        7 => "Power",
        8 => "Light",
        10 => "Reverse",
        _ => "None",
    }
}

#[cfg(feature = "g_system")]
fn band_lock_label(v: u8) -> &'static str {
    match v {
        1 => "FCC ham",
        2 => "GB ham",
        3 => "400-430",
        4 => "400-438",
        5 => "PMR446",
        6 => "GMRS/FRS",
        7 => "CA ham",
        8 => "All lock",
        9 => "Unlock",
        _ => "CE ham",
    }
}

// state

pub struct ItemsState {
    group: SettingsGroup,
    index: usize,
    editing: bool,
    snapshot: i32,
    info_page: u8,
    settings: Settings,
    side_cfg: SideCfg,
    offset_input: DigitInput<7>,
    battery_input: DigitInput<3>,
    lat_input: DigitInput<6>,
    lon_input: DigitInput<7>,
    lat_neg: bool,
    lon_neg: bool,
}

impl ItemsState {
    fn new(api: &Api, group: SettingsGroup) -> ItemsState {
        ItemsState {
            group,
            index: 0,
            editing: false,
            snapshot: 0,
            info_page: 0,
            settings: read_settings(api),
            side_cfg: read_side_cfg(api),
            offset_input: DigitInput::new(),
            battery_input: DigitInput::new(),
            lat_input: DigitInput::new(),
            lon_input: DigitInput::new(),
            lat_neg: false,
            lon_neg: false,
        }
    }

    fn item(&self) -> SettingItem {
        self.group.items()[self.index]
    }

    fn is_editing(&self, index: usize) -> bool {
        self.editing && self.index == index
    }

    fn group_pos(&self) -> usize {
        let mut i = 0;
        while i < SETTINGS_GROUPS.len() {
            if SETTINGS_GROUPS[i] == self.group {
                return i;
            }
            i += 1;
        }
        0
    }
}

enum Phase {
    Groups {
        index: usize,
    },
    Items(ItemsState),
    /// hand off to segment `.0`; `key` turns this into `AppResult::Chain`
    Chain(u8),
    Exit,
}

struct State {
    phase: Phase,
}

static mut STATE: State = State {
    phase: Phase::Groups { index: 0 },
};

// entry

#[no_mangle]
pub extern "C" fn app_entry(api: &Api, ev: AppEvent) -> AppResult {
    unsafe {
        API_PTR = api as *const Api;
    }
    match ev {
        AppEvent::Enter => enter(api),
        AppEvent::Key { id, kind } => key(api, kind, id),
        AppEvent::Tick { .. } => AppResult::Continue,
        AppEvent::Draw => draw(api),
        AppEvent::Leave => AppResult::Continue,
    }
}

fn enter(api: &Api) -> AppResult {
    unsafe { HELP_KEY = u16::MAX };
    let phase = match handoff_take(api) {
        None => Phase::Groups { index: 0 },
        Some((gi, ACT_GROUPS)) => Phase::Groups { index: gi },
        Some((gi, _)) => {
            let group = SETTINGS_GROUPS[gi];
            if group.items().is_empty() {
                handoff_put(api, gi, ACT_GROUPS);
                return AppResult::Chain(SEG_MENU);
            }
            Phase::Items(ItemsState::new(api, group))
        }
    };
    unsafe {
        STATE.phase = phase;
    }
    AppResult::Continue
}

fn key(api: &Api, kind: u8, id: u8) -> AppResult {
    unsafe {
        let state = &mut *core::ptr::addr_of_mut!(STATE);
        let phase =
            core::mem::replace(&mut state.phase, Phase::Groups { index: 0 });
        state.phase = match phase {
            Phase::Groups { index } => dispatch_groups(api, kind, id, index),
            Phase::Items(st) => dispatch_items(api, kind, id, st),
            other => other,
        };
        match state.phase {
            Phase::Exit => return AppResult::Exit,
            Phase::Chain(seg) => return AppResult::Chain(seg),
            _ => {}
        }
    }
    AppResult::Continue
}

fn open_group(api: &Api, gi: usize) -> Phase {
    let seg = GROUP_SEG[gi];
    if seg == MY_SEG {
        Phase::Items(ItemsState::new(api, SETTINGS_GROUPS[gi]))
    } else {
        handoff_put(api, gi, ACT_ITEMS);
        Phase::Chain(seg)
    }
}

fn back_to_groups(api: &Api, gi: usize) -> Phase {
    if MY_SEG == SEG_MENU {
        Phase::Groups { index: gi }
    } else {
        handoff_put(api, gi, ACT_GROUPS);
        Phase::Chain(SEG_MENU)
    }
}

fn dispatch_groups(api: &Api, kind: u8, id: u8, index: usize) -> Phase {
    if kind != KIND_SINGLE && kind != KIND_REPEAT {
        return Phase::Groups { index };
    }
    let len = SETTINGS_GROUPS.len();
    match id {
        KEY_UP => Phase::Groups {
            index: (index + len - 1) % len,
        },
        KEY_DOWN => Phase::Groups {
            index: (index + 1) % len,
        },
        KEY_MENU if kind == KIND_SINGLE => open_group(api, index),
        KEY_EXIT if kind == KIND_SINGLE => Phase::Exit,
        // A row's number (1-9, 0 for the tenth) opens it.
        d if d <= 9 && kind == KIND_SINGLE && (d as usize + 9) % 10 < len => {
            open_group(api, (d as usize + 9) % 10)
        }
        _ => Phase::Groups { index },
    }
}

fn dispatch_items(api: &Api, kind: u8, id: u8, mut st: ItemsState) -> Phase {
    let item = st.item();

    #[cfg(feature = "g_radio")]
    if st.editing && item == SettingItem::Offse {
        dispatch_offset_input(api, kind, id, &mut st);
        return Phase::Items(st);
    }
    #[cfg(feature = "g_system")]
    if st.editing && item == SettingItem::BattCal {
        dispatch_battery_input(api, kind, id, &mut st);
        return Phase::Items(st);
    }
    #[cfg(feature = "g_system")]
    if st.editing && matches!(item, SettingItem::Lat | SettingItem::Lon) {
        dispatch_coord_input(api, kind, id, item == SettingItem::Lat, &mut st);
        return Phase::Items(st);
    }

    if let Some(phase) = dispatch_items_scalar(api, kind, id, item, &mut st) {
        return phase;
    }
    Phase::Items(st)
}

fn dispatch_items_scalar(
    api: &Api,
    kind: u8,
    id: u8,
    item: SettingItem,
    st: &mut ItemsState,
) -> Option<Phase> {
    if kind != KIND_SINGLE && kind != KIND_REPEAT {
        return None;
    }
    match id {
        KEY_UP | KEY_DOWN => {
            let up = id == KEY_UP;
            if !st.editing {
                let len = st.group.items().len();
                st.index = if up {
                    (st.index + len - 1) % len
                } else {
                    (st.index + 1) % len
                };
            } else if item == SettingItem::Info {
                st.info_page ^= 1;
            } else if item != SettingItem::Reset {
                adjust(api, st, item, up);
            }
        }
        KEY_DIGIT0 if kind == KIND_SINGLE && st.editing && item.is_scalar() => {
            apply(api, st, item, scalar_floor(item));
        }
        // Not editing: a row's number picks it and starts editing it.
        d if d <= 9 && kind == KIND_SINGLE && !st.editing => {
            let i = (d as usize + 9) % 10;
            if i < st.group.items().len() {
                st.index = i;
                return dispatch_items_scalar(api, kind, KEY_MENU, st.item(), st);
            }
        }
        KEY_MENU if kind == KIND_SINGLE => {
            if !st.editing {
                match item {
                    #[cfg(feature = "g_radio")]
                    SettingItem::Offse => st.offset_input.clear(),
                    #[cfg(feature = "g_system")]
                    SettingItem::BattCal => st.battery_input.clear(),
                    #[cfg(feature = "g_system")]
                    SettingItem::Lat => {
                        st.lat_input.clear();
                        let v = st.settings.obs_lat;
                        st.lat_neg = v != COORD_NOT_SET && v < 0;
                    }
                    #[cfg(feature = "g_system")]
                    SettingItem::Lon => {
                        st.lon_input.clear();
                        let v = st.settings.obs_lon;
                        st.lon_neg = v != COORD_NOT_SET && v < 0;
                    }
                    _ => st.snapshot = current_value(api, st, item),
                }
                st.editing = true;
            } else if item == SettingItem::Reset {
                (api.factory_reset)();
            } else {
                st.editing = false;
                if item != SettingItem::Info
                    && item != SettingItem::ChipId
                    && !item.is_side_cfg()
                {
                    commit_settings(api, &st.settings);
                } else {
                    save_channel_item(api, st, item);
                }
            }
        }
        KEY_EXIT if kind == KIND_SINGLE => {
            if st.editing {
                if item != SettingItem::Info
                    && item != SettingItem::ChipId
                    && item != SettingItem::Reset
                {
                    apply(api, st, item, st.snapshot);
                }
                st.editing = false;
            } else {
                return Some(back_to_groups(api, st.group_pos()));
            }
        }
        _ => {}
    }
    None
}

/// Writes one confirmed setting to the channel showing, so it survives switching
/// channels and restarting. In frequency mode the firmware already saves it, and this
/// does nothing. A receive-only channel stays receive-only: its blank transmit
/// frequency is never filled in from here.
#[cfg(feature = "g_radio")]
fn save_channel_item(api: &Api, st: &ItemsState, item: SettingItem) {
    let shown = (api.settings_get)(8);
    if shown == 0 {
        return;
    }
    let num = (shown - 1) as u16;
    let mut r = [0u8; 32];
    if !(api.chan_read)(num, r.as_mut_ptr(), 32) {
        return;
    }
    match item {
        SettingItem::Wn => {
            if st.side_cfg.wide_band {
                r[15] &= !0x40;
            } else {
                r[15] |= 0x40;
            }
        }
        SettingItem::TxPr => r[14] = st.side_cfg.power_raw,
        SettingItem::Scrm => {
            r[16] = if st.side_cfg.scramble == 0 { 0xFF } else { st.side_cfg.scramble }
        }
        SettingItem::BusyLock => {
            if st.side_cfg.busy_lock {
                r[15] |= 0x08;
            } else {
                r[15] &= !0x08;
            }
        }
        SettingItem::ChScan => {
            if st.side_cfg.scan_add {
                r[15] |= 0x04;
            } else {
                r[15] &= !0x04;
            }
        }
        SettingItem::RxCts => r[8..10].copy_from_slice(&st.side_cfg.subaudio_rx_code.to_le_bytes()),
        SettingItem::TxCts => r[10..12].copy_from_slice(&st.side_cfg.subaudio_tx_code.to_le_bytes()),
        SettingItem::Sftd | SettingItem::Offse => {
            if r[4..8] == [0xFF; 4] {
                return;
            }
            let rx_hz = bcd_to_tens_of_hz(&r[0..4]) * 10;
            let tx_hz = match st.side_cfg.freq_dir {
                1 => rx_hz.saturating_add(st.side_cfg.offset_hz),
                2 => rx_hz.saturating_sub(st.side_cfg.offset_hz),
                _ => rx_hz,
            };
            tens_of_hz_to_bcd(tx_hz / 10, &mut r[4..8]);
        }
        _ => return,
    }
    let _ = (api.chan_write)(num, r.as_ptr(), 32);
}

#[cfg(not(feature = "g_radio"))]
fn save_channel_item(_: &Api, _: &ItemsState, _: SettingItem) {}

/// Channel frequencies are 8 BCD digits in units of 10 Hz, low byte first.
#[cfg(feature = "g_radio")]
fn bcd_to_tens_of_hz(b: &[u8]) -> u32 {
    let mut v = 0;
    for &byte in b.iter().rev() {
        v = v * 100 + (byte >> 4) as u32 * 10 + (byte & 0x0F) as u32;
    }
    v
}

#[cfg(feature = "g_radio")]
fn tens_of_hz_to_bcd(mut v: u32, out: &mut [u8]) {
    for byte in out.iter_mut() {
        let two = v % 100;
        *byte = ((two / 10) << 4 | (two % 10)) as u8;
        v /= 100;
    }
}

#[cfg(feature = "g_radio")]
fn dispatch_offset_input(api: &Api, kind: u8, id: u8, st: &mut ItemsState) {
    if kind != KIND_SINGLE {
        return;
    }
    if let Some(digit) = digit_value(id) {
        st.offset_input.push(digit);
        if st.offset_input.is_full() {
            commit_offset_input(api, st);
        }
        return;
    }
    match id {
        KEY_MENU => commit_offset_input(api, st),
        KEY_EXIT if st.offset_input.is_empty() => {
            st.editing = false;
        }
        KEY_EXIT => st.offset_input.backspace(),
        _ => {}
    }
}

#[cfg(feature = "g_radio")]
fn commit_offset_input(api: &Api, st: &mut ItemsState) {
    if !st.offset_input.is_empty() {
        let hz = st.offset_input.value() * 100;
        apply(api, st, SettingItem::Offse, hz as i32);
        save_channel_item(api, st, SettingItem::Offse);
    }
    st.offset_input.clear();
    st.editing = false;
}

#[cfg(feature = "g_system")]
fn dispatch_battery_input(api: &Api, kind: u8, id: u8, st: &mut ItemsState) {
    if kind != KIND_SINGLE {
        return;
    }
    if let Some(digit) = digit_value(id) {
        st.battery_input.push(digit);
        if st.battery_input.is_full() {
            commit_battery_input(api, st);
        }
        return;
    }
    match id {
        KEY_MENU => commit_battery_input(api, st),
        KEY_EXIT if st.battery_input.is_empty() => st.editing = false,
        KEY_EXIT => st.battery_input.backspace(),
        _ => {}
    }
}

#[cfg(feature = "g_system")]
fn commit_battery_input(api: &Api, st: &mut ItemsState) {
    let entered_cv = st.battery_input.value();
    let raw12 = (api.battery_raw12_avg)() as u32;
    if entered_cv > 0 {
        if let Some(new_cal) =
            (raw12 * BATTERY_CAL_REFERENCE_CV).checked_div(entered_cv)
        {
            apply(
                api,
                st,
                SettingItem::BattCal,
                new_cal.clamp(1, u16::MAX as u32) as i32,
            );
            commit_settings(api, &st.settings);
        }
    }
    st.battery_input.clear();
    st.editing = false;
}

#[cfg(feature = "g_system")]
fn dispatch_coord_input(
    api: &Api,
    kind: u8,
    id: u8,
    is_lat: bool,
    st: &mut ItemsState,
) {
    if kind != KIND_SINGLE {
        return;
    }
    if let Some(digit) = digit_value(id) {
        if is_lat {
            st.lat_input.push(digit);
        } else {
            st.lon_input.push(digit);
        }
        return;
    }
    let empty = if is_lat {
        st.lat_input.is_empty()
    } else {
        st.lon_input.is_empty()
    };
    match id {
        // * or UP/DOWN: the other hemisphere (N/S, E/W).
        KEY_ASTERISK | KEY_UP | KEY_DOWN => {
            if is_lat {
                st.lat_neg = !st.lat_neg;
            } else {
                st.lon_neg = !st.lon_neg;
            }
        }
        KEY_MENU => commit_coord_input(api, is_lat, st),
        KEY_EXIT if empty => st.editing = false,
        KEY_EXIT => {
            if is_lat {
                st.lat_input.backspace();
            } else {
                st.lon_input.backspace();
            }
        }
        _ => {}
    }
}

#[cfg(feature = "g_system")]
fn commit_coord_input(api: &Api, is_lat: bool, st: &mut ItemsState) {
    let (typed, degrees, limit, neg, item) = if is_lat {
        (
            !st.lat_input.is_empty(),
            st.lat_input.value(),
            90_00000,
            st.lat_neg,
            SettingItem::Lat,
        )
    } else {
        (
            !st.lon_input.is_empty(),
            st.lon_input.value(),
            180_00000,
            st.lon_neg,
            SettingItem::Lon,
        )
    };
    let old = if is_lat { st.settings.obs_lat } else { st.settings.obs_lon };
    if typed {
        let mag = (degrees as i32).saturating_mul(10).min(limit);
        apply(api, st, item, if neg { -mag } else { mag });
        commit_settings(api, &st.settings);
    } else if old != COORD_NOT_SET && old != 0 && (old < 0) != neg {
        // Only the hemisphere changed: keep the number.
        apply(api, st, item, -old);
        commit_settings(api, &st.settings);
    }
    if is_lat {
        st.lat_input.clear();
    } else {
        st.lon_input.clear();
    }
    st.editing = false;
}

// value logic

fn current_value(api: &Api, st: &ItemsState, item: SettingItem) -> i32 {
    use SettingItem::*;
    let _ = api;
    match item {
        #[cfg(feature = "g_radio")]
        Sql => st.settings.sql_level as i32,
        #[cfg(feature = "g_radio")]
        Mic => {
            let v = st.settings.boot_text_and_tune[MIC_GAIN_AT];
            if v <= 128 {
                v as i32
            } else {
                0
            }
        }
        #[cfg(feature = "g_radio")]
        Step => st.side_cfg.freq_step as i32,
        #[cfg(feature = "g_radio")]
        Tot => st.settings.tot_level as i32,
        #[cfg(feature = "g_radio")]
        Tdr => st.settings.dual_standby as i32,
        #[cfg(feature = "g_radio")]
        BusyLock => st.side_cfg.busy_lock as i32,
        #[cfg(feature = "g_radio")]
        ChScan => st.side_cfg.scan_add as i32,
        #[cfg(feature = "g_radio")]
        TxForbid => st.settings.tx_forbid as i32,
        #[cfg(feature = "g_radio")]
        Wn => (!st.side_cfg.wide_band) as i32,
        #[cfg(feature = "g_radio")]
        TxPr => st.side_cfg.power_raw as i32,
        #[cfg(feature = "g_radio")]
        RxCts => (api.subaudio_index_of_code)(st.side_cfg.subaudio_rx_code),
        #[cfg(feature = "g_radio")]
        TxCts => (api.subaudio_index_of_code)(st.side_cfg.subaudio_tx_code),
        #[cfg(feature = "g_radio")]
        Scrm => st.side_cfg.scramble as i32,
        #[cfg(feature = "g_radio")]
        Sftd => st.side_cfg.freq_dir as i32,
        #[cfg(feature = "g_radio")]
        Offse => st.side_cfg.offset_hz as i32,
        #[cfg(feature = "g_radio")]
        ScanMd => st.settings.scan_mode as i32,
        #[cfg(feature = "g_radio")]
        Rit => st.settings.rit_offset as i32,
        #[cfg(feature = "g_radio")]
        Save => st.settings.save_level as i32,
        #[cfg(feature = "g_radio")]
        Nfm => (st.settings.boot_text_and_tune[NFM_AT] == 1) as i32,
        #[cfg(feature = "g_disp")]
        ChDisp => st.settings.channel_display_mode as i32,

        #[cfg(feature = "g_audio")]
        Beep => st.settings.beeps_switch as i32,
        #[cfg(feature = "g_audio")]
        Roge => st.settings.roger_tone as i32,
        #[cfg(feature = "g_audio")]
        Vox => st.settings.vox_switch as i32,
        #[cfg(feature = "g_audio")]
        VoxLv => st.settings.vox_level as i32,
        #[cfg(feature = "g_audio")]
        VoxDly => st.settings.vox_delay as i32,
        #[cfg(feature = "g_audio")]
        Rtone => st.settings.rtone as i32,
        #[cfg(feature = "g_audio")]
        Tail => st.settings.tail_elimination as i32,
        #[cfg(feature = "g_audio")]
        Rptrl => st.settings.rptrl as i32,

        #[cfg(feature = "g_disp")]
        AutoLk => st.settings.key_auto_lock as i32,
        // Theme: settings byte 70 (boot text line 2, byte 14), as #4.
        #[cfg(feature = "g_disp")]
        Night => (st.settings.boot_text_and_tune[NIGHT_AT] % 6) as i32,
        #[cfg(feature = "g_disp")]
        Tz => (st.settings.boot_text_and_tune[NIGHT_AT + 1] as i8 as i32).clamp(-24, 28),
        #[cfg(feature = "g_disp")]
        Abr => st.settings.backlight_time as i32,
        // Brightness: settings byte 55, the last of boot text line 1 (the
        // callsign, 40-47, is the other apps'): 1-3 dim, anything else full.
        #[cfg(feature = "g_disp")]
        Bright => match st.settings.boot_text_and_tune[15] {
            b @ 1..=3 => b as i32,
            _ => 0,
        },

        #[cfg(feature = "g_keys")]
        Side1Short => st.settings.side1_short as i32,
        #[cfg(feature = "g_keys")]
        Side1Long => st.settings.side1_long as i32,
        #[cfg(feature = "g_keys")]
        Side2Short => st.settings.side2_short as i32,
        #[cfg(feature = "g_keys")]
        Side2Long => st.settings.side2_long as i32,
        #[cfg(feature = "g_keys")]
        BandLong => st.settings.band_long as i32,

        #[cfg(feature = "g_ani")]
        AniTx => st.settings.ani_tx as i32,
        #[cfg(feature = "g_ani")]
        AniCall => st.side_cfg.ani_target as i32,

        #[cfg(feature = "g_system")]
        BootMode => st.settings.boot_display_mode as i32,
        #[cfg(feature = "g_system")]
        BootSnd => st.settings.boot_sound_enabled as i32,
        #[cfg(feature = "g_system")]
        BattCal => st.settings.battery_cal_raw as i32,
        #[cfg(feature = "g_system")]
        FLock => st.settings.band_lock as i32,
        #[cfg(feature = "g_system")]
        Lat => st.settings.obs_lat,
        #[cfg(feature = "g_system")]
        Lon => st.settings.obs_lon,
        #[cfg(feature = "g_system")]
        Info => st.info_page as i32,

        #[allow(unreachable_patterns)]
        _ => 0,
    }
}

fn adjust(api: &Api, st: &mut ItemsState, item: SettingItem, up: bool) {
    use SettingItem::*;
    let cur = current_value(api, st, item);
    let _ = st;
    let new_val = match item {
        #[cfg(feature = "g_radio")]
        Sql => clamp_step(cur, up, 0, 9),
        #[cfg(feature = "g_radio")]
        Mic => clamp_step(cur, up, 0, 128),
        #[cfg(feature = "g_radio")]
        ChScan => {
            if (api.settings_get)(8) == 0 {
                cur
            } else {
                1 - cur
            }
        }
        #[cfg(feature = "g_radio")]
        Step => clamp_step(cur, up, 0, STEP_LIST_DECI_HZ.len() as i32 - 1),
        #[cfg(feature = "g_radio")]
        Tot => clamp_step(cur, up, 0, 12),
        #[cfg(feature = "g_radio")]
        Sftd => clamp_step(cur, up, 0, 2),
        #[cfg(feature = "g_radio")]
        Tdr | BusyLock | TxForbid | Wn | Nfm => 1 - cur,
        #[cfg(feature = "g_radio")]
        TxPr => clamp_step(cur, up, 0, 2),
        #[cfg(feature = "g_radio")]
        RxCts | TxCts => wrap_step(cur, up, -1, SUBAUDIO_MAX_INDEX),
        #[cfg(feature = "g_radio")]
        Scrm => clamp_step(cur, up, 0, 8),
        #[cfg(feature = "g_radio")]
        ScanMd => clamp_step(cur, up, 0, 2),
        #[cfg(feature = "g_radio")]
        Rit => clamp_step(cur, up, -127, 127),
        #[cfg(feature = "g_radio")]
        Save => clamp_step(cur, up, 0, 4),
        #[cfg(feature = "g_disp")]
        ChDisp => clamp_step(cur, up, 0, 2),

        #[cfg(feature = "g_audio")]
        Beep | Tail | Vox => 1 - cur,
        #[cfg(feature = "g_audio")]
        Roge => clamp_step(cur, up, 0, 5),
        #[cfg(feature = "g_audio")]
        VoxDly => clamp_step(cur, up, 0, 15),
        #[cfg(feature = "g_audio")]
        VoxLv => clamp_step(cur, up, 1, 9),
        #[cfg(feature = "g_audio")]
        Rtone => clamp_step(cur, up, 0, 3),
        #[cfg(feature = "g_audio")]
        Rptrl => clamp_step(cur, up, 0, 10),

        #[cfg(feature = "g_disp")]
        AutoLk => clamp_step(cur, up, 0, 3),
        #[cfg(feature = "g_disp")]
        Night => (cur + if up { 1 } else { 5 }) % 6,
        #[cfg(feature = "g_disp")]
        Tz => clamp_step(cur, up, -24, 28),
        #[cfg(feature = "g_disp")]
        Abr => clamp_step(cur, up, 0, 4),
        #[cfg(feature = "g_disp")]
        Bright => clamp_step(cur, up, 0, 3),

        #[cfg(feature = "g_keys")]
        Side1Short | Side1Long | Side2Short | Side2Long | BandLong => clamp_step(cur, up, 0, 10),

        #[cfg(feature = "g_ani")]
        AniTx => 1 - cur,
        #[cfg(feature = "g_ani")]
        AniCall => clamp_step(cur, up, -1, CONTACT_COUNT - 1),

        #[cfg(feature = "g_system")]
        BootMode => clamp_step(cur, up, 0, 2),
        #[cfg(feature = "g_system")]
        BootSnd => {
            if st.settings.boot_display_mode == 0 {
                cur
            } else {
                1 - cur
            }
        }
        #[cfg(feature = "g_system")]
        FLock => clamp_step(cur, up, 0, 9),

        #[allow(unreachable_patterns)]
        _ => cur,
    };
    apply(api, st, item, new_val);
}

fn scalar_floor(item: SettingItem) -> i32 {
    match item {
        SettingItem::AniCall | SettingItem::RxCts | SettingItem::TxCts => -1,
        SettingItem::VoxLv => 1,
        _ => 0,
    }
}

fn apply(api: &Api, st: &mut ItemsState, item: SettingItem, v: i32) {
    use SettingItem::*;
    let _ = v;
    match item {
        #[cfg(feature = "g_radio")]
        Sql => st.settings.sql_level = v as u8,
        #[cfg(feature = "g_radio")]
        Mic => st.settings.boot_text_and_tune[MIC_GAIN_AT] = v as u8,
        #[cfg(feature = "g_radio")]
        Step => st.side_cfg.freq_step = v as u8,
        #[cfg(feature = "g_radio")]
        Tot => st.settings.tot_level = v as u8,
        #[cfg(feature = "g_radio")]
        Tdr => st.settings.dual_standby = v != 0,
        #[cfg(feature = "g_radio")]
        BusyLock => st.side_cfg.busy_lock = v != 0,
        #[cfg(feature = "g_radio")]
        ChScan => st.side_cfg.scan_add = v != 0,
        #[cfg(feature = "g_radio")]
        TxForbid => st.settings.tx_forbid = v != 0,
        #[cfg(feature = "g_radio")]
        Wn => st.side_cfg.wide_band = v == 0,
        #[cfg(feature = "g_radio")]
        TxPr => st.side_cfg.power_raw = v as u8,
        #[cfg(feature = "g_radio")]
        RxCts => st.side_cfg.subaudio_rx_code = (api.subaudio_code_of_index)(v),
        #[cfg(feature = "g_radio")]
        TxCts => st.side_cfg.subaudio_tx_code = (api.subaudio_code_of_index)(v),
        #[cfg(feature = "g_radio")]
        Scrm => st.side_cfg.scramble = v as u8,
        #[cfg(feature = "g_radio")]
        Sftd => st.side_cfg.freq_dir = v as u8,
        #[cfg(feature = "g_radio")]
        Offse => st.side_cfg.offset_hz = v as u32,
        #[cfg(feature = "g_radio")]
        ScanMd => st.settings.scan_mode = v as u8,
        #[cfg(feature = "g_radio")]
        Save => st.settings.save_level = v as u8,
        #[cfg(feature = "g_radio")]
        Nfm => st.settings.boot_text_and_tune[NFM_AT] = v as u8,
        #[cfg(feature = "g_disp")]
        ChDisp => st.settings.channel_display_mode = v as u8,
        #[cfg(feature = "g_radio")]
        Rit => st.settings.rit_offset = v as i8,

        #[cfg(feature = "g_audio")]
        Beep => st.settings.beeps_switch = v != 0,
        #[cfg(feature = "g_audio")]
        Roge => st.settings.roger_tone = v as u8,
        #[cfg(feature = "g_audio")]
        Vox => st.settings.vox_switch = v != 0,
        #[cfg(feature = "g_audio")]
        VoxLv => st.settings.vox_level = v as u8,
        #[cfg(feature = "g_audio")]
        VoxDly => st.settings.vox_delay = v as u8,
        #[cfg(feature = "g_audio")]
        Rtone => st.settings.rtone = v as u8,
        #[cfg(feature = "g_audio")]
        Tail => st.settings.tail_elimination = v != 0,
        #[cfg(feature = "g_audio")]
        Rptrl => st.settings.rptrl = v as u8,

        #[cfg(feature = "g_disp")]
        AutoLk => st.settings.key_auto_lock = v as u8,
        #[cfg(feature = "g_disp")]
        Night => st.settings.boot_text_and_tune[NIGHT_AT] = v as u8,
        #[cfg(feature = "g_disp")]
        Tz => st.settings.boot_text_and_tune[NIGHT_AT + 1] = v as i8 as u8,
        #[cfg(feature = "g_disp")]
        Abr => st.settings.backlight_time = v as u8,
        #[cfg(feature = "g_disp")]
        Bright => st.settings.boot_text_and_tune[15] = v as u8,

        #[cfg(feature = "g_keys")]
        Side1Short => st.settings.side1_short = v as u8,
        #[cfg(feature = "g_keys")]
        Side1Long => st.settings.side1_long = v as u8,
        #[cfg(feature = "g_keys")]
        Side2Short => st.settings.side2_short = v as u8,
        #[cfg(feature = "g_keys")]
        Side2Long => st.settings.side2_long = v as u8,
        #[cfg(feature = "g_keys")]
        BandLong => st.settings.band_long = v as u8,

        #[cfg(feature = "g_ani")]
        AniTx => st.settings.ani_tx = v != 0,
        #[cfg(feature = "g_ani")]
        AniCall => st.side_cfg.ani_target = v as i16,

        #[cfg(feature = "g_system")]
        BootMode => {
            st.settings.boot_display_mode = v as u8;
            if v == 0 {
                st.settings.boot_sound_enabled = false;
            }
        }
        #[cfg(feature = "g_system")]
        BootSnd => st.settings.boot_sound_enabled = v != 0,
        #[cfg(feature = "g_system")]
        BattCal => st.settings.battery_cal_raw = v as u16,
        #[cfg(feature = "g_system")]
        Lat => st.settings.obs_lat = v,
        #[cfg(feature = "g_system")]
        Lon => st.settings.obs_lon = v,
        #[cfg(feature = "g_system")]
        FLock => st.settings.band_lock = v as u8,

        #[allow(unreachable_patterns)]
        _ => {}
    }
    if item.is_side_cfg() {
        write_side_cfg(api, &st.side_cfg);
    } else {
        preview_settings(api, &st.settings);
    }
}

// formatting

fn write_str(out: &mut [u8], s: &str) -> usize {
    let n = s.len().min(out.len());
    let bytes = s.as_bytes();
    let mut i = 0;
    while i < n {
        out[i] = bytes[i];
        i += 1;
    }
    n
}

fn on_off(out: &mut [u8], v: i32) -> usize {
    write_str(out, if v != 0 { "ON" } else { "OFF" })
}

struct Out<'a> {
    data: &'a mut [u8],
    len: usize,
}

impl<'a> Out<'a> {
    fn new(data: &'a mut [u8]) -> Self {
        Out { data, len: 0 }
    }

    fn byte(&mut self, b: u8) {
        if self.len < self.data.len() {
            self.data[self.len] = b;
            self.len += 1;
        }
    }

    fn str(&mut self, s: &str) {
        for &b in s.as_bytes() {
            self.byte(b);
        }
    }

    /// Decimal, left-padded with `'0'` to at least `pad` digits (`pad <= 1`
    /// means "no padding"; `0` still prints as `0`).
    fn u32(&mut self, v: u32, pad: usize) {
        let mut buf = [0u8; 10];
        let mut n = 0;
        let mut x = v;
        loop {
            buf[n] = b'0' + (x % 10) as u8;
            n += 1;
            x /= 10;
            if x == 0 {
                break;
            }
        }
        while n < pad && n < buf.len() {
            buf[n] = b'0';
            n += 1;
        }
        while n > 0 {
            n -= 1;
            self.byte(buf[n]);
        }
    }

    /// `force_sign` prints `+` for non-negatives.
    fn i32(&mut self, v: i32, force_sign: bool) {
        if v < 0 {
            self.byte(b'-');
        } else if force_sign {
            self.byte(b'+');
        }
        self.u32(v.unsigned_abs(), 1);
    }
}

fn value_text_for(
    api: &Api,
    st: &ItemsState,
    gi: usize,
    out: &mut [u8; 18],
) -> usize {
    use SettingItem::*;
    let item = st.group.items()[gi];
    let editing_this = st.is_editing(gi);

    if editing_this {
        #[cfg(feature = "g_radio")]
        if item == Offse {
            return st.offset_input.write_display_into(3, out);
        }
        #[cfg(feature = "g_system")]
        if item == BattCal {
            return st.battery_input.write_display_into(1, out);
        }
        #[cfg(feature = "g_system")]
        if matches!(item, Lat | Lon) {
            let is_lat = item == Lat;
            let (n, neg) = if is_lat {
                (st.lat_input.write_display_into(2, out), st.lat_neg)
            } else {
                (st.lon_input.write_display_into(3, out), st.lon_neg)
            };
            out[n] = match (is_lat, neg) {
                (true, false) => b'N',
                (true, true) => b'S',
                (false, false) => b'E',
                (false, true) => b'W',
            };
            return n + 1;
        }
    }

    match item {
        #[cfg(feature = "g_radio")]
        ChScan => {
            if (api.settings_get)(8) == 0 {
                write_str(out, "N/A")
            } else {
                on_off(out, current_value(api, st, item))
            }
        }
        #[cfg(feature = "g_radio")]
        Mic => {
            let v = current_value(api, st, item);
            if v == 0 {
                write_str(out, "Default")
            } else {
                let mut w = Out::new(out);
                w.u32(v as u32 - 1, 1);
                w.len
            }
        }
        #[cfg(feature = "g_system")]
        Info => {
            let s = if st.info_page == 0 {
                "UV-5RH"
            } else {
                "BF5RH-FW"
            };
            write_str(out, s)
        }
        #[cfg(feature = "g_system")]
        ChipId => {
            const HEX: &[u8; 16] = b"0123456789ABCDEF";
            let v = (api.settings_get)(7);
            out[0] = b'0';
            out[1] = b'x';
            for i in 0..4 {
                out[2 + i] = HEX[((v >> ((3 - i) * 4)) & 0xF) as usize];
            }
            6
        }
        #[cfg(feature = "g_system")]
        Reset => 0,
        #[cfg(feature = "g_system")]
        BootSnd => on_off(out, current_value(api, st, item)),
        #[cfg(feature = "g_system")]
        BootMode => write_str(
            out,
            match current_value(api, st, item) {
                1 => "MSG",
                2 => "Logo",
                _ => "None",
            },
        ),
        #[cfg(feature = "g_system")]
        BattCal => {
            let raw12 = (api.battery_raw12_avg)() as u32;
            let cv = raw12 * BATTERY_CAL_REFERENCE_CV
                / (st.settings.battery_cal_raw as u32).max(1);
            let mut w = Out::new(out);
            w.u32(cv / 100, 1);
            w.byte(b'.');
            w.u32(cv % 100, 2);
            w.str("V");
            w.len
        }
        #[cfg(feature = "g_system")]
        Lat | Lon => {
            let is_lat = item == Lat;
            let v = current_value(api, st, item);
            if v == COORD_NOT_SET {
                return write_str(out, "----");
            }
            let av = v.unsigned_abs();
            let mut w = Out::new(out);
            w.u32(av / 100_000, 1);
            w.byte(b'.');
            w.u32((av % 100_000) / 10, 4);
            w.byte(match (is_lat, v < 0) {
                (true, false) => b'N',
                (true, true) => b'S',
                (false, false) => b'E',
                (false, true) => b'W',
            });
            w.len
        }
        #[cfg(feature = "g_system")]
        FLock => {
            let idx = current_value(api, st, item).clamp(0, 9) as u8;
            write_str(out, band_lock_label(idx))
        }

        #[cfg(feature = "g_radio")]
        Step => {
            let deci_hz =
                STEP_LIST_DECI_HZ[current_value(api, st, item) as usize];
            let mut w = Out::new(out);
            w.u32(deci_hz / 100, 1);
            w.byte(b'.');
            w.u32(deci_hz % 100, 2);
            w.str("k");
            w.len
        }
        #[cfg(feature = "g_radio")]
        Tdr | BusyLock | TxForbid => on_off(out, current_value(api, st, item)),
        #[cfg(feature = "g_radio")]
        Wn => write_str(
            out,
            if current_value(api, st, item) != 0 {
                "Narrow"
            } else {
                "Wide"
            },
        ),
        #[cfg(feature = "g_radio")]
        TxPr => write_str(out, power_label(current_value(api, st, item) as u8)),
        #[cfg(feature = "g_radio")]
        RxCts | TxCts => {
            let v = current_value(api, st, item);
            (api.subaudio_format)(v, out.as_mut_ptr(), 18) as usize
        }
        #[cfg(feature = "g_radio")]
        Offse => {
            let hz = current_value(api, st, item) as u32;
            let mut w = Out::new(out);
            w.u32(hz / 1_000_000, 1);
            w.byte(b'.');
            w.u32((hz % 1_000_000) / 100, 4);
            w.len
        }
        #[cfg(feature = "g_radio")]
        ScanMd => write_str(
            out,
            match current_value(api, st, item) {
                0 => "Time",
                2 => "Stop",
                _ => "Carr",
            },
        ),
        #[cfg(feature = "g_radio")]
        Rit => {
            let hz = current_value(api, st, item) * RIT_STEP_HZ;
            let mut w = Out::new(out);
            if hz == 0 {
                w.str("0");
            } else {
                w.i32(hz, true);
            }
            w.str("Hz");
            w.len
        }
        #[cfg(feature = "g_radio")]
        Scrm | Save => {
            let v = current_value(api, st, item);
            if v == 0 {
                write_str(out, "OFF")
            } else {
                let mut w = Out::new(out);
                w.u32(v as u32, 1);
                w.len
            }
        }
        #[cfg(feature = "g_radio")]
        Nfm => write_str(
            out,
            if current_value(api, st, item) != 0 {
                "6.25k"
            } else {
                "12.5k"
            },
        ),
        #[cfg(feature = "g_disp")]
        ChDisp => write_str(
            out,
            match current_value(api, st, item) {
                1 => "Name",
                2 => "Name+freq",
                _ => "Freq",
            },
        ),

        #[cfg(feature = "g_audio")]
        Beep | Tail | Vox => on_off(out, current_value(api, st, item)),
        #[cfg(feature = "g_audio")]
        VoxDly => {
            let deci_s = 5 + current_value(api, st, item);
            let mut w = Out::new(out);
            w.u32((deci_s / 10) as u32, 1);
            w.byte(b'.');
            w.u32((deci_s % 10) as u32, 1);
            w.str("S");
            w.len
        }
        #[cfg(feature = "g_audio")]
        Rptrl => {
            let v = current_value(api, st, item);
            if v == 0 {
                write_str(out, "OFF")
            } else {
                let mut w = Out::new(out);
                w.u32((v * 100) as u32, 1);
                w.str("MS");
                w.len
            }
        }
        #[cfg(feature = "g_audio")]
        Roge => write_str(
            out,
            match current_value(api, st, item) {
                1 => "Roger",
                2 => "MDC1200",
                3 => "Coin",
                4 => "Morse K",
                5 => "Chirp",
                _ => "OFF",
            },
        ),
        #[cfg(feature = "g_audio")]
        Rtone => {
            let idx = current_value(api, st, item).clamp(0, 3) as usize;
            let mut w = Out::new(out);
            w.u32(RTONE_HZ_DIV_10[idx] as u32 * 10, 1);
            w.str("Hz");
            w.len
        }

        #[cfg(feature = "g_disp")]
        Night => write_str(out, ["Normal", "RED", "Blue", "Green", "Amber", "Mono"][current_value(api, st, item) as usize % 6]),
        #[cfg(feature = "g_disp")]
        Tz => {
            // Half hours: UTC+1, UTC-3:30.
            let v = current_value(api, st, item);
            let mut w = Out::new(out);
            w.str(if v < 0 { "UTC-" } else { "UTC+" });
            let a = v.unsigned_abs();
            w.u32(a / 2, 1);
            if a & 1 != 0 {
                w.str(":30");
            }
            w.len
        }
        #[cfg(feature = "g_disp")]
        AutoLk => write_str(
            out,
            match current_value(api, st, item) {
                1 => "5S",
                2 => "10S",
                3 => "15S",
                _ => "OFF",
            },
        ),
        #[cfg(feature = "g_disp")]
        Bright => write_str(out, ["100%", "50%", "25%", "10%"][current_value(api, st, item) as usize & 3]),
        #[cfg(feature = "g_disp")]
        Abr => write_str(
            out,
            match current_value(api, st, item) {
                1 => "5S",
                2 => "10S",
                3 => "15S",
                4 => "20S",
                // 0 keeps the backlight on, as the hold-6 toast says.
                _ => "Always",
            },
        ),

        #[cfg(feature = "g_keys")]
        Side1Short | Side1Long | Side2Short | Side2Long | BandLong => {
            let idx = current_value(api, st, item).clamp(0, 10) as u8;
            write_str(out, key_function_label(idx))
        }

        #[cfg(feature = "g_ani")]
        AniTx => on_off(out, current_value(api, st, item)),

        #[allow(unreachable_patterns)]
        _ => {
            let mut w = Out::new(out);
            w.i32(current_value(api, st, item), false);
            w.len
        }
    }
}

// draw

fn scroll_top(total: usize, selected: usize) -> usize {
    if total <= VISIBLE_ROWS {
        0
    } else {
        selected
            .saturating_sub(VISIBLE_ROWS / 2)
            .min(total - VISIBLE_ROWS)
    }
}

fn draw(api: &Api) -> AppResult {
    // On the stack, not in the segment's 8 KB; every row is filled below.
    let mut rows_buf: [ListRow; VISIBLE_ROWS] = unsafe { core::mem::zeroed() };

    let state = unsafe { &*core::ptr::addr_of!(STATE) };

    let (total, selected, show_arrows) = match &state.phase {
        Phase::Groups { index } => (SETTINGS_GROUPS.len(), *index, false),
        Phase::Items(st) => (
            st.group.items().len(),
            st.index,
            st.editing
                && !matches!(
                    st.item(),
                    SettingItem::Offse | SettingItem::BattCal
                ),
        ),
        _ => return AppResult::Continue,
    };
    let window_start = scroll_top(total, selected);

    unsafe {
        let rows = &mut rows_buf;
        for i in 0..VISIBLE_ROWS {
            rows[i] = ListRow {
                label: [0; 16],
                value: [0; 18],
                has_value: false,
                cursor: -1,
            };
            let gi = window_start + i;
            if gi >= total {
                continue;
            }
            // Numbered rows: the digit that opens each.
            let at = if gi < 10 {
                rows[i].label[0] = b'0' + ((gi + 1) % 10) as u8;
                rows[i].label[1] = b' ';
                2
            } else {
                0
            };
            match &state.phase {
                Phase::Groups { .. } => {
                    write_str(&mut rows[i].label[at..], SETTINGS_GROUPS[gi].label());
                }
                Phase::Items(st) => {
                    let item = st.group.items()[gi];
                    write_str(&mut rows[i].label[at..], item.label());
                    let n = value_text_for(api, st, gi, &mut rows[i].value);
                    rows[i].has_value = n > 0;
                }
                _ => {}
            }
        }
    }

    let mut title_buf = [0u8; 16];
    match &state.phase {
        Phase::Groups { .. } => {
            write_str(&mut title_buf, "Settings");
        }
        Phase::Items(st) if st.editing && st.item() == SettingItem::Reset => {
            write_str(&mut title_buf, "Factory reset?");
        }
        Phase::Items(st) => {
            write_str(&mut title_buf, st.group.label());
        }
        _ => {}
    }

    let rows_ptr = rows_buf.as_ptr();
    (api.draw_list)(
        title_buf.as_ptr(),
        16,
        rows_ptr,
        VISIBLE_ROWS as u16,
        window_start as u16,
        selected as u16,
        total as u16,
        show_arrows,
    );

    // Help line over the key bar, and the reset confirm box: drawn once
    // each time what they show changes, so they don't flicker.
    if let Phase::Items(st) = &state.phase {
        let item = st.item();
        // Group, row, editing and the theme (a theme change repaints the
        // whole list, key bar included).
        #[allow(unused_mut)]
        let mut key = (st.index as u16) | (st.editing as u16) << 6 | (title_buf[0] as u16) << 8;
        // Only DISPLAY can switch the theme while SETTINGS is open.
        #[cfg(feature = "g_disp")]
        {
            key |= ((st.settings.boot_text_and_tune[NIGHT_AT] == 1) as u16) << 7;
        }
        if unsafe { HELP_KEY } != key {
            unsafe { HELP_KEY = key };
            #[allow(unused_mut)]
            let mut t = item.help();
            #[cfg(feature = "g_system")]
            if st.editing && item == SettingItem::Lat {
                t = "UP/DN N or S   MENU save";
            } else if st.editing && item == SettingItem::Lon {
                t = "UP/DN E or W   MENU save";
            }
            (api.fill_rect)(0, 117, 160, 11, 0x10A3);
            (api.draw_text)(3, 118, t.as_ptr(), t.len() as u16, 0xA514, 0x10A3, 0);
            #[cfg(feature = "g_system")]
            if st.editing && item == SettingItem::Reset {
                confirm_box(api, b"Erases all settings,", b"VFO and FM. Keeps channels.");
            }
        }
    } else if MY_SEG == SEG_MENU {
        // The group list (menu part only) repaints the key bar: show the
        // help again after.
        unsafe { HELP_KEY = u16::MAX };
    }

    AppResult::Continue
}

static mut HELP_KEY: u16 = u16::MAX;

/// The one confirm screen, used only before erasing: says
/// what goes; MENU does it, EXIT keeps everything.
#[cfg(feature = "g_system")]
fn confirm_box(api: &Api, l1: &[u8], l2: &[u8]) {
    (api.fill_rect)(6, 38, 148, 54, 0xF800);
    (api.fill_rect)(7, 39, 146, 52, 0x10A3);
    (api.draw_text)(12, 44, l1.as_ptr(), l1.len() as u16, 0xFFFF, 0x10A3, 0);
    (api.draw_text)(12, 54, l2.as_ptr(), l2.len() as u16, 0xFFFF, 0x10A3, 0);
    let k = b"MENU erase    EXIT cancel";
    (api.draw_text)(12, 76, k.as_ptr(), k.len() as u16, 0xA514, 0x10A3, 0);
}

#[panic_handler]
fn panic(_info: &core::panic::PanicInfo) -> ! {
    unsafe {
        let ptr = API_PTR;
        if !ptr.is_null() {
            ((*ptr).app_fault)(0);
        }
    }
    loop {}
}
