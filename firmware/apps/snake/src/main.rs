#![no_std]
#![no_main]

//! SNAKE. 2 4 6 8 (or ^v) steer, MENU starts and pauses, A/B the speed, 0
//! walls or none, * sound; without its own sound the radio goes on
//! receiving. Settings and best scores are kept (NOR 0x1F9000).

#[path = "../../kit.rs"]
mod kit;
#[path = "../../shown.rs"]
mod shown;

use bf5rh_abi::{Api, AppEvent, AppResult};
use kit::*;
use shown::Shown;

const SAVE_ADDR: u32 = 0x1F_9000;
const MAGIC: [u8; 2] = *b"SN";

const CELL: i16 = 6;
const COLS: u16 = 26;
const ROWS: u16 = 16;
const CELLS: usize = (COLS * ROWS) as usize;
const X0: i16 = 2;
const Y0: i16 = 13;

/// A step at the start of a game, 100 us.
const STEP: [u32; 3] = [2_400, 1_600, 1_050];
const BODY: u16 = 0x05A0;

#[derive(Clone, Copy, PartialEq)]
enum Is {
    Ready,
    Running,
    Paused,
    Over,
}

struct S {
    is: Is,
    /// Cells from the tail to the head, round and round.
    body: [u16; CELLS],
    tail: usize,
    len: usize,
    used: [u32; (CELLS + 31) / 32],
    /// Right, down, left, up; then up to two turns waiting.
    dir: u8,
    turns: [u8; 2],
    nturns: usize,
    food: u16,
    score: u16,
    t: u32,
    rnd: u32,
    speed: usize,
    walls: bool,
    sound: bool,
    best: [u16; 6],
    beep_t: u32,
    beep_for: u32,
    note: Note,
    full: bool,
}

static mut ST: S = S {
    is: Is::Ready,
    body: [0; CELLS],
    tail: 0,
    len: 0,
    used: [0; (CELLS + 31) / 32],
    dir: 0,
    turns: [0; 2],
    nturns: 0,
    food: 0,
    score: 0,
    t: 0,
    rnd: 1,
    speed: 1,
    walls: true,
    sound: true,
    best: [0; 6],
    beep_t: 0,
    beep_for: 0,
    note: Note::new(),
    full: true,
};

fn s() -> &'static mut S {
    unsafe { &mut *core::ptr::addr_of_mut!(ST) }
}

#[no_mangle]
pub extern "C" fn app_entry(api: &Api, ev: AppEvent) -> AppResult {
    set_api(api);
    match ev {
        AppEvent::Enter => enter(),
        // Turns count from the press, not the release.
        AppEvent::Key { id, kind: PRESS } => steer(id),
        AppEvent::Key { id: K_EXIT, kind: LONG } => return bye(),
        AppEvent::Key { id, kind } if kind == SINGLE => return key(id),
        AppEvent::Key { .. } => {}
        AppEvent::Tick { .. } => tick(),
        AppEvent::Draw => draw(api),
        AppEvent::Leave => leave(),
    }
    AppResult::Continue
}

#[inline(never)]
fn enter() {
    let st = s();
    let mut b = [0u8; 15];
    if load(SAVE_ADDR, MAGIC, &mut b) && b[0] < 3 {
        st.speed = b[0] as usize;
        st.walls = b[1] != 0;
        st.sound = b[2] != 0;
        for i in 0..6 {
            st.best[i] = u16::from_le_bytes([b[3 + 2 * i], b[4 + 2 * i]]);
        }
    }
    st.rnd = now() | 1;
    audio(st);
    new_game(st);
}

#[inline(never)]
fn leave() {
    let st = s();
    if st.sound {
        sound_off();
    }
    (gapi().set_af_out)(false);
    (gapi().set_backlight_hold)(false);
    save(st);
}

fn bye() -> AppResult {
    leave();
    AppResult::Exit
}

#[inline(never)]
fn save(st: &S) {
    let mut b = [0u8; 15];
    b[0] = st.speed as u8;
    b[1] = st.walls as u8;
    b[2] = st.sound as u8;
    for i in 0..6 {
        let v = st.best[i].to_le_bytes();
        b[3 + 2 * i] = v[0];
        b[4 + 2 * i] = v[1];
    }
    store(SAVE_ADDR, MAGIC, &b);
}

fn audio(st: &S) {
    if st.sound {
        sound_on();
    } else {
        listen();
    }
}

