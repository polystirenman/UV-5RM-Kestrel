#![no_std]
#![no_main]

//! RADIO GUIDE: Q codes, the spelling alphabet, Morse, signal reports,
//! short words of CW, frequencies worth knowing (Europe), how to call for
//! help, and this radio's hidden keys. The radio goes on receiving.
//!
//! 1-8 a topic, MENU the next one, ^v a page, EXIT.

#[path = "../../kit.rs"]
mod kit;
#[path = "../../shown.rs"]
mod shown;

use bf5rh_abi::{Api, AppEvent, AppResult};
use kit::*;
use shown::Shown;

/// Name, width of the first column (characters), lines "first|rest". At most
/// 25 characters a line, the column's gap included.
const TOPICS: [(&[u8], u8, &[u8]); 8] = [
    (b"Q codes", 4, b"\
QRA|name of my station
QRG|exact frequency
QRK|how readable (1-5)
QRL|busy, in use
QRM|interference
QRN|static noise
QRO|more power
QRP|low power
QRQ|send faster
QRS|send slower
QRT|stop, closing down
QRU|nothing for you
QRV|ready
QRX|wait, call later
QRZ|who is calling me?
QSB|fading
QSK|can hear between dots
QSL|received, confirmed
QSO|a contact
QSP|I can pass it on
QSY|change frequency
QTH|my location
QTR|exact time"),
    (b"Alphabet", 2, b"\
A|Alfa
B|Bravo
C|Charlie
D|Delta
E|Echo
F|Foxtrot
G|Golf
H|Hotel
I|India
J|Juliett
K|Kilo
L|Lima
M|Mike
N|November
O|Oscar
P|Papa
Q|Quebec
R|Romeo
S|Sierra
T|Tango
U|Uniform
V|Victor
W|Whiskey
X|X-ray
Y|Yankee
Z|Zulu
9|Niner"),
    (b"Morse", 2, b"\
A|.-        N -.
B|-...      O ---
C|-.-.      P .--.
D|-..       Q --.-
E|.         R .-.
F|..-.      S ...
G|--.       T -
H|....      U ..-
I|..        V ...-
J|.---      W .--
K|-.-       X -..-
L|.-..      Y -.--
M|--        Z --..
1|.----     6 -....
2|..---     7 --...
3|...--     8 ---..
4|....-     9 ----.
5|.....     0 -----
.|.-.-.-    , --..--
?|..--..    / -..-."),
    (b"Reports", 6, b"\
59|loud and clear
R 1|unreadable
R 2|a word now and then
R 3|hard to read
R 4|readable
R 5|perfectly readable
S 1|barely there
S 5|fairly good
S 9|very strong
T 1-9|CW tone, 9 is pure
|
S9+20|-73 dBm
S9|-93 dBm
S7|-105 dBm
S5|-117 dBm
S3|-129 dBm
1 S|is 6 dB: power x4"),
    (b"CW words", 4, b"\
CQ|calling anyone
DE|from (this is)
K|go ahead
KN|only you go ahead
AR|end of message
SK|end of contact
AS|wait
R|received
73|best regards
88|love and kisses
AGN|again
ANT|antenna
FB|fine business, great
HW|how do you copy?
OM|old man, friend
PSE|please
RIG|the radio
TNX|thanks
UR|your, you are
WX|weather
YL|young lady"),
    (b"Frequencies", 8, b"\
144-146|2 m amateur
144.300|SSB calling
144.800|APRS
145.500|FM calling
145.800|space station
430-440|70 cm amateur
433.500|FM calling
437.800|ISS rpt down
145.990|.. up, 67 Hz
2 m|rpt in -0.6
70 cm|rpt in -7.6, -1.6
446.006|PMR446 ch 1
446.194|PMR446 ch 16
156.800|marine ch 16
156.525|marine DSC
161.975|ships, AIS
162.025|ships, AIS
118-137|airband, AM
121.500|air emergency
433.920|remote controls
|
Europe.|Marine and
air:|only listen."),
    (b"Emergency", 2, b"\
!|Phone 112 if you can
|
1|MAYDAY, three times
2|This is .. three times
3|Where you are
4|What is wrong
5|What help you need
6|How many people
7|OVER, and listen
|Nobody? Repeat, then
|try other channels.
|
>|MAYDAY: life in danger
>|PAN-PAN: urgent
>|SECURITE: a warning
|
>|SOS  ... --- ...
>|Speak slowly, spell it"),
    (b"Radio keys", 7, b"\
HOLD|on main screen
0|squelch
1|tuning step
2|power
3|battery saver
4|VOX on / off
5|wide / narrow
6|backlight time
7|dual watch
8|FM, AM, USB
9|transmit time limit
*|key lock
MENU|settings tiles
|
# THEN|a digit
# 1|swap A and B
# 2|copy to other
# 3|swap RX and TX
# 4|next colours
# 5|scan range A to B
# 6|frequency history
# 7|spectrum
# 8|tone search
# 9|priority channel
# 0|monitor"),
];
const ROWS: usize = 9;

struct S {
    topic: usize,
    top: usize,
    full: bool,
    dirty: bool,
}

static mut ST: S = S { topic: 0, top: 0, full: true, dirty: true };

fn s() -> &'static mut S {
    unsafe { &mut *core::ptr::addr_of_mut!(ST) }
}

#[no_mangle]
pub extern "C" fn app_entry(api: &Api, ev: AppEvent) -> AppResult {
    set_api(api);
    match ev {
        AppEvent::Enter => listen(),
        AppEvent::Key { id: K_EXIT, kind } if kind == SINGLE || kind == LONG => {
            (api.set_af_out)(false);
            return AppResult::Exit;
        }
        AppEvent::Key { id, kind } if kind == SINGLE => key(id),
        AppEvent::Draw => draw(api),
        _ => {}
    }
    AppResult::Continue
}

fn lines(topic: usize) -> usize {
    TOPICS[topic].2.iter().filter(|&&c| c == b'\n').count() + 1
}

#[inline(never)]
fn key(id: u8) {
    let st = s();
    st.dirty = true;
    let to = match id {
        1..=8 => id as usize - 1,
        K_MENU => (st.topic + 1) % TOPICS.len(),
        K_DOWN => {
            if st.top + ROWS < lines(st.topic) {
                st.top += ROWS;
            }
            return;
        }
        K_UP => {
            st.top = st.top.saturating_sub(ROWS);
            return;
        }
        _ => return,
    };
    st.topic = to;
    st.top = 0;
}

static mut SHOWN: Shown<{ 1 + 2 * ROWS }> = Shown::new();

#[inline(never)]
fn draw(api: &Api) {
    let st = s();
    let sh = unsafe { &mut *core::ptr::addr_of_mut!(SHOWN) };
    if st.full {
        st.full = false;
        st.dirty = true;
        page(b"");
        hints(b"1-8 topic|MENU next topic|^v page|EXIT");
        sh.clear();
    }
    if !st.dirty {
        return;
    }
    st.dirty = false;
    let (name, col, text) = TOPICS[st.topic];
    let mut b = Buf::new();
    b.u(st.topic as u32 + 1, 1).s(b" ").s(name);
    while b.n < 23 {
        b.s(b" ");
    }
    b.u((st.top / ROWS) as u32 + 1, 1).s(b"/").u(((lines(st.topic) + ROWS - 1) / ROWS) as u32, 1);
    sh.line(api, 0, 0, W, 3, 0, b.t(), WHITE, BLACK, F6);
    let mut it = text.split(|&c| c == b'\n').skip(st.top);
    let x = 4 + col as i16 * 6;
    for r in 0..ROWS {
        let line = it.next().unwrap_or(b"");
        let bar = line.iter().position(|&c| c == b'|').unwrap_or(line.len());
        let rest = &line[(bar + 1).min(line.len())..];
        let y = 14 + r as i16 * 10;
        sh.line(api, 1 + 2 * r, 0, x, 4, y, &line[..bar], CYAN, BLACK, F6);
        sh.line(api, 2 + 2 * r, x, W, x, y, rest, WHITE, BLACK, F6);
    }
}
