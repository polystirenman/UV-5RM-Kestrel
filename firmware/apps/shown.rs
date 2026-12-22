// Drawing without flicker, shared by the apps.
//
// Wiping an area and drawing it again is seen as flicker. `line` paints text
// with its background straight over the old text, fills only what is left of
// its strip, and does nothing at all if the same is already on screen.

use bf5rh_abi::Api;

/// What the numbered strips show, as hashes (0: nothing yet).
pub struct Shown<const N: usize>(pub [u32; N]);

impl<const N: usize> Shown<N> {
    pub const fn new() -> Self {
        Shown([0; N])
    }

    /// The screen was wiped: everything is to be painted again.
    pub fn clear(&mut self) {
        for h in self.0.iter_mut() {
            unsafe { core::ptr::write_volatile(h, 0) };
        }
    }

    /// Text at `x` in strip `id`, which spans `x0`..`x1`.
    #[inline(always)]
    pub fn line(&mut self, api: &Api, id: usize, x0: i16, x1: i16, x: i16, y: i16, t: &[u8], fg: u16, bg: u16, f: u8) {
        over(api, &mut self.0[id], x0, x1, x, y, t, fg, bg, f);
    }
}

#[inline(never)]
fn over(api: &Api, was: &mut u32, x0: i16, x1: i16, x: i16, y: i16, t: &[u8], fg: u16, bg: u16, f: u8) {
    let mut h = ((fg as u32) << 16 | x as u32).wrapping_mul(0x0100_0193) ^ bg as u32;
    for &c in t {
        h = (h ^ c as u32).wrapping_mul(0x0100_0193);
    }
    h |= 1;
    if *was == h {
        return;
    }
    *was = h;
    let hgt = [8, 10, 18, 15][f as usize & 3];
    let gap = |a: i16, b: i16| {
        if b > a {
            (api.fill_rect)(a, y, (b - a) as u16, hgt, bg);
        }
    };
    gap(x0, x);
    let end = (api.draw_text)(x, y, t.as_ptr(), t.len() as u16, fg, bg, f) as i16;
    gap(end, x1);
}
