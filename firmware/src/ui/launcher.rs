use super::list::{draw_list, Cache, ListSource};
use crate::app;
use super::font::{text, FONT_5X8};
use embedded_graphics::pixelcolor::Rgb565;
use embedded_graphics::prelude::*;

struct LauncherSource<'a, 'b>(&'a mut app::App<'b>);

impl<'a, 'b> ListSource for LauncherSource<'a, 'b> {
    fn row_count(&mut self) -> usize {
        self.0.launcher_item_count()
    }


    fn label(&mut self, index: usize, w: &mut dyn crate::ui::Out) {
        self.0.launcher_label_at(index, w);
    }

    fn value(&mut self, index: usize, w: &mut dyn crate::ui::Out) -> bool {
        if self.0.launcher_available_at(index) {
            false
        } else {
            let _ = w.write_str("----");
            true
        }
    }

    fn help(&mut self, index: usize) -> &'static str {
        if !self.0.launcher_available_at(index) {
            return "Empty slot";
        }
        // By the app's name, in any case (an app renamed past this table
        // gets the plain line below).
        let mut name: crate::ui::TextBuf<16> = crate::ui::TextBuf::new();
        self.0.launcher_label_at(index, &mut name);
        let n = name.as_str().as_bytes();
        for (key, text) in HELP {
            if key.len() == n.len() && key.iter().zip(n).all(|(a, b)| *a == b.to_ascii_uppercase()) {
                return text;
            }
        }
        // Never empty: an empty line would leave the last row's help up.
        "MENU opens it"
    }
}

/// What each app is for, by name, on the menu's help line.
const HELP: [(&[u8], &str); 9] = [
    (b"SETTINGS", "All settings, with help"),
    (b"CHANNELS", "Edit, copy, sort, zones"),
    (b"LOCATOR", "Grid square to km"),
    (b"SPECTRUM", "Band scope and peaks"),
    (b"BAND SWEEP", "Sweep for signals"),
    (b"RANGE CHECK", "Two-radio link test"),
    (b"SATELLITE", "Passes, live tracking"),
    (b"SCANNER", "Band scan, hits, skips"),
    (b"FM RADIO", "Broadcast FM, sleep"),
];

pub fn draw_app_menu<D>(lcd: &mut D, app: &mut app::App, cache: &mut Cache)
where
    D: DrawTarget<Color = Rgb565>,
{
    let index = app.launcher_index();
    let mut source = LauncherSource(app);
    cache.numbered = true;
    draw_list(lcd, "Apps", &mut source, index, false, cache);

    let err = crate::app::overlay::take_load_err();
    if err != 0 {
        use crate::ui::Out;
        let mut buf: crate::ui::TextBuf<16> = crate::ui::TextBuf::new();
        let _ = (buf.write_str("LDERR "), buf.u(err as u32));
        text(lcd, buf.as_str(), &FONT_5X8, 2, crate::drivers::st7735::HEIGHT as i32 - 9, Rgb565::RED);
    }
}
