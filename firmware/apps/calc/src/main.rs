#![no_std]
#![no_main]

//! CALCULATOR: + - x / with the usual order (x and / first), percent and
//! square root, 12 digits, the last sums above. The radio goes on receiving.
//!
//! Digits, * point, # sign, ^ plus, v minus, A/B times, VM divided by,
//! BAND percent, Side 1 root, MENU equals, EXIT deletes, then leaves
//! (hold it to leave at once).

#[path = "../../kit.rs"]
mod kit;
mod num;
#[path = "../../shown.rs"]
mod shown;

use bf5rh_abi::{Api, AppEvent, AppResult};
use kit::*;
use num::{Num, ZERO};
use shown::Shown;

const TYPED: usize = 13;
const LINE: usize = 26;
const PAST: usize = 3;

/// A sum so far: `acc` op1 `term` op2 (the number being typed).
#[derive(Clone, Copy)]
struct Sum {
    acc: Num,
    op1: u8,
    term: Num,
    op2: u8,
    text: [u8; LINE],
    n: usize,
}

const NO_SUM: Sum = Sum { acc: ZERO, op1: 0, term: ZERO, op2: 0, text: [0; LINE], n: 0 };

impl Sum {
    /// More text; the oldest goes when it's full.
    #[inline(never)]
    fn write(&mut self, t: &[u8]) {
        for &c in t {
            if self.n == LINE {
                for i in 1..LINE {
                    self.text[i - 1] = self.text[i];
                }
                self.n -= 1;
            }
            self.text[self.n] = c;
            self.n += 1;
        }
    }

    /// `term` op2 `x`.
    fn product(&self, x: &Num) -> Option<Num> {
        match self.op2 {
            0 => Some(*x),
            b'x' => self.term.mul(x),
            _ => self.term.div(x),
        }
    }

    /// The number `x` and then `op` ('=' for the end).
    #[inline(never)]
    fn push(&mut self, x: &Num, op: u8) -> Option<()> {
        let mut b = Buf::new();
        x.show(&mut b);
        self.write(b.t());
        self.write(&[op]);
        let t = self.product(x)?;
        if op == b'x' || op == b'/' {
            self.term = t;
            self.op2 = op;
            return Some(());
        }
        self.op2 = 0;
        self.acc = match self.op1 {
            0 => t,
            b'+' => self.acc.add(&t)?,
            _ => self.acc.add(&t.minus())?,
        };
        self.op1 = op;
        Some(())
    }
}

struct S {
    sum: Sum,
    /// Before the last operator, and the number then: to change it.
    was: Sum,
    was_x: Num,
    /// The number: typed text, or a result.
    typed: [u8; TYPED],
    n: usize,
    neg: bool,
    x: Num,
    have: bool,
    done: bool,
    error: bool,
    past: [[u8; LINE]; PAST],
    past_n: [usize; PAST],
    full: bool,
}

static mut ST: S = S {
    sum: NO_SUM,
    was: NO_SUM,
    was_x: ZERO,
    typed: [0; TYPED],
    n: 0,
    neg: false,
    x: ZERO,
    have: false,
    done: false,
    error: false,
    past: [[0; LINE]; PAST],
    past_n: [0; PAST],
    full: true,
};

fn s() -> &'static mut S {
    unsafe { &mut *core::ptr::addr_of_mut!(ST) }
}

#[no_mangle]
pub extern "C" fn app_entry(api: &Api, ev: AppEvent) -> AppResult {
    set_api(api);
    match ev {
        AppEvent::Enter => listen(),
        AppEvent::Key { id: K_EXIT, kind: LONG } => return bye(api),
        AppEvent::Key { id, kind } if kind == SINGLE => return key(api, id),
        AppEvent::Draw => draw(api),
        _ => {}
    }
    AppResult::Continue
}

fn bye(api: &Api) -> AppResult {
    (api.set_af_out)(false);
    AppResult::Exit
}

// --- keys ------------------------------------------------------------------------

impl S {
    fn value(&self) -> Num {
        if self.n > 0 {
            Num::parse(&self.typed[..self.n], self.neg)
        } else {
            self.x
        }
    }

    fn set(&mut self, x: Num) {
        self.x = x;
        self.n = 0;
        self.have = true;
        self.done = false;
    }

    /// Nothing typed, no sum.
    fn clear(&mut self) {
        self.sum = NO_SUM;
        self.was = NO_SUM;
        self.n = 0;
        self.neg = false;
        self.x = ZERO;
        self.have = false;
        self.done = false;
        self.error = false;
    }

    #[inline(never)]
    fn type_in(&mut self, c: u8) {
        if self.done {
            self.clear();
        }
        if self.n == 0 {
            self.neg = false;
        }
        let digits = self.typed[..self.n].iter().filter(|&&c| c != b'.').count();
        let dot = digits < self.n;
        if c == b'.' && dot || c != b'.' && digits == TYPED - 1 {
            return;
        }
        if self.n == 1 && self.typed[0] == b'0' && c != b'.' {
            self.n = 0;
        }
        if self.n == 0 && c == b'.' {
            self.typed[0] = b'0';
            self.n = 1;
        }
        self.typed[self.n] = c;
        self.n += 1;
        self.have = true;
    }

