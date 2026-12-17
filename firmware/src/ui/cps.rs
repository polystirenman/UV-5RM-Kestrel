use super::font::{text, FONT_9X18};
use embedded_graphics::pixelcolor::Rgb565;
use embedded_graphics::prelude::*;
use embedded_graphics::primitives::{PrimitiveStyle, Rectangle};

pub fn draw_programming<D>(target: &mut D)
where
    D: DrawTarget<Color = Rgb565>,
{
    Rectangle::new(Point::new(0, 0), Size::new(160, 128))
        .into_styled(PrimitiveStyle::with_fill(Rgb565::BLACK))
        .draw(target)
        .ok();

    text(target, "CPS", &FONT_9X18, 64, 40, Rgb565::WHITE);
    text(target, "PROGRAMMING", &FONT_9X18, 16, 72, Rgb565::WHITE);
}
