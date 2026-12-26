#![no_std]
#![no_main]

//! RADIO CALC: the sums of the hobby, worked out while you type: antenna
//! lengths, watts and dBm, SWR, how far the horizon is, free space loss.
//! The radio goes on receiving.
//!
//! ^v the sum, MENU the next number, digits and * (point) type it, # its
//! sign, EXIT deletes, then leaves (hold it to leave at once).

#[path = "../../kit.rs"]
mod kit;
#[path = "../../shown.rs"]
mod shown;

use bf5rh_abi::{Api, AppEvent, AppResult};
use kit::*;
use shown::Shown;

const PAGES: usize = 5;
const NAMES: [&[u8]; PAGES] = [b"Antenna", b"Power", b"SWR", b"Horizon", b"Path loss"];
/// Of each number: what it is, its unit, what it starts as (in hundredths).
const FIELDS: [&[(&[u8], &[u8], i32)]; PAGES] = [
    &[(b"Frequency", b"MHz", 14_550)],
    &[(b"Watts", b"W", 500), (b"or dBm", b"dBm", 3_000)],
    &[(b"Forward", b"W", 500), (b"Reflected", b"W", 20)],
    &[(b"Antenna A up", b"m", 200), (b"Antenna B up", b"m", 1_000)],
    &[(b"Frequency", b"MHz", 14_550), (b"Distance", b"km", 1_000), (b"Power", b"W", 500)],
];
const TYPED: usize = 8;

struct S {
    page: usize,
    field: usize,
    val: [[f32; 3]; PAGES],
    typed: [u8; TYPED],
    n: usize,
    neg: bool,
    full: bool,
    dirty: bool,
}

static mut ST: S = S {
    page: 0,
    field: 0,
    val: [[0.0; 3]; PAGES],
    typed: [0; TYPED],
    n: 0,
    neg: false,
    full: true,
    dirty: true,
};

fn s() -> &'static mut S {
    unsafe { &mut *core::ptr::addr_of_mut!(ST) }
}