fn blip(st: &mut S, hz: u32, long: u32) {
    if st.sound {
        beep(hz);
        st.beep_t = now();
        st.beep_for = long;
    }
}

// --- the game --------------------------------------------------------------------

impl S {
    fn taken(&self, c: u16) -> bool {
        self.used[c as usize / 32] >> (c % 32) & 1 != 0
    }

    fn mark(&mut self, c: u16, on: bool) {
        let (w, b) = (c as usize / 32, 1 << (c % 32));
        if on {
            self.used[w] |= b;
        } else {
            self.used[w] &= !b;
        }
    }

    fn head(&self) -> u16 {
        self.body[(self.tail + self.len - 1) % CELLS]
    }

    fn grow_to(&mut self, c: u16) {
        self.body[(self.tail + self.len) % CELLS] = c;
        self.len += 1;
        self.mark(c, true);
    }

    fn list(&self) -> usize {
        self.speed * 2 + self.walls as usize
    }

    /// Somewhere free; there is such a cell.
    #[inline(never)]
    fn new_food(&mut self) {
        self.rnd = (self.rnd ^ now()).wrapping_mul(0x9E37_79B1) | 1;
        let mut c = ((self.rnd >> 12) % CELLS as u32) as u16;
        while self.taken(c) {
            c = (c + 1) % CELLS as u16;
        }
        self.food = c;
    }
}

#[inline(never)]
fn new_game(st: &mut S) {
    st.is = Is::Ready;
    st.used = [0; (CELLS + 31) / 32];
    st.tail = 0;
    st.len = 0;
    for x in 0..4 {
        st.grow_to(ROWS / 2 * COLS + 5 + x);
    }
    st.dir = 0;
    st.nturns = 0;
    st.score = 0;
    st.new_food();
    st.full = true;
}

/// The cell after `c` in direction `d`; None: the wall.
fn next(c: u16, d: u8, walls: bool) -> Option<u16> {
    let (x, y) = (c % COLS, c / COLS);
    let (nx, ny, out) = match d {
        0 => ((x + 1) % COLS, y, x + 1 == COLS),
        1 => (x, (y + 1) % ROWS, y + 1 == ROWS),
        2 => ((x + COLS - 1) % COLS, y, x == 0),
        _ => (x, (y + ROWS - 1) % ROWS, y == 0),
    };
    if out && walls {
        None
    } else {
        Some(ny * COLS + nx)
    }
}

fn cell(c: u16, col: u16) {
    fill(X0 + (c % COLS) as i16 * CELL, Y0 + (c / COLS) as i16 * CELL, CELL - 1, CELL - 1, col);
}

fn over(st: &mut S) {
    st.is = Is::Over;
    (gapi().set_backlight_hold)(false);
    blip(st, 220, 5_000);
    let i = st.list();
    if st.score > st.best[i] {
        st.best[i] = st.score;
        save(st);
        st.note.say(b"A new best!", GREEN);
    } else {
        st.note.say(b"Game over", RED);
    }
}

#[inline(never)]
fn step(st: &mut S) {
    if st.nturns > 0 {
        st.dir = st.turns[0];
        st.turns[0] = st.turns[1];
        st.nturns -= 1;
    }
    let head = st.head();
    let Some(to) = next(head, st.dir, st.walls) else {
        return over(st);
    };
    let eats = to == st.food;
    if !eats {
        // The tail goes first: its cell is free for the head.
        let t = st.body[st.tail];
        st.tail = (st.tail + 1) % CELLS;
        st.len -= 1;
        st.mark(t, false);
        cell(t, BLACK);
    }
    if st.taken(to) {
        return over(st);
    }
    st.grow_to(to);
    cell(head, BODY);
    cell(to, WHITE);
    if eats {
        st.score += 1;
        blip(st, 1_400, 500);
        if st.len == CELLS {
            return over(st);
        }
        st.new_food();
        cell(st.food, RED);
    }
}

#[inline(never)]
fn tick() {
    let st = s();
    st.note.tick();
    if st.beep_for != 0 && now().wrapping_sub(st.beep_t) >= st.beep_for {
        st.beep_for = 0;
        beep(0);
    }
}

