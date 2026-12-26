//! Decimal numbers for the calculator: 14 digits and an exponent, so 0.1 +
//! 0.2 is 0.3. The radio's processor has no floating point; digits one by
//! one are small and quick enough.

use crate::kit::Buf;

pub const D: usize = 14;
/// Digits shown.
const SHOW: usize = 12;

/// m0.m1m2... times ten to the `e`; zero has all digits 0.
#[derive(Clone, Copy)]
pub struct Num {
    pub neg: bool,
    pub e: i16,
    pub m: [u8; D],
}

pub const ZERO: Num = Num { neg: false, e: 0, m: [0; D] };

/// From digits, the first worth ten to the `e`: no zeros in front, rounded
/// to `keep`. None: too big.
#[inline(never)]
fn make(neg: bool, d: &[u8], e: i16, keep: usize) -> Option<Num> {
    let Some(z) = d.iter().position(|&x| x != 0) else {
        return Some(ZERO);
    };
    let mut n = Num { neg, e: e - z as i16, m: [0; D] };
    for i in 0..keep {
        n.m[i] = *d.get(z + i).unwrap_or(&0);
    }
    if *d.get(z + keep).unwrap_or(&0) >= 5 {
        let mut i = keep;
        loop {
            if i == 0 {
                // 9.99 became 10.0
                n.m[0] = 1;
                n.e += 1;
                break;
            }
            i -= 1;
            if n.m[i] < 9 {
                n.m[i] += 1;
                break;
            }
            n.m[i] = 0;
        }
    }
    if n.e > 99 {
        None
    } else if n.e < -99 {
        Some(ZERO)
    } else {
        Some(n)
    }
}

impl Num {
    pub fn is_zero(&self) -> bool {
        self.m[0] == 0
    }

    pub fn minus(mut self) -> Num {
        self.neg = !self.neg && !self.is_zero();
        self
    }

    /// Size without the sign: is it below `b`'s?
    fn below(&self, b: &Num) -> bool {
        if self.is_zero() || b.is_zero() {
            return !b.is_zero();
        }
        if self.e != b.e {
            return self.e < b.e;
        }
        self.m < b.m
    }

    #[inline(never)]
    pub fn add(&self, b: &Num) -> Option<Num> {
        let (a, b) = if self.below(b) { (b, self) } else { (self, b) };
        if b.is_zero() {
            return Some(*a);
        }
        let by = (a.e - b.e) as usize;
        if by > D {
            return Some(*a);
        }
        let mut d = [0i8; 2 * D + 2];
        for i in 0..D {
            d[1 + i] += a.m[i] as i8;
            d[1 + i + by] += if a.neg == b.neg { b.m[i] as i8 } else { -(b.m[i] as i8) };
        }
        let mut out = [0u8; 2 * D + 2];
        let mut c = 0;
        for i in (0..d.len()).rev() {
            let mut v = d[i] + c;
            c = 0;
            if v > 9 {
                v -= 10;
                c = 1;
            } else if v < 0 {
                v += 10;
                c = -1;
            }
            out[i] = v as u8;
        }
        make(a.neg, &out, a.e + 1, D)
    }

    #[inline(never)]
    pub fn mul(&self, b: &Num) -> Option<Num> {
        let mut out = [0u8; 2 * D];
        for i in (0..D).rev() {
            let mut c = 0u8;
            for j in (0..D).rev() {
                let v = out[i + j + 1] + self.m[i] * b.m[j] + c;
                out[i + j + 1] = v % 10;
                c = v / 10;
            }
            out[i] = c;
        }
        make(self.neg != b.neg, &out, self.e + b.e + 1, D)
    }

    /// None: by zero.
    #[inline(never)]
    pub fn div(&self, b: &Num) -> Option<Num> {
        if b.is_zero() {
            return None;
        }
        // Long division, one digit in front for the remainder.
        let mut r = [0u8; D + 1];
        r[1..].copy_from_slice(&self.m);
        let mut q = [0u8; D + 2];
        for d in q.iter_mut() {
            loop {
                let mut t = r;
                let mut borrow = 0;
                for i in (0..=D).rev() {
                    let s = borrow + if i > 0 { b.m[i - 1] } else { 0 };
                    borrow = (t[i] < s) as u8;
                    t[i] = t[i] + 10 * borrow - s;
                }
                if borrow != 0 {
                    break;
                }
                r = t;
                *d += 1;
            }
            for i in 0..D {
                r[i] = r[i + 1];
            }
            r[D] = 0;
        }
        make(self.neg != b.neg, &q, self.e - b.e, D)
    }

    /// None: of a negative number.
    #[inline(never)]
    pub fn sqrt(&self) -> Option<Num> {
        if self.is_zero() {
            return Some(ZERO);
        }
        if self.neg {
            return None;
        }
        let mut half = ZERO;
        half.m[0] = 5;
        half.e = -1;
        let mut x = ZERO;
        x.m[0] = 3;
        x.e = self.e >> 1;
        // Newton: right digits double each time.
        for _ in 0..8 {
            x = self.div(&x)?.add(&x)?.mul(&half)?;
        }
        Some(x)
    }

    /// "12.5", ".5" or "7." as typed.
    #[inline(never)]
    pub fn parse(t: &[u8], neg: bool) -> Num {
        let dot = t.iter().position(|&c| c == b'.').unwrap_or(t.len());
        let mut d = [0u8; 16];
        let mut n = 0;
        for &c in t {
            if c != b'.' && n < 16 {
                d[n] = c - b'0';
                n += 1;
            }
        }
        make(neg, &d, dot as i16 - 1, D).unwrap_or(ZERO)
    }

    /// At most 16 characters; with an exponent when it's very big or small.
    #[inline(never)]
    pub fn show(&self, b: &mut Buf) {
        let sci = self.e >= SHOW as i16 || self.e < -5;
        let keep = if sci { 10 } else if self.e < 0 { (14 + self.e as usize as i16).min(SHOW as i16) as usize } else { SHOW };
        let n = make(self.neg, &self.m, self.e, keep).unwrap_or(*self);
        if n.neg {
            b.s(b"-");
        }
        let last = n.m.iter().rposition(|&x| x != 0).unwrap_or(0) as i16;
        // The digit worth ten to the 0 is number `one`.
        let one = if sci { 0 } else { n.e };
        let mut i = one.min(0);
        while i <= last.max(one) {
            b.s(&[b'0' + if i < 0 { 0 } else { n.m[i as usize] }]);
            if i == one && last > one {
                b.s(b".");
            }
            i += 1;
        }
        if sci {
            b.s(if n.e < 0 { b"E-" } else { b"E" }).u(n.e.unsigned_abs() as u32, 1);
        }
    }
}
