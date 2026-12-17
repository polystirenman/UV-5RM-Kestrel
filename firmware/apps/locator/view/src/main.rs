#![no_std]
#![no_main]

//! LOCATOR, main screen: the other station (TO) and you (MY), each as a
//! Maidenhead square and latitude / longitude, the distance and bearing
//! between them, and a compass needle pointing there (north up: the radio
//! has no magnetic sensor, so turn it until N faces north).
//!
//! Keys: # pick TO / MY, MENU edit it (the editor, part 2), EXIT leave.

#[path = "../../common.rs"]
mod common;

use bf5rh_abi::{Api, AppEvent, AppResult};
use common::*;

// The compass, right of the readings.
const CX: i16 = 120;
const CY: i16 = 80;
const R: i16 = 28;

const CARD16: &[u8; 48] = b"N  NNENE ENEE  ESESE SSES  SSWSW WSWW  WNWNW NNW";

struct S {
    rec: Rec,
    sel: usize,
    full: bool,
    dirty: bool,
    /// Distance in 0.1 km and bearing in degrees, when both are known.
    res: Option<(u32, u16, u16)>,
}

static mut ST: S = S { rec: EMPTY, sel: TO, full: true, dirty: true, res: None };

fn s() -> &'static mut S {
    unsafe { &mut *core::ptr::addr_of_mut!(ST) }
}

#[no_mangle]
pub extern "C" fn app_entry(api: &Api, ev: AppEvent) -> AppResult {
    unsafe { API_PTR = api as *const Api };
    match ev {
        AppEvent::Enter => enter(api),
        AppEvent::Key { id, kind } => key(api, id, kind),
        AppEvent::Draw => draw(api),
        _ => AppResult::Continue,
    }
}

// --- maths (f32: f64 soft-float would not fit) ------------------------------

const PI: f32 = core::f32::consts::PI;
const DEG: f32 = PI / 180.0;

fn sin(x: f32) -> f32 {
    // to -pi..pi, then -pi/2..pi/2 (sin(pi - x) = sin x)
    let mut x = x - ((x / (2.0 * PI)) as i32 as f32) * 2.0 * PI;
    if x > PI {
        x -= 2.0 * PI;
    } else if x < -PI {
        x += 2.0 * PI;
    }
    if x > PI / 2.0 {
        x = PI - x;
    } else if x < -PI / 2.0 {
        x = -PI - x;
    }
    let x2 = x * x;
    x * (1.0 - x2 / 6.0 * (1.0 - x2 / 20.0 * (1.0 - x2 / 42.0 * (1.0 - x2 / 72.0))))
}

fn cos(x: f32) -> f32 {
    sin(x + PI / 2.0)
}

fn sqrt(x: f32) -> f32 {
    if x <= 0.0 {
        return 0.0;
    }
    let mut y = f32::from_bits((x.to_bits() >> 1) + 0x1FC0_0000);
    for _ in 0..3 {
        y = 0.5 * (y + x / y);
    }
    y
}

/// atan for |z| <= 1 (error about 1e-5 rad).
fn atan1(z: f32) -> f32 {
    let z2 = z * z;
    z * (0.999_866 + z2 * (-0.330_299_5 + z2 * (0.180_141 + z2 * (-0.085_133 + z2 * 0.020_835_1))))
}

fn atan2(y: f32, x: f32) -> f32 {
    if x == 0.0 && y == 0.0 {
        return 0.0;
    }
    let (ax, ay) = (if x < 0.0 { -x } else { x }, if y < 0.0 { -y } else { y });
    let mut a = if ax >= ay { atan1(ay / ax) } else { PI / 2.0 - atan1(ax / ay) };
    if x < 0.0 {
        a = PI - a;
    }
    if y < 0.0 { -a } else { a }
}

