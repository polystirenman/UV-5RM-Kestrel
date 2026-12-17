//! Frequency history (`#` 6): the last ten VFO frequencies where the squelch
//! opened, newest first. Kept in RAM only, so it starts empty at power on.
//! UP/DOWN pick, MENU tunes the active side's VFO there, EXIT goes back.

use super::{App, ChVfoMode, Mode};
use crate::device::keypad::{KeyEvent, KeyEventKind, KeyId};
use cortex_m::peripheral::SYST;

pub(super) const LEN: usize = 10;

pub(super) struct History {
    freqs: [u32; LEN],
    count: u8,
    sel: u8,
}

impl History {
    pub(super) const fn new() -> Self {
        History { freqs: [0; LEN], count: 0, sel: 0 }
    }
}

/// The squelch just opened: note the frequency if the side is on its VFO.
pub(super) fn heard(app: &mut App) {
    if !matches!(app.mode, Mode::Standby | Mode::Scan) {
        return;
    }
    let s = &app.sides[app.watching];
    if s.vfo_chan != ChVfoMode::Vfo {
        return;
    }
    let f = s.rx_freq_hz;
    let h = &mut app.history;
    let n = h.count as usize;
    // Already listed: move it to the top; else push the oldest out.
    let at = h.freqs[..n].iter().position(|&x| x == f).unwrap_or(n.min(LEN - 1));
    // A plain loop: copy_within would pull in a 1.4 KB memmove.
    for i in (0..at).rev() {
        h.freqs[i + 1] = h.freqs[i];
    }
    h.freqs[0] = f;
    h.count = (n + (at == n) as usize).min(LEN) as u8;
}

pub(super) fn open(app: &mut App) {
    app.history.sel = 0;
    app.input.clear();
    app.mode = Mode::History;
}

pub(super) fn dispatch(app: &mut App, syst: &mut SYST, ev: KeyEvent) {
    let h = &mut app.history;
    let n = h.count.max(1);
    match (ev.kind, ev.key) {
        (KeyEventKind::Single | KeyEventKind::Repeat, KeyId::Up) => h.sel = (h.sel + n - 1) % n,
        (KeyEventKind::Single | KeyEventKind::Repeat, KeyId::Down) => h.sel = (h.sel + 1) % n,
        (KeyEventKind::Single, KeyId::Menu) if h.count > 0 => {
            let f = h.freqs[h.sel as usize];
            if app.sides[app.master].vfo_chan == ChVfoMode::Channel {
                app.toggle_vfo_channel(syst);
            }
            let s = &mut app.sides[app.master];
            s.rx_freq_hz = f;
            s.auto_modulation();
            s.refresh_cfg_freqs();
            app.save_vfo();
            app.mode = Mode::Standby;
            app.sync_watching_to_master(syst);
        }
        (KeyEventKind::Single, KeyId::Exit | KeyId::Menu) => app.mode = Mode::Standby,
        _ => {}
    }
}

impl App<'_> {
    pub fn history_len(&self) -> usize {
        self.history.count as usize
    }
    pub fn history_freq(&self, i: usize) -> u32 {
        self.history.freqs[i]
    }
    pub fn history_sel(&self) -> usize {
        self.history.sel as usize
    }
}