#[no_mangle]
pub extern "C" fn app_entry(api: &Api, ev: AppEvent) -> AppResult {
    set_api(api);
    match ev {
        AppEvent::Enter => {
            for (p, f) in FIELDS.iter().enumerate() {
                for (i, x) in f.iter().enumerate() {
                    s().val[p][i] = x.2 as f32 / 100.0;
                }
            }
            // The antenna for the frequency in use, to begin with.
            let mhz = ((api.get_master_freq)() / 10) as f32 / 100_000.0;
            s().val[0][0] = mhz;
            s().val[4][0] = mhz;
            listen();
        }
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

// --- the sums --------------------------------------------------------------------

fn sqrt(v: f32) -> f32 {
    if v <= 0.0 {
        return 0.0;
    }
    let mut x = f32::from_bits((v.to_bits() >> 1) + 0x1FBD_1DF5);
    for _ in 0..3 {
        x = 0.5 * (x + v / x);
    }
    x
}

#[inline(never)]
fn log10(v: f32) -> f32 {
    if v <= 0.0 {
        return -99.0;
    }
    let b = v.to_bits();
    let mut e = (b >> 23) as i32 - 127;
    let mut m = f32::from_bits(b & 0x007F_FFFF | 0x3F80_0000);
    if m > 1.414_213_5 {
        m *= 0.5;
        e += 1;
    }
    let y = (m - 1.0) / (m + 1.0);
    let q = y * y;
    let ln = 2.0 * y * (1.0 + q * (1.0 / 3.0 + q * (0.2 + q * (1.0 / 7.0 + q / 9.0))));
    e as f32 * 0.301_03 + ln * 0.434_294_5
}

/// Ten to the `x`.
#[inline(never)]
fn pow10(x: f32) -> f32 {
    let t = x.clamp(-30.0, 30.0) * 3.321_928;
    let n = if t < 0.0 { t as i32 - 1 } else { t as i32 };
    let f = (t - n as f32) * 0.693_147_2;
    let p = 1.0 + f * (1.0 + f * (0.5 + f * (1.0 / 6.0 + f * (1.0 / 24.0 + f * (1.0 / 120.0 + f / 720.0)))));
    p * f32::from_bits(((n + 127) as u32) << 23)
}

/// With `dec` decimals (0 to 4).
#[inline(never)]
fn num(b: &mut Buf, v: f32, dec: usize) {
    let k = [1u32, 10, 100, 1_000, 10_000][dec];
    let a = if v < 0.0 { -v } else { v };
    let whole = a * k as f32 + 0.5;
    if whole >= 4.0e9 {
        b.s(b"too big");
        return;
    }
    let w = whole as u32;
    if v < 0.0 && w > 0 {
        b.s(b"-");
    }
    b.u(w / k, 1);
    if dec > 0 {
        b.s(b".").u(w % k, dec);
    }
}

/// A length: metres, or centimetres below one.
fn length(b: &mut Buf, m: f32) {
    if m >= 1.0 {
        num(b, m, 3);
        b.s(b" m");
    } else {
        num(b, m * 100.0, 1);
        b.s(b" cm");
    }
}

fn watts(b: &mut Buf, w: f32) {
    const UNITS: [&[u8]; 5] = [b" W", b" mW", b" uW", b" nW", b" pW"];
    let (mut v, mut u) = (w, 0);
    while v < 0.9995 && u < 4 {
        v *= 1_000.0;
        u += 1;
    }
    num(b, v, 2);
    b.s(UNITS[u]);
}

fn dbm(w: f32) -> f32 {
    10.0 * log10(w) + 30.0
}

const ROWS: usize = 5;

/// The results: a name and a value each. False: this row is empty.
#[inline(never)]
fn result(p: usize, v: &[f32; 3], row: usize, b: &mut Buf) -> &'static [u8] {
    // Wire is cut 5 % shorter than the wave in free space.
    let wave = if v[0] > 0.0 { 299.792_46 / v[0] } else { 0.0 };
    match (p, row) {
        (0, _) if wave == 0.0 => b"",
        (0, 0) => {
            length(b, wave);
            b"Wavelength"
        }
        (0, 1) => {
            length(b, wave * 0.237_5);
            b"1/4 whip"
        }
        (0, 2) => {
            length(b, wave * 0.475);
            b"1/2 dipole"
        }
        (0, 3) => {
            length(b, wave * 0.593_75);
            b"5/8 whip"
        }
        (0, 4) => {
            length(b, wave * 0.95);
            b"Full loop"
        }
        (1, 0) if v[0] > 0.0 => {
            num(b, dbm(v[0]), 1);
            b.s(b" dBm");
            b"W is"
        }
        (1, 1) if v[0] > 0.0 => {
            num(b, sqrt(v[0] * 50.0), 1);
            b.s(b" V at 50 ohm");
            b"and"
        }
        (1, 2) => {
            watts(b, pow10((v[1] - 30.0) / 10.0));
            b"dBm is"
        }
        (2, _) if v[0] <= 0.0 || v[1] >= v[0] => {
            if row == 0 {
                b.s(b"needs more forward");
            }
            b""
        }
        (2, 0) => {
            let g = sqrt(v[1] / v[0]);
            num(b, (1.0 + g) / (1.0 - g), 2);
            b"SWR"
        }
        (2, 1) => {
            num(b, v[1] / v[0] * 100.0, 1);
            b.s(b" %");
            b"Comes back"
        }
        (2, 2) => {
            if v[1] > 0.0 {
                num(b, -10.0 * log10(v[1] / v[0]), 1);
                b.s(b" dB");
            } else {
                b.s(b"perfect");
            }
            b"Return loss"
        }
        (3, 0..=2) => {
            let (a, c) = (sqrt(v[0]), sqrt(v[1]));
            num(b, 4.12 * [a + c, a, c][row], 1);
            b.s(b" km");
            [&b"A to B"[..], b"A to horizon", b"B to horizon"][row]
        }
        (4, _) if v[0] <= 0.0 || v[1] <= 0.0 => b"",
        (4, 0 | 1) => {
            let loss = 32.45 + 20.0 * (log10(v[0]) + log10(v[1]));
            if row == 0 {
                num(b, loss, 1);
                b.s(b" dB");
                return b"Loss";
            }
            if v[2] > 0.0 {
                num(b, dbm(v[2]) - loss, 0);
                b.s(b" dBm");
            }
            b"Received"
        }
        _ => b"",
    }
}

// --- keys ------------------------------------------------------------------------

#[inline(never)]
fn typed_value(st: &S) -> f32 {
    let (mut v, mut k, mut dot) = (0u32, 1u32, false);
    for &c in &st.typed[..st.n] {
        if c == b'.' {
            dot = true;
        } else {
            v = v * 10 + (c - b'0') as u32;
            if dot {
                k *= 10;
            }
        }
    }
    let x = v as f32 / k as f32;
    if st.neg {
        -x
    } else {
        x
    }
}

#[inline(never)]
fn key(api: &Api, id: u8) -> AppResult {
    let st = s();
    st.dirty = true;
    match id {
        0..=9 | K_STAR => {
            let c = if id == K_STAR { b'.' } else { b'0' + id };
            if st.n < TYPED && !(c == b'.' && st.typed[..st.n].contains(&b'.')) {
                st.typed[st.n] = c;
                st.n += 1;
            }
        }
        // Only dBm goes below zero.
        K_HASH if st.page == 1 && st.field == 1 => {
            if st.n == 0 {
                st.val[1][1] = -st.val[1][1];
                return AppResult::Continue;
            }
            st.neg = !st.neg;
        }
        K_UP | K_DOWN => {
            st.page = (st.page + if id == K_UP { PAGES - 1 } else { 1 }) % PAGES;
            st.field = 0;
            st.full = true;
            st.n = 0;
            st.neg = false;
        }
        K_MENU => {
            st.field = (st.field + 1) % FIELDS[st.page].len();
            st.n = 0;
            st.neg = false;
        }
        K_EXIT => {
            if st.n == 0 {
                return bye(api);
            }
            st.n -= 1;
            // All deleted: the next number starts without this one's sign.
            st.neg &= st.n > 0;
        }
        _ => {}
    }
    if st.n > 0 {
        st.val[st.page][st.field] = typed_value(st);
    }
    AppResult::Continue
}

// --- drawing ---------------------------------------------------------------------

static mut SHOWN: Shown<{ 1 + 6 + 2 * ROWS }> = Shown::new();

#[inline(never)]
fn draw(api: &Api) {
    let st = s();
    let sh = unsafe { &mut *core::ptr::addr_of_mut!(SHOWN) };
    if st.full {
        st.full = false;
        st.dirty = true;
        page(b"Radio calc");
        hints(b"^v sum|MENU next number|* point|EXIT del|# +- dBm");
        sh.clear();
    }
    if !st.dirty {
        return;
    }
    st.dirty = false;
    let name = NAMES[st.page];
    sh.line(api, 0, 80, W - 3, W - 3 - name.len() as i16 * 6, 0, name, CYAN, BLACK, F6);
    let f = FIELDS[st.page];
    for i in 0..f.len() {
        let y = 14 + i as i16 * 13;
        let here = i == st.field;
        let bg = if here { SELECT } else { CARD };
        sh.line(api, 1 + 2 * i, 0, 80, 4, y, f[i].0, if here { WHITE } else { SUB }, bg, F6);
        let mut b = Buf::new();
        if here && st.n > 0 {
            if st.neg {
                b.s(b"-");
            }
            b.s(&st.typed[..st.n]).s(b"_");
        } else {
            let v = st.val[st.page][i];
            // As many decimals as say something.
            let mut dec = 4;
            while dec > 0 {
                let k = [1.0f32, 1.0, 10.0, 100.0, 1_000.0][dec];
                let t = v * k;
                let d = t - (if t < 0.0 { t - 0.5 } else { t + 0.5 }) as i32 as f32;
                if d > 0.02 || d < -0.02 {
                    break;
                }
                dec -= 1;
            }
            num(&mut b, v, dec);
        }
        b.s(b" ").s(f[i].1);
        sh.line(api, 2 + 2 * i, 80, W, W - 4 - b.n as i16 * 6, y, b.t(), WHITE, bg, F6);
    }
    let top = 20 + f.len() as i16 * 13;
    for r in 0..ROWS {
        let y = top + r as i16 * 13;
        if y + 10 > HINT_Y {
            break;
        }
        let mut b = Buf::new();
        let t = result(st.page, &st.val[st.page], r, &mut b);
        sh.line(api, 7 + 2 * r, 0, 76, 4, y, t, SUB, BLACK, F6);
        sh.line(api, 8 + 2 * r, 76, W, W - 4 - b.n as i16 * 6, y, b.t(), GREEN, BLACK, F6);
    }
}