/// The next step when it's due. From `draw`: only there may an app paint.
#[inline(never)]
fn go(st: &mut S) {
    if st.is != Is::Running {
        return;
    }
    // Faster with every bite, up to twice as fast.
    let first = STEP[st.speed];
    let every = first - (st.score as u32 * 20).min(first / 2);
    if now().wrapping_sub(st.t) >= every {
        // Draws come some 35 ms apart: from when it was due, so that the
        // pace is right on average.
        st.t = if now().wrapping_sub(st.t) > 2 * every { now() } else { st.t.wrapping_add(every) };
        step(st);
    }
}

// --- keys ------------------------------------------------------------------------

#[inline(never)]
fn steer(id: u8) {
    let st = s();
    let d = match id {
        6 => 0,
        8 | K_DOWN => 1,
        4 => 2,
        2 | K_UP => 3,
        _ => return,
    };
    if st.is != Is::Running || st.nturns == 2 {
        return;
    }
    let last = if st.nturns > 0 { st.turns[st.nturns - 1] } else { st.dir };
    // Not back into itself, and nothing for the way it goes already.
    if (d ^ last) & 1 != 0 {
        st.turns[st.nturns] = d;
        st.nturns += 1;
    }
}

#[inline(never)]
fn key(id: u8) -> AppResult {
    let st = s();
    match id {
        K_MENU => {
            if st.is == Is::Over {
                new_game(st);
                return AppResult::Continue;
            }
            st.is = if st.is == Is::Running { Is::Paused } else { Is::Running };
            st.t = now();
            st.note.dirty = true;
            (gapi().set_backlight_hold)(st.is == Is::Running);
        }
        K_STAR => {
            if st.sound {
                sound_off();
            }
            st.sound = !st.sound;
            st.beep_for = 0;
            audio(st);
            st.note.say(if st.sound { b"Game sound on" } else { b"Radio on, no game sound" }, CYAN);
        }
        // Changes the game, so only between games.
        K_AB | 0 if st.is == Is::Ready || st.is == Is::Over => {
            if id == 0 {
                st.walls = !st.walls;
            } else {
                st.speed = (st.speed + 1) % 3;
            }
            new_game(st);
        }
        K_EXIT => {
            if st.is == Is::Running {
                st.is = Is::Paused;
                st.note.dirty = true;
                (gapi().set_backlight_hold)(false);
            } else {
                return bye();
            }
        }
        _ => {}
    }
    AppResult::Continue
}

// --- drawing ---------------------------------------------------------------------

static mut SHOWN: Shown<1> = Shown::new();

#[inline(never)]
fn draw(api: &Api) {
    let st = s();
    let sh = unsafe { &mut *core::ptr::addr_of_mut!(SHOWN) };
    if st.full {
        st.full = false;
        page(b"Snake");
        // Walls are solid, no walls are a hint of a line.
        let c = if st.walls { ACCENT } else { QUIET };
        fill(0, Y0 - 2, W, 1, c);
        fill(0, HINT_Y - 1, W, 1, c);
        fill(0, Y0 - 2, 1, HINT_Y - Y0 + 2, c);
        fill(W - 1, Y0 - 2, 1, HINT_Y - Y0 + 2, c);
        for i in 0..st.len {
            cell(st.body[(st.tail + i) % CELLS], BODY);
        }
        cell(st.head(), WHITE);
        cell(st.food, RED);
        sh.clear();
        st.note.dirty = true;
    }
    go(st);
    let mut b = Buf::new();
    b.u(st.score as u32, 1).s(b"  best ").u(st.best[st.list()] as u32, 1);
    sh.line(api, 0, 60, W - 3, W - 3 - b.n as i16 * 6, 0, b.t(), CYAN, BLACK, F6);
    // What A/B and 0 are set to stands beside them.
    const READY: [&[u8]; 6] = [
        b"MENU start|2468 steer|* sound|A/B slow|0 no walls",
        b"MENU start|2468 steer|* sound|A/B slow|0 walls",
        b"MENU start|2468 steer|* sound|A/B normal|0 no walls",
        b"MENU start|2468 steer|* sound|A/B normal|0 walls",
        b"MENU start|2468 steer|* sound|A/B fast|0 no walls",
        b"MENU start|2468 steer|* sound|A/B fast|0 walls",
    ];
    st.note.draw(match st.is {
        Is::Ready => READY[st.list()],
        Is::Running => b"2468 steer|MENU pause|* sound",
        Is::Paused => b"MENU go on|* sound|EXIT leave",
        Is::Over => b"MENU new game|EXIT leave",
    });
}