fn compute(st: &mut S) {
    let (a, b) = (st.rec.pos[MY], st.rec.pos[TO]);
    st.res = if a.0 == NOT_SET || b.0 == NOT_SET {
        None
    } else {
        let r = 1e-5 * DEG;
        let (p1, p2, dl) = (a.0 as f32 * r, b.0 as f32 * r, (b.1 - a.1) as f32 * r);
        // Great circle (haversine) and the initial bearing.
        let (sp, sl) = (sin((p2 - p1) / 2.0), sin(dl / 2.0));
        let h = sp * sp + cos(p1) * cos(p2) * sl * sl;
        let km10 = 2.0 * 63_710.0 * atan2(sqrt(h), sqrt(1.0 - h));
        Some(((km10 + 0.5) as u32, bearing(p1, p2, dl), bearing(p2, p1, -dl)))
    };
}

/// The initial great-circle bearing from latitude `p1` to `p2`, `dl` east.
fn bearing(p1: f32, p2: f32, dl: f32) -> u16 {
    let y = sin(dl) * cos(p2);
    let x = cos(p1) * sin(p2) - sin(p1) * cos(p2) * cos(dl);
    let mut brg = atan2(y, x) / DEG;
    if brg < 0.0 {
        brg += 360.0;
    }
    ((brg + 0.5) as u32 % 360) as u16
}

// --- app -----------------------------------------------------------------

fn enter(api: &Api) -> AppResult {
    let st = s();
    st.rec = load(api);
    if st.rec.my_auto {
        st.rec.pos[MY] = settings_pos(api);
        st.rec.len[MY] = 0;
    }
    // Back from the editor: on the one just edited; else on yours if unknown.
    let mut h = [0u8; 1];
    st.sel = if (api.handoff_read)(h.as_mut_ptr(), 1) == 1 {
        (h[0] & 1) as usize
    } else if st.rec.pos[MY].0 == NOT_SET {
        MY
    } else {
        TO
    };
    compute(st);
    st.full = true;
    AppResult::Continue
}

fn key(api: &Api, id: u8, kind: u8) -> AppResult {
    let st = s();
    if kind != KIND_SINGLE {
        return AppResult::Continue;
    }
    match id {
        KEY_EXIT => return AppResult::Exit,
        KEY_POUND | KEY_UP | KEY_DOWN => {
            st.sel ^= 1;
            st.dirty = true;
        }
        KEY_MENU | 0..=9 => {
            (api.handoff_write)([st.sel as u8].as_ptr(), 1);
            return AppResult::Chain(SEG_EDIT);
        }
        _ => {}
    }
    AppResult::Continue
}

// --- drawing ---------------------------------------------------------------

fn draw(api: &Api) -> AppResult {
    let st = s();
    if !st.dirty && !st.full {
        return AppResult::Continue;
    }
    if st.full {
        title(api, b"Locator");
        let my = st.rec.pos[MY].0 != NOT_SET;
        let (src, sc): (&[u8], u16) = if !my {
            (b"My: not set", AMBER)
        } else if st.rec.my_auto {
            (b"My: settings", SUB)
        } else {
            (b"My: typed", SUB)
        };
        put(api, 158 - src.len() as i16 * 5, 1, src, sc, BLACK, F5);
        draw_result(api, st);
        draw_compass(api, st.res.map_or(-1, |r| r.1 as i32));
        hints(api, &[(b"MENU", b"edit"), (b"#", b"To/my"), (b"EXIT", b"")]);
    }
    for (k, x) in [(TO, 2i16), (MY, 81)] {
        draw_pos(api, st, k, x);
    }
    st.full = false;
    st.dirty = false;
    AppResult::Continue
}

/// One card: the square, then latitude and longitude.
fn draw_pos(api: &Api, st: &S, k: usize, x: i16) {
    let active = st.sel == k;
    card(api, x, 13, 77, 35, if active { ACCENT } else { HAIR });
    put(api, x + 4, 16, if k == TO { b"TO" } else { b"MY" }, if active { WHITE } else { SUB }, CARD, F5);
    let (lat, lon) = st.rec.pos[k];
    if lat == NOT_SET {
        put(api, x + 20, 15, b"------", DIM, CARD, F6);
        put(api, x + 4, 30, if k == MY { b"MENU: type it" } else { b"MENU: set" }, DIM, CARD, F5);
        return;
    }
    let sq = to_square(lat, lon);
    let n = if st.rec.len[k] == 4 { 4 } else { 6 };
    put(api, x + 20, 15, &sq[..n], if active { CYAN } else { WHITE }, CARD, F6);
    let mut b = Buf::new();
    b.deg(lat, true);
    put(api, x + 4, 28, b.t(), SUB, CARD, F5);
    let mut b = Buf::new();
    b.deg(lon, false);
    put(api, x + 4, 37, b.t(), SUB, CARD, F5);
}