    #[inline(never)]
    fn op(&mut self, op: u8) -> Option<()> {
        let x = if self.have {
            self.value()
        } else if self.was.n > 0 || self.sum.n > 0 {
            // Another operator straight after one: instead of it.
            self.sum = self.was;
            self.was_x
        } else {
            ZERO
        };
        self.was = self.sum;
        self.was_x = x;
        self.sum.push(&x, op)?;
        self.n = 0;
        self.have = false;
        self.done = false;
        Some(())
    }

    #[inline(never)]
    fn equals(&mut self) -> Option<()> {
        if self.sum.n == 0 || self.done {
            return Some(());
        }
        if !self.have {
            // "5 + =": the operator is dropped.
            let (sum, x) = (self.was, self.was_x);
            self.sum = sum;
            self.set(x);
        }
        let x = self.value();
        self.sum.push(&x, b'=')?;
        let r = self.sum.acc;
        let mut b = Buf::new();
        r.show(&mut b);
        self.sum.write(b.t());
        for i in 1..PAST {
            self.past[i - 1] = self.past[i];
            self.past_n[i - 1] = self.past_n[i];
        }
        self.past[PAST - 1] = self.sum.text;
        self.past_n[PAST - 1] = self.sum.n;
        self.clear();
        self.set(r);
        self.done = true;
        Some(())
    }
}

#[inline(never)]
fn key(api: &Api, id: u8) -> AppResult {
    let st = s();
    if st.error {
        st.clear();
        return AppResult::Continue;
    }
    let good = match id {
        0..=9 => {
            st.type_in(b'0' + id);
            Some(())
        }
        K_STAR => {
            st.type_in(b'.');
            Some(())
        }
        K_HASH => {
            if st.n > 0 {
                st.neg = !st.neg;
            } else if st.have {
                st.x = st.x.minus();
            }
            Some(())
        }
        K_UP => st.op(b'+'),
        K_DOWN => st.op(b'-'),
        K_AB => st.op(b'x'),
        K_VM => st.op(b'/'),
        K_BAND if st.have => {
            // 200 + 10 %: ten percent of the 200.
            let mut hundredth = ZERO;
            hundredth.m[0] = 1;
            hundredth.e = -2;
            let of = st.sum.op1 != 0 && st.sum.op2 == 0;
            let x = st.value().mul(&hundredth);
            let x = if of { x.and_then(|x| x.mul(&st.sum.acc)) } else { x };
            x.map(|x| st.set(x))
        }
        K_SIDE1 if st.have => st.value().sqrt().map(|x| st.set(x)),
        K_MENU => st.equals(),
        K_EXIT => {
            if st.n > 0 && !st.done {
                st.n -= 1;
                if st.n == 0 {
                    st.have = false;
                    st.neg = false;
                }
            } else if st.have || st.sum.n > 0 {
                st.clear();
            } else {
                return bye(api);
            }
            Some(())
        }
        _ => Some(()),
    };
    st.error = good.is_none();
    AppResult::Continue
}

// --- drawing ---------------------------------------------------------------------

static mut SHOWN: Shown<{ PAST + 2 }> = Shown::new();

#[inline(never)]
fn draw(api: &Api) {
    let st = s();
    let sh = unsafe { &mut *core::ptr::addr_of_mut!(SHOWN) };
    if st.full {
        st.full = false;
        page(b"Calculator");
        fill(4, 52, W - 8, 1, QUIET);
        hints(b"^ +|v -|A/B x|VM /|BAND %|* .|# +-|MENU =|EXIT del|S1 root");
        sh.clear();
    }
    let mut right = |id: usize, y: i16, t: &[u8], col: u16, f: u8| {
        let w = if f == F9 { 9 } else { 6 };
        sh.line(api, id, 0, W, (W - 2 - t.len() as i16 * w).max(0), y, t, col, BLACK, f);
    };
    for i in 0..PAST {
        right(i, 16 + i as i16 * 12, &st.past[i][..st.past_n[i]], if i + 1 == PAST { SUB } else { DIM }, F6);
    }
    right(PAST, 60, &st.sum.text[..st.sum.n], CYAN, F6);
    let mut b = Buf::new();
    if st.error {
        b.s(b"Not possible");
    } else if st.n > 0 {
        if st.neg {
            b.s(b"-");
        }
        b.s(&st.typed[..st.n]);
    } else {
        // Before the next number, the last one stays in view.
        if st.have { st.x } else { ZERO }.show(&mut b);
    }
    let col = if st.error { RED } else if st.done { GREEN } else if st.have { WHITE } else { DIM };
    right(PAST + 1, 80, b.t(), col, F9);
}
