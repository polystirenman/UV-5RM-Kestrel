use super::{overlay, scan, App};
use cortex_m::peripheral::SYST;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum KeyFunction {
    None,
    WideNarrow,
    Monitor,
    Mode,
    TxTone,
    Scan,
    Power,
    Flashlight,
    Reverse,
    OpenText,
}

impl KeyFunction {
}

pub(super) fn from_u8(v: u8) -> KeyFunction {
    match v {
        1 => KeyFunction::WideNarrow,
        2 => KeyFunction::Monitor,
        3 => KeyFunction::Mode,
        4 => KeyFunction::TxTone,
        5 => KeyFunction::OpenText,
        6 => KeyFunction::Scan,
        7 => KeyFunction::Power,
        8 => KeyFunction::Flashlight,
        // 9 => search (now app)
        10 => KeyFunction::Reverse,
        _ => KeyFunction::None,
    }
}

#[inline(never)]
pub(super) fn invoke(app: &mut App, syst: &mut SYST, func: KeyFunction) {
    match func {
        KeyFunction::None | KeyFunction::TxTone => {}
        // Side keys still work under key lock, but EXIT wouldn't: an app or
        // a scan started on a locked radio would leave no way to stop it.
        KeyFunction::OpenText | KeyFunction::Scan if app.key_lock => {}
        KeyFunction::WideNarrow => {
            app.toggle_wide_narrow(syst);
            app.toast(super::TOAST_BW);
        }
        KeyFunction::Monitor => {
            app.radio.toggle_monitor();
            app.toast(super::TOAST_MONITOR);
        }
        KeyFunction::Mode => {
            app.toggle_modulation(syst);
            app.toast(super::TOAST_MODE);
        }
        KeyFunction::OpenText => {
            overlay::open_app(app, syst, overlay::SCANNER);
        }
        KeyFunction::Scan => scan::enter(app, syst),
        KeyFunction::Power => {
            app.toggle_power(syst);
            app.toast(super::TOAST_POWER);
        }
        KeyFunction::Flashlight => app.flashlight.toggle(),
        // TODO: search
        KeyFunction::Reverse => {
            app.toggle_reverse(syst);
            app.toast(super::TOAST_REVERSE);
        }
    }
}
