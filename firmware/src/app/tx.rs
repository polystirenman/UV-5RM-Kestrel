use cortex_m::peripheral::SYST;

use super::{
    App, Mode, DUAL_REPLY_HOLD_TICKS,
    VOX_HOLD_AFTER_PTT_TICKS,
};

fn resolve_ani_target(app: &mut App) -> Option<[u8; 3]> {
    if let Some(id) = app.ani_target_override {
        return Some(id);
    }
    let idx = app.sides[app.master].ani_target?;
    let contact = app.storage.read_contact(idx);
    (!contact.is_empty()).then(|| contact.id())
}

pub(super) fn set_ptt(app: &mut App, syst: &mut SYST, pressed: bool) {
    app.note_power_save_activity(syst);
    app.note_backlight_activity();
    if pressed && !app.transmitting {
        // An overlay app owns the radio config while it runs, so reloading
        // the VFO side config here would undo it.
        let external = matches!(app.mode, Mode::External(_));
        if app.mode != Mode::Standby && !external {
            return;
        }
        // An overlay app has to opt in before the PTT key can key the
        // transmitter, and a satellite tracker on an RX-only bird never does.
        if external && !super::overlay::tx_enabled() {
            return;
        }
        if app.settings.tx_forbid
            || (!external
                && app.sides[app.master].rx_only)
        {
            app.tx_prohibited = true;
            return;
        }
        if app.sides[app.master].busy_lock && app.radio.rssi_open() {
            return;
        }
        if app.battery_too_low() {
            app.toast(super::TOAST_BATT);
            return;
        }

        if !external {
            app.watching = app.master;
            super::side_ops::push_watching_config(app);
        }
        let (tx_freq_hz, power) = (app.radio.tx_freq_hz(), app.radio.power());
        app.radio
            .apply_pa_calibration(&mut app.storage, tx_freq_hz, power);
        if app.radio.enter_tx(syst) {
            app.transmitting = true;
            app.tot_ticks = 0;
            app.tx_prohibited = false;
            if let Some(dial) = app.dtmf_dial.take() {
                let digits = &dial.digits[..dial.len];
                if dial.len == 3 {
                    let target = [digits[0], digits[1], digits[2]];
                    app.ani_target_override = Some(target);
                    app.radio.send_ani(syst, target);
                } else if dial.len > 0 {
                    app.radio.send_dtmf_digits(syst, digits);
                }
            } else if app.settings.ani_tx && !external {
                if let Some(target) = resolve_ani_target(app) {
                    app.radio.send_ani(syst, target);
                }
            }
        } else {
            app.tx_prohibited = true;
        }
    } else if pressed {
        app.vox_active = false;
        app.vox_work_dly = 0;
    } else {
        // PTT released.
        app.tx_prohibited = false;
        if app.transmitting {
            app.transmitting = false;
            // PTT let go (or TOT) with the tone key still held: the tone
            // generator has to be switched off, the key's release won't.
            if app.rtone_sounding {
                app.rtone_sounding = false;
                app.radio.rtone_off(syst);
            }
            let external = matches!(app.mode, Mode::External(_));
            app.radio.end_tx(syst, !external);
            app.dual_hold_ticks = DUAL_REPLY_HOLD_TICKS;
            app.vox_det_dly = VOX_HOLD_AFTER_PTT_TICKS;
            app.vox_work_dly = 0;
            app.vox_active = false;
        }
    }
}

pub(super) fn poll_tot(app: &mut App, syst: &mut SYST, ticks: u16) {
    if !app.is_transmitting() {
        return;
    }
    // Counted with the time-out off too: it is the clock on the TX screen.
    app.tot_ticks += ticks as u32;
    if app.tx_time_left() == Some(0) {
        set_ptt(app, syst, false);
        // Say why it stopped (PTT is still down), and a
        // falling two-tone beep on the speaker.
        app.toast(super::TOAST_TIMEOUT);
        app.radio.play_cue(syst, &[(100, 7), (60, 12)]);
    }
}
