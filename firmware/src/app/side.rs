use super::{
    modulation_to_raw, power_from_raw, power_to_raw, subaudio_from_code,
    subaudio_to_code, ChVfoMode,
};
use crate::device::radio::{self, ChannelConfig, Modulation, SubAudio};
use crate::flash_map;

/// A channel's or VFO's stored mode: 1 FM, 2 AM, 3 USB; anything else
/// follows the band (airband is AM, nothing else on this radio is).
fn modulation_for(raw: u8, freq_hz: u32) -> Modulation {
    match raw {
        1 => Modulation::Fm,
        2 => Modulation::Am,
        3 => Modulation::Usb,
        _ if radio::is_airband(freq_hz) => Modulation::Am,
        _ => Modulation::Fm,
    }
}

/// `hz` moved by a repeater shift: 1 up, 2 down, else none.
pub(super) fn shifted(hz: u32, dir: u8, offset_hz: u32) -> u32 {
    match dir {
        1 => hz.saturating_add(offset_hz),
        2 => hz.saturating_sub(offset_hz),
        _ => hz,
    }
}

#[derive(Clone)]
pub(super) struct Side {
    pub vfo_chan: ChVfoMode,
    pub channel_num: u16,
    pub freq_step: u8,
    pub rx_freq_hz: u32,
    pub tx_freq_hz: u32,
    pub reversed: bool,
    /// Channel has a blank TX frequency; PTT must never key it.
    pub rx_only: bool,
    /// Default ANI call target for this channel/VFO (a contact-table
    /// index), used when there's no runtime override selected. Loaded from
    /// `Channel`/`VfoMode`'s `dtmf_group` low 5 bits.
    pub ani_target: Option<u8>,
    pub scramble: u8,
    pub busy_lock: bool,
    pub cfg: ChannelConfig,
    /// Raw 12-byte channel name (only meaningful when `vfo_chan ==
    /// Channel`); `[0; 12]` in VFO mode or for an unnamed channel.
    pub name: [u8; 12],
    /// The side's VFO, current while it is on a channel (see `vfo_record`).
    /// Its repeater shift is kept only here.
    pub vfo_backup: flash_map::VfoMode,
}

impl Side {
    pub fn refresh_cfg_freqs(&mut self) {
        let (tx, rx) = match self.vfo_chan {
            ChVfoMode::Vfo => {
                let (dir, offset) = self.shift_dir_offset();
                (shifted(self.rx_freq_hz, dir, offset), self.rx_freq_hz)
            }
            ChVfoMode::Channel => (self.tx_freq_hz, self.rx_freq_hz),
        };
        if self.reversed && !self.rx_only {
            self.cfg.freq_hz = tx;
            self.cfg.tx_freq_hz = rx;
        } else {
            self.cfg.freq_hz = rx;
            self.cfg.tx_freq_hz = tx;
        }
    }

    /// Follow the band in VFO mode, leaving a manually chosen USB alone.
    pub fn auto_modulation(&mut self) {
        if matches!(self.cfg.modulation, Modulation::Fm | Modulation::Am) {
            self.cfg.modulation = modulation_for(0, self.rx_freq_hz);
        }
    }

    pub fn load_vfo(&mut self, vfo: &flash_map::VfoMode) {
        self.vfo_backup = *vfo;
        self.vfo_chan = ChVfoMode::Vfo;
        self.rx_only = false;
        self.name = [0; 12];
        self.rx_freq_hz = vfo.freq_deci_hz() * 10;
        self.ani_target = vfo.ani_target();
        self.scramble = vfo.scramble();
        self.busy_lock = vfo.busy_lock();
        // Saved as index + 1; 0 is a record from firmware that didn't save it.
        if (1..=super::STEP_LIST_DECI_HZ.len() as u8).contains(&vfo.step) {
            self.freq_step = vfo.step - 1;
        }
        self.cfg.wide_band = !vfo.wide_narrow();
        self.cfg.power = power_from_raw(vfo.tx_power);
        self.cfg.subaudio_tx = subaudio_from_code(vfo.tx_dcs_cts_num);
        self.cfg.subaudio_rx = subaudio_from_code(vfo.rx_dcs_cts_num);
        self.cfg.modulation = modulation_for(vfo.mode_raw(), self.rx_freq_hz);
        self.refresh_cfg_freqs();
    }

