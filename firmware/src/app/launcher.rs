use super::overlay;
use super::App;

/// Shows the app list. It ends at the last installed app, so the empty
/// slots after it don't show; counted here, as it only changes over the
/// cable, which restarts the radio.
#[inline(never)]
pub fn open(app: &mut App) {
    let mut n = overlay::SLOT_COUNT;
    while n > 1 && !overlay::slot_valid(app, n - 1) {
        n -= 1;
    }
    app.launcher_len = n;
    app.mode = super::Mode::AppMenu;
}

pub fn label_at(app: &mut App, index: usize, w: &mut dyn crate::ui::Out) {
    overlay::slot_name(app, index as u8, w);
}

pub fn is_available_at(app: &mut App, index: usize) -> bool {
    overlay::slot_valid(app, index as u8)
}
