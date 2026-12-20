use embedded_graphics::pixelcolor::Rgb565;
use embedded_graphics::prelude::*;
use embedded_graphics::primitives::Rectangle;

use super::SCREEN_W;

/// Menu background: plain black (the logo backdrop was removed to save flash).
pub(crate) fn draw_backdrop<D>(lcd: &mut D, y: i32, h: i32)
where
    D: DrawTarget<Color = Rgb565>,
{
    lcd.fill_solid(&Rectangle::new(Point::new(0, y), Size::new(SCREEN_W as u32, h as u32)), Rgb565::BLACK).ok();
}