    /// The side's VFO as saved: the live one, or on a channel the one it
    /// left (with the tuning step, which channel and VFO share).
    #[inline(never)]
    pub fn vfo_record(&mut self) -> flash_map::VfoMode {
        let vfo = &mut self.vfo_backup;
        if self.vfo_chan == ChVfoMode::Vfo {
            vfo.set_freq_deci_hz(self.rx_freq_hz / 10);
            vfo.set_wide_narrow(!self.cfg.wide_band);
            vfo.tx_power = power_to_raw(self.cfg.power);
            vfo.rx_dcs_cts_num = subaudio_to_code(self.cfg.subaudio_rx);
            vfo.tx_dcs_cts_num = subaudio_to_code(self.cfg.subaudio_tx);
            vfo.set_ani_target(self.ani_target);
            vfo.set_scramble_busy(self.scramble, self.busy_lock);
            vfo.set_mode_raw(modulation_to_raw(self.cfg.modulation) + 1);
        }
        vfo.step = self.freq_step + 1;
        *vfo
    }

    pub fn restore_vfo_from_backup(&mut self) {
        let vfo = self.vfo_record();
        self.load_vfo(&vfo);
    }

    /// Goes to the VFO, tuned to `freq_hz` with tone `sub`: the VFO as it
    /// was, not the TX lock, name or mode of a channel the side was on.
    #[inline(never)]
    pub fn tune_vfo(&mut self, freq_hz: u32, sub: SubAudio) {
        self.restore_vfo_from_backup();
        self.rx_freq_hz = freq_hz;
        self.cfg.subaudio_rx = sub;
        self.cfg.subaudio_tx = sub;
        self.auto_modulation();
        self.refresh_cfg_freqs();
    }

    pub fn load_channel(&mut self, num: u16, ch: &flash_map::Channel) {
        // Whatever loads the channel, the VFO is there to go back to.
        self.vfo_record();
        self.vfo_chan = ChVfoMode::Channel;
        self.channel_num = num;
        self.rx_freq_hz = ch.rx_freq_deci_hz() * 10;
        self.tx_freq_hz = ch.tx_freq_deci_hz() * 10;
        self.rx_only = ch.tx_is_blank() || ch.tx_lock();
        self.cfg.modulation = modulation_for(ch.mode_raw(), self.rx_freq_hz);
        self.ani_target = ch.ani_target();
        self.scramble = ch.scramble();
        self.busy_lock = ch.busy_lock();
        self.cfg.wide_band = !ch.wide_narrow();
        self.cfg.power = power_from_raw(ch.tx_power);
        self.cfg.subaudio_tx = subaudio_from_code(ch.tx_dcs_cts_num);
        self.cfg.subaudio_rx = subaudio_from_code(ch.rx_dcs_cts_num);
        self.name = ch.name;
        self.refresh_cfg_freqs();
    }

    pub fn step_deci_hz(&self) -> u32 {
        super::STEP_LIST_DECI_HZ[self.freq_step as usize]
    }

    pub fn shift_dir_offset(&self) -> (u8, u32) {
        match self.vfo_chan {
            ChVfoMode::Vfo => (
                self.vfo_backup.freq_dir(),
                self.vfo_backup.offset_deci_hz() * 10,
            ),
            ChVfoMode::Channel => {
                if self.rx_only || self.tx_freq_hz == self.rx_freq_hz {
                    (0, 0)
                } else if self.tx_freq_hz > self.rx_freq_hz {
                    (1, self.tx_freq_hz - self.rx_freq_hz)
                } else {
                    (2, self.rx_freq_hz - self.tx_freq_hz)
                }
            }
        }
    }
}
