use super::keyfn;
use super::launcher;
use super::modes;
use super::{
    digit_value, App, ChVfoMode, DigitInput, Mode, CHANNEL_INPUT_DIGITS,
    DUAL_STANDBY_HOLD_TICKS, RTONE_HZ_DIV_10, VFO_INPUT_DIGITS,
    VOX_HOLD_AFTER_KEY_TICKS,
};
use super::scan;
use crate::device::keypad::{KeyEvent, KeyEventKind, KeyId};
use cortex_m::peripheral::SYST;

// top-level dispatch
pub(super) fn dispatch(app: &mut App, syst: &mut SYST, ev: KeyEvent) {
    if app.key_lock
        && !matches!(ev.key, KeyId::Side1 | KeyId::Side2)
        && !matches!((ev.key, ev.kind), (KeyId::Asterisk, KeyEventKind::Long))
    {
        return;
    }

    app.reset_key_idle();
    app.vox_det_dly = VOX_HOLD_AFTER_KEY_TICKS;
    app.note_power_save_activity(syst);
    app.note_backlight_activity();

    if matches!(ev.key, KeyId::Side1 | KeyId::Side2 | KeyId::Band)
        && matches!(ev.kind, KeyEventKind::Press | KeyEventKind::Release)
        && keyfn::from_u8(short_function(app, ev.key))
            == keyfn::KeyFunction::TxTone
    {
        dispatch_tx_tone(app, syst, ev);
        return;
    }

    // While transmitting, no other key does anything (the TX-tone key above
    // is the only exception).
    if app.transmitting && app.mode == Mode::Standby {
        return;
    }

    if matches!(ev.kind, KeyEventKind::Single | KeyEventKind::Long) {
        app.radio.play_beep(syst);
    }

    // Hold EXIT goes back to the main screen from any of the radio's own
    // screens (scan handles it itself). Apps get the key first; if one exits
    // on it, land on the main screen rather than the app list.
    let home = ev.kind == KeyEventKind::Long && ev.key == KeyId::Exit;
    if home && matches!(app.mode, Mode::AppMenu | Mode::ModeMenu | Mode::RangeInput | Mode::History) {
        app.mode = Mode::Standby;
        return;
    }

    match app.mode {
        Mode::Standby => dispatch_standby(app, syst, ev),
        Mode::AppMenu => dispatch_app_menu(app, syst, ev),
        Mode::Scan => scan::dispatch(app, syst, ev),
        Mode::ModeMenu => modes::dispatch_menu(app, syst, ev),
        Mode::History => super::history::dispatch(app, syst, ev),
        Mode::RangeInput => modes::dispatch_range(app, syst, ev),
        Mode::External(slot) => {
            let func = match ev.kind {
                KeyEventKind::Single => short_function(app, ev.key),
                KeyEventKind::Long => long_function(app, ev.key),
                _ => 0,
            };
            if matches!(ev.key, KeyId::Side1 | KeyId::Side2)
                && keyfn::from_u8(func) == keyfn::KeyFunction::OpenText
                && super::overlay::is_app(app, slot, super::overlay::SCANNER)
            {
                super::overlay::close_to_radio(app, syst);
            } else {
                super::overlay::dispatch_key(app, syst, ev);
                if home && app.mode == Mode::AppMenu {
                    app.mode = Mode::Standby;
                }
            }
        }
    }
}

fn dispatch_tx_tone(app: &mut App, syst: &mut SYST, ev: KeyEvent) {
    match ev.kind {
        KeyEventKind::Press => {
            if !app.transmitting {
                app.set_ptt(syst, true);
                app.rtone_self_keyed = true;
            }
            if app.transmitting {
                let idx = app.settings.rtone.min(3) as usize;
                app.radio.rtone_on(syst, RTONE_HZ_DIV_10[idx]);
                app.rtone_sounding = true;
            }
        }
        KeyEventKind::Release => {
            if app.rtone_sounding && app.transmitting {
                app.radio.rtone_off(syst);
            }
            app.rtone_sounding = false;
            if app.rtone_self_keyed {
                app.rtone_self_keyed = false;
                app.set_ptt(syst, false);
            }
        }
        _ => {}
    }
}