fn draw_result(api: &Api, st: &S) {
    put(api, 4, 52, b"Distance", SUB, BLACK, F5);
    put(api, 4, 81, b"Bearing", SUB, BLACK, F5);
    let Some((km10, brg, back)) = st.res else {
        put(api, 4, 61, b"----", DIM, BLACK, F9);
        put(api, 4, 90, b"---", DIM, BLACK, F9);
        return;
    };
    let mut b = Buf::new();
    b.u(km10 / 10, 1);
    if km10 < 1000 {
        b.ch(b'.');
        b.u(km10 % 10, 1);
    }
    let x = put(api, 4, 61, b.t(), WHITE, BLACK, F9);
    put(api, x + 2, 69, b"km", SUB, BLACK, F5);
    let mut b = Buf::new();
    b.u(brg as u32, 3);
    let x = put(api, 4, 90, b.t(), AMBER, BLACK, F9);
    fill(api, x + 1, 91, 3, 3, AMBER); // degree mark
    let i = ((brg as u32 * 2 + 22) / 45 % 16) as usize * 3;
    put(api, x + 7, 97, &CARD16[i..i + 3], WHITE, BLACK, F6);
    // Where the other station points to reach you.
    let x = put(api, 44, 81, b"Back", DIM, BLACK, F5);
    let mut b = Buf::new();
    b.u(back as u32, 3);
    put(api, x + 5, 81, b.t(), SUB, BLACK, F5);
}

fn dot(api: &Api, x: i16, y: i16, s: i16, c: u16) {
    fill(api, x - s / 2, y - s / 2, s, s, c);
}

/// A point `r` from `(x, y)` at `deg` clockwise from north.
fn at_from(x: i16, y: i16, deg: f32, r: f32) -> (i16, i16) {
    let a = deg * DEG;
    ((x as f32 + sin(a) * r + 0.5) as i16, (y as f32 - cos(a) * r + 0.5) as i16)
}

fn at(deg: f32, r: f32) -> (i16, i16) {
    at_from(CX, CY, deg, r)
}

/// A line of `s`-wide dots between two points.
fn line(api: &Api, a: (i16, i16), b: (i16, i16), s: i16, c: u16) {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let n = dx.abs().max(dy.abs()).max(1);
    for i in 0..=n {
        dot(api, a.0 + dx * i / n, a.1 + dy * i / n, s, c);
    }
}

fn draw_compass(api: &Api, brg: i32) {
    let r = R as f32;
    // The ring: a dot every 7.5 degrees, a tick every 45, N in red.
    for i in 0..48 {
        let d = i as f32 * 7.5;
        if i % 6 == 0 {
            line(api, at(d, r - 3.0), at(d, r), 1, if i == 0 { RED } else { SUB });
        } else {
            let p = at(d, r);
            dot(api, p.0, p.1, 1, HAIR);
        }
    }
    for (d, t, c) in [(0.0, b"N", RED), (90.0, b"E", SUB), (180.0, b"S", SUB), (270.0, b"W", SUB)] {
        let p = at(d, r - 9.0);
        put(api, p.0 - 2, p.1 - 4, t, c, BLACK, F5);
    }
    if brg < 0 {
        dot(api, CX, CY, 3, DIM);
        return;
    }
    let b = brg as f32;
    // The needle: amber towards the station, grey tail, an arrow head.
    let tip = at(b, r - 5.0);
    line(api, at(b + 180.0, 9.0), (CX, CY), 2, DIM);
    line(api, (CX, CY), tip, 2, AMBER);
    for side in [-150.0, 150.0] {
        line(api, tip, at_from(tip.0, tip.1, b + side, 7.0), 2, AMBER);
    }
    dot(api, CX, CY, 4, WHITE);
}