fn dispatch_standby(app: &mut App, syst: &mut SYST, ev: KeyEvent) {
    app.dual_hold_ticks = DUAL_STANDBY_HOLD_TICKS;
    // A key ends a tone search at the next poll (receiver back to normal);
    // `#` `8` again starts a new one.
    if app.tone_find != 0 && ev.kind == KeyEventKind::Press {
        app.tone_find = 1;
    }

    if app.dtmf_dial.is_some() && !app.key_lock {
        dispatch_dtmf_dial(app, ev);
        return;
    }

    // Settings tiles (hold MENU with dual watch off): MENU next tile, the
    // arrows change it, EXIT done; any other key leaves and does its job.
    if app.edit_tile != 0 && ev.kind == KeyEventKind::Single {
        let t = app.edit_tile;
        match ev.key {
            KeyId::Up | KeyId::Down => {
                app.adjust(syst, super::PANEL[t as usize - 1], ev.key == KeyId::Up);
                if app.settings.dual_standby {
                    app.edit_tile = 0;
                }
                return;
            }
            KeyId::Menu => return app.edit_tile = t % 6 + 1,
            // The tiles show their digits: 1-6 jump straight to one.
            k if matches!(digit_value(k), Some(1..=6)) => {
                return app.edit_tile = digit_value(k).unwrap_or(1) as u8;
            }
            KeyId::Exit => {
                app.edit_tile = 0;
                return app.end_toast();
            }
            _ => app.edit_tile = 0,
        }
    }
    // Held arrows would tune instead: not while picking tiles.
    if app.edit_tile != 0 && matches!(ev.key, KeyId::Up | KeyId::Down) {
        return;
    }

    // Keypad settings (long press, the blue labels): while a setting's toast
    // shows, the arrows step it; EXIT or MENU finish early. Saved when done.
    // Only the levels (SQL, STEP, SAVE, ABR, TOT) take the arrows: after a
    // toggle or a notice, the keys keep their usual meaning.
    use super::{TOAST_ABR, TOAST_SAVE, TOAST_SQL, TOAST_STEP, TOAST_TOT};
    let kind = (app.toast_code() >> 8) as u8;
    if matches!(kind, TOAST_SQL | TOAST_STEP | TOAST_SAVE | TOAST_ABR | TOAST_TOT)
        && matches!(ev.kind, KeyEventKind::Single | KeyEventKind::Repeat)
        && matches!(ev.key, KeyId::Up | KeyId::Down | KeyId::Exit | KeyId::Menu)
    {
        let up = ev.key == KeyId::Up;
        if matches!(ev.key, KeyId::Up | KeyId::Down) {
            app.adjust(syst, kind, up);
        } else if ev.kind == KeyEventKind::Single {
            app.end_toast();
        }
        return;
    }

    match ev.kind {
        KeyEventKind::Single => {
            // `#` then a digit: 1 swaps A and B, 2 copies
            // the active side to the other, 3 reverse, 5 sets the scan range
            // to A..B, 7 opens SPECTRUM on it, 0 monitor, 4 night
            // red, 6 frequency history, 8 tone search, 9 priority channel.
            if core::mem::take(&mut app.pound_fn) {
                match digit_value(ev.key) {
                    Some(1) => super::side_ops::swap_sides(app, syst, false),
                    Some(2) => super::side_ops::swap_sides(app, syst, true),
                    Some(3) => keyfn::invoke(app, syst, keyfn::KeyFunction::Reverse),
                    Some(0) => keyfn::invoke(app, syst, keyfn::KeyFunction::Monitor),
                    Some(5) => modes::set_ab_range(app, syst),
                    Some(9) => scan::toggle_priority(app, syst),
                    Some(8) => super::side_ops::tone_find_start(app, syst),
                    Some(4) => scan::toggle_night(app, syst),
                    Some(6) => super::history::open(app),
                    Some(7) => super::overlay::open_app(app, syst, super::overlay::SPECTRUM),
                    _ => {}
                }
                return;
            }
            if let Some(d) = digit_value(ev.key) {
                let max_len = match app.sides[app.master].vfo_chan {
                    ChVfoMode::Channel => CHANNEL_INPUT_DIGITS,
                    ChVfoMode::Vfo => VFO_INPUT_DIGITS,
                };
                app.input.push(d);
                if app.input.len >= max_len {
                    app.commit_input(syst);
                }
                return;
            }
            match ev.key {
                KeyId::Up => app.step(syst, true),
                KeyId::Down => app.step(syst, false),
                KeyId::Exit => app.input.clear(),
                KeyId::Vm => app.toggle_vfo_channel(syst),
                KeyId::Ab => app.switch_side(syst),
                KeyId::Asterisk => app.dtmf_dial = Some(DigitInput::new()),
                KeyId::Pound => app.pound_fn = true,
                KeyId::Menu => {
                    if app.sides[app.master].vfo_chan == ChVfoMode::Channel
                        && app.input.len > 0
                    {
                        app.commit_input(syst);
                    } else {
                        enter_app_menu(app);
                    }
                }
                KeyId::Band => modes::open_menu(app),
                KeyId::Side1 | KeyId::Side2 => {
                    let func = keyfn::from_u8(short_function(app, ev.key));
                    keyfn::invoke(app, syst, func);
                }
                _ => {}
            }
        }
        KeyEventKind::Repeat => match ev.key {
            KeyId::Up => app.step(syst, true),
            KeyId::Down => app.step(syst, false),
            _ => {}
        },
        KeyEventKind::Long => { app.pound_fn = false; match ev.key {
            KeyId::Asterisk => {
                app.key_lock = !app.key_lock;
                app.toast(super::TOAST_LOCK);
            }
            KeyId::Pound => scan::enter(app, syst),
            KeyId::Menu if !app.settings.dual_standby => app.edit_tile = 1,
            // The blue labels: levels show first, then the arrows change
            // them; toggles (TXP, VOX, WN, TDR, BEEP) flip at once.
            k if digit_value(k).is_some() => {
                use super::*;
                const LONG: [u8; 10] = [
                    TOAST_SQL, TOAST_STEP, TOAST_POWER, TOAST_SAVE, TOAST_VOX,
                    TOAST_BW, TOAST_ABR, TOAST_TDR, TOAST_MODE, TOAST_TOT,
                ];
                let kind = LONG[digit_value(k).unwrap_or(0) as usize % 10];
                if matches!(kind, TOAST_POWER | TOAST_VOX | TOAST_BW | TOAST_TDR | TOAST_MODE) {
                    app.adjust(syst, kind, true);
                } else {
                    app.toast(kind);
                }
            }
            KeyId::Side1 | KeyId::Side2 | KeyId::Band => {
                let func = keyfn::from_u8(long_function(app, ev.key));
                keyfn::invoke(app, syst, func);
            }
            _ => {}
        } },
        _ => {}
    }
}

fn dispatch_dtmf_dial(app: &mut App, ev: KeyEvent) {
    if ev.kind == KeyEventKind::Long && ev.key == KeyId::Exit {
        app.dtmf_dial = None;
        return;
    }
    if ev.kind != KeyEventKind::Single {
        return;
    }
    if let Some(d) = digit_value(ev.key) {
        app.dtmf_dial.as_mut().unwrap().push(d);
        return;
    }
    let code = match ev.key {
        KeyId::Menu => Some(10),
        KeyId::Up => Some(11),
        KeyId::Down => Some(12),
        KeyId::Exit => Some(13),
        KeyId::Asterisk => Some(14),
        KeyId::Pound => Some(15),
        _ => None,
    };
    if let Some(code) = code {
        app.dtmf_dial.as_mut().unwrap().push(code);
    }
}

fn short_function(app: &App, key: KeyId) -> u8 {
    match key {
        KeyId::Side1 => app.settings.side1_short,
        KeyId::Side2 => app.settings.side2_short,
        // A press of BAND always opens the band list: no "Band short".
        _ => 0,
    }
}

fn long_function(app: &App, key: KeyId) -> u8 {
    match key {
        KeyId::Side1 => app.settings.side1_long,
        KeyId::Side2 => app.settings.side2_long,
        KeyId::Band => app.settings.band_long,
        _ => 0,
    }
}

fn enter_app_menu(app: &mut App) {
    launcher::open(app);
    app.input.clear();
}

/// How long a first digit in the app list waits for a second digit (10 ms ticks).
const MENU_ONE_TICKS: u8 = 50;

fn dispatch_app_menu(app: &mut App, syst: &mut SYST, ev: KeyEvent) {
    // Any key press ends a pending first digit (not the Release that follows it).
    let one = ev.kind == KeyEventKind::Single && core::mem::take(&mut app.menu_one) != 0;
    match ev.kind {
        KeyEventKind::Single | KeyEventKind::Repeat => match ev.key {
            KeyId::Up | KeyId::Down => {
                let up = ev.key == KeyId::Up;
                let len = app.launcher_item_count();
                app.launcher_index = if up {
                    (app.launcher_index + len - 1) % len
                } else {
                    (app.launcher_index + 1) % len
                };
            }
            KeyId::Menu if ev.kind == KeyEventKind::Single => {
                let index = app.launcher_index;
                if launcher::is_available_at(app, index) {
                    super::overlay::enter(app, syst, index as u8);
                }
            }
            KeyId::Exit if ev.kind == KeyEventKind::Single => {
                app.mode = Mode::Standby;
                app.reset_key_idle();
            }
            // A row's number opens it: 1-9, 0 for 10, two digits for 10-32.
            // A 1, 2 or 3 waits a moment for the second digit if the list
            // goes that far, then opens app 1, 2 or 3.
            k => {
                if let Some(d) = digit_value(k) {
                    let d = d as usize;
                    if ev.kind != KeyEventKind::Single {
                        return;
                    }
                    let len = app.launcher_item_count();
                    // The first digit is the row it picked.
                    let two = app.launcher_index * 10 + 9 + d;
                    let index = if one && two < len {
                        two
                    } else if d != 0 && d * 10 <= len && !one {
                        app.menu_one = MENU_ONE_TICKS;
                        app.launcher_index = d - 1;
                        return;
                    } else {
                        (d + 9) % 10
                    };
                    if launcher::is_available_at(app, index) {
                        app.launcher_index = index;
                        super::overlay::enter(app, syst, index as u8);
                    }
                }
            }
        },
        _ => {}
    }
}
